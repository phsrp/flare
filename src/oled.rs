//! OLED screen saver: every screen goes pure black (OLED pixels switched off) with a small, dim clock
//! on the main screen that jumps to a new spot every minute, so nothing stays lit in one place.
//! Any key, click or real mouse movement ends it. Runs on its own thread with plain Win32 windows.
use crate::win::wide;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR};

static RUNNING: AtomicBool = AtomicBool::new(false);
/// Input right after it starts (letting go of Enter, a nudge of the mouse) doesn't end it.
const GRACE: Duration = Duration::from_millis(900);
/// Mouse movement smaller than this (desk bumps, sensor jitter) doesn't end it.
const MOVE_PX: i32 = 12;
const CLOCK_GREY: u8 = 70;

struct Saver {
    started: Instant,
    cursor: POINT,
    windows: Vec<HWND>,
    clock: Option<HWND>,
    spot: (f32, f32),
    minute: String,
}
thread_local! {
    static S: RefCell<Option<Saver>> = const { RefCell::new(None) };
}

pub fn start() {
    if RUNNING.swap(true, SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new().name("flare-oled".into()).spawn(|| {
        unsafe { run() };
        RUNNING.store(false, SeqCst);
    });
}

unsafe extern "system" fn add_monitor(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
    unsafe {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(m, &mut info).as_bool() {
            (*(out.0 as *mut Vec<(RECT, bool)>)).push((info.rcMonitor, info.dwFlags & MONITORINFOF_PRIMARY != 0));
        }
        TRUE
    }
}

unsafe fn run() {
    unsafe {
        let inst = GetModuleHandleW(None).map(|m| HINSTANCE(m.0)).unwrap_or_default();
        let class = wide("FlareOledSaver");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: PCWSTR(class.as_ptr()), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() };
        RegisterClassW(&wc);
        let mut monitors: Vec<(RECT, bool)> = vec![];
        let _ = EnumDisplayMonitors(None, None, Some(add_monitor), LPARAM(&mut monitors as *mut _ as isize));
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let mut saver = Saver { started: Instant::now(), cursor, windows: vec![], clock: None, spot: random_spot(), minute: String::new() };
        let title = wide("Flare Screen Saver");
        for (r, primary) in &monitors {
            let Ok(h) = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                PCWSTR(class.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP | WS_VISIBLE,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                None,
                None,
                Some(inst),
                None,
            ) else {
                continue;
            };
            if *primary || saver.clock.is_none() {
                saver.clock = Some(h);
            }
            saver.windows.push(h);
        }
        let Some(&first) = saver.windows.first() else { return };
        S.with(|s| *s.borrow_mut() = Some(saver));
        crate::win::focus(first.0 as isize);
        SetTimer(Some(first), 1, 100, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        S.with(|s| *s.borrow_mut() = None);
    }
}

fn random_spot() -> (f32, f32) {
    let mut b = [0u8; 2];
    crate::win::random(&mut b);
    // Somewhere in the middle 70% of the screen.
    (0.15 + b[0] as f32 / 255.0 * 0.7, 0.15 + b[1] as f32 / 255.0 * 0.7)
}

fn now_text() -> (String, String) {
    use windows::Win32::Globalization::*;
    let mut t = [0u16; 64];
    let mut d = [0u16; 128];
    let s = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..(n.max(1) as usize - 1).min(b.len())]);
    unsafe {
        let nt = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut t));
        let nd = GetDateFormatEx(PCWSTR::null(), DATE_LONGDATE, None, PCWSTR::null(), Some(&mut d), PCWSTR::null());
        (s(&t, nt), s(&d, nd))
    }
}

fn quit() {
    S.with(|s| {
        if let Ok(mut s) = s.try_borrow_mut() {
            if let Some(saver) = s.take() {
                for h in saver.windows {
                    unsafe {
                        let _ = DestroyWindow(h);
                    }
                }
                unsafe { PostQuitMessage(0) };
            }
        }
    });
}

fn past_grace() -> bool {
    S.with(|s| s.borrow().as_ref().is_some_and(|s| s.started.elapsed() > GRACE))
}

/// Any key or button down, or the mouse moved for real. Checked by polling, so it works whichever window has focus.
fn input_seen() -> bool {
    let moved = S.with(|s| {
        let s = s.borrow();
        let Some(s) = s.as_ref() else { return false };
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        (p.x - s.cursor.x).abs() > MOVE_PX || (p.y - s.cursor.y).abs() > MOVE_PX
    });
    moved || (1..=254).any(|vk| unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 })
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TIMER => {
                if past_grace() && input_seen() {
                    quit();
                    return LRESULT(0);
                }
                // Move the clock each minute, and keep the saver on top of anything that pops up.
                let (time, _) = now_text();
                let redraw = S.with(|s| {
                    let mut s = s.borrow_mut();
                    let Some(s) = s.as_mut() else { return None };
                    if s.minute != time {
                        let first = s.minute.is_empty();
                        s.minute = time;
                        if !first {
                            s.spot = random_spot();
                        }
                        for w in &s.windows {
                            let _ = SetWindowPos(*w, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                        }
                        return s.clock;
                    }
                    None
                });
                if let Some(c) = redraw {
                    let _ = InvalidateRect(Some(c), None, true);
                }
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL if past_grace() => {
                quit();
                LRESULT(0)
            }
            WM_SETCURSOR => {
                SetCursor(None);
                LRESULT(1)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                FillRect(dc, &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
                let clock = S.with(|s| s.borrow().as_ref().filter(|s| s.clock == Some(h)).map(|s| s.spot));
                if let Some((fx, fy)) = clock {
                    let (time, date) = now_text();
                    let big = (r.bottom - r.top) / 9;
                    let face = wide("Segoe UI Light");
                    let font = |px: i32| CreateFontW(-px, 0, 0, 0, 300, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, PCWSTR(face.as_ptr()));
                    let (f1, f2) = (font(big), font(big / 5));
                    SetBkMode(dc, TRANSPARENT);
                    SetTextColor(dc, COLORREF(CLOCK_GREY as u32 * 0x010101));
                    let cx = r.left + ((r.right - r.left) as f32 * fx) as i32;
                    let cy = r.top + ((r.bottom - r.top) as f32 * fy) as i32;
                    let draw = |text: &str, f: HFONT, top: i32| {
                        let old = SelectObject(dc, HGDIOBJ(f.0));
                        let mut t = wide(text);
                        t.pop(); // DrawTextW takes the length from the slice, not a terminator
                        let mut m = RECT::default();
                        DrawTextW(dc, &mut t, &mut m, DT_CALCRECT | DT_SINGLELINE);
                        let mut at = RECT { left: cx - m.right / 2, top, right: cx + m.right / 2 + 1, bottom: top + m.bottom };
                        DrawTextW(dc, &mut t, &mut at, DT_SINGLELINE | DT_CENTER);
                        SelectObject(dc, old);
                        m.bottom
                    };
                    let th = draw(&time, f1, cy - big / 2);
                    draw(&date, f2, cy - big / 2 + th);
                    let _ = DeleteObject(HGDIOBJ(f1.0));
                    let _ = DeleteObject(HGDIOBJ(f2.0));
                }
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}
