//! Drawing the launcher and handling its keyboard: search bar, list/grid, side detail, forms,
//! markdown pages, the action bar, the Ctrl+K action panel and confirm dialogs.
use super::model::*;
use super::paint::*;
use super::theme::{GREEN_OK, RED_ERR};
use super::{Flare, ToastKind};
use egui::{Align2, Color32, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

const SEARCH_H: f32 = 58.0;
const BAR_H: f32 = 42.0;
const ITEM_H: f32 = 42.0;
const SECTION_H: f32 = 27.0;
const CALC_H: f32 = 108.0;

pub fn combo_of(key: Key, m: egui::Modifiers) -> String {
    let mut parts = vec![];
    if m.ctrl {
        parts.push("ctrl".to_string());
    }
    if m.shift {
        parts.push("shift".to_string());
    }
    if m.alt {
        parts.push("alt".to_string());
    }
    let k = match key {
        Key::ArrowDown => "arrowdown".into(),
        Key::ArrowUp => "arrowup".into(),
        Key::ArrowLeft => "arrowleft".into(),
        Key::ArrowRight => "arrowright".into(),
        Key::Enter => "enter".into(),
        Key::Escape => "escape".into(),
        Key::Tab => "tab".into(),
        Key::Backspace => "backspace".into(),
        Key::Delete => "delete".into(),
        Key::PageUp => "pageup".into(),
        Key::PageDown => "pagedown".into(),
        Key::Home => "home".into(),
        Key::End => "end".into(),
        Key::Space => "space".into(),
        k => k.symbol_or_name().to_lowercase(),
    };
    parts.push(k);
    parts.join("+")
}

impl Flare {
    pub fn current_actions(&mut self, v: &mut View) -> Vec<Action> {
        let mut acts: Vec<Action> = match &mut v.body {
            Body::List | Body::Grid(_) => {
                let mut a = v.current().map(|it| it.actions.clone()).unwrap_or_default();
                if let Some(extra) = v.extra.clone() {
                    a.extend(extra(self));
                }
                a
            }
            Body::Form(f) => f.actions.clone(),
            Body::Detail(d) => d.actions.clone(),
            Body::Custom(c) => c.actions(self),
        };
        let has_ce = acts.iter().any(|a| a.shortcut.as_deref() == Some("ctrl+enter"));
        if acts.len() > 1 && acts[1].shortcut.is_none() && !has_ce {
            acts[1].shortcut = Some("ctrl+enter".into());
        }
        acts
    }

    fn ensure_loaded(&mut self, v: &mut View) {
        if !v.is_list() {
            return;
        }
        if let Some(at) = v.changed_at {
            if at.elapsed().as_millis() < v.debounce_ms as u128 {
                self.ctx.request_repaint_after(std::time::Duration::from_millis(v.debounce_ms));
                return;
            }
            v.changed_at = None;
            v.dirty = true;
        }
        let acc = v.accessory.as_ref().map(|a| a.value.clone()).unwrap_or_default();
        let key = (v.query.clone(), acc.clone());
        if !v.dirty && v.loaded_query.as_ref() == Some(&key) {
            return;
        }
        let keep = v.keep_selection || v.loaded_query.as_ref().is_some_and(|k| k == &key);
        let mut sections = match v.load.clone() {
            Some(f) => f(self, &v.query, &acc),
            None => std::mem::take(&mut v.sections),
        };
        if v.filter && !v.query.trim().is_empty() {
            sections = filter_sections(sections, &v.query);
        }
        sections.retain(|s| !s.items.is_empty());
        let old_id = v.current().map(|i| i.id.clone());
        v.sections = sections;
        v.dirty = false;
        v.keep_selection = false;
        v.loaded_query = Some(key);
        if keep {
            if let Some(id) = old_id {
                let pos = v.flat().position(|it| it.id == id);
                    if let Some(i) = pos {
                        v.selected = i;
                }
            }
        } else {
            v.selected = 0;
            v.scroll_to_selected = true;
        }
        v.selected = v.selected.min(v.flat_len().saturating_sub(1));
        v.detail_cache = None;
    }

    pub fn render(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let card = if self.s.glass { full } else { full.shrink(super::MARGIN) };
        let t = self.theme.clone();
        let p = ui.painter().clone();
        let rad = if self.s.glass { 0.0 } else { t.radius };
        if !self.s.glass {
            p.add(egui::Shadow { offset: [0, 1], blur: 8, spread: 0, color: Color32::from_black_alpha(if t.dark { 70 } else { 32 }) }.as_shape(card.shrink(1.0), r(rad)));
        }
        p.rect_filled(card, r(rad), t.bg);
        if self.s.glass && t.sheen.a() > 0 {
            let top = Rect::from_min_size(card.min, vec2(card.width(), card.height() * 0.38));
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(top.left_top(), t.sheen);
            mesh.colored_vertex(top.right_top(), t.sheen);
            mesh.colored_vertex(top.right_bottom(), Color32::TRANSPARENT);
            mesh.colored_vertex(top.left_bottom(), Color32::TRANSPARENT);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(mesh);
        }

        let Some(mut v) = self.stack.pop() else { return };
        self.ensure_loaded(&mut v);
        self.handle_keys(ui, &mut v);
        self.ensure_loaded(&mut v);

        let search = Rect::from_min_size(card.min, vec2(card.width(), SEARCH_H));
        let bar = Rect::from_min_max(pos2(card.min.x, card.max.y - BAR_H), card.max);
        let body = Rect::from_min_max(pos2(card.min.x, search.max.y), pos2(card.max.x, bar.min.y));
        self.search_bar(ui, &mut v, search);
        p.hline(card.x_range(), search.max.y, Stroke::new(1.0, t.border));
        if self.loading {
            let w = card.width() * 0.4;
            let x = card.min.x + ((ui.input(|i| i.time) % 1.0) as f32 * 1.8 - 0.4) * card.width();
            p.rect_filled(Rect::from_min_size(pos2(x, search.max.y - 1.0), vec2(w, 2.0)).intersect(card), r(0.0), t.accent);
            ui.ctx().request_repaint();
        }
        let mut body_ui = ui.new_child(UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        body_ui.set_clip_rect(body);
        if !matches!(v.body, Body::Form(_) | Body::Custom(_)) {
            self.st.field_focused = false;
        }
        match &v.body {
            Body::List => self.list_body(&mut body_ui, &mut v, body),
            Body::Grid(cols) => {
                let cols = *cols;
                self.grid_body(&mut body_ui, &mut v, body, cols)
            }
            Body::Form(_) => self.form_body(&mut body_ui, &mut v, body),
            Body::Detail(_) => self.detail_body(&mut body_ui, &mut v, body),
            Body::Custom(_) => {
                if let Body::Custom(mut c) = std::mem::replace(&mut v.body, Body::List) {
                    let mut q = std::mem::take(&mut v.query);
                    if let Some(a) = &v.accessory {
                        c.accessory(self, &a.value);
                    }
                    c.ui(self, &mut body_ui, &mut q);
                    // A text box of the view's own has focus: the search bar mustn't grab it back.
                    let search = egui::Id::new("search");
                    self.st.field_focused = ui.ctx().memory(|m| m.focused()).is_some_and(|id| id != search);
                    v.query = q;
                    v.body = Body::Custom(c);
                }
            }
        }
        p.hline(card.x_range(), bar.min.y, Stroke::new(1.0, t.border));
        self.action_bar(ui, &mut v, bar);
        if self.panel.is_some() {
            self.action_panel(ui, &mut v, card);
        }
        if self.modal.is_some() {
            self.modal_ui(ui, card);
        }
        // Window outline (3px): Rosé Pine rose, otherwise a faint frame.
        if !self.s.glass {
            p.rect_stroke(card, r(rad), Stroke::new(3.0, t.frame), StrokeKind::Outside);
        } else {
            p.rect_stroke(card, r(0.0), Stroke::new(3.0, t.frame), StrokeKind::Inside);
            if t.rim.a() > 0 {
                p.hline(card.shrink(3.0).x_range(), card.min.y + 3.5, Stroke::new(1.0, t.rim));
            }
        }
        self.stack.push(v);
    }

    // ------------------------------------------------------------ keyboard
    fn handle_keys(&mut self, ui: &mut Ui, v: &mut View) {
        let events: Vec<(Key, egui::Modifiers)> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        if events.is_empty() {
            return;
        }
        let mut handled_keys = vec![];
        for (key, m) in events {
            let combo = combo_of(key, m);
            if self.on_key(ui, v, &combo) {
                handled_keys.push((key, m));
            }
        }
        if !handled_keys.is_empty() {
            ui.input_mut(|i| {
                i.events.retain(|e| match e {
                    egui::Event::Key { key, modifiers, .. } => !handled_keys.iter().any(|(k, m)| k == key && m == modifiers),
                    egui::Event::Cut | egui::Event::Copy => !handled_keys.iter().any(|(k, m)| m.ctrl && (*k == Key::X || *k == Key::C)),
                    egui::Event::Text(t) => !(t == "\t"),
                    _ => true,
                })
            });
        }
    }

    fn on_key(&mut self, ui: &mut Ui, v: &mut View, combo: &str) -> bool {
        if let Some(m) = &self.modal {
            match combo {
                "escape" => self.modal = None,
                "enter" => {
                    let run = m.on_yes.clone();
                    self.modal = None;
                    self.later(move |app| run(app));
                }
                _ => {}
            }
            return true;
        }
        if let Some(p) = &mut self.panel {
            let list = panel_filtered(&p.actions, &p.query);
            match combo {
                "escape" | "ctrl+k" => {
                    self.panel = None;
                    self.focus_search = true;
                }
                "arrowdown" => p.idx = (p.idx + 1) % list.len().max(1),
                "arrowup" => p.idx = (p.idx + list.len().max(1) - 1) % list.len().max(1),
                "enter" => {
                    if let Some(a) = list.get(p.idx).cloned() {
                        self.run_action(&a);
                    }
                }
                _ => {
                    if let Some(a) = p.actions.iter().find(|a| a.shortcut.as_deref() == Some(combo)).cloned() {
                        self.run_action(&a);
                        return true;
                    }
                    return false;
                }
            }
            return true;
        }
        if matches!(&v.body, Body::Form(f) if f.recording.is_some()) || matches!(&v.body, Body::Custom(c) if c.captures_keys()) {
            return false; // the shortcut recorder gets the keys
        }
        if let Some(f) = v.on_key.clone() {
            let q = v.query.clone();
            if f(self, combo, &q) {
                return true;
            }
        }
        if let Body::Custom(c) = &mut v.body {
            let mut q = std::mem::take(&mut v.query);
            let handled = c.key(self, combo, &mut q);
            v.query = q;
            if handled {
                return true;
            }
        }
        match combo {
            "ctrl+k" => {
                let actions = self.current_actions(v);
                if !actions.is_empty() {
                    self.panel = Some(super::Panel { idx: 0, query: String::new(), actions });
                }
                return true;
            }
            "escape" => {
                if v.is_list() && !v.query.is_empty() && v.escape_clears {
                    v.query.clear();
                    v.dirty = true;
                } else {
                    self.later(|app| app.pop());
                }
                return true;
            }
            "ctrl+," => {
                self.later(|app| crate::features::run_command(app, "settings", Default::default()));
                return true;
            }
            _ => {}
        }
        if v.is_list() {
            let n = v.flat_len();
            let grid_cols = if let Body::Grid(c) = v.body { Some(c) } else { None };
            let mv = |v: &mut View, to: isize| {
                if n > 0 {
                    v.selected = to.clamp(0, n as isize - 1) as usize;
                    v.scroll_to_selected = true;
                    v.detail_cache = None;
                }
            };
            let sel = v.selected as isize;
            match (combo, grid_cols) {
                ("arrowdown", None) => mv(v, sel + 1),
                ("arrowup", None) => mv(v, sel - 1),
                ("arrowdown", Some(c)) => mv(v, grid_move(v, c, 1)),
                ("arrowup", Some(c)) => mv(v, grid_move(v, c, -1)),
                ("arrowright", Some(_)) if v.query.is_empty() => mv(v, sel + 1),
                ("arrowleft", Some(_)) if v.query.is_empty() => mv(v, sel - 1),
                ("pagedown", _) => mv(v, sel + 8),
                ("pageup", _) => mv(v, sel - 8),
                ("backspace", _) if v.query.is_empty() && self.stack.len() >= 1 && v.backspace_pops && self.panel.is_none() => {
                    self.later(|app| app.pop());
                }
                _ => {
                    return self.run_shortcut(v, combo);
                }
            }
            return true;
        }
        self.run_shortcut(v, combo) || {
            let _ = ui;
            false
        }
    }

    fn run_shortcut(&mut self, v: &mut View, combo: &str) -> bool {
        let in_textarea = matches!(&v.body, Body::Form(f) if self.st.textarea_focused && !f.fields.is_empty()) || (matches!(&v.body, Body::Custom(_)) && self.st.field_focused);
        let acts = self.current_actions(v);
        if combo == "enter" && !in_textarea {
            if let Body::Form(f) = &v.body {
                if !f.enter_submits {
                    return false;
                }
            }
            if let Body::Custom(_) = &v.body {
                if let Some(a) = acts.first() {
                    self.run_action(a);
                    return true;
                }
                return false;
            }
            if let Some(a) = acts.first() {
                self.run_action(a);
            }
            return true;
        }
        if let Some(a) = acts.iter().find(|a| a.shortcut.as_deref() == Some(combo)) {
            self.run_action(a);
            return true;
        }
        if combo == "ctrl+enter" && matches!(v.body, Body::Form(_)) {
            if let Some(a) = acts.first() {
                self.run_action(a);
            }
            return true;
        }
        false
    }

    // ------------------------------------------------------------ search bar
    fn search_bar(&mut self, ui: &mut Ui, v: &mut View, rect: Rect) {
        let t = self.theme.clone();
        let p = ui.painter().clone();
        let mut x = rect.min.x + 16.0;
        let cy = rect.center().y;
        if self.stack.len() >= 1 {
            let b = Rect::from_center_size(pos2(x + 14.0, cy), vec2(28.0, 28.0));
            let resp = ui.interact(b, ui.id().with("back"), Sense::click());
            p.rect_filled(b, r(7.0), t.field);
            glyph(&p, b.center(), super::icons::ARROW_LEFT, 15.0, if resp.hovered() { t.text } else { t.text2 });
            if resp.clicked() {
                self.later(|app| app.pop());
            }
            x += 38.0;
        }
        let mut right = rect.max.x - 16.0;
        if let Some(acc) = &mut v.accessory {
            let label = acc.options.iter().find(|o| o.0 == acc.value).map(|o| o.1.clone()).unwrap_or_default();
            let w = text_width(&p, &label, font(13.0)) + 34.0;
            let b = Rect::from_min_max(pos2(right - w, cy - 15.0), pos2(right, cy + 15.0));
            let id = ui.id().with(("acc", v.uid));
            let resp = ui.interact(b, id, Sense::click());
            p.rect_filled(b, r(7.0), t.field);
            p.rect_stroke(b, r(7.0), Stroke::new(1.0, t.border), StrokeKind::Inside);
            text_at(&p, pos2(b.min.x + 10.0, cy), Align2::LEFT_CENTER, &label, font(13.0), t.text, w);
            glyph(&p, pos2(b.max.x - 13.0, cy), super::icons::CARET_DOWN, 12.0, t.text2);
            let popup_id = id.with("popup");
            // Opens on click and closes on a click anywhere (from_response alone is always open).
            let toggle = resp.clicked().then_some(egui::SetOpenCommand::Toggle);
            let mut picked = None;
            egui::Popup::from_response(&resp).id(popup_id).open_memory(toggle).frame(egui::Frame::popup(ui.style()).fill(t.panel).stroke(Stroke::new(1.0, t.border)).corner_radius(r(9.0))).show(|ui| {
                ui.set_min_width(w.max(170.0));
                for (val, title) in &acc.options {
                    let sel = *val == acc.value;
                    if ui.add(egui::Button::selectable(sel, egui::RichText::new(title).color(t.text).size(13.0))).clicked() {
                        picked = Some(val.clone());
                    }
                }
            });
            if let Some(val) = picked {
                acc.value = val;
                v.selected = 0;
                v.dirty = true;
                egui::Popup::close_id(ui.ctx(), popup_id);
            }
            right = b.min.x - 10.0;
        }
        let custom_search = match &v.body {
            Body::Custom(c) => c.wants_search(),
            Body::List | Body::Grid(_) => true,
            _ => false,
        };
        let field = Rect::from_min_max(pos2(x, rect.min.y), pos2(right, rect.max.y));
        if !custom_search {
            text_at(&p, pos2(field.min.x, cy), Align2::LEFT_CENTER, &v.title, font(19.0), t.text3, field.width());
            return;
        }
        let id = egui::Id::new("search");
        let te = egui::TextEdit::singleline(&mut v.query)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(font(19.0))
            .text_color(t.text)
            .hint_text(egui::RichText::new(&v.placeholder).color(t.text3).size(19.0))
            .desired_width(field.width())
            .vertical_align(egui::Align::Center);
        let mut child = ui.new_child(UiBuilder::new().max_rect(field));
        child.visuals_mut().selection.bg_fill = t.accent.gamma_multiply(0.35);
        child.visuals_mut().text_cursor.stroke = Stroke::new(2.0, t.accent);
        let out = child.add_sized(field.size(), te);
        if out.changed() {
            v.selected = 0;
            v.scroll_to_selected = true;
            if v.debounce_ms > 0 {
                v.changed_at = Some(std::time::Instant::now());
            } else {
                v.dirty = true;
            }
        }
        let others_focused = self.panel.is_some() || self.st.field_focused || self.modal.is_some();
        if (self.focus_search || !out.has_focus()) && !others_focused {
            out.request_focus();
            self.focus_search = false;
        }
    }

    // ------------------------------------------------------------ list
    fn list_body(&mut self, ui: &mut Ui, v: &mut View, rect: Rect) {
        let t = self.theme.clone();
        let (list_rect, detail_rect) = if v.side_detail {
            let split = rect.min.x + rect.width() * 0.4;
            ui.painter().vline(split, rect.y_range(), Stroke::new(1.0, t.border));
            (Rect::from_min_max(rect.min, pos2(split, rect.max.y)), Some(Rect::from_min_max(pos2(split + 1.0, rect.min.y), rect.max)))
        } else {
            (rect, None)
        };
        if v.flat_len() == 0 {
            self.empty_state(ui, v, list_rect);
        } else {
            self.list_rows(ui, v, list_rect);
        }
        if let Some(d) = detail_rect {
            self.side_detail(ui, v, d);
        }
    }

    fn empty_state(&mut self, ui: &mut Ui, v: &View, rect: Rect) {
        let t = &self.theme;
        let p = ui.painter().clone();
        let (icon, title, desc) = v.empty.clone();
        let title = if title.is_empty() { if v.query.is_empty() { "Nothing here yet".to_string() } else { "No Results".to_string() } } else { title };
        let c = rect.center();
        let (t2, t1) = (t.text2, t.text);
        self.draw_icon(&p, Rect::from_center_size(c - vec2(0.0, 30.0), vec2(44.0, 44.0)), &icon);
        text_at(&p, c + vec2(0.0, 10.0), Align2::CENTER_CENTER, &title, semi(16.0), t1, rect.width() - 40.0);
        if !desc.is_empty() {
            let g = p.layout(desc, font(13.0), t2, 420.0_f32.min(rect.width() - 60.0));
            let pos = c + vec2(-g.size().x / 2.0, 24.0);
            p.galley(pos, g, t2);
        }
    }

    fn list_rows(&mut self, ui: &mut Ui, v: &mut View, rect: Rect) {
        let t = self.theme.clone();
        // Lay out rows: (y, height, kind) where kind = None for a header, Some(flat index) for an item.
        let mut rows: Vec<(f32, f32, Option<usize>, usize)> = vec![];
        let mut y = 6.0;
        let mut i = 0;
        for (si, s) in v.sections.iter().enumerate() {
            if !s.title.is_empty() {
                rows.push((y, SECTION_H, None, si));
                y += SECTION_H;
            }
            for it in &s.items {
                let h = if it.calc.is_some() { CALC_H } else { ITEM_H };
                rows.push((y, h, Some(i), si));
                y += h;
                i += 1;
            }
        }
        let total = y + 8.0;
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        let sel = v.selected;
        let scroll_to = if v.scroll_to_selected { rows.iter().find(|r| r.2 == Some(sel)).map(|r| (r.0, r.1)) } else { None };
        v.scroll_to_selected = false;
        let mut clicked = None;
        let mut hovered = None;
        let mut drag_drop: Option<(usize, usize)> = None;
        let pointer_moved = {
            let p = ui.input(|i| i.pointer.latest_pos());
            let moved = p != self.last_pointer;
            self.last_pointer = p;
            moved
        };
        let items: Vec<&Item> = v.flat().collect();
        let mut sa = egui::ScrollArea::vertical().id_salt(("list", v.uid)).auto_shrink([false, false]);
        if let Some((y0, h)) = scroll_to {
            let _ = (y0, h);
        }
        if sel == 0 && scroll_to.is_some() {
            sa = sa.vertical_scroll_offset(0.0);
        }
        let scroll_target = scroll_to;
        let mut draw_jobs: Vec<(Rect, usize)> = vec![];
        let mut header_jobs: Vec<(Rect, usize)> = vec![];
        let out = sa.show_viewport(&mut child, |ui, viewport| {
            ui.set_height(total);
            let origin = ui.min_rect().min;
            if let Some((y0, h)) = scroll_target {
                let r = Rect::from_min_size(pos2(origin.x, origin.y + y0), vec2(10.0, h));
                ui.scroll_to_rect(r, None);
            }
            for &(ry, rh, kind, si) in &rows {
                if ry + rh < viewport.min.y || ry > viewport.max.y {
                    continue;
                }
                let row = Rect::from_min_size(pos2(origin.x + 8.0, origin.y + ry), vec2(rect.width() - 16.0, rh));
                match kind {
                    None => header_jobs.push((row, si)),
                    Some(idx) => {
                        let it = items[idx];
                        let resp = ui.interact(row, ui.id().with(("row", idx)), if it.drag { Sense::click_and_drag() } else { Sense::click() });
                        if resp.hovered() && pointer_moved && self.drag_from.is_none() {
                            hovered = Some(idx);
                        }
                        if resp.clicked() {
                            clicked = Some(idx);
                        }
                        if it.drag {
                            if resp.drag_started() {
                                self.drag_from = Some(idx);
                            }
                            if let Some(from) = self.drag_from {
                                if resp.hovered() && ui.input(|i| i.pointer.any_released()) && from != idx && items[from].drag {
                                    drag_drop = Some((from, idx));
                                }
                            }
                        }
                        draw_jobs.push((row, idx));
                    }
                }
            }
        });
        let _ = out;
        if ui.input(|i| i.pointer.any_released()) && drag_drop.is_none() {
            self.drag_from = None;
        }
        let p = ui.painter().with_clip_rect(rect);
        for (row, si) in header_jobs {
            let s = &v.sections[si];
            text_at(&p, pos2(row.min.x + 10.0, row.max.y - 9.0), Align2::LEFT_BOTTOM, &s.title, semi(12.0), t.text3, row.width() - 20.0);
        }
        let hover_target = ui.input(|i| i.pointer.hover_pos());
        for (row, idx) in draw_jobs {
            let it = items[idx].clone();
            let selected = idx == sel;
            if selected {
                p.rect_filled(row, r(8.0), t.sel);
                if self.s.glass && t.rim.a() > 0 {
                    p.hline(row.shrink2(vec2(6.0, 0.0)).x_range(), row.min.y + 0.5, Stroke::new(1.0, t.rim));
                }
            }
            if let Some(from) = self.drag_from {
                if from == idx {
                    p.rect_filled(row, r(8.0), t.hover);
                } else if hover_target.is_some_and(|h| row.contains(h)) {
                    p.hline(row.x_range(), row.min.y, Stroke::new(2.0, t.accent));
                }
            }
            if let Some((q, a, label)) = &it.calc {
                self.calc_card(&p, row, q, a, label);
                continue;
            }
            self.item_row(&p, row, &it, rect.width());
        }
        drop(items);
        if let Some(i) = hovered {
            if v.selected != i {
                v.selected = i;
                v.detail_cache = None;
            }
        }
        if let Some((from, to)) = drag_drop {
            self.drag_from = None;
            if let Some(f) = v.on_reorder.clone() {
                let a = v.flat().nth(from).map(|i| i.id.clone()).unwrap_or_default();
                let b = v.flat().nth(to).map(|i| i.id.clone()).unwrap_or_default();
                self.later(move |app| f(app, &a, &b));
            }
        } else if let Some(i) = clicked {
            // A single click runs the item's main action, same as pressing Enter.
            v.selected = i;
            if let Some(a) = self.current_actions(v).first().cloned() {
                self.run_action(&a);
            }
        }
    }

    fn item_row(&mut self, p: &egui::Painter, row: Rect, it: &Item, _w: f32) {
        let t = self.theme.clone();
        let cy = row.center().y;
        let mut x = row.min.x + 10.0;
        if !matches!(it.icon, Icon::None) {
            self.draw_icon(p, Rect::from_center_size(pos2(x + 10.0, cy), vec2(20.0, 20.0)), &it.icon);
            x += 31.0;
        }
        // accessories from the right
        let mut right = row.max.x - 10.0;
        for a in it.acc.iter().rev() {
            match a {
                Acc::Text(s) => {
                    let rct = text_at(p, pos2(right, cy), Align2::RIGHT_CENTER, s, font(12.5), t.text3, 220.0);
                    right = rct.min.x - 10.0;
                }
                Acc::Tag(s) => {
                    let g = line(p, s, font(12.0), t.text2, 160.0);
                    let b = Rect::from_min_max(pos2(right - g.size().x - 14.0, cy - 10.0), pos2(right, cy + 10.0));
                    p.rect_filled(b, r(5.0), t.kbd);
                    p.galley(pos2(b.min.x + 7.0, cy - g.size().y / 2.0), g, t.text2);
                    right = b.min.x - 10.0;
                }
                Acc::Icon(g) => {
                    glyph(p, pos2(right - 7.0, cy), g, 14.0, t.text3);
                    right -= 24.0;
                }
            }
        }
        let avail = (right - x).max(40.0);
        let title = line(p, &it.title, font(14.0), t.text, avail);
        let tw = title.size().x;
        p.galley(pos2(x, cy - title.size().y / 2.0), title, t.text);
        if !it.subtitle.is_empty() && avail - tw > 30.0 {
            text_at(p, pos2(x + tw + 10.0, cy), Align2::LEFT_CENTER, &it.subtitle, font(13.5), t.text2, avail - tw - 10.0);
        }
    }

    fn calc_card(&self, p: &egui::Painter, row: Rect, q: &str, a: &str, label: &str) {
        let t = &self.theme;
        let half = row.width() / 2.0;
        let lc = pos2(row.min.x + half / 2.0, row.center().y);
        let rc = pos2(row.max.x - half / 2.0, row.center().y);
        for (c, val, lab) in [(lc, q, "Question"), (rc, a, label)] {
            text_at(p, c - vec2(0.0, 12.0), Align2::CENTER_CENTER, val, semi(26.0), t.text, half - 30.0);
            let g = line(p, lab, font(12.0), t.text3, half - 40.0);
            let b = Rect::from_center_size(c + vec2(0.0, 22.0), g.size() + vec2(18.0, 4.0));
            p.rect_filled(b, r(6.0), t.kbd);
            p.galley(b.center() - g.size() / 2.0, g, t.text3);
        }
        glyph(p, row.center(), super::icons::ARROW_RIGHT, 22.0, t.text3);
    }

    fn side_detail(&mut self, ui: &mut Ui, v: &mut View, rect: Rect) {
        let Some(it) = v.current().cloned() else { return };
        let blocks = match &v.detail_cache {
            Some((id, b)) if *id == it.id => b.clone(),
            _ => {
                let b = it.detail.as_ref().map(|f| f(self)).unwrap_or_default();
                v.detail_cache = Some((it.id.clone(), b.clone()));
                b
            }
        };
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(16.0, 14.0))));
        egui::ScrollArea::vertical().id_salt(("detail", v.uid, it.id.clone())).auto_shrink([false, false]).show(&mut child, |ui| {
            self.blocks(ui, &blocks);
        });
    }

    pub fn blocks(&mut self, ui: &mut Ui, blocks: &[Block]) {
        let t = self.theme.clone();
        let w = ui.available_width();
        for b in blocks {
            match b {
                Block::Text(s) => {
                    egui::Frame::NONE.fill(t.code).corner_radius(r(8.0)).inner_margin(12).show(ui, |ui| {
                        ui.set_width(w - 24.0);
                        egui::ScrollArea::vertical().max_height(260.0).id_salt(s.len()).show(ui, |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(s.chars().take(5000).collect::<String>()).font(mono(12.5)).color(t.text)).wrap().selectable(true));
                        });
                    });
                    ui.add_space(12.0);
                }
                Block::Image(path) => {
                    let tex = self.tex.image(path, 900);
                    egui::Frame::NONE.fill(t.code).corner_radius(r(8.0)).inner_margin(8).show(ui, |ui| {
                        ui.set_width(w - 16.0);
                        if let Some((id, sz)) = tex {
                            let fit = fit_size(vec2(sz[0] as f32, sz[1] as f32), vec2(w - 16.0, 240.0));
                            ui.vertical_centered(|ui| ui.add(egui::Image::new((id, fit)).corner_radius(4)));
                        } else {
                            ui.add_space(120.0);
                        }
                    });
                    ui.add_space(12.0);
                }
                Block::Color(c, big) => {
                    let (rct, _) = ui.allocate_exact_size(vec2(w, if *big { 180.0 } else { 120.0 }), Sense::hover());
                    ui.painter().rect_filled(rct, r(10.0), *c);
                    ui.painter().rect_stroke(rct, r(10.0), Stroke::new(1.0, t.border), StrokeKind::Inside);
                    ui.add_space(12.0);
                }
                Block::BigIcon(icon) => {
                    let (rct, _) = ui.allocate_exact_size(vec2(w, 124.0), Sense::hover());
                    let p = ui.painter().clone();
                    self.draw_icon(&p, Rect::from_center_size(rct.center(), vec2(72.0, 72.0)), icon);
                }
                Block::Markdown(md) => {
                    self.markdown(ui, md, 13.0);
                }
                Block::Meta(rows) => {
                    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().min.y, Stroke::new(1.0, t.border));
                    ui.add_space(6.0);
                    let n = rows.len();
                    for (i, (k, val)) in rows.iter().enumerate() {
                        if val.is_empty() {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            ui.set_min_height(30.0);
                            ui.label(egui::RichText::new(k).color(t.text2).size(13.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add(egui::Label::new(egui::RichText::new(val).color(t.text).size(13.0)).selectable(true).truncate());
                            });
                        });
                        if i + 1 < n {
                            ui.painter().hline(ui.max_rect().x_range(), ui.cursor().min.y, Stroke::new(1.0, t.border));
                        }
                    }
                }
            }
        }
    }

    pub fn markdown(&mut self, ui: &mut Ui, md: &str, size: f32) {
        let t = self.theme.clone();
        ui.style_mut().override_font_id = None;
        ui.style_mut().text_styles.insert(egui::TextStyle::Body, font(size + 1.5));
        ui.style_mut().text_styles.insert(egui::TextStyle::Monospace, mono(size - 0.5));
        ui.style_mut().text_styles.insert(egui::TextStyle::Heading, semi(size + 7.0));
        ui.visuals_mut().override_text_color = Some(t.text);
        ui.visuals_mut().hyperlink_color = t.accent;
        ui.visuals_mut().extreme_bg_color = t.code;
        ui.visuals_mut().faint_bg_color = t.code;
        ui.visuals_mut().widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
        ui.spacing_mut().item_spacing.y = 6.0;
        egui_commonmark::CommonMarkViewer::new().show(ui, &mut self.st.md_cache, md);
    }

    // ------------------------------------------------------------ grid
    fn grid_body(&mut self, ui: &mut Ui, v: &mut View, rect: Rect, cols: usize) {
        if v.flat_len() == 0 {
            self.empty_state(ui, v, rect);
            return;
        }
        let t = self.theme.clone();
        let inner = rect.shrink2(vec2(12.0, 0.0));
        let gap = 6.0;
        let cell = (inner.width() - gap * (cols as f32 - 1.0) - 10.0) / cols as f32;
        let mut rows: Vec<(f32, Option<usize>, usize, usize)> = vec![]; // y, header section, first idx, count
        let mut y = 4.0;
        let mut idx = 0;
        for (si, s) in v.sections.iter().enumerate() {
            if !s.title.is_empty() {
                rows.push((y, Some(si), 0, 0));
                y += SECTION_H;
            }
            let n = s.items.len();
            let mut k = 0;
            while k < n {
                let c = cols.min(n - k);
                rows.push((y, None, idx + k, c));
                y += cell + gap;
                k += c;
            }
            idx += n;
        }
        let total = y + 12.0;
        let sel = v.selected;
        let scroll_to = if v.scroll_to_selected { rows.iter().find(|r| r.1.is_none() && sel >= r.2 && sel < r.2 + r.3).map(|r| r.0) } else { None };
        v.scroll_to_selected = false;
        let items: Vec<Item> = v.flat().cloned().collect();
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
        let mut clicked = None;
        let mut hovered = None;
        let pointer_moved = {
            let p = ui.input(|i| i.pointer.latest_pos());
            let moved = p != self.last_pointer;
            self.last_pointer = p;
            moved
        };
        let mut cells: Vec<(Rect, usize)> = vec![];
        let mut heads: Vec<(Rect, usize)> = vec![];
        egui::ScrollArea::vertical().id_salt(("grid", v.uid)).auto_shrink([false, false]).show_viewport(&mut child, |ui, vp| {
            ui.set_height(total);
            let o = ui.min_rect().min;
            if let Some(y0) = scroll_to {
                ui.scroll_to_rect(Rect::from_min_size(pos2(o.x, o.y + y0), vec2(10.0, cell)), None);
            }
            for &(ry, head, first, count) in &rows {
                let h = if head.is_some() { SECTION_H } else { cell };
                if ry + h < vp.min.y || ry > vp.max.y {
                    continue;
                }
                if let Some(si) = head {
                    heads.push((Rect::from_min_size(pos2(o.x, o.y + ry), vec2(inner.width(), SECTION_H)), si));
                    continue;
                }
                for k in 0..count {
                    let rct = Rect::from_min_size(pos2(o.x + k as f32 * (cell + gap), o.y + ry), vec2(cell, cell));
                    let i = first + k;
                    let resp = ui.interact(rct, ui.id().with(("cell", i)), Sense::click());
                    if resp.hovered() && pointer_moved {
                        hovered = Some(i);
                    }
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                    let tip = items[i].title.clone();
                    resp.on_hover_text_at_pointer(tip);
                    cells.push((rct, i));
                }
            }
        });
        let p = ui.painter().with_clip_rect(rect);
        for (rct, si) in heads {
            text_at(&p, pos2(rct.min.x + 2.0, rct.max.y - 9.0), Align2::LEFT_BOTTOM, &v.sections[si].title, semi(12.0), t.text3, rct.width());
        }
        for (rct, i) in cells {
            let it = &items[i];
            p.rect_filled(rct, r(10.0), if i == sel { t.sel } else { t.field });
            if i == sel {
                p.rect_stroke(rct, r(10.0), Stroke::new(2.0, t.accent), StrokeKind::Inside);
            }
            if let Some(text) = &it.cell {
                let s = (rct.width() * 0.48).min(40.0);
                if let Some(id) = self.emoji_tex(text) {
                    p.image(id, Rect::from_center_size(rct.center(), vec2(s, s)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                } else {
                    text_at(&p, rct.center(), Align2::CENTER_CENTER, text, emoji(if text.chars().count() > 2 { 12.0 } else { s * 0.9 }), t.text, rct.width() - 8.0);
                }
            } else {
                self.draw_icon(&p, Rect::from_center_size(rct.center(), vec2(36.0, 36.0)), &it.icon);
            }
        }
        if let Some(i) = hovered {
            v.selected = i;
        }
        if let Some(i) = clicked {
            v.selected = i;
            if let Some(a) = self.current_actions(v).first().cloned() {
                self.run_action(&a);
            }
        }
    }

    // ------------------------------------------------------------ forms
    fn form_body(&mut self, ui: &mut Ui, v: &mut View, rect: Rect) {
        let t = self.theme.clone();
        let Body::Form(f) = &mut v.body else { return };
        let width = 620.0_f32.min(rect.width() - 40.0);
        let col = Rect::from_min_max(pos2(rect.center().x - width / 2.0, rect.min.y + 18.0), pos2(rect.center().x + width / 2.0, rect.max.y));
        let mut child = ui.new_child(UiBuilder::new().max_rect(col));
        let mut any_focus = false;
        let mut textarea_focus = false;
        let mut first_field: Option<egui::Id> = None;
        egui::ScrollArea::vertical().id_salt(("form", v.uid)).auto_shrink([false, false]).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            for fd in f.fields.clone() {
                match &fd.kind {
                    FieldKind::Description => {
                        ui.label(egui::RichText::new(&fd.title).color(t.text2).size(13.0));
                        continue;
                    }
                    FieldKind::Separator => {
                        ui.separator();
                        continue;
                    }
                    _ => {}
                }
                ui.horizontal_top(|ui| {
                    let (lr, _) = ui.allocate_exact_size(vec2(170.0, 30.0), Sense::hover());
                    text_at(ui.painter(), pos2(lr.max.x, lr.min.y + 15.0), Align2::RIGHT_CENTER, &fd.title, font(13.0), t.text2, 170.0);
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        let w = ui.available_width();
                        let val = f.values.entry(fd.id.clone()).or_default();
                        let fid = egui::Id::new(("field", v.uid, fd.id.clone()));
                        match &fd.kind {
                            FieldKind::Text | FieldKind::Password | FieldKind::TextArea(_) => {
                                let multi = matches!(fd.kind, FieldKind::TextArea(_));
                                let te = if let FieldKind::TextArea(rows) = fd.kind {
                                    egui::TextEdit::multiline(val).desired_rows(rows).font(mono(12.5))
                                } else {
                                    egui::TextEdit::singleline(val).password(matches!(fd.kind, FieldKind::Password)).font(font(13.5))
                                };
                                let resp = field_frame(ui, &t, w, |ui| ui.add(te.id(fid).frame(egui::Frame::NONE).desired_width(w - 20.0).text_color(t.text).hint_text(egui::RichText::new(&fd.placeholder).color(t.text3))));
                                if first_field.is_none() {
                                    first_field = Some(fid);
                                }
                                if resp.has_focus() {
                                    any_focus = true;
                                    textarea_focus |= multi;
                                }
                            }
                            FieldKind::Dropdown(opts) => {
                                let label = opts.iter().find(|o| o.0 == *val).map(|o| o.1.clone()).unwrap_or_else(|| val.clone());
                                egui::ComboBox::from_id_salt(fid).selected_text(label).width(w.min(260.0)).show_ui(ui, |ui| {
                                    for (ov, ot) in opts {
                                        ui.selectable_value(val, ov.clone(), ot);
                                    }
                                });
                            }
                            FieldKind::Check(label) => {
                                let mut b = val == "true";
                                if ui.checkbox(&mut b, egui::RichText::new(label).color(t.text).size(13.5)).changed() {
                                    *val = b.to_string();
                                }
                            }
                            FieldKind::Hotkey => {
                                let recording = f.recording.as_deref() == Some(fd.id.as_str());
                                let shown = if recording { "Press a shortcut…".to_string() } else if val.is_empty() { "Click and press a shortcut…".to_string() } else { crate::hotkey::pretty(val) };
                                let resp = field_frame(ui, &t, w, |ui| ui.add_sized(vec2(w - 20.0, 18.0), egui::Label::new(egui::RichText::new(shown).font(mono(13.0)).color(if recording { t.accent } else { t.text })).sense(Sense::click())));
                                if resp.clicked() {
                                    f.recording = Some(fd.id.clone());
                                }
                                if recording {
                                    any_focus = true;
                                    let rec = ui.input_mut(|i| {
                                        let mut out = None;
                                        i.events.retain(|e| match e {
                                            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                                                out = Some((*key, *modifiers));
                                                false
                                            }
                                            _ => true,
                                        });
                                        out
                                    });
                                    if let Some((key, m)) = rec {
                                        match key {
                                            Key::Escape => f.recording = None,
                                            Key::Backspace | Key::Delete => {
                                                val.clear();
                                                f.recording = None;
                                            }
                                            _ => {
                                                if let Some(acc) = crate::hotkey::from_egui(key, m) {
                                                    *val = acc;
                                                    f.recording = None;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                        if !fd.info.is_empty() {
                            ui.add(egui::Label::new(egui::RichText::new(&fd.info).color(t.text3).size(12.0)).wrap());
                        }
                    });
                });
            }
        });
        if !f.focused_once {
            f.focused_once = true;
            if let Some(id) = first_field {
                ui.memory_mut(|m| m.request_focus(id));
                any_focus = true;
            }
        }
        self.st.field_focused = any_focus;
        self.st.textarea_focused = textarea_focus;
    }

    // ------------------------------------------------------------ markdown pages
    fn detail_body(&mut self, ui: &mut Ui, v: &mut View, rect: Rect) {
        let t = self.theme.clone();
        let Body::Detail(d) = &mut v.body else { return };
        let md = d.markdown.clone();
        let meta = d.metadata.clone();
        let stick = d.scroll_to_end;
        let main = if meta.is_empty() { rect } else { Rect::from_min_max(rect.min, pos2(rect.max.x - 230.0, rect.max.y)) };
        let mut child = ui.new_child(UiBuilder::new().max_rect(main.shrink2(vec2(24.0, 0.0))));
        egui::ScrollArea::vertical().id_salt(("md", v.uid)).auto_shrink([false, false]).stick_to_bottom(stick).show(&mut child, |ui| {
            ui.add_space(18.0);
            self.markdown(ui, &md, 13.5);
            ui.add_space(28.0);
        });
        if !meta.is_empty() {
            ui.painter().vline(main.max.x, rect.y_range(), Stroke::new(1.0, t.border));
            let mr = Rect::from_min_max(pos2(main.max.x + 16.0, rect.min.y + 14.0), pos2(rect.max.x - 16.0, rect.max.y));
            let mut c = ui.new_child(UiBuilder::new().max_rect(mr));
            for (k, val) in meta {
                c.label(egui::RichText::new(k).color(t.text2).size(12.5));
                c.add(egui::Label::new(egui::RichText::new(val).color(t.text).size(13.0)).wrap().selectable(true));
                c.add_space(8.0);
            }
        }
    }

    // ------------------------------------------------------------ action bar, panel, modal
    fn action_bar(&mut self, ui: &mut Ui, v: &mut View, rect: Rect) {
        let t = self.theme.clone();
        let p = ui.painter().clone();
        let cy = rect.center().y;
        let acts = self.current_actions(v);
        let mut right = rect.max.x - 8.0;
        if acts.len() >= 2 {
            let kx = self.draw_kbd(&p, pos2(right - 8.0, cy), "ctrl+k");
            let lw = text_width(&p, "Actions", font(13.0));
            let b = Rect::from_min_max(pos2(kx - lw - 16.0, cy - 14.0), pos2(right, cy + 14.0));
            let resp = ui.interact(b, ui.id().with("actions-btn"), Sense::click());
            if resp.hovered() {
                p.rect_filled(b, r(6.0), t.sel);
                self.draw_kbd(&p, pos2(right - 8.0, cy), "ctrl+k");
            }
            text_at(&p, pos2(kx - 8.0, cy), Align2::RIGHT_CENTER, "Actions", font(13.0), t.text2, 100.0);
            if resp.clicked() {
                self.panel = if self.panel.is_some() { None } else { Some(super::Panel { idx: 0, query: String::new(), actions: acts.clone() }) };
            }
            right = b.min.x - 8.0;
            p.vline(right, (cy - 8.0)..=(cy + 8.0), Stroke::new(1.0, t.border));
            right -= 8.0;
        }
        if let Some(a) = acts.first() {
            let key = if matches!(v.body, Body::Form(_)) && a.shortcut.is_none() { "ctrl+enter" } else { "enter" };
            let kx = self.draw_kbd(&p, pos2(right - 8.0, cy), key);
            let lw = text_width(&p, &a.title, semi(13.0)).min(260.0);
            let b = Rect::from_min_max(pos2(kx - lw - 16.0, cy - 14.0), pos2(right, cy + 14.0));
            let resp = ui.interact(b, ui.id().with("primary-btn"), Sense::click());
            if resp.hovered() {
                p.rect_filled(b, r(6.0), t.sel);
                self.draw_kbd(&p, pos2(right - 8.0, cy), key);
            }
            text_at(&p, pos2(kx - 8.0, cy), Align2::RIGHT_CENTER, &a.title, semi(13.0), t.text, 260.0);
            if resp.clicked() {
                self.run_action(a);
            }
            right = b.min.x - 8.0;
        }
        let left = rect.min.x + 14.0;
        let maxw = right - left - 10.0;
        if let Some(toast) = &self.toast {
            let col = match toast.kind {
                ToastKind::Success => GREEN_OK,
                ToastKind::Failure => RED_ERR,
                ToastKind::Busy => t.accent,
            };
            let ic = pos2(left + 7.0, cy);
            match toast.kind {
                ToastKind::Busy => {
                    spinner(&p, ic, 6.0, t.accent, t.kbd, ui.input(|i| i.time));
                    ui.ctx().request_repaint();
                }
                ToastKind::Success => glyph(&p, ic, super::icons::CHECK_CIRCLE, 15.0, col),
                ToastKind::Failure => glyph(&p, ic, super::icons::WARNING, 15.0, col),
            }
            let text = toast.text.clone();
            text_at(&p, pos2(left + 20.0, cy), Align2::LEFT_CENTER, &text, font(13.0), t.text, maxw - 20.0);
        } else {
            let icon = v.icon.clone();
            self.draw_icon(&p, Rect::from_center_size(pos2(left + 9.0, cy), vec2(18.0, 18.0)), &icon);
            text_at(&p, pos2(left + 26.0, cy), Align2::LEFT_CENTER, &v.title, font(13.0), t.text2, maxw - 26.0);
        }
    }

    fn action_panel(&mut self, ui: &mut Ui, _v: &mut View, card: Rect) {
        let t = self.theme.clone();
        let Some(panel) = self.panel.as_mut() else { return };
        let list = panel_filtered(&panel.actions, &panel.query);
        panel.idx = panel.idx.min(list.len().saturating_sub(1));
        let mut rows_h = 12.0;
        let mut last_section = None;
        for a in &list {
            if a.section.is_some() && a.section != last_section {
                rows_h += SECTION_H;
            }
            last_section = a.section;
            rows_h += 36.0;
        }
        if list.is_empty() {
            rows_h += 44.0;
        }
        let max_h = card.height() * 0.62;
        let h = (rows_h + 44.0).min(max_h);
        let rect = Rect::from_min_size(pos2(card.max.x - 10.0 - 340.0, card.max.y - 50.0 - h), vec2(340.0, h));
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("panel"));
        let p = ui.ctx().layer_painter(layer);
        p.add(egui::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(100) }.as_shape(rect, r(11.0)));
        p.rect_filled(rect, r(11.0), t.panel);
        p.rect_stroke(rect, r(11.0), Stroke::new(1.0, t.border), StrokeKind::Outside);
        let search_rect = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 44.0), rect.max);
        p.hline(rect.x_range(), search_rect.min.y, Stroke::new(1.0, t.border));
        let list_rect = Rect::from_min_max(rect.min + vec2(6.0, 6.0), pos2(rect.max.x - 6.0, search_rect.min.y - 6.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(list_rect).layer_id(layer));
        let mut run = None;
        let idx = panel.idx;
        let query_empty = panel.query.is_empty();
        let mut hover_idx = None;
        egui::ScrollArea::vertical().id_salt("panel-list").auto_shrink([false, false]).show(&mut child, |ui| {
            let mut last = None;
            for (i, a) in list.iter().enumerate() {
                if a.section.is_some() && a.section != last {
                    let (hr, _) = ui.allocate_exact_size(vec2(list_rect.width(), SECTION_H), Sense::hover());
                    text_at(ui.painter(), pos2(hr.min.x + 10.0, hr.max.y - 8.0), Align2::LEFT_BOTTOM, a.section.unwrap_or(""), semi(12.0), t.text3, 300.0);
                }
                last = a.section;
                let (row, resp) = ui.allocate_exact_size(vec2(list_rect.width(), 36.0), Sense::click());
                let pp = ui.painter();
                if i == idx {
                    pp.rect_filled(row, r(8.0), t.sel);
                    ui.scroll_to_rect(row, None);
                }
                let col = if a.destructive { RED_ERR } else { t.text };
                glyph(pp, pos2(row.min.x + 18.0, row.center().y), a.icon, 15.0, if a.destructive { RED_ERR } else { t.text2 });
                let sc = if i == 0 && query_empty { Some("enter".to_string()) } else { a.shortcut.clone() };
                let mut right = row.max.x - 8.0;
                if let Some(sc) = sc {
                    right = self.draw_kbd(pp, pos2(row.max.x - 8.0, row.center().y), &sc) - 8.0;
                }
                text_at(pp, pos2(row.min.x + 36.0, row.center().y), Align2::LEFT_CENTER, &a.title, font(13.5), col, right - row.min.x - 36.0);
                if resp.hovered() && i != idx {
                    hover_idx = Some(i);
                }
                if resp.clicked() {
                    run = Some(a.clone());
                }
            }
            if list.is_empty() {
                ui.add_space(14.0);
                ui.vertical_centered(|ui| ui.label(egui::RichText::new("No actions").color(t.text3)));
            }
        });
        let mut sc = ui.new_child(UiBuilder::new().max_rect(search_rect.shrink2(vec2(14.0, 0.0))).layer_id(layer));
        let panel = self.panel.as_mut().unwrap();
        if let Some(i) = hover_idx {
            panel.idx = i;
        }
        let te = sc.add_sized(
            vec2(search_rect.width() - 28.0, 44.0),
            egui::TextEdit::singleline(&mut panel.query).id(egui::Id::new("panel-search")).frame(egui::Frame::NONE).font(font(13.5)).text_color(t.text).hint_text(egui::RichText::new("Search for actions…").color(t.text3)).vertical_align(egui::Align::Center),
        );
        te.request_focus();
        if te.changed() {
            panel.idx = 0;
        }
        if let Some(a) = run {
            self.run_action(&a);
        }
        // Clicking outside closes the panel.
        if ui.input(|i| i.pointer.any_pressed()) {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                if !rect.contains(pos) {
                    self.panel = None;
                    self.focus_search = true;
                }
            }
        }
    }

    fn modal_ui(&mut self, ui: &mut Ui, card: Rect) {
        let t = self.theme.clone();
        let Some(m) = &self.modal else { return };
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("modal"));
        let p = ui.ctx().layer_painter(layer);
        p.rect_filled(card, r(if self.s.glass { 0.0 } else { t.radius }), Color32::from_black_alpha(90));
        let msg_g = if m.message.is_empty() { None } else { Some(p.layout(m.message.clone(), font(13.0), t.text2, 300.0)) };
        let h = 22.0 + 40.0 + 14.0 + 22.0 + msg_g.as_ref().map(|g| g.size().y.min(140.0) + 8.0).unwrap_or(0.0) + 12.0 + 34.0 + 16.0;
        let rect = Rect::from_center_size(card.center(), vec2(340.0, h));
        p.add(egui::Shadow { offset: [0, 20], blur: 60, spread: 0, color: Color32::from_black_alpha(120) }.as_shape(rect, r(14.0)));
        p.rect_filled(rect, r(14.0), t.panel);
        p.rect_stroke(rect, r(14.0), Stroke::new(1.0, t.border), StrokeKind::Outside);
        let mut y = rect.min.y + 22.0;
        let (g, tint) = if m.destructive { (super::icons::WARNING, super::theme::Tint::Red) } else { (super::icons::INFO, super::theme::Tint::Blue) };
        let title = m.title.clone();
        let primary = m.primary.clone();
        let destructive = m.destructive;
        self.draw_icon(&p, Rect::from_min_size(pos2(rect.center().x - 20.0, y), vec2(40.0, 40.0)), &Icon::Tile(g, tint));
        y += 54.0;
        text_at(&p, pos2(rect.center().x, y + 10.0), Align2::CENTER_CENTER, &title, semi(15.0), t.text, 300.0);
        y += 28.0;
        if let Some(g) = msg_g {
            let gh = g.size().y.min(140.0);
            p.galley(pos2(rect.center().x - g.size().x / 2.0, y), g, t.text2);
            y += gh + 8.0;
        }
        y += 12.0;
        let bw = (rect.width() - 40.0 - 8.0) / 2.0;
        let cancel = Rect::from_min_size(pos2(rect.min.x + 20.0, y), vec2(bw, 32.0));
        let ok = Rect::from_min_size(pos2(cancel.max.x + 8.0, y), vec2(bw, 32.0));
        let rc = ui.interact(cancel, egui::Id::new("modal-cancel"), Sense::click());
        let ro = ui.interact(ok, egui::Id::new("modal-ok"), Sense::click());
        p.rect_filled(cancel, r(7.0), if rc.hovered() { t.sel } else { t.field });
        p.rect_stroke(cancel, r(7.0), Stroke::new(1.0, t.border), StrokeKind::Inside);
        text_at(&p, cancel.center() - vec2(14.0, 0.0), Align2::CENTER_CENTER, "Cancel", font(13.0), t.text, bw);
        self.draw_kbd(&p, pos2(cancel.max.x - 8.0, cancel.center().y), "escape");
        let okc = if destructive { RED_ERR } else { t.accent };
        p.rect_filled(ok, r(7.0), if ro.hovered() { okc.gamma_multiply(0.85) } else { okc });
        text_at(&p, ok.center() - vec2(10.0, 0.0), Align2::CENTER_CENTER, &primary, font(13.0), Color32::WHITE, bw - 30.0);
        text_at(&p, pos2(ok.max.x - 12.0, ok.center().y), Align2::RIGHT_CENTER, "↵", font(12.0), Color32::from_white_alpha(200), 20.0);
        if rc.clicked() {
            self.modal = None;
        } else if ro.clicked() {
            let run = self.modal.take().unwrap().on_yes;
            self.later(move |app| run(app));
        }
    }
}

