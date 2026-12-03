//! Settings (tabs), the welcome page and the feature tour.
use super::*;
use crate::ui::paint::*;
use egui::{Color32, RichText, Ui};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TABS: [(&str, &str, &str); 6] = [("general", "General", "Settings"), ("ai", "AI", "Sparkles"), ("clipboard", "Clipboard", "Clipboard"), ("dictation", "Dictation", "Mic"), ("extensions", "Extensions", "Blocks"), ("advanced", "Advanced", "Wrench")];
const LABEL_W: f32 = 150.0;

pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("settings", "Flare Settings", "Flare", t("Settings", Tint::Gray), &["preferences", "config", "api key", "hotkey", "options"], |app, o| {
        let v = settings_view(o.query.as_deref().unwrap_or("general"));
        app.push(v);
    }));
    v.push(cmd("feature-tour", "Feature Tour", "Flare", t("Map", Tint::Red), &["help", "guide", "tutorial", "what can"], |app, _| app.push(tour_view())));
}

pub fn settings_view(tab: &str) -> View {
    let (i, query) = match TABS.iter().position(|x| x.0 == tab) {
        Some(i) => (i, String::new()),
        None => (4, tab.to_string()),
    };
    let mut v = View::custom("settings", "Settings", t("Settings", Tint::Gray), Box::new(SettingsView { tab: i, ..Default::default() }));
    v.placeholder = "Search settings and extensions…".into();
    v.query = query;
    v
}

#[derive(Default)]
struct SettingsView {
    tab: usize,
    loaded: bool,
    buf: HashMap<&'static str, String>,
    aliases: HashMap<String, String>,
    dirty_at: Option<Instant>,
    recording: Option<String>,
    mcp_status: Arc<Mutex<String>>,
}

fn lines(s: &str) -> Vec<String> {
    s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

impl SettingsView {
    fn load(&mut self, app: &Flare) {
        let s = &app.s;
        for (k, v) in [
            ("anthropic", s.anthropic_key.clone()),
            ("gemini", s.gemini_key.clone()),
            ("prompt", s.ai_system_prompt.clone()),
            ("mcp", s.mcp_servers.clone()),
            ("words", s.dictation_words.join("\n")),
            ("roots", s.file_roots.join("\n")),
            ("scripts", s.scripts_folder.clone()),
            ("ignore", s.clipboard_ignore_apps.clone()),
        ] {
            self.buf.insert(k, v);
        }
        self.aliases = s.aliases.clone().into_iter().collect();
        self.loaded = true;
    }
    fn b(&mut self, k: &'static str) -> &mut String {
        self.buf.entry(k).or_default()
    }
    /// Save text fields that changed (debounced while typing, and when you leave Settings).
    fn commit(&mut self, app: &mut Flare) {
        self.dirty_at = None;
        if !self.loaded {
            return;
        }
        let g = |k: &str| self.buf.get(k).cloned().unwrap_or_default();
        let s = &app.s;
        let keys_changed = g("anthropic").trim() != s.anthropic_key || g("gemini").trim() != s.gemini_key;
        let mcp_changed = g("mcp") != s.mcp_servers;
        let mut aliases = std::collections::BTreeMap::new();
        for (k, v) in &self.aliases {
            if !v.trim().is_empty() {
                aliases.insert(k.clone(), v.trim().to_string());
            }
        }
        let changed = keys_changed
            || mcp_changed
            || g("prompt") != s.ai_system_prompt
            || lines(&g("words")) != s.dictation_words
            || lines(&g("roots")) != s.file_roots
            || g("scripts").trim() != s.scripts_folder
            || g("ignore").trim() != s.clipboard_ignore_apps
            || aliases != s.aliases;
        if !changed {
            return;
        }
        let roots_changed = lines(&g("roots")) != s.file_roots;
        app.set(|s| {
            s.anthropic_key = g("anthropic").trim().into();
            s.gemini_key = g("gemini").trim().into();
            s.ai_system_prompt = g("prompt");
            s.mcp_servers = g("mcp");
            s.dictation_words = lines(&g("words"));
            s.file_roots = lines(&g("roots"));
            s.scripts_folder = g("scripts").trim().into();
            s.clipboard_ignore_apps = g("ignore").trim().into();
            s.aliases = aliases;
        });
        if roots_changed {
            super::files::reindex(app);
        }
        if mcp_changed {
            match super::mcp::configure(&app.s.mcp_servers) {
                Err(e) => app.fail(format!("MCP config: {e}")),
                Ok(()) => {
                    let names = super::mcp::names();
                    app.ok(if names.is_empty() { "Saved".to_string() } else { format!("Saved · {}", names.iter().map(|n| format!("@{n}")).collect::<Vec<_>>().join(", ")) });
                }
            }
        } else if keys_changed {
            app.ok("Key saved, loading models…");
        } else {
            app.ok("Saved");
        }
    }
    fn touch(&mut self) {
        self.dirty_at = Some(Instant::now());
    }
}

// ------------------------------------------------------------------ small widgets
fn row(ui: &mut Ui, th: &crate::ui::theme::Theme, label: &str, info: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(LABEL_W, 22.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(label).font(font(13.0)).color(th.text2));
        });
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - 8.0);
            add(ui);
            if !info.is_empty() {
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(info).font(font(12.0)).color(th.text3)).wrap());
            }
        });
    });
    ui.add_space(12.0);
}

fn combo<T: PartialEq + Clone>(ui: &mut Ui, id: &str, cur: &T, opts: &[(T, String)], w: f32) -> Option<T> {
    let mut v = cur.clone();
    let shown = opts.iter().find(|o| o.0 == *cur).map(|o| o.1.clone()).unwrap_or_default();
    egui::ComboBox::from_id_salt(id).selected_text(shown).width(w).height(320.0).show_ui(ui, |ui| {
        for (val, label) in opts {
            ui.selectable_value(&mut v, val.clone(), label);
        }
    });
    (v != *cur).then_some(v)
}

