#[cfg(desktop)]
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

use anyhow::Result;
#[cfg(desktop)]
use moth_core::secrets::KeychainFault;
#[cfg(mobile)]
use moth_core::secrets::Nothing;
use moth_core::secrets::{Layered, LockBackoff, Renamed, SecretError, SecretResult, SecretState, SecretStore, Sweep};

use crate::secret_file;

pub const KEPT_IN_KEYCHAIN: [&str; 15] = ["steam_api_key", "steam_session", "sgdb_api_key", "igdb_api_key", "itad_api_key", "sync_key", "google_token", "gog_auth.json", "epic_auth.json", "itch_auth.json", "xbox_auth.json", "playstation_auth.json", "nintendo_auth.json", "xboxlive_auth.json", "ea_auth.json"];

static OS_STORE: AtomicBool = AtomicBool::new(false);

pub fn enable_os_store() {
    OS_STORE.store(true, Ordering::Relaxed);
    reads().clear();
    log::info!("secrets backend=os_keychain");
}

/// Why a sealed secret could not be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// The key that sealed it no longer exists (reinstall, new lock screen, restored backup): the secret is lost for good.
    KeyGone,
    Other(String),
}

impl OpenError {
    /// The Kotlin side rejects with "key gone" for that case.
    pub fn from_message(message: String) -> Self {
        if message.contains("key gone") {
            OpenError::KeyGone
        } else {
            OpenError::Other(message)
        }
    }
}

/// Encrypts a secret with a key the platform keeps out of reach of the app's files (the Android Keystore).
pub trait Sealer: Send + Sync {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String>;
    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, OpenError>;
}

static SEALER: std::sync::OnceLock<Box<dyn Sealer>> = std::sync::OnceLock::new();

/// Called once by a platform that has a sealer; until then the file fallback holds the secret.
pub fn set_sealer(sealer: Box<dyn Sealer>) {
    let _ = SEALER.set(sealer);
}

#[cfg_attr(all(desktop, not(test)), allow(dead_code))]
struct SealedFiles<'a> {
    dir: &'a Path,
    sealer: Option<&'a dyn Sealer>,
}

#[cfg_attr(all(desktop, not(test)), allow(dead_code))]
impl SealedFiles<'_> {
    fn file(&self, name: &str) -> std::path::PathBuf {
        self.dir.join(format!("{name}.sealed"))
    }
}

impl SecretStore for SealedFiles<'_> {
    fn get(&self, name: &str) -> SecretResult<Option<Vec<u8>>> {
        let sealed = match std::fs::read(self.file(name)) {
            Ok(sealed) => sealed,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(SecretError::Locked(e.to_string())),
        };
        let sealer = self.sealer.ok_or_else(|| SecretError::Locked("the keystore is not ready".into()))?;
        match sealer.open(&sealed) {
            Ok(plain) => Ok(Some(plain)),
            Err(OpenError::KeyGone) => {
                log::warn!("secret read name={name} backend=sealed_files result=key_gone");
                Ok(None)
            }
            Err(OpenError::Other(why)) => Err(SecretError::Locked(why)),
        }
    }

    fn set(&self, name: &str, value: &[u8]) -> SecretResult<()> {
        let sealer = self.sealer.ok_or_else(|| SecretError::Unavailable("no keystore on this platform yet".into()))?;
        let sealed = sealer.seal(value).map_err(SecretError::Unavailable)?;
        secret_file::save_atomically(&self.file(name), &self.dir.join(format!("{name}.sealed.tmp")), &sealed).map_err(|e| SecretError::Unavailable(e.to_string()))
    }

    fn delete(&self, name: &str) -> SecretResult<()> {
        let still_held = |e: SecretError| SecretError::Locked(e.to_string());
        remove_if_present(&self.file(name)).map_err(still_held)?;
        remove_if_present(&self.dir.join(format!("{name}.sealed.tmp")))
    }
}

fn remove_if_present(path: &Path) -> SecretResult<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(SecretError::Unavailable(e.to_string())),
    }
}

