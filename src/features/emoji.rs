//! Emoji & symbols picker. Color emoji are drawn with DirectWrite (egui can't draw color fonts).
use super::*;

pub struct Emoji {
    pub u: String,
    pub label: String,
    pub tags: String,
    pub group: u8,
}

const GROUPS: [&str; 10] = ["Smileys & Emotion", "People & Body", "", "Animals & Nature", "Food & Drink", "Travel & Places", "Activities", "Objects", "Symbols", "Flags"];
const SYMBOLS: &str = "→ ← ↑ ↓ ↔ ⇒ ⇐ ⇧ ⌘ ⌥ ⌃ ⏎ ⌫ ✓ ✔ ✗ ✘ • · … — – ° ± × ÷ ≈ ≠ ≤ ≥ ∞ √ ∑ π µ Ω ∆ € £ ¥ ¢ © ® ™ § ¶ † ‡ ★ ☆ ♥ ♦ ♣ ♠ ☀ ☁ ☂ ☃ ⚡ ♪ ♫ ☑ ☐";
const KAOMOJI: [&str; 3] = ["¯\\_(ツ)_/¯", "( ͡° ͜ʖ ͡°)", "(╯°□°)╯︵ ┻━┻"];

pub fn all() -> &'static Vec<Emoji> {
    static E: std::sync::OnceLock<Vec<Emoji>> = std::sync::OnceLock::new();
    E.get_or_init(|| {
        include_str!("../../assets/emoji.tsv")
            .lines()
            .filter_map(|l| {
                let mut p = l.split('\t');
                Some(Emoji { u: p.next()?.into(), label: p.next()?.into(), tags: p.next().unwrap_or("").into(), group: p.next().and_then(|g| g.trim().parse().ok()).unwrap_or(0) })
            })
            .collect()
    })
}

fn symbols() -> Vec<Emoji> {
    SYMBOLS.split(' ').chain(KAOMOJI).map(|s| Emoji { u: s.into(), label: format!("symbol {s}"), tags: String::new(), group: 99 }).collect()
}

pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("emoji", "Search Emoji & Symbols", "Emoji", t("Smile", Tint::Yellow), &["emoji", "symbol", "unicode"], |app, _| app.push(view())));
}

fn use_emoji(app: &mut Flare, u: &str, paste: bool) {
    app.st.recent_emoji.retain(|x| x != u);
    app.st.recent_emoji.insert(0, u.to_string());
    app.st.recent_emoji.truncate(36);
    crate::store::save("recent-emoji", &app.st.recent_emoji);
    if paste {
        app.paste_text(u);
    } else {
        app.copy(u, "Copied to Clipboard");
    }
}

fn item(u: &str, label: &str) -> Item {
    let mut it = Item::new(u, label);
    it.cell = Some(u.to_string());
    let (a, b, c) = (u.to_string(), u.to_string(), label.to_string());
    it.actions = vec![
        Action::new("Paste Emoji", l("ClipboardPaste"), move |app| use_emoji(app, &a, true)),
        Action::new("Copy Emoji", l("Copy"), move |app| use_emoji(app, &b, false)),
        Action::new("Copy Name", l("Type"), move |app| app.copy(&c, "Copied to Clipboard")).key("ctrl+shift+c"),
    ];
    it
}

fn view() -> View {
    let mut opts: Vec<(&str, &str)> = vec![("all", "All Categories"), ("recent", "Recently Used")];
    const IDX: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    for (i, g) in GROUPS.iter().enumerate() {
        if !g.is_empty() {
            opts.push((IDX[i], g));
        }
    }
    opts.push(("sym", "Text Symbols"));
    View::list("emoji", "Search Emoji & Symbols", t("Smile", Tint::Yellow))
        .ph("Search emoji and symbols…")
        .grid(9)
        .no_filter()
        .dropdown("all", opts)
        .loader(|app, q, group| {
            if app.st.recent_emoji.is_empty() {
                app.st.recent_emoji = crate::store::load("recent-emoji");
            }
            let ql = q.trim().to_lowercase();
            let find_label = |u: &str| all().iter().find(|e| e.u == u).map(|e| e.label.clone()).unwrap_or_else(|| u.to_string());
            if group == "sym" {
                return vec![section("Text Symbols", symbols().iter().map(|e| item(&e.u, &e.label)).collect())];
            }
            if group == "recent" {
                return vec![section("Recently Used", app.st.recent_emoji.iter().map(|u| item(u, &find_label(u))).collect())];
            }
            let list: Vec<&Emoji> = all().iter().filter(|e| group == "all" || group.is_empty() || e.group.to_string() == group).collect();
            if !ql.is_empty() {
                let syms = symbols();
                let mut scored: Vec<(f32, &Emoji)> = list.into_iter().chain(syms.iter()).map(|e| (score(&ql, &e.label).max(score(&ql, &e.tags) - 10.0), e)).filter(|(s, _)| *s > 20.0).collect();
                scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                return vec![section("", scored.into_iter().take(300).map(|(_, e)| item(&e.u, &e.label)).collect())];
            }
            let mut sections = vec![];
            if (group == "all" || group.is_empty()) && !app.st.recent_emoji.is_empty() {
                sections.push(section("Recently Used", app.st.recent_emoji.iter().take(18).map(|u| item(u, &find_label(u))).collect()));
            }
            for (gi, g) in GROUPS.iter().enumerate() {
                let items: Vec<Item> = list.iter().filter(|e| e.group as usize == gi).map(|e| item(&e.u, &e.label)).collect();
                if !items.is_empty() {
                    sections.push(section(*g, items));
                }
            }
            sections
        })
}

/// A color emoji as a texture (rendered once with DirectWrite, then cached).
pub fn texture(app: &mut Flare, e: &str) -> Option<egui::TextureId> {
    let key = format!("emoji:{e}");
    if let Some(t) = app.tex.get(&key) {
        return t;
    }
    let img = render_color_emoji(e, 72);
    match img {
        Some(img) => Some(app.tex.put(&app.ctx.clone(), &key, img)),
        None => {
            app.tex.mark_missing(&key);
            None
        }
    }
}

/// Draw text with Segoe UI Emoji in color using Direct2D + DirectWrite into a premultiplied bitmap.
pub fn render_color_emoji(text: &str, size: u32) -> Option<egui::ColorImage> {
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::Graphics::DirectWrite::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;
    use windows::core::*;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bmp = wic.CreateBitmap(size, size, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok()?;
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, ..Default::default() };
        let rt = d2d.CreateWicBitmapRenderTarget(&bmp, &props).ok()?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let fmt = dw.CreateTextFormat(w!("Segoe UI Emoji"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size as f32 * 0.74, w!("en-us")).ok()?;
        let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let brush = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.5, g: 0.5, b: 0.5, a: 1.0 }, None).ok()?;
        let wtext: Vec<u16> = text.encode_utf16().collect();
        rt.BeginDraw();
        rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        let rect = D2D_RECT_F { left: 0.0, top: 0.0, right: size as f32, bottom: size as f32 };
        rt.DrawText(&wtext, &fmt, &rect, &brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
        rt.EndDraw(None, None).ok()?;
        let mut px = vec![0u8; (size * size * 4) as usize];
        bmp.CopyPixels(std::ptr::null(), size * 4, &mut px).ok()?;
        if px.chunks_exact(4).all(|p| p[3] == 0) {
            return None;
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        Some(egui::ColorImage::from_rgba_premultiplied([size as usize, size as usize], &px))
    }
}
