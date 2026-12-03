//! Clipboard history: text, links, colors, files and images you copy.
use super::*;
use crate::win::{self, ClipData};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    pub id: String,
    pub time: i64,
    pub count: u32,
    pub hash: String,
    #[serde(rename = "type")]
    pub kind: String, // text | link | color | file | image
    pub text: String,
    pub files: Option<Vec<String>>,
    pub source: Option<String>,
    pub image: Option<String>,
    pub width: u32,
    pub height: u32,
    pub pinned: bool,
}

#[derive(Default)]
pub struct History {
    pub list: Vec<Entry>,
    last_hash: String,
    ignore_seq: u32,
    dirty: bool,
}

fn hash_bytes(b: &[u8]) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    b.hash(&mut h);
    let a = h.finish();
    let mut h2 = std::collections::hash_map::DefaultHasher::new();
    (b.len(), a).hash(&mut h2);
    format!("{:016x}{:016x}", a, h2.finish())
}

fn img_dir() -> std::path::PathBuf {
    let d = crate::store::dir().join("clipboard-images");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn init(app: &mut Flare) {
    app.st.clip.list = crate::store::load("clipboard");
    app.st.clip.ignore_seq = win::clipboard_seq();
}

pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("clipboard-history", "Clipboard History", "Clipboard", t("Clipboard", Tint::Orange), &["paste", "copy", "history"], |app, o| {
        let q = o.query.unwrap_or_default();
        app.push(view(&q));
    }));
}

fn classify(text: &str) -> &'static str {
    let t = text.trim();
    let lower = t.to_lowercase();
    if (lower.starts_with("http://") || lower.starts_with("https://")) && !t.chars().any(char::is_whitespace) {
        return "link";
    }
    if let Some(hex) = t.strip_prefix('#') {
        if matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return "color";
        }
    }
    if (lower.starts_with("rgb(") || lower.starts_with("rgba(") || lower.starts_with("hsl(") || lower.starts_with("hsla(")) && t.ends_with(')') && t.matches(')').count() == 1 {
        return "color";
    }
    "text"
}

/// Something new was copied (WM_CLIPBOARDUPDATE).
pub fn on_change(app: &mut Flare) {
    if !app.s.clipboard_enabled {
        return;
    }
    let seq = win::clipboard_seq();
    if seq == app.st.clip.ignore_seq {
        return;
    }
    // Content marked private (password managers, our own temporary pastes).
    if win::has_format(win::format_id("ExcludeClipboardContentFromMonitorProcessing")) || win::has_format(win::format_id("Clipboard Viewer Ignore")) {
        return;
    }
    let src = {
        let s = win::clipboard_owner_exe();
        if s.is_empty() { None } else { Some(s.trim_end_matches(".exe").trim_end_matches(".EXE").to_string()) }
    };
    let ignore: Vec<String> = app.s.clipboard_ignore_apps.to_lowercase().split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    if src.as_ref().is_some_and(|s| ignore.contains(&s.to_lowercase())) {
        return;
    }
    let files = win::read_files();
    let text = win::read_text().unwrap_or_default();
    let entry = if !files.is_empty() {
        let h = hash_bytes(files.join("\n").as_bytes());
        Some(Entry { hash: h, kind: "file".into(), text: files.join("\n"), files: Some(files), ..Default::default() })
    } else if text.trim().is_empty() && (win::has_format(win::format_id("PNG")) || win::has_format(win::CF_DIB)) {
        win::read_image().and_then(|img| {
            let h = hash_bytes(img.as_raw());
            let file = img_dir().join(format!("{h}.png"));
            if !file.exists() && img.save(&file).is_err() {
                return None;
            }
            Some(Entry { hash: h, kind: "image".into(), image: Some(file.to_string_lossy().to_string()), width: img.width(), height: img.height(), ..Default::default() })
        })
    } else if !text.trim().is_empty() {
        let h = hash_bytes(text.as_bytes());
        let tt = text.trim();
        let mut kind = classify(&text).to_string();
        let mut files = None;
        let b = tt.as_bytes();
        if b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' && !tt.contains('\n') && std::path::Path::new(tt).exists() {
            kind = "file".into();
            files = Some(vec![tt.to_string()]);
        }
        let mut t2 = text.clone();
        if t2.len() > 200_000 {
            let mut cut = 200_000;
            while !t2.is_char_boundary(cut) {
                cut -= 1;
            }
            t2.truncate(cut);
        }
        Some(Entry { hash: h, kind, text: t2, files, ..Default::default() })
    } else {
        None
    };
    let Some(mut e) = entry else { return };
    if e.hash == app.st.clip.last_hash {
        return;
    }
    app.st.clip.last_hash = e.hash.clone();
    e.source = src;
    add(app, e);
}

