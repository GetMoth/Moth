use chacha20poly1305::aead::{Aead, KeyInit, Payload as AeadPayload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use super::ids::DeviceId;
use super::log::Event;

pub const FORMAT: u8 = 1;
pub const NONCE_LEN: usize = 24;
pub const MAX_CHUNK_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_EVENTS: usize = 50_000;
const MAGIC: &[u8; 4] = b"MCH1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChunkError {
    TooBig,
    NotAChunk,
    Format(u8),
    Decrypt,
    Corrupt(String),
    WrongDevice,
    OutOfRange,
    TooMany,
    BadCode,
}

impl std::fmt::Display for ChunkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooBig => write!(f, "chunk is too big"),
            Self::NotAChunk => write!(f, "not a Moth chunk"),
            Self::Format(v) => write!(f, "chunk format {v} is newer than this app understands"),
            Self::Decrypt => write!(f, "chunk could not be decrypted with this key"),
            Self::Corrupt(why) => write!(f, "chunk is damaged: {why}"),
            Self::WrongDevice => write!(f, "chunk holds events of another device"),
            Self::OutOfRange => write!(f, "chunk holds events outside its sequence range"),
            Self::TooMany => write!(f, "chunk holds too many events"),
            Self::BadCode => write!(f, "that is not a sync code"),
        }
    }
}

impl std::error::Error for ChunkError {}

/// The key every paired device shares. Kept out of `Debug` output.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncKey([u8; 32]);

impl std::fmt::Debug for SyncKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SyncKey(..)")
    }
}

impl SyncKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Sixteen hex digits that name this key without revealing it: the tag of a fixed message sealed
    /// under the key. A device that adopts another code gets a new one.
    pub fn fingerprint(&self) -> String {
        let cipher = XChaCha20Poly1305::new(self.0.as_slice().into());
        let tag = cipher.encrypt(XNonce::from_slice(&[0xFF; NONCE_LEN]), AeadPayload { msg: b"", aad: b"moth key fingerprint" }).unwrap_or_default();
        tag.iter().take(8).map(|b| format!("{b:02x}")).collect()
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Eight groups of eight hex digits, for typing or a QR code.
    pub fn to_code(&self) -> String {
        let hex: String = self.0.iter().map(|b| format!("{b:02x}")).collect();
        hex.as_bytes().chunks(8).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-")
    }

    pub fn from_code(code: &str) -> Result<Self, ChunkError> {
        let digits: Vec<u8> = code.bytes().filter(|b| !matches!(b, b'-' | b' ')).map(|b| b.to_ascii_lowercase()).collect();
        if digits.len() != 64 {
            return Err(ChunkError::BadCode);
        }
        let mut out = [0u8; 32];
        for (i, pair) in digits.chunks(2).enumerate() {
            let hi = (pair[0] as char).to_digit(16).ok_or(ChunkError::BadCode)?;
            let lo = (pair[1] as char).to_digit(16).ok_or(ChunkError::BadCode)?;
            out[i] = (hi * 16 + lo) as u8;
        }
        Ok(Self(out))
    }
}

/// What one device wrote in one chunk: its own events with sequence numbers in `first..=last`.
#[derive(Debug, Clone, PartialEq)]
pub struct Chunk {
    pub device: DeviceId,
    pub first: u64,
    pub last: u64,
    pub events: Vec<Event>,
}

pub fn chunk_name(first: u64, last: u64) -> String {
    format!("chunk-{first:012}-{last:012}")
}

/// The range a chunk file name stands for; anything else (a temp file, a stray file) is `None`.
pub fn parse_chunk_name(name: &str) -> Option<(u64, u64)> {
    let rest = name.strip_prefix("chunk-")?;
    let (a, b) = rest.split_once('-')?;
    if a.len() != 12 || b.len() != 12 || !a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (first, last) = (a.parse().ok()?, b.parse().ok()?);
    (first <= last).then_some((first, last))
}

fn aad(device: &DeviceId, first: u64, last: u64) -> Vec<u8> {
    format!("moth-chunk-{FORMAT}|{}|{first}|{last}", device.as_str()).into_bytes()
}

