//! A dedicated Win32 thread with its own message loop: low-level keyboard/mouse hooks (Win key, Win+V,
//! Win+H, hold Ctrl+Win, snippet expansion), the clipboard listener, global hotkeys and the tray icon.
//!
//! It never waits on the UI thread, so a busy UI can't make Windows drop the hooks (the old "stuck" bug).
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock, RwLock};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::AddClipboardFormatListener;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::win::{self, VK_DUMMY, wide};

#[derive(Debug, Clone)]
pub enum Event {
    WinV,
    WinH,
    HoldStart,
    HoldEnd,
    HoldCancel,
    Esc,
    Clipboard,
    Hotkey(i32),
    Tray(&'static str),
    NotifyClick,
    Expand { id: String, len: usize },
    HotkeysFailed(Vec<String>),
    Wake,
}

pub enum Cmd {
    Hotkeys(Vec<(i32, u32, u32, String)>),
    Notify { title: String, body: String },
    Tooltip(String),
    Run(Box<dyn FnOnce() + Send>),
}

/// Switches the hooks read on every key press.
pub struct Config {
    pub win_v: AtomicBool,
    pub win_h: AtomicBool,
    pub hold: AtomicBool,
    pub esc: AtomicBool,
    pub snippets: AtomicBool,
    pub paused: AtomicBool,
}
pub static CFG: Config = Config {
    win_v: AtomicBool::new(true),
    win_h: AtomicBool::new(true),
    hold: AtomicBool::new(true),
    esc: AtomicBool::new(false),
    snippets: AtomicBool::new(true),
    paused: AtomicBool::new(false),
};
/// (keyword, snippet id)
pub static SNIPPET_KEYS: RwLock<Vec<(String, String)>> = RwLock::new(Vec::new());

static TX: OnceLock<Sender<Event>> = OnceLock::new();
static WAKER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static THREAD: AtomicU32 = AtomicU32::new(0);
static CMDS: Mutex<Vec<Cmd>> = Mutex::new(Vec::new());

const WM_CMD: u32 = WM_APP + 2;
const WM_TRAY: u32 = WM_APP + 1;
const WM_DEFER: u32 = WM_APP + 3;

static WAKE_TX: OnceLock<std::sync::mpsc::SyncSender<()>> = OnceLock::new();

/// Waking the UI (egui's request_repaint) takes a lock the UI thread may hold, so it runs on its own
/// thread: the hook callbacks never wait on anything, or Windows would silently remove the hooks.
pub fn set_waker(f: impl Fn() + Send + Sync + 'static) {
    let _ = WAKER.set(Box::new(f));
    let (tx, rx) = std::sync::mpsc::sync_channel::<()>(1);
    let _ = WAKE_TX.set(tx);
    let _ = std::thread::Builder::new().name("flare-waker".into()).spawn(move || {
        for _ in rx {
            if let Some(w) = WAKER.get() {
                w();
            }
        }
    });
}
fn wake() {
    if let Some(tx) = WAKE_TX.get() {
        let _ = tx.try_send(()); // full = a wake is already on its way
    }
}
/// Test-mode log (FLARE_TEST_INPUT=1) in %TEMP%\flare-test.log. Never on for normal use.
/// FLARE_TEST_INPUT=1 (automated tests) or FLARE_KEY_LOG=1 (diagnosing the Win key on a real PC) log to
/// %TEMP%lare-test.log. Only Win, Ctrl, Esc and Flare's own keys are logged, never what you type.
pub fn test_log(line: &str) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = *ON.get_or_init(|| ["FLARE_TEST_INPUT", "FLARE_KEY_LOG"].iter().any(|k| std::env::var(k).is_ok_and(|v| v == "1")));
    if on {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("flare-test.log")) {
            let _ = writeln!(f, "{} {line}", crate::store::now_ms());
        }
    }
}

fn emit(e: Event) {
    test_log(&format!("emit {}", match &e {
        Event::WinV => "WinV",
        Event::WinH => "WinH",
        Event::HoldStart => "HoldStart",
        Event::HoldEnd => "HoldEnd",
        Event::HoldCancel => "HoldCancel",
        Event::Esc => "Esc",
        _ => "other",
    }));
    if let Some(tx) = TX.get() {
        let _ = tx.send(e);
    }
    wake();
}
pub fn send(cmd: Cmd) {
    CMDS.lock().unwrap().push(cmd);
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_CMD, WPARAM(0), LPARAM(0));
        }
    }
}
/// Run a closure on the service thread (outside any hook callback).
pub fn run(f: impl FnOnce() + Send + 'static) {
    send(Cmd::Run(Box::new(f)));
}

