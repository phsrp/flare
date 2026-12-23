//! Small Win32 helpers. Window handles are passed around as `isize` so they can cross threads.
#![allow(clippy::missing_safety_doc)]
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, PWSTR};

pub fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect()
}
pub fn hwnd(h: isize) -> HWND {
    HWND(h as _)
}

pub fn random(buf: &mut [u8]) {
    use windows::Win32::Security::Cryptography::*;
    unsafe {
        let _ = BCryptGenRandom(None, buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG);
    }
}
pub fn uuid() -> String {
    let mut b = [0u8; 16];
    random(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

// ------------------------------------------------------------------ keyboard
pub const VK_DUMMY: u16 = 0xE8; // unassigned: makes Windows treat Win as a combo, and lets us take focus

fn key_input(vk: u16, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    // Arrow/navigation keys need the extended flag or they act like the numpad.
    if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0xA3 | 0xA5) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: FLARE_TAG } },
    }
}
/// Marks our own injected input so our hooks can ignore it.
pub const FLARE_TAG: usize = 0x464C5245; // "FLRE"

pub fn send(inputs: &[INPUT]) {
    unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    }
}
pub fn tap(vk: u16) {
    send(&[key_input(vk, false), key_input(vk, true)]);
}
/// Let go of Win with an unassigned key in between, so Windows treats it as a combo and leaves Start alone.
pub fn mask_win_up(win_vk: u16) {
    send(&[key_input(VK_DUMMY, false), key_input(VK_DUMMY, true), key_input(win_vk, true)]);
}
pub fn key_down(vk: u16) {
    send(&[key_input(vk, false)]);
}
pub fn key_up(vk: u16) {
    send(&[key_input(vk, true)]);
}
pub fn is_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}
/// Let go of modifiers still physically held from a hotkey, so a simulated Ctrl+V isn't Ctrl+Alt+V.
pub fn release_modifiers() {
    let mut ups = vec![];
    for vk in [0x12u16, 0x11, 0x10, 0x5B, 0x5C, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5] {
        if is_down(vk) {
            ups.push(key_input(vk, true));
        }
    }
    if !ups.is_empty() {
        send(&ups);
    }
}
pub fn combo(mods: &[u16], vk: u16) {
    release_modifiers();
    let mut v: Vec<INPUT> = mods.iter().map(|m| key_input(*m, false)).collect();
    v.push(key_input(vk, false));
    v.push(key_input(vk, true));
    v.extend(mods.iter().rev().map(|m| key_input(*m, true)));
    send(&v);
}
pub fn paste() {
    combo(&[0x11], 0x56);
}
pub fn copy() {
    combo(&[0x11], 0x43);
}
pub fn type_text(s: &str) {
    let mut v = vec![];
    for u in s.encode_utf16() {
        for up in [false, true] {
            v.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: u, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: FLARE_TAG },
                },
            });
        }
    }
    send(&v);
}
pub fn backspace(n: usize) {
    let mut v = vec![];
    for _ in 0..n {
        v.push(key_input(0x08, false));
        v.push(key_input(0x08, true));
    }
    send(&v);
}

// ------------------------------------------------------------------ windows
pub fn foreground() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}
pub fn is_window(h: isize) -> bool {
    h != 0 && unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}
/// Bring a window to the front. Windows only allows the process that got the last input to do this,
/// so tap an unassigned key first (no side effects in other apps).
pub fn focus(h: isize) -> bool {
    if !is_window(h) {
        return false;
    }
    unsafe {
        if IsIconic(hwnd(h)).as_bool() {
            let _ = ShowWindow(hwnd(h), SW_RESTORE);
        }
        tap(VK_DUMMY);
        if SetForegroundWindow(hwnd(h)).as_bool() {
            return true;
        }
        let fg = GetForegroundWindow();
        let a = GetWindowThreadProcessId(fg, None);
        let b = GetCurrentThreadId();
        let _ = AttachThreadInput(a, b, true);
        let ok = SetForegroundWindow(hwnd(h)).as_bool();
        let _ = BringWindowToTop(hwnd(h));
        let _ = AttachThreadInput(a, b, false);
        ok
    }
}
pub fn title(h: isize) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd(h));
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd(h), &mut buf);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}
pub fn window_pid(h: isize) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd(h), Some(&mut pid));
    }
    pid
}
pub fn process_path(pid: u32) -> String {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size).is_ok();
        let _ = CloseHandle(handle);
        if ok { String::from_utf16_lossy(&buf[..size as usize]) } else { String::new() }
    }
}
pub fn exe_name(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or("").to_string()
}

