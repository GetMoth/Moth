use anyhow::Result;
use moth_core::events::chunk::{open, ChunkError, SyncKey};
use moth_core::events::{DeviceId, Event};
use moth_core::sync_failure::{SyncReason, SyncStep};
use rusqlite::Connection;

use crate::{repo, session_events, set_events};
use super::*;

pub(crate) fn have_up_to(conn: &Connection, device: &DeviceId) -> Result<u64> {
    let seq: i64 = conn.query_row(
        "SELECT max(coalesce((SELECT max(seq) FROM event_log WHERE device = ?1), 0), coalesce((SELECT max(seq) FROM event_held WHERE device = ?1), 0))",
        [device.as_str()],
        |r| r.get(0),
    )?;
    Ok(seq as u64)
}

/// What became of one received chunk.
pub(crate) enum Taken {
    Imported(session_events::Imported),
    /// Refused: wrong key or damaged, with the reason. Later chunks may still be taken; the caller records the
    /// problem (`record_refusal`) unless a later chunk then holds the range.
    Refused(String),
    /// Written by a newer version of Moth: this device's events wait, and nothing after it is taken from that device.
    Paused,
}

/// Records that a received chunk could not be opened, as a sync problem.
pub(crate) fn record_refusal(first: u64, last: u64, why: &str) {
    crate::problems::record_catalog(moth_core::problem_report::ProblemKind::Sync, moth_core::error_catalog::CatalogKind::UnreadableChunk, Some(&format!("events {first} to {last}: {why}")));
}

pub(super) const APPLY_PENDING: &str = "sets_apply_pending";

/// Applies the received sets to the tables once, after a device's chunks are taken in. A chunk that added
/// events leaves `APPLY_PENDING` in its own transaction, so a pass that stops before this runs is applied by
/// the next `begin` before any local change is recorded.
pub(crate) fn apply_pending_sets(conn: &Connection) -> Result<usize> {
    crate::live::locked(|| {
        crate::db::write(conn, |tx| {
            let pending: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM install WHERE key = ?1)", [APPLY_PENDING], |r| r.get(0))?;
            if !pending {
                return Ok::<_, anyhow::Error>(0);
            }
            let applied = set_events::apply_remote(tx, &repo::current_user(tx)?)?;
            tx.execute("DELETE FROM install WHERE key = ?1", [APPLY_PENDING])?;
            Ok(applied)
        })
    })
}

/// Opens one received chunk and stores what is new in it; `apply_pending_sets` puts its sets in the tables.
pub(crate) fn take_chunk(conn: &Connection, key: &SyncKey, device: &DeviceId, first: u64, last: u64, bytes: &[u8], report: &mut Report) -> Result<Taken> {
    let have = have_up_to(conn, device)?;
    let chunk = match open(key, device, first, last, bytes) {
        Ok(chunk) => chunk,
        Err(ChunkError::Format(version)) => {
            log::warn!("chunk refused peer={} range={} reason=newer_format format={version}; waiting for an update", moth_core::diag_log::short_id(device.as_str()), moth_core::diag_log::range(first, last));
            crate::problems::record(moth_core::problem_report::ProblemKind::Sync, moth_core::i18n::i18n_key("Another device saves its changes in a newer format than this Moth reads. Update Moth here; until then nothing more is taken from that device, and nothing is lost."), Some(&format!("events {first} to {last}: format {version}")));
            crate::sync_peers::note_format(conn, device.as_str(), u32::from(version), first);
            report.paused += 1;
            report.note(SyncStep::Receive, SyncReason::NewerFormat, device);
            return Ok(Taken::Paused);
        }
        Err(why) => {
            log::warn!("chunk refused peer={} range={} reason={}", moth_core::diag_log::short_id(device.as_str()), moth_core::diag_log::range(first, last), moth_core::diag_log::value(&why.to_string()));
            report.rejected += 1;
            return Ok(Taken::Refused(why.to_string()));
        }
    };
    crate::sync_peers::clear_format(conn, device.as_str(), last);
    let fresh: Vec<Event> = chunk.events.into_iter().filter(|e| e.id.seq > have).collect();
    let fresh_count = fresh.len();
    let imported = crate::live::locked(|| {
        crate::db::write(conn, |tx| {
            let imported = session_events::import(tx, &fresh)?;
            if imported.added > 0 {
                tx.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, '1')", [APPLY_PENDING])?;
            }
            Ok::<_, anyhow::Error>(imported)
        })
    })?;
    if !imported.held.is_empty() {
        note_held(device, &imported.held);
        report.held += imported.held.iter().map(|p| p.held).sum::<usize>();
    }
    if crate::diag::debug_on() {
        log::debug!("chunk taken peer={} range={} fresh={} added={}", moth_core::diag_log::short_id(device.as_str()), moth_core::diag_log::range(first, last), fresh_count, imported.added);
    }
    Ok(Taken::Imported(imported))
}

