//! AI chat, Quick AI and AI commands (Claude and Gemini).
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiCommand {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub prompt: String,
}

#[derive(Default)]
pub struct AiState {}

pub fn init(_app: &mut Flare) {}
pub fn tick(_app: &mut Flare) {}
pub fn commands(_v: &mut Vec<Command>) {}
pub fn run_ai_command(_app: &mut Flare, _c: &AiCommand, _o: Opts) {}
