//! Update checks against GitHub releases (phsrp/flare). Checks 3 s after start; a newer flare.exe
//! downloads next to the running one and swaps in when you restart.
use super::*;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const REPO: &str = "phsrp/flare";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, PartialEq, Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Latest,
    Available,
    Downloading(u8),
    Ready,
    Error(String),
}

#[derive(Clone, Default)]
pub struct Info {
    pub status: Status,
    pub version: String,
    pub page: String,
    asset: String,
    staged: Option<PathBuf>,
}

pub struct Update {
    pub info: Arc<Mutex<Info>>,
    check_at: Option<Instant>,
    notified: bool,
}
impl Default for Update {
    fn default() -> Self {
        Update { info: Arc::new(Mutex::new(Info::default())), check_at: Some(Instant::now() + Duration::from_secs(3)), notified: false }
    }
}

fn newer(a: &str, b: &str) -> bool {
    let p = |s: &str| -> Vec<u64> { s.trim_start_matches('v').split(['.', '-']).take(3).map(|x| x.parse().unwrap_or(0)).collect() };
    p(a) > p(b)
}

fn exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).timeout_connect(Some(Duration::from_secs(15))).build().into()
}

fn set(info: &Arc<Mutex<Info>>, f: impl FnOnce(&mut Info)) {
    if let Ok(mut i) = info.lock() {
        f(&mut i)
    }
}

fn check_blocking(info: &Arc<Mutex<Info>>) {
    set(info, |i| i.status = Status::Checking);
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let mut resp = match agent().get(&url).header("Accept", "application/vnd.github+json").header("User-Agent", "Flare").call() {
        Ok(r) => r,
        Err(e) => return set(info, |i| i.status = Status::Error(format!("offline ({e})"))),
    };
    let code = resp.status().as_u16();
    if code == 404 {
        return set(info, |i| i.status = Status::Latest); // no public release yet
    }
    if code != 200 {
        return set(info, |i| i.status = Status::Error(format!("GitHub answered {code}")));
    }
    let v: serde_json::Value = match resp.body_mut().read_json() {
        Ok(v) => v,
        Err(e) => return set(info, |i| i.status = Status::Error(e.to_string())),
    };
    let tag = v["tag_name"].as_str().unwrap_or_default().trim_start_matches('v').to_string();
    let page = v["html_url"].as_str().unwrap_or_default().to_string();
    let asset = v["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("flare.exe")))
        .and_then(|a| a["browser_download_url"].as_str())
        .unwrap_or_default()
        .to_string();
    if !tag.is_empty() && newer(&tag, VERSION) {
        set(info, |i| {
            i.status = Status::Available;
            i.version = tag;
            i.page = page;
            i.asset = asset;
        });
    } else {
        set(info, |i| i.status = Status::Latest);
    }
}

fn download_blocking(info: &Arc<Mutex<Info>>) {
    let (url, version) = match info.lock() {
        Ok(i) => (i.asset.clone(), i.version.clone()),
        Err(_) => return,
    };
    let fail = |e: String| set(info, |i| i.status = Status::Error(e));
    let Some(target) = exe().map(|e| e.with_file_name(format!("flare-{version}.new.exe"))) else { return fail("can't find flare.exe".into()) };
    let resp = match agent().get(&url).header("User-Agent", "Flare").call() {
        Ok(r) if r.status().as_u16() == 200 => r,
        Ok(r) => return fail(format!("download failed ({})", r.status().as_u16())),
        Err(e) => return fail(format!("download failed ({e})")),
    };
    let total: u64 = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut file = match std::fs::File::create(&target) {
        Ok(f) => f,
        Err(e) => return fail(format!("can't write next to flare.exe ({e})")),
    };
    let mut reader = resp.into_body().into_with_config().limit(u64::MAX).reader();
    let mut buf = vec![0u8; 128 * 1024];
    let mut got = 0u64;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if file.write_all(&buf[..n]).is_err() {
                    return fail("disk write failed".into());
                }
                got += n as u64;
                if total > 0 {
                    set(info, |i| i.status = Status::Downloading((got * 100 / total) as u8));
                }
            }
            Err(e) => return fail(format!("download interrupted ({e})")),
        }
    }
    drop(file);
    if got < 100_000 {
        let _ = std::fs::remove_file(&target);
        return fail("the download looks broken".into());
    }
    set(info, |i| {
        i.status = Status::Ready;
        i.staged = Some(target);
    });
}

pub fn check(app: &mut Flare) {
    let info = app.st.update.info.clone();
    if matches!(status(app), Status::Checking | Status::Downloading(_)) {
        return;
    }
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        check_blocking(&info);
        ctx.request_repaint();
    });
}

pub fn download(app: &mut Flare) {
    let info = app.st.update.info.clone();
    let (asset, page) = info.lock().map(|i| (i.asset.clone(), i.page.clone())).unwrap_or_default();
    if asset.is_empty() {
        crate::win::open(&page);
        return;
    }
    set(&info, |i| i.status = Status::Downloading(0));
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        download_blocking(&info);
        ctx.request_repaint();
    });
}

