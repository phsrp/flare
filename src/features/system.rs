//! System commands, window layouts, window switcher, processes, Windows settings pages.
use super::*;
use crate::win::{self, R};
use std::cell::RefCell;
use std::collections::HashMap;

const SYSTEM: [(&str, &str, &str, Tint, &[&str], bool); 24] = [
    ("lock", "Lock Screen", "Lock", Tint::Gray, &["lock computer"], false),
    ("sleep", "Sleep", "Moon", Tint::Indigo, &["suspend"], false),
    ("hibernate", "Hibernate", "Moon", Tint::Indigo, &[], false),
    ("restart", "Restart", "RotateCcw", Tint::Orange, &["reboot"], true),
    ("shutdown", "Shut Down", "Power", Tint::Red, &["power off", "turn off"], true),
    ("logout", "Log Out", "LogOut", Tint::Orange, &["sign out"], true),
    ("emptyTrash", "Empty Recycle Bin", "Trash2", Tint::Red, &["trash", "empty trash"], true),
    ("openTrash", "Open Recycle Bin", "Trash", Tint::Gray, &["trash"], false),
    ("startMenu", "Open Start Menu", "LayoutGrid", Tint::Blue, &["windows start"], false),
    ("toggleDarkMode", "Toggle System Appearance", "SunMoon", Tint::Indigo, &["dark mode", "light mode", "theme"], false),
    ("toggleHiddenFiles", "Toggle Hidden Files", "EyeOff", Tint::Gray, &["show hidden"], false),
    ("mute", "Toggle Mute", "VolumeX", Tint::Pink, &["volume", "sound"], false),
    ("volumeUp", "Volume Up", "Volume2", Tint::Pink, &["sound louder"], false),
    ("volumeDown", "Volume Down", "Volume1", Tint::Pink, &["sound quieter"], false),
    ("playPause", "Play / Pause Media", "Play", Tint::Green, &["music", "pause"], false),
    ("nextTrack", "Next Track", "SkipForward", Tint::Green, &["music", "skip"], false),
    ("prevTrack", "Previous Track", "SkipBack", Tint::Green, &["music"], false),
    ("hideDesktopIcons", "Hide Desktop Icons", "EyeOff", Tint::Blue, &["show desktop icons", "toggle desktop icons", "clean desktop"], false),
    ("showDesktop", "Show Desktop", "Monitor", Tint::Blue, &["minimize all"], false),
    ("turnOffDisplay", "Turn Off Display", "MonitorOff", Tint::Gray, &["screen off"], false),
    ("oledSaver", "OLED Screen Saver", "MonitorOff", Tint::Purple, &["screensaver", "screen saver", "oled", "burn in", "black screen", "clock"], false),
    ("screenSaver", "Start Screen Saver", "MonitorPlay", Tint::Gray, &[], false),
    ("taskManager", "Open Task Manager", "Activity", Tint::Green, &["processes"], false),
    ("flushDns", "Flush DNS Cache", "Network", Tint::Teal, &["dns"], false),
];

const LAYOUTS: [(&str, &str, &str); 33] = [
    ("leftHalf", "Left Half", "PanelLeft"), ("rightHalf", "Right Half", "PanelRight"), ("topHalf", "Top Half", "PanelTop"),
    ("bottomHalf", "Bottom Half", "PanelBottom"), ("centerHalf", "Center Half", "Columns3"), ("topLeft", "Top Left Quarter", "Grid2x2"),
    ("topRight", "Top Right Quarter", "Grid2x2"), ("bottomLeft", "Bottom Left Quarter", "Grid2x2"), ("bottomRight", "Bottom Right Quarter", "Grid2x2"),
    ("firstThird", "First Third", "Columns3"), ("centerThird", "Center Third", "Columns3"), ("lastThird", "Last Third", "Columns3"),
    ("firstTwoThirds", "First Two Thirds", "Columns2"), ("lastTwoThirds", "Last Two Thirds", "Columns2"), ("firstFourth", "First Fourth", "Columns4"),
    ("lastFourth", "Last Fourth", "Columns4"), ("maximize", "Maximize", "Maximize"), ("almostMaximize", "Almost Maximize", "Expand"),
    ("maximizeHeight", "Maximize Height", "MoveVertical"), ("maximizeWidth", "Maximize Width", "MoveHorizontal"), ("reasonableSize", "Reasonable Size", "Square"),
    ("center", "Center", "AlignCenter"), ("makeLarger", "Make Larger", "ZoomIn"), ("makeSmaller", "Make Smaller", "ZoomOut"),
    ("moveUp", "Move Up", "ArrowUp"), ("moveDown", "Move Down", "ArrowDown"), ("moveLeft", "Move Left", "ArrowLeft"), ("moveRight", "Move Right", "ArrowRight"),
    ("nextDisplay", "Next Display", "MonitorUp"), ("previousDisplay", "Previous Display", "MonitorDown"), ("restore", "Restore", "Undo2"),
    ("minimize", "Minimize", "Minimize2"), ("close", "Close Window", "X"),
];

