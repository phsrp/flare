//! Script commands: your PowerShell, Python, Node and batch scripts as commands.
//! Scripts use Raycast-style `@raycast.title` comments, so Raycast script commands work too.
use super::*;
use crate::ui::ToastKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

#[derive(Clone, Default)]
pub struct Script {
    pub id: String,
    pub file: String,
    pub title: String,
    pub mode: String,
    pub package: String,
    pub icon: String,
    pub description: String,
    /// (placeholder, optional)
    pub args: Vec<(String, bool)>,
}

struct Done {
    view: u64,
    title: String,
    mode: String,
    code: i32,
    out: String,
    err: String,
}

pub fn folder(app: &Flare) -> PathBuf {
    let custom = app.s.scripts_folder.trim();
    let d = if custom.is_empty() { crate::store::root().join("scripts") } else { PathBuf::from(custom) };
    if !d.exists() {
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(
            d.join("hello-world.ps1"),
            "# Required parameters:\n# @raycast.schemaVersion 1\n# @raycast.title Hello World\n# @raycast.mode compact\n\n# Optional parameters:\n# @raycast.icon 👋\n# @raycast.packageName Examples\n# @raycast.argument1 { \"type\": \"text\", \"placeholder\": \"Name\", \"optional\": true }\n# @raycast.description Says hello from a PowerShell script command.\n\nparam([string]$name = \"World\")\nif (-not $name) { $name = \"World\" }\nWrite-Output \"Hello, $name!\"\n",
        );
        let _ = std::fs::write(
            d.join("system-info.ps1"),
            "# @raycast.schemaVersion 1\n# @raycast.title System Info\n# @raycast.mode fullOutput\n# @raycast.icon 💻\n# @raycast.packageName Examples\n# @raycast.description Shows basic info about this machine.\n\n$os = Get-CimInstance Win32_OperatingSystem\n$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1\n\"# $env:COMPUTERNAME\"\n\"\"\n\"- **OS:** $($os.Caption) $($os.Version)\"\n\"- **CPU:** $($cpu.Name.Trim()) × $($cpu.NumberOfLogicalProcessors)\"\n\"- **Memory:** {0:N1} GB ({1:N1} GB free)\" -f ($os.TotalVisibleMemorySize / 1MB), ($os.FreePhysicalMemory / 1MB)\n\"- **Uptime:** {0:N1} h\" -f ((Get-Date) - $os.LastBootUpTime).TotalHours\n",
        );
    }
    d
}

fn parse(file: &Path) -> Option<Script> {
    let src = std::fs::read(file).ok()?;
    let src = String::from_utf8_lossy(&src[..src.len().min(8000)]).to_string();
    let mut meta = std::collections::HashMap::new();
    let mut args: Vec<(usize, String, bool)> = vec![];
    for line in src.lines() {
        let Some(i) = line.find("@raycast.") else { continue };
        let rest = &line[i + 9..];
        let key: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let val = rest[key.len()..].trim().to_string();
        if val.is_empty() {
            continue;
        }
        if let Some(n) = key.strip_prefix("argument").and_then(|n| n.parse::<usize>().ok()) {
            if let Ok(j) = serde_json::from_str::<serde_json::Value>(&val) {
                let ph = j["placeholder"].as_str().unwrap_or("Argument").to_string();
                args.push((n, ph, j["optional"].as_bool().unwrap_or(false)));
            }
        } else {
            meta.insert(key, val);
        }
    }
    let title = meta.get("title")?.clone();
    args.sort_by_key(|a| a.0);
    let g = |k: &str, d: &str| meta.get(k).cloned().unwrap_or_else(|| d.to_string());
    Some(Script {
        id: format!("script:{}", file.display()),
        file: file.display().to_string(),
        title,
        mode: g("mode", "fullOutput"),
        icon: g("icon", "📜"),
        package: g("packageName", "Script Command"),
        description: g("description", ""),
        args: args.into_iter().map(|(_, p, o)| (p, o)).collect(),
    })
}

pub fn init(app: &mut Flare) {
    let d = folder(app);
    let mut list = vec![];
    if let Ok(rd) = std::fs::read_dir(&d) {
        for e in rd.flatten() {
            let p = e.path();
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            if matches!(ext.as_str(), "ps1" | "bat" | "cmd" | "js" | "mjs" | "py" | "sh") {
                if let Some(s) = parse(&p) {
                    list.push(s);
                }
            }
        }
    }
    list.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    app.st.scripts = list;
}

pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("script-commands", "Search Script Commands", "Script Commands", t("Terminal", Tint::Gray), &["scripts", "powershell"], |app, _| app.push(view())));
    v.push(cmd("create-script", "Create Script Command", "Script Commands", t("SquareTerminal", Tint::Gray), &[], |app, _| app.push(form())));
    v.push(cmd("scripts-folder", "Open Script Commands Folder", "Script Commands", t("FolderOpen", Tint::Gray), &[], |app, _| {
        let d = folder(app);
        crate::win::open(&d.display().to_string());
        app.hide();
    }));
}

