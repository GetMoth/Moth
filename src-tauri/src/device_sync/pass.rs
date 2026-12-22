use anyhow::Result;
use moth_core::events::DeviceId;
use rusqlite::Connection;

use crate::{console_events, repo, session_events, set_events};
use super::*;

/// Takes in the held changes whose time has come, and applies what they carry.
fn release_held(conn: &Connection) -> Result<()> {
    release_held_at(conn, session_events::now_ms())
}

pub(super) fn release_held_at(conn: &Connection, now_ms: u64) -> Result<()> {
    let (released, applied) = crate::live::locked(|| {
        crate::db::write(conn, |tx| {
            let released = session_events::release_due(tx, now_ms)?;
            if released.added == 0 {
                return Ok::<_, anyhow::Error>((released, 0));
            }
            let applied = set_events::apply_remote(tx, &repo::current_user(tx)?)?;
            console_events::reconcile(tx)?;
            crate::placement::reduce_placed_or_warn(tx);
            Ok((released, applied))
        })
    })?;
    if released.added > 0 {
        log::info!("clock skew released events={} applied={applied}", released.added);
        let notices = auto_merge_notices(conn);
        crate::data_changed::announce_with(moth_core::data_changed::after_pass(released.added, applied), notices);
    }
    Ok(())
}

/// Records local table changes as sets; run before taking anything in.
pub(crate) fn begin(conn: &Connection) -> Result<PassGuard> {
    let guard = PassGuard { _alone: take_pass_turn(conn)?, _running: PASSES.read().unwrap_or_else(|p| p.into_inner()), _counted: Counted::new() };
    crate::needs_repair::refuse_sync(conn)?;
    apply_pending_sets(conn)?;
    crate::live::locked(|| {
        crate::db::write(conn, |conn| {
            set_events::sync_identities(conn)?;
            set_events::sync_lists(conn)?;
            set_events::sync_settings(conn)?;
            set_events::retry_unapplied(conn)
        })
    })?;
    if let Err(e) = release_held(conn) {
        if e.downcast_ref::<session_events::ProjectionFailed>().is_none() {
            return Err(e);
        }
        log::warn!("held changes not applied; kept for the next pass reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
    Ok(guard)
}

#[derive(Debug)]
pub(crate) struct PassGuard {
    _alone: Turn,
    _running: std::sync::RwLockReadGuard<'static, ()>,
    _counted: Counted,
}

static RUNNING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Debug)]
struct Counted;

