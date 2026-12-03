//! Quicklinks, color picker history, browser bookmarks, generators and Flare's own commands.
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

fn default_quicklinks() -> Vec<Quicklink> {
    let q = |id: &str, name: &str, url: &str, icon: &str| Quicklink { id: id.into(), name: name.into(), url: url.into(), icon: icon.into() };
    vec![
        q("q-google", "Search Google", "https://www.google.com/search?q={query}", "Search"),
        q("q-youtube", "Search YouTube", "https://www.youtube.com/results?search_query={query}", "Play"),
        q("q-github", "Search GitHub", "https://github.com/search?q={query}", "GitBranch"),
        q("q-wiki", "Search Wikipedia", "https://en.wikipedia.org/w/index.php?search={query}", "BookOpen"),
        q("q-maps", "Search Google Maps", "https://www.google.com/maps/search/{query}", "Map"),
        q("q-translate", "Google Translate", "https://translate.google.com/?sl=auto&tl=en&text={query}", "Languages"),
        q("q-reddit", "Search Reddit", "https://www.reddit.com/search/?q={query}", "MessageCircle"),
        q("q-so", "Search Stack Overflow", "https://stackoverflow.com/search?q={query}", "Layers"),
        q("q-mdn", "Search MDN", "https://developer.mozilla.org/en-US/search?q={query}", "FileCode"),
        q("q-npm", "Search npm", "https://www.npmjs.com/search?q={query}", "Package"),
        q("q-amazon", "Search Amazon", "https://www.amazon.com/s?k={query}", "ShoppingCart"),
        q("q-gmail", "Open Gmail", "https://mail.google.com", "Mail"),
    ]
}

pub fn init(app: &mut Flare) {
    app.st.quicklinks = crate::store::load_or("quicklinks", default_quicklinks);
    app.st.colors = crate::store::load("colors");
}

/// New id like Flare 1's collections: first two letters of the collection + 8 random hex.
pub fn new_id(collection: &str) -> String {
    format!("{}-{}", &collection[..2.min(collection.len())], &crate::win::uuid().replace('-', "")[..8])
}

pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("search-quicklinks", "Search Quicklinks", "Quicklinks", t("Link", Tint::Blue), &[], |app, _| app.push(quicklinks_view())));
    v.push(cmd("create-quicklink", "Create Quicklink", "Quicklinks", t("Link2", Tint::Blue), &[], |app, _| app.push(quicklink_form(&Quicklink::default()))));
    v.push(cmd("pick-color", "Pick Color", "Color Picker", t("Pipette", Tint::Pink), &["eyedropper", "color", "hex"], |app, _| pick_color(app)));
    v.push(cmd("color-history", "Color History", "Color Picker", t("Palette", Tint::Pink), &[], |app, _| app.push(colors_view())));
    v.push(cmd("bookmarks", "Search Browser Bookmarks", "Browser", t("Bookmark", Tint::Blue), &["chrome", "edge", "brave", "favorites"], |app, _| app.push(bookmarks_view())));
    v.push(cmd("uuid", "Generate UUID", "Utilities", t("Fingerprint", Tint::Green), &["guid", "random id"], |app, _| app.copy(&crate::win::uuid(), "Copied new UUID")));
    v.push(cmd("password", "Generate Password", "Utilities", t("KeyRound", Tint::Green), &["random", "secure"], |app, _| {
        let chars: Vec<char> = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*-_=+".chars().collect();
        let mut buf = [0u8; 80];
        crate::win::random(&mut buf);
        let pw: String = buf.chunks(4).map(|c| chars[(u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize) % chars.len()]).collect();
        app.copy(&pw, "Copied a 20-character password");
    }));
    v.push(cmd("lorem", "Lorem Ipsum", "Utilities", t("Pilcrow", Tint::Green), &["placeholder text"], |app, _| {
        app.copy("Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat.", "Copied a paragraph of Lorem Ipsum")
    }));
    v.push(cmd("confetti", "Confetti", "Fun", t("PartyPopper", Tint::Pink), &["celebrate", "party"], |app, _| super::overlay::confetti(app)));
    v.push(cmd("reload-apps", "Reload Applications", "Flare", t("RefreshCw", Tint::Red), &[], |app, _| {
        super::apps::reindex(app);
        super::files::reindex(app);
        super::scripts::init(app);
        app.toast("Re-indexing applications…", crate::ui::ToastKind::Busy);
    }));
    v.push(cmd("quit", "Quit Flare", "Flare", t("Power", Tint::Red), &[], |app, _| app.quit = true));
}