fn check(ui: &mut Ui, on: bool, text: &str) -> Option<bool> {
    let mut v = on;
    ui.checkbox(&mut v, RichText::new(text).font(font(13.0))).changed().then_some(v)
}

/// A shortcut recorder. Returns the new accelerator ("" = removed).
fn hotkey(ui: &mut Ui, th: &crate::ui::theme::Theme, id: &str, value: &str, recording: &mut Option<String>, w: f32, enabled: bool) -> Option<String> {
    let rec = recording.as_deref() == Some(id);
    let text = if rec {
        "Press keys…  (Esc cancels)".to_string()
    } else if value.is_empty() {
        "Record hotkey".to_string()
    } else {
        crate::hotkey::pretty(value)
    };
    let color = if rec { th.accent } else if value.is_empty() { th.text3 } else { th.text };
    let resp = ui.add_enabled(enabled, egui::Button::new(RichText::new(text).font(mono(12.5)).color(color)).min_size(egui::vec2(w, 26.0)));
    if resp.clicked() {
        *recording = if rec { None } else { Some(id.to_string()) };
    }
    if !rec {
        return None;
    }
    let got = ui.input_mut(|i| {
        let mut out = None;
        i.events.retain(|e| match e {
            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                out = Some((*key, *modifiers));
                false
            }
            egui::Event::Text(_) => false,
            _ => true,
        });
        out
    });
    let (key, m) = got?;
    match key {
        egui::Key::Escape => {
            *recording = None;
            None
        }
        egui::Key::Backspace | egui::Key::Delete => {
            *recording = None;
            Some(String::new())
        }
        _ => {
            let acc = crate::hotkey::from_egui(key, m)?;
            // A global hotkey needs a modifier (F-keys excepted) or it would steal normal typing.
            if !(m.ctrl || m.alt || m.shift) && !acc.starts_with('F') {
                return None;
            }
            *recording = None;
            Some(acc)
        }
    }
}

fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

// ------------------------------------------------------------------ the view
impl Custom for SettingsView {
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn wants_search(&self) -> bool {
        self.recording.is_none()
    }
    fn captures_keys(&self) -> bool {
        self.recording.is_some()
    }
    fn tick(&mut self, app: &mut Flare) {
        if self.dirty_at.is_some_and(|t| t.elapsed() > Duration::from_millis(700)) {
            self.commit(app);
        }
        if self.dirty_at.is_some() {
            app.ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
    fn key(&mut self, app: &mut Flare, combo: &str, _q: &mut String) -> bool {
        match combo {
            "ctrl+tab" | "ctrl+shift+tab" => {
                self.commit(app);
                let n = TABS.len();
                self.tab = if combo == "ctrl+tab" { (self.tab + 1) % n } else { (self.tab + n - 1) % n };
                true
            }
            "escape" => {
                self.commit(app);
                false
            }
            _ => false,
        }
    }
    fn actions(&mut self, _app: &mut Flare) -> Vec<Action> {
        vec![
            Action::new("Close Settings", l("X"), |app| {
                with_settings(app, |s, app| s.commit(app));
                app.pop();
            }),
            Action::new("Next Tab", l("ArrowRight"), |app| {
                with_settings(app, |s, app| {
                    s.commit(app);
                    s.tab = (s.tab + 1) % TABS.len();
                });
            })
            .key("ctrl+tab"),
            Action::new("Feature Tour", l("Map"), |app| app.push(tour_view())),
        ]
    }
    fn ui(&mut self, app: &mut Flare, ui: &mut Ui, query: &mut String) {
        if !self.loaded {
            self.load(app);
        }
        if !query.is_empty() && self.tab != 4 {
            self.tab = 4;
        }
        let th = app.theme.clone();
        let rect = ui.max_rect();
        // Tabs
        let tabs = egui::Rect::from_min_size(rect.min + egui::vec2(16.0, 10.0), egui::vec2(rect.width() - 32.0, 30.0));
        let p = ui.painter().clone();
        let mut x = tabs.min.x;
        for (i, (_, label, icon)) in TABS.iter().enumerate() {
            let w = text_width(&p, label, font(13.0)) + 40.0;
            let r = egui::Rect::from_min_size(egui::pos2(x, tabs.min.y), egui::vec2(w, 30.0));
            let resp = ui.interact(r, ui.id().with(("tab", i)), egui::Sense::click());
            let active = i == self.tab;
            if active || resp.hovered() {
                p.rect_filled(r, crate::ui::paint::r(8.0), if active { th.sel } else { th.hover });
            }
            let c = if active { th.text } else { th.text2 };
            glyph(&p, egui::pos2(r.min.x + 16.0, r.center().y), l(icon), 14.0, c);
            text_at(&p, egui::pos2(r.min.x + 28.0, r.center().y), egui::Align2::LEFT_CENTER, label, if active { semi(13.0) } else { font(13.0) }, c, w);
            if resp.clicked() && !active {
                self.commit(app);
                self.tab = i;
                if i != 4 {
                    query.clear();
                }
            }
            x += w + 4.0;
        }
        let body = egui::Rect::from_min_max(egui::pos2(rect.min.x, tabs.max.y + 10.0), rect.max);
        p.hline(body.x_range(), body.min.y - 1.0, egui::Stroke::new(1.0, th.border));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        if self.tab == 4 {
            self.extensions(app, &mut child, &th, query);
            return;
        }
        egui::ScrollArea::vertical().id_salt(("settings", self.tab)).auto_shrink([false, false]).show(&mut child, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 8, right: 24, top: 16, bottom: 16 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                match self.tab {
                    0 => self.general(app, ui, &th),
                    1 => self.ai(app, ui, &th),
                    2 => self.clipboard(app, ui, &th),
                    3 => self.dictation(app, ui, &th),
                    _ => self.advanced(app, ui, &th),
                }
            });
        });
    }
}

fn with_settings(app: &mut Flare, f: impl FnOnce(&mut SettingsView, &mut Flare)) {
    let Some(mut v) = app.stack.pop() else { return };
    if let Body::Custom(c) = &mut v.body {
        if let Some(s) = c.as_any().downcast_mut::<SettingsView>() {
            f(s, app);
        }
    }
    app.stack.push(v);
}

