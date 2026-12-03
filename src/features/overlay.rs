//! Extra windows next to the launcher: HUD, dictation pill, floating notes, confetti and the color picker.
use super::*;
use crate::ui::paint::*;
use crate::win::{self, R};
use egui::{Align2, Color32, Pos2, Rect, Stroke, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq)]
pub enum PillState {
    Listening,
    Transcribing,
    Cleaning,
    Message(String),
}

pub struct Pill {
    pub state: PillState,
    pub level: f32,
    pub since: Instant,
}

struct Particle {
    p: Pos2,
    v: egui::Vec2,
    rot: f32,
    spin: f32,
    color: Color32,
    size: f32,
}

pub struct Picker {
    tex: egui::TextureHandle,
    img: image::RgbaImage,
    mon: R,
}

#[derive(Default)]
pub struct Overlay {
    hud: Option<(String, Instant)>,
    pub pill: Option<Pill>,
    pub notes_open: bool,
    pub notes_pinned: bool,
    pub notes_focus: bool,
    confetti: Option<(Instant, Vec<Particle>, R)>,
    picker: Option<Picker>,
    picker_request: bool,
}

impl Overlay {
    pub fn hud(&mut self, text: &str) {
        self.hud = Some((text.to_string(), Instant::now()));
    }
    /// Any window of ours (so clicking one doesn't count as leaving Flare).
    pub fn owns(&self, hwnd: isize) -> bool {
        hwnd != 0 && win::window_pid(hwnd) == std::process::id()
    }
}

fn scale(app: &Flare) -> f32 {
    win::dpi_scale(app.hwnd).max(1.0)
}

/// Bottom-center spot on the monitor with the mouse, in points.
fn bottom_center(app: &Flare, size: egui::Vec2, from_bottom: f32) -> Pos2 {
    let (x, y) = win::cursor();
    let (work, _) = win::monitor_at(x, y);
    let s = scale(app);
    pos2(work.x as f32 / s + (work.w as f32 / s - size.x) / 2.0, (work.y + work.h) as f32 / s - size.y - from_bottom)
}

/// Remove Windows' square drop shadow from an overlay window (once per window).
pub fn strip_frame(title: &str) {
    thread_local! {
        static DONE: std::cell::RefCell<std::collections::HashSet<isize>> = Default::default();
    }
    let h = win::find_own_window(title);
    if h != 0 && DONE.with(|d| d.borrow_mut().insert(h)) {
        win::frame_shadow(h, false);
        win::set_ex_style(h, 0x80, 0x40000); // tool window: not in Alt+Tab or the taskbar
        crate::service::watch_window(h, false);
    }
}

fn popup(title: &str, pos: Pos2, size: egui::Vec2, passthrough: bool) -> ViewportBuilder {
    ViewportBuilder::default()
        .with_title(title)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false)
        .with_active(!passthrough)
        .with_mouse_passthrough(passthrough)
        .with_position(pos)
        .with_inner_size(size)
}

pub fn confetti(app: &mut Flare) {
    app.hide();
    let (x, y) = win::cursor();
    let (_, full) = win::monitor_at(x, y);
    let s = scale(app);
    let (w, h) = (full.w as f32 / s, full.h as f32 / s);
    let colors = [0xff6363, 0xffd60a, 0x30d158, 0x0a84ff, 0xbf5af2, 0xff9f0a, 0x64d2ff, 0xff375f];
    let mut rnd = [0u8; 2400];
    win::random(&mut rnd);
    let r = |i: usize| rnd[i % rnd.len()] as f32 / 255.0;
    let parts = (0..300)
        .map(|i| {
            let left = i % 2 == 0;
            let k = i * 8;
            let angle = if left { -1.05 - r(k) * 0.5 } else { -2.09 + r(k) * 0.5 };
            let speed = 900.0 + r(k + 1) * 900.0;
            let c = colors[(rnd[k + 2] as usize) % colors.len()];
            Particle {
                p: pos2(if left { 0.0 } else { w }, h * (0.75 + r(k + 3) * 0.2)),
                v: egui::Vec2::angled(angle) * speed,
                rot: r(k + 4) * 6.28,
                spin: (r(k + 5) - 0.5) * 14.0,
                color: Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8),
                size: 6.0 + r(k + 6) * 7.0,
            }
        })
        .collect();
    app.overlay.confetti = Some((Instant::now(), parts, full));
}

