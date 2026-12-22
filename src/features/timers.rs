//! Timers and Pomodoro. They run on their own thread, so they go off on time whether or not Flare is
//! open, and they're saved, so they survive restarting Flare (or the PC, if it's back before they end).
use super::*;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Timer {
    pub id: String,
    pub name: String,
    pub total_ms: i64,
    /// When it goes off (ms since 1970). Ignored while paused.
    pub ends_at: i64,
    /// Time left when paused.
    pub paused_left: Option<i64>,
}

#[derive(Clone, Copy, Serialize, Deserialize, Default, Debug, PartialEq)]
pub enum Phase {
    #[default]
    Work,
    ShortBreak,
    LongBreak,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Pomodoro {
    pub phase: Phase,
    /// Work sessions finished so far.
    pub done: u32,
    pub ends_at: i64,
    pub paused_left: Option<i64>,
    pub work_min: u32,
    pub short_min: u32,
    pub long_min: u32,
    /// Block distractions (Focus mode) during work sessions.
    pub block: bool,
}
impl Default for Pomodoro {
    fn default() -> Self {
        Pomodoro { phase: Phase::Work, done: 0, ends_at: 0, paused_left: None, work_min: 25, short_min: 5, long_min: 15, block: true }
    }
}
impl Pomodoro {
    fn minutes(&self, p: Phase) -> u32 {
        match p {
            Phase::Work => self.work_min,
            Phase::ShortBreak => self.short_min,
            Phase::LongBreak => self.long_min,
        }
    }
    /// The phase after this one: a long break after every 4th work session.
    pub fn next(&self) -> (Phase, u32) {
        match self.phase {
            Phase::Work => {
                let done = self.done + 1;
                (if done % 4 == 0 { Phase::LongBreak } else { Phase::ShortBreak }, done)
            }
            _ => (Phase::Work, self.done),
        }
    }
    pub fn label(&self) -> String {
        match self.phase {
            Phase::Work => format!("Focus {} of 4", self.done % 4 + 1),
            Phase::ShortBreak => "Short break".into(),
            Phase::LongBreak => "Long break".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    timers: Vec<Timer>,
    pomodoro: Option<Pomodoro>,
}

static STATE: Mutex<Option<Saved>> = Mutex::new(None);
static CTX: OnceLock<egui::Context> = OnceLock::new();

fn with<R>(f: impl FnOnce(&mut Saved) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(|| crate::store::load("timers"));
    f(s)
}
fn save(s: &Saved) {
    crate::store::save("timers", s);
}
fn now() -> i64 {
    crate::store::now_ms()
}

pub fn init(app: &mut Flare) {
    let _ = CTX.set(app.ctx.clone());
    // Something that ended while Flare was closed goes off now.
    with(|_| {});
    let _ = std::thread::Builder::new().name("flare-timers".into()).spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_millis(400));
        check();
    });
    // Pick Focus blocking back up for a Pomodoro work session that's still running.
    if let Some(p) = pomodoro() {
        if p.block && p.phase == Phase::Work && p.paused_left.is_none() {
            super::focus::from_pomodoro(Some(p.ends_at));
        }
    }
}

fn check() {
    let t = now();
    let mut fired: Vec<(String, String)> = vec![];
    let mut focus_change: Option<Option<i64>> = None;
    with(|s| {
        let before = s.timers.len();
        s.timers.retain(|x| {
            let due = x.paused_left.is_none() && x.ends_at <= t;
            if due {
                let name = if x.name.is_empty() { "Timer".to_string() } else { x.name.clone() };
                fired.push((format!("{name} is done"), format!("{} timer", duration_text(x.total_ms))));
            }
            !due
        });
        let mut changed = s.timers.len() != before;
        if let Some(p) = s.pomodoro.as_mut() {
            if p.paused_left.is_none() && p.ends_at <= t {
                let (phase, done) = p.next();
                let msg = match phase {
                    Phase::Work => ("Break's over".to_string(), format!("Time to focus for {} minutes.", p.work_min)),
                    Phase::ShortBreak => ("Nice work!".to_string(), format!("Take a {}-minute break.", p.short_min)),
                    Phase::LongBreak => ("4 sessions done!".to_string(), format!("Take a longer {}-minute break.", p.long_min)),
                };
                fired.push(msg);
                p.phase = phase;
                p.done = done;
                p.ends_at = t + p.minutes(phase) as i64 * 60_000;
                if p.block {
                    focus_change = Some(if phase == Phase::Work { Some(p.ends_at) } else { None });
                }
                changed = true;
            }
        }
        if changed {
            save(s);
        }
    });
    if let Some(f) = focus_change {
        super::focus::from_pomodoro(f);
    }
    for (title, body) in fired {
        alert(&title, &body);
    }
}

