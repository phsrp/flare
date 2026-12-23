#![windows_subsystem = "windows"]
//! Flare: a Raycast-style launcher for Windows, written in native Rust.
mod brand;
mod features;
mod hotkey;
mod oled;
mod secret;
mod selftest;
mod service;
mod store;
mod ui;
mod win;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

fn already_running() -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_APP};
    use windows::core::w;
    unsafe {
        let m = CreateMutexW(None, true, w!("Local\\FlareNativeSingleInstance"));
        if m.is_ok() && GetLastError() != ERROR_ALREADY_EXISTS {
            std::mem::forget(m); // held for the life of the process
            return false;
        }
        // Ask the running copy to open, then leave.
        for _ in 0..20 {
            if let Ok(h) = FindWindowW(w!("FlareService"), None) {
                if !h.is_invalid() {
                    let _ = PostMessageW(Some(h), WM_APP + 5, Default::default(), Default::default());
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        true
    }
}

fn wait_for_exit(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, 8000);
            let _ = CloseHandle(h);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--selftest") {
        selftest::run(&args[1..]);
        return;
    }
    // Restart / update: wait for the old copy to exit first.
    if let Some(pid) = args.iter().position(|a| a == "--after").and_then(|i| args.get(i + 1)).and_then(|p| p.parse::<u32>().ok()) {
        wait_for_exit(pid);
    }
    if already_running() {
        return;
    }
    let notice = store::migrate_from_electron();
    std::thread::spawn(features::apps::ensure_start_menu_shortcut);
    let rx = service::start();

    let icon = egui::IconData { rgba: brand::rgba(64), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Flare")
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_always_on_top()
            .with_resizable(false)
            .with_inner_size([ui::WIDTH, ui::HEIGHT])
            .with_position([-32000.0, -32000.0])
            .with_active(false)
            .with_icon(std::sync::Arc::new(icon)),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let result = eframe::run_native(
        "Flare",
        options,
        Box::new(move |cc| {
            let hwnd = match cc.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(w)) => w.hwnd.get(),
                _ => 0,
            };
            let ctx = cc.egui_ctx.clone();
            service::set_waker(move || {
                // Events are handled in the UI code, which doesn't run while the window is minimized. If
                // anything ever minimizes the launcher, bring it back (still invisible) so it hears them.
                win::unminimize(hwnd);
                ctx.request_repaint();
            });
            Ok(Box::new(ui::Flare::new(cc, rx, hwnd, notice)))
        }),
    );
    service::shutdown();
    if let Err(e) = result {
        win::alert(&format!("Flare could not start: {e}"));
    }
}