impl Counted {
    fn new() -> Self {
        RUNNING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Counted
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Whether a sync pass is running on this device right now.
pub fn pass_running() -> bool {
    RUNNING.load(std::sync::atomic::Ordering::SeqCst) > 0
}

static PASSES: std::sync::RwLock<()> = std::sync::RwLock::new(());
static BUSY_FILES: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());
const PASS_TURN: std::time::Duration = std::time::Duration::from_secs(5);

fn take_pass_turn(conn: &Connection) -> Result<Turn> {
    take_pass_turn_within(conn.path().filter(|p| !p.is_empty()).map(std::path::PathBuf::from), PASS_TURN)
}

pub(crate) fn take_pass_turn_within(file: Option<std::path::PathBuf>, wait: std::time::Duration) -> Result<Turn> {
    let Some(file) = file else {
        return Ok(Turn(None));
    };
    let give_up = std::time::Instant::now() + wait;
    loop {
        {
            let mut busy = BUSY_FILES.lock().unwrap_or_else(|p| p.into_inner());
            if !busy.contains(&file) {
                busy.push(file.clone());
                return Ok(Turn(Some(file)));
            }
        }
        if std::time::Instant::now() >= give_up {
            anyhow::bail!("Another sync is still running, so this one was skipped.");
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

#[derive(Debug)]
pub(crate) struct Turn(Option<std::path::PathBuf>);

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(file) = self.0.take() {
            BUSY_FILES.lock().unwrap_or_else(|p| p.into_inner()).retain(|f| *f != file);
        }
    }
}

/// Delete-all holds this for writing: it waits for running passes and keeps new ones out.
pub(crate) fn block_passes() -> std::sync::RwLockWriteGuard<'static, ()> {
    PASSES.write().unwrap_or_else(|p| p.into_inner())
}

fn auto_merge_notices(conn: &Connection) -> Vec<moth_core::data_changed::DataNotice> {
    if !crate::data_changed::can_notify() {
        return Vec::new();
    }
    match crate::session_twins::auto_merge_after_sync(conn) {
        Ok(Some((text, targets))) => {
            log::info!("sync auto-merged identical_pairs={}", targets.len());
            let undo = crate::data_changed::app().and_then(|app| {
                use tauri::Manager;
                app.try_state::<crate::undo::UndoStore>().map(|store| store.push(crate::undo::UndoEntry::MergedTwins { targets }))
            });
            vec![moth_core::data_changed::DataNotice { text, undo }]
        }
        Ok(None) => Vec::new(),
        Err(e) => {
            log::warn!("sync auto-merge failed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
            Vec::new()
        }
    }
}

/// After events were taken in: sessions from consoles are reconciled (other devices' sets were applied with each chunk).
pub(crate) fn finish(conn: &Connection, report: &Report) -> Result<()> {
    let mut notices = Vec::new();
    if report.imported > 0 {
        crate::db::write(conn, console_events::reconcile)?;
        crate::placement::reduce_placed_or_warn(conn);
    }
    if report.imported > 0 || report.applied > 0 {
        notices = auto_merge_notices(conn);
    }
    crate::data_changed::announce_with(moth_core::data_changed::after_pass(report.imported, report.applied), notices);
    if report.applied > 0 {
        crate::data_changed::refill_covers();
    }
    Ok(())
}

/// Whether a device folder is this install's own: its id, or the pre-log stream it publishes.
pub(crate) fn is_ours(conn: &Connection, own: &DeviceId, device: &DeviceId) -> bool {
    device == own || session_events::existing_prelog_stream(conn).ok().flatten().as_ref() == Some(device)
}

/// How a transport's latest pass ended since Moth started, for "Test this device".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastPass {
    pub at: String,
    pub ok: bool,
    pub detail: String,
}

static LAST_PASSES: std::sync::Mutex<std::collections::BTreeMap<String, LastPass>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

fn remember_pass(transport: &str, result: &Result<Report>) {
    let name = if transport.starts_with("lan") { "lan" } else { transport };
    let detail = match result {
        Ok(r) => format!("exported {} imported {} applied {} failed {}", r.exported, r.imported, r.applied, r.failed),
        Err(e) => moth_core::diag_log::value(&format!("{e:#}")).trim_matches('"').chars().take(160).collect(),
    };
    let at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    LAST_PASSES.lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_string(), LastPass { at, ok: result.is_ok(), detail });
}

pub fn last_pass(transport: &str) -> Option<LastPass> {
    LAST_PASSES.lock().unwrap_or_else(|e| e.into_inner()).get(transport).cloned()
}

/// Seconds since any transport last finished a pass cleanly; none while none has since Moth started.
pub fn last_ok_secs() -> Option<i64> {
    use chrono::TimeZone;
    let now = chrono::Local::now();
    ["folder", "drive", "lan"]
        .iter()
        .filter_map(|t| last_pass(t).filter(|p| p.ok))
        .filter_map(|p| chrono::NaiveDateTime::parse_from_str(&p.at, "%Y-%m-%d %H:%M:%S").ok())
        .filter_map(|n| chrono::Local.from_local_datetime(&n).earliest())
        .map(|at| (now - at).num_seconds().max(0))
        .min()
}

/// The one summary line a finished pass leaves, for every transport.
pub(crate) fn log_pass(transport: &str, result: &Result<Report>, started: std::time::Instant) {
    let ms = started.elapsed().as_millis();
    remember_pass(transport, result);
    match result {
        Ok(r) if *r == Report::default() => log::debug!("pass end transport={transport} ms={ms} nothing_new"),
        Ok(r) => log::info!("pass end transport={transport} ms={ms} exported={} imported={} applied={} rejected={} failed={} paused={} held={}", r.exported, r.imported, r.applied, r.rejected, r.failed, r.paused, r.held),
        Err(e) => log::warn!("pass failed transport={transport} ms={ms} reason={}", moth_core::diag_log::value(&format!("{e:#}"))),
    }
}

