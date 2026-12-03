//! File search over your common folders (indexed in the background), plus browsing typed paths.
use super::*;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

pub struct Entry {
    pub name: String,
    pub lower: String,
    pub path: String,
    pub dir: bool,
}

#[derive(Default, Clone)]
pub struct Index {
    pub entries: Arc<RwLock<Vec<Entry>>>,
    pub indexing: Arc<std::sync::atomic::AtomicBool>,
}

const SKIP: [&str; 19] = ["node_modules", ".git", ".svn", ".hg", "__pycache__", ".venv", "venv", ".cache", ".next", "dist-electron", "appdata", "$recycle.bin", "system volume information", ".gradle", ".idea", ".vs", "target", "obj", "bin"];

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::*;
    unsafe {
        let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

pub fn roots(extra: &[String]) -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::*;
    let mut v: Vec<PathBuf> = [FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Videos, FOLDERID_Music].iter().filter_map(known_folder).collect();
    v.extend(extra.iter().map(PathBuf::from));
    let mut seen = std::collections::HashSet::new();
    v.retain(|p| p.exists() && seen.insert(p.to_string_lossy().to_lowercase()));
    v
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<Entry>, limit: usize) {
    if depth > 8 || out.len() >= limit {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut subdirs = vec![];
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') && name != ".config" {
            continue;
        }
        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        let path = e.path();
        let lower = name.to_lowercase();
        if is_dir && !SKIP.contains(&lower.as_str()) {
            subdirs.push(path.clone());
        }
        out.push(Entry { lower, name, path: path.to_string_lossy().to_string(), dir: is_dir });
    }
    for d in subdirs {
        walk(&d, depth + 1, out, limit);
    }
}

pub fn init(app: &mut Flare) {
    reindex(app);
}

pub fn reindex(app: &mut Flare) {
    use std::sync::atomic::Ordering::Relaxed;
    let idx = app.st.files.clone();
    if idx.indexing.swap(true, Relaxed) {
        return;
    }
    let extra = app.s.file_roots.clone();
    std::thread::Builder::new()
        .name("flare-files".into())
        .spawn(move || {
            let mut out = vec![];
            for r in roots(&extra) {
                walk(&r, 0, &mut out, 250_000);
            }
            if let Ok(mut e) = idx.entries.write() {
                *e = out;
            }
            idx.indexing.store(false, Relaxed);
        })
        .ok();
}

pub struct Hit {
    pub name: String,
    pub path: String,
    pub dir: bool,
}

pub fn search(app: &Flare, query: &str, limit: usize) -> Vec<Hit> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    // Typed paths: "C:\foo" or "~\foo" lists that folder.
    let b = query.as_bytes();
    let is_path = (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')) || query.starts_with('~');
    if is_path {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let p = PathBuf::from(if let Some(rest) = query.strip_prefix('~') { format!("{home}{rest}") } else { query.to_string() });
        let (dir, filter) = if p.is_dir() { (p.clone(), String::new()) } else { (p.parent().map(Path::to_path_buf).unwrap_or_default(), p.file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default()) };
        let Ok(rd) = std::fs::read_dir(&dir) else { return vec![] };
        return rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                name.to_lowercase().contains(&filter).then(|| Hit { dir: e.file_type().map(|t| t.is_dir()).unwrap_or(false), path: e.path().to_string_lossy().to_string(), name })
            })
            .take(200)
            .collect();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let Ok(entries) = app.st.files.entries.read() else { return vec![] };
    let mut scored: Vec<(f32, &Entry)> = vec![];
    for e in entries.iter() {
        if !words.iter().all(|w| e.lower.contains(w)) {
            continue;
        }
        let mut s = 0.0;
        if e.lower == q {
            s += 100.0;
        }
        if e.lower.starts_with(words[0]) {
            s += 40.0;
        }
        s -= e.path.len() as f32 / 20.0;
        if e.dir {
            s += 5.0;
        }
        scored.push((s, e));
        if scored.len() > 5000 {
            break;
        }
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.into_iter().take(limit).map(|(_, e)| Hit { name: e.name.clone(), path: e.path.clone(), dir: e.dir }).collect()
}

pub fn is_image(p: &str) -> bool {
    let l = p.to_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".ico"].iter().any(|e| l.ends_with(e))
}
pub fn is_text(p: &str) -> bool {
    let l = p.to_lowercase();
    let ext = l.rsplit_once('.').map(|x| x.1).unwrap_or("");
    matches!(ext, "txt" | "md" | "json" | "js" | "ts" | "tsx" | "jsx" | "css" | "html" | "htm" | "py" | "java" | "c" | "cpp" | "h" | "cs" | "go" | "rs" | "rb" | "php" | "sh" | "ps1" | "bat" | "yml" | "yaml" | "toml" | "ini" | "xml" | "csv" | "log")
}
/// First 4000 characters of a small text file.
pub fn preview_text(p: &str) -> Option<String> {
    let md = std::fs::metadata(p).ok()?;
    if md.is_dir() || md.len() > 512 * 1024 || !is_text(p) {
        return None;
    }
    let s = String::from_utf8_lossy(&std::fs::read(p).ok()?).to_string();
    Some(s.chars().take(4000).collect())
}