/// A Windows notification with a sound.
pub fn alert(title: &str, body: &str) {
    crate::service::send(crate::service::Cmd::Notify { title: title.into(), body: body.into() });
    let windir = std::env::var("windir").unwrap_or_else(|_| r"C:\Windows".into());
    let wav = crate::win::wide(&format!(r"{windir}\Media\Alarm01.wav"));
    unsafe {
        use windows::Win32::Media::Audio::*;
        let _ = PlaySoundW(windows::core::PCWSTR(wav.as_ptr()), None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT);
    }
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}

// ------------------------------------------------------------------ parsing and text
/// "5m", "1h 30m", "90s", "1:30", "25" (minutes), "10 min tea" -> (ms, name).
pub fn parse(input: &str) -> Option<(i64, String)> {
    let s = input.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    let mut ms: i64 = 0;
    let mut name: Vec<&str> = vec![];
    let orig: Vec<&str> = input.split_whitespace().collect();
    let words: Vec<&str> = s.split_whitespace().collect();
    let mut i = 0;
    let mut any = false;
    while i < words.len() {
        let w = words[i];
        // 1:30 or 1:00:00
        if w.contains(':') && w.split(':').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) && !any {
            let parts: Vec<i64> = w.split(':').filter_map(|p| p.parse().ok()).collect();
            ms += match parts.as_slice() {
                [m, s] => (m * 60 + s) * 1000,
                [h, m, s] => (h * 3600 + m * 60 + s) * 1000,
                _ => return None,
            };
            any = true;
            i += 1;
            continue;
        }
        // Number, maybe glued to a unit ("5m", "1h30m") or followed by one ("5 min").
        let mut rest = w;
        let mut used = false;
        while !rest.is_empty() && rest.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '.') {
            let n_len = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
            let n: f64 = rest[..n_len].parse().ok()?;
            rest = &rest[n_len..];
            let u_len = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
            let mut unit = &rest[..u_len];
            rest = &rest[u_len..];
            if unit.is_empty() && rest.is_empty() && i + 1 < words.len() && unit_ms(words[i + 1]).is_some() {
                i += 1;
                unit = words[i];
            }
            let per = if unit.is_empty() { Some(60_000) } else { unit_ms(unit) };
            let Some(per) = per else { return None };
            ms += (n * per as f64) as i64;
            used = true;
            any = true;
        }
        if !used {
            if !any {
                return None; // has to start with a time
            }
            name.push(orig[i]);
        }
        i += 1;
    }
    (any && ms >= 1000 && ms <= 7 * 24 * 3_600_000).then(|| (ms, name.join(" ")))
}

fn unit_ms(u: &str) -> Option<i64> {
    match u {
        "s" | "sec" | "secs" | "second" | "seconds" => Some(1000),
        "m" | "min" | "mins" | "minute" | "minutes" => Some(60_000),
        "h" | "hr" | "hrs" | "hour" | "hours" => Some(3_600_000),
        _ => None,
    }
}

/// 90_000 -> "1 min 30 s", 3_600_000 -> "1 h".
pub fn duration_text(ms: i64) -> String {
    let s = (ms + 999) / 1000;
    let (h, m, sec) = (s / 3600, s % 3600 / 60, s % 60);
    let mut parts = vec![];
    if h > 0 {
        parts.push(format!("{h} h"));
    }
    if m > 0 {
        parts.push(format!("{m} min"));
    }
    if sec > 0 || parts.is_empty() {
        parts.push(format!("{sec} s"));
    }
    parts.join(" ")
}

