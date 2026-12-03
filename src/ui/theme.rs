//! Colors from Flare 1's CSS: Dark, Light, Rosé Pine (main, Moon, Dawn), each with or without Liquid Glass.
use egui::Color32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Red,
    Orange,
    Yellow,
    Green,
    Mint,
    Teal,
    Blue,
    Indigo,
    Purple,
    Pink,
    Gray,
    Brown,
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: String,
    pub dark: bool,
    pub glass: bool,
    pub bg: Color32,
    pub bg_solid: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub sel: Color32,
    pub hover: Color32,
    pub field: Color32,
    pub kbd: Color32,
    pub code: Color32,
    pub panel: Color32,
    pub frame: Color32,
    pub rim: Color32,
    pub sheen: Color32,
    pub accent: Color32,
    pub radius: f32,
    /// Rosé Pine palette for icon tiles (love, gold, rose, pine, foam, iris, muted).
    pub rose: Option<[Color32; 7]>,
    /// Solid window outline color (Rosé Pine), for the DWM border on glass windows.
    pub outline: Option<[u8; 3]>,
}

const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied_const(r, g, b, (a * 255.0) as u8)
}
const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(s.get(..6)?, 16).ok()?;
    Some(hex(v))
}

/// CSS-style colors: #rgb, #rrggbb, #rrggbbaa, rgb(), rgba(), hsl(), hsla().
pub fn parse_color(s: &str) -> Option<Color32> {
    let s = s.trim().to_lowercase();
    if let Some(h) = s.strip_prefix('#') {
        let h: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
        if !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let v = u32::from_str_radix(h.get(..6)?, 16).ok()?;
        let a = if h.len() == 8 { u8::from_str_radix(&h[6..8], 16).ok()? } else { 255 };
        return Some(Color32::from_rgba_unmultiplied((v >> 16) as u8, (v >> 8) as u8, v as u8, a));
    }
    let (name, rest) = s.split_once('(')?;
    let nums: Vec<f32> = rest.trim_end_matches(')').split([',', ' ', '/']).filter(|x| !x.is_empty()).map(|x| x.trim_end_matches(['%', 'g', 'd', 'e'].as_ref()).parse::<f32>()).collect::<Result<_, _>>().ok()?;
    if nums.len() < 3 {
        return None;
    }
    let a = nums.get(3).map(|a| if *a <= 1.0 { a * 255.0 } else { *a }).unwrap_or(255.0) as u8;
    match name.trim() {
        "rgb" | "rgba" => Some(Color32::from_rgba_unmultiplied(nums[0] as u8, nums[1] as u8, nums[2] as u8, a)),
        "hsl" | "hsla" => {
            let (h, sat, l) = (nums[0] / 360.0, nums[1] / 100.0, nums[2] / 100.0);
            let q = if l < 0.5 { l * (1.0 + sat) } else { l + sat - l * sat };
            let p = 2.0 * l - q;
            let f = |mut t: f32| {
                t = t.rem_euclid(1.0);
                if t < 1.0 / 6.0 {
                    p + (q - p) * 6.0 * t
                } else if t < 0.5 {
                    q
                } else if t < 2.0 / 3.0 {
                    p + (q - p) * (2.0 / 3.0 - t) * 6.0
                } else {
                    p
                }
            };
            let c = |v: f32| (v * 255.0).round() as u8;
            Some(Color32::from_rgba_unmultiplied(c(f(h + 1.0 / 3.0)), c(f(h)), c(f(h - 1.0 / 3.0)), a))
        }
        _ => None,
    }
}

pub const RED_ERR: Color32 = hex(0xff453a);
pub const GREEN_OK: Color32 = hex(0x30d158);

