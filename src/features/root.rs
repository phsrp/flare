//! Root search: favorites, suggestions, all commands and apps, calculator, URL, fallbacks.
use super::*;
use crate::store::now_ms;

fn frecency(app: &Flare, id: &str) -> f32 {
    let Some(u) = app.usage.get(id) else { return 0.0 };
    let age_h = (now_ms() - u.last) as f32 / 3_600_000.0;
    let recency = if age_h < 1.0 {
        12.0
    } else if age_h < 24.0 {
        8.0
    } else if age_h < 168.0 {
        4.0
    } else {
        1.0
    };
    ((u.count as f32 + 1.0).log2() * 5.0).min(25.0) + recency
}

fn save_favorites(app: &mut Flare, favs: Vec<String>, focus: &str) {
    app.set(|s| s.favorites = favs);
    let focus = focus.to_string();
    app.later(move |app| {
        app.refresh();
        if let Some(v) = app.stack.last_mut() {
            v.keep_selection = false;
            v.dirty = true;
        }
        // Select the moved item once the list is rebuilt.
        app.later(move |app| {
            if let Some(v) = app.stack.last_mut() {
                let pos = v.flat().position(|x| x.id == focus);
                    if let Some(i) = pos {
                        v.selected = i;
                }
            }
        });
    });
}

fn move_favorite(app: &mut Flare, id: &str, delta: i32) {
    let mut favs = app.s.favorites.clone();
    let Some(i) = favs.iter().position(|x| x == id) else { return };
    let j = i as i32 + delta;
    if j < 0 || j >= favs.len() as i32 {
        return;
    }
    favs.swap(i, j as usize);
    save_favorites(app, favs, id);
}

pub fn reorder_favorites(app: &mut Flare, from: &str, to: &str) {
    let old = app.s.favorites.clone();
    let (Some(old_at), Some(new_at)) = (old.iter().position(|x| x == from), old.iter().position(|x| x == to)) else { return };
    let mut favs: Vec<String> = old.iter().filter(|x| *x != from).cloned().collect();
    let at = favs.iter().position(|x| x == to).unwrap_or(0);
    favs.insert(if old_at < new_at { at + 1 } else { at }, from.to_string());
    save_favorites(app, favs, from);
}

fn common_actions(app: &Flare, id: &str, title: &str) -> Vec<Action> {
    let fav = app.s.favorites.iter().any(|x| x == id);
    let mut v = vec![];
    let id1 = id.to_string();
    v.push(
        Action::new(if fav { "Remove from Favorites" } else { "Add to Favorites" }, l(if fav { "StarOff" } else { "Star" }), move |app| {
            let mut favs = app.s.favorites.clone();
            if fav {
                favs.retain(|x| *x != id1);
            } else {
                favs.push(id1.clone());
            }
            app.set(|s| s.favorites = favs);
            app.ok(if fav { "Removed from favorites" } else { "Added to favorites" });
            app.refresh();
        })
        .key("ctrl+shift+f")
        .section("Root"),
    );
    if fav {
        let a = id.to_string();
        let b = id.to_string();
        v.push(Action::new("Move Up in Favorites", l("ArrowUp"), move |app| move_favorite(app, &a, -1)).key("ctrl+alt+arrowup").section("Root"));
        v.push(Action::new("Move Down in Favorites", l("ArrowDown"), move |app| move_favorite(app, &b, 1)).key("ctrl+alt+arrowdown").section("Root"));
    }
    let (a, at) = (id.to_string(), title.to_string());
    v.push(Action::new("Set Alias", l("Type"), move |app| {
        let f = alias_form(app, &a, &at);
        app.push(f)
    }).section("Root"));
    let (h, ht) = (id.to_string(), title.to_string());
    v.push(Action::new("Set Hotkey", l("Keyboard"), move |app| {
        let f = hotkey_form(app, &h, &ht);
        app.push(f)
    }).section("Root"));
    let r = id.to_string();
    v.push(Action::new("Reset Ranking", l("RotateCcw"), move |app| {
        app.usage.remove(&r);
        crate::store::save("usage", &app.usage);
        app.ok("Ranking reset");
        app.refresh();
    }).section("Root"));
    let (d, dt) = (id.to_string(), title.to_string());
    v.push(
        Action::new("Disable Command", l("EyeOff"), move |app| {
            let d = d.clone();
            app.confirm(&format!("Disable “{dt}”?"), "You can turn it back on in Settings → Extensions.", "Disable", true, move |app| {
                let d = d.clone();
                app.set(|s| s.disabled.push(d));
                app.refresh();
            });
        })
        .danger()
        .section("Root"),
    );
    v
}

