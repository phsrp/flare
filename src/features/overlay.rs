//! Extra windows: HUD, dictation pill, floating notes, confetti, color picker.
use super::*;

#[derive(Default)]
pub struct Overlay {}

impl Overlay {
    pub fn hud(&mut self, _text: &str) {}
    pub fn owns(&self, _hwnd: isize) -> bool {
        false
    }
}

pub fn show(_app: &mut Flare, _ctx: &egui::Context) {}
pub fn confetti(_app: &mut Flare) {}