pub fn start() -> Receiver<Event> {
    let (tx, rx) = channel();
    let _ = TX.set(tx);
    std::thread::Builder::new()
        .name("flare-service".into())
        .spawn(|| unsafe { thread_main() })
        .expect("service thread");
    rx
}

// ------------------------------------------------------------------ hook state (service thread only)
#[derive(Default)]
struct Keys {
    win_down: bool,
    combo: bool,
    ctrl_down: bool,
    holding: bool,
    swallowed: Vec<u32>,
    buffer: String,
}
enum Deferred {
    MaskWinUp(u16),
}
thread_local! {
    static KEYS: RefCell<Keys> = RefCell::new(Keys::default());
    static DEFERRED: RefCell<Vec<Deferred>> = const { RefCell::new(Vec::new()) };
    static HOOKS: RefCell<(HHOOK, HHOOK)> = RefCell::new((HHOOK::default(), HHOOK::default()));
    static TRAY_HWND: RefCell<isize> = const { RefCell::new(0) };
    static TIP: RefCell<String> = RefCell::new("Flare".into());
}

fn defer(d: Deferred) {
    DEFERRED.with(|q| q.borrow_mut().push(d));
    unsafe {
        let _ = PostThreadMessageW(GetCurrentThreadId(), WM_DEFER, WPARAM(0), LPARAM(0));
    }
}

const fn is_win(vk: u32) -> bool {
    vk == 0x5B || vk == 0x5C
}
const fn is_ctrl(vk: u32) -> bool {
    vk == 0x11 || vk == 0xA2 || vk == 0xA3
}
const fn is_modifier(vk: u32) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x14 | 0x5B | 0x5C | 0xA0..=0xA5)
}
fn wants_win() -> bool {
    CFG.win_v.load(Relaxed) || CFG.win_h.load(Relaxed) || CFG.hold.load(Relaxed)
}

/// Returns true to swallow the key.
fn on_key(vk: u32, down: bool, time: u32, injected: bool) -> bool {
    if injected || CFG.paused.load(Relaxed) {
        return false;
    }
    KEYS.with(|k| {
        let k = &mut *k.borrow_mut();
        let hold_on = CFG.hold.load(Relaxed);
        // The hook can miss a release: Win+L or a UAC prompt switches desktops, and a release that goes to one
        // of Flare's own windows can skip the hook. Trust the real key state, or a later H alone would count
        // as Win+H (and C alone as Ctrl+Win). For the key in this event the state isn't updated yet, so skip it.
        if !is_win(vk) && k.win_down && !win::is_down(0x5B) && !win::is_down(0x5C) {
            test_log("win was stuck down: reset");
            k.win_down = false;
            k.combo = false;
            check_hold(k, hold_on);
        }
        if !is_ctrl(vk) && k.ctrl_down && !win::is_down(0x11) {
            test_log("ctrl was stuck down: reset");
            k.ctrl_down = false;
            check_hold(k, hold_on);
        }
        if is_win(vk) {
            if down {
                if !k.win_down {
                    k.win_down = true;
                    HOOK_WIN_AT.store(time.max(1), Relaxed);
                    // Ctrl already held when Win goes down = Ctrl+Win.
                    k.combo = k.ctrl_down;
                }
            } else if k.win_down {
                k.win_down = false;
                // Windows opens or closes Start when Win is let go alone, so a plain press goes through
                // untouched. Ctrl+Win (dictation) or Win+V/H we took must not reach Start: swallow this release
                // and send it again behind an unassigned key.
                if k.combo && wants_win() {
                    defer(Deferred::MaskWinUp(vk as u16));
                    check_hold(k, hold_on);
                    return true;
                }
            }
            check_hold(k, hold_on);
            return false;
        }
        if is_ctrl(vk) {
            k.ctrl_down = down;
            if down && k.win_down {
                k.combo = true;
            }
            check_hold(k, hold_on);
            return false;
        }
        if down && k.holding {
            k.holding = false;
            emit(Event::HoldCancel);
        }
        if vk == 0x1B && CFG.esc.load(Relaxed) {
            if down {
                emit(Event::Esc);
            }
            return true;
        }
        if down && k.win_down && !is_modifier(vk) {
            k.combo = true;
            let hit = (vk == 0x56 && CFG.win_v.load(Relaxed)) || (vk == 0x48 && CFG.win_h.load(Relaxed));
            if hit && !k.ctrl_down {
                k.swallowed.push(vk);
                emit(if vk == 0x56 { Event::WinV } else { Event::WinH });
                return true;
            }
        }
        if !down {
            if let Some(i) = k.swallowed.iter().position(|x| *x == vk) {
                k.swallowed.remove(i);
                return true;
            }
            return false;
        }
        snippet_key(k, vk);
        false
    })
}

