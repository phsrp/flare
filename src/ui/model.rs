//! What views are made of: items with actions, sections, forms, detail pages and custom views.
use super::Flare;
use super::theme::Tint;
use egui::Color32;
use std::rc::Rc;

pub type Run = Rc<dyn Fn(&mut Flare)>;

#[derive(Clone)]
pub struct Action {
    pub title: String,
    pub icon: &'static str,
    pub shortcut: Option<String>,
    pub destructive: bool,
    pub section: Option<&'static str>,
    pub run: Run,
}
impl Action {
    pub fn new(title: impl Into<String>, icon: &'static str, run: impl Fn(&mut Flare) + 'static) -> Action {
        Action { title: title.into(), icon, shortcut: None, destructive: false, section: None, run: Rc::new(run) }
    }
    pub fn key(mut self, k: &str) -> Action {
        self.shortcut = Some(k.into());
        self
    }
    pub fn danger(mut self) -> Action {
        self.destructive = true;
        self
    }
    pub fn section(mut self, s: &'static str) -> Action {
        self.section = Some(s);
        self
    }
}

#[derive(Clone, Default)]
pub enum Icon {
    #[default]
    None,
    /// Phosphor glyph on a colored tile.
    Tile(&'static str, Tint),
    /// Plain Phosphor glyph.
    Plain(&'static str),
    Emoji(String),
    Swatch(Color32),
    /// Shell icon of a file/app (loaded in the background).
    File(String),
    /// Any image file shown as an icon.
    Image(String),
}
impl Icon {
    /// Flare 1 icon specs: a Lucide name, an emoji, or a path/data URL.
    pub fn from_spec(s: &str, fallback: Icon) -> Icon {
        let s = s.trim();
        if s.is_empty() {
            return fallback;
        }
        if s.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && s.chars().all(|c| c.is_ascii_alphanumeric()) {
            return match fallback {
                Icon::Tile(_, t) => Icon::Tile(crate::ui::icons::lucide(s), t),
                _ => Icon::Plain(crate::ui::icons::lucide(s)),
            };
        }
        if s.contains(":\\") || s.starts_with("\\\\") {
            return Icon::Image(s.to_string());
        }
        Icon::Emoji(s.to_string())
    }
}

#[derive(Clone)]
pub enum Acc {
    Text(String),
    Tag(String),
    Icon(&'static str),
}

#[derive(Clone)]
pub enum Block {
    Text(String),
    Image(String),
    Color(Color32, bool),
    Markdown(String),
    BigIcon(Icon),
    Meta(Vec<(String, String)>),
}

pub type DetailFn = Rc<dyn Fn(&mut Flare) -> Vec<Block>>;

#[derive(Clone, Default)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub icon: Icon,
    pub keywords: Vec<String>,
    pub alias: Option<String>,
    pub acc: Vec<Acc>,
    pub actions: Vec<Action>,
    pub detail: Option<DetailFn>,
    /// Calculator card: (question, answer, label)
    pub calc: Option<(String, String, String)>,
    /// Can be dragged to reorder (root favorites).
    pub drag: bool,
    /// Big text shown in a grid cell (emoji).
    pub cell: Option<String>,
}
impl Item {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Item {
        Item { id: id.into(), title: title.into(), ..Default::default() }
    }
    pub fn sub(mut self, s: impl Into<String>) -> Item {
        self.subtitle = s.into();
        self
    }
    pub fn icon(mut self, i: Icon) -> Item {
        self.icon = i;
        self
    }
    pub fn kw(mut self, k: impl Into<String>) -> Item {
        self.keywords.push(k.into());
        self
    }
    pub fn acc(mut self, a: Acc) -> Item {
        self.acc.push(a);
        self
    }
    pub fn act(mut self, a: Action) -> Item {
        self.actions.push(a);
        self
    }
    pub fn detail(mut self, f: impl Fn(&mut Flare) -> Vec<Block> + 'static) -> Item {
        self.detail = Some(Rc::new(f));
        self
    }
}

#[derive(Clone, Default)]
pub struct Section {
    pub title: String,
    pub items: Vec<Item>,
}
pub fn section(title: impl Into<String>, items: Vec<Item>) -> Section {
    Section { title: title.into(), items }
}

pub type Loader = Rc<dyn Fn(&mut Flare, &str, &str) -> Vec<Section>>;

#[derive(Clone)]
pub struct Dropdown {
    pub value: String,
    pub options: Vec<(String, String)>,
}

// ------------------------------------------------------------------ forms
#[derive(Clone)]
pub enum FieldKind {
    Text,
    Password,
    TextArea(usize),
    Dropdown(Vec<(String, String)>),
    Check(String),
    Hotkey,
    Description,
    Separator,
}
#[derive(Clone)]
pub struct Field {
    pub id: String,
    pub title: String,
    pub kind: FieldKind,
    pub placeholder: String,
    pub info: String,
}
pub fn field(id: &str, title: &str, kind: FieldKind) -> Field {
    Field { id: id.into(), title: title.into(), kind, placeholder: String::new(), info: String::new() }
}
impl Field {
    pub fn ph(mut self, p: &str) -> Field {
        self.placeholder = p.into();
        self
    }
    pub fn info(mut self, i: &str) -> Field {
        self.info = i.into();
        self
    }
}

#[derive(Default)]
pub struct Form {
    pub fields: Vec<Field>,
    pub values: std::collections::HashMap<String, String>,
    pub actions: Vec<Action>,
    pub enter_submits: bool,
    pub focused_once: bool,
    pub recording: Option<String>,
}
impl Form {
    pub fn get(&self, id: &str) -> String {
        self.values.get(id).cloned().unwrap_or_default()
    }
    pub fn checked(&self, id: &str) -> bool {
        self.values.get(id).is_some_and(|v| v == "true")
    }
}

// ------------------------------------------------------------------ detail (markdown) pages
#[derive(Default)]
pub struct Detail {
    pub markdown: String,
    pub metadata: Vec<(String, String)>,
    pub actions: Vec<Action>,
    pub scroll_to_end: bool,
}

pub trait Custom {
    fn ui(&mut self, app: &mut Flare, ui: &mut egui::Ui, query: &mut String);
    fn actions(&mut self, _app: &mut Flare) -> Vec<Action> {
        vec![]
    }
    /// Return true if the key was handled.
    fn key(&mut self, _app: &mut Flare, _combo: &str, _query: &mut String) -> bool {
        false
    }
    fn wants_search(&self) -> bool {
        true
    }
    fn tick(&mut self, _app: &mut Flare) {}
    /// True while the view records a shortcut itself (the launcher's own keys stay out of the way).
    fn captures_keys(&self) -> bool {
        false
    }
    /// Called each frame with the search bar dropdown's current value.
    fn accessory(&mut self, _app: &mut Flare, _value: &str) {}
    fn as_any(&mut self) -> &mut dyn std::any::Any;
}

pub enum Body {
    List,
    Grid(usize),
    Form(Form),
    Detail(Detail),
    Custom(Box<dyn Custom>),
}

pub struct View {
    pub uid: u64,
    pub id: String,
    pub title: String,
    pub icon: Icon,
    pub placeholder: String,
    pub query: String,
    pub selected: usize,
    pub body: Body,
    pub load: Option<Loader>,
    pub sections: Vec<Section>,
    pub filter: bool,
    pub side_detail: bool,
    pub accessory: Option<Dropdown>,
    pub empty: (Icon, String, String),
    pub extra: Option<Rc<dyn Fn(&mut Flare) -> Vec<Action>>>,
    pub dirty: bool,
    pub keep_selection: bool,
    pub on_reorder: Option<Rc<dyn Fn(&mut Flare, &str, &str)>>,
    pub on_key: Option<Rc<dyn Fn(&mut Flare, &str, &str) -> bool>>,
    pub backspace_pops: bool,
    pub escape_clears: bool,
    pub debounce_ms: u64,
    pub changed_at: Option<std::time::Instant>,
    pub scroll_to_selected: bool,
    pub detail_cache: Option<(String, Vec<Block>)>,
    pub loaded_query: Option<(String, String)>,
}

impl View {
    pub fn list(id: &str, title: &str, icon: Icon) -> View {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        View {
            uid: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            id: id.into(),
            title: title.into(),
            icon,
            placeholder: "Search…".into(),
            query: String::new(),
            selected: 0,
            body: Body::List,
            load: None,
            sections: vec![],
            filter: true,
            side_detail: false,
            accessory: None,
            empty: (Icon::Tile(crate::ui::icons::MAGNIFYING_GLASS, Tint::Gray), String::new(), String::new()),
            extra: None,
            dirty: true,
            keep_selection: false,
            on_reorder: None,
            on_key: None,
            backspace_pops: true,
            escape_clears: true,
            debounce_ms: 0,
            changed_at: None,
            scroll_to_selected: true,
            detail_cache: None,
            loaded_query: None,
        }
    }
    pub fn form(title: &str, icon: Icon, fields: Vec<Field>, actions: Vec<Action>) -> View {
        let mut v = View::list("form", title, icon);
        let mut f = Form { fields, actions, ..Default::default() };
        f.enter_submits = true;
        v.body = Body::Form(f);
        v.placeholder = String::new();
        v
    }
    pub fn detail(id: &str, title: &str, icon: Icon, markdown: String) -> View {
        let mut v = View::list(id, title, icon);
        v.body = Body::Detail(Detail { markdown, ..Default::default() });
        v.placeholder = String::new();
        v
    }
    pub fn custom(id: &str, title: &str, icon: Icon, c: Box<dyn Custom>) -> View {
        let mut v = View::list(id, title, icon);
        v.body = Body::Custom(c);
        v
    }
    pub fn loader(mut self, f: impl Fn(&mut Flare, &str, &str) -> Vec<Section> + 'static) -> View {
        self.load = Some(Rc::new(f));
        self
    }
    pub fn ph(mut self, p: &str) -> View {
        self.placeholder = p.into();
        self
    }
    pub fn query(mut self, q: &str) -> View {
        self.query = q.into();
        self
    }
    pub fn no_filter(mut self) -> View {
        self.filter = false;
        self
    }
    pub fn with_detail(mut self) -> View {
        self.side_detail = true;
        self
    }
    pub fn empty(mut self, icon: Icon, title: &str, desc: &str) -> View {
        self.empty = (icon, title.into(), desc.into());
        self
    }
    pub fn dropdown(mut self, value: &str, options: Vec<(&str, &str)>) -> View {
        self.accessory = Some(Dropdown { value: value.into(), options: options.into_iter().map(|(a, b)| (a.into(), b.into())).collect() });
        self
    }
    pub fn extra(mut self, f: impl Fn(&mut Flare) -> Vec<Action> + 'static) -> View {
        self.extra = Some(Rc::new(f));
        self
    }
    pub fn grid(mut self, cols: usize) -> View {
        self.body = Body::Grid(cols);
        self
    }
    pub fn is_list(&self) -> bool {
        matches!(self.body, Body::List | Body::Grid(_))
    }
    pub fn flat(&self) -> impl Iterator<Item = &Item> {
        self.sections.iter().flat_map(|s| s.items.iter())
    }
    pub fn flat_len(&self) -> usize {
        self.sections.iter().map(|s| s.items.len()).sum()
    }
    pub fn current(&self) -> Option<&Item> {
        self.flat().nth(self.selected)
    }
    pub fn form_mut(&mut self) -> Option<&mut Form> {
        match &mut self.body {
            Body::Form(f) => Some(f),
            _ => None,
        }
    }
}

// ------------------------------------------------------------------ matching (same scores as Flare 1)
fn is_sep(c: char) -> bool {
    c.is_whitespace() || matches!(c, '-' | '_' | '.' | '/' | '(')
}

pub fn score(q: &str, text: &str) -> f32 {
    if q.is_empty() {
        return 1.0;
    }
    if text.is_empty() {
        return -1.0;
    }
    let t = text.to_lowercase();
    if let Some(idx) = t.find(q) {
        let ci = t[..idx].chars().count();
        if idx == 0 {
            return 100.0 - (t.chars().count().min(50) as f32) * 0.2;
        }
        let prev = t[..idx].chars().last().unwrap_or(' ');
        return if is_sep(prev) { 80.0 - ci as f32 * 0.1 } else { 55.0 - ci as f32 * 0.1 };
    }
    let tc: Vec<char> = t.chars().collect();
    let (mut ti, mut s, mut run) = (0usize, 0f32, 0f32);
    for ch in q.chars() {
        if ch == ' ' {
            continue;
        }
        let Some(f) = tc[ti.min(tc.len())..].iter().position(|c| *c == ch).map(|p| p + ti) else { return -1.0 };
        let word_start = f == 0 || is_sep(tc[f - 1]);
        run = if f == ti { run + 1.0 } else { 0.0 };
        s += if word_start { 4.0 } else { 1.0 } + run;
        ti = f + 1;
    }
    (10.0 + s).min(45.0)
}

pub fn match_item(q: &str, it: &Item) -> f32 {
    if q.is_empty() {
        return 1.0;
    }
    let q = q.trim().to_lowercase();
    let mut best = score(&q, &it.title);
    for k in &it.keywords {
        best = best.max(score(&q, k) - 5.0);
    }
    if !it.subtitle.is_empty() {
        best = best.max(score(&q, &it.subtitle) - 25.0);
    }
    if let Some(a) = &it.alias {
        let a = a.to_lowercase();
        if a == q {
            best = 200.0;
        } else if a.starts_with(&q) {
            best = best.max(120.0);
        }
    }
    best
}

pub fn filter_sections(sections: Vec<Section>, q: &str) -> Vec<Section> {
    sections
        .into_iter()
        .map(|s| {
            let mut scored: Vec<(f32, Item)> = s.items.into_iter().map(|it| (match_item(q, &it), it)).filter(|(sc, _)| *sc > 0.0).collect();
            scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            Section { title: s.title, items: scored.into_iter().map(|x| x.1).collect() }
        })
        .collect()
}
