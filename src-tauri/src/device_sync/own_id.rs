use anyhow::Result;
use moth_core::events::chunk::{open, ChunkError, seal, SyncKey, NONCE_LEN};
use moth_core::events::{DeviceId, Event};
use rusqlite::Connection;
use uuid::Uuid;

use super::*;

pub(super) const VERIFIED_KEY: &str = "own_verified";

fn local_stamps(conn: &Connection, own: &DeviceId, first: u64, last: u64) -> Result<std::collections::BTreeMap<u64, moth_core::events::Hlc>> {
    let mut stmt = conn.prepare("SELECT json FROM event_log WHERE device = ?1 AND seq BETWEEN ?2 AND ?3")?;
    let rows = stmt.query_map(rusqlite::params![own.as_str(), first as i64, last as i64], |r| r.get::<_, String>(0))?;
    let mut out = std::collections::BTreeMap::new();
    for text in rows {
        let event: Event = serde_json::from_str(&text?)?;
        out.insert(event.id.seq, event.hlc);
    }
    Ok(out)
}

/// How far the own-id check has compared this device's chunks in one transport's place with the log (`sent_key`
/// names the transport, as in `Mend`).
pub(crate) fn compared_up_to(conn: &Connection, key: &SyncKey, sent_key: &str) -> Result<u64> {
    exported_up_to(conn, &out_key(&format!("{VERIFIED_KEY}@{sent_key}"), key))
}

pub(super) fn events_between(conn: &Connection, own: &DeviceId, first: u64, last: u64) -> Result<Vec<Event>> {
    let mut stmt = conn.prepare("SELECT json FROM event_log WHERE device = ?1 AND seq BETWEEN ?2 AND ?3 ORDER BY seq")?;
    let rows = stmt.query_map(rusqlite::params![own.as_str(), first as i64, last as i64], |r| r.get::<_, String>(0))?;
    let mut events = Vec::new();
    for text in rows {
        events.push(serde_json::from_str(&text?)?);
    }
    Ok(events)
}

/// How a transport replaces one of this device's own chunks by name: the range and the new bytes.
pub(crate) type Rewrite<'a> = &'a dyn Fn(u64, u64, &[u8]) -> Result<()>;

/// What a transport lends the own-chunk check: the export position it sends under (`sent_key`, which also
/// names the check's own keys) and how to replace a range by name.
pub(crate) struct Mend<'a> {
    pub sent_key: &'a str,
    pub rewrite: Rewrite<'a>,
}

/// Seals the same range again from the local log and hands it to `rewrite`; the log is never touched.
fn reseal_own(conn: &Connection, key: &SyncKey, own: &DeviceId, (first, last): (u64, u64), rewrite: Rewrite) -> Result<bool> {
    let events = events_between(conn, own, first, last)?;
    let bytes = seal(key, random_bytes::<NONCE_LEN>(), own, first, last, &events).map_err(|e| anyhow::anyhow!("{e}"))?;
    rewrite(first, last, &bytes)?;
    log::warn!("own chunk damaged; sealed again range={} events={}", moth_core::diag_log::range(first, last), events.len());
    Ok(true)
}

/// What one look at a listed own chunk found.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Probe {
    /// The bytes could not be fetched: nothing is known about the chunk.
    Unread,
    Opens,
    /// Read, and does not open under the current key (damaged, or sealed under another code).
    Broken,
    Newer,
}

/// What looking at an own range needs: the pass's own chunks and how to read them, this code's export position,
/// the transport's hooks and what this pass has found out about each listed chunk so far.
pub(super) struct Look<'a, T, R> {
    pub(super) conn: &'a Connection,
    pub(super) key: &'a SyncKey,
    pub(super) own: &'a DeviceId,
    pub(super) chunks: &'a [(u64, u64, T)],
    pub(super) read: R,
    pub(super) exported: u64,
    pub(super) mend: Mend<'a>,
    pub(super) seen: std::cell::RefCell<std::collections::HashMap<usize, Probe>>,
}