const SETTINGS_PAGES: [(&str, &str); 51] = [
    ("Display", "ms-settings:display"), ("Sound", "ms-settings:sound"), ("Notifications", "ms-settings:notifications"),
    ("Focus Assist / Do Not Disturb", "ms-settings:quiethours"), ("Power & Battery", "ms-settings:powersleep"),
    ("Storage", "ms-settings:storagesense"), ("Multitasking", "ms-settings:multitasking"), ("Clipboard", "ms-settings:clipboard"),
    ("About this PC", "ms-settings:about"), ("Bluetooth & Devices", "ms-settings:bluetooth"), ("Printers & Scanners", "ms-settings:printers"),
    ("Mouse", "ms-settings:mousetouchpad"), ("Touchpad", "ms-settings:devices-touchpad"), ("Wi-Fi", "ms-settings:network-wifi"),
    ("Ethernet", "ms-settings:network-ethernet"), ("VPN", "ms-settings:network-vpn"), ("Proxy", "ms-settings:network-proxy"),
    ("Personalization", "ms-settings:personalization"), ("Background", "ms-settings:personalization-background"),
    ("Colors", "ms-settings:colors"), ("Themes", "ms-settings:themes"), ("Lock Screen", "ms-settings:lockscreen"),
    ("Taskbar", "ms-settings:taskbar"), ("Start", "ms-settings:personalization-start"), ("Fonts", "ms-settings:fonts"),
    ("Installed Apps", "ms-settings:appsfeatures"), ("Default Apps", "ms-settings:defaultapps"), ("Startup Apps", "ms-settings:startupapps"),
    ("Accounts", "ms-settings:yourinfo"), ("Sign-in Options", "ms-settings:signinoptions"), ("Date & Time", "ms-settings:dateandtime"),
    ("Language & Region", "ms-settings:regionlanguage"), ("Typing", "ms-settings:typing"), ("Gaming", "ms-settings:gaming-gamebar"),
    ("Accessibility", "ms-settings:easeofaccess"), ("Privacy & Security", "ms-settings:privacy"), ("Windows Security", "windowsdefender:"),
    ("Windows Update", "ms-settings:windowsupdate"), ("Night Light", "ms-settings:nightlight"), ("Microphone Privacy", "ms-settings:privacy-microphone"),
    ("Camera Privacy", "ms-settings:privacy-webcam"), ("Location", "ms-settings:privacy-location"), ("Recovery", "ms-settings:recovery"),
    ("Developer Settings", "ms-settings:developers"), ("Control Panel", "control.exe"), ("Device Manager", "devmgmt.msc"),
    ("Disk Management", "diskmgmt.msc"), ("Services", "services.msc"), ("Event Viewer", "eventvwr.msc"), ("Registry Editor", "regedit.exe"),
    ("Environment Variables", "rundll32.exe sysdm.cpl,EditEnvironmentVariables"),
];

