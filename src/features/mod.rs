//! Everything Flare can do: the command registry and each feature's views.
pub mod ai;
pub mod apps;
pub mod calc;
pub mod clipboard;
pub mod dictation;
pub mod emoji;
pub mod extras;
pub mod files;
pub mod focus;
pub mod mcp;
pub mod notes;
pub mod overlay;
pub mod root;
pub mod scripts;
pub mod settings;
pub mod snippets;
pub mod spotify;
pub mod system;
pub mod timers;
pub mod updater;

use crate::ui::Flare;
use crate::ui::model::*;
use crate::ui::theme::Tint;
use std::rc::Rc;

/// Lucide name (Flare 1's icon set) to a Phosphor glyph.
pub fn l(name: &str) -> &'static str {
    crate::ui::icons::lucide(name)
}
pub fn t(name: &str, tint: Tint) -> Icon {
    Icon::Tile(l(name), tint)
}

#[derive(Default)]
pub struct State {
    pub md_cache: egui_commonmark::CommonMarkCache,
    pub field_focused: bool,
    pub textarea_focused: bool,
    pub apps: apps::Apps,
    pub clip: clipboard::History,
    pub snippets: Vec<snippets::Snippet>,
    pub quicklinks: Vec<extras::Quicklink>,
    pub ai_commands: Vec<ai::AiCommand>,
    pub files: files::Index,
    pub rates: calc::Rates,
    pub dict: dictation::Dict,
    pub ai: ai::AiState,
    pub update: updater::Update,
    pub recent_emoji: Vec<String>,
    pub scripts: Vec<scripts::Script>,
    pub colors: Vec<extras::ColorEntry>,
    pub mcp: mcp::Mcp,
}

/// What a command was opened with.
#[derive(Default, Clone)]
pub struct Opts {
    pub query: Option<String>,
    pub send: bool,
    pub attach_text: Option<String>,
    pub attach_image: Option<String>,
}

pub type CmdRun = Rc<dyn Fn(&mut Flare, Opts)>;

#[derive(Clone)]
pub struct Command {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub icon: Icon,
    pub keywords: Vec<String>,
    pub is_app: bool,
    pub run: CmdRun,
    pub extra: Vec<Action>,
}

pub fn cmd(id: &str, title: &str, subtitle: &str, icon: Icon, keywords: &[&str], run: impl Fn(&mut Flare, Opts) + 'static) -> Command {
    Command {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        icon,
        keywords: keywords.iter().map(|s| s.to_string()).collect(),
        is_app: false,
        run: Rc::new(run),
        extra: vec![],
    }
}

/// Built-in commands, in no particular order.
pub fn builtins() -> Vec<Command> {
    let mut v = vec![];
    clipboard::commands(&mut v);
    snippets::commands(&mut v);
    extras::commands(&mut v);
    files::commands(&mut v);
    emoji::commands(&mut v);
    system::commands(&mut v);
    scripts::commands(&mut v);
    notes::commands(&mut v);
    ai::commands(&mut v);
    dictation::commands(&mut v);
    settings::commands(&mut v);
    timers::commands(&mut v);
    focus::commands(&mut v);
    spotify::commands(&mut v);
    updater::commands(&mut v);
    v
}

/// Built-ins plus your AI commands, quicklinks and script commands.
pub fn all_commands(app: &Flare, include_disabled: bool) -> Vec<Command> {
    let mut list = builtins();
    for c in &app.st.ai_commands {
        let c2 = c.clone();
        list.push(cmd(&format!("ai-cmd:{}", c.id), &c.name, "AI Command", Icon::from_spec(&c.icon, t("Sparkles", Tint::Purple)), &["ai", "claude", "gemini"], move |app, o| {
            ai::run_ai_command(app, &c2, o)
        }));
    }
    for q in &app.st.quicklinks {
        let q2 = q.clone();
        let mut c = cmd(&format!("ql:{}", q.id), &q.name, "Quicklink", Icon::from_spec(&q.icon, t("Link", Tint::Blue)), &[], move |app, o| extras::open_quicklink(app, &q2, o));
        c.keywords.push(q.url.clone());
        list.push(c);
    }
    for s in &app.st.scripts {
        let s2 = s.clone();
        let mut c = cmd(&s.id, &s.title, &s.package, Icon::from_spec(&s.icon, t("Terminal", Tint::Gray)), &["script"], move |app, _| scripts::run_script(app, &s2));
        c.keywords.push(s.description.clone());
        list.push(c);
    }
    if !include_disabled {
        list.retain(|c| !app.s.disabled.contains(&c.id));
    }
    list
}