fn file_ms(t: std::io::Result<std::time::SystemTime>) -> Option<i64> {
    t.ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as i64)
}

fn hit_item(h: &Hit) -> Item {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let parent = Path::new(&h.path).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let sub = if !home.is_empty() && parent.to_lowercase().starts_with(&home.to_lowercase()) { format!("~{}", &parent[home.len()..]) } else { parent.clone() };
    let mut it = Item::new(&h.path, &h.name).sub(sub).icon(if h.dir { t("Folder", Tint::Blue) } else { Icon::File(h.path.clone()) });
    let (p, name, dir) = (h.path.clone(), h.name.clone(), h.dir);
    let (p0, parent0) = (p.clone(), parent.clone());
    it.detail = Some(Rc::new(move |_| {
        let mut b = vec![];
        if is_image(&p0) {
            b.push(Block::Image(p0.clone()));
        } else if let Some(txt) = preview_text(&p0) {
            b.push(Block::Text(txt));
        } else {
            b.push(Block::BigIcon(if dir { t("Folder", Tint::Blue) } else { Icon::File(p0.clone()) }));
        }
        let md = std::fs::metadata(&p0).ok();
        let kind = if dir { "Folder".to_string() } else { format!("{} file", p0.rsplit_once('.').map(|x| x.1.to_uppercase()).unwrap_or_default()) };
        let mut meta = vec![("Name".to_string(), name.clone()), ("Where".into(), parent0.clone()), ("Kind".into(), kind)];
        if let Some(md) = md {
            if !md.is_dir() {
                meta.push(("Size".into(), bytes(md.len())));
            }
            if let Some(m) = file_ms(md.modified()) {
                meta.push(("Modified".into(), local_time(m, "%Y-%m-%d %H:%M")));
            }
            if let Some(c) = file_ms(md.created()) {
                meta.push(("Created".into(), local_time(c, "%Y-%m-%d %H:%M")));
            }
        }
        b.push(Block::Meta(meta));
        b
    }));
    let p1 = p.clone();
    it.actions.push(Action::new("Open", l("FolderOpen"), move |app| {
        crate::win::open(&p1);
        app.hide();
    }));
    let p2 = p.clone();
    it.actions.push(Action::new("Show in Explorer", l("Folder"), move |app| {
        crate::win::reveal(&p2);
        app.hide();
    }));
    let p3 = p.clone();
    it.actions.push(Action::new("Copy Path", l("Copy"), move |app| app.copy(&p3, "Copied to Clipboard")).key("ctrl+shift+c"));
    let p4 = p.clone();
    it.actions.push(Action::new("Copy File", l("Files"), move |app| {
        crate::win::write(&crate::win::ClipData::Files(vec![p4.clone()]), false);
        app.hud("File copied");
    }).key("ctrl+shift+."));
    let n = h.name.clone();
    it.actions.push(Action::new("Copy Name", l("Type"), move |app| app.copy(&n, "Copied to Clipboard")).key("ctrl+shift+n"));
    if !h.dir {
        let p5 = p.clone();
        let n5 = h.name.clone();
        it.actions.push(Action::new("Ask AI About This File", l("Sparkles"), move |app| {
            if let Some(txt) = preview_text(&p5) {
                super::run_command(app, "ai-chat", Opts { attach_text: Some(format!("File: {n5}\n\n{txt}")), ..Default::default() });
            } else if is_image(&p5) {
                super::run_command(app, "ai-chat", Opts { attach_image: Some(p5.clone()), ..Default::default() });
            } else {
                app.fail("Only text and image files can be sent to AI");
            }
        }).key("ctrl+j"));
    }
    let (p6, n6) = (p.clone(), h.name.clone());
    it.actions.push(Action::new("Move to Recycle Bin", l("Trash2"), move |app| {
        let p6 = p6.clone();
        app.confirm(&format!("Move “{n6}” to the Recycle Bin?"), "", "Move to Recycle Bin", true, move |app| {
            if crate::win::trash(&p6) {
                if let Ok(mut e) = app.st.files.entries.write() {
                    e.retain(|x| x.path != p6);
                }
                app.ok("Moved to Recycle Bin");
                app.refresh();
            } else {
                app.fail("Couldn't move it to the Recycle Bin");
            }
        });
    }).danger().key("ctrl+x"));
    it
}

pub fn view(query: &str) -> View {
    let mut v = View::list("files", "Search Files", t("FileSearch", Tint::Teal))
        .ph("Search files, or type a path like C:\\…")
        .query(query)
        .no_filter()
        .with_detail()
        .empty(t("FileSearch", Tint::Teal), "Search your files", "Desktop, Documents, Downloads, Pictures, Videos, Music and extra folders from Settings are indexed.")
        .loader(|app, q, _| {
            if q.trim().is_empty() {
                return vec![];
            }
            let hits = search(app, q, 60);
            let items: Vec<Item> = hits.iter().map(hit_item).collect();
            vec![section(format!("{} results", items.len()), items)]
        });
    v.debounce_ms = 120;
    v
}

pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("search-files", "Search Files", "File Search", t("FileSearch", Tint::Teal), &["find", "documents", "folder"], |app, o| {
        let q = o.query.unwrap_or_default();
        app.push(view(&q))
    }));
}