// ------------------------------------------------------------------ quicklinks
pub fn open_quicklink(app: &mut Flare, q: &Quicklink, o: Opts) {
    let url = q.url.clone();
    let fill = move |app: &mut Flare, val: &str| {
        let web = url.starts_with("http:") || url.starts_with("https:");
        let target = url.replace("{query}", &if web { url_encode(val) } else { val.to_string() });
        if crate::win::open(&target) {
            app.hide();
        } else {
            app.fail("Couldn't open the link");
        }
    };
    if !q.url.contains("{query}") {
        return fill(app, "");
    }
    if let Some(v) = o.query.filter(|v| !v.trim().is_empty()) {
        return fill(app, &v);
    }
    let f = arguments_form(&q.name, t("Link", Tint::Blue), vec![("Query".into(), false)], "Open Quicklink", move |app, vals| fill(app, &vals[0]));
    app.push(f);
}

pub fn save_quicklinks(app: &mut Flare) {
    crate::store::save("quicklinks", &app.st.quicklinks);
}

fn quicklinks_view() -> View {
    View::list("quicklinks", "Search Quicklinks", t("Link", Tint::Blue))
        .loader(|app, _, _| {
            vec![section(
                "",
                app.st
                    .quicklinks
                    .iter()
                    .map(|q| {
                        let mut it = Item::new(&q.id, &q.name).sub(&q.url).icon(Icon::from_spec(&q.icon, Icon::Plain(l("Link"))));
                        let q1 = q.clone();
                        it.actions.push(Action::new("Open Quicklink", l("Globe"), move |app| open_quicklink(app, &q1, Opts::default())));
                        let q2 = q.clone();
                        it.actions.push(Action::new("Edit Quicklink", l("Pencil"), move |app| app.push(quicklink_form(&q2))).key("ctrl+e"));
                        let u = q.url.clone();
                        it.actions.push(Action::new("Copy Link", l("Copy"), move |app| app.copy(&u, "Copied to Clipboard")).key("ctrl+shift+c"));
                        let (id, name) = (q.id.clone(), q.name.clone());
                        it.actions.push(Action::new("Delete Quicklink", l("Trash2"), move |app| {
                            let id = id.clone();
                            app.confirm(&format!("Delete “{name}”?"), "", "Delete", true, move |app| {
                                app.st.quicklinks.retain(|q| q.id != id);
                                save_quicklinks(app);
                                app.refresh();
                            });
                        }).danger().key("ctrl+x"));
                        it
                    })
                    .collect(),
            )]
        })
        .extra(|_| vec![Action::new("Create Quicklink", l("Plus"), |app| app.push(quicklink_form(&Quicklink::default()))).key("ctrl+n")])
}

