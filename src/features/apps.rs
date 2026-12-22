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
    indexed_at: Option<std::time::Instant>,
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
    app.st.apps.indexed_at = Some(std::time::Instant::now());
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        let list = index();
        let _ = tx.send(list);
        ctx.request_repaint();
    });
}

/// Called when the launcher opens: picks up apps and games installed since the last look.
pub fn refresh_if_stale(app: &mut Flare) {
    if app.st.apps.indexed_at.is_none_or(|t| t.elapsed().as_secs() >= 60) {
        reindex(app);
    }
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

/// Flare is a single exe with no installer, so put it in the Start menu ourselves: then Windows search
/// finds it. Made when missing; repointed only when its old target is gone (Flare was moved), so a
/// second copy you run once doesn't take it over. Dev builds leave it alone.
pub fn ensure_start_menu_shortcut() {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    use windows::core::{HSTRING, Interface};
    let Ok(exe) = std::env::current_exe() else { return };
    let exe_s = exe.to_string_lossy().to_string();
    if exe_s.to_lowercase().contains(r"\target\debug\") {
        return;
    }
    let Ok(ad) = std::env::var("APPDATA") else { return };
    let lnk = PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs\Flare.lnk");
    let lnk_s = lnk.to_string_lossy().to_string();
    if lnk.exists() {
        match shortcut_target(&lnk_s) {
            Some(t) if Path::new(&t).exists() => return,
            _ => {}
        }
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return };
        let _ = link.SetPath(&HSTRING::from(exe_s.as_str()));
        if let Some(dir) = exe.parent() {
            let _ = link.SetWorkingDirectory(&HSTRING::from(dir.to_string_lossy().as_ref()));
        }
        let _ = link.SetDescription(&HSTRING::from("Flare launcher"));
        if let Ok(pf) = link.cast::<IPersistFile>() {
            let _ = pf.Save(&HSTRING::from(lnk_s.as_str()), true);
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
    // Steam games: Steam only adds a Start Menu shortcut if you tick the box, so read its library too.
    for g in steam_games() {
        by_name.entry(g.name.to_lowercase()).or_insert(g);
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

/// The quoted strings on each line of a Steam .vdf / .acf file, e.g. `"name"  "Deadlock"` -> ["name", "Deadlock"].
fn vdf_pairs(txt: &str) -> Vec<(String, String)> {
    txt.lines()
        .filter_map(|l| {
            let parts: Vec<&str> = l.split('"').collect();
            // ["\t", key, "\t\t", value, ""]
            (parts.len() >= 5).then(|| (parts[1].to_string(), parts[3].replace(r"\\", r"\")))
        })
        .collect()
}

/// Installed games from every Steam library folder, launched through Steam.
fn steam_games() -> Vec<App> {
    let root = crate::win::reg_string(r"Software\Valve\Steam", "SteamPath").unwrap_or_else(|| r"C:\Program Files (x86)\Steam".into());
    let root = PathBuf::from(root.replace('/', r"\"));
    let steam_exe = root.join("steam.exe").to_string_lossy().to_string();
    let mut libs = vec![root.clone()];
    if let Ok(txt) = std::fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")) {
        for (k, v) in vdf_pairs(&txt) {
            let p = PathBuf::from(&v);
            if k == "path" && !libs.iter().any(|l| l.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
                libs.push(p);
            }
        }
    }
    let mut out = vec![];
    for lib in libs {
        let apps = lib.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&apps) else { continue };
        for e in rd.flatten() {
            let f = e.file_name().to_string_lossy().to_string();
            if !(f.starts_with("appmanifest_") && f.ends_with(".acf")) {
                continue;
            }
            let Ok(txt) = std::fs::read_to_string(e.path()) else { continue };
            let kv = vdf_pairs(&txt);
            let get = |k: &str| kv.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone()).unwrap_or_default();
            let (appid, name, dir) = (get("appid"), get("name"), get("installdir"));
            let installed = get("StateFlags").parse::<u32>().is_ok_and(|s| s & 4 != 0);
            // Steamworks redistributables and other tools that aren't games.
            let tool = appid == "228980" || name.to_lowercase().contains("redistributable");
            if appid.is_empty() || name.is_empty() || !installed || tool || skip(&name) {
                continue;
            }
            let game_dir = apps.join("common").join(&dir);
            let icon = game_exe(&game_dir, &name).unwrap_or_else(|| steam_exe.clone());
            let url = format!("steam://rungameid/{appid}");
            out.push(App { id: format!("steam:{appid}"), name, path: url, target: String::new(), icon, uwp: false, app_id: String::new() });
        }
    }
    out
}

/// The game's own exe (for its icon): one named like the game, else the biggest, skipping helpers.
fn game_exe(dir: &Path, name: &str) -> Option<String> {
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let want = [norm(name), norm(&dir.file_name()?.to_string_lossy())];
    let junk = ["unins", "crash", "redist", "setup", "dxweb", "prereq", "anticheat", "battleye", "helper", "report", "install", "vc_", "dotnet", "launcherhelper", "console"];
    let mut found: Vec<(bool, u64, PathBuf)> = vec![];
    let mut dirs = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = dirs.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 3 {
                    dirs.push((p, depth + 1));
                }
                continue;
            }
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) || junk.iter().any(|j| stem.contains(j)) {
                continue;
            }
            let named = want.iter().any(|w| !w.is_empty() && (norm(&stem) == *w || w.starts_with(&norm(&stem)) && norm(&stem).len() >= 4));
            found.push((named, e.metadata().map(|m| m.len()).unwrap_or(0), p));
        }
    }
    found.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    found.into_iter().next().map(|f| f.2.to_string_lossy().to_string())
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
