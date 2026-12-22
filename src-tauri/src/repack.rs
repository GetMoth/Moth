//! Packs this device's own old chunks in a shared place (folder or Drive) into a few pieces: the device's
//! snapshot there, so the chunk count and bytes stop growing with history. Which chunks go into which piece
//! is `moth_core::events::repack`; the rules and the reasoning are in review/ARCHITECTURE_REGISTER.md (A14,
//! "Compaction design") and src-tauri/README.md ("Own chunks packed into pieces").

use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

use anyhow::Result;
use moth_core::events::chunk::{open, seal, SyncKey, MAX_CHUNK_BYTES, NONCE_LEN};
use moth_core::events::repack::{self, Listed, MAX_PIECES_PER_RUN, SETTLE_MS};
use moth_core::events::{DeviceId, Event};
use rusqlite::{params, Connection, OptionalExtension};

use crate::device_sync::{compared_up_to, exported_up_to, have_up_to, out_key, random_bytes, Rewrite};

const DONE_KEY: &str = "own_repacked_at";
const EVERY_MS: u64 = 86_400_000;

/// A batch of events is kept well under the chunk cap, the same bound the export uses.
const MAX_BATCH_BYTES: u64 = (MAX_CHUNK_BYTES / 4 * 3) as u64;

/// What a transport lends the packing: its own chunks as listed this pass, how to size, read, write and remove
/// one, and whether writing a name replaces the listed file of that name (a folder does; Drive adds a copy).
pub(crate) struct Place<'a, T> {
    /// The transport's export position key (`Mend::sent_key`), which also names the packing's own marks.
    pub sent_key: &'a str,
    pub chunks: &'a [(u64, u64, T)],
    pub size: &'a dyn Fn(&T) -> Option<u64>,
    pub read: &'a dyn Fn(&T) -> Result<Vec<u8>, String>,
    pub write: Rewrite<'a>,
    pub remove: &'a dyn Fn(&T) -> Result<()>,
    pub overwrites: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Repacked {
    /// Pieces written this run.
    pub pieces: usize,
    /// Listed chunks removed because a piece now holds their range.
    pub removed: usize,
    /// Pieces the plan still wants: the run reached its cap or was stopped, so it is not recorded as done.
    pub left: usize,
}

fn done_key(sent_key: &str, key: &SyncKey) -> String {
    out_key(&format!("{DONE_KEY}@{sent_key}"), key)
}

/// Packing is due when it never ran for this transport and code, ran more than a day ago, or is recorded in the future.
pub(crate) fn due(conn: &Connection, sent_key: &str, key: &SyncKey, now_ms: u64) -> Result<bool> {
    let text: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [done_key(sent_key, key)], |r| r.get(0)).optional()?;
    Ok(text.and_then(|t| t.parse::<u64>().ok()).is_none_or(|at| at > now_ms || now_ms - at > EVERY_MS))
}

/// The last own seq before the first own event dated at or after `now - SETTLE_MS` (all of `have` when there is none).
fn settled_through(conn: &Connection, own: &DeviceId, now_ms: u64, have: u64) -> Result<u64> {
    let first_recent: Option<i64> = conn
        .query_row("SELECT seq FROM event_log WHERE device = ?1 AND wall_ms >= ?2 ORDER BY seq LIMIT 1", params![own.as_str(), now_ms.saturating_sub(SETTLE_MS) as i64], |r| r.get(0))
        .optional()?;
    Ok(first_recent.map_or(have, |seq| (seq.max(1) as u64) - 1))
}

/// The bytes the log still holds of an own range, one JSON line per event, leaving out events too large for any chunk.
fn kept_bytes(conn: &Connection, own: &DeviceId, first: u64, last: u64) -> Result<u64> {
    let bytes: i64 = conn.query_row(
        "SELECT coalesce(sum(n), 0) FROM (SELECT length(CAST(json AS BLOB)) + 1 AS n FROM event_log WHERE device = ?1 AND seq BETWEEN ?2 AND ?3) WHERE n <= ?4",
        params![own.as_str(), first as i64, last as i64, MAX_BATCH_BYTES as i64],
        |r| r.get(0),
    )?;
    Ok(bytes.max(0) as u64)
}

