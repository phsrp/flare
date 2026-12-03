//! Quicklinks, color picker, bookmarks, Windows settings, generators.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Quicklink {
    pub id: String,
    pub name: String,
    pub url: String,
    pub icon: String,
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ColorEntry {
    pub id: String,
    pub hex: String,
    pub time: i64,
}

pub fn init(_app: &mut Flare) {}
pub fn commands(_v: &mut Vec<Command>) {}
pub fn open_quicklink(_app: &mut Flare, _q: &Quicklink, _o: Opts) {}
pub fn pick_color(_app: &mut Flare) {}
