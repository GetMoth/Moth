use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chacha20poly1305::aead::{Aead, KeyInit, Payload as AeadPayload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey, SIGNATURE_LENGTH};
use serde::{Deserialize, Serialize};

const PREFIX: &[u8] = b"MOTH-PACK-";
pub const VERSION: u32 = 2;
pub const MAGIC: &[u8] = b"MOTH-PACK-2\n";
/// The key every pack's signature is checked against; its seed is only on Moth's own machine (`moth-core/examples/theme_tool.rs packpublic`).
pub const PUBLIC_KEY: [u8; 32] = [0x8b, 0x36, 0x07, 0x5c, 0x6e, 0x54, 0x17, 0x7c, 0xd3, 0xe4, 0xb9, 0x05, 0x96, 0x4d, 0x93, 0xce, 0x6c, 0x5f, 0x4d, 0x41, 0x9e, 0x71, 0xc2, 0xb3, 0x1c, 0xc9, 0xc2, 0xfb, 0x85, 0xdb, 0x10, 0xce];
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
    /// The theme's `effect.js`, run only inside the sandboxed effect worker (`app/public/fx-frame.html`).
    #[serde(default)]
    pub effect: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackError {
    NotAPack,
    /// A format-1 pack: unsigned, from before 0.1.5.
    Outdated,
    /// A format this app does not know yet.
    Newer,
    /// The signature is missing or does not match Moth's pack key.
    Unverified,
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

/// The format number in a pack's first line (`MOTH-PACK-<n>`).
pub fn version(bytes: &[u8]) -> Option<u32> {
    let rest = bytes.strip_prefix(PREFIX)?;
    let end = rest.iter().take(10).position(|&b| b == b'\n')?;
    std::str::from_utf8(&rest[..end]).ok()?.parse().ok().filter(|&n| n > 0)
}

pub fn seal(contents: &PackContents, key: &str, nonce: &[u8; NONCE_LEN], seed: &[u8; 32]) -> Result<Vec<u8>, PackError> {
    let plain = serde_json::to_vec(contents).map_err(|_| PackError::Wrong)?;
    let sealed = cipher(key)?
        .encrypt(XNonce::from_slice(nonce), AeadPayload { msg: &plain, aad: contents.theme.as_bytes() })
        .map_err(|_| PackError::Wrong)?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + sealed.len() + SIGNATURE_LENGTH);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(nonce);
    out.extend_from_slice(&sealed);
    let signature = SigningKey::from_bytes(seed).sign(&out);
    out.extend_from_slice(&signature.to_bytes());
    Ok(out)
}

/// Opens a pack: the format line first, then the signature over everything before it, and only then the decryption with the theme key.
pub fn open(bytes: &[u8], theme: &str, key: &str, public: &[u8; 32]) -> Result<PackContents, PackError> {
    if bytes.len() > MAX_PACK {
        return Err(PackError::NotAPack);
    }
    match version(bytes) {
        Some(VERSION) => {}
        Some(1) => return Err(PackError::Outdated),
        Some(n) if n > VERSION => return Err(PackError::Newer),
        _ => return Err(PackError::NotAPack),
    }
    if bytes.len() < MAGIC.len() + NONCE_LEN + SIGNATURE_LENGTH {
        return Err(PackError::Unverified);
    }
    let (signed, signature) = bytes.split_at(bytes.len() - SIGNATURE_LENGTH);
    let signature = Signature::from_slice(signature).map_err(|_| PackError::Unverified)?;
    VerifyingKey::from_bytes(public).and_then(|k| k.verify_strict(signed, &signature)).map_err(|_| PackError::Unverified)?;
    let (nonce, body) = signed[MAGIC.len()..].split_at(NONCE_LEN);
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

    const SEED: [u8; 32] = [11; 32];

    fn public() -> [u8; 32] {
        SigningKey::from_bytes(&SEED).verifying_key().to_bytes()
    }

    fn key(byte: u8) -> String {
        URL_SAFE_NO_PAD.encode([byte; KEY_LEN])
    }

    fn contents() -> PackContents {
        PackContents {
            theme: "void".into(),
            css: ":root{--a:1}".into(),
            spec: serde_json::json!({"id": "void"}),
            images: vec![PackImage { name: "still".into(), mime: "image/webp".into(), data: "AAAA".into() }],
            effect: Some("self.onmessage = () => {};".into()),
        }
    }

    fn sealed() -> Vec<u8> {
        seal(&contents(), &key(7), &[1; NONCE_LEN], &SEED).unwrap()
    }

    #[test]
    fn a_signed_pack_opens_with_its_key_and_gives_back_everything_with_its_effect() {
        let bytes = sealed();
        assert_eq!(version(&bytes), Some(2));
        assert!(!String::from_utf8_lossy(&bytes).contains("--a:1"));
        assert_eq!(open(&bytes, "void", &key(7), &public()), Ok(contents()));
    }

    #[test]
    fn a_flipped_byte_anywhere_or_another_signer_is_refused_before_the_key_is_tried() {
        let bytes = sealed();
        for at in [MAGIC.len() + 3, bytes.len() / 2, bytes.len() - 1] {
            let mut flipped = bytes.clone();
            flipped[at] ^= 1;
            assert_eq!(open(&flipped, "void", "not even a key", &public()), Err(PackError::Unverified), "byte {at}");
        }
        let other = seal(&contents(), &key(7), &[1; NONCE_LEN], &[12; 32]).unwrap();
        assert_eq!(open(&other, "void", &key(7), &public()), Err(PackError::Unverified));
        assert_eq!(open(&bytes[..MAGIC.len() + 5], "void", &key(7), &public()), Err(PackError::Unverified));
    }

    #[test]
    fn an_old_a_newer_and_a_foreign_file_each_say_what_they_are() {
        let mut v1 = b"MOTH-PACK-1\n".to_vec();
        v1.extend_from_slice(&[0; 80]);
        assert_eq!(open(&v1, "void", &key(7), &public()), Err(PackError::Outdated));
        let mut v3 = sealed();
        v3[MAGIC.len() - 2] = b'3';
        assert_eq!(open(&v3, "void", &key(7), &public()), Err(PackError::Newer));
        assert_eq!(open(b"hello", "void", &key(7), &public()), Err(PackError::NotAPack));
    }

    #[test]
    fn a_wrong_key_or_theme_is_refused_after_a_good_signature() {
        let bytes = sealed();
        assert_eq!(open(&bytes, "void", &key(8), &public()), Err(PackError::Wrong));
        assert_eq!(open(&bytes, "arctic", &key(7), &public()), Err(PackError::Wrong));
        assert_eq!(open(&bytes, "void", "short", &public()), Err(PackError::BadKey));
    }

    #[test]
    fn the_compiled_in_pack_key_is_a_usable_public_key() {
        assert!(VerifyingKey::from_bytes(&PUBLIC_KEY).is_ok_and(|k| !k.is_weak()));
    }
}
