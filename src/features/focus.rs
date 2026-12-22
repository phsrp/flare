//! Focus mode: for a while, apps and websites on your block list get minimized the moment they come
//! to the front. Sites are recognised from the browser tab's title (e.g. "… - YouTube - Google Chrome").
//! Pomodoro work sessions can switch it on and off by themselves.
use super::*;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

pub const DEFAULT_LIST: &str = "youtube.com, reddit.com, x.com, instagram.com, tiktok.com, twitch.tv, facebook.com, netflix.com, discord, steam";

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Session {
    /// When it ends (ms since 1970); 0 = when you stop it.
    pub ends_at: i64,
    pub goal: String,
    pub list: Vec<String>,
    /// Started by a Pomodoro work session (and ended by its break).
    pub pomodoro: bool,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
/// Your block list from Settings, for sessions Pomodoro starts.
static LIST: Mutex<Vec<String>> = Mutex::new(Vec::new());
static NOTICE: Mutex<Option<String>> = Mutex::new(None);
static CTX: OnceLock<egui::Context> = OnceLock::new();

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn split_list(s: &str) -> Vec<String> {
    s.split([',', '\n', ';']).map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty()).collect()
}

pub fn set_list(s: &str) {
    *lock(&LIST) = split_list(if s.trim().is_empty() { DEFAULT_LIST } else { s });
}

pub fn init(app: &mut Flare) {
    let _ = CTX.set(app.ctx.clone());
    set_list(&app.s.focus_block);
    // A manual session that was running when Flare closed carries on.
    let saved: Option<Session> = crate::store::load("focus");
    if let Some(s) = saved.filter(|s| !s.pomodoro && (s.ends_at == 0 || s.ends_at > crate::store::now_ms())) {
        *lock(&SESSION) = Some(s);
    }
    let _ = std::thread::Builder::new().name("flare-focus".into()).spawn(|| {
        let mut last_notice = std::time::Instant::now() - std::time::Duration::from_secs(10);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            watch(&mut last_notice);
        }
    });
}

pub fn active() -> Option<Session> {
    lock(&SESSION).clone()
}

fn save() {
    let s = lock(&SESSION).clone().filter(|s| !s.pomodoro);
    crate::store::save("focus", &s);
}

pub fn start(ends_at: i64, goal: &str, list: Vec<String>) {
    *lock(&SESSION) = Some(Session { ends_at, goal: goal.trim().to_string(), list, pomodoro: false });
    save();
}

pub fn stop() -> bool {
    let had = lock(&SESSION).take().is_some();
    save();
    had
}

/// Pomodoro work session: Some(end) blocks until then, None ends a Pomodoro block. A session you
/// started yourself is left alone.
pub fn from_pomodoro(until: Option<i64>) {
    let mut g = lock(&SESSION);
    if g.as_ref().is_some_and(|s| !s.pomodoro) {
        return;
    }
    *g = until.map(|end| Session { ends_at: end, goal: String::new(), list: lock(&LIST).clone(), pomodoro: true });
}

const BROWSERS: [&str; 11] = ["chrome", "msedge", "firefox", "brave", "opera", "opera_gx", "vivaldi", "arc", "zen", "librewolf", "floorp"];

/// The block-list entry this window matches, if any. `exe` is the program's file name without ".exe".
pub fn blocked(list: &[String], exe: &str, title: &str) -> Option<String> {
    let exe = exe.to_lowercase();
    let title = title.to_lowercase();
    let browser = BROWSERS.contains(&exe.as_str());
    let words: Vec<&str> = title.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    for entry in list {
        let e = entry.trim().trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.").trim_end_matches('/');
        if e.is_empty() {
            continue;
        }
        // Programs: "discord", "steam", "steam.exe".
        let prog = e.trim_end_matches(".exe");
        if !e.contains('.') || e.ends_with(".exe") {
            if exe == prog || (prog.len() >= 4 && exe.contains(prog)) {
                return Some(entry.clone());
            }
        }
        // Sites, by the tab title: "youtube.com" -> "youtube", "x.com" -> the word "x".
        if browser {
            let site = e.split('.').next().unwrap_or(e);
            let hit = if site.len() >= 4 { title.contains(site) } else { words.contains(&site) };
            if hit {
                return Some(entry.clone());
            }
        }
    }
    None
}

fn watch(last_notice: &mut std::time::Instant) {
    let Some(s) = active() else { return };
    let now = crate::store::now_ms();
    if s.ends_at != 0 && now >= s.ends_at {
        if !s.pomodoro {
            stop();
            super::timers::alert("Focus session done", if s.goal.is_empty() { "Nice work." } else { &s.goal });
        }
        return;
    }
    let fg = crate::win::foreground();
    if fg == 0 {
        return;
    }
    let pid = crate::win::window_pid(fg);
    if pid == std::process::id() {
        return;
    }
    let path = crate::win::process_path(pid);
    let exe = std::path::Path::new(&path).file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    if exe.eq_ignore_ascii_case("explorer") || exe.is_empty() {
        return;
    }
    let title = crate::win::title(fg);
    if let Some(entry) = blocked(&s.list, &exe, &title) {
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::*;
            let _ = ShowWindow(windows::Win32::Foundation::HWND(fg as _), SW_MINIMIZE);
        }
        if last_notice.elapsed().as_secs() >= 3 {
            *last_notice = std::time::Instant::now();
            let left = if s.ends_at == 0 { String::new() } else { format!(" · {} left", super::timers::clock(s.ends_at - now)) };
            *lock(&NOTICE) = Some(format!("{} is blocked during Focus{left}", pretty(&entry)));
            if let Some(c) = CTX.get() {
                c.request_repaint();
            }
        }
    }
}

