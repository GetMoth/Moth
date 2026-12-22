//! Sync between paired devices on different versions of Moth (A46 with A02): the level each device says it
//! speaks, which side has to update, and the calm notice both devices show. Pure: the caller passes what the
//! peers advertised, the manifest's floor and whether an update can be installed here.
//!
//! The rule: a peer can read what this device writes when its sync version is at least this build's
//! `MIN_READER` (and the manifest's `min_sync_version`, when this build meets it). Nobody is refused for being
//! older: what cannot be read waits (a newer chunk format pauses only that device, unknown values stay
//! unapplied, unknown fields pass through; A02, A17), so skew never damages data. It is only told.
//! Rationale in SYNC_SPEC.md ("Version skew") and src-tauri/README.md ("Sync compatibility").

use std::collections::BTreeMap;

use chacha20poly1305::aead::{Aead, KeyInit, Payload as AeadPayload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

use crate::events::chunk::{SyncKey, NONCE_LEN};
use crate::events::lan::MAX_DEVICES;
use crate::events::DeviceId;
use crate::i18n::{tr, tr_plural, tr_with, Lang};

/// The sync version this build speaks: it reads every chunk format and event schema up to this number.
/// A chunk format bump raises it too (a test keeps `chunk::FORMAT <= SYNC_VERSION`).
pub const SYNC_VERSION: u32 = crate::events::CURRENT_SCHEMA;
/// The oldest sync version that reads everything this build writes. Raise it in the release whose writer starts
/// writing what older builds cannot read (a new chunk format, keyed set values once `WRITE_KEYED` flips, an event
/// shape older builds would misapply), never earlier: readers ship one release before writers (A02).
pub const MIN_READER: u32 = 1;
/// What a device that never said is taken to speak: every build before the advert spoke sync 1.
pub const BASELINE: SyncLevel = SyncLevel { version: 1, min_reader: 1 };

const _: () = assert!(MIN_READER >= 1 && MIN_READER <= SYNC_VERSION);

/// What a device says about the sync it speaks: carried in the LAN hello (`sync`) and in the sealed `moth-about`
/// file in its folder of a shared folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncLevel {
    /// The newest sync version it reads.
    pub version: u32,
    /// The oldest sync version that reads what it writes.
    pub min_reader: u32,
}

impl SyncLevel {
    pub const THIS_BUILD: SyncLevel = SyncLevel { version: SYNC_VERSION, min_reader: MIN_READER };

    /// Both at least 1 and needing no reader newer than itself; anything else is ignored as unsaid.
    pub fn sound(self) -> bool {
        self.min_reader >= 1 && self.min_reader <= self.version
    }
}

/// One paired device as the caller knows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeerSync {
    pub name: String,
    /// What it last advertised; none when it never did (an older build) or the advert was unsound.
    pub level: Option<SyncLevel>,
    /// A chunk it wrote was in a format this build cannot open (`ChunkError::Format`), not yet cleared.
    pub unreadable_format: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Compat {
    #[default]
    InStep,
    /// The peer writes what this build cannot read: update Moth here.
    UpdateThis,
    /// This build writes what the peer cannot read: update Moth there.
    UpdatePeer,
}

/// Whether this build is below the manifest's floor.
pub fn below_floor(this: SyncLevel, floor: Option<u32>) -> bool {
    floor.is_some_and(|f| this.version < f)
}

/// Who has to update for this device and `peer` to read each other. The floor counts for peers only once this
/// build meets it (a build below it has its own notice).
pub fn judge(this: SyncLevel, floor: Option<u32>, peer: &PeerSync) -> Compat {
    let theirs = peer.level.filter(|l| l.sound()).unwrap_or(BASELINE);
    if peer.unreadable_format || theirs.min_reader > this.version {
        return Compat::UpdateThis;
    }
    let need = this.min_reader.max(floor.filter(|f| *f <= this.version).unwrap_or(0));
    if theirs.version < need {
        Compat::UpdatePeer
    } else {
        Compat::InStep
    }
}

/// The strip under the top bar while versions differ. It has no dismiss and goes when the versions match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncStrip {
    pub text: String,
    pub sub: String,
    /// "Update Moth", only on the device that has to update and only when it can update from here.
    pub action: Option<String>,
    /// This device is the one to update (false: another device is).
    pub update_here: bool,
}