fn add(app: &mut Flare, entry: Entry) {
    let now = crate::store::now_ms();
    let list = &mut app.st.clip.list;
    if let Some(i) = list.iter().position(|h| h.hash == entry.hash) {
        let mut old = list.remove(i);
        old.time = now;
        old.count = old.count.max(1) + 1;
        list.insert(0, old);
    } else {
        let mut e = entry;
        e.id = format!("{}{}", &e.hash[..12.min(e.hash.len())], radix36(now as u64));
        e.time = now;
        e.count = 1;
        list.insert(0, e);
    }
    persist(app);
}

fn radix36(mut n: u64) -> String {
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut s = vec![];
    while n > 0 {
        s.push(digits[(n % 36) as usize]);
        n /= 36;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

fn persist(app: &mut Flare) {
    let max = app.s.clipboard_max.max(1) as usize;
    let cutoff = crate::store::now_ms() - app.s.clipboard_days.max(1) as i64 * 86_400_000;
    let mut keep = vec![];
    let mut kept_unpinned = 0;
    for it in std::mem::take(&mut app.st.clip.list) {
        if it.pinned || (kept_unpinned < max && it.time >= cutoff) {
            if !it.pinned {
                kept_unpinned += 1;
            }
            keep.push(it);
        } else if let Some(img) = &it.image {
            let _ = std::fs::remove_file(img);
        }
    }
    app.st.clip.list = keep;
    app.st.clip.dirty = true;
    save_now(app);
    // An open clipboard view shows the new entry.
    for v in &mut app.stack {
        if v.id == "clipboard" {
            v.dirty = true;
            v.keep_selection = true;
        }
    }
    app.ctx.request_repaint();
}

pub fn save_now(app: &mut Flare) {
    if app.st.clip.dirty {
        crate::store::save("clipboard", &app.st.clip.list);
        app.st.clip.dirty = false;
    }
}

fn entry_data(e: &Entry, plain: bool) -> Option<ClipData> {
    match e.kind.as_str() {
        "image" => image::open(e.image.as_ref()?).ok().map(|i| ClipData::Image(i.to_rgba8())),
        "file" if e.files.as_ref().is_some_and(|f| !f.is_empty() && f.iter().all(|p| std::path::Path::new(p).exists())) && !plain => Some(ClipData::Files(e.files.clone()?)),
        _ => Some(ClipData::Text(if plain { e.text.replace("\r\n", "\n") } else { e.text.clone() })),
    }
}

/// Copy an entry back without recording it again.
fn write_entry(app: &mut Flare, e: &Entry, plain: bool) -> bool {
    let Some(d) = entry_data(e, plain) else { return false };
    let ok = win::write(&d, false);
    app.st.clip.ignore_seq = win::clipboard_seq();
    app.st.clip.last_hash = e.hash.clone();
    ok
}

fn paste_entry(app: &mut Flare, id: &str, plain: bool) {
    let Some(e) = app.st.clip.list.iter().find(|x| x.id == id).cloned() else { return };
    app.return_to_previous();
    if write_entry(app, &e, plain) {
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(30));
            win::paste();
        });
    }
}

/// Delete every entry that isn't pinned (and its saved image).
pub fn clear_unpinned(app: &mut Flare) {
    for e in app.st.clip.list.iter().filter(|e| !e.pinned) {
        if let Some(img) = &e.image {
            let _ = std::fs::remove_file(img);
        }
    }
    app.st.clip.list.retain(|e| e.pinned);
    persist(app);
}