pub fn commands(v: &mut Vec<Command>) {
    for (id, title, icon, tint, kw, confirm) in SYSTEM {
        v.push(cmd(&format!("system:{id}"), title, "System", t(icon, tint), kw, move |app, _| {
            if confirm {
                let msg = if id == "emptyTrash" { "Files in the Recycle Bin are permanently deleted." } else { "Unsaved work in open apps may be lost." };
                app.confirm(&format!("{title}?"), msg, title, true, move |app| run_system(app, id));
            } else {
                run_system(app, id);
            }
        }));
    }
    v.push(cmd("ip-address", "Show IP Address", "System", t("Network", Tint::Teal), &["network", "local ip"], |app, _| {
        let ip = local_ips();
        let msg = format!("Copied {ip}");
        app.copy(&ip, &msg);
    }));
    for (id, title, icon) in LAYOUTS {
        v.push(cmd(&format!("wm:{id}"), title, "Window Management", t(icon, Tint::Indigo), &["window", "snap", "resize"], move |app, _| {
            let target = app.prev_hwnd;
            app.hide_now();
            layout(app, target, id);
        }));
    }
    v.push(cmd("switch-windows", "Switch Windows", "Window Management", t("AppWindow", Tint::Indigo), &["alt tab", "focus", "windows"], |app, _| app.push(windows_view())));
    v.push(cmd("kill-process", "Kill Process", "System", t("Cpu", Tint::Red), &["task manager", "quit app", "end task", "force quit"], |app, _| app.push(process_view())));
    v.push(cmd("windows-settings", "Search Windows Settings", "System", t("Settings2", Tint::Gray), &["control panel", "preferences", "ms-settings"], |app, _| app.push(settings_pages_view())));
}

fn local_ips() -> String {
    // The address used for outgoing traffic (no packets are sent by a UDP connect).
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok();
    let ip = sock.and_then(|s| s.connect("1.1.1.1:80").ok().and_then(|_| s.local_addr().ok())).map(|a| a.ip().to_string());
    ip.unwrap_or_else(|| "No network".into())
}

pub fn run_system(app: &mut Flare, id: &str) {
    use windows::Win32::System::Power::SetSuspendState;
    use windows::Win32::System::Shutdown::LockWorkStation;
    use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
    app.hide();
    match id {
        "lock" => unsafe {
            let _ = LockWorkStation();
        },
        "sleep" | "hibernate" => {
            let hib = id == "hibernate";
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                unsafe {
                    let _ = SetSuspendState(hib, false, false);
                }
            });
        }
        "restart" => {
            let _ = win::hidden("shutdown").args(["/r", "/t", "0"]).spawn();
        }
        "shutdown" => {
            let _ = win::hidden("shutdown").args(["/s", "/t", "0"]).spawn();
        }
        "logout" => {
            let _ = win::hidden("shutdown").args(["/l"]).spawn();
        }
        "emptyTrash" => {
            let r = unsafe { SHEmptyRecycleBinW(None, windows::core::PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) };
            app.overlay.hud(if r.is_ok() { "Recycle Bin emptied" } else { "Recycle Bin is already empty" });
        }
        "openTrash" => {
            let _ = std::process::Command::new("explorer.exe").arg("shell:RecycleBinFolder").spawn();
        }
        "startMenu" => {
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(150));
                win::combo(&[0x11], 0x1B);
            });
        }
        "toggleDarkMode" => {
            let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
            let light = win::reg_dword(key, "AppsUseLightTheme").unwrap_or(0) == 1;
            let v = if light { 0 } else { 1 };
            win::reg_set_dword(key, "AppsUseLightTheme", v);
            win::reg_set_dword(key, "SystemUsesLightTheme", v);
            broadcast_setting_change();
            app.overlay.hud(if light { "Dark mode on" } else { "Light mode on" });
            app.retheme();
        }
        "toggleHiddenFiles" => {
            let key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
            let shown = win::reg_dword(key, "Hidden").unwrap_or(2) == 1;
            win::reg_set_dword(key, "Hidden", if shown { 2 } else { 1 });
            broadcast_setting_change();
            app.overlay.hud(if shown { "Hidden files hidden (refresh Explorer)" } else { "Hidden files shown (refresh Explorer)" });
        }
        // A toggle: run it again to bring the icons back. Windows remembers the choice after a restart.
        "hideDesktopIcons" => match win::desktop_icons_visible() {
            Some(shown) if win::set_desktop_icons(!shown) => app.overlay.hud(if shown { "Desktop icons hidden" } else { "Desktop icons shown" }),
            _ => app.fail("Couldn't find the desktop icons"),
        },
        "mute" => win::tap(0xAD),
        "volumeUp" => (0..5).for_each(|_| win::tap(0xAF)),
        "volumeDown" => (0..5).for_each(|_| win::tap(0xAE)),
        "playPause" => win::tap(0xB3),
        "nextTrack" => win::tap(0xB0),
        "prevTrack" => win::tap(0xB1),
        "showDesktop" => {
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(150));
                win::combo(&[0x5B], 0x44); // Win+D
            });
        }
        "turnOffDisplay" => {
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(400));
                unsafe {
                    use windows::Win32::Foundation::*;
                    use windows::Win32::UI::WindowsAndMessaging::*;
                    let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2), SMTO_ABORTIFHUNG, 500, None);
                }
            });
        }
        "oledSaver" => crate::oled::start(),
        "screenSaver" => {
            let windir = std::env::var("windir").unwrap_or_else(|_| r"C:\Windows".into());
            let _ = std::process::Command::new(format!(r"{windir}\System32\scrnsave.scr")).arg("/s").spawn();
        }
        "taskManager" => {
            win::open("taskmgr.exe");
        }
        "flushDns" => {
            let ok = win::hidden("ipconfig").arg("/flushdns").status().is_ok_and(|s| s.success());
            app.overlay.hud(if ok { "DNS cache flushed" } else { "Couldn't flush DNS" });
        }
        _ => {}
    }
}

