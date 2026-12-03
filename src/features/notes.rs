//! Floating notes: a small always-on-top notepad, plus "Search Notes" in the launcher.
use super::*;
use crate::ui::paint::*;
use egui::{Align2, Pos2, Rect, Stroke, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Note {
    pub id: String,
    pub content: String,
    pub updated: i64,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
struct Bounds {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

thread_local! {
    static NOTES: std::cell::RefCell<NotesState> = std::cell::RefCell::new(NotesState::default());
}

#[derive(Default)]
struct NotesState {
    list: Vec<Note>,
    active: String,
    dirty: bool,
    edited_at: Option<std::time::Instant>,
    preview: bool,
    loaded: bool,
}

fn load() {
    NOTES.with(|n| {
        let mut n = n.borrow_mut();
        if n.loaded {
            return;
        }
        n.loaded = true;
        n.list = crate::store::load_or("notes", || vec![Note { id: "note-1".into(), content: "# Welcome to Floating Notes\n\nJot anything down. Notes save automatically.".into(), updated: crate::store::now_ms() }]);
        n.active = crate::store::load::<Option<String>>("notes-active").unwrap_or_default();
    });
}

fn save() {
    NOTES.with(|n| {
        let mut n = n.borrow_mut();
        crate::store::save("notes", &n.list);
        crate::store::save("notes-active", &n.active);
        n.dirty = false;
    });
}

pub fn list() -> Vec<Note> {
    load();
    NOTES.with(|n| n.borrow().list.clone())
}

pub fn init(_app: &mut Flare) {
    load();
}

pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("floating-notes", "Toggle Floating Notes", "Floating Notes", t("StickyNote", Tint::Yellow), &["notes", "scratchpad"], |app, _| toggle(app)));
    v.push(cmd("search-notes", "Search Notes", "Floating Notes", t("NotebookText", Tint::Yellow), &[], |app, _| app.push(view())));
}

pub fn toggle(app: &mut Flare) {
    load();
    app.overlay.notes_open = !app.overlay.notes_open;
    if app.overlay.notes_open {
        app.overlay.notes_focus = true;
        app.hide();
    } else {
        save();
    }
    app.ctx.request_repaint();
}

fn open(app: &mut Flare, id: &str) {
    load();
    NOTES.with(|n| n.borrow_mut().active = id.to_string());
    app.overlay.notes_open = true;
    app.overlay.notes_focus = true;
    app.hide();
}

fn new_note() -> String {
    load();
    let id = super::extras::new_id("notes");
    NOTES.with(|n| {
        let mut n = n.borrow_mut();
        n.list.insert(0, Note { id: id.clone(), content: String::new(), updated: crate::store::now_ms() });
        n.active = id.clone();
        n.preview = false;
    });
    save();
    id
}

fn title_of(n: &Note) -> String {
    let line = n.content.lines().find(|l| !l.trim().is_empty()).unwrap_or("Untitled");
    line.trim_start_matches('#').trim().chars().take(60).collect()
}

fn view() -> View {
    View::list("notes", "Search Notes", t("NotebookText", Tint::Yellow))
        .with_detail()
        .loader(|_, _, _| {
            let mut notes = list();
            notes.sort_by(|a, b| b.updated.cmp(&a.updated));
            vec![section(
                "",
                notes
                    .iter()
                    .map(|n| {
                        let mut it = Item::new(&n.id, title_of(n)).icon(Icon::Plain(l("StickyNote")));
                        it.keywords.push(n.content.clone());
                        it.acc.push(Acc::Text(time_ago(n.updated)));
                        let c = n.content.clone();
                        it.detail = Some(Rc::new(move |_| vec![Block::Markdown(c.clone())]));
                        let id = n.id.clone();
                        it.actions.push(Action::new("Open Note", l("StickyNote"), move |app| open(app, &id)));
                        let c2 = n.content.clone();
                        it.actions.push(Action::new("Copy Note", l("Copy"), move |app| app.copy(&c2, "Copied to Clipboard")));
                        let id2 = n.id.clone();
                        it.actions.push(Action::new("Delete Note", l("Trash2"), move |app| {
                            let id2 = id2.clone();
                            app.confirm("Delete this note?", "", "Delete", true, move |app| {
                                NOTES.with(|n| n.borrow_mut().list.retain(|x| x.id != id2));
                                save();
                                app.refresh();
                            });
                        }).danger().key("ctrl+x"));
                        it
                    })
                    .collect(),
            )]
        })
        .extra(|_| {
            vec![Action::new("New Note", l("Plus"), |app| {
                let id = new_note();
                open(app, &id);
            }).key("ctrl+n")]
        })
}

/// The floating notes window (drawn every frame while open).
pub fn window(app: &mut Flare, ctx: &egui::Context) {
    load();
    let bounds: Option<Bounds> = crate::store::load("notes-bounds");
    let s = crate::win::dpi_scale(app.hwnd).max(1.0);
    let b = bounds.unwrap_or_else(|| {
        let (x, y) = crate::win::cursor();
        let (work, _) = crate::win::monitor_at(x, y);
        Bounds { x: (work.x + work.w) as f32 / s - 380.0, y: work.y as f32 / s + 60.0, width: 340.0, height: 420.0 }
    });
    let t = app.theme.clone();
    let pinned = app.overlay.notes_pinned;
    let mut close = false;
    let mut toggle_pin = false;
    let mut builder = ViewportBuilder::default()
        .with_title("Floating Notes")
        .with_decorations(false)
        .with_transparent(true)
        .with_taskbar(false)
        .with_resizable(true)
        .with_min_inner_size([260.0, 200.0])
        .with_position(pos2(b.x, b.y))
        .with_inner_size([b.width, b.height]);
    if pinned {
        builder = builder.with_always_on_top();
    }
    let mut md_cache = std::mem::take(&mut app.st.md_cache);
    let mut want_focus = app.overlay.notes_focus;
    let mut focused = false;
    ctx.show_viewport_immediate(ViewportId::from_hash_of("flare-notes"), builder, |ui, _| {
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(rect, r(10.0), t.bg_solid);
        p.rect_stroke(rect, r(10.0), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 38.0));
        // Drag the window by its top bar.
        let drag = ui.interact(bar.shrink2(vec2(120.0, 0.0)).translate(vec2(-60.0, 0.0)), ui.id().with("notes-drag"), egui::Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        NOTES.with(|nn| {
            let mut n = nn.borrow_mut();
            if n.list.is_empty() {
                n.list.push(Note { id: super::extras::new_id("notes"), content: String::new(), updated: crate::store::now_ms() });
            }
            if !n.list.iter().any(|x| x.id == n.active) {
                n.list.sort_by(|a, b| b.updated.cmp(&a.updated));
                n.active = n.list[0].id.clone();
            }
            let idx = n.list.iter().position(|x| x.id == n.active).unwrap_or(0);
            let title = title_of(&n.list[idx]);
            text_at(&p, pos2(bar.min.x + 14.0, bar.center().y), Align2::LEFT_CENTER, &title, semi(13.0), t.text, bar.width() - 170.0);
            // Toolbar buttons (right side): prev, next, new, preview, pin, close
            let icons = [("ArrowLeft", "prev"), ("ArrowRight", "next"), ("Plus", "new"), (if n.preview { "Pencil" } else { "Eye" }, "preview"), ("Pin", "pin"), ("X", "close")];
            let mut x = bar.max.x - 8.0;
            for (icon, act) in icons.iter().rev() {
                let br = Rect::from_center_size(pos2(x - 12.0, bar.center().y), vec2(24.0, 24.0));
                x -= 26.0;
                let resp = ui.interact(br, ui.id().with(("nb", *act)), egui::Sense::click());
                let on = *act == "pin" && pinned;
                if resp.hovered() || on {
                    p.rect_filled(br, r(6.0), if on { t.sel } else { t.hover });
                }
                glyph(&p, br.center(), l(icon), 14.0, if on { t.accent } else { t.text2 });
                if resp.clicked() {
                    let len = n.list.len();
                    match *act {
                        "prev" => n.active = n.list[(idx + len - 1) % len].id.clone(),
                        "next" => n.active = n.list[(idx + 1) % len].id.clone(),
                        "new" => {
                            let id = super::extras::new_id("notes");
                            n.list.insert(0, Note { id: id.clone(), content: String::new(), updated: crate::store::now_ms() });
                            n.active = id;
                            n.preview = false;
                            n.dirty = true;
                        }
                        "preview" => n.preview = !n.preview,
                        "pin" => toggle_pin = true,
                        _ => close = true,
                    }
                }
            }
            p.hline(rect.x_range(), bar.max.y, Stroke::new(1.0, t.border));
            let idx = n.list.iter().position(|x| x.id == n.active).unwrap_or(0);
            let body = Rect::from_min_max(pos2(rect.min.x + 12.0, bar.max.y + 8.0), rect.max - vec2(12.0, 30.0));
            let preview = n.preview;
            let mut changed = false;
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if preview {
                        egui_commonmark::CommonMarkViewer::new().show(ui, &mut md_cache, &n.list[idx].content);
                    } else {
                        let resp = ui.add(
                            egui::TextEdit::multiline(&mut n.list[idx].content)
                                .frame(egui::Frame::NONE)
                                .font(font(13.5))
                                .text_color(t.text)
                                .desired_width(f32::INFINITY)
                                .desired_rows(16)
                                .hint_text("Start typing…"),
                        );
                        changed = resp.changed();
                        // Put the cursor in the note when it opens (once the window has the keyboard).
                        if want_focus && ui.ctx().input(|i| i.focused) {
                            resp.request_focus();
                            want_focus = false;
                            focused = true;
                        }
                    }
                });
            });
            if changed {
                n.list[idx].updated = crate::store::now_ms();
                n.dirty = true;
                n.edited_at = Some(std::time::Instant::now());
            }
            // Footer: note count and delete.
            let foot = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 28.0), rect.max);
            text_at(&p, pos2(foot.min.x + 14.0, foot.center().y), Align2::LEFT_CENTER, &format!("{} of {} · {} words", idx + 1, n.list.len(), n.list[idx].content.split_whitespace().count()), font(11.5), t.text3, 220.0);
            let del = Rect::from_center_size(pos2(foot.max.x - 20.0, foot.center().y), vec2(22.0, 22.0));
            let dr = ui.interact(del, ui.id().with("notes-del"), egui::Sense::click());
            glyph(&p, del.center(), l("Trash2"), 13.0, if dr.hovered() { crate::ui::theme::RED_ERR } else { t.text3 });
            if dr.clicked() && n.list.len() > 1 {
                let id = n.list[idx].id.clone();
                n.list.retain(|x| x.id != id);
                n.active = n.list[0].id.clone();
                n.dirty = true;
            }
        });
        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape) || i.viewport().close_requested()) {
            close = true;
        }
        // Remember where the window is.
        let (outer, ppp) = ui.ctx().input(|i| (i.viewport().outer_rect, i.pixels_per_point));
        let _ = ppp;
        if let Some(o) = outer {
            let nb = Bounds { x: o.min.x, y: o.min.y, width: o.width(), height: o.height() };
            if bounds.is_none_or(|b| (b.x - nb.x).abs() > 1.0 || (b.y - nb.y).abs() > 1.0 || (b.width - nb.width).abs() > 1.0 || (b.height - nb.height).abs() > 1.0) {
                crate::store::save("notes-bounds", &nb);
            }
        }
    });
    app.st.md_cache = md_cache;
    thread_local! {
        static TRIES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    if focused || !want_focus {
        TRIES.with(|t| t.set(0));
    }
    if focused {
        app.overlay.notes_focus = false;
    } else if want_focus && TRIES.with(|t| t.replace(t.get() + 1)) > 40 {
        app.overlay.notes_focus = false; // give up quietly
    } else if want_focus {
        // Bring the notes window forward once the launcher is out of the way.
        if !app.is_shown() {
            let h = crate::win::find_own_window("Floating Notes");
            if h != 0 && crate::win::foreground() != h {
                crate::win::focus(h);
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
    }
    if toggle_pin {
        app.overlay.notes_pinned = !app.overlay.notes_pinned;
    }
    // Save a moment after typing stops.
    let due = NOTES.with(|n| {
        let n = n.borrow();
        n.dirty && n.edited_at.is_none_or(|t| t.elapsed() > std::time::Duration::from_millis(600))
    });
    if due {
        save();
    } else if NOTES.with(|n| n.borrow().dirty) {
        ctx.request_repaint_after(std::time::Duration::from_millis(650));
    }
    if close {
        app.overlay.notes_open = false;
        save();
    }
    let _ = Pos2::ZERO;
}
