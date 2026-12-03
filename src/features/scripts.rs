//! Script commands: your PowerShell, Python, Node and batch scripts as commands.
use super::*;

#[derive(Clone, Default)]
pub struct Script {
    pub id: String,
    pub title: String,
    pub package: String,
    pub icon: String,
    pub description: String,
}

pub fn init(_app: &mut Flare) {}
pub fn commands(_v: &mut Vec<Command>) {}
pub fn run_script(_app: &mut Flare, _s: &Script) {}