#[cfg(unix)]
fn owner_only(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.permissions().mode() & 0o077 != 0 {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

#[cfg(not(unix))]
fn owner_only(_: &Path) {}

const PLAIN_FILES: bool = cfg!(desktop);

struct FileStore<'a> {
    dir: &'a Path,
}

impl SecretStore for FileStore<'_> {
    fn get(&self, name: &str) -> SecretResult<Option<Vec<u8>>> {
        let path = self.dir.join(name);
        match std::fs::read(&path) {
            Ok(bytes) => {
                owner_only(&path);
                Ok(Some(bytes))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(SecretError::Unavailable(e.to_string())),
        }
    }

    fn set(&self, name: &str, value: &[u8]) -> SecretResult<()> {
        if !PLAIN_FILES {
            return Err(SecretError::Unavailable("will not store a secret unsealed".into()));
        }
        secret_file::save_atomically(&self.dir.join(name), &self.dir.join(format!("{name}.tmp")), value).map_err(|e| SecretError::Unavailable(e.to_string()))
    }

    fn delete(&self, name: &str) -> SecretResult<()> {
        remove_if_present(&self.dir.join(name))?;
        let _ = std::fs::remove_file(self.dir.join(format!("{name}.tmp")));
        Ok(())
    }
}

pub const ID_FILE: &str = "keychain_id";

/// The id the keychain entries are named after, kept in the data folder so a moved profile finds its entries.
/// A damaged file is never replaced: a new id would hide entries that still exist.
fn keychain_id(dir: &Path) -> SecretResult<String> {
    let path = dir.join(ID_FILE);
    let read = || match std::fs::read_to_string(&path) {
        Ok(text) => Some(moth_core::secrets::parse_keychain_id(&text).ok_or_else(|| SecretError::Locked(format!("{ID_FILE} is damaged, so Moth cannot tell which keychain entries are its own")))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => Some(Err(SecretError::Locked(format!("{ID_FILE} cannot be read: {e}")))),
    };
    if let Some(found) = read() {
        return found;
    }
    let id = moth_core::secrets::new_keychain_id(crate::device_sync::random_bytes());
    let staged = dir.join(format!("{ID_FILE}.{}.tmp", std::process::id()));
    let staged_ok = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&staged)
        .and_then(|mut f| std::io::Write::write_all(&mut f, id.as_bytes()).and_then(|()| f.sync_all()));
    let created = match staged_ok {
        Err(e) => Err(e),
        Ok(()) => std::fs::hard_link(&staged, &path).or_else(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => Err(e),
            _ => {
                let written = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).and_then(|mut f| std::io::Write::write_all(&mut f, id.as_bytes()).and_then(|()| f.sync_all()));
                if written.as_ref().is_err_and(|w| w.kind() != std::io::ErrorKind::AlreadyExists) {
                    let _ = std::fs::remove_file(&path);
                }
                written
            }
        }),
    };
    let _ = std::fs::remove_file(&staged);
    match created {
        Ok(()) => Ok(id),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => read().unwrap_or_else(|| Err(SecretError::Locked(format!("{ID_FILE} vanished")))),
        Err(e) => Err(SecretError::Unavailable(format!("{ID_FILE} cannot be created: {e}"))),
    }
}

#[cfg(desktop)]
struct OsStore<'a> {
    dir: &'a Path,
    service: SecretResult<String>,
}

#[cfg(mobile)]
struct OsStore<'a> {
    dir: &'a Path,
}

#[cfg(desktop)]
const KEYRING_UNKNOWN: u8 = 0;
#[cfg(desktop)]
const KEYRING_PRESENT: u8 = 1;
#[cfg(desktop)]
const KEYRING_MISSING: u8 = 2;
#[cfg(desktop)]
static KEYRING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(KEYRING_UNKNOWN);

#[cfg(all(desktop, target_os = "linux"))]
fn classify(e: &keyring::Error) -> KeychainFault {
    use dbus_secret_service::Error as Service;
    let inner = match e {
        keyring::Error::NoStorageAccess(inner) | keyring::Error::PlatformFailure(inner) => inner.downcast_ref::<Service>(),
        _ => None,
    };
    match inner {
        Some(Service::Locked | Service::Prompt) => KeychainFault::Denied,
        Some(Service::NoResult) => KeychainFault::NoCollection,
        Some(Service::Unavailable) => KeychainFault::NoService,
        Some(Service::Dbus(bus)) if bus.name().is_some_and(|n| ["ServiceUnknown", "NameHasNoOwner", "NoServer"].iter().any(|s| n.ends_with(s))) => KeychainFault::NoService,
        _ => KeychainFault::Other,
    }
}