/// Says that another device's changes are being held back: a counted line per device for the developer log,
/// and one notice for the problem list.
fn note_held(sender: &DeviceId, held: &[moth_core::events::horizon::PeerSkew]) {
    for peer in held {
        log::info!("clock skew held peer={} sender={} events={} ahead_ms={}", moth_core::diag_log::short_id(peer.device.as_str()), moth_core::diag_log::short_id(sender.as_str()), peer.held, peer.ahead_ms);
    }
    crate::problems::record_catalog(moth_core::problem_report::ProblemKind::Sync, moth_core::error_catalog::CatalogKind::ClockOutOfStep, Some(&moth_core::events::horizon::describe(held)));
}

/// Takes in one device's chunks in order, stopping at a gap; `read` fetches a chunk's bytes.
pub(crate) fn import_chunks<T>(conn: &Connection, key: &SyncKey, device: &DeviceId, chunks: Vec<(u64, u64, T)>, read: impl Fn(&T) -> Result<Vec<u8>, String>, report: &mut Report) -> Result<()> {
    import_chunks_at(conn, key, device, chunks, read, report, chrono::Utc::now().timestamp())
}

/// `import_chunks` with the time in seconds given, which a read failure is dated and reported by. A range
/// held in several copies (Drive) is tried copy by copy; it only counts as unreadable when none reads. A chunk
/// that was refused or could not be read is recorded only if no later chunk then holds its range, and a refused
/// chunk overlapping a standing unreadable chunk waits until that file can be read.
pub(crate) fn import_chunks_at<T>(conn: &Connection, key: &SyncKey, device: &DeviceId, chunks: Vec<(u64, u64, T)>, read: impl Fn(&T) -> Result<Vec<u8>, String>, report: &mut Report, now: i64) -> Result<()> {
    let (all_refused, all_unread, held) = import_chunks_collect(conn, key, device, chunks, read, report, now)?;
    clear_held_unreadable(conn, device, Some(held), now);
    let (refused, unread) = moth_core::events::unreadable::standing(&all_refused, &all_unread, held);
    for (first, last, _) in &all_refused {
        if !refused.iter().any(|(f, l, _)| f == first && l == last) {
            crate::problems::mark_fixed(moth_core::error_catalog::CatalogKind::UnreadableChunk, Some(&format!("events {first} to {last}:")));
        }
    }
    for (first, last, why) in &refused {
        clear_unreadable(conn, device, *first, *last, now);
        record_refusal(*first, *last, why);
        report.note(SyncStep::Receive, SyncReason::FileDamaged, device);
    }
    for (first, last, why) in &unread {
        if note_unreadable(conn, device, *first, *last, why, now) {
            report.rejected += 1;
            report.note(SyncStep::Receive, SyncReason::FileUnreadable, device);
        }
    }
    Ok(())
}

/// The refusals and read failures of one device's pass with the highest seq held at the end, nothing recorded yet.
pub(super) type Failures = (Vec<(u64, u64, String)>, Vec<(u64, u64, String)>, u64);

pub(super) fn import_chunks_collect<T>(conn: &Connection, key: &SyncKey, device: &DeviceId, mut chunks: Vec<(u64, u64, T)>, read: impl Fn(&T) -> Result<Vec<u8>, String>, report: &mut Report, now: i64) -> Result<Failures> {
    let (mut refused, mut unread) = (Vec::new(), Vec::new());
    if crate::sync_peers::is_forgotten(conn, device.as_str()) {
        clear_held_unreadable(conn, device, None, now);
        return Ok((refused, unread, u64::MAX));
    }
    chunks.sort_by_key(|c| (c.0, c.1));
    let mut have = have_up_to(conn, device)?;
    clear_held_unreadable(conn, device, Some(have), now);
    for (first, last, source) in chunks {
        if last <= have {
            continue;
        }
        if first > have + 1 {
            log::info!("gap in chunks peer={} have={have} next_starts={first}; waiting for the missing ones", moth_core::diag_log::short_id(device.as_str()));
            break;
        }
        let bytes = match read(&source) {
            Ok(bytes) => bytes,
            Err(why) => {
                log::warn!("chunk unreadable peer={} range={} reason={}; retrying next pass", moth_core::diag_log::short_id(device.as_str()), moth_core::diag_log::range(first, last), moth_core::diag_log::value(&why));
                unread.push((first, last, why));
                continue;
            }
        };
        match take_chunk(conn, key, device, first, last, &bytes, report)? {
            Taken::Imported(imported) => {
                clear_unreadable(conn, device, first, last, now);
                if moth_core::events::sessions::owner_of(device.as_str()) != device.as_str() && imported.added > 0 {
                    log::info!("pre-log history taken stream={} events={}", moth_core::diag_log::short_id(device.as_str()), imported.added);
                }
                report.imported += imported.added;
                have = last;
            }
            Taken::Refused(why) => refused.push((first, last, why)),
            Taken::Paused => {
                clear_unreadable(conn, device, first, last, now);
                break;
            }
        }
    }
    report.applied += apply_pending_sets(conn)?;
    Ok((refused, unread, have))
}
