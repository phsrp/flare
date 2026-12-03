//! Snippets: saved text you paste from Flare or expand anywhere by typing a keyword.
use super::*;
use crate::win;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Snippet {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub text: String,
}

fn defaults() -> Vec<Snippet> {
    let s = |id: &str, name: &str, kw: &str, text: &str| Snippet { id: id.into(), name: name.into(), keyword: kw.into(), text: text.into() };
    vec![s("s-email", "Email signature", ";sig", "Best regards,\n{cursor}"), s("s-date", "Today's date", ";date", "{date}"), s("s-shrug", "Shrug", ";shrug", "¯\\_(ツ)_/¯")]
}

pub fn init(app: &mut Flare) {
    app.st.snippets = crate::store::load_or("snippets", defaults);
    sync_keys(app);
}

/// Tell the keyboard hook which keywords to watch for.
fn sync_keys(app: &Flare) {
    let keys = app.st.snippets.iter().filter(|s| s.keyword.chars().count() >= 2).map(|s| (s.keyword.clone(), s.id.clone())).collect();
    if let Ok(mut k) = crate::service::SNIPPET_KEYS.write() {
        *k = keys;
    }
}

pub fn save_all(app: &mut Flare) {
    crate::store::save("snippets", &app.st.snippets);
    sync_keys(app);
}

pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("search-snippets", "Search Snippets", "Snippets", t("FileText", Tint::Yellow), &["text expansion", "template"], |app, _| app.push(view())));
    v.push(cmd("create-snippet", "Create Snippet", "Snippets", t("FilePlus", Tint::Yellow), &[], |app, _| {
        let f = form(app, &Snippet::default());
        app.push(f)
    }));
}

/// Fill in placeholders. Returns the text and how many characters come after {cursor}.
pub fn render(text: &str) -> (String, usize) {
    let mut out = text.to_string();
    if out.contains("{clipboard}") {
        out = out.replace("{clipboard}", &win::read_text().unwrap_or_default());
    }
    let now = crate::store::now_ms();
    out = out
        .replace("{date}", &locale_now("date"))
        .replace("{time}", &locale_now("time"))
        .replace("{datetime}", &format!("{} {}", locale_now("date"), locale_now("time")))
        .replace("{day}", &locale_now("day"))
        .replace("{iso}", &{
            // UTC ISO 8601
            let secs = now / 1000;
            let (d, s) = (secs.div_euclid(86400), secs.rem_euclid(86400));
            let (y, m, dd) = civil(d);
            format!("{y:04}-{m:02}-{dd:02}T{:02}:{:02}:{:02}.{:03}Z", s / 3600, s / 60 % 60, s % 60, now % 1000)
        });
    while out.contains("{uuid}") {
        out = out.replacen("{uuid}", &win::uuid(), 1);
    }
    // {random:a-b}
    while let Some(st) = out.find("{random:") {
        let Some(end) = out[st..].find('}') else { break };
        let inner = &out[st + 8..st + end];
        let rep = inner.split_once('-').and_then(|(a, b)| Some((a.trim().parse::<i64>().ok()?, b.trim().parse::<i64>().ok()?))).map(|(a, b)| {
            let mut buf = [0u8; 8];
            win::random(&mut buf);
            let span = (b - a + 1).max(1) as u64;
            (a + (u64::from_le_bytes(buf) % span) as i64).to_string()
        });
        match rep {
            Some(r) => out.replace_range(st..st + end + 1, &r),
            None => break,
        }
    }
    let mut back = 0;
    if let Some(i) = out.find("{cursor}") {
        out = out.replacen("{cursor}", "", 1);
        back = out[i..].encode_utf16().count();
    }
    (out, back)
}