/// Put something on the clipboard just long enough to paste it, then put your clipboard back.
pub fn paste_temporary(data: &ClipData, restore_ms: u64) {
    let data = match data {
        ClipData::Text(t) => ClipData::Text(t.clone()),
        ClipData::Image(i) => ClipData::Image(i.clone()),
        ClipData::Files(f) => ClipData::Files(f.clone()),
    };
    let restore_ms = if restore_ms == 0 { 400 } else { restore_ms };
    std::thread::spawn(move || {
        let prev = win::snapshot();
        if !win::write(&data, true) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        win::paste();
        std::thread::sleep(std::time::Duration::from_millis(restore_ms));
        if !prev.is_empty() {
            win::restore(&prev);
        }
    });
}

/// The text selected in the app in front (copies it, then puts your clipboard back).
pub fn grab_selection() -> Option<String> {
    let prev = win::snapshot();
    let seq = win::clipboard_seq();
    win::release_modifiers();
    win::copy();
    let start = std::time::Instant::now();
    while win::clipboard_seq() == seq && start.elapsed() < std::time::Duration::from_millis(350) {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    let text = if win::clipboard_seq() != seq { win::read_text() } else { None };
    if !prev.is_empty() {
        win::restore(&prev);
    }
    text.filter(|t| !t.trim().is_empty())
}

fn type_name(k: &str) -> &'static str {
    match k {
        "image" => "Image",
        "link" => "Link",
        "color" => "Color",
        "file" => "File",
        _ => "Text",
    }
}

