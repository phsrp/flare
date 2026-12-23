//! The launcher: view stack, show/hide with a short fade, events from the service thread.
pub mod icons;
pub mod model;
pub mod paint;
pub mod render;
pub mod textures;
pub mod theme;

use crate::service::{self, Event};
use crate::store::{self, Settings, Usage};
use crate::win;
use model::*;
use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use theme::{Theme, Tint};

pub const WIDTH: f32 = 780.0;
pub const HEIGHT: f32 = 500.0;
pub const MARGIN: f32 = 12.0; // transparent margin for the shadow (not used by glass windows)
pub const FADE: Duration = Duration::from_millis(110); // open and close fade at the same speed

#[derive(Clone, Copy, PartialEq)]
pub enum ToastKind {
    Success,
    Failure,
    Busy,
}
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub until: Option<Instant>,
}
pub struct Panel {
    pub idx: usize,
    pub query: String,
    pub actions: Vec<Action>,
}
pub struct Modal {
    pub title: String,
    pub message: String,
    pub primary: String,
    pub destructive: bool,
    pub on_yes: Run,
}

pub struct Vis {
    pub shown: bool,
    pub alpha: f32,
    pub fade: Option<(f32, f32, Instant)>,
    pub shown_at: Instant,
    pub hidden_at: Instant,
    pub pinned: bool,
    pub reveal_in: u8,
}

pub struct Flare {
    pub ctx: egui::Context,
    pub s: Settings,
    pub theme: Theme,
    pub hwnd: isize,
    pub stack: Vec<View>,
    pub queue: Vec<Box<dyn FnOnce(&mut Flare)>>,
    pub usage: HashMap<String, Usage>,
    pub tex: textures::Textures,
    pub toast: Option<Toast>,
    pub panel: Option<Panel>,
    pub modal: Option<Modal>,
    pub vis: Vis,
    pub prev_hwnd: isize,
    rx: Receiver<Event>,
    pub loading: bool,
    pub last_command: Option<String>,
    pub focus_search: bool,
    pub hotkeys_failed: Vec<String>,
    pub hotkey_ids: Vec<String>,
    pub last_pointer: Option<egui::Pos2>,
    pub drag_from: Option<usize>,
    pub st: crate::features::State,
    pub overlay: crate::features::overlay::Overlay,
    pub system_dark: bool,
    pub quit: bool,
    pub started: Instant,
}

impl Flare {
    pub fn new(cc: &eframe::CreationContext<'_>, rx: Receiver<Event>, hwnd: isize, notice: Option<String>) -> Flare {
        let ctx = cc.egui_ctx.clone();
        setup_fonts(&ctx);
        // The window is transparent outside the card (room for its shadow): no panel background.
        ctx.all_styles_mut(|st| {
            st.visuals.panel_fill = egui::Color32::TRANSPARENT;
            st.visuals.window_fill = egui::Color32::TRANSPARENT;
        });
        let s = Settings::load();
        let system_dark = win::system_dark();
        let theme = Theme::new(&s.theme, s.glass, &s.accent, system_dark);
        let usage = store::load("usage");
        let mut app = Flare {
            tex: textures::Textures::new(ctx.clone()),
            ctx,
            s,
            theme,
            hwnd,
            stack: vec![],
            queue: vec![],
            usage,
            toast: None,
            panel: None,
            modal: None,
            vis: Vis { shown: false, alpha: 0.0, fade: None, shown_at: Instant::now(), hidden_at: Instant::now(), pinned: false, reveal_in: 0 },
            prev_hwnd: 0,
            rx,
            loading: false,
            last_command: None,
            focus_search: true,
            hotkeys_failed: vec![],
            hotkey_ids: vec![],
            last_pointer: None,
            drag_from: None,
            st: Default::default(),
            overlay: Default::default(),
            system_dark,
            quit: false,
            started: Instant::now(),
        };
        app.setup_window();
        app.style_egui();
        app.apply_settings_effects(true);
        crate::features::init(&mut app);
        let root = crate::features::root::view();
        app.stack.push(root);
        if let Some(n) = notice {
            service::send(service::Cmd::Notify { title: "Flare 2".into(), body: n });
        }
        if !store::exists("welcomed") {
            store::save("welcomed", &true);
            app.show(Some("welcome".into()));
        }
        app
    }

