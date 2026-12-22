use std::path::{Path, PathBuf};

use anyhow::Result;
use moth_core::events::chunk::SyncKey;

use crate::secrets;
use super::*;

fn save_key(path: &Path, key: &SyncKey) -> Result<()> {
    secrets::save(path, key.to_code().as_bytes())
}

static KEY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static KEY_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Changes whenever a new code is adopted, so a holder of a loaded key knows to load it again.
pub fn key_generation() -> u64 {
    KEY_GENERATION.load(std::sync::atomic::Ordering::SeqCst)
}

/// The key this profile syncs with, made on first use.
pub fn load_or_create_key(path: &Path) -> Result<SyncKey> {
    let _one_at_a_time = KEY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(bytes) = secrets::load(path)? {
        let text = String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("{}: not text", path.display()))?;
        return SyncKey::from_code(text.trim()).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()));
    }
    let key = SyncKey::from_bytes(random_bytes());
    save_key(path, &key)?;
    log::info!("pairing key made fingerprint={}", moth_core::diag_log::short_id(&key.fingerprint()));
    Ok(key)
}

/// The key this profile syncs with when it has one; never makes one, and says nothing when the store is locked.
pub(crate) fn existing_key(path: &Path) -> Option<SyncKey> {
    let _one_at_a_time = KEY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let text = String::from_utf8(secrets::load(path).ok()??).ok()?;
    SyncKey::from_code(text.trim()).ok()
}

/// Takes the key another device shows, replacing this profile's own.
pub fn adopt_key(path: &Path, code: &str) -> Result<SyncKey> {
    let key = SyncKey::from_code(code).map_err(|e| anyhow::anyhow!("{e}"))?;
    let _one_at_a_time = KEY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    save_key(path, &key)?;
    KEY_GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    log::info!("pairing code adopted fingerprint={}", moth_core::diag_log::short_id(&key.fingerprint()));
    Ok(key)
}

/// Replaces this profile's sync key with a fresh random one, revoking access for devices holding the old code.
pub fn rotate_key(path: &Path) -> Result<SyncKey> {
    let key = SyncKey::from_bytes(random_bytes());
    let _one_at_a_time = KEY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    save_key(path, &key)?;
    KEY_GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    log::info!("pairing key rotated fingerprint={}", moth_core::diag_log::short_id(&key.fingerprint()));
    Ok(key)
}

pub(crate) fn key_path(data_dir: &Path) -> PathBuf {
    data_dir.join("sync_key")
}