pub fn init(app: &mut Flare) {
    apps::init(app);
    clipboard::init(app);
    snippets::init(app);
    extras::init(app);
    files::init(app);
    calc::init(app);
    scripts::init(app);
    ai::init(app);
    notes::init(app);
    updater::init(app);
    focus::init(app);
    timers::init(app);
    spotify::init(app);
    // Automated UI checks only: FLARE_TEST_INPUT=1 FLARE_TEST_OPEN=command[:query]
    if std::env::var("FLARE_TEST_INPUT").is_ok_and(|v| v == "1") {
        if let Ok(spec) = std::env::var("FLARE_TEST_OPEN") {
            app.later(move |app| {
                let (cmd, q) = spec.split_once(':').map(|(a, b)| (a.to_string(), Some(b.to_string()))).unwrap_or((spec.clone(), None));
                app.show(None);
                // "root:text" types into the root search; a query starting with '!' is sent at once.
                if cmd == "root" {
                    if let Some(v) = app.stack.last_mut() {
                        v.query = q.unwrap_or_default();
                    }
                    return;
                }
                let send = q.as_deref().is_some_and(|q| q.starts_with('!'));
                let query = q.map(|q| q.trim_start_matches('!').to_string());
                run_command(app, &cmd, Opts { query, send, ..Default::default() });
            });
        }
    }
}

pub fn tick(app: &mut Flare) {
    apps::tick(app);
    calc::tick(app);
    ai::tick(app);
    dictation::tick(app);
    updater::tick(app);
    mcp::tick(app);
    scripts::tick(app);
    timers::tick(app);
    focus::tick(app);
    spotify::tick(app);
    // Let the top custom view do background work (streams, timers).
    if let Some(mut v) = app.stack.pop() {
        if let Body::Custom(c) = &mut v.body {
            c.tick(app);
        }
        app.stack.push(v);
    }
}

pub fn shutdown(app: &mut Flare) {
    dictation::cancel(app);
    clipboard::save_now(app);
    mcp::shutdown(app);
}

pub fn run_command(app: &mut Flare, id: &str, opts: Opts) {
    if id == "welcome" {
        app.push(settings::welcome_view());
        return;
    }
    if let Some(a) = app.st.apps.list.iter().find(|a| a.id == id).cloned() {
        app.bump_usage(id);
        apps::open(app, &a, false);
        return;
    }
    let found = all_commands(app, true).into_iter().find(|c| c.id == id);
    match found {
        Some(c) => {
            app.bump_usage(id);
            (c.run)(app, opts);
        }
        None => app.fail(format!("Command not found: {id}")),
    }
}

/// A global hotkey bound to a command.
pub fn run_hotkey(app: &mut Flare, id: &str) {
    // Commands that act on the window you're in run without showing Flare.
    if id.starts_with("wm:") {
        let target = crate::win::foreground();
        let target = if target == app.hwnd { app.prev_hwnd } else { target };
        system::layout(app, target, &id[3..]);
        return;
    }
    if let Some(rest) = id.strip_prefix("system:") {
        system::run_system(app, rest);
        return;
    }
    match id {
        "floating-notes" => notes::toggle(app),
        "dictation" => dictation::toggle(app),
        "pick-color" => extras::pick_color(app),
        "confetti" => overlay::confetti(app),
        "uuid" | "password" | "lorem" => run_command(app, id, Opts::default()),
        _ if id.starts_with("ai-cmd:") => {
            // Act on the text you have selected in the current app.
            let sel = clipboard::grab_selection();
            let fg = crate::win::foreground();
            if fg != app.hwnd {
                app.prev_hwnd = fg;
            }
            app.show(None);
            run_command(app, id, Opts { query: sel, ..Default::default() });
        }
        _ if app.st.apps.list.iter().any(|a| a.id == id) => run_command(app, id, Opts::default()),
        _ => app.show(Some(id.to_string())),
    }
}

/// "3 minutes ago" style.
pub fn time_ago(ms: i64) -> String {
    let s = ((crate::store::now_ms() - ms) / 1000).max(0);
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{}m ago", s / 60),
        3600..=86399 => format!("{}h ago", s / 3600),
        _ if s < 86400 * 30 => format!("{}d ago", s / 86400),
        _ => local_time(ms, "%Y-%m-%d"),
    }
}