impl<T, R: Fn(&T) -> Result<Vec<u8>, String>> Look<'_, T, R> {
    /// Reads and opens listed chunk `index` and remembers the outcome for the rest of the pass.
    fn open_now(&self, index: usize) -> (Probe, Vec<Event>) {
        let (first, last, source) = &self.chunks[index];
        let (probe, events) = match (self.read)(source) {
            Err(_) => (Probe::Unread, Vec::new()),
            Ok(bytes) => match open(self.key, self.own, *first, *last, &bytes) {
                Ok(chunk) => (Probe::Opens, chunk.events),
                Err(ChunkError::Format(_)) => (Probe::Newer, Vec::new()),
                Err(_) => (Probe::Broken, Vec::new()),
            },
        };
        self.seen.borrow_mut().insert(index, probe);
        (probe, events)
    }

    /// What a chunk was found to be, reading it only if the pass has not looked at it yet.
    fn status(&self, index: usize) -> Probe {
        let known = self.seen.borrow().get(&index).copied();
        known.unwrap_or_else(|| self.open_now(index).0)
    }
}

/// Opens the copies of one own range; answers whether one that opens differs from the log (another install
/// writes under this id). A range none of whose copies opens is sealed again from the log when
/// `shared_id::mend_candidate` allows it, no other chunk that opens under this key covers it and nothing that
/// could not be read might. A read failure means unknown, never damaged.
pub(super) fn look_at_range<T>(look: &Look<T, impl Fn(&T) -> Result<Vec<u8>, String>>, range: (u64, u64), mended: &mut Vec<(u64, u64)>) -> Result<bool> {
    use moth_core::events::shared_id::{covered, differs_from_log, inside_wider, mend_candidate, overlaps};
    let (first, last) = range;
    let (mut opened, mut failed, mut newer, mut unknown) = (Vec::new(), false, false, false);
    for index in (0..look.chunks.len()).filter(|i| (look.chunks[*i].0, look.chunks[*i].1) == range) {
        let known = look.seen.borrow().get(&index).copied().filter(|p| *p != Probe::Opens);
        let (probe, events) = match known {
            Some(probe) => (probe, Vec::new()),
            None => look.open_now(index),
        };
        match probe {
            Probe::Opens => opened.push(events),
            Probe::Newer => newer = true,
            Probe::Broken => failed = true,
            Probe::Unread => unknown = true,
        }
    }
    if !opened.is_empty() {
        let stamps = local_stamps(look.conn, look.own, first, last)?;
        return Ok(opened.iter().any(|events| differs_from_log(&stamps, events, crate::compaction::mark(look.conn, look.own))));
    }
    if unknown || !mend_candidate(last, look.exported, failed, newer) {
        return Ok(false);
    }
    let (mut good, mut maybe, mut wider) = (Vec::new(), Vec::new(), false);
    for index in (0..look.chunks.len()).filter(|i| (look.chunks[*i].0, look.chunks[*i].1) != range && overlaps((look.chunks[*i].0, look.chunks[*i].1), range)) {
        let other = (look.chunks[index].0, look.chunks[index].1);
        match look.status(index) {
            Probe::Opens => good.push(other),
            Probe::Unread => maybe.push(other),
            Probe::Broken => wider |= inside_wider(range, &[other]) && mend_candidate(other.1, look.exported, true, false),
            Probe::Newer => {}
        }
    }
    good.extend(mended.iter().copied());
    maybe.extend(good.iter().copied());
    if covered(range, &good) || covered(range, &maybe) || wider {
        return Ok(false);
    }
    match reseal_own(look.conn, look.key, look.own, range, look.mend.rewrite) {
        Ok(true) => mended.push(range),
        Ok(false) => {}
        Err(e) => log::warn!("own chunk could not be sealed again range={} reason={}", moth_core::diag_log::range(first, last), moth_core::diag_log::value(&format!("{e:#}"))),
    }
    Ok(false)
}

