use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    BadName(String),
    Unavailable(String),
    /// The store holds the secret (or may) but cannot be opened right now: locked, denied, or its key is gone.
    Locked(String),
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecretError::BadName(n) => write!(f, "{n:?} is not a valid secret name"),
            SecretError::Unavailable(why) => write!(f, "the secret store is not available: {why}"),
            SecretError::Locked(why) => write!(f, "the secret store is locked: {why}"),
        }
    }
}

impl std::error::Error for SecretError {}

pub type SecretResult<T> = Result<T, SecretError>;

/// What a read of one name found: the three answers a caller can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretState {
    Present,
    Absent,
    Locked(String),
}

impl SecretState {
    pub fn of<T>(read: &SecretResult<Option<T>>) -> Self {
        match read {
            Ok(Some(_)) => SecretState::Present,
            Ok(None) | Err(SecretError::BadName(_) | SecretError::Unavailable(_)) => SecretState::Absent,
            Err(SecretError::Locked(why)) => SecretState::Locked(why.clone()),
        }
    }
}

/// How a platform keychain said no.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeychainFault {
    /// A keyring exists but is locked, or the unlock prompt was dismissed.
    Denied,
    /// A Secret Service is running but has no default collection to put things in.
    NoCollection,
    /// Nothing answers: no Secret Service on the bus, no credential store.
    NoService,
    Other,
}

impl KeychainFault {
    /// Only a denial counts as locked; a missing keyring is "unavailable", so the owner-only file takes over.
    pub fn into_error(self, why: String) -> SecretError {
        match self {
            KeychainFault::Denied => SecretError::Locked(why),
            _ => SecretError::Unavailable(why),
        }
    }

    pub fn means_no_keyring(self) -> bool {
        matches!(self, KeychainFault::NoCollection | KeychainFault::NoService)
    }
}

/// The folder-independent name keychain entries live under.
pub fn service_name(id: &str) -> String {
    format!("moth:{id}")
}

/// The name entries had before the stable id: the data folder's path.
pub fn legacy_service_name(data_dir: &str) -> String {
    format!("moth:{data_dir}")
}

pub const KEYCHAIN_ID_BYTES: usize = 16;

pub fn new_keychain_id(random: [u8; KEYCHAIN_ID_BYTES]) -> String {
    random.iter().map(|b| format!("{b:02x}")).collect()
}

/// The id kept in the data folder, or none when the text is not one.
pub fn parse_keychain_id(text: &str) -> Option<String> {
    let id = text.trim();
    (id.len() == KEYCHAIN_ID_BYTES * 2 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then(|| id.to_string())
}

/// Epic's token reply is about 6 KB and Windows Credential Manager takes 2,560 bytes; the refresh token is all a later sign-in needs.
pub fn slim_epic_auth(auth: &serde_json::Value) -> serde_json::Value {
    const KEPT: [&str; 3] = ["refresh_token", "refresh_expires_at", "account_id"];
    let mut slim = serde_json::Map::new();
    if let Some(object) = auth.as_object() {
        for key in KEPT {
            if let Some(value) = object.get(key) {
                slim.insert(key.to_string(), value.clone());
            }
        }
    }
    serde_json::Value::Object(slim)
}

/// After a locked answer, background passes leave the keychain alone for this long.
pub const LOCKED_BACKOFF_MS: i64 = 3_600_000;

/// When the keychain last answered "locked". Time is always an argument.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LockBackoff {
    since: Option<i64>,
}

impl LockBackoff {
    pub fn note_locked(&mut self, now_ms: i64) {
        self.since = Some(now_ms);
    }

    pub fn note_unlocked(&mut self) {
        self.since = None;
    }

    /// A clock set back clears the wait instead of stretching it.
    pub fn background_paused(&self, now_ms: i64) -> bool {
        self.since.is_some_and(|at| (0..LOCKED_BACKOFF_MS).contains(&(now_ms - at)))
    }
}