#[cfg(all(desktop, not(target_os = "linux")))]
fn classify(e: &keyring::Error) -> KeychainFault {
    match e {
        keyring::Error::NoStorageAccess(_) => KeychainFault::Denied,
        #[cfg(target_os = "macos")]
        keyring::Error::PlatformFailure(_) => KeychainFault::Denied,
        _ => KeychainFault::Other,
    }
}

#[cfg(desktop)]
fn kind_of(e: &keyring::Error) -> &'static str {
    match e {
        keyring::Error::TooLong(..) => "too_long",
        keyring::Error::PlatformFailure(_) => "platform_failure",
        keyring::Error::NoStorageAccess(_) => "no_storage_access",
        keyring::Error::BadEncoding(_) => "bad_encoding",
        keyring::Error::Invalid(..) => "invalid",
        keyring::Error::Ambiguous(_) => "ambiguous",
        _ => "other",
    }
}

#[cfg(desktop)]
impl<'a> OsStore<'a> {
    fn current(dir: &'a Path, id: SecretResult<String>) -> Self {
        let service = if OS_STORE.load(Ordering::Relaxed) { id.map(|id| moth_core::secrets::service_name(&id)) } else { Err(SecretError::Unavailable("the system keychain is not in use".into())) };
        OsStore { dir, service }
    }

    /// The entry name older versions used: the data folder's path.
    fn legacy(dir: &'a Path) -> Self {
        let service = if OS_STORE.load(Ordering::Relaxed) { Ok(moth_core::secrets::legacy_service_name(&dir.display().to_string())) } else { Err(SecretError::Unavailable("the system keychain is not in use".into())) };
        OsStore { dir, service }
    }

    fn entry(&self, name: &str) -> SecretResult<keyring::Entry> {
        let service = self.service.clone()?;
        keyring::Entry::new(&service, name).map_err(|e| SecretError::Unavailable(e.to_string()))
    }

    fn fault(&self, e: &keyring::Error) -> SecretError {
        let fault = classify(e);
        KEYRING.store(if fault.means_no_keyring() { KEYRING_MISSING } else { KEYRING_PRESENT }, Ordering::Relaxed);
        let error = fault.into_error(e.to_string());
        if matches!(error, SecretError::Locked(_)) {
            notes().backoff.note_locked(now_ms());
        }
        error
    }
}

#[cfg(desktop)]
impl SecretStore for OsStore<'_> {
    fn get(&self, name: &str) -> SecretResult<Option<Vec<u8>>> {
        let _ = self.dir;
        match self.entry(name)?.get_secret() {
            Ok(bytes) => {
                KEYRING.store(KEYRING_PRESENT, Ordering::Relaxed);
                notes().backoff.note_unlocked();
                Ok(Some(bytes))
            }
            Err(keyring::Error::NoEntry) => {
                KEYRING.store(KEYRING_PRESENT, Ordering::Relaxed);
                Ok(None)
            }
            Err(e) => Err(self.fault(&e)),
        }
    }

    fn set(&self, name: &str, value: &[u8]) -> SecretResult<()> {
        match self.entry(name)?.set_secret(value) {
            Ok(()) => {
                KEYRING.store(KEYRING_PRESENT, Ordering::Relaxed);
                notes().backoff.note_unlocked();
                Ok(())
            }
            Err(e) => {
                let error = self.fault(&e);
                if !matches!(error, SecretError::Locked(_)) {
                    note_refused(name, kind_of(&e));
                }
                Err(error)
            }
        }
    }

    fn delete(&self, name: &str) -> SecretResult<()> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(self.fault(&e)),
        }
    }
}

#[cfg(mobile)]
impl OsStore<'_> {
    fn sealed(&self) -> SealedFiles<'_> {
        SealedFiles { dir: self.dir, sealer: SEALER.get().map(|s| s.as_ref()) }
    }
}

#[cfg(mobile)]
impl SecretStore for OsStore<'_> {
    fn get(&self, name: &str) -> SecretResult<Option<Vec<u8>>> {
        self.sealed().get(name)
    }

    fn set(&self, name: &str, value: &[u8]) -> SecretResult<()> {
        self.sealed().set(name, value)
    }

    fn delete(&self, name: &str) -> SecretResult<()> {
        self.sealed().delete(name)
    }
}

#[cfg(desktop)]
fn primary(dir: &Path) -> impl SecretStore + '_ {
    primary_named(dir, if OS_STORE.load(Ordering::Relaxed) { keychain_id(dir) } else { Err(SecretError::Unavailable("the system keychain is not in use".into())) })
}