/// 754_000 -> "12:34", 3_754_000 -> "1:02:34".
pub fn clock(ms: i64) -> String {
    let s = (ms.max(0) + 999) / 1000;
    let (h, m, sec) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{sec:02}") } else { format!("{m}:{sec:02}") }
}

// ------------------------------------------------------------------ actions
pub fn start_timer(app: &mut Flare, ms: i64, name: &str) {
    let t = Timer { id: crate::win::uuid(), name: name.trim().to_string(), total_ms: ms, ends_at: now() + ms, paused_left: None };
    with(|s| {
        s.timers.push(t);
        save(s);
    });
    let what = if name.trim().is_empty() { String::new() } else { format!(" for {}", name.trim()) };
    app.hud(format!("{} timer started{what}", duration_text(ms)));
}

fn stop_timer(id: &str) {
    with(|s| {
        s.timers.retain(|t| t.id != id);
        save(s);
    });
}

fn toggle_pause(id: &str) {
    let t = now();
    with(|s| {
        if let Some(x) = s.timers.iter_mut().find(|x| x.id == id) {
            match x.paused_left.take() {
                Some(left) => x.ends_at = t + left,
                None => x.paused_left = Some(x.ends_at - t),
            }
        }
        save(s);
    });
}

fn restart_timer(id: &str) {
    let t = now();
    with(|s| {
        if let Some(x) = s.timers.iter_mut().find(|x| x.id == id) {
            x.ends_at = t + x.total_ms;
            x.paused_left = None;
        }
        save(s);
    });
}

pub fn pomodoro() -> Option<Pomodoro> {
    with(|s| s.pomodoro.clone())
}

pub fn start_pomodoro(app: &mut Flare, mut p: Pomodoro) {
    p.phase = Phase::Work;
    p.done = 0;
    p.paused_left = None;
    p.ends_at = now() + p.work_min as i64 * 60_000;
    let (block, end, work) = (p.block, p.ends_at, p.work_min);
    with(|s| {
        s.pomodoro = Some(p);
        save(s);
    });
    if block {
        super::focus::from_pomodoro(Some(end));
    }
    app.hud(format!("Pomodoro started: focus for {work} minutes"));
}

pub fn stop_pomodoro(app: &mut Flare) {
    let had = with(|s| {
        let had = s.pomodoro.take().is_some();
        save(s);
        had
    });
    super::focus::from_pomodoro(None);
    app.hud(if had { "Pomodoro stopped" } else { "No Pomodoro is running" });
}

fn pause_pomodoro() {
    let t = now();
    let block_until = with(|s| {
        let p = s.pomodoro.as_mut()?;
        let r = match p.paused_left.take() {
            Some(left) => {
                p.ends_at = t + left;
                (p.block && p.phase == Phase::Work).then_some(p.ends_at)
            }
            None => {
                p.paused_left = Some(p.ends_at - t);
                None
            }
        };
        save(s);
        Some(r)
    });
    if let Some(b) = block_until {
        super::focus::from_pomodoro(b);
    }
}

/// End the current phase now and move on.
fn skip_phase() {
    with(|s| {
        if let Some(p) = s.pomodoro.as_mut() {
            p.paused_left = None;
            p.ends_at = now();
        }
    });
    check();
}

// ------------------------------------------------------------------ commands and views
pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("start-timer", "Start Timer", "Timers", t("Timer", Tint::Orange), &["countdown", "alarm", "minutes", "remind"], |app, o| {
        if let Some((ms, name)) = o.query.as_deref().and_then(parse) {
            return start_timer(app, ms, &name);
        }
        app.push(timer_form());
    }));
    v.push(cmd("timers", "Show Timers", "Timers", t("AlarmClock", Tint::Orange), &["running timers", "stop timer", "pomodoro"], |app, _| app.push(timers_view())));
    v.push(cmd("start-pomodoro", "Start Pomodoro", "Timers", t("Apple", Tint::Red), &["focus timer", "tomato", "work session", "break"], |app, _| app.push(pomodoro_form())));
    v.push(cmd("stop-pomodoro", "Stop Pomodoro", "Timers", t("CircleStop", Tint::Red), &["end pomodoro"], |app, _| stop_pomodoro(app)));
}