/// Seals the stretches of `1..=exported` no listed chunk name touches (a chunk deleted from the shared place),
/// in chunk-sized pieces from the local log. Answers how many chunks were written.
pub(super) fn seal_holes(conn: &Connection, key: &SyncKey, own: &DeviceId, holes: &[(u64, u64)], rewrite: Rewrite) -> usize {
    let mut written = 0;
    for &(start, end) in holes {
        let mut position = start - 1;
        while position < end {
            let sealed = pending_events(conn, own, position).map(|events| events.into_iter().filter(|e| e.id.seq <= end).collect::<Vec<_>>());
            let Ok(events) = sealed else { break };
            let named_end = match events.last().map(|e| e.id.seq) {
                None => end,
                Some(last) if pending_events(conn, own, last).is_ok_and(|rest| rest.first().is_none_or(|e| e.id.seq > end)) => end,
                Some(last) => last,
            };
            let result = seal(key, random_bytes::<NONCE_LEN>(), own, position + 1, named_end, &events).map_err(|e| anyhow::anyhow!("{e}")).and_then(|bytes| rewrite(position + 1, named_end, &bytes));
            if let Err(e) = result {
                log::warn!("missing own chunk could not be sealed again range={} reason={}", moth_core::diag_log::range(position + 1, named_end), moth_core::diag_log::value(&format!("{e:#}")));
                break;
            }
            log::warn!("own chunk missing; sealed again range={} events={}", moth_core::diag_log::range(position + 1, named_end), events.len());
            written += 1;
            position = named_end;
        }
    }
    written
}

pub(super) const RECHECK_KEY: &str = "own_recheck";
pub(super) const RECHECK_AT_KEY: &str = "own_recheck_at";
const TRANSPORT_KEYS: [&str; 2] = [OUT_KEY, "sync_out_drive"];