#[cfg(desktop)]
fn primary_named(dir: &Path, id: SecretResult<String>) -> impl SecretStore + '_ {
    Renamed { current: OsStore::current(dir, id), legacy: OsStore::legacy(dir) }
}

#[cfg(mobile)]
fn primary(dir: &Path) -> impl SecretStore + '_ {
    Renamed { current: OsStore { dir }, legacy: Nothing }
}

/// Moth's own bookkeeping about the keychain; every read and write of it takes the one lock.
#[derive(Default)]
struct Notes {
    backoff: LockBackoff,
    #[cfg(desktop)]
    refused: BTreeSet<String>,
}

static KEYCHAIN_NOTES: LazyLock<Mutex<Notes>> = LazyLock::new(|| Mutex::new(Notes::default()));

fn notes() -> std::sync::MutexGuard<'static, Notes> {
    KEYCHAIN_NOTES.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(desktop)]
fn note_refused(name: &str, kind: &str) {
    if notes().refused.insert(name.to_string()) {
        log::warn!("keychain refused a write name={name} kind={kind}; the file fallback holds it");
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn track<T>(result: &SecretResult<T>, now_ms: i64) {
    track_in(&mut notes().backoff, result, now_ms);
}

fn track_in<T>(backoff: &mut LockBackoff, result: &SecretResult<T>, now_ms: i64) {
    match result {
        #[cfg(mobile)]
        Ok(_) => backoff.note_unlocked(),
        #[cfg(desktop)]
        Ok(_) => {}
        Err(SecretError::Locked(_)) => backoff.note_locked(now_ms),
        Err(_) => {}
    }
}

/// The app came back to the front: the phone may have been unlocked meanwhile, so background passes may ask again.
pub fn clear_backoff() {
    notes().backoff.note_unlocked();
}

/// True for an hour after the keychain said "locked": passes that run on their own leave it alone and the
/// user is asked only when they do something themselves.
pub fn background_paused() -> bool {
    notes().backoff.background_paused(now_ms())
}

fn split(path: &Path) -> Result<(&Path, &str)> {
    let dir = path.parent().ok_or_else(|| anyhow::anyhow!("{} has no folder", path.display()))?;
    let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| anyhow::anyhow!("{} has no name", path.display()))?;
    Ok((dir, name))
}

pub(crate) fn backend() -> &'static str {
    if cfg!(mobile) {
        "sealed_files"
    } else if OS_STORE.load(Ordering::Relaxed) {
        "os_keychain"
    } else {
        "plain_files"
    }
}

fn outcome<T>(result: &SecretResult<T>) -> &'static str {
    match result {
        Ok(_) => "ok",
        Err(SecretError::Locked(_)) => "locked",
        Err(_) => "fail",
    }
}

/// How long a keychain answer is reused before the keychain is asked again.
const READ_FRESH: std::time::Duration = std::time::Duration::from_secs(300);

/// Recent keychain answers by (path, keychain id). Only answers the keychain gave (present or absent) are kept, never a
/// locked or failed read, and only while the system keychain is the backend.
#[derive(Default)]
struct ReadCache {
    held: std::collections::HashMap<(std::path::PathBuf, String), (std::time::Instant, Option<Vec<u8>>)>,
}

impl ReadCache {
    fn get(&self, key: &(std::path::PathBuf, String), now: std::time::Instant) -> Option<Option<Vec<u8>>> {
        self.held.get(key).filter(|(at, _)| now.saturating_duration_since(*at) < READ_FRESH).map(|(_, value)| value.clone())
    }

    fn put(&mut self, key: (std::path::PathBuf, String), now: std::time::Instant, value: Option<Vec<u8>>) {
        self.held.retain(|_, (at, _)| now.saturating_duration_since(*at) < READ_FRESH);
        self.held.insert(key, (now, value));
    }

    fn forget(&mut self, path: &Path) {
        self.held.retain(|(held, _), _| held != path);
    }

    fn clear(&mut self) {
        self.held.clear();
    }
}

static READS: LazyLock<Mutex<ReadCache>> = LazyLock::new(|| Mutex::new(ReadCache::default()));

fn reads() -> std::sync::MutexGuard<'static, ReadCache> {
    READS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The key a read is kept under, or None when reads are not kept (no system keychain, or its id cannot be read).