pub struct WinInfo {
    pub hwnd: isize,
    pub title: String,
    pub pid: u32,
    pub path: String,
    pub minimized: bool,
}

pub fn list_windows() -> Vec<WinInfo> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(l.0 as *mut Vec<isize>);
            out.push(h.0 as isize);
        }
        TRUE
    }
    let mut all: Vec<isize> = vec![];
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut all as *mut _ as isize));
    }
    let me = std::process::id();
    let mut out = vec![];
    for h in all {
        unsafe {
            let w = hwnd(h);
            if !IsWindowVisible(w).as_bool() {
                continue;
            }
            if GetWindow(w, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false) {
                continue;
            }
            let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW.0 != 0 {
                continue;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            if cloaked != 0 {
                continue;
            }
            let t = title(h);
            if t.is_empty() {
                continue;
            }
            let pid = window_pid(h);
            if pid == me {
                continue;
            }
            out.push(WinInfo { hwnd: h, title: t, pid, path: process_path(pid), minimized: IsIconic(w).as_bool() });
        }
    }
    out
}

pub fn close_window(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}
/// The desktop itself (Explorer's shell window), 0 if Explorer isn't running.
pub fn desktop() -> isize {
    unsafe { GetShellWindow().0 as isize }
}
/// Undo a minimize without taking the focus.
pub fn unminimize(h: isize) {
    unsafe {
        if IsIconic(hwnd(h)).as_bool() {
            let _ = ShowWindow(hwnd(h), SW_SHOWNOACTIVATE);
        }
    }
}
pub fn show(h: isize, cmd: i32) {
    unsafe {
        let _ = ShowWindow(hwnd(h), SHOW_WINDOW_CMD(cmd));
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct R {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

fn frame(h: isize) -> (RECT, RECT) {
    unsafe {
        let mut win = RECT::default();
        let _ = GetWindowRect(hwnd(h), &mut win);
        let mut ext = RECT::default();
        let ok = DwmGetWindowAttribute(hwnd(h), DWMWA_EXTENDED_FRAME_BOUNDS, &mut ext as *mut _ as _, 16).is_ok();
        (win, if ok { ext } else { win })
    }
}
pub fn visible_rect(h: isize) -> R {
    let (_, e) = frame(h);
    R { x: e.left, y: e.top, w: e.right - e.left, h: e.bottom - e.top }
}
/// Move a window so its *visible* frame covers `r` (Windows 11 windows have invisible resize borders).
pub fn place(h: isize, r: R) -> bool {
    unsafe {
        if IsZoomed(hwnd(h)).as_bool() || IsIconic(hwnd(h)).as_bool() {
            let _ = ShowWindow(hwnd(h), SW_RESTORE);
        }
        let (win, ext) = frame(h);
        let (l, t) = (ext.left - win.left, ext.top - win.top);
        let (rr, b) = (win.right - ext.right, win.bottom - ext.bottom);
        SetWindowPos(hwnd(h), None, r.x - l, r.y - t, r.w + l + rr, r.h + t + b, SWP_NOZORDER | SWP_NOACTIVATE).is_ok()
    }
}
pub fn is_maximized(h: isize) -> bool {
    unsafe { IsZoomed(hwnd(h)).as_bool() }
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}
/// (work area, full monitor rect) of the monitor nearest a point.
pub fn monitor_at(x: i32, y: i32) -> (R, R) {
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        monitor_rects(m)
    }
}
pub fn monitor_of(h: isize) -> (R, R) {
    unsafe { monitor_rects(MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST)) }
}
unsafe fn monitor_rects(m: HMONITOR) -> (R, R) {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(m, &mut mi);
    }
    let w = mi.rcWork;
    let f = mi.rcMonitor;
    (R { x: w.left, y: w.top, w: w.right - w.left, h: w.bottom - w.top }, R { x: f.left, y: f.top, w: f.right - f.left, h: f.bottom - f.top })
}
pub fn monitors() -> Vec<(R, R)> {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(l.0 as *mut Vec<(R, R)>);
            out.push(monitor_rects(m));
        }
        TRUE
    }
    let mut out: Vec<(R, R)> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