    // ------------------------------------------------------------ window setup and looks
    pub fn setup_window(&mut self) {
        let h = self.hwnd;
        if h == 0 {
            return;
        }
        // Tool window: never in the taskbar or Alt+Tab. Layered so the whole window can fade.
        win::set_ex_style(h, 0x80 | 0x80000, 0x40000);
        win::disable_transitions(h);
        service::watch_window(h, true);
        win::set_alpha(h, 0);
        win::set_click_through(h, true);
        self.apply_glass();
        self.park();
    }

    pub fn apply_glass(&mut self) {
        let h = self.hwnd;
        win::frame_shadow(h, self.s.glass);
        if self.s.glass {
            win::backdrop(h, true);
            win::dark_frame(h, self.theme.dark);
            win::corners(h, 2);
            win::border_color(h, self.theme.outline.map(Some));
        } else {
            win::backdrop(h, false);
            win::corners(h, 1);
            win::border_color(h, Some(None));
        }
    }

    pub fn window_size(&self) -> egui::Vec2 {
        let inset = if self.s.glass { MARGIN * 2.0 } else { 0.0 };
        let compact = self.s.window_size == "compact";
        egui::vec2(if compact { 680.0 } else { WIDTH } - inset, if compact { 420.0 } else { HEIGHT } - inset)
    }

    pub fn retheme(&mut self) {
        self.system_dark = win::system_dark();
        self.theme = Theme::new(&self.s.theme, self.s.glass, &self.s.accent, self.system_dark);
        self.apply_glass();
        self.style_egui();
        self.ctx.request_repaint();
    }

    /// egui's own colors (markdown, text fields) follow Flare's theme.
    pub fn style_egui(&self) {
        let t = self.theme.clone();
        self.ctx.all_styles_mut(|st| {
            st.visuals = if t.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
            let v = &mut st.visuals;
            v.panel_fill = egui::Color32::TRANSPARENT;
            // Popups (dropdown menus, color picker) need a solid background.
            v.window_fill = t.bg_solid;
            v.window_stroke.color = t.border;
            // Checkboxes, buttons, combo boxes: theme fills so the tick and labels stay readable.
            for (w, fill) in [(&mut v.widgets.inactive, t.field), (&mut v.widgets.hovered, t.hover), (&mut v.widgets.active, t.sel), (&mut v.widgets.open, t.sel)] {
                w.bg_fill = fill;
                w.weak_bg_fill = fill;
                w.bg_stroke.color = t.border;
            }
            v.widgets.hovered.bg_stroke.color = t.accent.gamma_multiply(0.6);
            v.widgets.noninteractive.bg_fill = t.field;
            v.widgets.noninteractive.weak_bg_fill = t.field;
            v.widgets.open.fg_stroke.color = t.text;
            v.override_text_color = None;
            v.widgets.noninteractive.fg_stroke.color = t.text;
            v.widgets.inactive.fg_stroke.color = t.text;
            v.widgets.hovered.fg_stroke.color = t.text;
            v.widgets.active.fg_stroke.color = t.text; // "strong" text: bold and headings
            v.widgets.noninteractive.bg_stroke.color = t.border;
            v.hyperlink_color = t.accent;
            v.selection.bg_fill = t.accent.gamma_multiply(0.35);
            v.selection.stroke.color = t.accent;
            v.text_cursor.stroke.color = t.accent;
            v.extreme_bg_color = t.code;
            v.faint_bg_color = t.code;
        });
    }

    /// Everything that has to happen outside the UI when settings change.
    pub fn apply_settings_effects(&mut self, first: bool) {
        use std::sync::atomic::Ordering::Relaxed;
        let s = self.s.clone();
        service::CFG.win_v.store(s.win_v_clipboard, Relaxed);
        service::CFG.win_h.store(s.win_h_dictation, Relaxed);
        service::CFG.hold.store(s.dictation_hold, Relaxed);
        service::CFG.snippets.store(s.snippet_expansion, Relaxed);
        crate::features::focus::set_list(&s.focus_block);
        self.register_hotkeys();
        let tip = format!("Flare: {}", crate::hotkey::pretty(&s.hotkey));
        service::send(service::Cmd::Tooltip(tip));
        if !first {
            self.retheme();
        }
        crate::features::system::set_launch_at_login(s.launch_at_login);
    }