pub fn start_picker(app: &mut Flare) {
    app.overlay.picker_request = true;
    app.ctx.request_repaint_after(Duration::from_millis(180)); // let the launcher fade away first
}

/// Copy the pixels of a screen area.
pub fn capture(r: R) -> Option<image::RgbaImage> {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, r.w, r.h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, r.w, r.h, Some(screen), r.x, r.y, SRCCOPY | CAPTUREBLT).is_ok();
        SelectObject(mem, old);
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: r.w, biHeight: -r.h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut px = vec![0u8; (r.w * r.h * 4) as usize];
        let n = GetDIBits(mem, bmp, 0, r.h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !ok || n == 0 {
            return None;
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        image::RgbaImage::from_raw(r.w as u32, r.h as u32, px)
    }
}

pub fn show(app: &mut Flare, ctx: &egui::Context) {
    show_hud(app, ctx);
    show_pill(app, ctx);
    show_confetti(app, ctx);
    if app.overlay.picker_request && !app.is_shown() && app.vis.alpha == 0.0 {
        app.overlay.picker_request = false;
        let (x, y) = win::cursor();
        let (_, full) = win::monitor_at(x, y);
        if let Some(img) = capture(full) {
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            let tex = ctx.load_texture("picker-shot", ci, egui::TextureOptions::NEAREST);
            app.overlay.picker = Some(Picker { tex, img, mon: full });
        } else {
            app.overlay.hud("Couldn't capture the screen");
        }
    } else if app.overlay.picker_request {
        ctx.request_repaint_after(Duration::from_millis(30));
    }
    show_picker(app, ctx);
    if app.overlay.notes_open {
        super::notes::window(app, ctx);
    }
    let o = &app.overlay;
    for (on, title) in [(o.hud.is_some(), "Flare HUD"), (o.pill.is_some(), "Flare Dictation"), (o.confetti.is_some(), "Flare Confetti"), (o.picker.is_some(), "Flare Color Picker"), (o.notes_open, "Floating Notes")] {
        if on {
            strip_frame(title);
        }
    }
}

fn show_hud(app: &mut Flare, ctx: &egui::Context) {
    let Some((text, at)) = app.overlay.hud.clone() else { return };
    let life = Duration::from_millis(1600);
    if at.elapsed() >= life {
        app.overlay.hud = None;
        return;
    }
    ctx.request_repaint_after(life - at.elapsed());
    let size = vec2(420.0, 64.0);
    let pos = bottom_center(app, size, 110.0);
    let t = app.theme.clone();
    let fade = (1.0 - (at.elapsed().as_secs_f32() - 1.35).max(0.0) / 0.25).clamp(0.0, 1.0);
    if fade < 1.0 {
        ctx.request_repaint();
    }
    ctx.show_viewport_immediate(ViewportId::from_hash_of("flare-hud"), popup("Flare HUD", pos, size, true), |ui, _| {
        let p = ui.painter();
        let rect = ui.max_rect();
        let tw = text_width(p, &text, font(14.0)) + 64.0;
        let pill = Rect::from_center_size(rect.center(), vec2(tw.min(rect.width() - 8.0), 44.0));
        p.rect_filled(pill, r(22.0), t.bg_solid.gamma_multiply(fade));
        p.rect_stroke(pill, r(22.0), Stroke::new(1.0, t.border.gamma_multiply(fade)), egui::StrokeKind::Inside);
        glyph(p, pos2(pill.min.x + 24.0, pill.center().y), l("CircleCheck"), 16.0, crate::ui::theme::GREEN_OK.gamma_multiply(fade));
        text_at(p, pos2(pill.min.x + 40.0, pill.center().y), Align2::LEFT_CENTER, &text, font(14.0), t.text.gamma_multiply(fade), pill.width() - 52.0);
    });
}

