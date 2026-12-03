//! Accelerator strings ("Control+Shift+V", same format as Flare 1) <-> RegisterHotKey modifiers and keys.

pub fn parse(acc: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut vk = None;
    for part in acc.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "control" | "ctrl" | "commandorcontrol" | "cmdorctrl" => mods |= 2,
            "alt" | "option" => mods |= 1,
            "shift" => mods |= 4,
            "super" | "meta" | "win" | "command" | "cmd" => mods |= 8,
            k => vk = Some(key_vk(k)?),
        }
    }
    Some((mods, vk?))
}

fn key_vk(k: &str) -> Option<u32> {
    if k.len() == 1 {
        let c = k.chars().next()?.to_ascii_uppercase();
        if c.is_ascii_alphanumeric() {
            return Some(c as u32);
        }
        return Some(match c {
            ';' => 0xBA,
            '=' => 0xBB,
            ',' => 0xBC,
            '-' => 0xBD,
            '.' => 0xBE,
            '/' => 0xBF,
            '`' => 0xC0,
            '[' => 0xDB,
            '\\' => 0xDC,
            ']' => 0xDD,
            '\'' => 0xDE,
            _ => return None,
        });
    }
    if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x70 + n - 1);
        }
    }
    Some(match k {
        "space" => 0x20,
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "esc" | "escape" => 0x1B,
        "backspace" => 0x08,
        "delete" | "del" => 0x2E,
        "insert" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "plus" => 0xBB,
        "printscreen" => 0x2C,
        _ => return None,
    })
}

/// "Control+Alt+Left" -> "Ctrl+Alt+Left"
pub fn pretty(acc: &str) -> String {
    acc.replace("Control", "Ctrl").replace("Super", "Win")
}

/// Accelerator from an egui key press (for the shortcut recorder).
pub fn from_egui(key: egui::Key, m: egui::Modifiers) -> Option<String> {
    use egui::Key::*;
    let name = match key {
        Space => "Space".to_string(),
        Enter => "Enter".into(),
        Tab => "Tab".into(),
        Escape => "Esc".into(),
        Delete => "Delete".into(),
        Insert => "Insert".into(),
        Home => "Home".into(),
        End => "End".into(),
        PageUp => "PageUp".into(),
        PageDown => "PageDown".into(),
        ArrowUp => "Up".into(),
        ArrowDown => "Down".into(),
        ArrowLeft => "Left".into(),
        ArrowRight => "Right".into(),
        Comma => ",".into(),
        Period => ".".into(),
        Slash => "/".into(),
        Semicolon => ";".into(),
        Minus => "-".into(),
        Equals => "=".into(),
        OpenBracket => "[".into(),
        CloseBracket => "]".into(),
        Backslash => "\\".into(),
        Quote => "'".into(),
        Backtick => "`".into(),
        k => {
            let n = k.name();
            if n.len() == 1 || (n.starts_with('F') && n[1..].parse::<u32>().is_ok()) || n.starts_with("Num") {
                n.trim_start_matches("Num").to_string()
            } else {
                return None;
            }
        }
    };
    let mut parts = vec![];
    if m.ctrl {
        parts.push("Control");
    }
    if m.alt {
        parts.push("Alt");
    }
    if m.shift {
        parts.push("Shift");
    }
    let fkey = name.starts_with('F') && name.len() > 1;
    if parts.is_empty() && !fkey {
        return None;
    }
    let mut s = parts.join("+");
    if !s.is_empty() {
        s.push('+');
    }
    s.push_str(&name);
    Some(s)
}