fn timer_form() -> View {
    let fields = vec![
        field("duration", "Duration", FieldKind::Text).ph("5m, 1h 30m, 90s or 1:30"),
        field("name", "Name", FieldKind::Text).ph("Tea (optional)"),
    ];
    View::form(
        "Start Timer",
        t("Timer", Tint::Orange),
        fields,
        vec![Action::new("Start Timer", l("Play"), |app| {
            let v = form_values(app);
            let d = v.get("duration").cloned().unwrap_or_default();
            match parse(&d) {
                Some((ms, _)) => {
                    let name = v.get("name").cloned().unwrap_or_default();
                    start_timer(app, ms, &name);
                    app.pop_to_root(true);
                }
                None => app.fail("Try a time like 5m, 1h 30m or 90s"),
            }
        })],
    )
}

fn pomodoro_form() -> View {
    let p = pomodoro().unwrap_or_default();
    let fields = vec![
        field("work", "Focus minutes", FieldKind::Text),
        field("short", "Short break", FieldKind::Text),
        field("long", "Long break", FieldKind::Text).info("A long break comes after every 4th focus session."),
        field("block", "", FieldKind::Check("Block distracting apps and sites while you focus".into())).info("Uses your Focus mode list (Start Focus Session to change it)."),
    ];
    let v = View::form(
        "Start Pomodoro",
        t("Apple", Tint::Red),
        fields,
        vec![Action::new("Start Pomodoro", l("Play"), |app| {
            let v = form_values(app);
            let num = |k: &str, d: u32| v.get(k).and_then(|x| x.trim().parse::<u32>().ok()).filter(|n| (1..=240).contains(n)).unwrap_or(d);
            let p = Pomodoro { work_min: num("work", 25), short_min: num("short", 5), long_min: num("long", 15), block: v.get("block").is_some_and(|b| b == "true"), ..Default::default() };
            start_pomodoro(app, p);
            app.pop_to_root(true);
        })],
    );
    prefill(v, &[("work", p.work_min.to_string()), ("short", p.short_min.to_string()), ("long", p.long_min.to_string()), ("block", p.block.to_string())])
}

fn timers_view() -> View {
    View::list("timers", "Timers", t("AlarmClock", Tint::Orange))
        .ph("Search timers…")
        .empty(t("Timer", Tint::Orange), "No timers running", "Type “timer 5m” in Flare, or use Start Timer.")
        .loader(|_, _, _| {
            let tnow = now();
            let (timers, pomo) = with(|s| (s.timers.clone(), s.pomodoro.clone()));
            let mut out = vec![];
            if let Some(p) = pomo {
                let left = p.paused_left.unwrap_or(p.ends_at - tnow);
                let tint = if p.phase == Phase::Work { Tint::Red } else { Tint::Green };
                let mut it = Item::new("pomodoro", format!("Pomodoro · {}", p.label()))
                    .sub(if p.paused_left.is_some() { "Paused".to_string() } else { format!("{} sessions done", p.done) })
                    .icon(t("Apple", tint))
                    .acc(Acc::Tag(clock(left)));
                it.actions.push(Action::new(if p.paused_left.is_some() { "Resume" } else { "Pause" }, l("Pause"), |app| {
                    pause_pomodoro();
                    app.ok("Done");
                }));
                it.actions.push(Action::new("Skip to Next Phase", l("SkipForward"), |app| {
                    skip_phase();
                    app.ok("Skipped");
                }).key("ctrl+n"));
                it.actions.push(Action::new("Stop Pomodoro", l("CircleStop"), |app| stop_pomodoro(app)).key("ctrl+x").danger());
                out.push(section("Pomodoro", vec![it]));
            }
            let items: Vec<Item> = timers
                .iter()
                .map(|x| {
                    let left = x.paused_left.unwrap_or(x.ends_at - tnow);
                    let title = if x.name.is_empty() { format!("{} timer", duration_text(x.total_ms)) } else { x.name.clone() };
                    let sub = if x.paused_left.is_some() { "Paused".to_string() } else { format!("Ends at {}", local_time(x.ends_at, "%H:%M")) };
                    let (a, b, c) = (x.id.clone(), x.id.clone(), x.id.clone());
                    Item::new(&x.id, title)
                        .sub(sub)
                        .icon(t("Timer", Tint::Orange))
                        .acc(Acc::Tag(clock(left)))
                        .act(Action::new("Stop Timer", l("CircleStop"), move |app| {
                            stop_timer(&a);
                            app.ok("Timer stopped");
                        }))
                        .act(Action::new(if x.paused_left.is_some() { "Resume Timer" } else { "Pause Timer" }, l("Pause"), move |app| {
                            toggle_pause(&b);
                            app.ok("Done");
                        }).key("ctrl+p"))
                        .act(Action::new("Restart Timer", l("RotateCcw"), move |app| {
                            restart_timer(&c);
                            app.ok("Timer restarted");
                        }).key("ctrl+r"))
                })
                .collect();
            if !items.is_empty() {
                out.push(section("Timers", items));
            }
            out
        })
}

