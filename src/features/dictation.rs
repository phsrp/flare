//! Dictation: hold Ctrl+Win (or Win+H) to talk; Whisper turns speech into text.
use super::*;

#[derive(Default)]
pub struct Dict {}

pub fn commands(_v: &mut Vec<Command>) {}
pub fn tick(_app: &mut Flare) {}
pub fn toggle(_app: &mut Flare) {}
pub fn start(_app: &mut Flare, _hold: bool) {}
pub fn stop(_app: &mut Flare) {}
pub fn cancel(_app: &mut Flare) {}