fn show_pill(app: &mut Flare, ctx: &egui::Context) {
    let Some(pill) = &app.overlay.pill else { return };
    let size = vec2(360.0, 72.0);
    let pos = bottom_center(app, size, 24.0);
    let t = app.theme.clone();
    let (state, level, since) = (pill.state.clone(), pill.level, pill.since);
    ctx.request_repaint_after(Duration::from_millis(33));
    ctx.show_viewport_immediate(ViewportId::from_hash_of("flare-pill"), popup("Flare Dictation", pos, size, true), |ui, _| {
        let p = ui.painter();
        let rect = ui.max_rect();
        let w = match &state {
            PillState::Message(m) => (text_width(p, m, font(13.5)) + 64.0).clamp(180.0, rect.width() - 8.0),
            _ => 200.0,
        };
        let body = Rect::from_center_size(rect.center(), vec2(w, 44.0));
        p.rect_filled(body, r(22.0), t.bg_solid);
        p.rect_stroke(body, r(22.0), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        let time = since.elapsed().as_secs_f32();
        match &state {
            PillState::Listening => {
                // Red dot + live level bars.
                let dot = pos2(body.min.x + 24.0, body.center().y);
                p.circle_filled(dot, 5.0 + (time * 4.0).sin().abs() * 1.5, crate::ui::theme::RED_ERR);
                for i in 0..12 {
                    let phase = (time * 9.0 + i as f32 * 0.7).sin() * 0.5 + 0.5;
                    let hgt = 4.0 + (level.clamp(0.0, 1.0) * 22.0) * (0.35 + 0.65 * phase);
                    let x = body.min.x + 46.0 + i as f32 * 8.0;
                    p.rect_filled(Rect::from_center_size(pos2(x, body.center().y), vec2(4.0, hgt)), r(2.0), t.text2);
                }
                text_at(p, pos2(body.max.x - 18.0, body.center().y), Align2::RIGHT_CENTER, &format!("{:.0}s", time.floor()), font(12.5), t.text3, 40.0);
            }
            PillState::Transcribing | PillState::Cleaning => {
                spinner(p, pos2(body.min.x + 26.0, body.center().y), 7.0, t.accent, t.border, time as f64);
                let label = if state == PillState::Transcribing { "Transcribing…" } else { "Cleaning up…" };
                text_at(p, pos2(body.min.x + 44.0, body.center().y), Align2::LEFT_CENTER, label, font(13.5), t.text, body.width() - 56.0);
            }
            PillState::Message(m) => {
                glyph(p, pos2(body.min.x + 24.0, body.center().y), l("Mic"), 15.0, t.text2);
                text_at(p, pos2(body.min.x + 40.0, body.center().y), Align2::LEFT_CENTER, m, font(13.5), t.text, body.width() - 52.0);
            }
        }
    });
}

fn show_confetti(app: &mut Flare, ctx: &egui::Context) {
    let s = scale(app);
    let Some((start, parts, mon)) = &mut app.overlay.confetti else { return };
    let el = start.elapsed().as_secs_f32();
    if el > 4.0 {
        app.overlay.confetti = None;
        return;
    }
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    for p in parts.iter_mut() {
        p.v.y += 1500.0 * dt;
        p.v *= 1.0 - 1.2 * dt;
        p.p += p.v * dt;
        p.rot += p.spin * dt;
    }
    let mon = *mon;
    let alpha = (1.0 - (el - 3.2).max(0.0) / 0.8).clamp(0.0, 1.0);
    let pos = pos2(mon.x as f32 / s, mon.y as f32 / s);
    let size = vec2(mon.w as f32 / s, mon.h as f32 / s);
    let shapes: Vec<(Pos2, f32, f32, Color32)> = parts.iter().map(|p| (p.p, p.rot, p.size, p.color.gamma_multiply(alpha))).collect();
    ctx.request_repaint();
    ctx.show_viewport_immediate(ViewportId::from_hash_of("flare-confetti"), popup("Flare Confetti", pos, size, true), |ui, _| {
        let p = ui.painter();
        for (c, rot, sz, col) in &shapes {
            let (sn, cs) = rot.sin_cos();
            let hw = sz / 2.0;
            let hh = sz / 4.0;
            let pts: Vec<Pos2> = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].iter().map(|(x, y)| pos2(c.x + x * cs - y * sn * (0.4 + 0.6 * (rot * 1.7).cos().abs()), c.y + x * sn + y * cs)).collect();
            p.add(egui::Shape::convex_polygon(pts, *col, Stroke::NONE));
        }
    });
}

