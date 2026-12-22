//! Spotify: search and play songs, albums, artists and playlists, control playback and like songs.
//! Works through the Spotify Web API with your own (free) Spotify app's client ID and a PKCE sign-in,
//! so there's no secret to keep. Without it, Search Spotify still opens the Spotify app's search.
//! The sign-in's refresh token is stored encrypted (DPAPI), never in plain text.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const API: &str = "https://api.spotify.com/v1";
const PORT: u16 = 43821;
pub const REDIRECT: &str = "http://127.0.0.1:43821/callback";
const SCOPES: &str = "user-read-playback-state user-modify-playback-state user-read-currently-playing user-library-read user-library-modify playlist-read-private playlist-read-collaborative";

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Saved {
    client_id: String,
    /// DPAPI-encrypted refresh token.
    refresh: String,
    name: String,
}

#[derive(Default)]
struct Token {
    access: String,
    expires_at: i64,
}

static TOKEN: Mutex<Token> = Mutex::new(Token { access: String::new(), expires_at: 0 });
static CACHE: Mutex<Option<HashMap<String, Fetch>>> = Mutex::new(None);
static CHANGED: AtomicBool = AtomicBool::new(false);
static NOTICE: Mutex<Option<(bool, String)>> = Mutex::new(None);
static CTX: OnceLock<egui::Context> = OnceLock::new();

#[derive(Clone)]
enum Fetch {
    Loading,
    Done(Value),
    Failed(String),
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn wake() {
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}
/// A message for the UI thread: (ok, text).
fn notice(ok: bool, text: impl Into<String>) {
    *lock(&NOTICE) = Some((ok, text.into()));
    wake();
}

fn saved() -> Saved {
    crate::store::load("spotify")
}
pub fn connected() -> bool {
    !saved().refresh.is_empty()
}

pub fn init(app: &mut Flare) {
    let _ = CTX.set(app.ctx.clone());
}

pub fn tick(app: &mut Flare) {
    if let Some((ok, text)) = lock(&NOTICE).take() {
        if ok {
            app.ok(text);
        } else {
            app.fail(text);
        }
    }
    if CHANGED.swap(false, SeqCst) {
        if let Some(v) = app.stack.last_mut() {
            if v.id.starts_with("spotify") {
                v.dirty = true;
                v.keep_selection = true;
            }
        }
    }
}

fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(15))).build().into())
}

// ------------------------------------------------------------------ sign-in (PKCE)
fn b64url(b: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    use windows::Win32::Security::Cryptography::*;
    let mut out = [0u8; 32];
    unsafe {
        let _ = BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out);
    }
    out
}

fn random_text(n: usize) -> String {
    let chars: Vec<char> = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~".chars().collect();
    let mut b = vec![0u8; n];
    crate::win::random(&mut b);
    b.iter().map(|x| chars[*x as usize % chars.len()]).collect()
}