impl Theme {
    pub fn new(name: &str, glass: bool, accent: &str, system_dark: bool) -> Theme {
        let rose_mode = match name {
            "rosepine" | "rosepine-moon" => Some(true),
            "rosepine-dawn" => Some(false),
            _ => None,
        };
        let dark = rose_mode.unwrap_or(match name {
            "dark" => true,
            "light" => false,
            _ => system_dark,
        });
        let mut t = if dark {
            Theme {
                name: name.into(),
                dark,
                glass,
                bg: rgba(28, 28, 31, 0.97),
                bg_solid: hex(0x1c1c1f),
                border: rgba(255, 255, 255, 0.09),
                text: hex(0xf2f2f4),
                text2: rgba(235, 235, 245, 0.6),
                text3: rgba(235, 235, 245, 0.38),
                sel: rgba(255, 255, 255, 0.08),
                hover: rgba(255, 255, 255, 0.05),
                field: rgba(255, 255, 255, 0.06),
                kbd: rgba(255, 255, 255, 0.1),
                code: rgba(255, 255, 255, 0.06),
                panel: hex(0x2a2a2e),
                frame: rgba(255, 255, 255, 0.11),
                rim: Color32::TRANSPARENT,
                sheen: Color32::TRANSPARENT,
                accent: hex(0xff6363),
                radius: 12.0,
                rose: None,
                outline: None,
            }
        } else {
            Theme {
                name: name.into(),
                dark,
                glass,
                bg: rgba(250, 250, 251, 0.98),
                bg_solid: hex(0xfafafb),
                border: rgba(0, 0, 0, 0.08),
                text: hex(0x1d1d1f),
                text2: rgba(60, 60, 67, 0.7),
                text3: rgba(60, 60, 67, 0.45),
                sel: rgba(0, 0, 0, 0.06),
                hover: rgba(0, 0, 0, 0.035),
                field: rgba(0, 0, 0, 0.045),
                kbd: rgba(0, 0, 0, 0.07),
                code: rgba(0, 0, 0, 0.045),
                panel: hex(0xffffff),
                frame: rgba(0, 0, 0, 0.1),
                rim: Color32::TRANSPARENT,
                sheen: Color32::TRANSPARENT,
                accent: hex(0xff6363),
                radius: 12.0,
                rose: None,
                outline: None,
            }
        };
        if glass {
            if dark {
                t.bg = rgba(18, 18, 22, 0.22);
                t.bg_solid = rgba(30, 30, 36, 0.85);
                t.border = rgba(255, 255, 255, 0.1);
                t.sel = rgba(255, 255, 255, 0.13);
                t.hover = rgba(255, 255, 255, 0.07);
                t.field = rgba(255, 255, 255, 0.09);
                t.kbd = rgba(255, 255, 255, 0.14);
                t.panel = rgba(44, 44, 52, 0.92);
                t.sheen = rgba(255, 255, 255, 0.07);
                t.rim = rgba(255, 255, 255, 0.22);
                t.frame = rgba(255, 255, 255, 0.14);
            } else {
                t.bg = rgba(255, 255, 255, 0.16);
                t.bg_solid = rgba(250, 250, 252, 0.85);
                t.border = rgba(0, 0, 0, 0.07);
                t.sel = rgba(255, 255, 255, 0.62);
                t.hover = rgba(255, 255, 255, 0.36);
                t.field = rgba(255, 255, 255, 0.45);
                t.kbd = rgba(255, 255, 255, 0.7);
                t.panel = rgba(255, 255, 255, 0.9);
                t.sheen = rgba(255, 255, 255, 0.35);
                t.rim = rgba(255, 255, 255, 0.85);
                t.frame = rgba(255, 255, 255, 0.55);
            }
        }
        let rp = |love, gold, rose, pine, foam, iris, muted| [hex(love), hex(gold), hex(rose), hex(pine), hex(foam), hex(iris), hex(muted)];
        match name {
            "rosepine" => {
                t.bg = rgba(25, 23, 36, 0.98);
                t.bg_solid = hex(0x191724);
                t.border = hex(0x26233a);
                t.text = hex(0xe0def4);
                t.text2 = hex(0x908caa);
                t.text3 = hex(0x6e6a86);
                t.sel = rgba(64, 61, 82, 0.7);
                t.hover = hex(0x21202e);
                t.field = hex(0x1f1d2e);
                t.kbd = hex(0x26233a);
                t.code = hex(0x1f1d2e);
                t.panel = hex(0x1f1d2e);
                if glass {
                    t.bg = rgba(25, 23, 36, 0.4);
                    t.bg_solid = rgba(31, 29, 46, 0.88);
                    t.panel = rgba(31, 29, 46, 0.94);
                    t.sel = rgba(110, 106, 134, 0.3);
                    t.hover = rgba(110, 106, 134, 0.15);
                    t.field = rgba(110, 106, 134, 0.17);
                    t.kbd = rgba(110, 106, 134, 0.26);
                    t.rim = rgba(224, 222, 244, 0.16);
                    t.sheen = rgba(235, 188, 186, 0.06);
                }
                t.frame = hex(0xebbcba);
                t.outline = Some([0xeb, 0xbc, 0xba]);
                t.rose = Some(rp(0xeb6f92, 0xf6c177, 0xebbcba, 0x31748f, 0x9ccfd8, 0xc4a7e7, 0x6e6a86));
            }
            "rosepine-moon" => {
                t.bg = rgba(35, 33, 54, 0.98);
                t.bg_solid = hex(0x232136);
                t.border = hex(0x393552);
                t.text = hex(0xe0def4);
                t.text2 = hex(0x908caa);
                t.text3 = hex(0x6e6a86);
                t.sel = rgba(68, 65, 90, 0.75);
                t.hover = hex(0x2a283e);
                t.field = hex(0x2a273f);
                t.kbd = hex(0x393552);
                t.code = hex(0x2a273f);
                t.panel = hex(0x2a273f);
                if glass {
                    t.bg = rgba(35, 33, 54, 0.4);
                    t.bg_solid = rgba(42, 39, 63, 0.88);
                    t.panel = rgba(42, 39, 63, 0.94);
                    t.sel = rgba(110, 106, 134, 0.32);
                    t.hover = rgba(110, 106, 134, 0.16);
                    t.field = rgba(110, 106, 134, 0.18);
                    t.kbd = rgba(110, 106, 134, 0.28);
                    t.rim = rgba(224, 222, 244, 0.16);
                    t.sheen = rgba(234, 154, 151, 0.06);
                }
                t.frame = hex(0xea9a97);
                t.outline = Some([0xea, 0x9a, 0x97]);
                t.rose = Some(rp(0xeb6f92, 0xf6c177, 0xea9a97, 0x3e8fb0, 0x9ccfd8, 0xc4a7e7, 0x6e6a86));
            }
            "rosepine-dawn" => {
                t.bg = rgba(250, 244, 237, 0.98);
                t.bg_solid = hex(0xfaf4ed);
                t.border = hex(0xf2e9e1);
                t.text = hex(0x575279);
                t.text2 = hex(0x797593);
                t.text3 = hex(0x9893a5);
                t.sel = rgba(223, 218, 217, 0.75);
                t.hover = hex(0xf4ede8);
                t.field = hex(0xfffaf3);
                t.kbd = hex(0xf2e9e1);
                t.code = hex(0xfffaf3);
                t.panel = hex(0xfffaf3);
                if glass {
                    t.bg = rgba(250, 244, 237, 0.32);
                    t.bg_solid = rgba(255, 250, 243, 0.88);
                    t.panel = rgba(255, 250, 243, 0.94);
                    t.sel = rgba(255, 250, 243, 0.7);
                    t.hover = rgba(255, 250, 243, 0.4);
                    t.field = rgba(255, 250, 243, 0.5);
                    t.kbd = rgba(242, 233, 225, 0.85);
                    t.rim = rgba(255, 255, 255, 0.8);
                    t.sheen = rgba(255, 255, 255, 0.3);
                }
                t.frame = hex(0xd7827e);
                t.outline = Some([0xd7, 0x82, 0x7e]);
                t.rose = Some(rp(0xb4637a, 0xea9d34, 0xd7827e, 0x286983, 0x56949f, 0x907aa9, 0x9893a5));
            }
            _ => {}
        }
        if t.rose.is_some() {
            t.radius = 22.0;
        }
        // A named theme brings its own accent unless you picked a custom one.
        let custom = parse_hex(accent).unwrap_or(hex(0xff6363));
        t.accent = match t.rose {
            Some(p) if accent.eq_ignore_ascii_case("#ff6363") => p[2],
            _ => custom,
        };
        t
    }