fn item(e: &Entry) -> Item {
    let is_img = e.kind == "image";
    let title = if is_img { format!("Image ({}×{})", e.width, e.height) } else { e.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect() };
    let icon = match e.kind.as_str() {
        "color" => crate::ui::theme::parse_color(e.text.trim()).map(Icon::Swatch).unwrap_or(Icon::Plain(l("Palette"))),
        "image" => e.image.clone().map(Icon::Image).unwrap_or(Icon::Plain(l("Image"))),
        "link" => Icon::Plain(l("Link")),
        "file" => e.files.as_ref().and_then(|f| f.first()).map(|f| Icon::File(f.clone())).unwrap_or(Icon::Plain(l("File"))),
        _ => Icon::Plain(l("Type")),
    };
    let mut it = Item::new(&e.id, title).icon(icon);
    if is_img {
        it.keywords = vec!["image".into(), e.source.clone().unwrap_or_default()];
    } else {
        it.keywords = vec![e.text.chars().take(2000).collect(), e.source.clone().unwrap_or_default()];
    }
    if e.pinned {
        it.acc.push(Acc::Icon(l("Pin")));
    }
    let e2 = e.clone();
    it.detail = Some(Rc::new(move |_app| {
        let mut b = vec![];
        match e2.kind.as_str() {
            "image" => {
                if let Some(p) = &e2.image {
                    b.push(Block::Image(p.clone()));
                }
            }
            "color" => {
                if let Some(c) = crate::ui::theme::parse_color(e2.text.trim()) {
                    b.push(Block::Color(c, false));
                }
                b.push(Block::Text(e2.text.clone()));
            }
            _ => b.push(Block::Text(e2.text.chars().take(5000).collect())),
        }
        let mut meta = vec![];
        if let Some(s) = &e2.source {
            meta.push(("Application".to_string(), s.clone()));
        }
        meta.push(("Content type".into(), type_name(&e2.kind).into()));
        if is_img {
            meta.push(("Dimensions".into(), format!("{}×{}", e2.width, e2.height)));
        } else {
            meta.push(("Characters".into(), e2.text.chars().count().to_string()));
            meta.push(("Words".into(), e2.text.split_whitespace().count().to_string()));
        }
        meta.push(("Times copied".into(), e2.count.max(1).to_string()));
        meta.push(("Last copied".into(), local_time(e2.time, "%Y-%m-%d %H:%M")));
        b.push(Block::Meta(meta));
        b
    }));
    let id = e.id.clone();
    let i1 = id.clone();
    it.actions.push(Action::new("Paste to Active App", l("ClipboardPaste"), move |app| paste_entry(app, &i1, false)));
    let i2 = id.clone();
    it.actions.push(Action::new("Copy to Clipboard", l("Copy"), move |app| {
        if let Some(e) = app.st.clip.list.iter().find(|x| x.id == i2).cloned() {
            write_entry(app, &e, false);
            app.hud("Copied to Clipboard");
        }
    }));
    if !is_img {
        let i3 = id.clone();
        it.actions.push(Action::new("Paste as Plain Text", l("Type"), move |app| paste_entry(app, &i3, true)).key("ctrl+shift+enter"));
    }
    if e.kind == "link" {
        let u = e.text.trim().to_string();
        it.actions.push(Action::new("Open Link", l("Globe"), move |app| {
            win::open(&u);
            app.hide();
        }).key("ctrl+o"));
    }
    if e.kind == "file" {
        if let Some(f) = e.files.as_ref().and_then(|f| f.first()).cloned() {
            it.actions.push(Action::new("Open File", l("File"), move |app| {
                win::open(&f);
                app.hide();
            }).key("ctrl+o"));
        }
    }
    let i4 = id.clone();
    it.actions.push(Action::new(if e.pinned { "Unpin Entry" } else { "Pin Entry" }, l(if e.pinned { "PinOff" } else { "Pin" }), move |app| {
        if let Some(x) = app.st.clip.list.iter_mut().find(|x| x.id == i4) {
            x.pinned = !x.pinned;
        }
        persist(app);
    }).key("ctrl+shift+p"));
    if !is_img {
        let txt = e.text.clone();
        it.actions.push(Action::new("Save as Snippet", l("FileText"), move |app| {
            let name: String = txt.chars().take(30).collect();
            let f = super::snippets::form(app, &super::snippets::Snippet { name, text: txt.clone(), ..Default::default() });
            app.push(f);
        }).key("ctrl+s"));
        let txt = e.text.clone();
        it.actions.push(Action::new("Ask AI About This", l("Sparkles"), move |app| super::run_command(app, "ai-chat", Opts { attach_text: Some(txt.clone()), ..Default::default() })).key("ctrl+j"));
    }
    let i5 = id.clone();
    it.actions.push(Action::new("Delete Entry", l("Trash2"), move |app| {
        if let Some(i) = app.st.clip.list.iter().position(|x| x.id == i5) {
            let e = app.st.clip.list.remove(i);
            if let Some(img) = e.image {
                let _ = std::fs::remove_file(img);
            }
            persist(app);
        }
    }).danger().key("ctrl+x"));
    it.actions.push(Action::new("Delete All Entries", l("Trash2"), |app| {
        app.confirm("Delete all clipboard history?", "Pinned entries are kept. This cannot be undone.", "Delete All", true, clear_unpinned);
    }).danger().key("ctrl+shift+x"));
    it
}

pub fn view(query: &str) -> View {
    View::list("clipboard", "Clipboard History", t("Clipboard", Tint::Orange))
        .ph("Type to filter entries…")
        .query(query)
        .with_detail()
        .dropdown("all", vec![("all", "All Types"), ("pinned", "Pinned"), ("text", "Text"), ("image", "Images"), ("link", "Links"), ("color", "Colors"), ("file", "Files")])
        .empty(t("Clipboard", Tint::Orange), "Clipboard is empty", "Copy something and it will show up here.")
        .loader(|app, _q, f| {
            let items: Vec<&Entry> = app.st.clip.list.iter().filter(|c| f == "all" || f.is_empty() || (if f == "pinned" { c.pinned } else { c.kind == f })).collect();
            let pinned: Vec<Item> = items.iter().filter(|e| e.pinned).map(|e| item(e)).collect();
            let rest: Vec<Item> = items.iter().filter(|e| !e.pinned).map(|e| item(e)).collect();
            let title = if rest.is_empty() { String::new() } else { format!("Today & Earlier · {} entries", rest.len()) };
            vec![section("Pinned", pinned), section(title, rest)]
        })
}