fn command(file: &str, args: &[String]) -> std::process::Command {
    let ext = Path::new(file).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let (prog, mut argv): (&str, Vec<String>) = match ext.as_str() {
        "ps1" => ("powershell.exe", vec!["-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), file.into()]),
        "bat" | "cmd" => ("cmd.exe", vec!["/d".into(), "/c".into(), file.into()]),
        "js" | "mjs" => ("node", vec![file.into()]),
        "py" => ("python", vec![file.into()]),
        "sh" => ("bash", vec![file.into()]),
        _ => (file, vec![]),
    };
    argv.extend(args.iter().cloned());
    let mut c = crate::win::hidden(prog);
    c.args(argv);
    if let Some(dir) = Path::new(file).parent() {
        c.current_dir(dir);
    }
    c.env("PYTHONIOENCODING", "utf-8");
    c
}

fn spawn(view: u64, s: &Script, args: Vec<String>, ctx: egui::Context) {
    let (file, title, mode) = (s.file.clone(), s.title.clone(), s.mode.clone());
    let (ttx, trx) = channel::<Done>();
    std::thread::spawn(move || {
        let mut child = match command(&file, &args).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = ttx.send(Done { view, title, mode, code: -1, out: String::new(), err: e.to_string() });
                ctx.request_repaint();
                return;
            }
        };
        let pid = child.id();
        // Kill it after a minute.
        let killer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(60));
            let _ = crate::win::hidden("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).status();
        });
        let _ = killer;
        let out = child.wait_with_output();
        let (code, out, err) = match out {
            Ok(o) => (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n"), String::from_utf8_lossy(&o.stderr).replace("\r\n", "\n")),
            Err(e) => (-1, String::new(), e.to_string()),
        };
        let _ = ttx.send(Done { view, title, mode, code, out, err });
        ctx.request_repaint();
    });
    PENDING.with(|p| p.borrow_mut().push(trx));
}

thread_local! {
    static PENDING: std::cell::RefCell<Vec<Receiver<Done>>> = const { std::cell::RefCell::new(vec![]) };
}