    pub fn register_hotkeys(&mut self) {
        // id 1 = open Flare; 100 + i = hotkey_ids[i]
        let mut list = vec![];
        self.hotkey_ids.clear();
        if let Some((m, vk)) = crate::hotkey::parse(&self.s.hotkey) {
            list.push((1, m, vk, self.s.hotkey.clone()));
        }
        for (id, acc) in self.s.hotkeys.clone() {
            if acc.is_empty() {
                continue;
            }
            if let Some((m, vk)) = crate::hotkey::parse(&acc) {
                list.push((100 + self.hotkey_ids.len() as i32, m, vk, acc));
                self.hotkey_ids.push(id);
            }
        }
        service::send(service::Cmd::Hotkeys(list));
    }

    pub fn save_settings(&mut self) {
        self.s.save();
    }
    pub fn set(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.s);
        self.s.save();
        self.apply_settings_effects(false);
        for v in &mut self.stack {
            v.dirty = true;
        }
    }

    // ------------------------------------------------------------ show / hide
    pub fn is_shown(&self) -> bool {
        self.vis.shown
    }

    pub fn show(&mut self, command: Option<String>) {
        crate::features::apps::refresh_if_stale(self);
        let fg = win::foreground();
        if fg != 0 && fg != self.hwnd && !self.overlay.owns(fg) {
            self.prev_hwnd = fg;
        }
        let was = self.vis.shown;
        if !was && self.vis.hidden_at.elapsed().as_secs() >= self.s.pop_to_root_seconds as u64 {
            self.pop_to_root(true);
        }
        self.last_command = command.clone();
        if let Some(cmd) = command {
            self.pop_to_root(true);
            crate::features::run_command(self, &cmd, Default::default());
        }
        if !was {
            self.vis.shown_at = Instant::now();
        }
        let mid_fade = self.vis.fade.is_some_and(|f| f.1 == 0.0);
        self.vis.shown = true;
        let (x, y) = win::cursor();
        let (work, _) = win::monitor_at(x, y);
        let scale = win::dpi_scale(self.hwnd).max(1.0);
        let size = self.window_size() * scale;
        let wx = work.x + ((work.w as f32 - size.x) / 2.0) as i32;
        let wy = work.y + (work.h as f32 * 0.22) as i32;
        win::frame_shadow(self.hwnd, self.s.glass);
        win::set_pos(self.hwnd, wx, wy, size.x as i32, size.y as i32, true);
        win::set_click_through(self.hwnd, false);
        service::LAUNCHER_SHOWN.store(true, std::sync::atomic::Ordering::Relaxed);
        win::focus(self.hwnd);
        self.focus_search = true;
        if was {
            self.set_alpha(1.0);
            self.vis.fade = None;
        } else if mid_fade {
            self.vis.fade = Some((self.vis.alpha, 1.0, Instant::now()));
        } else {
            // Stay invisible until the fresh view has been painted, then fade in.
            self.set_alpha(0.0);
            self.vis.fade = None;
            self.vis.reveal_in = 2;
        }
        self.ctx.request_repaint();
    }

    pub fn hide(&mut self) {
        if !self.vis.shown {
            return;
        }
        self.vis.shown = false;
        self.vis.hidden_at = Instant::now();
        self.panel = None;
        self.vis.reveal_in = 0;
        self.vis.fade = Some((self.vis.alpha, 0.0, Instant::now()));
        self.ctx.request_repaint();
    }

    pub fn hide_now(&mut self) {
        self.vis.shown = false;
        self.vis.hidden_at = Instant::now();
        self.panel = None;
        self.vis.fade = None;
        self.vis.reveal_in = 0;
        self.park();
    }

    fn park(&mut self) {
        service::LAUNCHER_SHOWN.store(false, std::sync::atomic::Ordering::Relaxed);
        self.set_alpha(0.0);
        win::set_click_through(self.hwnd, true);
        let fg = win::foreground();
        // Opening floating notes from the launcher: the notes window gets the focus, not the old app.
        let notes = if self.overlay.notes_open { win::find_own_window("Floating Notes") } else { 0 };
        if notes != 0 && (fg == self.hwnd || fg == 0 || fg == notes) {
            win::focus(notes);
        } else if fg == self.hwnd || fg == 0 {
            // The app you came from may be closed by now: then the next open window gets the focus, or the
            // desktop. Never minimize the launcher to drop it: a minimized window's UI code doesn't run,
            // so Flare would stop hearing its own hotkey.
            if !win::focus(self.prev_hwnd) {
                let next = win::list_windows().into_iter().find(|w| !w.minimized && w.hwnd != self.hwnd).map(|w| w.hwnd);
                if !next.is_some_and(win::focus) {
                    win::focus(win::desktop());
                }
            }
        }
        win::set_pos(self.hwnd, -32000, -32000, self.window_size().x as i32, self.window_size().y as i32, false);
    }

    fn set_alpha(&mut self, a: f32) {
        self.vis.alpha = a;
        win::set_alpha(self.hwnd, (a.clamp(0.0, 1.0) * 255.0) as u8);
    }

    pub fn toggle(&mut self) {
        if self.vis.shown && win::foreground() == self.hwnd {
            self.hide();
        } else {
            self.show(None);
        }
    }

    fn tick_vis(&mut self) {
        if self.vis.reveal_in > 0 {
            self.vis.reveal_in -= 1;
            if self.vis.reveal_in == 0 && self.vis.shown {
                self.vis.fade = Some((0.0, 1.0, Instant::now()));
            }
            self.ctx.request_repaint();
        }
        if let Some((from, to, start)) = self.vis.fade {
            let t = (start.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0);
            let e = 1.0 - (1.0 - t).powi(3);
            self.set_alpha(from + (to - from) * e);
            if t >= 1.0 {
                self.vis.fade = None;
                if to == 0.0 {
                    self.park();
                }
            } else {
                self.ctx.request_repaint();
            }
        }
        // Clicking another app hides Flare. Right after opening, Windows sometimes hands focus back
        // to the previous app a moment later; that isn't you clicking away, so take focus back.
        if self.vis.shown && self.vis.fade.is_none() && !self.vis.pinned && self.modal.is_none() {
            let fg = win::foreground();
            if fg != self.hwnd && fg != 0 && !self.overlay.owns(fg) {
                if self.vis.shown_at.elapsed() < Duration::from_millis(600) {
                    win::focus(self.hwnd);
                } else {
                    self.hide();
                }
            }
        }
        if self.vis.shown {
            self.ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    /// Hide instantly and give focus back to the app you were in (before pasting into it).
    pub fn return_to_previous(&mut self) {
        self.hide_now();
        std::thread::sleep(Duration::from_millis(60));
        if self.prev_hwnd != 0 {
            win::focus(self.prev_hwnd);
        }
        std::thread::sleep(Duration::from_millis(90));
    }

    // ------------------------------------------------------------ view stack
    pub fn push(&mut self, mut v: View) {
        if let Some(cur) = self.stack.last_mut() {
            cur.dirty = true;
        }
        v.dirty = true;
        self.panel = None;
        self.focus_search = true;
        self.stack.push(v);
    }
    pub fn pop(&mut self) {
        self.panel = None;
        if self.stack.len() <= 1 {
            self.hide();
            return;
        }
        self.stack.pop();
        if let Some(v) = self.stack.last_mut() {
            v.dirty = true;
            v.keep_selection = true;
        }
        self.focus_search = true;
    }
    pub fn replace(&mut self, v: View) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
        self.push(v);
    }
    pub fn pop_to_root(&mut self, clear: bool) {
        self.stack.truncate(1);
        self.panel = None;
        self.modal = None;
        if let Some(root) = self.stack.first_mut() {
            if clear {
                root.query.clear();
                root.selected = 0;
            }
            root.dirty = true;
        }
        self.focus_search = true;
    }
    pub fn refresh(&mut self) {
        for v in &mut self.stack {
            v.dirty = true;
            v.keep_selection = true;
        }
        self.ctx.request_repaint();
    }
    /// Run something after this frame's UI pass (when the view stack is complete again).
    pub fn later(&mut self, f: impl FnOnce(&mut Flare) + 'static) {
        self.queue.push(Box::new(f));
        self.ctx.request_repaint();
    }
    pub fn run_action(&mut self, a: &Action) {
        self.panel = None;
        let run = a.run.clone();
        self.later(move |app| run(app));
    }
    fn run_queue(&mut self) {
        for _ in 0..8 {
            if self.queue.is_empty() {
                break;
            }
            let q = std::mem::take(&mut self.queue);
            for f in q {
                f(self);
            }
        }
    }

    // ------------------------------------------------------------ feedback
    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        let dur = match kind {
            ToastKind::Failure => Some(Instant::now() + Duration::from_millis(4500)),
            ToastKind::Success => Some(Instant::now() + Duration::from_millis(2200)),
            ToastKind::Busy => None,
        };
        self.toast = Some(Toast { text: text.into(), kind, until: dur });
        self.ctx.request_repaint();
    }
    pub fn ok(&mut self, text: impl Into<String>) {
        self.toast(text, ToastKind::Success)
    }
    pub fn fail(&mut self, text: impl Into<String>) {
        self.toast(text, ToastKind::Failure)
    }
    /// Small message near the bottom of the screen; hides the launcher.
    pub fn hud(&mut self, text: impl Into<String>) {
        let t = text.into();
        self.hide();
        self.overlay.hud(&t);
        self.ctx.request_repaint();
    }
    pub fn copy(&mut self, text: &str, msg: &str) {
        win::write_text(text);
        self.hud(msg);
    }
    pub fn confirm(&mut self, title: &str, message: &str, primary: &str, destructive: bool, on_yes: impl Fn(&mut Flare) + 'static) {
        self.modal = Some(Modal { title: title.into(), message: message.into(), primary: primary.into(), destructive, on_yes: std::rc::Rc::new(on_yes) });
    }

    pub fn bump_usage(&mut self, id: &str) {
        let u = self.usage.entry(id.to_string()).or_default();
        u.count += 1;
        u.last = store::now_ms();
        store::save("usage", &self.usage);
    }

    /// Paste text into the app you were in, then put your clipboard back.
    pub fn paste_text(&mut self, text: &str) {
        self.return_to_previous();
        crate::features::clipboard::paste_temporary(&crate::win::ClipData::Text(text.to_string()), 0);
    }

    pub fn emoji_tex(&mut self, e: &str) -> Option<egui::TextureId> {
        crate::features::emoji::texture(self, e)
    }

    // ------------------------------------------------------------ events
    fn process_events(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Event::Hotkey(id) => {
                    if id == 1 {
                        self.toggle();
                    } else if let Some(cmd) = self.hotkey_ids.get((id - 100) as usize).cloned() {
                        crate::features::run_hotkey(self, &cmd);
                    }
                }
                Event::HotkeysFailed(f) => {
                    let new: Vec<String> = f.iter().filter(|h| !self.hotkeys_failed.contains(h)).cloned().collect();
                    if !new.is_empty() && self.vis.shown {
                        self.fail(format!("{} is taken by another app", crate::hotkey::pretty(&new[0])));
                    }
                    self.hotkeys_failed = f;
                }
                Event::Tray(name) => match name {
                    "open" => self.show(None),
                    "quit" => self.quit = true,
                    "floating-notes" => crate::features::notes::toggle(self),
                    other => self.show(Some(other.to_string())),
                },
                Event::NotifyClick => crate::features::updater::notification_clicked(self),
                Event::Clipboard => crate::features::clipboard::on_change(self),
                Event::Expand { id, len } => crate::features::snippets::expand(self, &id, len),
                Event::WinV => {
                    if self.vis.shown && self.last_command.as_deref() == Some("clipboard-history") {
                        self.hide();
                    } else {
                        self.show(Some("clipboard-history".into()));
                    }
                }
                Event::WinH => crate::features::dictation::toggle(self),
                Event::HoldStart => crate::features::dictation::start(self, true),
                Event::HoldEnd => crate::features::dictation::stop(self),
                Event::HoldCancel | Event::Esc => crate::features::dictation::cancel(self),
                Event::Wake => {}
            }
        }
    }
}