fn alias_form(app: &Flare, id: &str, title: &str) -> View {
    let id2 = id.to_string();
    let v = View::form(
        &format!("Set Alias — {title}"),
        t("Type", Tint::Gray),
        vec![field("alias", "Alias", FieldKind::Text).ph("e.g. ch").info("Type the alias in root search to jump straight to this command.")],
        vec![Action::new("Save Alias", l("Check"), move |app| {
            let a = form_values(app).get("alias").cloned().unwrap_or_default().trim().to_string();
            let id = id2.clone();
            app.set(|s| {
                if a.is_empty() {
                    s.aliases.remove(&id);
                } else {
                    s.aliases.insert(id, a);
                }
            });
            app.ok("Alias saved");
            app.pop();
        })],
    );
    prefill(v, &[("alias", app.s.aliases.get(id).cloned().unwrap_or_default())])
}

fn hotkey_form(app: &Flare, id: &str, title: &str) -> View {
    let id2 = id.to_string();
    let v = View::form(
        &format!("Set Hotkey — {title}"),
        t("Keyboard", Tint::Gray),
        vec![field("hotkey", "Hotkey", FieldKind::Hotkey).info("Click the field, then press a key combination (e.g. Ctrl+Alt+G). Backspace clears it. Works system-wide.")],
        vec![Action::new("Save Hotkey", l("Check"), move |app| {
            let hk = form_values(app).get("hotkey").cloned().unwrap_or_default();
            let id = id2.clone();
            let hk2 = hk.clone();
            app.set(|s| {
                if hk2.is_empty() {
                    s.hotkeys.remove(&id);
                } else {
                    s.hotkeys.insert(id, hk2);
                }
            });
            // If another app owns it, the service reports that a moment later (shown as a failure toast).
            let _ = hk;
            app.ok("Hotkey saved");
            app.pop();
        })],
    );
    prefill(v, &[("hotkey", app.s.hotkeys.get(id).cloned().unwrap_or_default())])
}

fn command_item(app: &Flare, c: &Command) -> Item {
    let fav = app.s.favorites.iter().any(|x| *x == c.id);
    let mut it = Item::new(&c.id, &c.title).sub(&c.subtitle).icon(c.icon.clone());
    it.keywords = c.keywords.clone();
    it.alias = app.s.aliases.get(&c.id).cloned();
    if let Some(a) = &it.alias {
        it.acc.push(Acc::Tag(a.clone()));
    }
    if let Some(h) = app.s.hotkeys.get(&c.id).filter(|h| !h.is_empty()) {
        it.acc.push(Acc::Text(crate::hotkey::pretty(h)));
    }
    if fav {
        it.acc.push(Acc::Icon(l("Star")));
    }
    it.acc.push(Acc::Text(if c.is_app { "Application".into() } else { "Command".into() }));
    let run = c.run.clone();
    let id = c.id.clone();
    it.actions.push(Action::new(if c.is_app { "Open Application" } else { "Open Command" }, l("CornerDownLeft"), move |app| {
        app.bump_usage(&id);
        run(app, Opts::default())
    }));
    it.actions.extend(c.extra.iter().cloned());
    it.actions.extend(common_actions(app, &c.id, &c.title));
    it
}