/// Local date/time text. Supports %Y %m %d %H %M %S %A %B %e (enough for snippets and metadata).
pub fn local_time(ms: i64, fmt: &str) -> String {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ft_val = (ms as u64 + 11_644_473_600_000) * 10_000;
    let ft = FILETIME { dwLowDateTime: ft_val as u32, dwHighDateTime: (ft_val >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut st = SYSTEMTIME::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut st).is_err() {
            return String::new();
        }
    }
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let mut out = String::new();
    let mut it = fmt.chars();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('Y') => out += &format!("{:04}", st.wYear),
            Some('m') => out += &format!("{:02}", st.wMonth),
            Some('d') => out += &format!("{:02}", st.wDay),
            Some('e') => out += &st.wDay.to_string(),
            Some('H') => out += &format!("{:02}", st.wHour),
            Some('I') => out += &format!("{}", if st.wHour % 12 == 0 { 12 } else { st.wHour % 12 }),
            Some('p') => out += if st.wHour < 12 { "AM" } else { "PM" },
            Some('M') => out += &format!("{:02}", st.wMinute),
            Some('S') => out += &format!("{:02}", st.wSecond),
            Some('A') => out += DAYS[st.wDayOfWeek as usize % 7],
            Some('B') => out += MONTHS[(st.wMonth as usize + 11) % 12],
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

/// Date/time in your Windows locale's format. `what`: "date", "longdate", "time", "day".
pub fn locale_now(what: &str) -> String {
    use windows::Win32::Globalization::*;
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    let mut buf = [0u16; 128];
    let n = unsafe {
        match what {
            "time" => GetTimeFormatEx(None, TIME_NOSECONDS, Some(&st), None, Some(&mut buf)),
            "longdate" => GetDateFormatEx(None, DATE_LONGDATE, Some(&st), None, Some(&mut buf), None),
            "day" => GetDateFormatEx(None, ENUM_DATE_FORMATS_FLAGS(0), Some(&st), windows::core::w!("dddd"), Some(&mut buf), None),
            _ => GetDateFormatEx(None, DATE_SHORTDATE, Some(&st), None, Some(&mut buf), None),
        }
    };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

pub fn bytes(n: u64) -> String {
    let n = n as f64;
    if n < 1024.0 {
        format!("{n} B")
    } else if n < 1024.0 * 1024.0 {
        format!("{:.1} KB", n / 1024.0)
    } else if n < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} MB", n / 1048576.0)
    } else {
        format!("{:.2} GB", n / 1073741824.0)
    }
}

/// Percent-encode for URLs (query values).
pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

/// A form asking for the arguments of a quicklink or script.
pub fn arguments_form(title: &str, icon: Icon, args: Vec<(String, bool)>, submit_title: &str, submit: impl Fn(&mut Flare, Vec<String>) + 'static) -> View {
    let fields: Vec<Field> = args.iter().enumerate().map(|(i, (ph, opt))| field(&format!("a{i}"), ph, FieldKind::Text).ph(&if *opt { format!("{ph} (optional)") } else { ph.clone() })).collect();
    let submit = Rc::new(submit);
    let args2 = args.clone();
    View::form(
        title,
        icon,
        fields,
        vec![Action::new(submit_title, l("CornerDownLeft"), move |app| {
            let vals: Vec<String> = match app.stack.last_mut().and_then(|v| v.form_mut()) {
                Some(f) => (0..args2.len()).map(|i| f.get(&format!("a{i}"))).collect(),
                None => return,
            };
            if let Some(i) = args2.iter().enumerate().position(|(i, (_, opt))| !opt && vals[i].trim().is_empty()) {
                app.fail(format!("{} is required", args2[i].0));
                return;
            }
            submit(app, vals);
        })],
    )
}

/// Start a form with values filled in.
pub fn prefill(mut v: View, vals: &[(&str, String)]) -> View {
    if let Some(f) = v.form_mut() {
        for (k, val) in vals {
            f.values.insert(k.to_string(), val.clone());
        }
    }
    v
}

/// Values of the form on top of the stack.
pub fn form_values(app: &mut Flare) -> std::collections::HashMap<String, String> {
    app.stack.last_mut().and_then(|v| v.form_mut()).map(|f| f.values.clone()).unwrap_or_default()
}