/// The notice for this device: its own update first (it is the one the person can act on here), then the
/// devices that have to update. `can_update_here` is whether Settings offers the Update button now.
pub fn strip(lang: Lang, this: SyncLevel, floor: Option<u32>, peers: &[PeerSync], can_update_here: bool) -> Option<SyncStrip> {
    let of = |want: Compat| peers.iter().filter(move |p| judge(this, floor, p) == want).map(|p| p.name.trim()).collect::<Vec<_>>();
    let newer = of(Compat::UpdateThis);
    if below_floor(this, floor) || !newer.is_empty() {
        let text = match newer.as_slice() {
            [one] if !one.is_empty() => tr_with(lang, "Update Moth to keep syncing with {}", &[one]),
            _ => tr(lang, "Update Moth to keep syncing with your other devices"),
        };
        return Some(SyncStrip { text, sub: tr(lang, "Nothing is lost. What this Moth can't read yet waits until it's updated."), action: can_update_here.then(|| tr(lang, "Update Moth")), update_here: true });
    }
    let older = of(Compat::UpdatePeer);
    let (text, sub) = match older.as_slice() {
        [] => return None,
        [one] if !one.is_empty() => (tr_with(lang, "{} needs an update", &[one]), tr(lang, "Update Moth on that device to keep syncing with it.")),
        several => (tr_plural(lang, several.len() as i64, "{} device needs an update", "{} devices need an update"), tr(lang, "Update Moth on those devices to keep syncing with them.")),
    };
    Some(SyncStrip { text, sub, action: None, update_here: false })
}

/// The name of a device's advert file in its folder of a shared folder. Not a chunk name, so every build's
/// chunk listing skips it.
pub const ABOUT_FILE: &str = "moth-about";
const ABOUT_MAGIC: &[u8; 4] = b"MAB1";
/// An advert larger than this is not read.
pub const MAX_ABOUT_BYTES: usize = 4 * 1024;

fn about_aad(device: &DeviceId) -> Vec<u8> {
    format!("moth-about-1|{}", device.as_str()).into_bytes()
}