fn check_hold(k: &mut Keys, on: bool) {
    if !on {
        k.holding = false;
        return;
    }
    if !k.holding && k.ctrl_down && k.win_down {
        k.holding = true;
        emit(Event::HoldStart);
    } else if k.holding && !(k.ctrl_down && k.win_down) {
        k.holding = false;
        emit(Event::HoldEnd);
    }
}

fn snippet_key(k: &mut Keys, vk: u32) {
    if !CFG.snippets.load(Relaxed) || is_modifier(vk) {
        return;
    }
    if win::is_down(0x11) || win::is_down(0x12) || k.win_down {
        k.buffer.clear();
        return;
    }
    if vk == 0x08 {
        k.buffer.pop();
        return;
    }
    let Some(ch) = key_char(vk) else {
        k.buffer.clear();
        return;
    };
    k.buffer.push(ch);
    if k.buffer.chars().count() > 64 {
        let skip = k.buffer.chars().count() - 64;
        k.buffer = k.buffer.chars().skip(skip).collect();
    }
    let keys = SNIPPET_KEYS.read().unwrap();
    for (kw, id) in keys.iter() {
        if kw.chars().count() >= 2 && k.buffer.ends_with(kw.as_str()) {
            k.buffer.clear();
            emit(Event::Expand { id: id.clone(), len: kw.chars().count() });
            break;
        }
    }
}

/// The character a key produces in the foreground app's keyboard layout (without disturbing dead keys).
fn key_char(vk: u32) -> Option<char> {
    unsafe {
        let mut state = [0u8; 256];
        for v in [0x10usize, 0xA0, 0xA1] {
            if win::is_down(v as u16) {
                state[v] = 0x80;
                state[0x10] = 0x80;
            }
        }
        if GetKeyState(0x14) & 1 != 0 {
            state[0x14] = 1;
        }
        let fg = GetForegroundWindow();
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(fg, None));
        let mut buf = [0u16; 8];
        let n = ToUnicodeEx(vk, 0, &state, &mut buf, 0x4, Some(layout));
        if n == 1 {
            let c = char::from_u32(buf[0] as u32)?;
            if !c.is_control() {
                return Some(c);
            }
        }
        None
    }
}