fn show_picker(app: &mut Flare, ctx: &egui::Context) {
    let s = scale(app);
    let Some(pk) = &app.overlay.picker else { return };
    let mon = pk.mon;
    let tex = pk.tex.id();
    let pos = pos2(mon.x as f32 / s, mon.y as f32 / s);
    let size = vec2(mon.w as f32 / s, mon.h as f32 / s);
    let mut result: Option<Option<[u8; 3]>> = None;
    let img = &pk.img;
    let t = app.theme.clone();
    ctx.show_viewport_immediate(ViewportId::from_hash_of("flare-picker"), popup("Flare Color Picker", pos, size, false), |ui, _| {
        let rect = ui.max_rect();
        let p = ui.painter();
        p.image(tex, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        let ptr = ui.ctx().input(|i| i.pointer.hover_pos());
        let px_at = |q: Pos2| -> (i32, i32) { (((q.x - rect.min.x) * s) as i32, ((q.y - rect.min.y) * s) as i32) };
        let get = |x: i32, y: i32| -> [u8; 3] {
            let x = x.clamp(0, img.width() as i32 - 1) as u32;
            let y = y.clamp(0, img.height() as i32 - 1) as u32;
            let c = img.get_pixel(x, y);
            [c[0], c[1], c[2]]
        };
        if let Some(q) = ptr {
            let (cx, cy) = px_at(q);
            // Magnifier: 11×11 pixels, 12 points each.
            let cell = 12.0;
            let n = 11;
            let mag = vec2(cell * n as f32, cell * n as f32);
            let mut origin = q + vec2(24.0, 24.0);
            if origin.x + mag.x > rect.max.x {
                origin.x = q.x - 24.0 - mag.x;
            }
            if origin.y + mag.y + 34.0 > rect.max.y {
                origin.y = q.y - 24.0 - mag.y - 34.0;
            }
            let box_ = Rect::from_min_size(origin, mag);
            p.rect_filled(box_.expand(3.0), r(8.0), Color32::from_gray(20));
            for j in 0..n {
                for i in 0..n {
                    let c = get(cx + i - n / 2, cy + j - n / 2);
                    p.rect_filled(Rect::from_min_size(origin + vec2(i as f32 * cell, j as f32 * cell), vec2(cell, cell)), 0.0, Color32::from_rgb(c[0], c[1], c[2]));
                }
            }
            let mid = Rect::from_min_size(origin + vec2((n / 2) as f32 * cell, (n / 2) as f32 * cell), vec2(cell, cell));
            p.rect_stroke(mid, 0.0, Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Outside);
            let c = get(cx, cy);
            let hex = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
            let label = Rect::from_min_size(pos2(box_.min.x - 3.0, box_.max.y + 6.0), vec2(mag.x + 6.0, 26.0));
            p.rect_filled(label, r(6.0), t.bg_solid);
            p.circle_filled(pos2(label.min.x + 14.0, label.center().y), 6.0, Color32::from_rgb(c[0], c[1], c[2]));
            text_at(p, pos2(label.min.x + 26.0, label.center().y), Align2::LEFT_CENTER, &hex, mono(13.0), t.text, mag.x);
            if ui.ctx().input(|i| i.pointer.primary_clicked()) {
                result = Some(Some(c));
            }
        }
        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape) || i.pointer.secondary_clicked() || i.viewport().close_requested()) {
            result = Some(None);
        }
        // Make sure the picker has the keyboard (for Esc).
        if !ui.ctx().input(|i| i.focused) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
        }
    });
    ctx.request_repaint();
    if let Some(r) = result {
        app.overlay.picker = None;
        if let Some(rgb) = r {
            super::extras::color_picked(app, rgb);
        }
    }
}