fn field_frame(ui: &mut Ui, t: &super::theme::Theme, w: f32, add: impl FnOnce(&mut Ui) -> egui::Response) -> egui::Response {
    let out = egui::Frame::NONE.fill(t.field).stroke(Stroke::new(1.0, t.border)).corner_radius(r(7.0)).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(w - 20.0);
        add(ui)
    });
    if out.inner.has_focus() {
        ui.painter().rect_stroke(out.response.rect, r(7.0), Stroke::new(1.5, t.accent), StrokeKind::Inside);
    }
    out.inner
}

pub fn panel_filtered(actions: &[Action], q: &str) -> Vec<Action> {
    let q = q.to_lowercase();
    actions.iter().filter(|a| q.is_empty() || score(&q, &a.title) > 0.0).cloned().collect()
}

/// Up/down in a grid: same column in the previous/next row, across sections.
fn grid_move(v: &View, cols: usize, dir: i32) -> isize {
    let mut pos = vec![]; // (section, row, col) per flat index
    for (si, s) in v.sections.iter().enumerate() {
        for k in 0..s.items.len() {
            pos.push((si, k / cols, k % cols));
        }
    }
    let sel = v.selected.min(pos.len().saturating_sub(1));
    let Some(&(cs, cr, col)) = pos.get(sel) else { return 0 };
    let row_of = |i: usize| (pos[i].0, pos[i].1);
    if dir > 0 {
        let Some(n) = (sel + 1..pos.len()).find(|&i| row_of(i) != (cs, cr)) else { return sel as isize };
        let row = row_of(n);
        let members: Vec<usize> = (n..pos.len()).take_while(|&i| row_of(i) == row).collect();
        members.iter().rev().find(|&&i| pos[i].2 <= col).copied().unwrap_or(n) as isize
    } else {
        let Some(pv) = (0..sel).rev().find(|&i| row_of(i) != (cs, cr)) else { return sel as isize };
        let row = row_of(pv);
        let members: Vec<usize> = (0..=pv).rev().take_while(|&i| row_of(i) == row).collect();
        members.iter().find(|&&i| pos[i].2 <= col).copied().unwrap_or(pv) as isize
    }
}

#[allow(dead_code)]
fn unused(_p: Pos2) {}