impl SettingsView {
    fn general(&mut self, app: &mut Flare, ui: &mut Ui, th: &crate::ui::theme::Theme) {
        let s = app.s.clone();
        let info = if s.win_key_opens { "Off while the Windows key opens Flare. Untick “Windows Key” below to use this instead." } else { "Global shortcut that opens Flare from anywhere." };
        row(ui, th, "Flare Hotkey", info, |ui| {
            if let Some(acc) = hotkey(ui, th, "__flare", &s.hotkey, &mut self.recording, 200.0, !s.win_key_opens) {
                if acc.is_empty() {
                    app.fail("The Flare hotkey can't be empty");
                } else {
                    app.set(|s| s.hotkey = acc.clone());
                    app.ok(format!("Hotkey set to {}", crate::hotkey::pretty(&acc)));
                }
            }
        });
        row(ui, th, "Windows Key", "Hold it to open the real Start menu. Win + other keys (Win+E, Win+L, Win+Tab…) keep working.", |ui| {
            if let Some(v) = check(ui, s.win_key_opens, "Tap the Windows key to open Flare") {
                app.set(|s| s.win_key_opens = v);
            }
        });
        row(ui, th, "Win + V", "", |ui| {
            if let Some(v) = check(ui, s.win_v_clipboard, "Open Flare Clipboard History instead of Windows'") {
                app.set(|s| s.win_v_clipboard = v);
            }
        });
        row(ui, th, "Win + H", "When Flare isn't running, Windows' own Win+V and Win+H work as usual.", |ui| {
            if let Some(v) = check(ui, s.win_h_dictation, "Start Flare Dictation instead of Windows voice typing") {
                app.set(|s| s.win_h_dictation = v);
            }
        });
        let themes: Vec<(String, String)> = [("system", "Follow Windows"), ("dark", "Dark"), ("light", "Light"), ("rosepine", "Rosé Pine"), ("rosepine-moon", "Rosé Pine Moon"), ("rosepine-dawn", "Rosé Pine Dawn (light)")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        row(ui, th, "Appearance", "", |ui| {
            if let Some(v) = combo(ui, "theme", &s.theme, &themes, 220.0) {
                app.set(|s| s.theme = v);
            }
        });
        row(ui, th, "Liquid Glass", "Your desktop shows through, blurred.", |ui| {
            if let Some(v) = check(ui, s.glass, "See-through frosted glass window") {
                app.set(|s| s.glass = v);
                app.apply_glass();
            }
        });
        row(ui, th, "Accent Color", "", |ui| {
            ui.horizontal(|ui| {
                let mut c = crate::ui::theme::parse_color(&s.accent).unwrap_or(Color32::from_rgb(0xff, 0x63, 0x63));
                if ui.color_edit_button_srgba(&mut c).changed() {
                    app.set(|s| s.accent = hex(c));
                }
                ui.label(RichText::new(&s.accent).font(mono(12.5)).color(th.text3));
                if s.accent != "#ff6363" && ui.small_button("Reset").clicked() {
                    app.set(|s| s.accent = "#ff6363".into());
                }
            });
        });
        row(ui, th, "Startup", "", |ui| {
            if let Some(v) = check(ui, s.launch_at_login, "Launch Flare when you sign in") {
                app.set(|s| s.launch_at_login = v);
            }
        });
        let pop: Vec<(u32, String)> = [(0, "Immediately"), (30, "After 30 seconds"), (90, "After 90 seconds"), (600, "After 10 minutes"), (u32::MAX, "Never")].iter().map(|(a, b)| (*a, b.to_string())).collect();
        row(ui, th, "Pop to Root Search", "When reopening Flare, go back to root search after this much time.", |ui| {
            if let Some(v) = combo(ui, "pop", &s.pop_to_root_seconds, &pop, 220.0) {
                app.set(|s| s.pop_to_root_seconds = v);
            }
        });
        row(ui, th, "Root Search", "", |ui| {
            if let Some(v) = check(ui, s.show_recent, "Show suggestions (recently used) when search is empty") {
                app.set(|s| s.show_recent = v);
            }
        });
        row(ui, th, "Text Expansion", "", |ui| {
            if let Some(v) = check(ui, s.snippet_expansion, "Expand snippet keywords as you type in any app") {
                app.set(|s| s.snippet_expansion = v);
            }
        });
    }

    fn ai(&mut self, app: &mut Flare, ui: &mut Ui, th: &crate::ui::theme::Theme) {
        let s = app.s.clone();
        ui.horizontal(|ui| {
            ui.add_space(LABEL_W + 14.0);
            ui.label(RichText::new(format!("{}  Keys are encrypted with Windows' data protection and only ever sent to Anthropic or Google.", l("ShieldCheck"))).font(font(12.0)).color(th.text3));
        });
        ui.add_space(12.0);
        let w = (ui.available_width() - LABEL_W - 40.0).min(420.0);
        let mut touched = false;
        row(ui, th, "Claude API Key", "Get one at console.anthropic.com → API Keys.", |ui| {
            touched |= ui.add(egui::TextEdit::singleline(self.b("anthropic")).password(true).hint_text("sk-ant-…").desired_width(w)).changed();
        });
        row(ui, th, "Gemini API Key", "Get one at aistudio.google.com → Get API key.", |ui| {
            touched |= ui.add(egui::TextEdit::singleline(self.b("gemini")).password(true).hint_text("AIza…").desired_width(w)).changed();
        });
        let models = super::ai::model_options(app);
        row(ui, th, "Default Model", "Used by AI Chat and AI Commands.", |ui| {
            ui.horizontal(|ui| {
                if let Some(v) = combo(ui, "ai-model", &s.ai_model, &models, 260.0) {
                    app.set(|s| s.ai_model = v);
                }
                if ui.button("Refresh models").clicked() {
                    super::ai::refresh_models(app);
                    app.ok("Loading models…");
                }
            });
        });
        let mut quick = vec![(String::new(), "Same as default".to_string())];
        quick.extend(models.iter().cloned());
        row(ui, th, "Quick AI Model", "Used when you press Tab in root search. A fast model feels snappiest.", |ui| {
            if let Some(v) = combo(ui, "quick-model", &s.quick_ai_model, &quick, 260.0) {
                app.set(|s| s.quick_ai_model = v);
            }
        });
        let efforts: Vec<(String, String)> = [("low", "Low · fastest"), ("medium", "Medium"), ("high", "High"), ("xhigh", "Extra high"), ("max", "Max · slowest, most thorough")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        row(ui, th, "Thinking Effort", "Claude only. Higher effort thinks longer before answering.", |ui| {
            if let Some(v) = combo(ui, "effort", &s.ai_effort, &efforts, 260.0) {
                app.set(|s| s.ai_effort = v);
            }
        });
        row(ui, th, "Web Search", "Can also be toggled per chat with Ctrl+Shift+W.", |ui| {
            if let Some(v) = check(ui, s.ai_web_search, "Let AI search the web by default") {
                app.set(|s| s.ai_web_search = v);
            }
        });
        row(ui, th, "Custom Instructions", "Added to every Quick AI and chat conversation.", |ui| {
            touched |= ui.add(egui::TextEdit::multiline(self.b("prompt")).hint_text("e.g. I'm a student. Keep answers short and use metric units.").desired_rows(3).desired_width(w)).changed();
        });
        let status = self.mcp_status.clone();
        row(
            ui,
            th,
            "MCP Servers",
            "Same format as Claude Desktop. Type @name in AI Chat to give Claude that server's tools. Tools that only read run on their own; anything that could change something asks you first.",
            |ui| {
                touched |= ui
                    .add(
                        egui::TextEdit::multiline(self.b("mcp"))
                            .font(egui::TextStyle::Monospace)
                            .code_editor()
                            .hint_text("{\n  \"mcpServers\": {\n    \"files\": { \"command\": \"npx\", \"args\": [\"-y\", \"@modelcontextprotocol/server-filesystem\", \"C:\\\\Users\\\\you\\\\Documents\"] }\n  }\n}")
                            .desired_rows(6)
                            .desired_width(w),
                    )
                    .changed();
                ui.horizontal(|ui| {
                    if ui.button("Test Servers").clicked() {
                        let json = self.buf.get("mcp").cloned().unwrap_or_default();
                        if let Ok(mut st) = status.lock() {
                            *st = "Starting servers…".into();
                        }
                        let ctx = app.ctx.clone();
                        let status = status.clone();
                        std::thread::spawn(move || {
                            let out = match super::mcp::configure(&json) {
                                Err(e) => format!("❌ {e}"),
                                Ok(()) if super::mcp::names().is_empty() => "No MCP servers configured".into(),
                                Ok(()) => super::mcp::test()
                                    .into_iter()
                                    .map(|(n, r)| match r {
                                        Ok(t) => format!("✅ @{n} · {} tools", t.len()),
                                        Err(e) => format!("❌ @{n} · {e}"),
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            };
                            if let Ok(mut st) = status.lock() {
                                *st = out;
                            }
                            ctx.request_repaint();
                        });
                    }
                });
                let st = status.lock().map(|s| s.clone()).unwrap_or_default();
                if !st.is_empty() {
                    ui.label(RichText::new(st).font(font(12.5)).color(th.text2));
                }
            },
        );
        if touched {
            self.touch();
        }
    }

    fn clipboard(&mut self, app: &mut Flare, ui: &mut Ui, th: &crate::ui::theme::Theme) {
        let s = app.s.clone();
        row(ui, th, "Clipboard History", "", |ui| {
            if let Some(v) = check(ui, s.clipboard_enabled, "Save everything you copy") {
                app.set(|s| s.clipboard_enabled = v);
            }
        });
        let days: Vec<(u32, String)> = [(1, "1 day"), (7, "7 days"), (30, "30 days"), (90, "90 days"), (365, "1 year"), (36500, "Forever")].iter().map(|(a, b)| (*a, b.to_string())).collect();
        row(ui, th, "Keep History For", "", |ui| {
            if let Some(v) = combo(ui, "clip-days", &s.clipboard_days, &days, 200.0) {
                app.set(|s| s.clipboard_days = v);
            }
        });
        let max: Vec<(u32, String)> = [(100, "100"), (250, "250"), (500, "500"), (1000, "1,000"), (5000, "5,000")].iter().map(|(a, b)| (*a, b.to_string())).collect();
        row(ui, th, "Maximum Entries", "", |ui| {
            if let Some(v) = combo(ui, "clip-max", &s.clipboard_max, &max, 200.0) {
                app.set(|s| s.clipboard_max = v);
            }
        });
        let mut touched = false;
        row(ui, th, "Ignore Apps", "Comma-separated process names (without .exe). Copies from these apps are never saved.", |ui| {
            touched |= ui.add(egui::TextEdit::singleline(self.b("ignore")).hint_text("KeePassXC, 1Password").desired_width(320.0)).changed();
        });
        if touched {
            self.touch();
        }
        row(ui, th, "Clear History", "Pinned entries are kept.", |ui| {
            if ui.button(RichText::new("Clear Clipboard History").color(crate::ui::theme::RED_ERR)).clicked() {
                app.confirm("Clear clipboard history?", "Pinned entries are kept. This cannot be undone.", "Clear", true, |app| {
                    super::clipboard::clear_unpinned(app);
                    app.ok("Cleared");
                });
            }
        });
    }

    fn dictation(&mut self, app: &mut Flare, ui: &mut Ui, th: &crate::ui::theme::Theme) {
        use super::dictation::{LANGUAGES, MODELS, download_mb, ready};
        let s = app.s.clone();
        row(ui, th, "Status", "", |ui| {
            let setup = app.st.dict.setup.as_ref().and_then(|x| x.lock().ok().map(|x| x.clone()));
            if ready(&s.dictation_model) {
                ui.label(RichText::new("✅ Ready. Whisper and the speech model are installed.").font(font(13.0)).color(th.text));
            } else if let Some(st) = setup.as_ref().filter(|x| !x.done && x.error.is_none()) {
                ui.label(RichText::new(format!("{} · {:.0}%", st.step, st.progress * 100.0)).font(font(13.0)).color(th.text));
                ui.add(egui::ProgressBar::new(st.progress).desired_width(300.0));
                ui.ctx().request_repaint_after(Duration::from_millis(200));
            } else {
                if let Some(e) = setup.as_ref().and_then(|x| x.error.clone()) {
                    ui.label(RichText::new(format!("❌ {e}")).font(font(12.5)).color(crate::ui::theme::RED_ERR));
                }
                ui.add(egui::Label::new(RichText::new(format!("Needs a one-time download of about {} MB: the Whisper engine (github.com/ggml-org/whisper.cpp) and the speech model (huggingface.co).", download_mb(&s.dictation_model))).font(font(13.0)).color(th.text2)).wrap());
                if ui.button("Download & Set Up").clicked() {
                    super::dictation::start_setup(app);
                }
            }
        });
        row(ui, th, "How to Use", "", |ui| {
            ui.add(egui::Label::new(RichText::new("Hold Ctrl + Win and talk, then let go. Or press Win + H to start and again to stop. Esc cancels. Your words are typed into whatever app you're using.").font(font(13.0)).color(th.text2)).wrap());
        });
        row(ui, th, "Hold to Talk", "", |ui| {
            if let Some(v) = check(ui, s.dictation_hold, "Hold Ctrl + Win to dictate") {
                app.set(|s| s.dictation_hold = v);
            }
        });
        let models: Vec<(String, String)> = MODELS.iter().map(|m| (m.0.to_string(), format!("{} ({} MB)", m.3, m.2))).collect();
        row(ui, th, "Speech Model", "Whisper runs on this PC: your voice never leaves it. A new model downloads once when you pick it.", |ui| {
            if let Some(v) = combo(ui, "dict-model", &s.dictation_model, &models, 340.0) {
                app.set(|s| s.dictation_model = v);
            }
        });
        let english_only = s.dictation_model.ends_with(".en");
        let info = if english_only {
            "This model only understands English. Pick an “any language” model to use other languages."
        } else {
            "Pick every language you speak. One: Whisper always uses it. Several: Whisper works out which one you're speaking, and never answers in a language you didn't pick."
        };
        row(ui, th, "Languages", info, |ui| {
            ui.add_enabled_ui(!english_only, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    for (code, name) in LANGUAGES {
                        let on = s.dictation_languages.iter().any(|x| x == code);
                        if ui.selectable_label(on, RichText::new(name).font(font(12.5))).clicked() {
                            let mut langs = s.dictation_languages.clone();
                            if on {
                                if langs.len() == 1 {
                                    app.fail("Keep at least one language");
                                    continue;
                                }
                                langs.retain(|x| x != code);
                            } else {
                                langs.push(code.to_string());
                            }
                            app.set(|s| s.dictation_languages = langs);
                        }
                    }
                });
            });
        });
        row(ui, th, "AI Cleanup", "Sends the text (not your voice) to the cleanup model. It never translates. Without a working key the raw text is typed.", |ui| {
            if let Some(v) = check(ui, s.dictation_cleanup, "Remove ums, fix punctuation and apply “no wait, I meant…”") {
                app.set(|s| s.dictation_cleanup = v);
            }
        });
        let mut cm: Vec<(String, String)> = super::ai::model_options(app);
        if !cm.iter().any(|o| o.0 == "claude-haiku-5-5") {
            cm.insert(0, ("claude-haiku-5-5".into(), "Claude · Haiku 5.5".into()));
        }
        row(ui, th, "Cleanup Model", "Haiku is the fastest and cheapest, and plenty for this.", |ui| {
            if let Some(v) = combo(ui, "clean-model", &s.dictation_cleanup_model, &cm, 260.0) {
                app.set(|s| s.dictation_cleanup_model = v);
            }
        });
        let mut touched = false;
        row(ui, th, "Dictionary", "One per line. Names and words Whisper and the cleanup should spell exactly like this.", |ui| {
            touched |= ui.add(egui::TextEdit::multiline(self.b("words")).hint_text("Flare\nCounter-Strike\nyour friends' names").desired_rows(3).desired_width(320.0)).changed();
        });
        if touched {
            self.touch();
        }
    }

    fn extensions(&mut self, app: &mut Flare, ui: &mut Ui, th: &crate::ui::theme::Theme, query: &str) {
        let mut cmds: Vec<Command> = super::all_commands(app, true).into_iter().filter(|c| !c.is_app).collect();
        if !query.trim().is_empty() {
            cmds.retain(|c| crate::ui::model::score(query, &format!("{} {} {}", c.title, c.subtitle, c.keywords.join(" "))) > 0.0);
        }
        cmds.sort_by(|a, b| a.subtitle.cmp(&b.subtitle).then(a.title.cmp(&b.title)));
        let s = app.s.clone();
        let row_h = 36.0;
        let mut touched = false;
        // Column headers
        let head = egui::Rect::from_min_size(ui.max_rect().min, egui::vec2(ui.max_rect().width(), 26.0));
        let p = ui.painter().clone();
        let cols = |r: egui::Rect| {
            let alias_x = r.max.x - 360.0;
            (alias_x, alias_x + 124.0, r.max.x - 50.0)
        };
        let (ax, hx, ex) = cols(head);
        for (x, text) in [(head.min.x + 20.0, "Command"), (ax, "Alias"), (hx, "Hotkey"), (ex - 14.0, "Enabled")] {
            text_at(&p, egui::pos2(x, head.center().y), egui::Align2::LEFT_CENTER, text, semi(11.5), th.text3, 120.0);
        }
        let body = egui::Rect::from_min_max(egui::pos2(head.min.x, head.max.y), ui.max_rect().max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        egui::ScrollArea::vertical().id_salt("ext").auto_shrink([false, false]).show_rows(&mut child, row_h, cmds.len(), |ui, range| {
            for c in &cmds[range] {
                let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), egui::Sense::hover());
                let enabled = !s.disabled.contains(&c.id);
                let p = ui.painter();
                let alpha = if enabled { 1.0 } else { 0.45 };
                app.draw_icon(p, egui::Rect::from_center_size(egui::pos2(r.min.x + 30.0, r.center().y), egui::vec2(20.0, 20.0)), &c.icon);
                let (ax, hx, ex) = cols(r);
                let name_w = ax - r.min.x - 60.0;
                let tr = text_at(p, egui::pos2(r.min.x + 50.0, r.center().y), egui::Align2::LEFT_CENTER, &c.title, font(13.0), th.text.gamma_multiply(alpha), name_w);
                text_at(p, egui::pos2(tr.max.x + 8.0, r.center().y), egui::Align2::LEFT_CENTER, &c.subtitle, font(11.5), th.text3.gamma_multiply(alpha), (name_w - tr.width() - 8.0).max(0.0));
                // Alias
                let alias = self.aliases.entry(c.id.clone()).or_default();
                let ar = egui::Rect::from_min_size(egui::pos2(ax, r.center().y - 12.0), egui::vec2(112.0, 24.0));
                touched |= ui.put(ar, egui::TextEdit::singleline(alias).hint_text("Add alias").font(font(12.0))).changed();
                // Hotkey
                let hr = egui::Rect::from_min_size(egui::pos2(hx, r.center().y - 13.0), egui::vec2(150.0, 26.0));
                let cur = s.hotkeys.get(&c.id).cloned().unwrap_or_default();
                let mut new_hk = None;
                ui.scope_builder(egui::UiBuilder::new().max_rect(hr), |ui| {
                    new_hk = hotkey(ui, th, &c.id, &cur, &mut self.recording, 150.0, true);
                });
                if let Some(acc) = new_hk {
                    let id = c.id.clone();
                    app.set(|s| {
                        if acc.is_empty() {
                            s.hotkeys.remove(&id);
                        } else {
                            s.hotkeys.insert(id, acc.clone());
                        }
                    });
                    if acc.is_empty() {
                        app.ok("Hotkey removed");
                    } else {
                        app.ok(format!("Hotkey set to {}", crate::hotkey::pretty(&acc)));
                    }
                }
                // Enabled
                let er = egui::Rect::from_center_size(egui::pos2(ex + 10.0, r.center().y), egui::vec2(22.0, 22.0));
                let mut on = enabled;
                if ui.put(er, egui::Checkbox::without_text(&mut on)).changed() {
                    let id = c.id.clone();
                    app.set(|s| {
                        if on {
                            s.disabled.retain(|x| *x != id);
                        } else {
                            s.disabled.push(id);
                        }
                    });
                }
            }
        });
        if touched {
            self.touch();
        }
    }