#[cfg(desktop)]
fn read_key(path: &Path, dir: &Path) -> Option<(std::path::PathBuf, String)> {
    if !OS_STORE.load(Ordering::Relaxed) {
        return None;
    }
    keychain_id(dir).ok().map(|id| (path.to_path_buf(), id))
}

#[cfg(mobile)]
fn read_key(_: &Path, _: &Path) -> Option<(std::path::PathBuf, String)> {
    None
}

static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

fn run<T>(path: &Path, action: &str, f: impl FnOnce(&dyn SecretStore, &str) -> SecretResult<T>) -> SecretResult<T> {
    let _guard = one_at_a_time();
    reads().forget(path);
    run_held(path, action, f)
}

/// A read that reuses a recent keychain answer for the same secret (see `READ_FRESH`).
fn read(path: &Path) -> SecretResult<Option<Vec<u8>>> {
    let _guard = one_at_a_time();
    let key = split(path).ok().and_then(|(dir, _)| read_key(path, dir));
    if let Some(value) = key.as_ref().and_then(|k| reads().get(k, std::time::Instant::now())) {
        return Ok(value);
    }
    let result = run_held(path, "read", |s, n| s.get(n));
    if let (Some(key), Ok(value)) = (key, &result) {
        reads().put(key, std::time::Instant::now(), value.clone());
    }
    result
}

fn run_held<T>(path: &Path, action: &str, f: impl FnOnce(&dyn SecretStore, &str) -> SecretResult<T>) -> SecretResult<T> {
    let (dir, name) = split(path).map_err(|_| SecretError::BadName(path.display().to_string()))?;
    let store = Layered { primary: primary(dir), fallback: FileStore { dir } };
    let result = f(&store, name);
    let state = outcome(&result);
    track(&result, now_ms());
    if state == "ok" {
        log::debug!("secret {action} name={name} backend={} result=ok", backend());
        if action == "write" && backend() != "plain_files" && dir.join(name).exists() {
            log::warn!("secret kept in a plain file because the primary store refused name={name} backend={}", backend());
        }
    } else {
        log::warn!("secret {action} name={name} backend={} result={state}", backend());
    }
    result
}

fn with_store<T>(path: &Path, action: &str, f: impl FnOnce(&dyn SecretStore, &str) -> SecretResult<T>) -> Result<T> {
    run(path, action, f).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))
}

pub fn load(path: &Path) -> Result<Option<Vec<u8>>> {
    read(path).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))
}

pub fn load_text(path: &Path) -> Option<String> {
    String::from_utf8(load(path).ok()??).ok()
}

pub fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    with_store(path, "write", |s, n| s.set(n, bytes))
}

pub fn remove(path: &Path) -> Result<()> {
    with_store(path, "delete", |s, n| s.delete(n))
}

pub fn exists(path: &Path) -> bool {
    state(path) == SecretState::Present
}

/// Present, absent or locked: "not connected" and "your keychain is locked" are different things to tell someone.
pub fn state(path: &Path) -> SecretState {
    SecretState::of(&read(path))
}

/// Whether a sign-in is saved; a locked store is an error, never "not connected".
pub fn present(path: &Path) -> Result<bool> {
    require(state(path))
}

fn require(state: SecretState) -> Result<bool> {
    match state {
        SecretState::Present => Ok(true),
        SecretState::Absent => Ok(false),
        SecretState::Locked(why) => Err(anyhow::anyhow!("the secret store is locked: {why}")),
    }
}

pub fn is_locked(path: &Path) -> bool {
    matches!(state(path), SecretState::Locked(_))
}

/// True when this device has no keyring at all (no Secret Service on Linux), so sign-ins sit in an owner-only file.
/// Asks the keychain once, with a harmless name, if nothing has talked to it yet.
#[cfg(desktop)]
pub fn keychain_missing(dir: &Path) -> bool {
    if !OS_STORE.load(Ordering::Relaxed) {
        return false;
    }
    if KEYRING.load(Ordering::Relaxed) == KEYRING_UNKNOWN {
        let _ = state(&dir.join("keychain_probe"));
    }
    KEYRING.load(Ordering::Relaxed) == KEYRING_MISSING
}

#[cfg(mobile)]
pub fn keychain_missing(_: &Path) -> bool {
    false
}