fn broadcast_setting_change() {
    use windows::Win32::Foundation::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let s = win::wide("ImmersiveColorSet");
    unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(s.as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
    }
}

// ------------------------------------------------------------------ window layouts
thread_local! {
    static RESTORE: RefCell<HashMap<isize, R>> = RefCell::new(HashMap::new());
}

fn grow(a: R, r: R, dir: f32) -> R {
    let dx = a.w as f32 * 0.05 * dir;
    let dy = a.h as f32 * 0.05 * dir;
    let x = (a.x as f32).max(r.x as f32 - dx);
    let y = (a.y as f32).max(r.y as f32 - dy);
    R { x: x as i32, y: y as i32, w: (a.w as f32).min((r.w as f32 + dx * 2.0).max(200.0)) as i32, h: (a.h as f32).min((r.h as f32 + dy * 2.0).max(150.0)) as i32 }
}

fn target_rect(name: &str, a: R, r: R) -> Option<R> {
    let (x, y, w, h) = (a.x as f32, a.y as f32, a.w as f32, a.h as f32);
    let f = |x: f32, y: f32, w: f32, h: f32| Some(R { x: x.round() as i32, y: y.round() as i32, w: w.round() as i32, h: h.round() as i32 });
    match name {
        "leftHalf" => f(x, y, w / 2.0, h),
        "rightHalf" => f(x + w / 2.0, y, w / 2.0, h),
        "topHalf" => f(x, y, w, h / 2.0),
        "bottomHalf" => f(x, y + h / 2.0, w, h / 2.0),
        "centerHalf" => f(x + w / 4.0, y, w / 2.0, h),
        "topLeft" => f(x, y, w / 2.0, h / 2.0),
        "topRight" => f(x + w / 2.0, y, w / 2.0, h / 2.0),
        "bottomLeft" => f(x, y + h / 2.0, w / 2.0, h / 2.0),
        "bottomRight" => f(x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0),
        "firstThird" => f(x, y, w / 3.0, h),
        "centerThird" => f(x + w / 3.0, y, w / 3.0, h),
        "lastThird" => f(x + 2.0 * w / 3.0, y, w / 3.0, h),
        "firstTwoThirds" => f(x, y, 2.0 * w / 3.0, h),
        "lastTwoThirds" => f(x + w / 3.0, y, 2.0 * w / 3.0, h),
        "firstFourth" => f(x, y, w / 4.0, h),
        "lastFourth" => f(x + 3.0 * w / 4.0, y, w / 4.0, h),
        "maximize" => Some(a),
        "almostMaximize" => f(x + w * 0.05, y + h * 0.05, w * 0.9, h * 0.9),
        "maximizeHeight" => Some(R { x: r.x, y: a.y, w: r.w, h: a.h }),
        "maximizeWidth" => Some(R { x: a.x, y: r.y, w: a.w, h: r.h }),
        "reasonableSize" => f(x + w * 0.2, y + h * 0.15, w * 0.6, h * 0.7),
        "center" => Some(R { x: a.x + (a.w - r.w) / 2, y: a.y + (a.h - r.h) / 2, w: r.w, h: r.h }),
        "makeLarger" => Some(grow(a, r, 1.0)),
        "makeSmaller" => Some(grow(a, r, -1.0)),
        "moveUp" => Some(R { y: a.y, ..r }),
        "moveDown" => Some(R { y: a.y + a.h - r.h, ..r }),
        "moveLeft" => Some(R { x: a.x, ..r }),
        "moveRight" => Some(R { x: a.x + a.w - r.w, ..r }),
        _ => None,
    }
}