    pub fn tint(&self, tint: Tint) -> Color32 {
        if let Some([love, gold, rose, pine, foam, iris, muted]) = self.rose {
            return match tint {
                Tint::Red | Tint::Pink => love,
                Tint::Orange | Tint::Yellow => gold,
                Tint::Brown => rose,
                Tint::Green | Tint::Mint | Tint::Teal => foam,
                Tint::Blue => pine,
                Tint::Indigo | Tint::Purple => iris,
                Tint::Gray => muted,
            };
        }
        match tint {
            Tint::Red => hex(0xff5f57),
            Tint::Orange => hex(0xff9f0a),
            Tint::Yellow => hex(0xffd60a),
            Tint::Green => hex(0x30d158),
            Tint::Mint => hex(0x63e6be),
            Tint::Teal => hex(0x40c8e0),
            Tint::Blue => hex(0x0a84ff),
            Tint::Indigo => hex(0x5e5ce6),
            Tint::Purple => hex(0xbf5af2),
            Tint::Pink => hex(0xff375f),
            Tint::Gray => hex(0x8e8e93),
            Tint::Brown => hex(0xac8e68),
        }
    }

    /// White glyphs on dark tiles, dark glyphs on pale ones (Rosé Pine's gold/foam/rose are light).
    pub fn glyph_on(&self, bg: Color32) -> Color32 {
        if self.rose.is_none() {
            return Color32::WHITE;
        }
        let lum = (0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32) / 255.0;
        if lum > 0.62 { hex(0x191724) } else { Color32::WHITE }
    }

    pub fn on_accent(&self) -> Color32 {
        self.glyph_on(self.accent)
    }
}