fn number_words(n: i64) -> String {
    if n.unsigned_abs() > 999_999_999_999 {
        return String::new();
    }
    const A: [&str; 20] = ["", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const B: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let chunk = |mut x: u64| -> String {
        let mut s = String::new();
        if x >= 100 {
            s += A[(x / 100) as usize];
            s += " hundred";
            x %= 100;
            if x > 0 {
                s.push(' ');
            }
        }
        if x >= 20 {
            s += B[(x / 10) as usize];
            x %= 10;
            if x > 0 {
                s.push('-');
                s += A[x as usize];
            }
        } else if x > 0 {
            s += A[x as usize];
        }
        s
    };
    if n == 0 {
        return "Zero".into();
    }
    let mut m = n.unsigned_abs();
    let mut parts = vec![];
    for (v, w) in [(1_000_000_000u64, "billion"), (1_000_000, "million"), (1_000, "thousand"), (1, "")] {
        if m >= v {
            let mut p = chunk(m / v);
            if !w.is_empty() {
                p += " ";
                p += w;
            }
            parts.push(p);
            m %= v;
        }
    }
    let s = format!("{}{}", if n < 0 { "minus " } else { "" }, parts.join(" "));
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn calc_item(r: calc::Answer) -> Item {
    let words = r.integer.map(number_words).filter(|w| !w.is_empty()).unwrap_or_else(|| "Answer".into());
    let mut it = Item::new("calc", &r.answer);
    it.calc = Some((r.question.clone(), r.answer.clone(), words));
    let a1 = r.answer.replace(',', "");
    let a2 = r.answer.clone();
    let qa = format!("{} = {}", r.question, r.answer);
    it.actions = vec![
        Action::new("Copy Answer", l("Copy"), move |app| app.copy(&a1, "Copied to Clipboard")),
        Action::new("Paste Answer", l("ClipboardPaste"), move |app| app.paste_text(&a2)),
        Action::new("Copy Question and Answer", l("Copy"), move |app| app.copy(&qa, "Copied to Clipboard")).key("ctrl+shift+c"),
    ];
    it
}

fn url_item(q: &str) -> Option<Item> {
    let tq = q.trim();
    if tq.chars().any(char::is_whitespace) || tq.is_empty() {
        return None;
    }
    let lower = tq.to_lowercase();
    let url = if lower.starts_with("http://") || lower.starts_with("https://") {
        tq.to_string()
    } else if lower.starts_with("localhost:") && tq[10..].chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("http://{tq}")
    } else {
        // domain.tld[/path]
        let host = tq.split(['/', '?', '#']).next().unwrap_or("");
        let host_no_port = host.split(':').next().unwrap_or("");
        let parts: Vec<&str> = host_no_port.split('.').collect();
        let ok = parts.len() >= 2
            && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            && parts.last().is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()));
        if !ok {
            return None;
        }
        format!("https://{tq}")
    };
    let (u1, u2) = (url.clone(), url.clone());
    Some(
        Item::new("open-url", "Open URL")
            .sub(&url)
            .icon(t("Globe", Tint::Blue))
            .act(Action::new("Open in Browser", l("Globe"), move |app| {
                crate::win::open(&u1);
                app.hide();
            }))
            .act(Action::new("Copy URL", l("Copy"), move |app| app.copy(&u2, "Copied to Clipboard"))),
    )
}

fn fallbacks(q: &str) -> Vec<Item> {
    let mk = |id: &str, title: &str, icon: Icon, act: &str, aicon: &str, f: Rc<dyn Fn(&mut Flare)>| {
        let f2 = f.clone();
        Item::new(id, title).sub(q).icon(icon).act(Action::new(act, l(aicon), move |app| f2(app)))
    };
    let q1 = q.to_string();
    let q2 = q.to_string();
    let q3 = q.to_string();
    let q4 = q.to_string();
    let q5 = q.to_string();
    let mut ai = mk("fb-ai", "Ask AI", t("Sparkles", Tint::Purple), "Ask AI", "Sparkles", Rc::new(move |app| super::run_command(app, "quick-ai", Opts { query: Some(q1.clone()), ..Default::default() })));
    ai.acc.push(Acc::Text("Tab".into()));
    vec![
        ai,
        mk("fb-google", "Search Google", t("Search", Tint::Blue), "Search Google", "Globe", Rc::new(move |app| {
            crate::win::open(&format!("https://www.google.com/search?q={}", url_encode(&q2)));
            app.hide();
        })),
        mk("fb-files", "Search Files", t("FileSearch", Tint::Teal), "Search Files", "Search", Rc::new(move |app| super::run_command(app, "search-files", Opts { query: Some(q3.clone()), ..Default::default() }))),
        mk("fb-chat", "Start AI Chat", t("MessagesSquare", Tint::Purple), "Start AI Chat", "MessagesSquare", Rc::new(move |app| super::run_command(app, "ai-chat", Opts { query: Some(q4.clone()), send: true, ..Default::default() }))),
        mk("fb-clip", "Search Clipboard History", t("Clipboard", Tint::Orange), "Search Clipboard", "Clipboard", Rc::new(move |app| super::run_command(app, "clipboard-history", Opts { query: Some(q5.clone()), ..Default::default() }))),
    ]
}