/// Arrange a window (the one you were in before Flare).
pub fn layout(app: &mut Flare, hwnd: isize, name: &str) {
    if hwnd == 0 || hwnd == app.hwnd || !win::is_window(hwnd) {
        app.overlay.hud("No window to arrange");
        return;
    }
    match name {
        "minimize" => return win::show(hwnd, 6),
        "close" => return win::close_window(hwnd),
        "restore" => {
            match RESTORE.with(|m| m.borrow_mut().remove(&hwnd)) {
                Some(r) => {
                    win::place(hwnd, r);
                }
                None => win::show(hwnd, 9),
            }
            return;
        }
        _ => {}
    }
    let r = win::visible_rect(hwnd);
    let (work, _) = win::monitor_of(hwnd);
    if name == "nextDisplay" || name == "previousDisplay" {
        let mut mons: Vec<R> = win::monitors().into_iter().map(|m| m.0).collect();
        if mons.len() < 2 {
            app.overlay.hud("Only one display");
            return;
        }
        mons.sort_by_key(|m| (m.x, m.y));
        let i = mons.iter().position(|m| m.x == work.x && m.y == work.y).unwrap_or(0);
        let n = mons.len();
        let to = mons[if name == "nextDisplay" { (i + 1) % n } else { (i + n - 1) % n }];
        let fx = (r.x - work.x) as f32 / work.w as f32;
        let fy = (r.y - work.y) as f32 / work.h as f32;
        let fw = r.w as f32 / work.w as f32;
        let fh = r.h as f32 / work.h as f32;
        RESTORE.with(|m| m.borrow_mut().insert(hwnd, r));
        win::place(hwnd, R { x: to.x + (fx * to.w as f32) as i32, y: to.y + (fy * to.h as f32) as i32, w: (fw * to.w as f32) as i32, h: (fh * to.h as f32) as i32 });
        return;
    }
    let Some(target) = target_rect(name, work, r) else {
        app.fail("Unknown layout");
        return;
    };
    RESTORE.with(|m| {
        m.borrow_mut().entry(hwnd).or_insert(r);
    });
    win::place(hwnd, target);
}

// ------------------------------------------------------------------ window switcher
fn windows_view() -> View {
    View::list("windows", "Switch Windows", t("AppWindow", Tint::Indigo)).ph("Search open windows…").loader(|_app, _, _| {
        let wins = win::list_windows();
        let items: Vec<Item> = wins
            .iter()
            .map(|w| {
                let exe = win::exe_name(&w.path).trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
                let mut it = Item::new(w.hwnd.to_string(), &w.title).sub(&exe).icon(if w.path.is_empty() { Icon::Plain(l("AppWindow")) } else { Icon::File(w.path.clone()) });
                it.keywords.push(exe.clone());
                if w.minimized {
                    it.acc.push(Acc::Text("Minimized".into()));
                }
                let h = w.hwnd;
                it.actions.push(Action::new("Switch to Window", l("AppWindow"), move |app| {
                    app.hide_now();
                    if win::is_window(h) {
                        unsafe {
                            if windows::Win32::UI::WindowsAndMessaging::IsIconic(win::hwnd(h)).as_bool() {
                                win::show(h, 9);
                            }
                        }
                        win::focus(h);
                    }
                }));
                it.actions.push(Action::new("Close Window", l("X"), move |app| {
                    win::close_window(h);
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    app.refresh();
                }).danger().key("ctrl+w"));
                let title = w.title.clone();
                it.actions.push(Action::new("Copy Title", l("Copy"), move |app| app.copy(&title, "Copied to Clipboard")).key("ctrl+shift+c"));
                it
            })
            .collect();
        vec![section(format!("{} windows", items.len()), items)]
    })
}

// ------------------------------------------------------------------ processes
pub struct Proc {
    pub pid: u32,
    pub name: String,
    pub path: String,
    pub mem: u64,
}