    fn advanced(&mut self, app: &mut Flare, ui: &mut Ui, th: &crate::ui::theme::Theme) {
        row(ui, th, "Updates", "Flare checks for a new version every time it starts. Updates download in the background and install when Flare restarts.", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(super::updater::status_text(app)).font(font(13.0)).color(th.text2));
                if let Some((label, run)) = super::updater::primary(app) {
                    if ui.button(label).clicked() {
                        run(app);
                    }
                }
            });
        });
        let mut touched = false;
        row(ui, th, "Extra Search Folders", "One folder per line, added to Desktop, Documents, Downloads, Pictures, Videos and Music.", |ui| {
            touched |= ui.add(egui::TextEdit::multiline(self.b("roots")).hint_text("D:\\Projects").desired_rows(3).desired_width(320.0)).changed();
        });
        row(ui, th, "Script Commands Folder", "", |ui| {
            ui.horizontal(|ui| {
                touched |= ui.add(egui::TextEdit::singleline(self.b("scripts")).hint_text("Default: %APPDATA%\\flare\\scripts").desired_width(260.0)).changed();
                if ui.button("Open").clicked() {
                    super::run_command(app, "scripts-folder", Opts::default());
                }
            });
        });
        if touched {
            self.touch();
        }
        row(ui, th, "Index", "", |ui| {
            ui.horizontal(|ui| {
                if ui.button("Re-index Apps & Files").clicked() {
                    super::apps::reindex(app);
                    super::files::reindex(app);
                    app.ok("Indexing…");
                }
                let files = app.st.files.entries.read().map(|e| e.len()).unwrap_or(0);
                let busy = app.st.apps.indexing || app.st.files.indexing.load(std::sync::atomic::Ordering::Relaxed);
                ui.label(RichText::new(format!("{} apps · {} files{}", app.st.apps.list.len(), files, if busy { " (indexing…)" } else { "" })).font(font(12.5)).color(th.text3));
                if busy {
                    ui.ctx().request_repaint_after(Duration::from_millis(500));
                }
            });
        });
        row(ui, th, "Backup", "Exports quicklinks, snippets, AI commands and preferences to Documents. API keys are never exported.", |ui| {
            ui.horizontal(|ui| {
                if ui.button("Export Settings").clicked() {
                    export(app);
                }
                if ui.button("Import Settings…").clicked() {
                    app.push(import_form());
                }
            });
        });
        row(ui, th, "Flare", "", |ui| {
            ui.horizontal(|ui| {
                if ui.button("Feature Tour").clicked() {
                    app.push(tour_view());
                }
                if ui.button("Restart Flare").clicked() {
                    super::updater::relaunch(app);
                }
                if ui.button(RichText::new("Quit Flare").color(crate::ui::theme::RED_ERR)).clicked() {
                    app.quit = true;
                }
            });
        });
    }
}