unsafe extern "system" fn kb_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let e = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        let down = w.0 as u32 == WM_KEYDOWN || w.0 as u32 == WM_SYSKEYDOWN;
        // FLARE_TEST_INPUT=1 lets automated tests drive the hook with simulated keys (only our own are skipped).
        static TEST_INPUT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let test = *TEST_INPUT.get_or_init(|| std::env::var("FLARE_TEST_INPUT").is_ok_and(|v| v == "1"));
        let injected = (!test && (e.flags.0 & LLKHF_INJECTED.0) != 0) || e.dwExtraInfo == win::FLARE_TAG;
        let swallow = on_key(e.vkCode, down, e.time, injected);
        // Only Win/Ctrl/Esc/dummy keys are logged, never what you type.
        if matches!(e.vkCode, 0x5B | 0x5C | 0x11 | 0xA2 | 0xA3 | 0xE8 | 0x1B) {
            test_log(&format!(
                "key vk={:#x} down={down} t={} injected={} ours={} extra={:#x} swallow={swallow}",
                e.vkCode,
                e.time,
                (e.flags.0 & LLKHF_INJECTED.0) != 0,
                e.dwExtraInfo == win::FLARE_TAG,
                e.dwExtraInfo
            ));
        }
        if swallow {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let m = w.0 as u32;
        if matches!(m, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
            KEYS.with(|k| {
                if let Ok(mut k) = k.try_borrow_mut() {
                    if k.win_down {
                        k.combo = true;
                    }
                    k.buffer.clear();
                }
            });
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

// ------------------------------------------------------------------ Win key while a Flare window has focus
// Windows doesn't call our low-level hook for keys that go to Flare's own windows, so the same
// tap / hold / Ctrl+Win logic also runs from those windows' message handler (only for presses the
// hook didn't see, so nothing happens twice).
static HOOK_WIN_AT: AtomicU32 = AtomicU32::new(0);
/// The launcher is on screen (set by the UI). Parked, it must never keep the focus.
pub static LAUNCHER_SHOWN: AtomicBool = AtomicBool::new(false);
/// The launcher must stay a plain popup (no hidden title bar) while Liquid Glass is off: see win::frame_shadow.
pub static LAUNCHER_POPUP: AtomicBool = AtomicBool::new(false);
const WM_HAND_OFF: u32 = WM_APP + 9;

#[derive(Default)]
struct WinFallback {
    down: bool,
    combo: bool,
    holding: bool,
}
thread_local! {
    static FALLBACK: RefCell<WinFallback> = RefCell::new(WinFallback::default());
}

unsafe extern "system" fn window_keys(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _id: usize, launcher: usize) -> LRESULT {
    unsafe {
        match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
                let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let repeat = down && (l.0 >> 30) & 1 == 1;
                if !CFG.paused.load(Relaxed) && !repeat {
                    window_key(w.0 as u32, down, GetMessageTime() as u32);
                }
            }
            // egui asks winit for a drop shadow on borderless windows, and winit gets one by keeping a 1-pixel
            // strip of title bar along the top: Windows draws it as a grey line. Flare's overlays and the solid
            // launcher draw their own card and shadow, so their whole window is client area. (The Liquid Glass
            // launcher keeps winit's frame for its system shadow.)
            WM_NCCALCSIZE if w.0 != 0 && (launcher == 0 || LAUNCHER_POPUP.load(Relaxed)) && !IsZoomed(hwnd).as_bool() => {
                return LRESULT(0);
            }
            // The window library re-applies its (hidden) title-bar style now and then; while the launcher
            // should be a plain popup, keep it one, or Windows draws a square shadow or a grey top line.
            WM_STYLECHANGING if launcher == 1 && w.0 as i32 == GWL_STYLE.0 && LAUNCHER_POPUP.load(Relaxed) => {
                let ss = &mut *(l.0 as *mut STYLESTRUCT);
                ss.styleNew = (ss.styleNew | crate::win::POPUP_STYLE) & !crate::win::CAPTION_STYLE;
            }
            // Windows sometimes activates the parked (invisible) launcher when another window closes:
            // hand the focus to the app underneath so your typing doesn't vanish.
            WM_ACTIVATE if launcher == 1 => {
                test_log(&format!("launcher WM_ACTIVATE {} shown={}", w.0 & 0xFFFF, LAUNCHER_SHOWN.load(Relaxed)));
                if (w.0 & 0xFFFF) != 0 && !LAUNCHER_SHOWN.load(Relaxed) {
                    let _ = PostMessageW(Some(hwnd), WM_HAND_OFF, WPARAM(0), LPARAM(0));
                }
            }
            WM_HAND_OFF => {
                let fg = GetForegroundWindow() == hwnd;
                if !LAUNCHER_SHOWN.load(Relaxed) && fg {
                    let top = win::list_windows().first().map(|w| (w.hwnd, w.title.clone()));
                    let ok = top.as_ref().is_some_and(|t| win::focus(t.0));
                    test_log(&format!("hand-off ok={ok} to {:?}", top.map(|t| t.1.chars().take(20).collect::<String>())));
                } else {
                    test_log(&format!("hand-off skipped fg={fg}"));
                }
                return LRESULT(0);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

fn window_key(vk: u32, down: bool, time: u32) {
    if vk == VK_DUMMY as u32 {
        return; // our own "keep Start closed" key
    }
    if is_win(vk) || is_ctrl(vk) {
        test_log(&format!("window key vk={vk:#x} down={down}"));
    }
    FALLBACK.with(|f| {
        let f = &mut *f.borrow_mut();
        let ctrl = win::is_down(0x11);
        if is_win(vk) {
            if down {
                if f.down {
                    return;
                }
                // The hook already handled this very press (same timestamp). A new press soon after one the
                // hook saw is still new: skipping it would leave Start free to open.
                let hook_at = HOOK_WIN_AT.load(Relaxed);
                if hook_at != 0 && time.wrapping_sub(hook_at) < 20 {
                    return;
                }
                f.down = true;
                f.combo = ctrl;
                if ctrl && wants_win() {
                    win::tap(VK_DUMMY); // Ctrl+Win must not open Start
                }
            } else if f.down {
                f.down = false;
            }
        } else if is_ctrl(vk) && down && f.down && !f.combo {
            f.combo = true;
            if wants_win() {
                win::tap(VK_DUMMY);
            }
        } else if down && f.down && !is_modifier(vk) {
            f.combo = true;
            if f.holding {
                f.holding = false;
                emit(Event::HoldCancel);
            }
        }
        // Hold Ctrl+Win to talk.
        if CFG.hold.load(Relaxed) {
            let both = f.down && (ctrl || (is_ctrl(vk) && down)) && !(is_ctrl(vk) && !down);
            if both && !f.holding {
                f.holding = true;
                emit(Event::HoldStart);
            } else if !both && f.holding {
                f.holding = false;
                emit(Event::HoldEnd);
            }
        }
    });
}

/// Watch a Flare window for the Win key (and, for the launcher, keep it from holding focus while parked).
pub fn watch_window(hwnd: isize, launcher: bool) {
    unsafe {
        let _ = SetWindowSubclass(HWND(hwnd as _), Some(window_keys), 1, launcher as usize);
        // Recompute the frame now that WM_NCCALCSIZE goes through us.
        let _ = SetWindowPos(HWND(hwnd as _), None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

unsafe fn install_hooks() {
    unsafe {
        HOOKS.with(|h| {
            let mut h = h.borrow_mut();
            if !h.0.is_invalid() {
                let _ = UnhookWindowsHookEx(h.0);
            }
            if !h.1.is_invalid() {
                let _ = UnhookWindowsHookEx(h.1);
            }
            let inst = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
            h.0 = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), inst, 0).unwrap_or_default();
            h.1 = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), inst, 0).unwrap_or_default();
            test_log(&format!("hooks installed kb={} mouse={}", !h.0.is_invalid(), !h.1.is_invalid()));
        });
    }
}

// ------------------------------------------------------------------ window, tray, hotkeys
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static ICON: OnceLock<isize> = OnceLock::new();

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() };
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    d.uCallbackMessage = WM_TRAY;
    d.hIcon = HICON(*ICON.get().unwrap_or(&0) as _);
    TIP.with(|t| {
        let w: Vec<u16> = t.borrow().encode_utf16().take(127).collect();
        d.szTip[..w.len()].copy_from_slice(&w);
    });
    d
}
unsafe fn add_tray(hwnd: HWND) {
    let d = tray_data(hwnd);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &d);
    }
}