/// What a start-up sweep found for one name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sweep {
    Nothing,
    /// A leftover plain-text copy was removed or moved into the keychain.
    Cleared,
    /// The keychain holds the secret, but the plain-text copy could not be removed.
    Stuck(String),
}

pub fn check_name(name: &str) -> SecretResult<()> {
    let ok = !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    if ok && !name.starts_with('.') {
        Ok(())
    } else {
        Err(SecretError::BadName(name.to_string()))
    }
}

pub trait SecretStore {
    fn get(&self, name: &str) -> SecretResult<Option<Vec<u8>>>;
    fn set(&self, name: &str, value: &[u8]) -> SecretResult<()>;
    fn delete(&self, name: &str) -> SecretResult<()>;

    fn sweep_stale(&self, _name: &str) -> SecretResult<Sweep> {
        Ok(Sweep::Nothing)
    }
}

/// Entries under a stable name, with a read fallback to the name older versions used. A read never says "absent"
/// while the old name might still hold the secret, so a new sync key cannot replace one that exists.
pub struct Renamed<C, L> {
    pub current: C,
    pub legacy: L,
}

impl<C: SecretStore, L: SecretStore> SecretStore for Renamed<C, L> {
    fn get(&self, name: &str) -> SecretResult<Option<Vec<u8>>> {
        check_name(name)?;
        if let Some(value) = self.current.get(name)? {
            return Ok(Some(value));
        }
        match self.legacy.get(name) {
            Ok(None) => Ok(None),
            Ok(Some(value)) => {
                if self.current.set(name, &value).is_ok() {
                    let _ = self.legacy.delete(name);
                }
                Ok(Some(value))
            }
            Err(e) => Err(SecretError::Locked(format!("the earlier keychain entry cannot be read: {e}"))),
        }
    }

    fn set(&self, name: &str, value: &[u8]) -> SecretResult<()> {
        check_name(name)?;
        self.current.set(name, value)?;
        let _ = self.legacy.delete(name);
        Ok(())
    }

    fn delete(&self, name: &str) -> SecretResult<()> {
        check_name(name)?;
        let current = self.current.delete(name);
        let legacy = self.legacy.delete(name);
        current.and(legacy)
    }
}

/// A store that holds nothing, for a platform with no earlier naming to read.
pub struct Nothing;

impl SecretStore for Nothing {
    fn get(&self, _: &str) -> SecretResult<Option<Vec<u8>>> {
        Ok(None)
    }

    fn set(&self, _: &str, _: &[u8]) -> SecretResult<()> {
        Ok(())
    }

    fn delete(&self, _: &str) -> SecretResult<()> {
        Ok(())
    }
}

#[derive(Default)]
pub struct MemoryStore {
    items: RefCell<BTreeMap<String, Vec<u8>>>,
    broken: RefCell<bool>,
    locked: RefCell<bool>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_broken(&self, broken: bool) {
        *self.broken.borrow_mut() = broken;
    }

    pub fn set_locked(&self, locked: bool) {
        *self.locked.borrow_mut() = locked;
    }

    fn live(&self) -> SecretResult<()> {
        if *self.locked.borrow() {
            Err(SecretError::Locked("locked".into()))
        } else if *self.broken.borrow() {
            Err(SecretError::Unavailable("locked".into()))
        } else {
            Ok(())
        }
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, name: &str) -> SecretResult<Option<Vec<u8>>> {
        check_name(name)?;
        self.live()?;
        Ok(self.items.borrow().get(name).cloned())
    }

    fn set(&self, name: &str, value: &[u8]) -> SecretResult<()> {
        check_name(name)?;
        self.live()?;
        self.items.borrow_mut().insert(name.to_string(), value.to_vec());
        Ok(())
    }

    fn delete(&self, name: &str) -> SecretResult<()> {
        check_name(name)?;
        self.live()?;
        self.items.borrow_mut().remove(name);
        Ok(())
    }
}