/// "timer 5m tea" or "5m timer" typed in root search.
pub fn root_item(query: &str) -> Option<Item> {
    let q = query.trim();
    let lower = q.to_lowercase();
    // Keep the name's capitals (when lowercasing kept the byte length, so slicing is safe).
    let src = if lower.len() == q.len() { q } else { lower.as_str() };
    let rest = lower.strip_prefix("timer ").map(|r| src[src.len() - r.len()..].to_string()).or_else(|| lower.strip_suffix(" timer").map(|r| src[..r.len()].to_string()))?;
    let (ms, name) = parse(&rest)?;
    let title = if name.is_empty() { format!("Start a {} timer", duration_text(ms)) } else { format!("Start a {} timer for {name}", duration_text(ms)) };
    Some(Item::new("timer-root", title).sub("Timer").icon(t("Timer", Tint::Orange)).act(Action::new("Start Timer", l("Play"), move |app| start_timer(app, ms, &name))))
}

/// Keeps the Timers list counting down while it's open.
pub fn tick(app: &mut Flare) {
    if let Some(v) = app.stack.last_mut() {
        if v.id == "timers" {
            v.dirty = true;
            v.keep_selection = true;
            app.ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_times() {
        assert_eq!(parse("5m"), Some((300_000, String::new())));
        assert_eq!(parse("5"), Some((300_000, String::new())));
        assert_eq!(parse("1h 30m"), Some((5_400_000, String::new())));
        assert_eq!(parse("1h30m"), Some((5_400_000, String::new())));
        assert_eq!(parse("90s"), Some((90_000, String::new())));
        assert_eq!(parse("1:30"), Some((90_000, String::new())));
        assert_eq!(parse("10 min Tea time"), Some((600_000, "Tea time".into())));
        assert_eq!(parse("2 hours"), Some((7_200_000, String::new())));
        assert_eq!(parse("1.5h"), Some((5_400_000, String::new())));
        assert_eq!(parse("tea"), None);
        assert_eq!(parse("0"), None);
        assert_eq!(parse("5x"), None);
    }
    #[test]
    fn texts() {
        assert_eq!(duration_text(90_000), "1 min 30 s");
        assert_eq!(duration_text(3_600_000), "1 h");
        assert_eq!(clock(754_000), "12:34");
        assert_eq!(clock(3_754_000), "1:02:34");
    }
    #[test]
    fn pomodoro_cycle() {
        let mut p = Pomodoro::default();
        let mut seen = vec![];
        for _ in 0..8 {
            let (ph, done) = p.next();
            p.phase = ph;
            p.done = done;
            seen.push(ph);
        }
        use Phase::*;
        assert_eq!(seen, vec![ShortBreak, Work, ShortBreak, Work, ShortBreak, Work, LongBreak, Work]);
    }
    #[test]
    fn root_items() {
        assert!(root_item("timer 5m").is_some());
        assert_eq!(root_item("timer 10m tea").map(|i| i.title), Some("Start a 10 min timer for tea".into()));
        assert!(root_item("5m timer").is_some());
        assert!(root_item("timer").is_none());
        assert!(root_item("timers").is_none());
    }
}
