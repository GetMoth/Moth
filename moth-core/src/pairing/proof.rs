use sha2::{Digest, Sha256};

use super::exchange::Role;
use crate::events::chunk::SyncKey;

pub const PROOF_NONCE_LEN: usize = 16;
const BLOCK: usize = 64;
const SUBKEY_LABEL: &[u8] = b"moth-pair-known-subkey-v2";
const PROOF_LABEL: &[u8] = b"moth-pair-known-proof-v2";

/// HMAC-SHA256 (RFC 2104) from the hash this crate already uses.
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; BLOCK];
    if key.len() > BLOCK {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    inner.update(message);
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

fn equal(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.is_ascii() {
        return None;
    }
    text.as_bytes().chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()).collect()
}

pub fn nonce_hex(bytes: &[u8; PROOF_NONCE_LEN]) -> String {
    hex(bytes)
}

/// Everything one pairing session fixes before the devices prove a shared key: the channel binding and both sides' ids and fresh nonces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    binding: [u8; 32],
    offerer_device: String,
    offerer_nonce: String,
    joiner_device: String,
    joiner_nonce: String,
}

impl Transcript {
    /// `me` and `peer` are (device id, nonce); `role` is this device's role.
    pub fn new(binding: [u8; 32], role: Role, me: (&str, &str), peer: (&str, &str)) -> Self {
        let (o, j) = match role {
            Role::Offerer => (me, peer),
            Role::Joiner => (peer, me),
        };
        Self { binding, offerer_device: o.0.into(), offerer_nonce: o.1.into(), joiner_device: j.0.into(), joiner_nonce: j.1.into() }
    }

    fn message(&self, sender: Role) -> Vec<u8> {
        let mut out = PROOF_LABEL.to_vec();
        out.push(match sender {
            Role::Offerer => 1,
            Role::Joiner => 2,
        });
        out.extend_from_slice(&self.binding);
        for field in [&self.offerer_device, &self.offerer_nonce, &self.joiner_device, &self.joiner_nonce] {
            out.extend_from_slice(&(field.len() as u32).to_be_bytes());
            out.extend_from_slice(field.as_bytes());
        }
        out
    }

    fn subkey(key: &SyncKey) -> [u8; 32] {
        hmac_sha256(key.as_bytes(), SUBKEY_LABEL)
    }

    /// The proof `sender` gives that it holds `key`, as hex.
    pub fn proof(&self, key: &SyncKey, sender: Role) -> String {
        hex(&hmac_sha256(&Self::subkey(key), &self.message(sender)))
    }

    /// Checks, in constant time, that the other side (`sender`) proved the same key.
    pub fn verify(&self, key: &SyncKey, sender: Role, proof: &str) -> bool {
        let Some(given) = unhex(proof) else { return false };
        equal(&hmac_sha256(&Self::subkey(key), &self.message(sender)), &given)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> SyncKey {
        SyncKey::from_bytes([n; 32])
    }

    fn pair(binding: [u8; 32]) -> (Transcript, Transcript) {
        (Transcript::new(binding, Role::Offerer, ("dev-a", "aa11"), ("dev-b", "bb22")), Transcript::new(binding, Role::Joiner, ("dev-b", "bb22"), ("dev-a", "aa11")))
    }

    #[test]
    fn hmac_matches_the_rfc_4231_vectors() {
        assert_eq!(hex(&hmac_sha256(&[0x0b; 20], b"Hi There")), "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7");
        assert_eq!(hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        assert_eq!(hex(&hmac_sha256(&[0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First")), "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54");
    }

    #[test]
    fn the_same_key_proves_both_ways() {
        let (a, b) = pair([7; 32]);
        assert!(b.verify(&key(1), Role::Offerer, &a.proof(&key(1), Role::Offerer)));
        assert!(a.verify(&key(1), Role::Joiner, &b.proof(&key(1), Role::Joiner)));
    }

    #[test]
    fn a_different_key_does_not_verify() {
        let (a, b) = pair([7; 32]);
        assert!(!b.verify(&key(2), Role::Offerer, &a.proof(&key(1), Role::Offerer)));
    }

    #[test]
    fn a_proof_reflected_back_to_its_sender_fails() {
        let (a, _) = pair([7; 32]);
        let mine = a.proof(&key(1), Role::Offerer);
        assert!(!a.verify(&key(1), Role::Joiner, &mine));
    }

    #[test]
    fn a_proof_from_another_session_fails() {
        let (a, _) = pair([7; 32]);
        let (_, b2) = pair([8; 32]);
        assert!(!b2.verify(&key(1), Role::Offerer, &a.proof(&key(1), Role::Offerer)));
        let other_nonce = Transcript::new([7; 32], Role::Joiner, ("dev-b", "bb22"), ("dev-a", "cc33"));
        assert!(!other_nonce.verify(&key(1), Role::Offerer, &a.proof(&key(1), Role::Offerer)));
    }

    #[test]
    fn a_changed_device_id_or_proof_fails() {
        let (a, _) = pair([7; 32]);
        let proof = a.proof(&key(1), Role::Offerer);
        let wrong_device = Transcript::new([7; 32], Role::Joiner, ("dev-b", "bb22"), ("dev-x", "aa11"));
        assert!(!wrong_device.verify(&key(1), Role::Offerer, &proof));
        let (_, b) = pair([7; 32]);
        let flipped = format!("{}{}", if proof.starts_with('0') { "1" } else { "0" }, &proof[1..]);
        assert!(!b.verify(&key(1), Role::Offerer, &flipped));
        assert!(!b.verify(&key(1), Role::Offerer, &proof[..62]));
        assert!(!b.verify(&key(1), Role::Offerer, "not hex"));
        assert!(!b.verify(&key(1), Role::Offerer, ""));
    }

    #[test]
    fn the_proof_does_not_show_a_stable_value_across_sessions() {
        let (a, _) = pair([7; 32]);
        let (a2, _) = pair([9; 32]);
        assert_ne!(a.proof(&key(1), Role::Offerer), a2.proof(&key(1), Role::Offerer));
    }
}