/// Seals `level` for `device`'s folder under the sync key, like a chunk: storage sees only ciphertext, and the
/// device is authenticated, so an advert copied into another device's folder does not open.
pub fn seal_about(key: &SyncKey, nonce: [u8; NONCE_LEN], device: &DeviceId, level: SyncLevel) -> Vec<u8> {
    let plain = serde_json::to_vec(&level).unwrap_or_default();
    let cipher = XChaCha20Poly1305::new(key.as_bytes().as_slice().into());
    let sealed = cipher.encrypt(XNonce::from_slice(&nonce), AeadPayload { msg: &plain, aad: &about_aad(device) }).unwrap_or_default();
    let mut out = Vec::with_capacity(ABOUT_MAGIC.len() + NONCE_LEN + sealed.len());
    out.extend_from_slice(ABOUT_MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    out
}

/// Opens an advert read from `device`'s folder; anything that is not a sound advert of that device under this
/// key is `None` (taken as unsaid). Unknown fields a newer build adds are ignored.
pub fn open_about(key: &SyncKey, device: &DeviceId, bytes: &[u8]) -> Option<SyncLevel> {
    if bytes.len() > MAX_ABOUT_BYTES || bytes.len() < ABOUT_MAGIC.len() + NONCE_LEN || &bytes[..ABOUT_MAGIC.len()] != ABOUT_MAGIC {
        return None;
    }
    let nonce = &bytes[ABOUT_MAGIC.len()..ABOUT_MAGIC.len() + NONCE_LEN];
    let cipher = XChaCha20Poly1305::new(key.as_bytes().as_slice().into());
    let plain = cipher.decrypt(XNonce::from_slice(nonce), AeadPayload { msg: &bytes[ABOUT_MAGIC.len() + NONCE_LEN..], aad: &about_aad(device) }).ok()?;
    serde_json::from_slice::<SyncLevel>(&plain).ok().filter(|l| l.sound())
}

/// The name of a device's held-vector receipt in its folder of a shared folder. Not a chunk name, so every build's
/// chunk listing skips it.
pub const HELD_FILE: &str = "moth-held";
const HELD_MAGIC: &[u8; 4] = b"MHD1";
/// A held receipt larger than this is not read.
pub const MAX_HELD_BYTES: usize = 64 * 1024;

fn held_aad(device: &DeviceId) -> Vec<u8> {
    format!("moth-held-1|{}", device.as_str()).into_bytes()
}

#[derive(Serialize, Deserialize)]
struct HeldBody {
    held: BTreeMap<String, u64>,
}

/// Seals the highest sequence numbers `device` holds for its folder under the sync key, like `moth-about`:
/// storage sees only ciphertext, and the device id is authenticated so a receipt copied into another device's
/// folder does not open.
pub fn seal_held(key: &SyncKey, nonce: [u8; NONCE_LEN], device: &DeviceId, held: &BTreeMap<String, u64>) -> Vec<u8> {
    let plain = serde_json::to_vec(&HeldBody { held: held.clone() }).unwrap_or_default();
    let cipher = XChaCha20Poly1305::new(key.as_bytes().as_slice().into());
    let sealed = cipher.encrypt(XNonce::from_slice(&nonce), AeadPayload { msg: &plain, aad: &held_aad(device) }).unwrap_or_default();
    let mut out = Vec::with_capacity(HELD_MAGIC.len() + NONCE_LEN + sealed.len());
    out.extend_from_slice(HELD_MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    out
}

/// Opens a held-vector receipt read from `device`'s folder; anything that is not a valid receipt of that device
/// under this key is `None`. Unknown fields a newer build adds are ignored.
pub fn open_held(key: &SyncKey, device: &DeviceId, bytes: &[u8]) -> Option<BTreeMap<String, u64>> {
    if bytes.len() > MAX_HELD_BYTES || bytes.len() < HELD_MAGIC.len() + NONCE_LEN || &bytes[..HELD_MAGIC.len()] != HELD_MAGIC {
        return None;
    }
    let nonce = &bytes[HELD_MAGIC.len()..HELD_MAGIC.len() + NONCE_LEN];
    let cipher = XChaCha20Poly1305::new(key.as_bytes().as_slice().into());
    let plain = cipher.decrypt(XNonce::from_slice(nonce), AeadPayload { msg: &bytes[HELD_MAGIC.len() + NONCE_LEN..], aad: &held_aad(device) }).ok()?;
    let body: HeldBody = serde_json::from_slice(&plain).ok()?;
    if body.held.len() > MAX_DEVICES || !body.held.keys().all(|k| DeviceId::new(k).is_ok()) {
        return None;
    }
    Some(body.held)
}

#[cfg(test)]
mod tests {
    use super::*;

    const THIS: SyncLevel = SyncLevel { version: 3, min_reader: 2 };

    fn peer(name: &str, level: Option<(u32, u32)>) -> PeerSync {
        PeerSync { name: name.into(), level: level.map(|(version, min_reader)| SyncLevel { version, min_reader }), unreadable_format: false }
    }

    #[test]
    fn a_peer_is_in_step_when_each_reads_what_the_other_writes() {
        assert_eq!(judge(THIS, None, &peer("Deck", Some((3, 2)))), Compat::InStep);
        assert_eq!(judge(THIS, None, &peer("Deck", Some((2, 1)))), Compat::InStep, "older but still reads what this writes");
        assert_eq!(judge(THIS, None, &peer("Deck", Some((5, 3)))), Compat::InStep, "newer but still writes what this reads");
    }

    #[test]
    fn the_side_that_cannot_read_the_other_is_the_one_to_update() {
        assert_eq!(judge(THIS, None, &peer("Deck", Some((1, 1)))), Compat::UpdatePeer);
        assert_eq!(judge(THIS, None, &peer("Deck", Some((5, 4)))), Compat::UpdateThis);
        let unreadable = PeerSync { unreadable_format: true, ..peer("Deck", Some((3, 2))) };
        assert_eq!(judge(THIS, None, &unreadable), Compat::UpdateThis, "a chunk this build could not open outranks what was said");
    }

    #[test]
    fn a_peer_that_never_said_or_said_nonsense_is_taken_as_the_baseline() {
        assert_eq!(judge(THIS, None, &peer("Old", None)), Compat::UpdatePeer);
        assert_eq!(judge(SyncLevel::THIS_BUILD, None, &peer("Old", None)), if MIN_READER > 1 { Compat::UpdatePeer } else { Compat::InStep });
        assert_eq!(judge(THIS, None, &peer("Odd", Some((2, 9)))), Compat::UpdatePeer, "min_reader above version is unsound");
        assert_eq!(judge(THIS, None, &peer("Odd", Some((0, 0)))), Compat::UpdatePeer);
    }

    #[test]
    fn the_manifest_floor_counts_for_peers_only_once_this_build_meets_it() {
        let this = SyncLevel { version: 3, min_reader: 1 };
        assert_eq!(judge(this, Some(3), &peer("Deck", Some((2, 1)))), Compat::UpdatePeer);
        assert_eq!(judge(this, Some(4), &peer("Deck", Some((2, 1)))), Compat::InStep, "this build is below the floor itself");
        assert!(below_floor(this, Some(4)) && !below_floor(this, Some(3)) && !below_floor(this, None));
    }

    #[test]
    fn the_older_device_is_told_to_update_naming_the_device_with_a_button_only_when_it_can() {
        let one = strip(Lang::English, THIS, None, &[peer("Mira's phone", Some((5, 4))), peer("Deck", Some((3, 2)))], true).unwrap();
        assert_eq!((one.text.as_str(), one.action.as_deref(), one.update_here), ("Update Moth to keep syncing with Mira's phone", Some("Update Moth"), true));
        assert!(one.sub.contains("Nothing is lost"));
        let nix = strip(Lang::English, THIS, None, &[peer("Mira's phone", Some((5, 4)))], false).unwrap();
        assert_eq!(nix.action, None, "no Update button where Moth cannot update itself");
        let two = strip(Lang::English, THIS, None, &[peer("A", Some((5, 4))), peer("B", Some((5, 4)))], true).unwrap();
        assert_eq!(two.text, "Update Moth to keep syncing with your other devices");
        let floor = strip(Lang::English, THIS, Some(4), &[], true).unwrap();
        assert_eq!((floor.text.as_str(), floor.update_here), ("Update Moth to keep syncing with your other devices", true));
    }

    #[test]
    fn the_newer_device_names_the_one_that_needs_an_update_and_has_no_button() {
        let one = strip(Lang::English, THIS, None, &[peer("Steam Deck", Some((1, 1)))], true).unwrap();
        assert_eq!((one.text.as_str(), one.sub.as_str(), one.action, one.update_here), ("Steam Deck needs an update", "Update Moth on that device to keep syncing with it.", None, false));
        let two = strip(Lang::English, THIS, None, &[peer("A", None), peer("B", Some((1, 1)))], true).unwrap();
        assert_eq!(two.text, "2 devices need an update");
        assert!(strip(Lang::English, THIS, None, &[peer("Deck", Some((3, 2)))], true).is_none());
        assert!(strip(Lang::English, THIS, None, &[], true).is_none());
    }

    #[test]
    fn this_devices_own_update_comes_before_telling_others() {
        let s = strip(Lang::English, THIS, None, &[peer("Old", Some((1, 1))), peer("New", Some((5, 4)))], true).unwrap();
        assert_eq!((s.text.as_str(), s.update_here), ("Update Moth to keep syncing with New", true));
    }

    #[test]
    fn this_build_reads_its_own_chunk_format_and_needs_no_newer_reader_than_itself() {
        assert!(u32::from(crate::events::chunk::FORMAT) <= SYNC_VERSION, "a chunk format bump must raise SYNC_VERSION");
        assert!(SyncLevel::THIS_BUILD.sound());
        assert!(BASELINE.sound() && BASELINE.version <= SYNC_VERSION);
        assert_eq!(judge(SyncLevel::THIS_BUILD, None, &PeerSync { level: Some(SyncLevel::THIS_BUILD), ..Default::default() }), Compat::InStep);
    }

    #[test]
    fn an_advert_opens_only_for_its_own_device_under_the_same_key_and_newer_fields_are_ignored() {
        let (key, other) = (SyncKey::from_bytes([3; 32]), SyncKey::from_bytes([4; 32]));
        let (pc, deck) = (DeviceId::new("pc").unwrap(), DeviceId::new("deck").unwrap());
        let sealed = seal_about(&key, [9; NONCE_LEN], &pc, THIS);
        assert_eq!(open_about(&key, &pc, &sealed), Some(THIS));
        assert_eq!(open_about(&other, &pc, &sealed), None, "another sync code");
        assert_eq!(open_about(&key, &deck, &sealed), None, "copied into another device's folder");
        assert_eq!(open_about(&key, &pc, b"MAB1short"), None);
        assert_eq!(open_about(&key, &pc, &vec![0; MAX_ABOUT_BYTES + 1]), None);
        let mut flipped = sealed.clone();
        *flipped.last_mut().unwrap() ^= 1;
        assert_eq!(open_about(&key, &pc, &flipped), None);
        assert!(!sealed.windows(7).any(|w| w == b"version"), "storage sees only ciphertext");
        let cipher = XChaCha20Poly1305::new(key.as_bytes().as_slice().into());
        let newer = br#"{"version":4,"min_reader":2,"app":"0.9.0"}"#;
        let body = cipher.encrypt(XNonce::from_slice(&[1; NONCE_LEN]), AeadPayload { msg: newer, aad: &about_aad(&pc) }).unwrap();
        let file = [ABOUT_MAGIC.as_slice(), &[1; NONCE_LEN], &body].concat();
        assert_eq!(open_about(&key, &pc, &file), Some(SyncLevel { version: 4, min_reader: 2 }));
        let unsound = seal_about(&key, [9; NONCE_LEN], &pc, SyncLevel { version: 1, min_reader: 2 });
        assert_eq!(open_about(&key, &pc, &unsound), None);
    }

    #[test]
    fn a_held_receipt_opens_only_for_its_own_device_under_the_same_key_and_rejects_bad_keys() {
        let (key, other) = (SyncKey::from_bytes([3; 32]), SyncKey::from_bytes([4; 32]));
        let (pc, deck) = (DeviceId::new("pc").unwrap(), DeviceId::new("deck").unwrap());
        let held = BTreeMap::from([("pc".to_string(), 12u64), ("origin-pc".to_string(), 5)]);
        let sealed = seal_held(&key, [7; NONCE_LEN], &pc, &held);
        assert_eq!(open_held(&key, &pc, &sealed), Some(held.clone()));
        assert_eq!(open_held(&other, &pc, &sealed), None, "another sync code");
        assert_eq!(open_held(&key, &deck, &sealed), None, "copied into another device's folder");
        assert_eq!(open_held(&key, &pc, b"MHD1short"), None);
        assert_eq!(open_held(&key, &pc, &vec![0; MAX_HELD_BYTES + 1]), None);
        let mut flipped = sealed.clone();
        *flipped.last_mut().unwrap() ^= 1;
        assert_eq!(open_held(&key, &pc, &flipped), None);
        assert!(!sealed.windows(9).any(|w| w == b"origin-pc"), "storage sees only ciphertext");

        let bad = BTreeMap::from([("BAD ID!".to_string(), 1u64)]);
        let sealed_bad = seal_held(&key, [8; NONCE_LEN], &pc, &bad);
        assert_eq!(open_held(&key, &pc, &sealed_bad), None, "invalid device id rejected");

        let cipher = XChaCha20Poly1305::new(key.as_bytes().as_slice().into());
        let newer = br#"{"held":{"pc":12},"extra":true}"#;
        let body = cipher.encrypt(XNonce::from_slice(&[2; NONCE_LEN]), AeadPayload { msg: newer, aad: &held_aad(&pc) }).unwrap();
        let file = [HELD_MAGIC.as_slice(), &[2; NONCE_LEN], &body].concat();
        assert_eq!(open_held(&key, &pc, &file), Some(BTreeMap::from([("pc".to_string(), 12u64)])));
    }

    #[test]
    fn the_advert_and_receipt_names_are_never_taken_for_a_chunk() {
        assert!(crate::events::chunk::parse_chunk_name(ABOUT_FILE).is_none());
        assert!(crate::events::chunk::parse_chunk_name(HELD_FILE).is_none());
    }
}