pub struct Layered<P, F> {
    pub primary: P,
    pub fallback: F,
}

impl<P: SecretStore, F: SecretStore> SecretStore for Layered<P, F> {
    fn get(&self, name: &str) -> SecretResult<Option<Vec<u8>>> {
        check_name(name)?;
        if let Some(value) = self.fallback.get(name)? {
            if self.primary.set(name, &value).is_ok() {
                let _ = self.fallback.delete(name);
            }
            return Ok(Some(value));
        }
        match self.primary.get(name) {
            Err(e @ SecretError::Locked(_)) => Err(e),
            Err(_) => Ok(None),
            ok => ok,
        }
    }

    fn set(&self, name: &str, value: &[u8]) -> SecretResult<()> {
        check_name(name)?;
        match self.primary.set(name, value) {
            Ok(()) => self.fallback.delete(name),
            Err(locked @ SecretError::Locked(_)) => Err(locked),
            Err(why) => self.fallback.set(name, value).map_err(|e| SecretError::Unavailable(format!("{why}; fallback: {e}"))),
        }
    }

    fn sweep_stale(&self, name: &str) -> SecretResult<Sweep> {
        check_name(name)?;
        let Some(copy) = self.fallback.get(name)? else { return Ok(Sweep::Nothing) };
        let held = match self.primary.get(name) {
            Ok(Some(held)) => held == copy || self.primary.set(name, &copy).is_ok(),
            Ok(None) => self.primary.set(name, &copy).is_ok(),
            Err(_) => false,
        };
        if !held {
            return Ok(Sweep::Nothing);
        }
        Ok(match self.fallback.delete(name) {
            Ok(()) => Sweep::Cleared,
            Err(e) => Sweep::Stuck(e.to_string()),
        })
    }