/// The `code` and `state` (or `error`) from the browser's request to our callback.
pub fn parse_callback(request: &str) -> HashMap<String, String> {
    let line = request.lines().next().unwrap_or("");
    let path = line.split_whitespace().nth(1).unwrap_or("");
    let query = path.split_once('?').map(|x| x.1).unwrap_or("");
    query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_string(), url_decode(v)))
        .collect()
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()).is_some() => {
                out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap_or(b'%'));
                i += 2;
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Open Spotify's sign-in page and wait (up to 5 minutes) for it to come back to Flare.
fn connect(client_id: String) {
    let verifier = random_text(64);
    let challenge = b64url(&sha256(verifier.as_bytes()));
    let state = random_text(16);
    let listener = match std::net::TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(l) => l,
        Err(_) => return notice(false, format!("Port {PORT} is busy, so Spotify can't sign in. Try again in a minute.")),
    };
    let url = format!(
        "https://accounts.spotify.com/authorize?client_id={}&response_type=code&redirect_uri={}&code_challenge_method=S256&code_challenge={challenge}&state={state}&scope={}",
        url_encode(&client_id),
        url_encode(REDIRECT),
        url_encode(SCOPES)
    );
    if !crate::win::open(&url) {
        return notice(false, "Couldn't open your browser");
    }
    let _ = listener.set_nonblocking(true);
    let deadline = std::time::Instant::now() + Duration::from_secs(300);
    let (mut stream, request) = loop {
        if std::time::Instant::now() > deadline {
            return notice(false, "Spotify sign-in timed out");
        }
        match listener.accept() {
            Ok((s, _)) => {
                use std::io::Read;
                let _ = s.set_nonblocking(false);
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let mut s = s;
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                // Browsers also ask for /favicon.ico: answer and keep waiting.
                if req.starts_with("GET /callback") {
                    break (s, req);
                }
                respond(&mut s, 404, "");
            }
            Err(_) => std::thread::sleep(Duration::from_millis(150)),
        }
    };
    let q = parse_callback(&request);
    let ok_page = |s: &mut std::net::TcpStream, ok: bool, msg: &str| {
        let body = format!(
            "<!doctype html><meta charset=utf-8><title>Flare</title><body style=\"font-family:Segoe UI,sans-serif;background:#191724;color:#e0def4;display:grid;place-items:center;height:90vh\"><div style=\"text-align:center\"><h2>{}</h2><p style=\"color:#908caa\">{msg}</p></div>",
            if ok { "Spotify is connected to Flare" } else { "Spotify didn't connect" }
        );
        respond(s, 200, &body);
    };
    if q.get("state") != Some(&state) {
        ok_page(&mut stream, false, "The sign-in didn't match. Try Connect Spotify again.");
        return notice(false, "Spotify sign-in didn't match, try again");
    }
    let Some(code) = q.get("code") else {
        let err = q.get("error").cloned().unwrap_or_else(|| "cancelled".into());
        ok_page(&mut stream, false, &format!("Spotify said: {err}"));
        return notice(false, format!("Spotify sign-in {err}"));
    };
    let resp = agent().post("https://accounts.spotify.com/api/token").send_form([
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", REDIRECT),
        ("client_id", client_id.as_str()),
        ("code_verifier", verifier.as_str()),
    ]);
    let v: Value = match resp {
        Ok(mut r) => r.body_mut().read_json().unwrap_or(Value::Null),
        Err(e) => {
            ok_page(&mut stream, false, "Couldn't reach Spotify.");
            return notice(false, format!("Couldn't reach Spotify: {e}"));
        }
    };
    let (Some(access), Some(refresh)) = (v["access_token"].as_str(), v["refresh_token"].as_str()) else {
        let why = v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("no token").to_string();
        ok_page(&mut stream, false, &why);
        return notice(false, format!("Spotify sign-in failed: {why}"));
    };
    *lock(&TOKEN) = Token { access: access.into(), expires_at: crate::store::now_ms() + v["expires_in"].as_i64().unwrap_or(3600) * 1000 - 60_000 };
    let mut s = Saved { client_id, refresh: crate::secret::protect(refresh), name: String::new() };
    crate::store::save("spotify", &s);
    ok_page(&mut stream, true, "You can close this tab and go back to Flare.");
    if let Ok(me) = api("GET", "/me", None) {
        s.name = me["display_name"].as_str().unwrap_or_default().to_string();
        crate::store::save("spotify", &s);
    }
    notice(true, if s.name.is_empty() { "Spotify connected".to_string() } else { format!("Spotify connected as {}", s.name) });
}

