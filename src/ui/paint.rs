//! Drawing helpers: fonts, single-line text with ellipsis, icons, keyboard chips.
use super::Flare;
use super::model::Icon;
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use std::sync::Arc;

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}
pub fn ph(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("ph".into()))
}
pub fn ph_fill(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("ph-fill".into()))
}
pub fn emoji(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("emoji".into()))
}
pub fn r(v: f32) -> CornerRadius {
    CornerRadius::same(v.round().clamp(0.0, 255.0) as u8)
}

/// One line of text, cut with "…" to fit `max_w`.
pub fn line(painter: &Painter, text: &str, font: FontId, color: Color32, max_w: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.replace('\n', " "), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    painter.layout_job(job)
}
pub fn text_at(painter: &Painter, pos: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32, max_w: f32) -> Rect {
    let g = line(painter, text, font, color, max_w);
    let rect = anchor.anchor_size(pos, g.size());
    painter.galley(rect.min, g, color);
    rect
}
pub fn text_width(painter: &Painter, text: &str, font: FontId) -> f32 {
    painter.layout_no_wrap(text.to_string(), font, Color32::WHITE).size().x
}

pub fn glyph(painter: &Painter, center: Pos2, g: &str, size: f32, color: Color32) {
    painter.text(center, Align2::CENTER_CENTER, g, ph(size), color);
}

impl Flare {
    pub fn draw_icon(&mut self, painter: &Painter, rect: Rect, icon: &Icon) {
        let size = rect.width();
        let c = rect.center();
        match icon {
            Icon::None => {}
            Icon::Tile(g, tint) => {
                let bg = self.theme.tint(*tint);
                painter.rect_filled(rect, r((size * 0.3).min(6.0)), bg);
                painter.rect_stroke(rect, r((size * 0.3).min(6.0)), Stroke::new(0.5, Color32::from_white_alpha(50)), egui::StrokeKind::Inside);
                glyph(painter, c, g, size * 0.66, self.theme.glyph_on(bg));
            }
            Icon::Plain(g) => glyph(painter, c, g, size * 0.85, self.theme.text2),
            Icon::Emoji(e) => {
                if let Some(id) = self.emoji_tex(e) {
                    painter.image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                } else {
                    painter.text(c, Align2::CENTER_CENTER, e, emoji(size * 0.82), self.theme.text);
                }
            }
            Icon::Swatch(col) => {
                painter.circle_filled(c, size / 2.0, *col);
                painter.circle_stroke(c, size / 2.0 - 0.5, Stroke::new(1.0, Color32::from_gray(128).gamma_multiply(0.4)));
            }
            Icon::File(path) => {
                if let Some(id) = self.tex.shell(path) {
                    painter.image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
            }
            Icon::Image(path) => {
                if let Some((id, sz)) = self.tex.image(path, 128) {
                    let fit = fit_size(vec2(sz[0] as f32, sz[1] as f32), rect.size());
                    painter.image(id, Rect::from_center_size(c, fit), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
            }
        }
    }

    /// Keyboard chip(s) for a shortcut like "ctrl+shift+c", drawn right-aligned ending at `right`. Returns the left edge.
    pub fn draw_kbd(&self, painter: &Painter, right: Pos2, shortcut: &str) -> f32 {
        let mut x = right.x;
        for k in kbd_labels(shortcut).iter().rev() {
            let g = painter.layout_no_wrap(k.clone(), font(11.5), self.theme.text2);
            let w = (g.size().x + 10.0).max(20.0);
            let rect = Rect::from_min_size(pos2(x - w, right.y - 10.0), vec2(w, 20.0));
            painter.rect_filled(rect, r(5.0), self.theme.kbd);
            painter.galley(rect.center() - g.size() / 2.0, g, self.theme.text2);
            x -= w + 3.0;
        }
        x + 3.0
    }
}

pub fn kbd_labels(shortcut: &str) -> Vec<String> {
    shortcut
        .split('+')
        .map(|k| match k {
            "ctrl" => "Ctrl".into(),
            "shift" => "⇧".into(),
            "alt" => "Alt".into(),
            "enter" => "↵".into(),
            "backspace" => "⌫".into(),
            "delete" => "Del".into(),
            "escape" => "Esc".into(),
            "arrowup" => "↑".into(),
            "arrowdown" => "↓".into(),
            "space" => "Space".into(),
            "tab" => "Tab".into(),
            other => other.to_uppercase(),
        })
        .collect()
}

pub fn fit_size(img: Vec2, max: Vec2) -> Vec2 {
    let s = (max.x / img.x).min(max.y / img.y).min(1.0);
    img * s
}

pub fn spinner(painter: &Painter, c: Pos2, radius: f32, color: Color32, track: Color32, t: f64) {
    painter.circle_stroke(c, radius, Stroke::new(2.0, track));
    let start = (t * std::f64::consts::TAU * 1.4) as f32;
    let pts: Vec<Pos2> = (0..=16).map(|i| {
        let a = start + i as f32 / 16.0 * 1.6;
        c + Vec2::angled(a) * radius
    }).collect();
    painter.add(egui::Shape::line(pts, Stroke::new(2.0, color)));
}