pub fn processes() -> Vec<Proc> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut out = vec![];
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let pid = e.th32ProcessID;
            if pid > 4 {
                let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
                let name = String::from_utf16_lossy(&e.szExeFile[..n]);
                let mut mem = 0u64;
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let mut pmc = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
                    if GetProcessMemoryInfo(h, &mut pmc, pmc.cb).is_ok() {
                        mem = pmc.WorkingSetSize as u64;
                    }
                    let _ = CloseHandle(h);
                }
                out.push(Proc { pid, name: name.trim_end_matches(".exe").to_string(), path: win::process_path(pid), mem });
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn kill(pid: u32) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) else { return false };
        let ok = TerminateProcess(h, 1).is_ok();
        let _ = CloseHandle(h);
        ok
    }
}

fn process_view() -> View {
    View::list("processes", "Kill Process", t("Cpu", Tint::Red)).ph("Search processes…").loader(|_app, _, _| {
        let mut groups: Vec<(String, Vec<u32>, String, u64)> = vec![];
        for p in processes() {
            match groups.iter_mut().find(|g| g.0 == p.name) {
                Some(g) => {
                    g.1.push(p.pid);
                    g.3 += p.mem;
                    if g.2.is_empty() {
                        g.2 = p.path;
                    }
                }
                None => groups.push((p.name, vec![p.pid], p.path, p.mem)),
            }
        }
        groups.sort_by(|a, b| b.3.cmp(&a.3));
        let items: Vec<Item> = groups
            .into_iter()
            .map(|(name, pids, path, mem)| {
                let sub = if pids.len() > 1 { format!("{} processes", pids.len()) } else { format!("PID {}", pids[0]) };
                let mut it = Item::new(&name, &name).sub(sub).icon(if path.is_empty() { Icon::Plain(l("Cpu")) } else { Icon::File(path.clone()) });
                it.acc.push(Acc::Text(bytes(mem)));
                let (n, ps) = (name.clone(), pids.clone());
                it.actions.push(Action::new("Kill Process", l("X"), move |app| {
                    let (n, ps) = (n.clone(), ps.clone());
                    app.confirm(&format!("Kill {n}?"), &format!("Ends {} process(es). Unsaved work will be lost.", ps.len()), "Kill", true, move |app| {
                        let killed = ps.iter().filter(|p| kill(**p)).count();
                        if killed > 0 {
                            app.ok(format!("Killed {n}"));
                        } else {
                            app.fail(format!("Couldn't kill {n} (may need administrator)"));
                        }
                        app.refresh();
                    });
                }).danger());
                if !path.is_empty() {
                    let p = path.clone();
                    it.actions.push(Action::new("Show in Explorer", l("Folder"), move |app| {
                        win::reveal(&p);
                        app.hide();
                    }));
                }
                let pid_text = pids.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ");
                it.actions.push(Action::new("Copy PID", l("Copy"), move |app| app.copy(&pid_text, "Copied to Clipboard")).key("ctrl+shift+c"));
                it.actions.push(Action::new("Refresh", l("RefreshCw"), |app| app.refresh()).key("ctrl+r"));
                it
            })
            .collect();
        vec![section(format!("{} apps", items.len()), items)]
    })
}

// ------------------------------------------------------------------ Windows settings pages
fn open_setting(target: &str) {
    if target.contains(':') && !target.contains(".exe") {
        win::open(target);
    } else if target.ends_with(".msc") {
        win::shell_open("mmc.exe", Some(target), None);
    } else if let Some((exe, args)) = target.split_once(' ') {
        win::shell_open(exe, Some(args), None);
    } else {
        win::open(target);
    }
}

fn settings_pages_view() -> View {
    View::list("win-settings", "Windows Settings", t("Settings2", Tint::Gray)).loader(|_, _, _| {
        vec![section(
            "",
            SETTINGS_PAGES
                .iter()
                .map(|(title, target)| {
                    let tg = target.to_string();
                    Item::new(*target, *title).sub(*target).icon(Icon::Plain(l("Settings"))).act(Action::new("Open", l("ArrowUpRight"), move |app| {
                        open_setting(&tg);
                        app.hide();
                    }))
                })
                .collect(),
        )]
    })
}

/// Start Flare when you sign in to Windows.
pub fn set_launch_at_login(on: bool) {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Run";
    if on {
        if let Ok(exe) = std::env::current_exe() {
            win::reg_set_string(key, "Flare", Some(&format!("\"{}\"", exe.display())));
        }
    } else if win::reg_dword(key, "Flare").is_none() {
        win::reg_set_string(key, "Flare", None);
    }
}
