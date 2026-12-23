use super::*;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use moth_core::events::chunk::SyncKey;
use moth_core::events::lan::{fault_of, refusal_due, Fault};
use rusqlite::Connection;

use crate::device_sync::Report;

/// Tries each address a peer's name resolves to until one answers.
pub(super) fn reach(conn: &Connection, key: &SyncKey, entry: &str) -> Result<Report> {
    let addrs = resolve_all(entry)?;
    let mut last = None;
    let began = Instant::now();
    for attempt in 0..2 {
        for addr in &addrs {
            match connect(conn, key, *addr) {
                Ok(report) => return Ok(report),
                Err(e) => last = Some(e),
            }
        }
        let quick = began.elapsed() < QUICK_FAILURE;
        let transient = last.as_ref().is_some_and(|e| fault_of(&format!("{e:#}")) == Fault::Unreachable);
        if attempt == 1 || cfg!(test) || !(quick && transient) {
            break;
        }
        std::thread::sleep(RETRY_AFTER);
    }
    Err(last.expect("resolve_all returns at least one address").context(format!("{} address(es) tried", addrs.len())))
}

/// What one pass over the saved peers did, and which peers it could not finish with.
#[derive(Default)]
pub struct PeerPass {
    pub report: Report,
    pub failures: Vec<PeerFailure>,
}

pub struct PeerFailure {
    pub peer: String,
    pub fault: Fault,
    pub sentence: String,
}

pub(super) fn refusal_key(peer: &str, fault: Fault) -> String {
    format!("lan_refused:{}:{peer}", fault.token())
}

/// Tells the person about a refusal at once, but at most once a day for the same peer and refusal;
/// a peer that is merely unreachable is left to the log, since it may only be off.
fn report_refusal(conn: &Connection, peer: &str, fault: Fault, now: i64) {
    if !fault.is_refusal() {
        return;
    }
    let key = refusal_key(peer, fault);
    let last = install_value(conn, &key).ok().flatten().and_then(|t| t.parse::<i64>().ok());
    if !refusal_due(last, now) {
        return;
    }
    let _ = conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![key, now.to_string()]);
    let sentence = fault.sentence(moth_core::i18n::Lang::English, peer);
    if fault == Fault::NoAnswer {
        crate::problems::record_catalog(moth_core::problem_report::ProblemKind::Sync, moth_core::error_catalog::CatalogKind::UnreadableChunk, Some(&sentence));
    } else {
        crate::problems::record(moth_core::problem_report::ProblemKind::Sync, &sentence, None);
    }
}

pub(super) const SILENT_AFTER_SECS: i64 = 24 * 60 * 60;

pub(super) fn long_silent(peers: &[moth_core::sync_status::PeerFacts]) -> Vec<String> {
    peers.iter().filter(|p| p.last_seen_secs.is_some_and(|s| s > SILENT_AFTER_SECS)).map(|p| p.name.clone()).collect()
}

fn silences_paused(conn: &Connection) -> bool {
    crate::secrets::background_paused() || crate::needs_repair::is_set(conn)
}

fn current_silent_peers(conn: &Connection) -> Vec<String> {
    if !peers(conn).is_ok_and(|p| !p.is_empty()) {
        return Vec::new();
    }
    crate::sync_peers::roster(conn, chrono::Utc::now().timestamp())
        .map(|r| long_silent(&r.peers))
        .unwrap_or_default()
}

pub(super) fn note_long_silences(conn: &Connection) {
    use moth_core::error_catalog::CatalogKind::LanDeviceUnreachable;
    if silences_paused(conn) {
        return;
    }
    let silent = current_silent_peers(conn);
    for name in &silent {
        crate::problems::record_catalog(moth_core::problem_report::ProblemKind::Sync, LanDeviceUnreachable, Some(name));
    }
    if silent.is_empty() {
        crate::problems::mark_fixed(LanDeviceUnreachable, None);
    }
}

pub fn note_long_silences_in(conn: &Connection, logs_dir: &std::path::Path) {
    use moth_core::error_catalog::CatalogKind::LanDeviceUnreachable;
    if silences_paused(conn) {
        return;
    }
    let silent = current_silent_peers(conn);
    for name in &silent {
        crate::problems::record_catalog_in(logs_dir, moth_core::problem_report::ProblemKind::Sync, LanDeviceUnreachable, Some(name));
    }
    if silent.is_empty() {
        crate::problems::mark_fixed_in(logs_dir, LanDeviceUnreachable, None);
    }
}

/// Reconciles the open "Can't reach" notice after peer list changes (e.g. forgetting a device or
/// removing saved LAN peers) without triggering automatic problem-report prompts.
pub fn reconcile_silences(conn: &Connection) {
    if let Some(dir) = crate::problems::logs() {
        reconcile_silences_in(conn, dir);
    }
}

pub fn reconcile_silences_in(conn: &Connection, logs_dir: &std::path::Path) {
    use moth_core::error_catalog::CatalogKind::LanDeviceUnreachable;
    let silent = current_silent_peers(conn);
    crate::problems::reconcile_open_catalog_in(logs_dir, LanDeviceUnreachable, &silent);
}