pub fn view() -> View {
    let mut v = View::list("root", "Flare", t("Zap", Tint::Red)).ph("Search for apps and commands…").no_filter().loader(|app, q, _| load(app, q));
    v.backspace_pops = false;
    v.on_reorder = Some(Rc::new(|app, from, to| reorder_favorites(app, from, to)));
    v.on_key = Some(Rc::new(|app, combo, q| {
        if combo == "tab" && !q.trim().is_empty() {
            let q = q.trim().to_string();
            app.later(move |app| super::run_command(app, "quick-ai", Opts { query: Some(q), ..Default::default() }));
            return true;
        }
        false
    }));
    v
}

fn load(app: &mut Flare, q: &str) -> Vec<Section> {
    let cmds = all_commands(app, false);
    let apps = super::apps::commands(app);
    let mut sections = vec![];
    let query = q.trim();
    if query.is_empty() {
        let find = |id: &str| cmds.iter().chain(apps.iter()).find(|c| c.id == id);
        let favs: Vec<Item> = app.s.favorites.iter().filter_map(|id| find(id)).map(|c| {
            let mut it = command_item(app, c);
            it.drag = true;
            it
        }).collect();
        if !favs.is_empty() {
            sections.push(section("Favorites", favs));
        }
        if app.s.show_recent {
            let mut recent: Vec<(&String, i64)> = app.usage.iter().filter(|(id, _)| !app.s.favorites.contains(id)).map(|(id, u)| (id, u.last)).collect();
            recent.sort_by(|a, b| b.1.cmp(&a.1));
            let items: Vec<Item> = recent.iter().filter_map(|(id, _)| find(id)).take(6).map(|c| command_item(app, c)).collect();
            if !items.is_empty() {
                sections.push(section("Suggestions", items));
            }
        }
        let mut rest: Vec<&Command> = cmds.iter().filter(|c| !app.s.favorites.contains(&c.id)).collect();
        rest.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        sections.push(section("Commands", rest.into_iter().map(|c| command_item(app, c)).collect()));
        return sections;
    }

    if let Some(r) = super::calc::evaluate(app, query) {
        sections.push(section("Calculator", vec![calc_item(r)]));
    }
    if let Some(it) = super::timers::root_item(query) {
        sections.push(section("Timer", vec![it]));
    }
    if let Some(u) = url_item(query) {
        sections.push(section("", vec![u]));
    }
    let mut scored: Vec<(f32, &Command)> = vec![];
    for c in cmds.iter().chain(apps.iter()) {
        let mut probe = Item::new(&c.id, &c.title).sub(&c.subtitle);
        probe.keywords = c.keywords.clone();
        probe.alias = app.s.aliases.get(&c.id).cloned();
        let sc = match_item(query, &probe);
        if sc > 0.0 {
            scored.push((sc + frecency(app, &c.id) + if c.is_app { 2.0 } else { 0.0 }, c));
        }
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    if !scored.is_empty() {
        sections.push(section("Results", scored.iter().take(40).map(|(_, c)| command_item(app, c)).collect()));
    }
    let short: String = if query.chars().count() > 30 { query.chars().take(30).collect::<String>() + "…" } else { query.to_string() };
    sections.push(section(format!("Use “{short}” with…"), fallbacks(query)));
    sections
}