fn respond(s: &mut std::net::TcpStream, status: u16, body: &str) {
    use std::io::Write;
    let reason = if status == 200 { "OK" } else { "Not Found" };
    let _ = write!(s, "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
}

/// A fresh access token (refreshed when it's about to run out).
fn token() -> Result<String, String> {
    {
        let t = lock(&TOKEN);
        if !t.access.is_empty() && t.expires_at > crate::store::now_ms() {
            return Ok(t.access.clone());
        }
    }
    let mut s = saved();
    let refresh = crate::secret::reveal(&s.refresh);
    if refresh.is_empty() || s.client_id.is_empty() {
        return Err("Connect Spotify first (Connect Spotify command)".into());
    }
    let mut r = agent()
        .post("https://accounts.spotify.com/api/token")
        .send_form([("grant_type", "refresh_token"), ("refresh_token", refresh.as_str()), ("client_id", s.client_id.as_str())])
        .map_err(|e| format!("Couldn't reach Spotify: {e}"))?;
    let v: Value = r.body_mut().read_json().unwrap_or(Value::Null);
    let Some(access) = v["access_token"].as_str() else {
        if v["error"].as_str() == Some("invalid_grant") {
            s.refresh.clear();
            crate::store::save("spotify", &s);
            return Err("Spotify signed you out. Run Connect Spotify again.".into());
        }
        return Err(format!("Spotify: {}", v["error_description"].as_str().unwrap_or("couldn't refresh the sign-in")));
    };
    // Spotify may hand out a new refresh token; the old one then stops working.
    if let Some(new) = v["refresh_token"].as_str() {
        s.refresh = crate::secret::protect(new);
        crate::store::save("spotify", &s);
    }
    let mut t = lock(&TOKEN);
    *t = Token { access: access.into(), expires_at: crate::store::now_ms() + v["expires_in"].as_i64().unwrap_or(3600) * 1000 - 60_000 };
    Ok(t.access.clone())
}

/// Call the Web API. `path` starts with "/" and may carry a query string.
fn api(method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    for attempt in 0..2 {
        let tok = token()?;
        let url = format!("{API}{path}");
        let auth = format!("Bearer {tok}");
        let a = agent();
        let resp = match (method, &body) {
            ("GET", _) => a.get(&url).header("Authorization", &auth).call(),
            ("DELETE", _) => a.delete(&url).header("Authorization", &auth).call(),
            ("PUT", Some(b)) => a.put(&url).header("Authorization", &auth).send_json(b),
            ("PUT", None) => a.put(&url).header("Authorization", &auth).header("Content-Length", "0").send_empty(),
            (_, Some(b)) => a.post(&url).header("Authorization", &auth).send_json(b),
            (_, None) => a.post(&url).header("Authorization", &auth).header("Content-Length", "0").send_empty(),
        };
        let mut r = resp.map_err(|e| format!("Couldn't reach Spotify: {e}"))?;
        let status = r.status().as_u16();
        let text = r.body_mut().read_to_string().unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if status == 401 && attempt == 0 {
            lock(&TOKEN).access.clear();
            continue;
        }
        if status < 300 {
            return Ok(v);
        }
        let reason = v["error"]["reason"].as_str().unwrap_or("");
        let msg = v["error"]["message"].as_str().unwrap_or("").to_string();
        return Err(match (status, reason) {
            (404, "NO_ACTIVE_DEVICE") | (404, _) if path.starts_with("/me/player") => "NO_ACTIVE_DEVICE".into(),
            (403, "PREMIUM_REQUIRED") => "Playback control needs Spotify Premium".into(),
            (429, _) => "Spotify is rate limiting Flare, try again in a moment".into(),
            _ => format!("Spotify: {}", if msg.is_empty() { format!("error {status}") } else { msg }),
        });
    }
    Err("Spotify sign-in expired, run Connect Spotify again".into())
}

/// A player command, waking Spotify on this PC first if nothing is playing anywhere.
fn player(method: &str, path: &str, body: Option<Value>) -> Result<(), String> {
    match api(method, path, body.clone()) {
        Ok(_) => Ok(()),
        Err(e) if e == "NO_ACTIVE_DEVICE" => {
            let pick = |devs: &Value| -> Option<String> {
                let list = devs["devices"].as_array()?;
                let pc = list.iter().find(|d| d["type"].as_str() == Some("Computer")).or_else(|| list.first())?;
                pc["id"].as_str().map(String::from)
            };
            let mut id = api("GET", "/me/player/devices", None).ok().as_ref().and_then(pick);
            if id.is_none() {
                // Start the Spotify app and give it a moment to show up as a device.
                crate::win::open("spotify:");
                for _ in 0..16 {
                    std::thread::sleep(Duration::from_millis(500));
                    id = api("GET", "/me/player/devices", None).ok().as_ref().and_then(pick);
                    if id.is_some() {
                        break;
                    }
                }
            }
            let Some(id) = id else { return Err("Open Spotify on this PC, then try again".into()) };
            let sep = if path.contains('?') { '&' } else { '?' };
            api(method, &format!("{path}{sep}device_id={id}"), body).map(|_| ()).map_err(|e| if e == "NO_ACTIVE_DEVICE" { "Open Spotify on this PC, then try again".into() } else { e })
        }
        Err(e) => Err(e),
    }
}

/// Run on a background thread, then report back.
fn bg(f: impl FnOnce() -> Result<String, String> + Send + 'static) {
    std::thread::spawn(move || match f() {
        Ok(msg) if !msg.is_empty() => notice(true, msg),
        Ok(_) => {}
        Err(e) => notice(false, e),
    });
}

// ------------------------------------------------------------------ cached fetches for the views
fn fetch(key: &str, f: impl FnOnce() -> Result<Value, String> + Send + 'static) -> Fetch {
    let mut g = lock(&CACHE);
    let map = g.get_or_insert_with(HashMap::new);
    if let Some(v) = map.get(key) {
        return v.clone();
    }
    map.insert(key.to_string(), Fetch::Loading);
    drop(g);
    let k = key.to_string();
    std::thread::spawn(move || {
        let r = match f() {
            Ok(v) => Fetch::Done(v),
            Err(e) => Fetch::Failed(e),
        };
        lock(&CACHE).get_or_insert_with(HashMap::new).insert(k, r);
        CHANGED.store(true, SeqCst);
        wake();
    });
    Fetch::Loading
}
fn forget(prefix: &str) {
    if let Some(m) = lock(&CACHE).as_mut() {
        m.retain(|k, _| !k.starts_with(prefix));
    }
}

// ------------------------------------------------------------------ items
fn names(v: &Value) -> String {
    v.as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default()
}
fn image(v: &Value) -> Option<String> {
    // The smallest picture that's still sharp enough for a 32 px icon.
    let imgs = v.as_array()?;
    imgs.iter().filter(|i| i["width"].as_i64().unwrap_or(640) >= 48).min_by_key(|i| i["width"].as_i64().unwrap_or(640)).or_else(|| imgs.first()).and_then(|i| i["url"].as_str()).map(String::from)
}

fn play_action(uri: String, what: String) -> Action {
    Action::new("Play", l("Play"), move |app| {
        let (u, w) = (uri.clone(), what.clone());
        app.hide();
        bg(move || {
            let body = if u.starts_with("spotify:track:") { json!({ "uris": [u] }) } else { json!({ "context_uri": u }) };
            player("PUT", "/me/player/play", Some(body))?;
            Ok(format!("Playing {w}"))
        });
    })
}

fn item_for(kind: &str, v: &Value) -> Option<Item> {
    let uri = v["uri"].as_str()?.to_string();
    let name = v["name"].as_str().unwrap_or("").to_string();
    let link = v["external_urls"]["spotify"].as_str().unwrap_or("").to_string();
    let (sub, img, icon) = match kind {
        "track" => (format!("{} · {}", names(&v["artists"]), v["album"]["name"].as_str().unwrap_or("")), image(&v["album"]["images"]), "Music"),
        "album" => (format!("Album · {}", names(&v["artists"])), image(&v["images"]), "Disc3"),
        "artist" => ("Artist".to_string(), image(&v["images"]), "Headphones"),
        _ => (format!("Playlist · {}", v["owner"]["display_name"].as_str().unwrap_or("")), image(&v["images"]), "ListMusic"),
    };
    let mut it = Item::new(&uri, &name).sub(sub).icon(match img {
        Some(u) => Icon::Image(u),
        None => t(icon, Tint::Green),
    });
    it.actions.push(play_action(uri.clone(), name.clone()));
    if kind == "track" {
        let (u, n) = (uri.clone(), name.clone());
        it.actions.push(Action::new("Add to Queue", l("Queue"), move |app| {
            let (u, n) = (u.clone(), n.clone());
            app.hud(format!("Adding {n} to the queue…"));
            bg(move || {
                player("POST", &format!("/me/player/queue?uri={}", url_encode(&u)), None)?;
                Ok(format!("Added {n} to the queue"))
            });
        }).key("ctrl+q"));
        let u2 = uri.clone();
        it.actions.push(Action::new("Like Song", l("Heart"), move |app| {
            let u = u2.clone();
            app.ok("Liking…");
            bg(move || {
                api("PUT", &format!("/me/library?uris={}", url_encode(&u)), None)?;
                Ok("Added to Liked Songs".into())
            });
        }).key("ctrl+l"));
    }
    let u3 = uri.clone();
    it.actions.push(Action::new("Open in Spotify", l("ExternalLink"), move |app| {
        crate::win::open(&u3);
        app.hide();
    }).key("ctrl+o"));
    if !link.is_empty() {
        it.actions.push(Action::new("Copy Link", l("Copy"), move |app| app.copy(&link, "Copied Spotify link")).key("ctrl+shift+c"));
    }
    Some(it)
}

fn status_item(f: &Fetch) -> Option<Section> {
    match f {
        Fetch::Loading => Some(section("", vec![Item::new("spotify-loading", "Loading…").icon(t("Spotify", Tint::Green))])),
        Fetch::Failed(e) => Some(section("", vec![Item::new("spotify-error", e.clone()).sub("Spotify").icon(t("Spotify", Tint::Red))])),
        Fetch::Done(_) => None,
    }
}

// ------------------------------------------------------------------ views
fn search_view(q: &str) -> View {
    let mut v = View::list("spotify-search", "Search Spotify", t("Spotify", Tint::Green))
        .ph("Songs, artists, albums, playlists…")
        .query(q)
        .no_filter()
        .loader(|_, q, _| {
            let q = q.trim().to_string();
            if q.is_empty() {
                return vec![];
            }
            let open_app = {
                let q2 = q.clone();
                Item::new("spotify-app-search", format!("Search “{q}” in the Spotify app")).icon(t("Spotify", Tint::Green)).act(Action::new("Open Spotify", l("ExternalLink"), move |app| {
                    crate::win::open(&format!("spotify:search:{}", url_encode(&q2)));
                    app.hide();
                }))
            };
            if !connected() {
                let connect = Item::new("spotify-connect", "Connect Spotify to see results here").sub("Play, queue and like songs from Flare").icon(t("Plug", Tint::Green)).act(Action::new("Connect Spotify", l("Plug"), |app| app.push(connect_form(app))));
                return vec![section("", vec![open_app, connect])];
            }
            let key = format!("search:{q}");
            let q3 = q.clone();
            let f = fetch(&key, move || api("GET", &format!("/search?type=track,artist,album,playlist&limit=10&q={}", url_encode(&q3)), None));
            if let Some(s) = status_item(&f) {
                return vec![s, section("", vec![open_app])];
            }
            let Fetch::Done(v) = f else { return vec![] };
            let mut out = vec![];
            for (kind, key, title) in [("track", "tracks", "Songs"), ("artist", "artists", "Artists"), ("album", "albums", "Albums"), ("playlist", "playlists", "Playlists")] {
                let items: Vec<Item> = v[key]["items"].as_array().map(|a| a.iter().filter(|x| !x.is_null()).filter_map(|x| item_for(kind, x)).collect()).unwrap_or_default();
                if !items.is_empty() {
                    out.push(section(title, items));
                }
            }
            out.push(section("", vec![open_app]));
            out
        });
    v.debounce_ms = 300;
    v
}

fn playlists_view() -> View {
    forget("playlists");
    View::list("spotify-playlists", "My Playlists", t("ListMusic", Tint::Green)).ph("Search your playlists…").loader(|_, _, _| {
        let f = fetch("playlists", || api("GET", "/me/playlists?limit=50", None));
        if let Some(s) = status_item(&f) {
            return vec![s];
        }
        let Fetch::Done(v) = f else { return vec![] };
        let items: Vec<Item> = v["items"].as_array().map(|a| a.iter().filter(|x| !x.is_null()).filter_map(|x| item_for("playlist", x)).collect()).unwrap_or_default();
        vec![section("", items)]
    })
}

fn now_playing_view() -> View {
    forget("now");
    View::list("spotify-now", "Now Playing", t("Spotify", Tint::Green)).loader(|_, _, _| {
        let f = fetch("now", || api("GET", "/me/player/currently-playing", None));
        if let Some(s) = status_item(&f) {
            return vec![s];
        }
        let Fetch::Done(v) = f else { return vec![] };
        let tr = &v["item"];
        if tr.is_null() {
            return vec![section("", vec![Item::new("spotify-idle", "Nothing is playing").sub("Spotify").icon(t("Spotify", Tint::Gray))])];
        }
        let playing = v["is_playing"].as_bool().unwrap_or(false);
        let mut it = item_for("track", tr).unwrap_or_default();
        it.actions.retain(|a| a.title != "Play" && a.title != "Add to Queue");
        it = it.acc(Acc::Tag(if playing { "Playing".into() } else { "Paused".into() }));
        let mut acts = vec![
            Action::new(if playing { "Pause" } else { "Resume" }, l("PlayPause"), |app| control(app, "toggle")),
            Action::new("Next Track", l("SkipForward"), |app| control(app, "next")).key("ctrl+n"),
            Action::new("Previous Track", l("SkipBack"), |app| control(app, "previous")).key("ctrl+p"),
        ];
        acts.append(&mut it.actions);
        it.actions = acts;
        vec![section("", vec![it])]
    })
}

/// Play/pause, next, previous: through the Web API when connected, else the media keys.
fn control(app: &mut Flare, what: &str) {
    app.hide();
    if !connected() {
        crate::win::tap(match what {
            "next" => 0xB0,
            "previous" => 0xB1,
            _ => 0xB3,
        });
        return;
    }
    let w = what.to_string();
    bg(move || {
        match w.as_str() {
            "next" => player("POST", "/me/player/next", None)?,
            "previous" => player("POST", "/me/player/previous", None)?,
            _ => {
                let st = api("GET", "/me/player", None).unwrap_or(Value::Null);
                if st["is_playing"].as_bool().unwrap_or(false) {
                    player("PUT", "/me/player/pause", None)?
                } else {
                    player("PUT", "/me/player/play", None)?
                }
            }
        }
        Ok(String::new())
    });
}

fn like_current(app: &mut Flare) {
    if !connected() {
        return app.push(connect_form(app));
    }
    app.hide();
    bg(|| {
        let v = api("GET", "/me/player/currently-playing", None)?;
        let Some(uri) = v["item"]["uri"].as_str() else { return Err("Nothing is playing on Spotify".into()) };
        let name = v["item"]["name"].as_str().unwrap_or("this song").to_string();
        let has = api("GET", &format!("/me/library/contains?uris={}", url_encode(uri)), None).ok().and_then(|x| x[0].as_bool()).unwrap_or(false);
        if has {
            return Ok(format!("{name} is already in Liked Songs"));
        }
        api("PUT", &format!("/me/library?uris={}", url_encode(uri)), None)?;
        Ok(format!("Liked {name}"))
    });
}

fn connect_form(app: &Flare) -> View {
    let help = format!(
        "Flare talks to Spotify through your own free Spotify app (a one-time, two-minute setup):\n\n\
         1. Open developer.spotify.com/dashboard and sign in.\n\
         2. Create app: any name, Redirect URI {REDIRECT}, tick Web API.\n\
         3. Copy its Client ID into the box below.\n\n\
         Playing music from Flare needs Spotify Premium (Spotify's rule). Your sign-in is stored encrypted on this PC."
    );
    let fields = vec![field("help", &help, FieldKind::Description), field("client", "Client ID", FieldKind::Text).ph("32 letters and numbers")];
    let v = View::form(
        "Connect Spotify",
        t("Spotify", Tint::Green),
        fields,
        vec![
            Action::new("Connect Spotify", l("Plug"), |app| {
                let id = form_values(app).get("client").cloned().unwrap_or_default().trim().to_string();
                if id.len() < 20 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return app.fail("That doesn't look like a Client ID");
                }
                app.set(|s| s.spotify_client_id = id.clone());
                app.pop_to_root(true);
                app.hud("Finish signing in to Spotify in your browser");
                std::thread::spawn(move || connect(id));
            }),
            Action::new("Open Spotify Dashboard", l("ExternalLink"), |app| {
                crate::win::open("https://developer.spotify.com/dashboard");
                app.hide();
            })
            .key("ctrl+o"),
        ],
    );
    prefill(v, &[("client", app.s.spotify_client_id.clone())])
}