// ------------------------------------------------------------------ DWM looks
fn dwm_set(h: isize, attr: DWMWINDOWATTRIBUTE, v: u32) -> bool {
    unsafe { DwmSetWindowAttribute(hwnd(h), attr, &v as *const _ as _, 4).is_ok() }
}
pub fn disable_transitions(h: isize) {
    dwm_set(h, DWMWA_TRANSITIONS_FORCEDISABLED, 1);
}
/// 0 = default, 1 = square, 2 = round, 3 = small round.
pub fn corners(h: isize, pref: u32) {
    dwm_set(h, DWMWA_WINDOW_CORNER_PREFERENCE, pref);
}
/// Windows 11 window outline. `None` = system default, `Some(None)` = no outline.
pub fn border_color(h: isize, color: Option<Option<[u8; 3]>>) {
    let v = match color {
        None => 0xFFFFFFFF,
        Some(None) => 0xFFFFFFFE,
        Some(Some([r, g, b])) => (r as u32) | ((g as u32) << 8) | ((b as u32) << 16),
    };
    dwm_set(h, DWMWA_BORDER_COLOR, v);
}
/// The launcher's frame. Glass windows keep winit's (hidden) title-bar style, so Windows draws its
/// rounded shadow and acrylic. Solid windows draw their own rounded card and shadow inside a
/// transparent margin, so they become a plain popup: with a title-bar style Windows draws either a
/// square shadow around the whole window (frame rendering on) or a grey 1-pixel line along its top
/// edge (frame rendering off). winit rewrites the style when eframe first shows the window, so this
/// runs again on every show; it does nothing when the style is already right.
pub const CAPTION_STYLE: u32 = 0x00C0_0000 | 0x0008_0000 | 0x0002_0000 | 0x0001_0000; // caption, sysmenu, min, max
pub const POPUP_STYLE: u32 = 0x8000_0000;
pub fn frame_shadow(h: isize, glass: bool) {
    const CAPTION: u32 = CAPTION_STYLE;
    const POPUP: u32 = POPUP_STYLE;
    crate::service::LAUNCHER_POPUP.store(!glass, std::sync::atomic::Ordering::Relaxed);
    // DWMNCRP_USEWINDOWSTYLE = 0, DWMNCRP_DISABLED = 1
    dwm_set(h, DWMWA_NCRENDERING_POLICY, if glass { 0 } else { 1 });
    unsafe {
        let old = GetWindowLongPtrW(hwnd(h), GWL_STYLE) as u32;
        let new = if glass { (old | 0x00C0_0000 | 0x0008_0000) & !POPUP } else { (old | POPUP) & !CAPTION };
        if new != old {
            SetWindowLongPtrW(hwnd(h), GWL_STYLE, new as isize);
            let _ = SetWindowPos(hwnd(h), None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
    }
}
/// No Windows square drop shadow around a small overlay window (HUD, dictation pill, notes).
pub fn no_frame_shadow(h: isize) {
    dwm_set(h, DWMWA_NCRENDERING_POLICY, 1); // DWMNCRP_DISABLED
}
/// A top-level window of this process with exactly this title.
pub fn find_own_window(title: &str) -> isize {
    let t = wide(title);
    let h = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(t.as_ptr())) }.map(|h| h.0 as isize).unwrap_or(0);
    if h != 0 && window_pid(h) == std::process::id() { h } else { 0 }
}
pub fn dark_frame(h: isize, dark: bool) {
    dwm_set(h, DWMWA_USE_IMMERSIVE_DARK_MODE, dark as u32);
}
/// Windows 11 acrylic behind the whole window (Liquid Glass). 1 = none, 3 = acrylic.
pub fn backdrop(h: isize, acrylic: bool) {
    unsafe {
        let m = windows::Win32::UI::Controls::MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        if acrylic {
            let _ = DwmExtendFrameIntoClientArea(hwnd(h), &m);
        }
    }
    dwm_set(h, DWMWA_SYSTEMBACKDROP_TYPE, if acrylic { 3 } else { 1 });
}
pub fn set_ex_style(h: isize, add: u32, remove: u32) {
    unsafe {
        let s = GetWindowLongPtrW(hwnd(h), GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(hwnd(h), GWL_EXSTYLE, ((s | add) & !remove) as isize);
    }
}
/// Whole-window opacity (needs WS_EX_LAYERED).
pub fn set_alpha(h: isize, a: u8) {
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd(h), COLORREF(0), a, LWA_ALPHA);
    }
}
/// Mouse clicks go straight through to whatever is underneath.
/// Parked (on): clicks pass through, and Windows never hands it focus when another window closes
/// (WS_EX_NOACTIVATE), or your typing would go to an invisible window.
pub fn set_click_through(h: isize, on: bool) {
    const TRANSPARENT: u32 = 0x20;
    const LAYERED: u32 = 0x80000;
    const NOACTIVATE: u32 = 0x0800_0000;
    if on {
        set_ex_style(h, TRANSPARENT | LAYERED | NOACTIVATE, 0);
    } else {
        set_ex_style(h, LAYERED, TRANSPARENT | NOACTIVATE);
    }
}
pub fn set_pos(h: isize, x: i32, y: i32, w: i32, hh: i32, topmost: bool) {
    unsafe {
        let after = if topmost { Some(HWND_TOPMOST) } else { None };
        let mut flags = SWP_NOACTIVATE;
        if !topmost {
            flags |= SWP_NOZORDER;
        }
        let _ = SetWindowPos(hwnd(h), after, x, y, w, hh, flags);
    }
}
pub fn dpi_scale(h: isize) -> f32 {
    unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd(h)) as f32 / 96.0 }
}