/// One pass over every saved peer. A peer that is off or refuses is skipped and listed, and stops
/// nothing for the others; `stop` is asked between peers so a delete or the exit is not kept waiting.
pub fn sync_peers(conn: &Connection, key: &SyncKey, stop: &dyn Fn() -> bool) -> Result<PeerPass> {
    pass_over_peers(conn, key, stop, true)
}

/// The pass right after a pairing: the other device may not be listening yet, so a refusal is not a problem to report.
pub fn sync_peers_quietly(conn: &Connection, key: &SyncKey, stop: &dyn Fn() -> bool) -> Result<PeerPass> {
    pass_over_peers(conn, key, stop, false)
}

fn pass_over_peers(conn: &Connection, key: &SyncKey, stop: &dyn Fn() -> bool, report: bool) -> Result<PeerPass> {
    let mut total = PeerPass::default();
    for entry in peers(conn)? {
        if stop() {
            log::info!("peer pass stopped before {}", moth_core::diag_log::value(&entry));
            break;
        }
        match reach(conn, key, &entry) {
            Ok(r) => {
                total.report.exported += r.exported;
                total.report.imported += r.imported;
                total.report.rejected += r.rejected;
                total.report.failed += r.failed;
                total.report.applied += r.applied;
                total.report.paused += r.paused;
                total.report.trouble.extend(r.trouble);
            }
            Err(e) => {
                let text = format!("{e:#}");
                let fault = fault_of(&text);
                log::info!("peer not reached fault={} reason={}", fault.token(), moth_core::diag_log::value(&text));
                if report {
                    report_refusal(conn, &entry, fault, chrono::Utc::now().timestamp());
                }
                let sentence = fault.sentence(crate::repo::language(conn), &entry);
                total.failures.push(PeerFailure { peer: entry, fault, sentence });
            }
        }
    }
    if !stop() && total.failures.iter().any(|f| f.fault == Fault::Unreachable) {
        for (peer, r) in follow_moved(conn, key, &total.failures) {
            total.report.exported += r.exported;
            total.report.imported += r.imported;
            total.report.rejected += r.rejected;
            total.report.failed += r.failed;
            total.report.applied += r.applied;
            total.report.paused += r.paused;
            total.report.trouble.extend(r.trouble);
            total.failures.retain(|f| f.peer != peer);
        }
    }
    crate::device_sync::compact_if_due(conn, stop);
    Ok(total)
}

static LAST_FIND: Mutex<Option<Instant>> = Mutex::new(None);
const FIND_EVERY: Duration = Duration::from_secs(60);
const FIND_FOR: Duration = Duration::from_millis(2500);

/// A saved address that no longer answers may belong to a device the router moved: the devices announce themselves under a tag the
/// sync code makes, so this looks for the tag of the device each unreachable address was kept for and, when it answers somewhere new,
/// saves that address instead. Returns, per old address, what the pass with the device found. At most once a minute.
fn follow_moved(conn: &Connection, key: &SyncKey, failures: &[PeerFailure]) -> Vec<(String, Report)> {
    if cfg!(test) {
        return vec![];
    }
    {
        let mut last = LAST_FIND.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < FIND_EVERY) {
            return vec![];
        }
        *last = Some(Instant::now());
    }
    let lost: Vec<(String, String)> = failures.iter().filter(|f| f.fault == Fault::Unreachable).filter_map(|f| Some((f.peer.clone(), crate::sync_peers::address_owner(conn, &f.peer).ok()??))).collect();
    if lost.is_empty() {
        return vec![];
    }
    let seen = {
        let _lock = crate::pairing_app::hold_multicast();
        crate::lan_find::browse(FIND_FOR)
    };
    let mut done = vec![];
    for (old, owner) in lost {
        let wanted = crate::lan_find::tag(key, &owner);
        let known = resolve_all(&old).unwrap_or_default();
        for addr in seen.iter().filter(|(t, a)| *t == wanted && !known.contains(a)).map(|(_, a)| *a) {
            let Ok(report) = connect(conn, key, addr) else { continue };
            let new = addr.to_string();
            let list: Vec<String> = peers(conn).unwrap_or_default().into_iter().map(|p| if p == old { new.clone() } else { p }).collect();
            if store_peers(conn, &list).is_ok() && crate::sync_peers::move_address(conn, &old, &new, &owner).is_ok() {
                log::info!("peer found at a new address");
            }
            done.push((old.clone(), report));
            break;
        }
    }
    done
}

/// One pass over the saved peers; `None` when there are none.
pub fn run_if_any(conn: &Connection, data_dir: &std::path::Path, stop: &dyn Fn() -> bool) -> Result<Option<PeerPass>> {
    if peers(conn)?.is_empty() {
        return Ok(None);
    }
    let key = crate::device_sync::load_or_create_key(&data_dir.join("sync_key"))?;
    sync_peers(conn, &key, stop).map(Some)
}