pub fn commands(v: &mut Vec<Command>) {
    v.push(cmd("spotify-search", "Search Spotify", "Spotify", t("Spotify", Tint::Green), &["music", "song", "play", "artist", "album"], |app, o| {
        app.push(search_view(o.query.as_deref().unwrap_or("")))
    }));
    v.push(cmd("spotify-now", "Now Playing", "Spotify", t("Music", Tint::Green), &["spotify", "current song", "track"], |app, _| {
        if connected() { app.push(now_playing_view()) } else { app.push(connect_form(app)) }
    }));
    v.push(cmd("spotify-playlists", "My Playlists", "Spotify", t("ListMusic", Tint::Green), &["spotify", "playlist", "library"], |app, _| {
        if connected() { app.push(playlists_view()) } else { app.push(connect_form(app)) }
    }));
    v.push(cmd("spotify-like", "Like Current Song", "Spotify", t("Heart", Tint::Green), &["spotify", "save song", "liked songs", "favorite"], |app, _| like_current(app)));
    v.push(cmd("spotify-toggle", "Spotify: Play / Pause", "Spotify", t("PlayPause", Tint::Green), &["music", "pause", "resume"], |app, _| control(app, "toggle")));
    v.push(cmd("spotify-next", "Spotify: Next Song", "Spotify", t("SkipForward", Tint::Green), &["skip", "music"], |app, _| control(app, "next")));
    v.push(cmd("spotify-previous", "Spotify: Previous Song", "Spotify", t("SkipBack", Tint::Green), &["back", "music"], |app, _| control(app, "previous")));
    v.push(cmd("spotify-connect", "Connect Spotify", "Spotify", t("Plug", Tint::Green), &["spotify login", "sign in"], |app, _| app.push(connect_form(app))));
    v.push(cmd("spotify-disconnect", "Disconnect Spotify", "Spotify", t("SignOut", Tint::Green), &["spotify logout", "sign out"], |app, _| {
        crate::store::save("spotify", &Saved::default());
        *lock(&TOKEN) = Token::default();
        forget("");
        app.hud("Spotify disconnected");
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pkce_challenge() {
        // RFC 7636 appendix B.
        assert_eq!(b64url(&sha256(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let v = random_text(64);
        assert_eq!(v.len(), 64);
    }
    #[test]
    fn callback() {
        let q = parse_callback("GET /callback?code=AQB%2Fx_y&state=abc HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        assert_eq!(q.get("code").map(String::as_str), Some("AQB/x_y"));
        assert_eq!(q.get("state").map(String::as_str), Some("abc"));
        let e = parse_callback("GET /callback?error=access_denied&state=abc HTTP/1.1\r\n");
        assert_eq!(e.get("error").map(String::as_str), Some("access_denied"));
    }
}
