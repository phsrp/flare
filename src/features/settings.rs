//! Settings screens and the welcome page.
use super::*;

pub fn commands(_v: &mut Vec<Command>) {}
pub fn welcome_view() -> View {
    View::detail("welcome", "Welcome to Flare", t("Zap", Tint::Red), "# Welcome to Flare".into())
}