// ------------------------------------------------------------------ backup
fn documents() -> std::path::PathBuf {
    std::env::var("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Documents")).unwrap_or_default()
}

fn export(app: &mut Flare) {
    let mut settings = serde_json::to_value(&app.s).unwrap_or_default();
    if let Some(o) = settings.as_object_mut() {
        for k in crate::store::SECRET_KEYS {
            o.remove(k);
        }
    }
    let data = serde_json::json!({
        "flare": 2,
        "settings": settings,
        "quicklinks": app.st.quicklinks,
        "snippets": app.st.snippets,
        "aiCommands": app.st.ai_commands,
    });
    let path = documents().join(format!("Flare Backup {}.json", local_time(crate::store::now_ms(), "%Y-%m-%d")));
    match std::fs::write(&path, serde_json::to_string_pretty(&data).unwrap_or_default()) {
        Ok(()) => {
            app.ok("Exported to Documents");
            crate::win::reveal(&path.to_string_lossy());
        }
        Err(e) => app.fail(format!("Export failed: {e}")),
    }
}

fn latest_backup() -> String {
    std::fs::read_dir(documents())
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("Flare Backup"))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path().to_string_lossy().to_string())
        .unwrap_or_default()
}

fn import_form() -> View {
    let v = View::form(
        "Import Settings",
        t("Upload", Tint::Gray),
        vec![field("path", "Backup File", FieldKind::Text).ph("C:\\Users\\you\\Documents\\Flare Backup.json").info("Your API keys stay as they are.")],
        vec![Action::new("Import", l("Upload"), |app| {
            let path = form_values(app).get("path").cloned().unwrap_or_default();
            match import(app, path.trim().trim_matches('"')) {
                Ok(()) => {
                    app.pop();
                    app.ok("Imported");
                }
                Err(e) => app.fail(e),
            }
        })],
    );
    prefill(v, &[("path", latest_backup())])
}