    fn delete(&self, name: &str) -> SecretResult<()> {
        check_name(name)?;
        let primary = self.primary.delete(name);
        self.fallback.delete(name)?;
        match primary {
            Err(e @ SecretError::Locked(_)) => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layered() -> Layered<MemoryStore, MemoryStore> {
        Layered { primary: MemoryStore::new(), fallback: MemoryStore::new() }
    }

    #[test]
    fn names_are_plain_file_like_words() {
        for ok in ["sync_key", "gog_auth.json", "a-b"] {
            assert!(check_name(ok).is_ok(), "{ok}");
        }
        for bad in ["", ".hidden", "a/b", "..", "a b", &"x".repeat(65)] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_set_goes_to_the_primary_and_clears_the_old_copy() {
        let s = layered();
        s.fallback.set("k", b"old").unwrap();
        s.set("k", b"new").unwrap();
        assert_eq!(s.primary.get("k").unwrap().unwrap(), b"new");
        assert_eq!(s.fallback.get("k").unwrap(), None);
    }

    #[test]
    fn a_read_moves_an_old_copy_into_the_primary() {
        let s = layered();
        s.fallback.set("k", b"v").unwrap();
        assert_eq!(s.get("k").unwrap().unwrap(), b"v");
        assert_eq!(s.primary.get("k").unwrap().unwrap(), b"v");
        assert_eq!(s.fallback.get("k").unwrap(), None);
    }

    #[test]
    fn when_both_stores_refuse_a_save_the_error_names_both() {
        let s = layered();
        s.primary.set_broken(true);
        s.fallback.set_broken(true);
        let message = s.set("k", b"v").unwrap_err().to_string();
        assert_eq!(message.matches("locked").count(), 2);
        assert!(message.contains("fallback"));
    }

    #[test]
    fn a_locked_primary_falls_back_without_losing_anything() {
        let s = layered();
        s.set("k", b"v").unwrap();
        s.primary.set_broken(true);
        s.set("j", b"w").unwrap();
        assert_eq!(s.get("j").unwrap().unwrap(), b"w");
        assert_eq!(s.fallback.get("j").unwrap().unwrap(), b"w");
        s.primary.set_broken(false);
        assert_eq!(s.get("j").unwrap().unwrap(), b"w");
        assert_eq!(s.fallback.get("j").unwrap(), None);
    }

    #[test]
    fn a_copy_written_during_a_lock_is_newer_than_the_keychains() {
        let s = layered();
        s.set("k", b"old").unwrap();
        s.primary.set_broken(true);
        s.set("k", b"new").unwrap();
        s.primary.set_broken(false);
        assert_eq!(s.get("k").unwrap().unwrap(), b"new");
        assert_eq!(s.primary.get("k").unwrap().unwrap(), b"new");
        assert_eq!(s.fallback.get("k").unwrap(), None);
    }

    #[test]
    fn a_locked_store_is_an_error_not_an_empty_answer() {
        let s = layered();
        s.primary.set_locked(true);
        assert!(matches!(s.get("k"), Err(SecretError::Locked(_))));
        assert!(matches!(s.delete("k"), Err(SecretError::Locked(_))));
    }

    #[test]
    fn a_read_during_a_lock_keeps_the_old_copy() {
        let s = layered();
        s.fallback.set("k", b"v").unwrap();
        s.primary.set_broken(true);
        assert_eq!(s.get("k").unwrap().unwrap(), b"v");
        assert!(s.fallback.get("k").unwrap().is_some());
    }

    #[test]
    fn delete_clears_both_layers() {
        let s = layered();
        s.primary.set("k", b"a").unwrap();
        s.fallback.set("k", b"b").unwrap();
        s.delete("k").unwrap();
        assert_eq!((s.primary.get("k").unwrap(), s.fallback.get("k").unwrap()), (None, None));
    }

    use std::cell::Cell;
    use std::rc::Rc;

    #[derive(Default)]
    struct FakeKeychain {
        items: RefCell<BTreeMap<(String, String), Vec<u8>>>,
        locked: RefCell<Vec<String>>,
        everything_locked: Cell<bool>,
    }

    struct At {
        keychain: Rc<FakeKeychain>,
        service: String,
    }

    impl At {
        fn live(&self) -> SecretResult<()> {
            if self.keychain.everything_locked.get() || self.keychain.locked.borrow().contains(&self.service) {
                Err(SecretError::Locked("locked".into()))
            } else {
                Ok(())
            }
        }
        fn key(&self, name: &str) -> (String, String) {
            (self.service.clone(), name.to_string())
        }
    }

    impl SecretStore for At {
        fn get(&self, name: &str) -> SecretResult<Option<Vec<u8>>> {
            self.live()?;
            Ok(self.keychain.items.borrow().get(&self.key(name)).cloned())
        }
        fn set(&self, name: &str, value: &[u8]) -> SecretResult<()> {
            self.live()?;
            self.keychain.items.borrow_mut().insert(self.key(name), value.to_vec());
            Ok(())
        }
        fn delete(&self, name: &str) -> SecretResult<()> {
            self.live()?;
            self.keychain.items.borrow_mut().remove(&self.key(name));
            Ok(())
        }
    }

    fn profile(keychain: &Rc<FakeKeychain>, id: &str, dir: &str) -> Renamed<At, At> {
        Renamed {
            current: At { keychain: keychain.clone(), service: service_name(id) },
            legacy: At { keychain: keychain.clone(), service: legacy_service_name(dir) },
        }
    }

    #[test]
    fn a_moved_profile_keeps_its_entries_because_they_follow_the_id() {
        let kc = Rc::new(FakeKeychain::default());
        profile(&kc, "aa11", "/home/me/old").set("sync_key", b"KEY").unwrap();
        let moved = profile(&kc, "aa11", "/mnt/new/place");
        assert_eq!(moved.get("sync_key").unwrap().as_deref(), Some(&b"KEY"[..]));
        assert_eq!(kc.items.borrow().len(), 1);
    }

    #[test]
    fn an_entry_under_the_old_name_is_read_and_moved_to_the_new_one() {
        let kc = Rc::new(FakeKeychain::default());
        kc.items.borrow_mut().insert((legacy_service_name("/d"), "sync_key".into()), b"OLD".to_vec());
        let store = profile(&kc, "aa11", "/d");
        assert_eq!(store.get("sync_key").unwrap().as_deref(), Some(&b"OLD"[..]));
        let items = kc.items.borrow();
        assert_eq!(items.get(&(service_name("aa11"), "sync_key".into())).map(Vec::as_slice), Some(&b"OLD"[..]));
        assert!(!items.contains_key(&(legacy_service_name("/d"), "sync_key".into())));
    }

    #[test]
    fn when_both_names_hold_a_value_the_new_one_wins_and_a_delete_clears_both() {
        let kc = Rc::new(FakeKeychain::default());
        kc.items.borrow_mut().insert((legacy_service_name("/d"), "k".into()), b"OLD".to_vec());
        kc.items.borrow_mut().insert((service_name("aa11"), "k".into()), b"NEW".to_vec());
        let store = profile(&kc, "aa11", "/d");
        assert_eq!(store.get("k").unwrap().as_deref(), Some(&b"NEW"[..]));
        store.delete("k").unwrap();
        assert!(kc.items.borrow().is_empty());
        assert_eq!(store.get("k").unwrap(), None);
    }

    #[test]
    fn a_save_under_the_new_name_removes_the_old_entry() {
        let kc = Rc::new(FakeKeychain::default());
        kc.items.borrow_mut().insert((legacy_service_name("/d"), "k".into()), b"OLD".to_vec());
        profile(&kc, "aa11", "/d").set("k", b"NEW").unwrap();
        assert_eq!(kc.items.borrow().len(), 1);
    }

    #[test]
    fn a_locked_keychain_is_never_read_as_absent_under_either_name() {
        let kc = Rc::new(FakeKeychain::default());
        kc.items.borrow_mut().insert((legacy_service_name("/d"), "sync_key".into()), b"OLD".to_vec());
        let store = profile(&kc, "aa11", "/d");
        kc.everything_locked.set(true);
        assert!(matches!(store.get("sync_key"), Err(SecretError::Locked(_))));
        kc.everything_locked.set(false);
        kc.locked.borrow_mut().push(legacy_service_name("/d"));
        assert!(matches!(store.get("sync_key"), Err(SecretError::Locked(_))), "the old entry might hold the key");
        assert!(kc.items.borrow().contains_key(&(legacy_service_name("/d"), "sync_key".into())));
    }

    #[test]
    fn with_nothing_under_either_name_the_answer_is_absent() {
        let kc = Rc::new(FakeKeychain::default());
        assert_eq!(profile(&kc, "aa11", "/d").get("sync_key").unwrap(), None);
    }

    #[test]
    fn a_locked_keychain_keeps_a_save_out_of_the_plain_file() {
        let s = layered();
        s.primary.set_locked(true);
        assert!(matches!(s.set("k", b"v"), Err(SecretError::Locked(_))));
        assert_eq!(s.fallback.get("k").unwrap(), None);
    }

    #[test]
    fn a_missing_keyring_still_uses_the_file_but_a_locked_one_does_not() {
        let mapped = KeychainFault::NoCollection.into_error("none".into());
        assert!(matches!(mapped, SecretError::Unavailable(_)));
        assert!(KeychainFault::NoService.means_no_keyring() && KeychainFault::NoCollection.means_no_keyring());
        assert!(!KeychainFault::Denied.means_no_keyring() && !KeychainFault::Other.means_no_keyring());
        assert!(matches!(KeychainFault::Denied.into_error("no".into()), SecretError::Locked(_)));
        let s = layered();
        s.primary.set_broken(true);
        s.set("k", b"v").unwrap();
        assert_eq!(s.fallback.get("k").unwrap().unwrap(), b"v");
    }

    #[test]
    fn the_three_answers_are_present_absent_and_locked() {
        assert_eq!(SecretState::of(&Ok(Some(1))), SecretState::Present);
        assert_eq!(SecretState::of::<u8>(&Ok(None)), SecretState::Absent);
        assert_eq!(SecretState::of::<u8>(&Err(SecretError::Unavailable("x".into()))), SecretState::Absent);
        assert_eq!(SecretState::of::<u8>(&Err(SecretError::Locked("x".into()))), SecretState::Locked("x".into()));
    }

    #[test]
    fn the_wait_after_a_locked_answer_lasts_an_hour_and_ends_on_an_unlock() {
        let mut b = LockBackoff::default();
        assert!(!b.background_paused(5));
        b.note_locked(1_000);
        assert!(b.background_paused(1_000) && b.background_paused(1_000 + LOCKED_BACKOFF_MS - 1));
        assert!(!b.background_paused(1_000 + LOCKED_BACKOFF_MS));
        assert!(!b.background_paused(999), "a clock set back does not stretch the wait");
        b.note_locked(1_000);
        b.note_unlocked();
        assert!(!b.background_paused(1_001));
    }

    #[test]
    fn the_keychain_id_is_32_lowercase_hex_characters() {
        let id = new_keychain_id([0xab; KEYCHAIN_ID_BYTES]);
        assert_eq!(id, "ab".repeat(16));
        assert_eq!(parse_keychain_id(&format!("{id}\n")).as_deref(), Some(id.as_str()));
        for bad in ["", "xyz", &"AB".repeat(16), &"ab".repeat(15)] {
            assert_eq!(parse_keychain_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_the_refresh_token_and_two_small_fields_of_an_epic_reply_are_kept() {
        let reply = serde_json::json!({"access_token": "A".repeat(3000), "refresh_token": "R", "refresh_expires_at": "t", "account_id": "x", "id_token": "I", "displayName": "d"});
        let slim = slim_epic_auth(&reply);
        assert_eq!(slim, serde_json::json!({"refresh_token": "R", "refresh_expires_at": "t", "account_id": "x"}));
        assert!(serde_json::to_vec_pretty(&slim).unwrap().len() < 2560);
        assert_eq!(slim_epic_auth(&serde_json::json!(3)), serde_json::json!({}));
    }

    struct StuckDelete(MemoryStore);
    impl SecretStore for StuckDelete {
        fn get(&self, name: &str) -> SecretResult<Option<Vec<u8>>> {
            self.0.get(name)
        }
        fn set(&self, name: &str, value: &[u8]) -> SecretResult<()> {
            self.0.set(name, value)
        }
        fn delete(&self, _: &str) -> SecretResult<()> {
            Err(SecretError::Unavailable("read-only".into()))
        }
    }

    #[test]
    fn a_sweep_clears_a_stale_plain_copy_and_reports_one_that_will_not_go() {
        let s = layered();
        s.primary.set("k", b"v").unwrap();
        s.fallback.set("k", b"v").unwrap();
        assert_eq!(s.sweep_stale("k").unwrap(), Sweep::Cleared);
        assert_eq!(s.fallback.get("k").unwrap(), None);
        assert_eq!(s.sweep_stale("k").unwrap(), Sweep::Nothing);
        let stuck = Layered { primary: MemoryStore::new(), fallback: StuckDelete(MemoryStore::new()) };
        stuck.primary.set("k", b"v").unwrap();
        stuck.fallback.set("k", b"v").unwrap();
        assert!(matches!(stuck.sweep_stale("k").unwrap(), Sweep::Stuck(_)));
    }

    #[test]
    fn a_plain_copy_the_keychain_cannot_take_is_left_alone_by_the_sweep() {
        let s = layered();
        s.fallback.set("k", b"v").unwrap();
        s.primary.set_broken(true);
        assert_eq!(s.sweep_stale("k").unwrap(), Sweep::Nothing);
        assert!(s.fallback.get("k").unwrap().is_some());
    }
}