/// Encrypts the events (all of `device`, sequence numbers within `first..=last`). The nonce must be
/// fresh random bytes for every chunk; the device and range are authenticated, so a chunk renamed or
/// moved to another device's folder does not open.
pub fn seal(key: &SyncKey, nonce: [u8; NONCE_LEN], device: &DeviceId, first: u64, last: u64, events: &[Event]) -> Result<Vec<u8>, ChunkError> {
    if events.len() > MAX_EVENTS {
        return Err(ChunkError::TooMany);
    }
    check(device, first, last, events)?;
    let mut plain = Vec::new();
    for e in events {
        serde_json::to_writer(&mut plain, e).map_err(|e| ChunkError::Corrupt(e.to_string()))?;
        plain.push(b'\n');
    }
    let cipher = XChaCha20Poly1305::new(key.0.as_slice().into());
    let sealed = cipher.encrypt(XNonce::from_slice(&nonce), AeadPayload { msg: &plain, aad: &aad(device, first, last) }).map_err(|_| ChunkError::Decrypt)?;
    let mut out = Vec::with_capacity(MAGIC.len() + 1 + NONCE_LEN + sealed.len());
    out.extend_from_slice(MAGIC);
    out.push(FORMAT);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    if out.len() > MAX_CHUNK_BYTES {
        return Err(ChunkError::TooBig);
    }
    Ok(out)
}

fn check(device: &DeviceId, first: u64, last: u64, events: &[Event]) -> Result<(), ChunkError> {
    let mut previous: Option<u64> = None;
    for e in events {
        if &e.id.device != device {
            return Err(ChunkError::WrongDevice);
        }
        if e.id.seq < first || e.id.seq > last || previous.is_some_and(|p| e.id.seq <= p) {
            return Err(ChunkError::OutOfRange);
        }
        previous = Some(e.id.seq);
    }
    Ok(())
}