unsafe fn tray_menu(hwnd: HWND) {
    const ITEMS: [(u32, &str, &str); 7] = [
        (1, "Open Flare", "open"),
        (2, "AI Chat", "ai-chat"),
        (3, "Clipboard History", "clipboard-history"),
        (4, "Floating Notes", "floating-notes"),
        (0, "", ""),
        (5, "Settings", "settings"),
        (6, "Quit Flare", "quit"),
    ];
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        for (id, label, _) in ITEMS {
            if id == 0 {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            } else {
                let w = wide(label);
                let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
            }
        }
        let (x, y) = win::cursor();
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, x, y, None, hwnd, None).0 as u32;
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        if let Some((_, _, name)) = ITEMS.iter().find(|i| i.0 == cmd && cmd != 0) {
            emit(Event::Tray(name));
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLIPBOARDUPDATE => {
                emit(Event::Clipboard);
                LRESULT(0)
            }
            WM_HOTKEY => {
                emit(Event::Hotkey(w.0 as i32));
                LRESULT(0)
            }
            // A second copy of Flare was started: it asks this one to open and exits.
            m if m == WM_APP + 5 => {
                emit(Event::Tray("open"));
                LRESULT(0)
            }
            WM_TRAY => {
                match (l.0 as u32) & 0xFFFF {
                    WM_LBUTTONUP => emit(Event::Tray("open")),
                    WM_RBUTTONUP | WM_CONTEXTMENU => tray_menu(hwnd),
                    0x405 => emit(Event::NotifyClick), // NIN_BALLOONUSERCLICK
                    _ => {}
                }
                LRESULT(0)
            }
            WM_TIMER => {
                // Re-install the hooks now and then (when no key is held) in case Windows dropped them.
                let idle = KEYS.with(|k| k.try_borrow().map(|k| !k.win_down && !k.ctrl_down && !k.holding).unwrap_or(false));
                if idle {
                    install_hooks();
                }
                LRESULT(0)
            }
            m if m == TASKBAR_CREATED.load(Relaxed) && m != 0 => {
                add_tray(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

unsafe fn handle_cmds(hwnd: HWND, registered: &mut Vec<i32>) {
    let cmds: Vec<Cmd> = std::mem::take(&mut *CMDS.lock().unwrap());
    for c in cmds {
        match c {
            Cmd::Hotkeys(list) => unsafe {
                for id in registered.drain(..) {
                    let _ = UnregisterHotKey(Some(hwnd), id);
                }
                let mut failed = vec![];
                for (id, mods, vk, label) in list {
                    if RegisterHotKey(Some(hwnd), id, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk).is_ok() {
                        registered.push(id);
                    } else {
                        failed.push(label);
                    }
                }
                emit(Event::HotkeysFailed(failed));
            },
            Cmd::Notify { title, body } => unsafe {
                let mut d = tray_data(hwnd);
                d.uFlags = NIF_INFO;
                let t: Vec<u16> = title.encode_utf16().take(63).collect();
                let b: Vec<u16> = body.encode_utf16().take(255).collect();
                d.szInfoTitle[..t.len()].copy_from_slice(&t);
                d.szInfo[..b.len()].copy_from_slice(&b);
                d.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
                let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
            },
            Cmd::Tooltip(t) => unsafe {
                TIP.with(|x| *x.borrow_mut() = t);
                let d = tray_data(hwnd);
                let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
            },
            Cmd::Run(f) => f(),
        }
    }
}

unsafe fn thread_main() {
    unsafe {
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let class = wide("FlareService");
        let wc = WNDCLASSW { lpfnWndProc: Some(wnd_proc), hInstance: HINSTANCE(inst.0), lpszClassName: PCWSTR(class.as_ptr()), ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, PCWSTR(class.as_ptr()), PCWSTR(class.as_ptr()), WS_POPUP, 0, 0, 0, 0, None, None, Some(HINSTANCE(inst.0)), None).unwrap_or_default();
        TRAY_HWND.with(|t| *t.borrow_mut() = hwnd.0 as isize);
        let tb = wide("TaskbarCreated");
        TASKBAR_CREATED.store(RegisterWindowMessageW(PCWSTR(tb.as_ptr())), Relaxed);
        let _ = ICON.set(crate::brand::hicon(32));
        add_tray(hwnd);
        let _ = AddClipboardFormatListener(hwnd);
        install_hooks();
        // Windows silently removes a low-level hook that ever answers too slowly; re-adding it is cheap.
        SetTimer(Some(hwnd), 1, 20 * 1000, None);
        let mut registered = vec![];
        handle_cmds(hwnd, &mut registered);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            match msg.message {
                WM_CMD if msg.hwnd.is_invalid() => handle_cmds(hwnd, &mut registered),
                WM_DEFER if msg.hwnd.is_invalid() => {
                    let list = DEFERRED.with(|q| std::mem::take(&mut *q.borrow_mut()));
                    for d in list {
                        match d {
                            Deferred::MaskWinUp(vk) => win::mask_win_up(vk),
                        }
                    }
                }
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        let d = tray_data(hwnd);
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    }
}

/// Remove the tray icon before the process exits.
pub fn shutdown() {
    let h = TRAY_HWND.with(|t| *t.borrow());
    let _ = h;
    run(|| unsafe {
        let h = TRAY_HWND.with(|t| *t.borrow());
        let d = tray_data(HWND(h as _));
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
        PostQuitMessage(0);
    });
    std::thread::sleep(std::time::Duration::from_millis(60));
}

pub fn rgba_icon(rgba: &[u8], size: u32) -> isize {
    unsafe {
        // BGRA, premultiplied not required for icons.
        let mut bgra = rgba.to_vec();
        for p in bgra.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        let color = CreateBitmap(size as i32, size as i32, 1, 32, Some(bgra.as_ptr() as _));
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
        let info = ICONINFO { fIcon: TRUE, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info).map(|i| i.0 as isize).unwrap_or(0);
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}