fn pretty(entry: &str) -> String {
    let e = entry.trim_end_matches(".exe");
    let mut c = e.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Shows "… is blocked" messages from the watcher thread.
pub fn tick(app: &mut Flare) {
    if let Some(msg) = lock(&NOTICE).take() {
        app.overlay.hud(&msg);
    }
}

// ------------------------------------------------------------------ commands
pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("start-focus", "Start Focus Session", "Focus", t("Target", Tint::Purple), &["focus mode", "block", "distraction", "concentrate", "deep work"], |app, _| {
        if active().is_some() {
            app.push(status_view());
        } else {
            app.push(focus_form(app));
        }
    }));
    v.push(cmd("stop-focus", "Stop Focus Session", "Focus", t("Ban", Tint::Purple), &["end focus", "unblock"], |app, _| {
        let pomo = active().is_some_and(|s| s.pomodoro);
        if pomo {
            app.hud("Focus is on for your Pomodoro: stop the Pomodoro to end it");
        } else if stop() {
            app.hud("Focus session ended");
        } else {
            app.hud("No Focus session is running");
        }
    }));
}

fn focus_form(app: &Flare) -> View {
    let fields = vec![
        field("goal", "Goal", FieldKind::Text).ph("What are you working on? (optional)"),
        field("duration", "Duration", FieldKind::Text).ph("25m, 1h… (empty = until you stop it)"),
        field("block", "Block", FieldKind::TextArea(4)).info("Apps (discord, steam) and sites (youtube.com), separated by commas. They're minimized whenever they come to the front."),
    ];
    let v = View::form(
        "Start Focus Session",
        t("Target", Tint::Purple),
        fields,
        vec![Action::new("Start Focus", l("Play"), |app| {
            let v = form_values(app);
            let d = v.get("duration").cloned().unwrap_or_default();
            let ends_at = if d.trim().is_empty() {
                0
            } else {
                match super::timers::parse(&d) {
                    Some((ms, _)) => crate::store::now_ms() + ms,
                    None => return app.fail("Try a time like 25m or 1h, or leave it empty"),
                }
            };
            let block = v.get("block").cloned().unwrap_or_default();
            let list = split_list(&block);
            if list.is_empty() {
                return app.fail("Add at least one app or site to block");
            }
            app.set(|s| s.focus_block = block.clone());
            set_list(&block);
            let n = list.len();
            start(ends_at, v.get("goal").map(String::as_str).unwrap_or(""), list);
            app.pop_to_root(true);
            let how_long = if ends_at == 0 { "until you stop it".to_string() } else { format!("for {}", super::timers::duration_text(ends_at - crate::store::now_ms())) };
            app.hud(format!("Focus on {how_long} · {n} blocked"));
        })],
    );
    let list = if app.s.focus_block.trim().is_empty() { DEFAULT_LIST.to_string() } else { app.s.focus_block.clone() };
    prefill(v, &[("duration", "25m".into()), ("block", list)])
}

fn status_view() -> View {
    View::list("focus-status", "Focus Session", t("Target", Tint::Purple)).loader(|_, _, _| {
        let Some(s) = active() else { return vec![] };
        let left = if s.ends_at == 0 { "Until you stop it".to_string() } else { format!("{} left", super::timers::clock(s.ends_at - crate::store::now_ms())) };
        let title = if s.goal.is_empty() { "Focusing".to_string() } else { s.goal.clone() };
        let mut it = Item::new("focus", title).sub(format!("Blocking {}", s.list.join(", "))).icon(t("Target", Tint::Purple)).acc(Acc::Tag(left));
        if s.pomodoro {
            it.actions.push(Action::new("Stop Pomodoro", l("CircleStop"), |app| super::timers::stop_pomodoro(app)).danger());
        } else {
            it.actions.push(Action::new("Stop Focus Session", l("CircleStop"), |app| {
                stop();
                app.pop_to_root(true);
                app.hud("Focus session ended");
            }).danger());
            if s.ends_at != 0 {
                it.actions.push(Action::new("Add 10 Minutes", l("Plus"), |app| {
                    if let Some(x) = lock(&SESSION).as_mut() {
                        x.ends_at += 10 * 60_000;
                    }
                    save();
                    app.ok("Added 10 minutes");
                }).key("ctrl+t"));
            }
        }
        vec![section("", vec![it])]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches() {
        let list = split_list(DEFAULT_LIST);
        assert_eq!(blocked(&list, "chrome", "Funny cats - YouTube - Google Chrome").as_deref(), Some("youtube.com"));
        assert_eq!(blocked(&list, "msedge", "Home / X - Microsoft Edge").as_deref(), Some("x.com"));
        assert_eq!(blocked(&list, "Discord", "#general - Discord").as_deref(), Some("discord"));
        assert_eq!(blocked(&list, "steamwebhelper", "Steam").as_deref(), Some("steam"));
        assert_eq!(blocked(&list, "Code", "main.rs - flare - Visual Studio Code"), None);
        assert_eq!(blocked(&list, "chrome", "Rust docs - Google Chrome"), None);
        // A site name in a non-browser window title isn't blocked.
        assert_eq!(blocked(&list, "notepad", "youtube ideas.txt - Notepad"), None);
        // "x" only matches as a whole word.
        assert_eq!(blocked(&list, "chrome", "Max Verstappen - Google Chrome"), None);
    }
}