impl eframe::App for Flare {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.tex.poll(&ctx);
        self.process_events();
        crate::features::tick(self);
        self.tick_vis();
        if let Some(t) = &self.toast {
            if t.until.is_some_and(|u| Instant::now() >= u) {
                self.toast = None;
            } else if let Some(u) = t.until {
                ctx.request_repaint_after(u - Instant::now());
            }
        }
        self.render(ui);
        self.run_queue();
        crate::features::overlay::show(self, &ctx);
        if self.quit {
            crate::features::shutdown(self);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn setup_fonts(ctx: &egui::Context) {
    use egui::{FontData, FontDefinitions, FontFamily};
    let mut defs = FontDefinitions::default();
    let fonts = std::path::Path::new(r"C:\Windows\Fonts");
    let mut add = |defs: &mut FontDefinitions, name: &str, file: &str, index: u32| -> bool {
        match std::fs::read(fonts.join(file)) {
            Ok(b) => {
                let mut fd = FontData::from_owned(b);
                fd.index = index;
                defs.font_data.insert(name.into(), std::sync::Arc::new(fd));
                true
            }
            Err(_) => false,
        }
    };
    let ui_font = add(&mut defs, "segoe", "segoeui.ttf", 0);
    let semi = add(&mut defs, "segoe-semi", "seguisb.ttf", 0);
    let symbol = add(&mut defs, "segoe-symbol", "seguisym.ttf", 0);
    let emoji = add(&mut defs, "segoe-emoji", "seguiemj.ttf", 0);
    let cjk = add(&mut defs, "yahei", "msyh.ttc", 0);
    let mono = add(&mut defs, "cascadia", "CascadiaMono.ttf", 0) || add(&mut defs, "cascadia", "consola.ttf", 0);
    defs.font_data.insert("ph".into(), std::sync::Arc::new(FontData::from_static(include_bytes!("../../assets/Phosphor.ttf"))));
    defs.font_data.insert("ph-fill".into(), std::sync::Arc::new(FontData::from_static(include_bytes!("../../assets/Phosphor-Fill.ttf"))));

    let mut fallbacks = vec![];
    if symbol {
        fallbacks.push("segoe-symbol".to_string());
    }
    if cjk {
        fallbacks.push("yahei".to_string());
    }
    if emoji {
        fallbacks.push("segoe-emoji".to_string());
    }
    fallbacks.push("ph".into());

    let prop = defs.families.entry(FontFamily::Proportional).or_default();
    if ui_font {
        prop.insert(0, "segoe".into());
    }
    let base_prop = prop.clone();
    prop.extend(fallbacks.clone());
    let mut semi_fam = vec![];
    if semi {
        semi_fam.push("segoe-semi".to_string());
    }
    semi_fam.extend(base_prop.clone());
    semi_fam.extend(fallbacks.clone());
    defs.families.insert(FontFamily::Name("semi".into()), semi_fam);
    let monof = defs.families.entry(FontFamily::Monospace).or_default();
    if mono {
        monof.insert(0, "cascadia".into());
    }
    monof.extend(fallbacks.clone());
    defs.families.insert(FontFamily::Name("ph".into()), vec!["ph".into()]);
    defs.families.insert(FontFamily::Name("ph-fill".into()), vec!["ph-fill".into(), "ph".into()]);
    let mut em = vec![];
    if emoji {
        em.push("segoe-emoji".to_string());
    }
    em.extend(base_prop);
    em.extend(fallbacks);
    defs.families.insert(FontFamily::Name("emoji".into()), em);
    ctx.set_fonts(defs);
}

pub fn tile(g: &'static str, t: Tint) -> Icon {
    Icon::Tile(g, t)
}