/// The own events of a range as the log holds them now, oldest first, without the ones too large for a chunk.
fn piece_events(conn: &Connection, own: &DeviceId, first: u64, last: u64) -> Result<Vec<Event>> {
    let mut stmt = conn.prepare("SELECT json FROM event_log WHERE device = ?1 AND seq BETWEEN ?2 AND ?3 ORDER BY seq")?;
    let mut events = Vec::new();
    for text in stmt.query_map(params![own.as_str(), first as i64, last as i64], |r| r.get::<_, String>(0))? {
        let text = text?;
        if text.len() as u64 + 1 > MAX_BATCH_BYTES {
            continue;
        }
        events.push(serde_json::from_str(&text)?);
    }
    Ok(events)
}

/// The seqs a listed own file holds, when it opens as that range of this device under this key (the check every
/// reader makes).
fn held<T>(key: &SyncKey, own: &DeviceId, place: &Place<T>, source: &T, (first, last): (u64, u64)) -> Option<BTreeSet<u64>> {
    let bytes = (place.read)(source).ok()?;
    let chunk = open(key, own, first, last, &bytes).ok()?;
    Some(chunk.events.iter().map(|e| e.id.seq).collect())
}

fn local_seqs(conn: &Connection, own: &DeviceId, first: u64, last: u64) -> Result<BTreeSet<u64>> {
    let mut stmt = conn.prepare("SELECT seq FROM event_log WHERE device = ?1 AND seq BETWEEN ?2 AND ?3")?;
    let rows = stmt.query_map(params![own.as_str(), first as i64, last as i64], |r| r.get::<_, i64>(0))?;
    Ok(rows.map(|r| r.map(|seq| seq.max(0) as u64)).collect::<rusqlite::Result<_>>()?)
}

/// Logs why a leftover stays; tests read the same line back.
fn keep(line: String) {
    log::warn!("{line}");
    #[cfg(test)]
    tests::KEPT.with(|kept| kept.borrow_mut().push(line));
}

/// Removes the listed names a failed removal left inside a wider name of the region (`repack::leftovers`), except
/// those inside a piece this run wrote. A leftover goes only when a listed copy of its covering piece opens and
/// holds, within the leftover's range, every event the leftover holds that is still kept (above the mark or still
/// in the log) and nothing outside the leftover (events compacted either before or after the piece was written are
/// excused); otherwise it stays and is logged.
fn remove_leftovers<T>(conn: &Connection, key: &SyncKey, own: &DeviceId, place: &Place<T>, region: &[(u64, u64)], written: &[(u64, u64)]) -> Result<usize> {
    let names: Vec<(u64, u64)> = place.chunks.iter().map(|(first, last, _)| (*first, *last)).collect();
    let mark = crate::compaction::mark(conn, own);
    let mut pieces: HashMap<(u64, u64), Option<BTreeSet<u64>>> = HashMap::new();
    let mut removed = 0;
    for (name, wide) in repack::leftovers(&names, region) {
        if written.iter().any(|piece| repack::inside(name, *piece)) {
            continue;
        }
        let piece = pieces.entry(wide).or_insert_with(|| place.chunks.iter().filter(|(f, l, _)| (*f, *l) == wide).find_map(|(_, _, source)| held(key, own, place, source, wide)));
        let Some(piece) = piece.as_ref() else {
            keep(format!("leftover own chunk kept: its piece does not open range={} piece={}", moth_core::diag_log::range(name.0, name.1), moth_core::diag_log::range(wide.0, wide.1)));
            continue;
        };
        let in_piece: BTreeSet<u64> = piece.range(name.0..=name.1).copied().collect();
        let local = local_seqs(conn, own, name.0, name.1)?;
        for (_, _, source) in place.chunks.iter().filter(|(f, l, _)| (*f, *l) == name) {
            let Some(had) = held(key, own, place, source, name) else {
                keep(format!("leftover own chunk kept: it does not open range={}", moth_core::diag_log::range(name.0, name.1)));
                continue;
            };
            let kept: BTreeSet<u64> = had.iter().copied().filter(|seq| *seq > mark || local.contains(seq)).collect();
            if !kept.is_subset(&in_piece) || !in_piece.is_subset(&had) {
                keep(format!(
                    "leftover own chunk kept: its piece holds other events range={} piece={} leftover={} in_piece={}",
                    moth_core::diag_log::range(name.0, name.1),
                    moth_core::diag_log::range(wide.0, wide.1),
                    kept.len(),
                    in_piece.len()
                ));
                continue;
            }
            match (place.remove)(source) {
                Ok(()) => removed += 1,
                Err(e) => log::warn!("leftover own chunk could not be removed range={} reason={}", moth_core::diag_log::range(name.0, name.1), moth_core::diag_log::value(&format!("{e:#}"))),
            }
        }
    }
    Ok(removed)
}

