use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chacha20poly1305::aead::{Aead, KeyInit, Payload as AeadPayload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

pub const MAGIC: &[u8] = b"MOTH-PACK-1\n";
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;
/// The largest pack `open` reads; the download cap in `src-tauri/src/licence_net.rs` is the same, so a pack that imports by hand also downloads.
pub const MAX_PACK: usize = 12 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackImage {
    pub name: String,
    pub mime: String,
    pub data: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackContents {
    pub theme: String,
    pub css: String,
    pub spec: serde_json::Value,
    #[serde(default)]
    pub images: Vec<PackImage>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackError {
    NotAPack,
    BadKey,
    Wrong,
}

fn cipher(key: &str) -> Result<XChaCha20Poly1305, PackError> {
    let bytes = URL_SAFE_NO_PAD.decode(key.trim()).map_err(|_| PackError::BadKey)?;
    if bytes.len() != KEY_LEN {
        return Err(PackError::BadKey);
    }
    Ok(XChaCha20Poly1305::new(bytes.as_slice().into()))
}

pub fn seal(contents: &PackContents, key: &str, nonce: &[u8; NONCE_LEN]) -> Result<Vec<u8>, PackError> {
    let plain = serde_json::to_vec(contents).map_err(|_| PackError::Wrong)?;
    let sealed = cipher(key)?
        .encrypt(XNonce::from_slice(nonce), AeadPayload { msg: &plain, aad: contents.theme.as_bytes() })
        .map_err(|_| PackError::Wrong)?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + sealed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

pub fn open(bytes: &[u8], theme: &str, key: &str) -> Result<PackContents, PackError> {
    if bytes.len() > MAX_PACK || bytes.len() < MAGIC.len() + NONCE_LEN || !bytes.starts_with(MAGIC) {
        return Err(PackError::NotAPack);
    }
    let (nonce, body) = bytes[MAGIC.len()..].split_at(NONCE_LEN);
    let plain = cipher(key)?
        .decrypt(XNonce::from_slice(nonce), AeadPayload { msg: body, aad: theme.as_bytes() })
        .map_err(|_| PackError::Wrong)?;
    let contents: PackContents = serde_json::from_slice(&plain).map_err(|_| PackError::Wrong)?;
    if contents.theme != theme {
        return Err(PackError::Wrong);
    }
    Ok(contents)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(byte: u8) -> String {
        URL_SAFE_NO_PAD.encode([byte; KEY_LEN])
    }

    fn contents() -> PackContents {
        PackContents { theme: "void".into(), css: ":root{--a:1}".into(), spec: serde_json::json!({"id": "void"}), images: vec![PackImage { name: "still".into(), mime: "image/webp".into(), data: "AAAA".into() }] }
    }

    #[test]
    fn a_sealed_pack_opens_with_its_key_and_gives_back_everything() {
        let bytes = seal(&contents(), &key(7), &[1; NONCE_LEN]).unwrap();
        assert!(bytes.starts_with(MAGIC));
        assert!(!String::from_utf8_lossy(&bytes).contains("--a:1"));
        assert_eq!(open(&bytes, "void", &key(7)), Ok(contents()));
    }

    #[test]
    fn a_wrong_key_a_wrong_theme_and_a_flipped_byte_are_all_refused() {
        let mut bytes = seal(&contents(), &key(7), &[1; NONCE_LEN]).unwrap();
        assert_eq!(open(&bytes, "void", &key(8)), Err(PackError::Wrong));
        assert_eq!(open(&bytes, "arctic", &key(7)), Err(PackError::Wrong));
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        assert_eq!(open(&bytes, "void", &key(7)), Err(PackError::Wrong));
    }

    #[test]
    fn a_file_that_is_not_a_pack_or_a_malformed_key_is_told_apart() {
        assert_eq!(open(b"hello", "void", &key(7)), Err(PackError::NotAPack));
        let bytes = seal(&contents(), &key(7), &[1; NONCE_LEN]).unwrap();
        assert_eq!(open(&bytes, "void", "short"), Err(PackError::BadKey));
        assert_eq!(open(&bytes[..MAGIC.len() + 5], "void", &key(7)), Err(PackError::NotAPack));
    }
}
