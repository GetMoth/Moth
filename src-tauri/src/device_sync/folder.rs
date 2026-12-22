use std::path::{Path, PathBuf};

use anyhow::Result;
use moth_core::events::chunk::{chunk_name, SyncKey, NONCE_LEN};
use moth_core::events::DeviceId;
use moth_core::sync_compat::{self, SyncLevel};
use moth_core::sync_failure::{SyncReason, SyncStep, SyncVia};
use rusqlite::{Connection, OptionalExtension};
use tauri::Manager;

use crate::commands::AppState;
use crate::{secrets, session_events};
use super::*;

fn repair_prelog(conn: &Connection, root: &Path, key: &SyncKey) {
    let Ok(Some(stream)) = session_events::existing_prelog_stream(conn) else { return };
    let rewrite = |first, last, bytes: &[u8]| write_chunk_file(&ensure_stream_dir(root, &stream)?, &chunk_name(first, last), bytes);
    repair_stream(conn, key, &stream, &stream_chunks(root, &stream), |p| read_file(p), Mend { sent_key: PRELOG_OUT_KEY, rewrite: &rewrite });
}

/// Keeps this device's sealed `moth-about` file (its sync level) in its folder, writing it only when it is missing,
/// unreadable under this key or says another level. Never fails the pass: it only feeds the version notice.
fn write_about(root: &Path, key: &SyncKey, own: &DeviceId) {
    let level = SyncLevel::THIS_BUILD;
    let written = (|| -> Result<()> {
        let dir = ensure_stream_dir(root, own)?;
        let path = dir.join(sync_compat::ABOUT_FILE);
        if read_file(&path).is_ok_and(|bytes| sync_compat::open_about(key, own, &bytes) == Some(level)) {
            return Ok(());
        }
        write_chunk_file(&dir, sync_compat::ABOUT_FILE, &sync_compat::seal_about(key, random_bytes::<NONCE_LEN>(), own, level))
    })();
    if let Err(e) = written {
        log::debug!("sync level not written reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

/// Reads another device's `moth-about` file, when there is one that opens under this key, into the peer ledger.
/// A missing or unreadable file changes nothing: the device may be a build from before the advert, or a LAN
/// hello may have said more.
/// Answers whether the device has an about file that does not open under this key: it was written under
/// another sync code.
fn read_about(conn: &Connection, dir: &Path, key: &SyncKey, device: &DeviceId) -> bool {
    if crate::sync_peers::is_forgotten(conn, device.as_str()) {
        return false;
    }
    let path = dir.join(sync_compat::ABOUT_FILE);
    let Ok(bytes) = read_file(&path) else { return false };
    match sync_compat::open_about(key, device, &bytes) {
        Some(level) => {
            crate::sync_peers::note_level(conn, device.as_str(), Some(level));
            false
        }
        None => true,
    }
}

/// Keeps this device's sealed `moth-held` file (its held-event vector receipt) in its folder, writing it only when
/// it is missing, unreadable under this key, or its held vector changed. Never fails the pass.
fn write_held(conn: &Connection, root: &Path, key: &SyncKey, own: &DeviceId) {
    let written = (|| -> Result<()> {
        let held = crate::sync_peers::held_for_receipt(conn)?;
        let dir = ensure_stream_dir(root, own)?;
        let path = dir.join(sync_compat::HELD_FILE);
        if read_file(&path).is_ok_and(|bytes| sync_compat::open_held(key, own, &bytes).as_ref() == Some(&held)) {
            return Ok(());
        }
        write_chunk_file(&dir, sync_compat::HELD_FILE, &sync_compat::seal_held(key, random_bytes::<NONCE_LEN>(), own, &held))
    })();
    if let Err(e) = written {
        log::debug!("sync receipt not written reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

/// Reads another device's sealed `moth-held` receipt, when one exists and opens under this key, into the peer ledger.
fn read_held(conn: &Connection, dir: &Path, key: &SyncKey, device: &DeviceId) {
    if crate::sync_peers::is_forgotten(conn, device.as_str()) {
        return;
    }
    let path = dir.join(sync_compat::HELD_FILE);
    let Ok(bytes) = read_file(&path) else { return };
    let Some(held) = sync_compat::open_held(key, device, &bytes) else { return };
    let mtime = std::fs::metadata(&path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or_else(|| chrono::Utc::now().timestamp());
    crate::sync_peers::note_folder_reached(conn, device.as_str(), &held, mtime);
}

/// Removes this device's own chunks, `moth-about`, and `moth-held` from the chosen shared folder after a sync key
/// rotation so the revoked key cannot decrypt old files and newly paired devices do not hit stale ciphertext.
pub(crate) fn clear_own_folder_streams(conn: &Connection) {
    let Ok(Some(folder)) = chosen_folder(conn) else { return };
    let Some(devices_root) = shared_devices_dir(&folder) else { return };
    let mut streams = Vec::new();
    if let Ok(own) = session_events::device_id(conn) {
        streams.push(own);
    }
    if let Ok(Some(prelog)) = session_events::existing_prelog_stream(conn) {
        streams.push(prelog);
    }
    for stream in streams {
        let dir = devices_root.join(stream.as_str());
        if !real_dir(&dir) {
            continue;
        }
        let mut targets: Vec<PathBuf> = chunk_files(&dir).into_iter().map(|(_, _, p)| p).collect();
        targets.push(dir.join(sync_compat::ABOUT_FILE));
        targets.push(dir.join(sync_compat::HELD_FILE));
        for path in targets {
            if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                if let Err(e) = std::fs::remove_file(&path) {
                    log::warn!("old-key folder file could not be removed reason={}", moth_core::diag_log::value(&e.to_string()));
                }
            }
        }
    }
}

fn import_device(conn: &Connection, dir: &Path, key: &SyncKey, device: &DeviceId, report: &mut Report) -> Result<()> {
    let foreign = read_about(conn, dir, key, device);
    read_held(conn, dir, key, device);
    let from = report.trouble.len();
    let result = import_chunks(conn, key, device, chunk_files(dir), |path| read_capped(path).map_err(|e| e.to_string()), report);
    for t in report.trouble[from..].iter_mut().filter(|t| t.reason == SyncReason::FileDamaged) {
        t.reason = moth_core::sync_failure::refusal_reason(foreign);
    }
    result
}

enum KeySource<'a> {
    Fixed(&'a SyncKey),
    FromDir(&'a Path),
}

/// One pass over a shared folder; see the README.
pub fn sync_folder(conn: &Connection, root: &Path, key: &SyncKey) -> Result<Report> {
    sync_folder_until(conn, root, key, &|| false)
}

/// `sync_folder` whose compaction and packing stop between steps once `stop` answers true (a delete, the exit).
pub fn sync_folder_until(conn: &Connection, root: &Path, key: &SyncKey, stop: &dyn Fn() -> bool) -> Result<Report> {
    sync_folder_with_key(conn, root, KeySource::Fixed(key), stop)
}

fn sync_folder_with_key(conn: &Connection, root: &Path, key_source: KeySource<'_>, stop: &dyn Fn() -> bool) -> Result<Report> {
    let _op = crate::diag::op("sync");
    let started = std::time::Instant::now();
    log::debug!("pass start transport=folder");
    let result = sync_folder_pass(conn, root, key_source, stop);
    log_pass("folder", &result, started);
    result
}

fn sync_folder_pass(conn: &Connection, root: &Path, key_source: KeySource<'_>, stop: &dyn Fn() -> bool) -> Result<Report> {
    let _pass = begin(conn)?;
    let loaded;
    let key = match key_source {
        KeySource::Fixed(k) => k,
        KeySource::FromDir(dir) => {
            loaded = load_or_create_key(&key_path(dir))?;
            &loaded
        }
    };
    let current = session_events::device_id(conn)?;
    let mine = stream_chunks(root, &current);
    let rewrite_own = |first, last, bytes: &[u8]| write_chunk_file(&ensure_stream_dir(root, &current)?, &chunk_name(first, last), bytes);
    answer_resend_asks(conn, root, &current);
    let own = guard_own_id(conn, key, current.clone(), &mine, |p| read_file(p), Mend { sent_key: OUT_KEY, rewrite: &rewrite_own })?;
    repair_prelog(conn, root, key);
    let exported = export_all(conn, root, key, &own);
    write_about(root, key, &own);
    let mut report = Report { exported: *exported.as_ref().unwrap_or(&0), ..Report::default() };
    let Some(entries) = shared_devices_dir(root).and_then(|d| std::fs::read_dir(d).ok()) else {
        at(exported, SyncStep::Send, SyncReason::NotWritten, None)?;
        return Ok(report);
    };
    let mut failure = None;
    let mut read = Vec::new();
    for entry in entries.flatten() {
        let Some(device) = entry.file_name().to_str().and_then(|n| DeviceId::new(n).ok()) else {
            continue;
        };
        if is_ours(conn, &own, &device) || !real_dir(&entry.path()) {
            continue;
        }
        match at(import_device(conn, &entry.path(), key, &device, &mut report), SyncStep::Merge, SyncReason::NotApplied, Some(&device)) {
            Ok(()) => read.push(device),
            Err(e) => {
                failure.get_or_insert(e);
            }
        }
    }
    withdraw_answered_asks(root, &own, &report, &read);
    crate::compaction::after_pass(conn, stop);
    if exported.is_ok() {
        if let Err(e) = repack_folder_at(conn, root, key, &own, stop, session_events::now_ms()) {
            log::warn!("own chunks could not be packed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
        }
    }
    at(finish(conn, &report), SyncStep::Merge, SyncReason::NotApplied, None)?;
    if exported.is_ok() && report.imported > 0 {
        if let Ok(extra) = export_all(conn, root, key, &own) {
            report.exported += extra;
        }
    }
    write_held(conn, root, key, &own);
    at(exported, SyncStep::Send, SyncReason::NotWritten, None)?;
    failure.map_or(Ok(report), Err)
}

/// Packs this device's old chunk files in the folder into pieces (`repack.rs`), as listed now (after the export).
pub(crate) fn repack_folder_at(conn: &Connection, root: &Path, key: &SyncKey, own: &DeviceId, stop: &dyn Fn() -> bool, now_ms: u64) -> Result<crate::repack::Repacked> {
    let chunks = stream_chunks(root, own);
    let write = |first, last, bytes: &[u8]| write_chunk_file(&ensure_stream_dir(root, own)?, &chunk_name(first, last), bytes);
    let size = |path: &PathBuf| std::fs::symlink_metadata(path).ok().filter(|m| m.is_file()).map(|m| m.len());
    let read = |path: &PathBuf| read_file(path);
    let remove = |path: &PathBuf| -> Result<()> {
        anyhow::ensure!(std::fs::symlink_metadata(path)?.is_file(), "{} is not a plain file", path.display());
        Ok(std::fs::remove_file(path)?)
    };
    let place = crate::repack::Place { sent_key: OUT_KEY, chunks: &chunks, size: &size, read: &read, write: &write, remove: &remove, overwrites: true };
    crate::repack::run_if_due(conn, key, own, &place, stop, now_ms)
}

const FOLDER_KEY: &str = "sync_folder";
const EVERY: std::time::Duration = std::time::Duration::from_secs(60);

pub(crate) fn chosen_folder(conn: &Connection) -> Result<Option<PathBuf>> {
    let text: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [FOLDER_KEY], |r| r.get(0)).optional()?;
    Ok(text.map(PathBuf::from))
}

/// Sets or clears the shared folder. It must be an existing real folder (not a link) given as an absolute path.
pub fn choose_folder(conn: &Connection, folder: Option<&str>) -> Result<()> {
    match folder {
        None => {
            conn.execute("DELETE FROM install WHERE key = ?1", [FOLDER_KEY])?;
        }
        Some(text) => {
            let path = Path::new(text);
            anyhow::ensure!(path.is_absolute() && real_dir(path), "pick an existing folder");
            conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![FOLDER_KEY, text])?;
        }
    }
    Ok(())
}

/// One pass if a folder is chosen; `None` when none is.
pub fn run_if_chosen(conn: &Connection, data_dir: &Path, stop: &dyn Fn() -> bool) -> Result<Option<Report>> {
    let Some(folder) = chosen_folder(conn)? else { return Ok(None) };
    if !folder.is_dir() {
        return at(Err(anyhow::anyhow!("{} is not a folder", folder.display())), SyncStep::Reach, SyncReason::FolderMissing, None);
    }
    Ok(Some(sync_folder_with_key(conn, &folder, KeySource::FromDir(data_dir), stop)?))
}

/// With no folder chosen no pass runs, so the tick takes a pass turn of its own for the daily compaction.
fn compact_alone(state: &AppState, stop: &dyn Fn() -> bool) {
    let Ok(conn) = state.open() else { return };
    compact_if_due(&conn, stop);
}

pub fn start(app: &tauri::AppHandle) {
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let app = app.clone();
    tasks.spawn_loop("device_sync", EVERY, EVERY, move |work| {
        let Some(state) = app.try_state::<AppState>() else { return };
        if secrets::background_paused() {
            log::debug!("folder pass skipped: the keychain was locked a short while ago");
            return;
        }
        let stop = || work.cancelled();
        let result = state.open().map_err(|e| anyhow::anyhow!(e)).and_then(|conn| {
            let result = run_if_chosen(&conn, &state.data_dir, &stop);
            crate::sync_problems::record(&conn, &[SyncVia::Folder], failures_of(SyncVia::Folder, &result));
            result
        });
        match result {
            Ok(Some(r)) => {
                if r.rejected > 0 || r.failed > 0 {
                    log::warn!("folder pass had refusals rejected={} failed={}", r.rejected, r.failed);
                }
                crate::problems::mark_fixed(moth_core::error_catalog::CatalogKind::SyncFolderMissing, None);
                crate::problems::mark_fixed(moth_core::error_catalog::CatalogKind::SyncFolderReadOnly, None);
            }
            Ok(None) => compact_alone(&state, &stop),
            Err(e) => {
                log::warn!("folder pass failed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
                crate::problems::record_known(moth_core::problem_report::ProblemKind::Sync, &format!("{e:#}"), moth_core::error_catalog::Source::Folder);
            }
        }
    });
}