/// The own chunks the plan looks at, with what the log still holds of each and the largest listed copy's size.
fn region<T>(conn: &Connection, own: &DeviceId, place: &Place<T>, limit: u64) -> Result<Vec<Listed>> {
    let names: Vec<(u64, u64)> = place.chunks.iter().map(|(first, last, _)| (*first, *last)).collect();
    let mut out = Vec::new();
    for (first, last) in repack::chain(&names, limit) {
        let file_bytes = place.chunks.iter().filter(|(f, l, _)| (*f, *l) == (first, last)).filter_map(|(_, _, t)| (place.size)(t)).max();
        out.push(Listed { first, last, kept_bytes: kept_bytes(conn, own, first, last)?, file_bytes });
    }
    Ok(out)
}

/// Writes the pieces the plan wants (at most `MAX_PIECES_PER_RUN`, asking `stop` before each), then removes
/// every listed chunk inside each written piece, and then the leftovers an earlier failed removal kept inside a
/// piece (`remove_leftovers`). A piece that cannot be sealed is left out for this run; a write that fails ends
/// the run. Done is recorded only when nothing is left.
pub(crate) fn run_if_due<T>(conn: &Connection, key: &SyncKey, own: &DeviceId, place: &Place<T>, stop: &dyn Fn() -> bool, now_ms: u64) -> Result<Repacked> {
    if !due(conn, place.sent_key, key, now_ms)? {
        return Ok(Repacked::default());
    }
    let started = Instant::now();
    let have = have_up_to(conn, own)?;
    let exported = exported_up_to(conn, &out_key(place.sent_key, key))?;
    let compared = compared_up_to(conn, key, place.sent_key)?;
    let limit = repack::limit(exported, compared, have, settled_through(conn, own, now_ms, have)?);
    let listed = region(conn, own, place, limit)?;
    let plan = repack::pieces(&listed);
    let mut done = Repacked::default();
    let mut written = Vec::new();
    for (n, &(first, last)) in plan.iter().enumerate() {
        if n >= MAX_PIECES_PER_RUN || stop() {
            done.left = plan.len() - n;
            break;
        }
        let events = piece_events(conn, own, first, last)?;
        let bytes = match seal(key, random_bytes::<NONCE_LEN>(), own, first, last, &events) {
            Ok(bytes) => bytes,
            Err(e) => {
                log::warn!("own chunks could not be packed range={} reason={}", moth_core::diag_log::range(first, last), moth_core::diag_log::value(&e.to_string()));
                continue;
            }
        };
        if let Err(e) = (place.write)(first, last, &bytes) {
            log::warn!("own piece could not be written range={} reason={}", moth_core::diag_log::range(first, last), moth_core::diag_log::value(&format!("{e:#}")));
            done.left = plan.len() - n;
            break;
        }
        done.pieces += 1;
        written.push((first, last));
        for (f, l, source) in place.chunks.iter().filter(|(f, l, _)| repack::inside((*f, *l), (first, last))) {
            if place.overwrites && (*f, *l) == (first, last) {
                continue;
            }
            match (place.remove)(source) {
                Ok(()) => done.removed += 1,
                Err(e) => log::warn!("packed own chunk could not be removed range={} reason={}", moth_core::diag_log::range(*f, *l), moth_core::diag_log::value(&format!("{e:#}"))),
            }
        }
    }
    if !stop() {
        let ranges: Vec<(u64, u64)> = listed.iter().map(|c| (c.first, c.last)).collect();
        done.removed += remove_leftovers(conn, key, own, place, &ranges, &written)?;
    }
    if done.left == 0 {
        conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", params![done_key(place.sent_key, key), now_ms.to_string()])?;
    }
    if done.pieces > 0 || done.left > 0 {
        log::info!("own chunks packed pieces={} removed={} left={} ms={}", done.pieces, done.removed, done.left, started.elapsed().as_millis());
    }
    Ok(done)
}

#[cfg(test)]
#[path = "sync/repack_tests.rs"]
mod tests;
