//! System commands, window layouts, processes, Windows settings pages.
use super::*;

pub fn commands(_v: &mut Vec<Command>) {}
pub fn set_launch_at_login(_on: bool) {}
pub fn layout(_app: &mut Flare, _hwnd: isize, _name: &str) {}
pub fn run_system(_app: &mut Flare, _id: &str) {}