/// Decrypts and validates a chunk read from `device`'s folder under the name for `first..=last`.
/// Nothing in it is trusted: size, format, authentication, every event's device and range are checked.
pub fn open(key: &SyncKey, device: &DeviceId, first: u64, last: u64, bytes: &[u8]) -> Result<Chunk, ChunkError> {
    if bytes.len() > MAX_CHUNK_BYTES {
        return Err(ChunkError::TooBig);
    }
    if bytes.len() < MAGIC.len() + 1 + NONCE_LEN || &bytes[..MAGIC.len()] != MAGIC {
        return Err(ChunkError::NotAChunk);
    }
    let format = bytes[MAGIC.len()];
    if format != FORMAT {
        return Err(ChunkError::Format(format));
    }
    let nonce = &bytes[MAGIC.len() + 1..MAGIC.len() + 1 + NONCE_LEN];
    let body = &bytes[MAGIC.len() + 1 + NONCE_LEN..];
    let cipher = XChaCha20Poly1305::new(key.0.as_slice().into());
    let plain = cipher.decrypt(XNonce::from_slice(nonce), AeadPayload { msg: body, aad: &aad(device, first, last) }).map_err(|_| ChunkError::Decrypt)?;
    let mut events = Vec::new();
    for line in plain.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        if events.len() >= MAX_EVENTS {
            return Err(ChunkError::TooMany);
        }
        events.push(serde_json::from_slice::<Event>(line).map_err(|e| ChunkError::Corrupt(e.to_string()))?);
    }
    check(device, first, last, &events)?;
    Ok(Chunk { device: device.clone(), first, last, events })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{Attribution, Fact, Payload, Precision, Source, Writer};
    use serde_json::json;

    fn dev(s: &str) -> DeviceId {
        DeviceId::new(s).unwrap()
    }

    fn key(n: u8) -> SyncKey {
        SyncKey::from_bytes([n; 32])
    }

    fn events(device: &str, count: usize) -> Vec<Event> {
        let mut w = Writer::new(dev(device), 1_000);
        (0..count)
            .map(|i| {
                let fact = Fact::Set { key: format!("k{i}"), value: json!(i) };
                w.write(1_000 + i as u64, Source::User, Precision::Measured, Attribution::Exact, Payload::Fact(fact)).unwrap()
            })
            .collect()
    }

    fn last_seq(events: &[Event]) -> u64 {
        events.last().unwrap().id.seq
    }

    #[test]
    fn round_trips() {
        let evs = events("pc", 5);
        let (a, b) = (evs[0].id.seq, last_seq(&evs));
        let bytes = seal(&key(1), [7; NONCE_LEN], &dev("pc"), a, b, &evs).unwrap();
        let chunk = open(&key(1), &dev("pc"), a, b, &bytes).unwrap();
        assert_eq!(chunk.events, evs);
    }

    #[test]
    fn wrong_key_device_or_range_does_not_open() {
        let evs = events("pc", 3);
        let (a, b) = (evs[0].id.seq, last_seq(&evs));
        let bytes = seal(&key(1), [7; NONCE_LEN], &dev("pc"), a, b, &evs).unwrap();
        assert_eq!(open(&key(2), &dev("pc"), a, b, &bytes), Err(ChunkError::Decrypt));
        assert_eq!(open(&key(1), &dev("phone"), a, b, &bytes), Err(ChunkError::Decrypt));
        assert_eq!(open(&key(1), &dev("pc"), a, b + 1, &bytes), Err(ChunkError::Decrypt));
    }

    #[test]
    fn tampering_is_detected() {
        let evs = events("pc", 3);
        let (a, b) = (evs[0].id.seq, last_seq(&evs));
        let mut bytes = seal(&key(1), [7; NONCE_LEN], &dev("pc"), a, b, &evs).unwrap();
        let n = bytes.len();
        bytes[n - 20] ^= 1;
        assert_eq!(open(&key(1), &dev("pc"), a, b, &bytes), Err(ChunkError::Decrypt));
    }

    #[test]
    fn garbage_and_newer_formats_are_refused() {
        assert_eq!(open(&key(1), &dev("pc"), 1, 1, b"hello"), Err(ChunkError::NotAChunk));
        let evs = events("pc", 1);
        let mut bytes = seal(&key(1), [7; NONCE_LEN], &dev("pc"), 1, 1, &evs).unwrap();
        bytes[4] = FORMAT + 1;
        assert_eq!(open(&key(1), &dev("pc"), 1, 1, &bytes), Err(ChunkError::Format(FORMAT + 1)));
        assert_eq!(open(&key(1), &dev("pc"), 1, 1, &vec![0; MAX_CHUNK_BYTES + 1]), Err(ChunkError::TooBig));
    }

    #[test]
    fn a_key_has_a_stable_fingerprint_that_is_not_the_key() {
        let (a, b) = (key(1), key(2));
        assert_eq!(a.fingerprint(), key(1).fingerprint());
        assert_ne!(a.fingerprint(), b.fingerprint());
        assert_eq!(a.fingerprint().len(), 16);
        assert!(!a.to_code().replace('-', "").contains(&a.fingerprint()));
    }

    #[test]
    fn seal_refuses_foreign_or_out_of_range_events() {
        let evs = events("pc", 3);
        assert_eq!(seal(&key(1), [0; NONCE_LEN], &dev("phone"), 1, 3, &evs), Err(ChunkError::WrongDevice));
        assert_eq!(seal(&key(1), [0; NONCE_LEN], &dev("pc"), 1, 2, &evs), Err(ChunkError::OutOfRange));
        let mut reversed = evs.clone();
        reversed.reverse();
        assert_eq!(seal(&key(1), [0; NONCE_LEN], &dev("pc"), 1, 3, &reversed), Err(ChunkError::OutOfRange));
    }

    #[test]
    fn unknown_kinds_survive() {
        let mut w = Writer::new(dev("pc"), 1_000);
        let e = w.write(1_000, Source::User, Precision::Measured, Attribution::Exact, Payload::Unknown { kind: "future".into(), data: json!({"a": 1}) }).unwrap();
        let bytes = seal(&key(1), [3; NONCE_LEN], &dev("pc"), 1, 1, std::slice::from_ref(&e)).unwrap();
        assert_eq!(open(&key(1), &dev("pc"), 1, 1, &bytes).unwrap().events, vec![e]);
    }

    #[test]
    fn names_round_trip_and_reject_strays() {
        assert_eq!(chunk_name(1, 40), "chunk-000000000001-000000000040");
        assert_eq!(parse_chunk_name("chunk-000000000001-000000000040"), Some((1, 40)));
        for bad in ["chunk-1-40", "chunk-000000000040-000000000001", "chunk-000000000001-000000000040.tmp", "x", "chunk-00000000000a-000000000040"] {
            assert_eq!(parse_chunk_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn codes_round_trip() {
        let k = SyncKey::from_bytes(std::array::from_fn(|i| i as u8 * 7));
        let code = k.to_code();
        assert_eq!(code.matches('-').count(), 7);
        assert_eq!(SyncKey::from_code(&code).unwrap(), k);
        assert_eq!(SyncKey::from_code(&code.to_uppercase()).unwrap(), k);
        assert_eq!(SyncKey::from_code("abc"), Err(ChunkError::BadCode));
        assert_eq!(format!("{k:?}"), "SyncKey(..)");
    }
}