/// The id the keychain entries are named after, taken before a delete-all wipes the data folder that holds it.
pub fn held_id(dir: &Path) -> Option<String> {
    let _guard = one_at_a_time();
    if !OS_STORE.load(Ordering::Relaxed) {
        return None;
    }
    keychain_id(dir).ok()
}

/// Removes every kept secret (keychain and plain files) and returns the names that could not be removed.
/// `id` is what `held_id` returned before the wipe.
pub fn remove_all(dir: &Path, id: Option<String>) -> Vec<String> {
    let _guard = one_at_a_time();
    reads().clear();
    #[cfg(desktop)]
    let unlocated = OS_STORE.load(Ordering::Relaxed) && id.is_none();
    #[cfg(mobile)]
    let unlocated = false;
    #[cfg(desktop)]
    let store = Layered { primary: primary_named(dir, id.ok_or_else(|| SecretError::Unavailable("no keychain id".into()))), fallback: FileStore { dir } };
    #[cfg(mobile)]
    let store = {
        let _ = id;
        Layered { primary: primary(dir), fallback: FileStore { dir } }
    };
    let mut left = Vec::new();
    for name in KEPT_IN_KEYCHAIN {
        if let Err(e) = store.delete(name) {
            log::warn!("secret delete name={name} backend={} result={}", backend(), outcome::<()>(&Err(e)));
            left.push(name.to_string());
        } else if unlocated {
            left.push(name.to_string());
        }
    }
    left
}

/// At start, off the main thread: sweeps leftover plain copies and records a problem for any that will not go.
pub fn start(app: &tauri::AppHandle) {
    use tauri::Manager;
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let Some(state) = app.try_state::<crate::commands::AppState>() else { return };
    let dir = state.data_dir.clone();
    tasks.spawn_job("secrets_sweep", move |_| {
        let stuck = sweep_stale_copies(&dir);
        if !stuck.is_empty() {
            crate::problems::record(moth_core::problem_report::ProblemKind::Sync, moth_core::i18n::i18n_key("Moth could not remove an old plain-text copy of a saved sign-in."), Some(&stuck.join(", ")));
        }
    });
}

/// At start: moves a leftover plain copy into the keychain and removes it, retrying the removal that failed before.
/// Returns the names whose plain copy is still there although the keychain holds the secret.
pub fn sweep_stale_copies(dir: &Path) -> Vec<String> {
    shrink_epic(dir);
    let _guard = one_at_a_time();
    reads().clear();
    let store = Layered { primary: primary(dir), fallback: FileStore { dir } };
    let mut stuck = Vec::new();
    for name in KEPT_IN_KEYCHAIN {
        match store.sweep_stale(name) {
            Ok(Sweep::Cleared) => log::info!("secret sweep name={name} result=cleared"),
            Ok(Sweep::Stuck(_)) => {
                log::warn!("secret sweep name={name} result=stuck");
                stuck.push(name.to_string());
            }
            Ok(Sweep::Nothing) => {}
            Err(_) => log::warn!("secret sweep name={name} result=fail"),
        }
    }
    stuck
}

