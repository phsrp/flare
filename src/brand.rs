//! Flare's (temporary) icon, drawn in code so the tray, window and exe never need an image file.
const BOLT: [(f32, f32); 7] = [(0.58, 0.10), (0.25, 0.55), (0.46, 0.55), (0.38, 0.90), (0.75, 0.42), (0.54, 0.42), (0.64, 0.10)];

fn inside(poly: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut c = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            c = !c;
        }
        j = i;
    }
    c
}

fn rounded(x: f32, y: f32, r: f32) -> bool {
    let cx = x.clamp(r, 1.0 - r);
    let cy = y.clamp(r, 1.0 - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// RGBA pixels, `size`×`size`.
pub fn rgba(size: u32) -> Vec<u8> {
    let ss = 4;
    let mut out = vec![0u8; (size * size * 4) as usize];
    let bg_top = [0x26 as f32, 0x23 as f32, 0x3a as f32];
    let bg_bot = [0x19 as f32, 0x17 as f32, 0x24 as f32];
    let rose = [0xeb as f32, 0xbc as f32, 0xba as f32];
    let love = [0xeb as f32, 0x6f as f32, 0x92 as f32];
    for py in 0..size {
        for px in 0..size {
            let (mut r, mut g, mut b, mut a) = (0f32, 0f32, 0f32, 0f32);
            for sy in 0..ss {
                for sx in 0..ss {
                    let x = (px as f32 + (sx as f32 + 0.5) / ss as f32) / size as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / ss as f32) / size as f32;
                    if !rounded(x, y, 0.22) {
                        continue;
                    }
                    let c = if inside(&BOLT, x, y) { mix(rose, love, y) } else { mix(bg_top, bg_bot, y) };
                    r += c[0];
                    g += c[1];
                    b += c[2];
                    a += 1.0;
                }
            }
            let i = ((py * size + px) * 4) as usize;
            if a > 0.0 {
                out[i] = (r / a) as u8;
                out[i + 1] = (g / a) as u8;
                out[i + 2] = (b / a) as u8;
                out[i + 3] = (a / (ss * ss) as f32 * 255.0) as u8;
            }
        }
    }
    out
}

pub fn hicon(size: u32) -> isize {
    crate::service::rgba_icon(&rgba(size), size)
}