fn import(app: &mut Flare, path: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("Couldn't read it: {e}"))?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("Not a Flare backup: {e}"))?;
    if let Some(ql) = v.get("quicklinks").and_then(|x| serde_json::from_value(x.clone()).ok()) {
        app.st.quicklinks = ql;
        super::extras::save_quicklinks(app);
    }
    if let Some(sn) = v.get("snippets").and_then(|x| serde_json::from_value(x.clone()).ok()) {
        app.st.snippets = sn;
        super::snippets::save_all(app);
    }
    if let Some(ac) = v.get("aiCommands").and_then(|x| serde_json::from_value(x.clone()).ok()) {
        app.st.ai_commands = ac;
        crate::store::save("ai-commands", &app.st.ai_commands);
    }
    if let Some(mut s) = v.get("settings").cloned() {
        if let (Some(o), Ok(cur)) = (s.as_object_mut(), serde_json::to_value(&app.s)) {
            // Keep the keys you have now.
            for k in crate::store::SECRET_KEYS {
                o.insert(k.into(), cur[k].clone());
            }
            let mut merged = cur.as_object().cloned().unwrap_or_default();
            merged.extend(o.clone());
            if let Ok(new) = serde_json::from_value::<crate::store::Settings>(serde_json::Value::Object(merged)) {
                app.set(|s| *s = new);
            }
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ welcome
pub fn welcome_view() -> View {
    let md = "# Welcome to Flare ⚡

A free, open launcher for Windows inspired by Raycast, written in native Rust, with **Claude** and **Gemini** built in.

**Open Flare anytime:** tap the **Windows key** (hold it for the real Start menu).

Then just start typing: apps, commands, math, a URL, or a question for AI (press **Tab** to ask).

### Things to try first
1. **Ctrl+K** on anything shows every action you can take on it.
2. **Win+V** opens Clipboard History from any app.
3. Hold **Ctrl+Win** and talk to dictate into any app.
4. Select text in any app, open Flare and run **Fix Spelling and Grammar**.

Press **Enter** to add your AI keys, or **Ctrl+T** for the full Feature Tour.";
    let mut v = View::detail("welcome", "Welcome to Flare", t("Zap", Tint::Red), md.into());
    if let Body::Detail(d) = &mut v.body {
        d.actions.push(Action::new("Set Up AI Keys", l("KeyRound"), |app| app.replace(settings_view("ai"))));
        d.actions.push(Action::new("Take the Feature Tour", l("Map"), |app| app.replace(tour_view())).key("ctrl+t"));
        d.actions.push(Action::new("Start Using Flare", l("Zap"), |app| app.pop_to_root(true)));
    }
    v
}

// ------------------------------------------------------------------ feature tour
type TourItem = (&'static str, &'static str, Tint, Option<&'static str>, &'static str);
const TOUR: [(&str, &[TourItem]); 5] = [
    (
        "Basics",
        &[
            ("Root Search", "Search", Tint::Red, None, "Tap **Win** (or press **Alt+Space** if you turn the Windows key off in Settings). Type a few letters of any app or command: fuzzy matching means `vsc` finds *Visual Studio Code*. Results you use often float to the top.\n\n- **↑ ↓** move, **Enter** opens\n- **Esc** goes back / closes\n- Paste a URL like `github.com` and press Enter to open it"),
            ("Action Panel", "Command", Tint::Red, None, "Press **Ctrl+K** on any item to see everything you can do with it: copy, paste, pin, delete, edit, show in Explorer…\n\nMost actions have their own shortcut shown on the right, e.g. **Ctrl+Enter** is always the second action."),
            ("Favorites, Aliases & Hotkeys", "Star", Tint::Yellow, None, "On any root item press **Ctrl+K** and choose **Add to Favorites**, **Set Alias** (e.g. `cb` for Clipboard History) or **Set Hotkey** to run it from anywhere.\n\nManage them all in **Settings → Extensions**."),
            ("Calculator", "Calculator", Tint::Orange, None, "Type math straight into root search:\n\n- `2^10 / 4`, `sqrt(144) + 5%`, `15% of 80`\n- Units: `5 km to miles`, `72 F to C`, `3 cups to ml`\n- Currency (live rates): `100 USD to EUR`\n\nEnter copies the answer."),
            ("Fallback Commands", "CornerDownRight", Tint::Gray, None, "When you type something, the bottom section offers **Ask AI**, **Search Google**, **Search Files**, **Start AI Chat** and **Search Clipboard** with what you typed."),
        ],
    ),
    (
        "AI",
        &[
            ("Quick AI", "Sparkles", Tint::Purple, Some("quick-ai"), "Type a question in root search and press **Tab**. The answer streams in right there. Type a follow-up and press Enter to keep going, or **Ctrl+J** to move it into a full chat."),
            ("AI Chat", "MessagesSquare", Tint::Purple, Some("ai-chat"), "A full chat with Claude or Gemini. Switch models from the dropdown at the top right. Chats are saved (**Ctrl+P** for history).\n\n- **Ctrl+Shift+I** attach the last image you copied\n- **Ctrl+Shift+T** attach clipboard text\n- **Ctrl+Shift+W** web search on/off\n- **@name** gives Claude an MCP server's tools\n- **↑** on an empty box edits your last message"),
            ("AI Commands", "Wand2", Tint::Purple, Some("ai-commands"), "Select text in **any** app, open Flare and run an AI command: Fix Spelling and Grammar (replaces the text for you), Improve Writing, Summarize, Explain Code, Find Bugs, Translate, Change Tone, Regex Generator and more.\n\nGive your favorites a hotkey and they work without even opening Flare."),
            ("Custom AI Commands", "WandSparkles", Tint::Purple, Some("create-ai-command"), "Write your own prompt with `{selection}` where the selected text goes, choose a model and whether it should replace the selection or show the result."),
            ("Dictation", "Mic", Tint::Red, Some("dictation-setup"), "Hold **Ctrl+Win** and talk, then let go: your words are typed where you're working. Or press **Win+H** to start and stop. Whisper runs on this PC; an optional AI pass removes ums and fixes punctuation without ever translating."),
        ],
    ),
    (
        "Productivity",
        &[
            ("Clipboard History", "Clipboard", Tint::Orange, Some("clipboard-history"), "Everything you copy (text, images, links, colors, files) saved and searchable. **Win+V** from anywhere.\n\n- Enter pastes into the app you were using\n- **Ctrl+Shift+P** pin, **Ctrl+X** delete\n- Password managers are ignored by default"),
            ("Snippets & Text Expansion", "FileText", Tint::Yellow, Some("search-snippets"), "Save text you type often and give it a keyword. Type the keyword anywhere (e.g. `;sig`, `;date`) and it expands automatically.\n\nPlaceholders: `{date}` `{time}` `{clipboard}` `{uuid}` `{cursor}`."),
            ("Quicklinks", "Link", Tint::Blue, Some("search-quicklinks"), "Saved links that can take a search term. Make your own with `{query}` in the URL. Folders work too (`C:\\Projects`)."),
            ("File Search", "FileSearch", Tint::Teal, Some("search-files"), "Search files in Desktop, Documents, Downloads, Pictures, Videos and Music (add more folders in Settings → Advanced). Type a path like `C:\\` to browse."),
            ("Emoji & Symbols", "Smile", Tint::Yellow, Some("emoji"), "Search emoji by name or keyword plus handy text symbols like → ✓ ° ™. Enter pastes it where you were typing."),
            ("Floating Notes", "StickyNote", Tint::Yellow, Some("floating-notes"), "A small always-on-top notes window with Markdown preview. Several notes, saved automatically."),
            ("Color Picker", "Pipette", Tint::Pink, Some("pick-color"), "Grab any color on your screen with a magnifier. The HEX is copied, and **Color History** keeps every pick."),
        ],
    ),
    (
        "Windows & System",
        &[
            ("Window Management", "PanelLeft", Tint::Indigo, None, "Snap the window you were using: halves, thirds, quarters, center, maximize, next monitor…\n\nPreset hotkeys: **Ctrl+Alt+←/→** halves, **Ctrl+Alt+Enter** maximize, **Ctrl+Alt+C** center."),
            ("Switch Windows", "AppWindow", Tint::Indigo, Some("switch-windows"), "A searchable Alt+Tab. Type part of a window title and press Enter. **Ctrl+W** closes a window."),
            ("Kill Process", "Cpu", Tint::Red, Some("kill-process"), "See running apps sorted by memory and force-quit anything frozen."),
            ("System Commands", "Power", Tint::Red, None, "Lock, Sleep, Restart, Shut Down, Empty Recycle Bin, Toggle Dark Mode, Volume, Play/Pause, Show Desktop, Flush DNS, Show IP Address…"),
        ],
    ),
    (
        "Power Users",
        &[
            ("Script Commands", "Terminal", Tint::Gray, Some("script-commands"), "Turn any PowerShell, JavaScript, Python or Batch script into a Flare command, in the same format Raycast uses. **Create Script Command** makes a new one."),
            ("Settings", "Settings", Tint::Gray, Some("settings"), "**Ctrl+,** anywhere. Change hotkeys, theme and accent color, AI keys & models, clipboard rules, file folders, and enable / alias / hotkey every command in the Extensions tab."),
        ],
    ),
];

pub fn tour_view() -> View {
    View::list("tour", "Feature Tour", t("Map", Tint::Red)).with_detail().ph("Search features…").loader(|_, _, _| {
        TOUR.iter()
            .map(|(sec, items)| {
                section(
                    *sec,
                    items
                        .iter()
                        .map(|(title, icon, tint, cmd, body)| {
                            let md = format!("## {title}\n\n{body}");
                            let mut it = Item::new(*title, *title).icon(t(icon, *tint));
                            it.keywords.push(body.to_string());
                            it.detail = Some(Rc::new(move |_| vec![Block::Markdown(md.clone())]));
                            match cmd {
                                Some(c) => {
                                    let c = c.to_string();
                                    it.actions.push(Action::new("Try It", l("Play"), move |app| super::run_command(app, &c, Opts::default())));
                                }
                                None => it.actions.push(Action::new("Got It", l("Check"), |app| app.pop_to_root(true))),
                            }
                            it.actions.push(Action::new("Back to Root Search", l("Search"), |app| app.pop_to_root(true)));
                            it
                        })
                        .collect(),
                )
            })
            .collect()
    })
}