/// Copies the checked position and sweep rows written before each transport kept its own (`own_verified:<fp>`,
/// `own_recheck:<fp>`, `own_recheck_at:<fp>`) to the per-transport keys, once, and removes the old ones.
fn seed_markers(conn: &Connection) {
    let old: Vec<(String, String)> = conn
        .prepare("SELECT key, value FROM install WHERE key GLOB 'own_verified:*' OR key GLOB 'own_recheck:*' OR key GLOB 'own_recheck_at:*'")
        .and_then(|mut stmt| stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default();
    for (key, value) in old {
        let Some((base, fingerprint)) = key.split_once(':') else { continue };
        for sent in TRANSPORT_KEYS {
            let _ = conn.execute("INSERT OR IGNORE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![format!("{base}@{sent}:{fingerprint}"), value]);
        }
        let _ = conn.execute("DELETE FROM install WHERE key = ?1", [&key]);
    }
}

/// Whether the shared place holds chunks under this device's own id that this install did not write, and
/// mends this device's own damaged chunks. Chunks not compared before are opened once and the checked
/// position moves past them whatever the outcome; once a day a sweep opens every chunk of the own id, a slice
/// per pass (`shared_id::recheck`), so a copied install's late chunk, later damage and what could not be read
/// or mended are found again. The position and sweep keys are per transport (named by `mend.sent_key`).
pub(super) fn check_and_repair_own<T>(conn: &Connection, key: &SyncKey, own: &DeviceId, chunks: &[(u64, u64, T)], read: impl Fn(&T) -> Result<Vec<u8>, String>, mend: Mend, now: i64) -> Result<bool> {
    let ranges: Vec<(u64, u64)> = chunks.iter().map(|(f, l, _)| (*f, *l)).collect();
    let have = have_up_to(conn, own)?;
    if moth_core::events::shared_id::reaches_past_log(have, &ranges) {
        return Ok(true);
    }
    seed_markers(conn);
    let name = |base: &str| out_key(&format!("{base}@{}", mend.sent_key), key);
    let (marker, cursor_key, at_key) = (name(VERIFIED_KEY), name(RECHECK_KEY), name(RECHECK_AT_KEY));
    let verified = exported_up_to(conn, &marker)?;
    let (cursor, at) = (exported_up_to(conn, &cursor_key)?, install_number(conn, &at_key));
    let exported = exported_up_to(conn, &out_key(mend.sent_key, key))?;
    let sweep = moth_core::events::shared_id::recheck(at, cursor, now, u64::MAX, &ranges, moth_core::events::shared_id::RECHECK_BATCH);
    let mut looking = moth_core::events::shared_id::to_compare(verified, have, &ranges);
    let more: Vec<(u64, u64)> = sweep.batch.iter().copied().filter(|r| !looking.contains(r)).collect();
    looking.extend(more);
    looking.sort_by_key(|(first, last)| (std::cmp::Reverse(last - first), *last));
    let mut mended = Vec::new();
    let look = Look { conn, key, own, chunks, read, exported, mend, seen: Default::default() };
    for range in &looking {
        if look_at_range(&look, *range, &mut mended)? {
            return Ok(true);
        }
    }
    if cursor == 0 && sweep.started.is_some() && sweep.started != at {
        let holes = moth_core::events::shared_id::holes(exported.min(have), &ranges);
        seal_holes(conn, key, own, &holes, look.mend.rewrite);
    }
    let checked = moth_core::events::shared_id::verified_after(verified, have, &ranges);
    if checked != verified {
        record_export(conn, &marker, checked)?;
    }
    if sweep.cursor != cursor {
        record_export(conn, &cursor_key, sweep.cursor)?;
    }
    if let Some(started) = sweep.started.filter(|s| Some(*s) != at) {
        set_install_number(conn, &at_key, started);
    }
    Ok(false)
}

/// Another install writes under this device's id, so this install takes a new one. Its export
/// positions restart under the new id; what it wrote under the old id since the copy stays here.
pub(super) fn take_new_id(conn: &Connection) -> Result<DeviceId> {
    crate::db::write(conn, |tx| {
        let fresh = format!("d{}", Uuid::new_v4().simple());
        tx.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('device_id', ?1)", [&fresh])?;
        tx.execute("DELETE FROM install WHERE key LIKE 'sync_out%' OR key LIKE 'own_verified%' OR key LIKE 'own_recheck%' OR key LIKE 'own_repacked%'", [])?;
        crate::set_events::forget_step_marks(tx)?;
        Ok(DeviceId::new(fresh)?)
    })
}

/// Checks the shared place for chunks under this device's id that are not this install's; when found,
/// switches to a new id and says so. Answers the id to use for the rest of the pass.
pub(crate) fn guard_own_id<T>(conn: &Connection, key: &SyncKey, own: DeviceId, chunks: &[(u64, u64, T)], read: impl Fn(&T) -> Result<Vec<u8>, String>, mend: Mend) -> Result<DeviceId> {
    if !check_and_repair_own(conn, key, &own, chunks, read, mend, chrono::Utc::now().timestamp())? {
        return Ok(own);
    }
    switch_shared_id(conn, own)
}

/// Takes a new id for an install whose id another install writes under, and records the problem.
pub(crate) fn switch_shared_id(conn: &Connection, own: DeviceId) -> Result<DeviceId> {
    let fresh = take_new_id(conn)?;
    crate::diag::note_device(fresh.as_str());
    log::warn!("another install writes under this device id; took a new one old={} new={}", moth_core::diag_log::short_id(own.as_str()), moth_core::diag_log::short_id(fresh.as_str()));
    crate::problems::record(moth_core::problem_report::ProblemKind::Sync, moth_core::i18n::i18n_key("Another copy of Moth was writing under this device's name, so this one took a new name. Things you changed here since the data folder was copied stay on this device."), None);
    Ok(fresh)
}

/// Looks after the pre-log stream's chunks like the own ones (the same coverage rules, its own export position
/// `sync_out_prelog:<fp>` or the transport's), so a stream another code overwrote is sealed again under this one.
/// A problem here never stops the pass, and a stream found shared is left as it is.
pub(crate) fn repair_stream<T>(conn: &Connection, key: &SyncKey, stream: &DeviceId, chunks: &[(u64, u64, T)], read: impl Fn(&T) -> Result<Vec<u8>, String>, mend: Mend) {
    if let Err(e) = check_and_repair_own(conn, key, stream, chunks, read, mend, chrono::Utc::now().timestamp()) {
        log::warn!("pre-log chunks could not be checked reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}