/// Windows' own light/dark app setting.
pub fn system_dark() -> bool {
    reg_dword(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme").map(|v| v == 0).unwrap_or(true)
}
pub fn reg_dword(key: &str, name: &str) -> Option<u32> {
    use windows::Win32::System::Registry::*;
    let mut v = 0u32;
    let mut size = 4u32;
    let k = wide(key);
    let n = wide(name);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut size)).ok().ok()? };
    Some(v)
}
// ------------------------------------------------------------------ desktop icons
/// The desktop's icon view (SHELLDLL_DefView) and its icon list. It lives under Progman, or under a
/// WorkerW once a wallpaper app (Wallpaper Engine, slideshows) has split the desktop.
fn desktop_view() -> Option<(HWND, HWND)> {
    unsafe {
        let class = |s: &str| wide(s);
        let (defview, progman, worker, folder) = (class("SHELLDLL_DefView"), class("Progman"), class("WorkerW"), class("SysListView32"));
        let find_in = |parent: HWND| FindWindowExW(Some(parent), None, PCWSTR(defview.as_ptr()), PCWSTR::null()).ok();
        let mut view = FindWindowW(PCWSTR(progman.as_ptr()), PCWSTR::null()).ok().and_then(find_in);
        let mut after: Option<HWND> = None;
        while view.is_none() {
            let Ok(w) = FindWindowExW(None, after, PCWSTR(worker.as_ptr()), PCWSTR::null()) else { break };
            view = find_in(w);
            after = Some(w);
        }
        let view = view?;
        let list = FindWindowExW(Some(view), None, PCWSTR(folder.as_ptr()), PCWSTR::null()).ok()?;
        Some((view, list))
    }
}
/// Are the desktop icons showing? None if the desktop couldn't be found.
pub fn desktop_icons_visible() -> Option<bool> {
    desktop_view().map(|(_, list)| unsafe { IsWindowVisible(list).as_bool() })
}
/// Show or hide the desktop icons, exactly like right-click > View > Show desktop icons: Explorer
/// saves the choice itself (HideIcons), so it lasts across restarts.
pub fn set_desktop_icons(visible: bool) -> bool {
    let Some((view, list)) = desktop_view() else { return false };
    unsafe {
        if IsWindowVisible(list).as_bool() != visible {
            let mut r = 0usize;
            // 0x7402 = the desktop menu's "Show desktop icons" toggle.
            let _ = SendMessageTimeoutW(view, WM_COMMAND, WPARAM(0x7402), LPARAM(0), SMTO_ABORTIFHUNG, 2000, Some(&mut r));
        }
        let key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
        let hide = (!visible) as u32;
        if reg_dword(key, "HideIcons") != Some(hide) {
            reg_set_dword(key, "HideIcons", hide);
        }
        IsWindowVisible(list).as_bool() == visible
    }
}
pub fn reg_string(key: &str, name: &str) -> Option<String> {
    use windows::Win32::System::Registry::*;
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let k = wide(key);
    let n = wide(name);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size)).ok().ok()? };
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}
pub fn reg_set_dword(key: &str, name: &str, v: u32) -> bool {
    use windows::Win32::System::Registry::*;
    let k = wide(key);
    let n = wide(name);
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), REG_DWORD.0, Some(&v as *const _ as _), 4).is_ok() }
}
pub fn reg_set_string(key: &str, name: &str, v: Option<&str>) -> bool {
    use windows::Win32::System::Registry::*;
    let k = wide(key);
    let n = wide(name);
    unsafe {
        match v {
            Some(s) => {
                let w = wide(s);
                RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), REG_SZ.0, Some(w.as_ptr() as _), (w.len() * 2) as u32).is_ok()
            }
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr())).is_ok(),
        }
    }
}