pub fn tick(app: &mut Flare) {
    let mut done = vec![];
    PENDING.with(|p| {
        p.borrow_mut().retain(|rx| match rx.try_recv() {
            Ok(d) => {
                done.push(d);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        })
    });
    for d in done {
        if d.mode != "fullOutput" {
            app.toast = None;
            if d.code != 0 {
                let msg = d.err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
                app.fail(if msg.is_empty() { format!("Script failed (exit {})", d.code) } else { format!("{}: {}", d.title, msg) });
            } else if d.mode == "compact" || d.mode == "inline" {
                let last = d.out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("Done").trim().to_string();
                app.overlay.hud(&last);
            }
            continue;
        }
        let looks_md = d.out.starts_with('#') || d.out.contains("\n#") || d.out.contains("**") || d.out.lines().any(|l| l.starts_with("- "));
        let mut md = if looks_md { d.out.clone() } else { format!("```\n{}\n```", if d.out.trim().is_empty() { "(no output)" } else { d.out.trim_end() }) };
        if !d.err.trim().is_empty() {
            md += &format!("\n\n**stderr**\n```\n{}\n```", d.err.trim_end());
        }
        if d.code != 0 {
            md += &format!("\n\n_Exited with code {}_", d.code);
        }
        if let Some(v) = app.stack.iter_mut().find(|v| v.uid == d.view) {
            if let Body::Detail(det) = &mut v.body {
                det.markdown = md;
                let out = d.out.clone();
                det.actions.retain(|a| a.title != "Copy Output");
                det.actions.insert(0, Action::new("Copy Output", l("Copy"), move |app| app.copy(&out, "Copied to Clipboard")));
            }
        }
        app.loading = false;
    }
}

pub fn run_script(app: &mut Flare, s: &Script) {
    if s.args.is_empty() {
        exec(app, s, vec![]);
    } else {
        let s2 = s.clone();
        app.push(arguments_form(&s.title, Icon::from_spec(&s.icon, t("Terminal", Tint::Gray)), s.args.clone(), "Run Script", move |app, vals| {
            app.pop();
            exec(app, &s2, vals);
        }));
    }
}

fn exec(app: &mut Flare, s: &Script, args: Vec<String>) {
    if s.mode != "fullOutput" {
        app.toast(format!("Running {}…", s.title), ToastKind::Busy);
        spawn(0, s, args, app.ctx.clone());
        return;
    }
    let mut v = View::detail("script-output", &s.title, Icon::from_spec(&s.icon, t("Terminal", Tint::Gray)), "_Running…_".into());
    let uid = v.uid;
    if let Body::Detail(d) = &mut v.body {
        let (s2, a2) = (s.clone(), args.clone());
        d.actions.push(Action::new("Run Again", l("RefreshCw"), move |app| {
            if let Some(Body::Detail(d)) = app.stack.iter_mut().find(|v| v.uid == uid).map(|v| &mut v.body) {
                d.markdown = "_Running…_".into();
            }
            app.loading = true;
            spawn(uid, &s2, a2.clone(), app.ctx.clone());
        }).key("ctrl+r"));
        let f = s.file.clone();
        d.actions.push(Action::new("Edit Script", l("Pencil"), move |_| {
            crate::win::open(&f);
        }).key("ctrl+e"));
    }
    app.push(v);
    app.loading = true;
    spawn(uid, s, args, app.ctx.clone());
}

fn item(s: &Script) -> Item {
    let mut it = Item::new(&s.id, &s.title).sub(if s.description.is_empty() { s.package.clone() } else { s.description.clone() }).icon(Icon::from_spec(&s.icon, t("Terminal", Tint::Gray))).acc(Acc::Text(s.mode.clone()));
    let (a, b, c) = (s.clone(), s.file.clone(), s.file.clone());
    it.actions = vec![
        Action::new("Run Script", l("Play"), move |app| run_script(app, &a)),
        Action::new("Edit Script", l("Pencil"), move |_| {
            crate::win::open(&b);
        }).key("ctrl+e"),
        Action::new("Show in Explorer", l("Folder"), move |_| crate::win::reveal(&c)),
    ];
    it
}

fn view() -> View {
    View::list("scripts", "Script Commands", t("Terminal", Tint::Gray))
        .empty(t("Terminal", Tint::Gray), "No script commands", "Create one with Ctrl+N or drop scripts in the scripts folder.")
        .loader(|app, _, _| {
            init(app);
            vec![section("", app.st.scripts.iter().map(item).collect())]
        })
        .extra(|_| {
            vec![
                Action::new("Create Script Command", l("Plus"), |app| app.push(form())).key("ctrl+n"),
                Action::new("Open Scripts Folder", l("FolderOpen"), |app| {
                    crate::win::open(&folder(app).display().to_string());
                })
                .key("ctrl+shift+o"),
            ]
        })
}

fn form() -> View {
    let opts = |v: &[(&str, &str)]| FieldKind::Dropdown(v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect());
    let v = View::form(
        "Create Script Command",
        t("SquareTerminal", Tint::Gray),
        vec![
            field("title", "Title", FieldKind::Text).ph("My Script"),
            field("language", "Language", opts(&[("ps1", "PowerShell"), ("py", "Python"), ("js", "JavaScript (Node)"), ("bat", "Batch")])),
            field("mode", "Mode", opts(&[("fullOutput", "Full Output"), ("compact", "Compact (last line as HUD)"), ("silent", "Silent")])),
            field("icon", "Icon", FieldKind::Text).ph("Emoji"),
            field("description", "Description", FieldKind::Text).ph("What does it do?"),
        ],
        vec![Action::new("Create Script", l("Check"), |app| {
            let v = form_values(app);
            let g = |k: &str| v.get(k).cloned().unwrap_or_default();
            let title = g("title").trim().to_string();
            if title.is_empty() {
                app.fail("Title is required");
                return;
            }
            let lang = g("language");
            let lang = if lang.is_empty() { "ps1".to_string() } else { lang };
            let mode = g("mode");
            let mode = if mode.is_empty() { "fullOutput".to_string() } else { mode };
            let icon = g("icon");
            let c = if lang == "js" { "//" } else if lang == "bat" { "REM" } else { "#" };
            let mut header = vec![format!("{c} @raycast.schemaVersion 1"), format!("{c} @raycast.title {title}"), format!("{c} @raycast.mode {mode}"), format!("{c} @raycast.icon {}", if icon.trim().is_empty() { "⚡" } else { icon.trim() }), format!("{c} @raycast.packageName Custom")];
            if !g("description").trim().is_empty() {
                header.push(format!("{c} @raycast.description {}", g("description").trim()));
            }
            header.push(String::new());
            let body = match lang.as_str() {
                "js" => "console.log('Hello from Node');",
                "py" => "print('Hello from Python')",
                "bat" => "echo Hello from Batch",
                _ => "Write-Output \"Hello from PowerShell\"",
            };
            let nl = if lang == "bat" { "\r\n" } else { "\n" };
            let content = format!("{}{}{nl}{body}{nl}", if lang == "bat" { "@echo off\r\n" } else { "" }, header.join(nl));
            let mut slug: String = title.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
            while slug.contains("--") {
                slug = slug.replace("--", "-");
            }
            let slug = slug.trim_matches('-');
            let slug = if slug.is_empty() { "script" } else { slug };
            let file = folder(app).join(format!("{slug}.{lang}"));
            if file.exists() {
                app.fail("A script with that name already exists");
                return;
            }
            if let Err(e) = std::fs::write(&file, content) {
                app.fail(format!("Couldn't create the script: {e}"));
                return;
            }
            crate::win::open(&file.display().to_string());
            init(app);
            app.ok("Script created — opened in your editor");
            app.pop();
        })],
    );
    prefill(v, &[("language", "ps1".into()), ("mode", "fullOutput".into()), ("icon", "⚡".into())])
}