/// Swap the downloaded exe in (Windows lets a running exe be renamed) and start it.
pub fn install(app: &mut Flare) {
    let staged = app.st.update.info.lock().ok().and_then(|i| i.staged.clone());
    let (Some(staged), Some(cur)) = (staged, exe()) else { return };
    let old = cur.with_file_name("flare.old.exe");
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(&cur, &old) {
        app.fail(format!("Couldn't update: {e}"));
        return;
    }
    if let Err(e) = std::fs::rename(&staged, &cur) {
        let _ = std::fs::rename(&old, &cur);
        app.fail(format!("Couldn't update: {e}"));
        return;
    }
    relaunch(app);
}

/// Start a fresh copy that waits for this one to exit, then quit.
pub fn relaunch(app: &mut Flare) {
    if let Some(cur) = exe() {
        let _ = std::process::Command::new(cur).arg("--after").arg(std::process::id().to_string()).spawn();
    }
    app.quit = true;
}

pub fn init(_app: &mut Flare) {
    // Leftover from the last update.
    if let Some(e) = exe() {
        let _ = std::fs::remove_file(e.with_file_name("flare.old.exe"));
    }
}

pub fn tick(app: &mut Flare) {
    if app.st.update.check_at.is_some_and(|t| Instant::now() >= t) {
        app.st.update.check_at = None;
        check(app);
    }
    if app.st.update.check_at.is_some() {
        app.ctx.request_repaint_after(Duration::from_secs(1));
    }
    let (st, version) = app.st.update.info.lock().map(|i| (i.status.clone(), i.version.clone())).unwrap_or_default();
    if st == Status::Available && !app.st.update.notified {
        app.st.update.notified = true;
        crate::service::send(crate::service::Cmd::Notify { title: format!("Flare {version} is available"), body: "Click to update. Your settings stay as they are.".into() });
    }
    if matches!(st, Status::Checking | Status::Downloading(_)) {
        app.ctx.request_repaint_after(Duration::from_millis(250));
    }
}

pub fn status(app: &Flare) -> Status {
    app.st.update.info.lock().map(|i| i.status.clone()).unwrap_or_default()
}

pub fn status_text(app: &Flare) -> String {
    let i = app.st.update.info.lock().map(|i| i.clone()).unwrap_or_default();
    match i.status {
        Status::Idle => format!("Version {VERSION}"),
        Status::Checking => format!("Version {VERSION} · checking…"),
        Status::Latest => format!("Version {VERSION} · you're up to date"),
        Status::Available => format!("Version {} is out (you have {VERSION})", i.version),
        Status::Downloading(p) => format!("Downloading {}… {p}%", i.version),
        Status::Ready => format!("Version {} is ready. Restart to finish", i.version),
        Status::Error(e) => format!("Version {VERSION} · couldn't check: {e}"),
    }
}

/// The button that fits the current state: (label, run).
pub fn primary(app: &Flare) -> Option<(&'static str, fn(&mut Flare))> {
    match status(app) {
        Status::Available => Some(("Download Update", download)),
        Status::Ready => Some(("Restart Now", install)),
        Status::Checking | Status::Downloading(_) => None,
        _ => Some(("Check Now", check)),
    }
}

pub fn notification_clicked(app: &mut Flare) {
    app.show(Some("check-updates".into()));
}

pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("check-updates", "Check for Updates", "Flare", t("RefreshCw", Tint::Gray), &["update", "version", "upgrade"], |app, _| {
        if matches!(status(app), Status::Idle | Status::Latest | Status::Error(_)) {
            check(app);
        }
        app.push(update_view());
    }));
    v.push(cmd("restart-flare", "Restart Flare", "Flare", t("RotateCcw", Tint::Gray), &["relaunch", "reload"], |app, _| relaunch(app)));
    v.push(cmd("quit-flare", "Quit Flare", "Flare", t("Power", Tint::Red), &["exit", "close"], |app, _| app.quit = true));
}

struct UpdateView;
fn update_view() -> View {
    View::custom("updates", "Updates", t("RefreshCw", Tint::Gray), Box::new(UpdateView))
}
impl Custom for UpdateView {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn wants_search(&self) -> bool {
        false
    }
    fn actions(&mut self, app: &mut Flare) -> Vec<Action> {
        let mut v = vec![];
        if let Some((label, run)) = primary(app) {
            v.push(Action::new(label, l("RefreshCw"), run));
        }
        let page = app.st.update.info.lock().map(|i| i.page.clone()).unwrap_or_default();
        if !page.is_empty() {
            v.push(Action::new("Open Release Page", l("Globe"), move |_| {
                crate::win::open(&page);
            }));
        }
        v
    }
    fn ui(&mut self, app: &mut Flare, ui: &mut egui::Ui, _q: &mut String) {
        use crate::ui::paint::*;
        let th = app.theme.clone();
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        let c = rect.center() - egui::vec2(0.0, 30.0);
        app.draw_icon(&p, egui::Rect::from_center_size(c, egui::vec2(48.0, 48.0)), &t("Zap", Tint::Red));
        text_at(&p, c + egui::vec2(0.0, 46.0), egui::Align2::CENTER_CENTER, &status_text(app), semi(15.0), th.text, rect.width() - 40.0);
        let hint = match status(app) {
            Status::Available => "Press Enter to download it. It installs when Flare restarts.",
            Status::Ready => "Press Enter to restart Flare on the new version.",
            _ => "Flare checks for a new version every time it starts.",
        };
        text_at(&p, c + egui::vec2(0.0, 70.0), egui::Align2::CENTER_CENTER, hint, font(13.0), th.text3, rect.width() - 60.0);
    }
}