// ------------------------------------------------------------------ shell
pub fn shell_open(target: &str, args: Option<&str>, verb: Option<&str>) -> bool {
    let t = wide(target);
    let a = args.map(wide);
    let v = verb.map(wide);
    unsafe {
        let r = ShellExecuteW(
            None,
            v.as_ref().map(|v| PCWSTR(v.as_ptr())).unwrap_or(PCWSTR::null()),
            PCWSTR(t.as_ptr()),
            a.as_ref().map(|a| PCWSTR(a.as_ptr())).unwrap_or(PCWSTR::null()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        r.0 as isize > 32
    }
}
pub fn open(target: &str) -> bool {
    shell_open(target, None, None)
}
pub fn reveal(path: &str) {
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
}
pub fn trash(path: &str) -> bool {
    let mut from = wide(path);
    from.push(0);
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT).0 as u16, ..Default::default() };
    unsafe { SHFileOperationW(&mut op) == 0 }
}
use std::os::windows::process::CommandExt;
pub const NO_WINDOW: u32 = 0x08000000;
pub fn hidden(cmd: &str) -> std::process::Command {
    let mut c = std::process::Command::new(cmd);
    c.creation_flags(NO_WINDOW);
    c
}

// ------------------------------------------------------------------ clipboard
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_HDROP: u32 = 15;
pub const CF_DIB: u32 = 8;
pub fn format_id(name: &str) -> u32 {
    let w = wide(name);
    unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) }
}
pub fn clipboard_seq() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