/// Days since 1970-01-01 to (year, month, day).
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Paste text into the app in front, then move the cursor back to {cursor}. `erase` = keyword length to delete first.
fn type_out(raw: &str, erase: usize) {
    let (text, back) = render(raw);
    std::thread::spawn(move || {
        if erase > 0 {
            win::release_modifiers();
            win::backspace(erase);
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        let prev = win::snapshot();
        if !win::write(&win::ClipData::Text(text), true) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
        win::paste();
        std::thread::sleep(std::time::Duration::from_millis(80));
        for _ in 0..back {
            win::tap(0x25);
        }
        std::thread::sleep(std::time::Duration::from_millis(320));
        if !prev.is_empty() {
            win::restore(&prev);
        }
    });
}

/// A keyword was typed somewhere (from the keyboard hook).
pub fn expand(app: &mut Flare, id: &str, len: usize) {
    if !app.s.snippet_expansion {
        return;
    }
    if let Some(s) = app.st.snippets.iter().find(|s| s.id == id) {
        type_out(&s.text, len);
    }
}

fn paste(app: &mut Flare, text: &str) {
    app.return_to_previous();
    type_out(text, 0);
}

fn item(s: &Snippet) -> Item {
    let mut it = Item::new(&s.id, &s.name).sub(s.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect::<String>()).icon(Icon::Plain(l("FileText")));
    it.keywords = vec![s.keyword.clone(), s.text.clone()];
    if !s.keyword.is_empty() {
        it.acc.push(Acc::Tag(s.keyword.clone()));
    }
    let s2 = s.clone();
    it.detail = Some(Rc::new(move |_| vec![Block::Text(s2.text.clone()), Block::Meta(vec![("Name".into(), s2.name.clone()), ("Keyword".into(), s2.keyword.clone())])]));
    let t1 = s.text.clone();
    it.actions.push(Action::new("Paste Snippet", l("ClipboardPaste"), move |app| paste(app, &t1)));
    let t2 = s.text.clone();
    it.actions.push(Action::new("Copy Snippet", l("Copy"), move |app| {
        let (txt, _) = render(&t2);
        app.copy(&txt, "Copied to Clipboard")
    }));
    let s3 = s.clone();
    it.actions.push(Action::new("Edit Snippet", l("Pencil"), move |app| {
        let f = form(app, &s3);
        app.push(f)
    }).key("ctrl+e"));
    let s4 = s.clone();
    it.actions.push(Action::new("Duplicate Snippet", l("Copy"), move |app| {
        let f = form(app, &Snippet { id: String::new(), name: format!("{} copy", s4.name), keyword: String::new(), text: s4.text.clone() });
        app.push(f)
    }).key("ctrl+d"));
    let (id, name) = (s.id.clone(), s.name.clone());
    it.actions.push(Action::new("Delete Snippet", l("Trash2"), move |app| {
        let id = id.clone();
        app.confirm(&format!("Delete “{name}”?"), "", "Delete", true, move |app| {
            app.st.snippets.retain(|s| s.id != id);
            save_all(app);
            app.refresh();
        });
    }).danger().key("ctrl+x"));
    it
}

fn view() -> View {
    View::list("snippets", "Search Snippets", t("FileText", Tint::Yellow))
        .ph("Search snippets…")
        .with_detail()
        .empty(t("FileText", Tint::Yellow), "No snippets", "Press Ctrl+N to create one.")
        .loader(|app, _, _| vec![section("", app.st.snippets.iter().map(item).collect())])
        .extra(|_| {
            vec![Action::new("Create Snippet", l("Plus"), |app| {
                let f = form(app, &Snippet::default());
                app.push(f)
            }).key("ctrl+n")]
        })
}

pub fn form(_app: &Flare, s: &Snippet) -> View {
    let id = s.id.clone();
    let v = View::form(
        if s.id.is_empty() { "Create Snippet" } else { "Edit Snippet" },
        t("FileText", Tint::Yellow),
        vec![
            field("name", "Name", FieldKind::Text).ph("Email signature"),
            field("text", "Snippet", FieldKind::TextArea(8)).info("Placeholders: {clipboard} {date} {time} {datetime} {day} {iso} {uuid} {random:1-100} {cursor}"),
            field("keyword", "Keyword", FieldKind::Text).ph(";sig").info("Type this keyword anywhere to expand the snippet."),
        ],
        vec![Action::new("Save Snippet", l("Check"), move |app| {
            let v = form_values(app);
            let name = v.get("name").cloned().unwrap_or_default();
            let text = v.get("text").cloned().unwrap_or_default();
            let keyword = v.get("keyword").cloned().unwrap_or_default().trim().to_string();
            if name.trim().is_empty() || text.is_empty() {
                app.fail("Name and snippet are required");
                return;
            }
            if !keyword.is_empty() && keyword.chars().count() < 2 {
                app.fail("Keywords need at least 2 characters");
                return;
            }
            let s = Snippet { id: if id.is_empty() { format!("s-{}", &win::uuid()[..8]) } else { id.clone() }, name, text, keyword };
            match app.st.snippets.iter_mut().find(|x| x.id == s.id) {
                Some(x) => *x = s,
                None => app.st.snippets.push(s),
            }
            save_all(app);
            app.ok("Snippet saved");
            app.pop();
        })],
    );
    let mut v = prefill(v, &[("name", s.name.clone()), ("text", s.text.clone()), ("keyword", s.keyword.clone())]);
    if let Some(f) = v.form_mut() {
        f.enter_submits = false; // Enter makes new lines in the snippet
    }
    v
}
