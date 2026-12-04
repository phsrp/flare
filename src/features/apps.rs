//! Installed apps: Start Menu shortcuts plus Store apps, indexed in the background.
use super::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct App {
    pub id: String,
    pub name: String,
    pub path: String,
    pub target: String,
    pub icon: String,
    pub uwp: bool,
    pub app_id: String,
}

#[derive(Default)]
pub struct Apps {
    pub list: Vec<App>,
    rx: Option<Receiver<Vec<App>>>,
    pub indexing: bool,
}

pub fn init(app: &mut Flare) {
    app.st.apps.list = crate::store::load("apps-cache");
    reindex(app);
}

pub fn reindex(app: &mut Flare) {
    if app.st.apps.indexing {
        return;
    }
    let (tx, rx) = channel();
    app.st.apps.rx = Some(rx);
    app.st.apps.indexing = true;
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        let list = index();
        let _ = tx.send(list);
        ctx.request_repaint();
    });
}

pub fn tick(app: &mut Flare) {
    if let Some(rx) = &app.st.apps.rx {
        if let Ok(list) = rx.try_recv() {
            crate::store::save("apps-cache", &list);
            app.st.apps.list = list;
            app.st.apps.rx = None;
            app.st.apps.indexing = false;
            app.tex.forget("shell:");
            if let Some(root) = app.stack.first_mut() {
                root.dirty = true;
                root.keep_selection = true;
            }
        }
    }
}

fn skip(name: &str) -> bool {
    let n = name.to_lowercase();
    let words: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).collect();
    n.contains("release notes") || ["uninstall", "uninstaller", "readme", "help", "license", "documentation", "website", "changelog"].iter().any(|w| words.contains(w))
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if depth > 5 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, depth + 1, out);
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            if matches!(ext.to_lowercase().as_str(), "lnk" | "url" | "appref-ms") {
                out.push(p);
            }
        }
    }
}

/// Where a .lnk points.
pub fn shortcut_target(lnk: &str) -> Option<String> {
    shortcut_info(lnk).map(|(t, _)| t)
}

/// Where a .lnk points, and the icon file it sets (empty when it uses its target's icon).
fn shortcut_info(lnk: &str) -> Option<(String, String)> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    use windows::core::{HSTRING, Interface};
    let text = |buf: &[u16]| String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())]);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        pf.Load(&HSTRING::from(lnk), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let target = text(&buf);
        if target.is_empty() {
            return None;
        }
        let mut ibuf = [0u16; 1024];
        let mut index = 0;
        let icon = if link.GetIconLocation(&mut ibuf, &mut index).is_ok() { text(&ibuf) } else { String::new() };
        Some((target, icon))
    }
}

fn index() -> Vec<App> {
    let mut by_name: std::collections::BTreeMap<String, App> = Default::default();
    let pd = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    let ad = std::env::var("APPDATA").unwrap_or_default();
    let roots = [PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"), PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs")];
    for root in roots {
        let mut files = vec![];
        walk(&root, 0, &mut files);
        for f in files {
            let fs = f.to_string_lossy().to_string();
            let name = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            if name.is_empty() || skip(&name) {
                continue;
            }
            let lower_ext = f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let mut target = fs.clone();
            let mut icon = fs.clone();
            if lower_ext == "url" {
                if let Ok(txt) = std::fs::read_to_string(&f) {
                    if let Some(line) = txt.lines().find(|l| l.starts_with("IconFile=")) {
                        let p = line[9..].trim();
                        if Path::new(p).exists() {
                            icon = p.to_string();
                        }
                    }
                }
            }
            if lower_ext == "lnk" {
                if let Some((t, ico)) = shortcut_info(&fs) {
                    let tl = t.to_lowercase();
                    if [".chm", ".txt", ".html", ".htm", ".pdf", ".url"].iter().any(|e| tl.ends_with(e)) {
                        continue;
                    }
                    // Shortcuts with their own icon (Chrome and Edge web apps all point at
                    // chrome_proxy.exe / msedge_proxy.exe) show that icon, not the program's.
                    let own_icon = !ico.is_empty() && !ico.eq_ignore_ascii_case(&t);
                    if own_icon && ico.to_lowercase().ends_with(".ico") && Path::new(&ico).exists() {
                        icon = ico;
                    } else if own_icon {
                        icon = fs.clone(); // Windows reads the icon (and its index) from the shortcut
                    } else if tl.ends_with(".exe") && Path::new(&t).exists() {
                        icon = t.clone();
                    }
                    target = t;
                }
            }
            by_name.entry(name.to_lowercase()).or_insert(App { id: format!("app:{fs}"), name, path: fs, target, icon, uwp: false, app_id: String::new() });
        }
    }
    // Store apps.
    let out = crate::win::hidden("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | ConvertTo-Json -Compress"]).output();
    if let Ok(o) = out {
        let txt = String::from_utf8_lossy(&o.stdout);
        let v: serde_json::Value = serde_json::from_str(txt.trim()).unwrap_or(serde_json::Value::Null);
        let arr = match v {
            serde_json::Value::Array(a) => a,
            serde_json::Value::Object(_) => vec![v],
            _ => vec![],
        };
        for s in arr {
            let (Some(name), Some(id)) = (s["Name"].as_str(), s["AppID"].as_str()) else { continue };
            if !id.contains('!') || skip(name) || by_name.contains_key(&name.to_lowercase()) {
                continue;
            }
            let shell = format!(r"shell:AppsFolder\{id}");
            by_name.insert(name.to_lowercase(), App { id: format!("uwp:{id}"), name: name.into(), path: shell.clone(), target: String::new(), icon: shell, uwp: true, app_id: id.into() });
        }
    }
    let mut list: Vec<App> = by_name.into_values().collect();
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    list
}

pub fn open(app: &mut Flare, a: &App, admin: bool) {
    let ok = if a.uwp {
        crate::win::shell_open("explorer.exe", Some(&format!(r"shell:AppsFolder\{}", a.app_id)), None)
    } else if admin {
        let t = if a.target.is_empty() { &a.path } else { &a.target };
        crate::win::shell_open(t, None, Some("runas"))
    } else {
        crate::win::open(&a.path)
    };
    if ok {
        app.hide();
    } else {
        app.fail(format!("Couldn't open {}", a.name));
    }
}

/// Apps as root-search commands.
pub fn commands(app: &Flare) -> Vec<Command> {
    app.st
        .apps
        .list
        .iter()
        .filter(|a| !app.s.disabled.contains(&a.id))
        .map(|a| {
            let a1 = a.clone();
            let initials: String = a.name.chars().filter(|c| c.is_ascii_uppercase()).collect::<String>().to_lowercase();
            let mut c = cmd(&a.id, &a.name, "", Icon::File(a.icon.clone()), &[], move |app, _| open(app, &a1, false));
            if initials.len() > 1 {
                c.keywords.push(initials);
            }
            c.is_app = true;
            if !a.uwp {
                let (p, a2, t) = (a.path.clone(), a.clone(), if a.target.is_empty() { a.path.clone() } else { a.target.clone() });
                c.extra = vec![
                    Action::new("Show in Explorer", l("FolderOpen"), move |app| {
                        crate::win::reveal(&p);
                        app.hide();
                    })
                    .key("ctrl+shift+e"),
                    Action::new("Run as Administrator", l("Shield"), move |app| open(app, &a2, true)).key("ctrl+shift+enter"),
                    Action::new("Copy Path", l("Copy"), move |app| app.copy(&t, "Copied path")).key("ctrl+shift+c"),
                ];
            }
            c
        })
        .collect()
}
