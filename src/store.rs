//! JSON files in %APPDATA%\flare\store, plus settings (API keys encrypted with Windows DPAPI).
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub fn root() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("flare")
}
pub fn dir() -> PathBuf {
    let d = root().join("store");
    let _ = std::fs::create_dir_all(&d);
    d
}
pub fn file(name: &str) -> PathBuf {
    dir().join(format!("{name}.json"))
}
pub fn whisper_dir() -> PathBuf {
    root().join("whisper")
}

pub fn load<T: DeserializeOwned + Default>(name: &str) -> T {
    std::fs::read(file(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
pub fn load_or<T: DeserializeOwned>(name: &str, fallback: impl FnOnce() -> T) -> T {
    std::fs::read(file(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(fallback)
}
pub fn exists(name: &str) -> bool {
    file(name).exists()
}
pub fn save<T: Serialize + ?Sized>(name: &str, value: &T) {
    let path = file(name);
    let tmp = path.with_extension("json.tmp");
    if let Ok(bytes) = serde_json::to_vec_pretty(value) {
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Random id like the Electron version's ("sn-1a2b3c4d").
pub fn uid(prefix: &str) -> String {
    let mut b = [0u8; 4];
    crate::win::random(&mut b);
    format!("{prefix}-{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

pub const SECRET_KEYS: [&str; 3] = ["anthropicKey", "geminiKey", "mcpServers"];

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub hotkey: String,
    pub glass: bool,
    pub win_v_clipboard: bool,
    pub win_h_dictation: bool,
    pub dictation_hold: bool,
    pub dictation_model: String,
    /// Languages Whisper may answer in. One = forced; several = auto-detect within the set.
    pub dictation_languages: Vec<String>,
    pub dictation_cleanup: bool,
    pub dictation_cleanup_model: String,
    pub dictation_words: Vec<String>,
    pub theme: String,
    pub accent: String,
    pub window_size: String,
    pub anthropic_key: String,
    pub gemini_key: String,
    pub ai_model: String,
    pub quick_ai_model: String,
    pub ai_effort: String,
    pub ai_web_search: bool,
    pub ai_system_prompt: String,
    pub mcp_servers: String,
    pub clipboard_enabled: bool,
    pub clipboard_max: u32,
    pub clipboard_days: u32,
    pub clipboard_ignore_apps: String,
    pub snippet_expansion: bool,
    pub hotkeys: BTreeMap<String, String>,
    pub aliases: BTreeMap<String, String>,
    pub favorites: Vec<String>,
    /// Focus mode block list: apps and sites, comma separated.
    pub focus_block: String,
    /// Spotify app client ID (from developer.spotify.com).
    pub spotify_client_id: String,
    pub disabled: Vec<String>,
    pub file_roots: Vec<String>,
    pub scripts_folder: String,
    pub launch_at_login: bool,
    pub pop_to_root_seconds: u32,
    pub show_recent: bool,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for Settings {
    fn default() -> Self {
        let hk = |a: &str, b: &str| (a.to_string(), b.to_string());
        Settings {
            hotkey: "Alt+Space".into(),
            glass: false,
            win_v_clipboard: true,
            win_h_dictation: true,
            dictation_hold: true,
            dictation_model: "base".into(),
            dictation_languages: vec!["en".into()],
            dictation_cleanup: true,
            dictation_cleanup_model: "claude-haiku-5-5".into(),
            dictation_words: vec![],
            theme: "system".into(),
            accent: "#ff6363".into(),
            window_size: "default".into(),
            anthropic_key: String::new(),
            gemini_key: String::new(),
            ai_model: "claude-opus-5-5".into(),
            quick_ai_model: String::new(),
            ai_effort: "low".into(),
            ai_web_search: false,
            ai_system_prompt: String::new(),
            mcp_servers: String::new(),
            clipboard_enabled: true,
            clipboard_max: 500,
            clipboard_days: 30,
            clipboard_ignore_apps: "1Password,KeePassXC,Bitwarden".into(),
            snippet_expansion: true,
            hotkeys: BTreeMap::from([
                hk("wm:leftHalf", "Control+Alt+Left"),
                hk("wm:rightHalf", "Control+Alt+Right"),
                hk("wm:maximize", "Control+Alt+Enter"),
                hk("wm:center", "Control+Alt+C"),
            ]),
            aliases: BTreeMap::new(),
            favorites: vec!["clipboard-history".into(), "ai-chat".into(), "search-files".into()],
            focus_block: String::new(),
            spotify_client_id: String::new(),
            disabled: vec![],
            file_roots: vec![],
            scripts_folder: String::new(),
            launch_at_login: false,
            pop_to_root_seconds: 90,
            show_recent: true,
            extra: Default::default(),
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        let mut s: Settings = load_or("settings", Settings::default);
        s.extra.remove("winKeyOpens"); // the Win-key launcher was dropped in 2.0.1
        s.free_paste_plain();
        s.anthropic_key = crate::secret::reveal(&s.anthropic_key);
        s.gemini_key = crate::secret::reveal(&s.gemini_key);
        s.mcp_servers = crate::secret::reveal(&s.mcp_servers);
        if s.anthropic_key.is_empty() {
            if let Ok(k) = std::env::var("ANTHROPIC_API_KEY") {
                s.anthropic_key = k;
            }
        }
        if s.gemini_key.is_empty() {
            if let Ok(k) = std::env::var("GEMINI_API_KEY").or_else(|_| std::env::var("GOOGLE_API_KEY")) {
                s.gemini_key = k;
            }
        }
        if s.dictation_languages.is_empty() {
            s.dictation_languages = vec!["en".into()];
        }
        s
    }
    /// Up to 2.1.1 Clipboard History took Ctrl+Shift+V by default, so "paste without formatting" never reached
    /// any app. Drop that old default once; if you pick Ctrl+Shift+V yourself afterwards, it stays.
    fn free_paste_plain(&mut self) {
        if self.extra.insert("pastePlainFreed".into(), true.into()).is_none() && self.hotkeys.get("clipboard-history").is_some_and(|h| h == "Control+Shift+V") {
            self.hotkeys.remove("clipboard-history");
        }
    }
    pub fn save(&self) {
        let mut out = self.clone();
        out.anthropic_key = crate::secret::protect(&self.anthropic_key);
        out.gemini_key = crate::secret::protect(&self.gemini_key);
        out.mcp_servers = crate::secret::protect(&self.mcp_servers);
        save("settings", &out);
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct Usage {
    pub count: u32,
    pub last: i64,
}

/// One-time import of the Electron version's data (%APPDATA%\flare\data). Secrets are decrypted with
/// Chromium's key and re-encrypted with DPAPI; nothing is ever written in plain text.
pub fn migrate_from_electron() -> Option<String> {
    if exists("settings") {
        return None;
    }
    let old = root().join("data");
    let raw = std::fs::read(old.join("settings.json")).ok()?;
    let mut v: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    let key = crate::secret::chromium_key(&root().join("Local State"));
    let mut lost = vec![];
    if let Some(obj) = v.as_object_mut() {
        for k in SECRET_KEYS {
            if let Some(serde_json::Value::String(s)) = obj.get(k).cloned() {
                if let Some(enc) = s.strip_prefix("enc:") {
                    match key.as_ref().and_then(|key| crate::secret::chromium_decrypt(key, enc)) {
                        Some(plain) => {
                            obj.insert(k.into(), serde_json::Value::String(plain));
                        }
                        None => {
                            lost.push(k);
                            obj.insert(k.into(), serde_json::Value::String(String::new()));
                        }
                    }
                }
            }
        }
        // The old single language becomes the new allowed-languages list (English always allowed).
        if !obj.contains_key("dictationLanguages") {
            let lang = obj.get("dictationLanguage").and_then(|x| x.as_str()).unwrap_or("auto").to_string();
            let mut langs = vec!["en".to_string()];
            if lang != "auto" && lang != "en" && !lang.is_empty() {
                langs.push(lang);
            }
            obj.insert("dictationLanguages".into(), serde_json::json!(langs));
        }
        obj.remove("dictationLanguage");
    }
    let s: Settings = serde_json::from_value(v).ok()?;
    s.save();
    for name in ["usage", "chats", "snippets", "quicklinks", "ai-commands", "notes", "colors", "currency", "welcomed"] {
        let src = old.join(format!("{name}.json"));
        if src.exists() && !file(name).exists() {
            let _ = std::fs::copy(&src, file(name));
        }
    }
    // Clipboard history: image entries point into the old folder; move those files along.
    let imgs = dir().join("clipboard-images");
    if let Ok(bytes) = std::fs::read(old.join("clipboard.json")) {
        if let Ok(mut list) = serde_json::from_slice::<Vec<serde_json::Value>>(&bytes) {
            let _ = std::fs::create_dir_all(&imgs);
            for it in list.iter_mut() {
                if let Some(p) = it.get("image").and_then(|x| x.as_str()).map(PathBuf::from) {
                    if let Some(name) = p.file_name() {
                        let dst = imgs.join(name);
                        if std::fs::copy(&p, &dst).is_ok() {
                            it["image"] = serde_json::Value::String(dst.to_string_lossy().into());
                        }
                    }
                }
                if let Some(o) = it.as_object_mut() {
                    o.remove("thumb");
                }
            }
            save("clipboard", &list);
        }
    }
    Some(if lost.is_empty() { "Imported your settings from Flare 1".into() } else { format!("Imported settings; re-enter: {}", lost.join(", ")) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ctrl_shift_v_is_left_to_apps() {
        assert!(!Settings::default().hotkeys.values().any(|h| h == "Control+Shift+V"));
        // Settings saved by an older version: the old default goes, the other hotkeys stay.
        let mut s = Settings::default();
        s.hotkeys.insert("clipboard-history".into(), "Control+Shift+V".into());
        let others = s.hotkeys.len() - 1;
        s.free_paste_plain();
        assert!(!s.hotkeys.contains_key("clipboard-history"));
        assert_eq!(s.hotkeys.len(), others);
        // Chosen on purpose later: kept, also after saving and loading.
        s.hotkeys.insert("clipboard-history".into(), "Control+Shift+V".into());
        let mut s: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        s.free_paste_plain();
        assert_eq!(s.hotkeys["clipboard-history"], "Control+Shift+V");
        // A different hotkey is never touched.
        let mut s = Settings::default();
        s.hotkeys.insert("clipboard-history".into(), "Control+Alt+V".into());
        s.free_paste_plain();
        assert_eq!(s.hotkeys["clipboard-history"], "Control+Alt+V");
    }
}