fn quicklink_form(q: &Quicklink) -> View {
    let id = q.id.clone();
    let v = View::form(
        if q.id.is_empty() { "Create Quicklink" } else { "Edit Quicklink" },
        t("Link", Tint::Blue),
        vec![
            field("name", "Name", FieldKind::Text).ph("Search Docs"),
            field("url", "Link", FieldKind::Text).ph("https://example.com/search?q={query}").info("Use {query} where the search text goes. Folders and files (C:\\…) work too."),
            field("icon", "Icon", FieldKind::Text).ph("Emoji or Lucide icon name, e.g. 🔎 or Globe"),
        ],
        vec![Action::new("Save Quicklink", l("Check"), move |app| {
            let v = form_values(app);
            let (name, url, icon) = (v.get("name").cloned().unwrap_or_default(), v.get("url").cloned().unwrap_or_default(), v.get("icon").cloned().unwrap_or_default());
            if name.trim().is_empty() || url.trim().is_empty() {
                app.fail("Name and link are required");
                return;
            }
            let q = Quicklink { id: if id.is_empty() { new_id("quicklinks") } else { id.clone() }, name, url, icon };
            match app.st.quicklinks.iter_mut().find(|x| x.id == q.id) {
                Some(x) => *x = q,
                None => app.st.quicklinks.insert(0, q),
            }
            save_quicklinks(app);
            app.ok("Quicklink saved");
            app.pop();
        })],
    );
    prefill(v, &[("name", q.name.clone()), ("url", q.url.clone()), ("icon", q.icon.clone())])
}

// ------------------------------------------------------------------ colors
pub fn pick_color(app: &mut Flare) {
    app.hide_now();
    super::overlay::start_picker(app);
}

/// Called by the picker with the chosen color.
pub fn color_picked(app: &mut Flare, rgb: [u8; 3]) {
    let hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
    crate::win::write_text(&hex.to_uppercase());
    app.st.colors.retain(|c| c.hex != hex);
    app.st.colors.insert(0, ColorEntry { id: new_id("colors"), hex: hex.clone(), time: crate::store::now_ms() });
    app.st.colors.truncate(200);
    crate::store::save("colors", &app.st.colors);
    app.overlay.hud(&format!("Copied {}", hex.to_uppercase()));
}

fn hsl(r: u8, g: u8, b: u8) -> (i32, i32, i32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let (mut h, mut s) = (0.0, 0.0);
    if max != min {
        let d = max - min;
        s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
        h = if max == r { (g - b) / d + if g < b { 6.0 } else { 0.0 } } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
        h /= 6.0;
    }
    ((h * 360.0).round() as i32, (s * 100.0).round() as i32, (l * 100.0).round() as i32)
}

fn colors_view() -> View {
    View::list("colors", "Color History", t("Palette", Tint::Pink))
        .with_detail()
        .empty(t("Pipette", Tint::Pink), "No colors yet", "Run “Pick Color” to grab a color from your screen.")
        .loader(|app, _, _| {
            vec![section(
                "",
                app.st
                    .colors
                    .iter()
                    .map(|c| {
                        let col = crate::ui::theme::parse_color(&c.hex).unwrap_or_default();
                        let (r, g, b) = (col.r(), col.g(), col.b());
                        let (h, s, li) = hsl(r, g, b);
                        let formats = vec![
                            ("HEX".to_string(), c.hex.to_uppercase()),
                            ("RGB".into(), format!("rgb({r}, {g}, {b})")),
                            ("HSL".into(), format!("hsl({h}, {s}%, {li}%)")),
                            ("Swift".into(), format!("Color(red: {:.3}, green: {:.3}, blue: {:.3})", r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)),
                        ];
                        let mut it = Item::new(&c.id, c.hex.to_uppercase()).sub(time_ago(c.time)).icon(Icon::Swatch(col));
                        let f2 = formats.clone();
                        it.detail = Some(Rc::new(move |_| vec![Block::Color(col, true), Block::Meta(f2.clone())]));
                        for (n, v) in formats {
                            it.actions.push(Action::new(format!("Copy {n}"), l("Copy"), move |app| app.copy(&v, "Copied to Clipboard")));
                        }
                        it.actions.push(Action::new("Pick Another Color", l("Pipette"), |app| pick_color(app)).key("ctrl+p"));
                        let id = c.id.clone();
                        it.actions.push(Action::new("Delete Color", l("Trash2"), move |app| {
                            app.st.colors.retain(|c| c.id != id);
                            crate::store::save("colors", &app.st.colors);
                            app.refresh();
                        }).danger().key("ctrl+x"));
                        it
                    })
                    .collect(),
            )]
        })
}