/// Epic's saved reply was once kept whole (about 6 KB) and Windows Credential Manager refuses that much; only the
/// refresh token is ever read back, so the smaller form replaces it without asking anyone to sign in again.
fn shrink_epic(dir: &Path) {
    const ROOM: usize = 2000;
    let path = dir.join("epic_auth.json");
    let Ok(Some(bytes)) = load(&path) else { return };
    if bytes.len() <= ROOM {
        return;
    }
    let Ok(full) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return };
    let slim = moth_core::secrets::slim_epic_auth(&full);
    if slim.get("refresh_token").is_none() {
        return;
    }
    match serde_json::to_vec_pretty(&slim).map_err(anyhow::Error::from).and_then(|b| save(&path, &b)) {
        Ok(()) => log::info!("secret migrate name=epic_auth.json result=slimmed"),
        Err(_) => log::warn!("secret migrate name=epic_auth.json result=fail"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_read_is_reused_until_it_goes_stale_and_a_write_or_delete_drops_it() {
        let path = std::path::PathBuf::from("/data/steam_api_key");
        let key = (path.clone(), "id-1".to_string());
        let t0 = std::time::Instant::now();
        let mut cache = ReadCache::default();
        assert_eq!(cache.get(&key, t0), None);
        cache.put(key.clone(), t0, Some(b"abc".to_vec()));
        assert_eq!(cache.get(&key, t0 + READ_FRESH / 2), Some(Some(b"abc".to_vec())));
        assert_eq!(cache.get(&key, t0 + READ_FRESH), None, "a stale answer is asked again");
        assert_eq!(cache.get(&(path.clone(), "id-2".to_string()), t0), None, "another keychain id is another entry");
        cache.forget(&path);
        assert_eq!(cache.get(&key, t0), None);
        cache.put(key.clone(), t0, None);
        assert_eq!(cache.get(&key, t0), Some(None), "an absent answer is kept too");
        cache.clear();
        assert_eq!(cache.get(&key, t0), None);
    }

    #[test]
    fn plain_file_reads_are_never_kept_so_a_changed_file_reads_fresh() {
        let d = dir("plain-not-kept");
        let path = d.join("igdb_api_key");
        assert!(read_key(&path, &d).is_none());
        std::fs::write(&path, b"one").unwrap();
        assert_eq!(load(&path).unwrap(), Some(b"one".to_vec()));
        std::fs::write(&path, b"two").unwrap();
        assert_eq!(load(&path).unwrap(), Some(b"two".to_vec()));
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-secrets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[cfg(desktop)]
    #[test]
    fn an_answer_that_never_asked_the_keychain_does_not_end_the_wait() {
        let mut backoff = LockBackoff::default();
        backoff.note_locked(now_ms());
        track_in(&mut backoff, &Ok(None::<Vec<u8>>), now_ms());
        assert!(backoff.background_paused(now_ms()));
    }

    struct Reverse;
    impl Sealer for Reverse {
        fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            Ok(plain.iter().rev().copied().collect())
        }
        fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, OpenError> {
            if sealed.is_empty() { Err(OpenError::Other("empty".into())) } else { self.seal(sealed).map_err(OpenError::Other) }
        }
    }

    #[test]
    fn a_sealed_secret_is_never_written_as_plain_text_and_moves_over_from_the_file() {
        let d = dir("sealed");
        let sealed = SealedFiles { dir: &d, sealer: Some(&Reverse) };
        let layered = Layered { primary: SealedFiles { dir: &d, sealer: Some(&Reverse) }, fallback: FileStore { dir: &d } };
        FileStore { dir: &d }.set("sync_key", b"abc").unwrap();
        assert_eq!(layered.get("sync_key").unwrap().as_deref(), Some(&b"abc"[..]));
        assert!(!d.join("sync_key").exists());
        assert_eq!(std::fs::read(d.join("sync_key.sealed")).unwrap(), b"cba");
        assert_eq!(sealed.get("sync_key").unwrap().as_deref(), Some(&b"abc"[..]));
        layered.delete("sync_key").unwrap();
        assert!(!d.join("sync_key.sealed").exists());
    }

    #[test]
    fn a_sealed_file_without_a_sealer_is_locked_and_delete_clears_it_and_its_temp() {
        let d = dir("nosealer");
        SealedFiles { dir: &d, sealer: Some(&Reverse) }.set("sync_key", b"abc").unwrap();
        std::fs::write(d.join("sync_key.sealed.tmp"), b"x").unwrap();
        let none = SealedFiles { dir: &d, sealer: None };
        assert!(matches!(none.get("sync_key"), Err(SecretError::Locked(_))));
        assert_eq!(none.get("other").unwrap(), None);
        assert!(matches!(none.set("sync_key", b"1"), Err(SecretError::Unavailable(_))));
        none.delete("sync_key").unwrap();
        assert!(!d.join("sync_key.sealed").exists() && !d.join("sync_key.sealed.tmp").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[cfg(unix)]
    #[test]
    fn a_sealed_file_that_cannot_be_removed_is_locked() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("stuck");
        let sealed = SealedFiles { dir: &d, sealer: Some(&Reverse) };
        sealed.set("sync_key", b"abc").unwrap();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o500)).unwrap();
        let outcome = sealed.delete("sync_key");
        let still_there = d.join("sync_key.sealed").exists();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).unwrap();
        let _ = std::fs::remove_dir_all(d);
        assert_eq!(outcome.is_ok(), !still_there);
        assert!(outcome.is_ok() || matches!(outcome, Err(SecretError::Locked(_))));
    }

    #[test]
    fn without_the_keychain_secrets_live_in_owner_only_files() {
        let d = dir("file");
        let p = d.join("sync_key");
        assert!(!exists(&p));
        save(&p, b"abc").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"abc");
        assert_eq!(load_text(&p).as_deref(), Some("abc"));
        remove(&p).unwrap();
        assert!(!p.exists() && !exists(&p));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_name_that_climbs_out_of_the_folder_is_refused() {
        let d = dir("bad");
        assert!(save(&d.join("..").join("x").join("a b"), b"1").is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_keychain_id_is_made_once_and_a_damaged_one_is_never_replaced() {
        let d = dir("id");
        let first = keychain_id(&d).unwrap();
        assert_eq!(first.len(), 32);
        assert_eq!(keychain_id(&d).unwrap(), first);
        std::fs::write(d.join(ID_FILE), "not an id").unwrap();
        assert!(matches!(keychain_id(&d), Err(SecretError::Locked(_))));
        assert_eq!(std::fs::read_to_string(d.join(ID_FILE)).unwrap(), "not an id");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn plain_file_mode_leaves_no_keychain_id_behind() {
        let d = dir("noid");
        save(&d.join("sync_key"), b"abc").unwrap();
        assert!(!d.join(ID_FILE).exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_key_that_is_gone_reads_as_absent_so_the_person_signs_in_again() {
        struct Gone;
        impl Sealer for Gone {
            fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
                Ok(plain.to_vec())
            }
            fn open(&self, _: &[u8]) -> Result<Vec<u8>, OpenError> {
                Err(OpenError::KeyGone)
            }
        }
        let d = dir("gone");
        SealedFiles { dir: &d, sealer: Some(&Reverse) }.set("sync_key", b"abc").unwrap();
        assert_eq!(SealedFiles { dir: &d, sealer: Some(&Gone) }.get("sync_key").unwrap(), None);
        assert_eq!(OpenError::from_message("key gone".into()), OpenError::KeyGone);
        assert_eq!(OpenError::from_message("cannot open".into()), OpenError::Other("cannot open".into()));
        let _ = std::fs::remove_dir_all(d);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_locked_keyring_is_told_apart_from_a_missing_one_by_the_error_inside() {
        use dbus_secret_service::Error as Service;
        let of = |e: Service| classify(&keyring::Error::NoStorageAccess(Box::new(e)));
        assert_eq!(of(Service::Locked), KeychainFault::Denied);
        assert_eq!(of(Service::Prompt), KeychainFault::Denied);
        assert_eq!(of(Service::NoResult), KeychainFault::NoCollection);
        assert_eq!(classify(&keyring::Error::PlatformFailure(Box::new(Service::Unavailable))), KeychainFault::NoService);
        assert_eq!(classify(&keyring::Error::PlatformFailure(Box::new(Service::Parse))), KeychainFault::Other);
        assert_eq!(classify(&keyring::Error::TooLong("x".into(), 1)), KeychainFault::Other);
    }

    #[test]
    fn present_tells_locked_from_absent_and_saved() {
        let d = dir("present");
        let p = d.join("sync_key");
        assert!(!present(&p).unwrap());
        save(&p, b"abc").unwrap();
        assert!(present(&p).unwrap());
        remove(&p).unwrap();
        let _ = std::fs::remove_dir_all(d);
        let why = require(SecretState::Locked("keyring locked".into())).unwrap_err().to_string();
        assert!(why.contains("secret store is locked"), "{why}");
        assert!(require(SecretState::Present).unwrap() && !require(SecretState::Absent).unwrap());
    }

    #[test]
    fn delete_all_names_the_secrets_it_could_not_remove() {
        let d = dir("left");
        std::fs::create_dir_all(d.join("sync_key").join("inside")).unwrap();
        assert_eq!(remove_all(&d, None), vec!["sync_key".to_string()]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_whole_epic_reply_left_behind_shrinks_to_the_refresh_token() {
        let d = dir("epic");
        let whole = serde_json::json!({"access_token": "A".repeat(4000), "refresh_token": "R", "refresh_expires_at": "t", "account_id": "x", "id_token": "I".repeat(1500)});
        std::fs::write(d.join("epic_auth.json"), serde_json::to_vec(&whole).unwrap()).unwrap();
        assert!(sweep_stale_copies(&d).is_empty());
        let after: serde_json::Value = serde_json::from_slice(&std::fs::read(d.join("epic_auth.json")).unwrap()).unwrap();
        assert_eq!(after, serde_json::json!({"refresh_token": "R", "refresh_expires_at": "t", "account_id": "x"}));
        let _ = std::fs::remove_dir_all(d);
    }
}
