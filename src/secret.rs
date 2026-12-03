//! API keys at rest: Windows DPAPI (tied to your Windows account), stored as "dpapi:<base64>".
//! Also reads Flare 1's Electron safeStorage values ("enc:<base64>", Chromium os_crypt v10) once, for migration.
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData};

fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        let ok = if protect {
            CryptProtectData(&input, windows::core::w!("Flare"), None, None, None, 0, &mut out)
        } else {
            CryptUnprotectData(&input, None, None, None, None, 0, &mut out)
        };
        ok.ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Some(v)
    }
}

pub fn protect(plain: &str) -> String {
    if plain.is_empty() {
        return String::new();
    }
    match dpapi(plain.as_bytes(), true) {
        Some(b) => format!("dpapi:{}", B64.encode(b)),
        None => String::new(), // never fall back to plain text
    }
}

pub fn reveal(stored: &str) -> String {
    if let Some(b) = stored.strip_prefix("dpapi:") {
        return B64.decode(b).ok().and_then(|b| dpapi(&b, false)).and_then(|v| String::from_utf8(v).ok()).unwrap_or_default();
    }
    if stored.starts_with("enc:") {
        return String::new();
    }
    stored.to_string()
}

pub fn chromium_key(local_state: &std::path::Path) -> Option<Vec<u8>> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(local_state).ok()?).ok()?;
    let enc = B64.decode(v["os_crypt"]["encrypted_key"].as_str()?).ok()?;
    let enc = enc.strip_prefix(b"DPAPI")?;
    dpapi(enc, false)
}

pub fn chromium_decrypt(key: &[u8], b64: &str) -> Option<String> {
    use aes_gcm::aead::{Aead, KeyInit};
    let data = B64.decode(b64).ok()?;
    let body = data.strip_prefix(b"v10")?;
    if body.len() < 12 + 16 {
        return None;
    }
    let cipher = aes_gcm::Aes256Gcm::new_from_slice(key).ok()?;
    let nonce = aes_gcm::Nonce::try_from(&body[..12]).ok()?;
    let plain = cipher.decrypt(&nonce, &body[12..]).ok()?;
    String::from_utf8(plain).ok()
}