/// Compacts the log under a pass of its own when it is due, for a transport whose pass holds none at its end.
pub(crate) fn compact_if_due(conn: &Connection, stop: &dyn Fn() -> bool) {
    if stop() || !crate::compaction::due(conn, session_events::now_ms()) {
        return;
    }
    match begin(conn) {
        Ok(_pass) => crate::compaction::after_pass(conn, stop),
        Err(e) => log::debug!("compaction waits: {e:#}"),
    }
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct PhonePassOutcome {
    pub changed: bool,
    pub log: Vec<String>,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn background_wanted(conn: &Connection, data_dir: &std::path::Path) -> bool {
    chosen_folder(conn).ok().flatten().is_some()
        || crate::lan_sync::peers(conn).is_ok_and(|p| !p.is_empty())
        || (crate::drive_sync::ENABLED && crate::drive_sync::token_state(data_dir) != moth_core::secrets::SecretState::Absent)
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn phone_pass(conn: &Connection, data_dir: &std::path::Path, unmetered: bool) -> PhonePassOutcome {
    use moth_core::sync_failure::SyncVia;
    let mut changed = false;
    let mut log = Vec::new();
    let never = || false;

    let folder = run_if_chosen(conn, data_dir, &never);
    crate::sync_problems::record(conn, &[SyncVia::Folder], failures_of(SyncVia::Folder, &folder));
    match folder {
        Ok(Some(r)) => {
            changed |= r.imported > 0 || r.applied > 0;
            log.push(format!("INFO|sync|background pass via=folder exported={} imported={} applied={} rejected={} failed={}", r.exported, r.imported, r.applied, r.rejected, r.failed));
        }
        Ok(None) => {}
        Err(e) => log.push(format!("WARN|sync|background pass failed via=folder reason={}", moth_core::diag_log::value(&format!("{e:#}")))),
    }

    if !unmetered {
        let has_network = (crate::drive_sync::ENABLED && crate::drive_sync::token_state(data_dir) != moth_core::secrets::SecretState::Absent)
            || crate::lan_sync::peers(conn).is_ok_and(|p| !p.is_empty());
        if has_network {
            log.push("INFO|sync|background pass skipped via=network reason=metered_network".into());
        }
        return PhonePassOutcome { changed, log };
    }

    let drive = crate::drive_sync::run_if_connected_in(conn, data_dir, &never);
    crate::sync_problems::record(conn, &[SyncVia::Drive], failures_of(SyncVia::Drive, &drive));
    match drive {
        Ok(Some(r)) => {
            changed |= r.imported > 0 || r.applied > 0;
            log.push(format!("INFO|sync|background pass via=drive exported={} imported={} applied={} rejected={} failed={}", r.exported, r.imported, r.applied, r.rejected, r.failed));
        }
        Ok(None) => {}
        Err(e) => log.push(format!("WARN|sync|background pass failed via=drive reason={}", moth_core::diag_log::value(&format!("{e:#}")))),
    }

    match crate::lan_sync::run_if_any(conn, data_dir, &never) {
        Ok(Some(pass)) => {
            changed |= pass.report.imported > 0 || pass.report.applied > 0;
            if pass.failures.is_empty() && pass.report.trouble.is_empty() {
                crate::sync_problems::record(conn, &[SyncVia::Network], Vec::new());
            }
            if let Some(logs_dir) = crate::paths::logs_dir_for_data(data_dir) {
                crate::lan_sync::note_long_silences_in(conn, &logs_dir);
            }
            log.push(format!("INFO|sync|background pass via=network exported={} imported={} applied={} unreachable={}", pass.report.exported, pass.report.imported, pass.report.applied, pass.failures.len()));
        }
        Ok(None) => {}
        Err(e) => log.push(format!("WARN|sync|background pass failed via=network reason={}", moth_core::diag_log::value(&format!("{e:#}")))),
    }

    PhonePassOutcome { changed, log }
}