struct Clip;
impl Clip {
    fn open() -> Option<Clip> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Clip);
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        None
    }
}
impl Drop for Clip {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
fn get_bytes(fmt: u32) -> Option<Vec<u8>> {
    unsafe {
        let h = GetClipboardData(fmt).ok()?;
        let g = HGLOBAL(h.0);
        let p = GlobalLock(g);
        if p.is_null() {
            return None;
        }
        let n = GlobalSize(g);
        let v = std::slice::from_raw_parts(p as *const u8, n).to_vec();
        let _ = GlobalUnlock(g);
        Some(v)
    }
}
fn set_bytes(fmt: u32, data: &[u8]) -> bool {
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) else { return false };
        let p = GlobalLock(g);
        if p.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p as *mut u8, data.len());
        let _ = GlobalUnlock(g);
        SetClipboardData(fmt, Some(HANDLE(g.0))).is_ok()
    }
}
fn utf16_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16().chain(Some(0)).flat_map(|u| u.to_le_bytes()).collect()
}
fn text_from(bytes: &[u8]) -> String {
    let u: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&u)
}

pub fn has_format(fmt: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(fmt).is_ok() }
}
pub fn read_text() -> Option<String> {
    let _c = Clip::open()?;
    get_bytes(CF_UNICODETEXT).map(|b| text_from(&b))
}
pub fn read_files() -> Vec<String> {
    let Some(_c) = Clip::open() else { return vec![] };
    unsafe {
        let Ok(h) = GetClipboardData(CF_HDROP) else { return vec![] };
        let drop = HDROP(h.0);
        let n = DragQueryFileW(drop, 0xFFFFFFFF, None);
        (0..n)
            .map(|i| {
                let len = DragQueryFileW(drop, i, None);
                let mut buf = vec![0u16; len as usize + 1];
                DragQueryFileW(drop, i, Some(&mut buf));
                String::from_utf16_lossy(&buf[..len as usize])
            })
            .collect()
    }
}
/// RGBA pixels from the clipboard ("PNG" format if present, else a DIB).
pub fn read_image() -> Option<image::RgbaImage> {
    let _c = Clip::open()?;
    let png = format_id("PNG");
    if let Some(b) = get_bytes(png) {
        if let Ok(img) = image::load_from_memory(&b) {
            return Some(img.to_rgba8());
        }
    }
    let b = get_bytes(CF_DIB)?;
    dib_to_rgba(&b)
}
fn dib_to_rgba(b: &[u8]) -> Option<image::RgbaImage> {
    if b.len() < 40 {
        return None;
    }
    let rd = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let hsize = rd(0) as usize;
    let w = rd(4) as i32;
    let h = rd(8) as i32;
    let bpp = u16::from_le_bytes([b[14], b[15]]);
    let compression = rd(16);
    let colors_used = rd(32) as usize;
    if w <= 0 || h == 0 || !(bpp == 24 || bpp == 32) {
        return None;
    }
    let mut off = hsize;
    if compression == 3 && hsize == 40 {
        off += 12; // BI_BITFIELDS masks
    }
    off += colors_used * 4;
    let (w, flip, ah) = (w as u32, h > 0, h.unsigned_abs());
    let stride = ((w * bpp as u32 + 31) / 32 * 4) as usize;
    if b.len() < off + stride * ah as usize {
        return None;
    }
    let mut img = image::RgbaImage::new(w, ah);
    let mut any_alpha = false;
    for y in 0..ah {
        let row = if flip { ah - 1 - y } else { y } as usize;
        let src = &b[off + row * stride..];
        for x in 0..w as usize {
            let p = if bpp == 32 { &src[x * 4..x * 4 + 4] } else { &src[x * 3..x * 3 + 3] };
            let a = if bpp == 32 { p[3] } else { 255 };
            any_alpha |= a != 0;
            img.put_pixel(x as u32, y, image::Rgba([p[2], p[1], p[0], a]));
        }
    }
    if !any_alpha {
        for p in img.pixels_mut() {
            p[3] = 255;
        }
    }
    Some(img)
}
fn rgba_to_dib(img: &image::RgbaImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let mut v = Vec::with_capacity(40 + (w * h * 4) as usize);
    let push32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    push32(&mut v, 40);
    push32(&mut v, w);
    push32(&mut v, h); // bottom-up
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&32u16.to_le_bytes());
    for _ in 0..6 {
        push32(&mut v, 0);
    }
    for y in (0..h).rev() {
        for x in 0..w {
            let p = img.get_pixel(x, y);
            v.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    v
}

pub enum ClipData {
    Text(String),
    Image(image::RgbaImage),
    Files(Vec<String>),
}
/// Put something on the clipboard. `hidden` keeps it out of clipboard managers (ours included).
pub fn write(data: &ClipData, hidden: bool) -> bool {
    let Some(_c) = Clip::open() else { return false };
    unsafe {
        let _ = EmptyClipboard();
    }
    let ok = match data {
        ClipData::Text(t) => set_bytes(CF_UNICODETEXT, &utf16_bytes(t)),
        ClipData::Image(img) => {
            let mut png = vec![];
            let _ = image::DynamicImage::ImageRgba8(img.clone()).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
            set_bytes(format_id("PNG"), &png);
            set_bytes(CF_DIB, &rgba_to_dib(img))
        }
        ClipData::Files(files) => {
            // DROPFILES header (20 bytes) + double-null-terminated wide paths.
            let mut v = vec![];
            v.extend_from_slice(&20u32.to_le_bytes());
            v.extend_from_slice(&[0u8; 8]);
            v.extend_from_slice(&0u32.to_le_bytes());
            v.extend_from_slice(&1u32.to_le_bytes()); // fWide
            for f in files {
                v.extend(utf16_bytes(f));
            }
            v.extend_from_slice(&[0, 0]);
            set_bytes(CF_HDROP, &v)
        }
    };
    if hidden {
        set_bytes(format_id("ExcludeClipboardContentFromMonitorProcessing"), &[0, 0, 0, 0]);
        set_bytes(format_id("CanIncludeInClipboardHistory"), &0u32.to_le_bytes());
    }
    ok
}
pub fn write_text(s: &str) -> bool {
    write(&ClipData::Text(s.to_string()), false)
}

/// Everything on the clipboard (each format's raw bytes) so it can be put back afterwards.
pub fn snapshot() -> Vec<(u32, Vec<u8>)> {
    let Some(_c) = Clip::open() else { return vec![] };
    let mut out = vec![];
    let mut f = 0;
    loop {
        f = unsafe { EnumClipboardFormats(f) };
        if f == 0 {
            break;
        }
        // Skip GDI handles and synthesized formats that can't be copied as bytes.
        if matches!(f, 2 | 3 | 9 | 14 | 0x82 | 0x83 | 0x8E | 17) {
            continue;
        }
        if let Some(b) = get_bytes(f) {
            if b.len() < 64 * 1024 * 1024 {
                out.push((f, b));
            }
        }
    }
    out
}
pub fn restore(snap: &[(u32, Vec<u8>)]) {
    let Some(_c) = Clip::open() else { return };
    unsafe {
        let _ = EmptyClipboard();
    }
    for (f, b) in snap {
        set_bytes(*f, b);
    }
    set_bytes(format_id("ExcludeClipboardContentFromMonitorProcessing"), &[0, 0, 0, 0]);
}

/// The app that owns the clipboard content right now (for "Application" in clipboard history).
pub fn clipboard_owner_exe() -> String {
    unsafe {
        let owner = GetClipboardOwner().map(|h| h.0 as isize).unwrap_or(0);
        let h = if owner != 0 { owner } else { foreground() };
        if h == 0 {
            return String::new();
        }
        exe_name(&process_path(window_pid(h)))
    }
}

/// Message box for fatal errors.
pub fn alert(text: &str) {
    let t = wide(text);
    let c = wide("Flare");
    unsafe {
        MessageBoxW(None, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONWARNING);
    }
}