// ------------------------------------------------------------------ bookmarks (Chromium browsers)
pub struct Bookmark {
    pub title: String,
    pub url: String,
    pub folder: String,
    pub browser: String,
}

pub fn bookmarks() -> Vec<Bookmark> {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let roaming = std::env::var("APPDATA").unwrap_or_default();
    let browsers = [
        ("Chrome", format!(r"{local}\Google\Chrome\User Data")),
        ("Edge", format!(r"{local}\Microsoft\Edge\User Data")),
        ("Brave", format!(r"{local}\BraveSoftware\Brave-Browser\User Data")),
        ("Vivaldi", format!(r"{local}\Vivaldi\User Data")),
        ("Opera", format!(r"{roaming}\Opera Software\Opera Stable")),
        ("Arc", format!(r"{local}\Packages\TheBrowserCompany.Arc_ttt1ap7aakyb4\LocalCache\Local\Arc\User Data")),
    ];
    let mut out = vec![];
    for (browser, base) in browsers {
        let base = std::path::PathBuf::from(base);
        if !base.exists() {
            continue;
        }
        let mut profiles: Vec<std::path::PathBuf> = std::fs::read_dir(&base)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| {
                        let n = e.file_name().to_string_lossy().to_string();
                        n == "Default" || (n.starts_with("Profile ") && n[8..].chars().all(|c| c.is_ascii_digit()))
                    })
                    .map(|e| e.path())
                    .collect()
            })
            .unwrap_or_default();
        profiles.push(base.clone());
        for p in profiles {
            let Ok(txt) = std::fs::read_to_string(p.join("Bookmarks")) else { continue };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else { continue };
            fn walk(n: &serde_json::Value, folder: &str, browser: &str, out: &mut Vec<Bookmark>) {
                if n["type"] == "url" {
                    out.push(Bookmark { title: n["name"].as_str().unwrap_or("").into(), url: n["url"].as_str().unwrap_or("").into(), folder: folder.into(), browser: browser.into() });
                }
                let f = if n["type"] == "folder" { n["name"].as_str().unwrap_or(folder) } else { folder };
                if let Some(ch) = n["children"].as_array() {
                    for c in ch {
                        walk(c, f, browser, out);
                    }
                }
            }
            if let Some(roots) = v["roots"].as_object() {
                for r in roots.values() {
                    walk(r, "", browser, &mut out);
                }
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|b| seen.insert(b.url.clone()));
    out
}

fn bookmarks_view() -> View {
    View::list("bookmarks", "Browser Bookmarks", t("Bookmark", Tint::Blue))
        .empty(t("Bookmark", Tint::Blue), "No bookmarks found", "Chrome, Edge, Brave, Vivaldi, Opera and Arc bookmarks are supported.")
        .loader(|_, _, _| {
            vec![section(
                "",
                bookmarks()
                    .into_iter()
                    .map(|b| {
                        let host = b.url.split("://").nth(1).unwrap_or("").split('/').next().unwrap_or("").trim_start_matches("www.").to_string();
                        let mut it = Item::new(&b.url, if b.title.is_empty() { &b.url } else { &b.title }).sub(host).icon(Icon::Plain(l("Globe")));
                        it.keywords = vec![b.url.clone(), b.folder.clone()];
                        if !b.folder.is_empty() {
                            it.acc.push(Acc::Text(b.folder.clone()));
                        }
                        it.acc.push(Acc::Tag(b.browser.clone()));
                        let u = b.url.clone();
                        it.actions.push(Action::new("Open in Browser", l("Globe"), move |app| {
                            crate::win::open(&u);
                            app.hide();
                        }));
                        let u2 = b.url.clone();
                        it.actions.push(Action::new("Copy URL", l("Copy"), move |app| app.copy(&u2, "Copied to Clipboard")).key("ctrl+shift+c"));
                        it
                    })
                    .collect(),
            )]
        })
}
