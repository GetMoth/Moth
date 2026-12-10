use crate::ipc::IpcResult;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use moth_core::events::chunk::{chunk_name, open, ChunkError, parse_chunk_name, seal, SyncKey, MAX_CHUNK_BYTES, MAX_EVENTS, NONCE_LEN};
use moth_core::events::{DeviceId, Event};
use moth_core::i18n::{tr, tr_with, Lang};
use moth_core::sync_compat::{self, SyncLevel};
use moth_core::sync_failure::{describe, SyncFailure, SyncFailureView, SyncReason, SyncStep, SyncVia};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::{Manager, State};
use uuid::Uuid;

use crate::commands::AppState;

use crate::{console_events, repo, secrets, session_events, set_events};

const OUT_KEY: &str = "sync_out";

/// Where the export position is kept: one per key, so adopting another code starts a full export under it.
pub(crate) fn out_key(base: &str, key: &SyncKey) -> String {
    format!("{base}:{}", key.fingerprint())
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub exported: usize,
    pub imported: usize,
    pub rejected: usize,
    pub failed: usize,
    pub applied: usize,
    pub paused: usize,
    pub held: usize,
    pub trouble: Vec<Trouble>,
}

/// One device's chunk or changes that a pass could not take, kept so the screen can say which step it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    pub step: SyncStep,
    pub reason: SyncReason,
    pub device: String,
}

impl Report {
    pub(crate) fn note(&mut self, step: SyncStep, reason: SyncReason, device: &DeviceId) {
        let device = moth_core::events::sessions::owner_of(device.as_str()).to_string();
        let trouble = Trouble { step, reason, device };
        if !self.trouble.contains(&trouble) {
            self.trouble.push(trouble);
        }
    }
}

/// An error that says which step of a pass it ended; shows as the error it wraps.
#[derive(Debug)]
pub(crate) struct StepError {
    pub step: SyncStep,
    pub reason: SyncReason,
    pub device: Option<String>,
    source: anyhow::Error,
}

impl std::fmt::Display for StepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#}", self.source)
    }
}

impl std::error::Error for StepError {}

pub(crate) fn at<T>(result: Result<T>, step: SyncStep, reason: SyncReason, device: Option<&DeviceId>) -> Result<T> {
    result.map_err(|source| anyhow::Error::new(StepError { step, reason, device: device.map(|d| moth_core::events::sessions::owner_of(d.as_str()).to_string()), source }))
}

pub(crate) fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).expect("the operating system has no random numbers to give");
    out
}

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

fn devices_dir(root: &Path) -> PathBuf {
    root.join("Moth").join("devices")
}

pub(crate) fn exported_up_to(conn: &Connection, out_key: &str) -> Result<u64> {
    let text: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [out_key], |r| r.get(0)).optional()?;
    Ok(text.and_then(|t| t.parse().ok()).unwrap_or(0))
}

pub(crate) fn record_export(conn: &Connection, out_key: &str, last: u64) -> Result<()> {
    conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![out_key, last.to_string()])?;
    Ok(())
}

/// A batch stays well under the chunk size cap, so one big backlog is sent as several chunks.
const MAX_BATCH_BYTES: usize = MAX_CHUNK_BYTES / 4 * 3;

/// This device's events after `after`, oldest first, at most one chunk's worth.
pub(crate) fn pending_events(conn: &Connection, own: &DeviceId, after: u64) -> Result<Vec<Event>> {
    let mut stmt = conn.prepare("SELECT json FROM event_log WHERE device = ?1 AND seq > ?2 AND seq < coalesce((SELECT min(seq) FROM event_held WHERE device = ?1), 9223372036854775807) ORDER BY seq LIMIT ?3")?;
    let mut events = Vec::new();
    let mut bytes = 0;
    for text in stmt.query_map(rusqlite::params![own.as_str(), after as i64, MAX_EVENTS as i64], |r| r.get::<_, String>(0))? {
        let text = text?;
        if text.len() + 1 > MAX_BATCH_BYTES {
            log::warn!("event too large for a chunk was left out of sync bytes={}", text.len());
            continue;
        }
        bytes += text.len() + 1;
        if bytes > MAX_BATCH_BYTES && !events.is_empty() {
            break;
        }
        events.push(serde_json::from_str(&text)?);
    }
    Ok(events)
}

const VERIFIED_KEY: &str = "own_verified";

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

fn events_between(conn: &Connection, own: &DeviceId, first: u64, last: u64) -> Result<Vec<Event>> {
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
enum Probe {
    /// The bytes could not be fetched: nothing is known about the chunk.
    Unread,
    Opens,
    /// Read, and does not open under the current key (damaged, or sealed under another code).
    Broken,
    Newer,
}

/// What looking at an own range needs: the pass's own chunks and how to read them, this code's export position,
/// the transport's hooks and what this pass has found out about each listed chunk so far.
struct Look<'a, T, R> {
    conn: &'a Connection,
    key: &'a SyncKey,
    own: &'a DeviceId,
    chunks: &'a [(u64, u64, T)],
    read: R,
    exported: u64,
    mend: Mend<'a>,
    seen: std::cell::RefCell<std::collections::HashMap<usize, Probe>>,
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
fn look_at_range<T>(look: &Look<T, impl Fn(&T) -> Result<Vec<u8>, String>>, range: (u64, u64), mended: &mut Vec<(u64, u64)>) -> Result<bool> {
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
fn seal_holes(conn: &Connection, key: &SyncKey, own: &DeviceId, holes: &[(u64, u64)], rewrite: Rewrite) -> usize {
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

const RECHECK_KEY: &str = "own_recheck";
const RECHECK_AT_KEY: &str = "own_recheck_at";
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
fn check_and_repair_own<T>(conn: &Connection, key: &SyncKey, own: &DeviceId, chunks: &[(u64, u64, T)], read: impl Fn(&T) -> Result<Vec<u8>, String>, mend: Mend, now: i64) -> Result<bool> {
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
fn take_new_id(conn: &Connection) -> Result<DeviceId> {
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

const PRELOG_OUT_KEY: &str = "sync_out_prelog";

/// Sends this device's own events and, once, its pre-log history stream, each under its own folder.
fn export_all(conn: &Connection, root: &Path, key: &SyncKey, own: &DeviceId) -> Result<usize> {
    let sent = export(conn, root, key, own, OUT_KEY)?;
    let Some(stream) = session_events::existing_prelog_stream(conn)? else { return Ok(sent) };
    let history = export(conn, root, key, &stream, PRELOG_OUT_KEY)?;
    if history > 0 {
        log::info!("pre-log history sent stream={} events={history}", moth_core::diag_log::short_id(stream.as_str()));
    }
    Ok(sent + history)
}

/// The chunk files of one stream's folder, only when the shared folders down to it are real folders.
fn stream_chunks(root: &Path, id: &DeviceId) -> Vec<(u64, u64, PathBuf)> {
    shared_devices_dir(root).map(|d| d.join(id.as_str())).filter(|d| real_dir(d)).map(|d| chunk_files(&d)).unwrap_or_default()
}

/// The stream's folder, made when it is not there; an error when any step is not a real folder.
fn ensure_stream_dir(root: &Path, id: &DeviceId) -> Result<PathBuf> {
    anyhow::ensure!(real_dir(root), "{} is not there", root.display());
    let dir = devices_dir(root).join(id.as_str());
    for step in [root.join("Moth"), devices_dir(root), dir.clone()] {
        ensure_real_dir(&step)?;
    }
    Ok(dir)
}

fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    read_capped(path).map_err(|e| e.to_string())
}

/// Looks after the pre-log stream's chunks like the own ones (the same coverage rules, its own export position
/// `sync_out_prelog:<fp>` or the transport's), so a stream another code overwrote is sealed again under this one.
/// A problem here never stops the pass, and a stream found shared is left as it is.
pub(crate) fn repair_stream<T>(conn: &Connection, key: &SyncKey, stream: &DeviceId, chunks: &[(u64, u64, T)], read: impl Fn(&T) -> Result<Vec<u8>, String>, mend: Mend) {
    if let Err(e) = check_and_repair_own(conn, key, stream, chunks, read, mend, chrono::Utc::now().timestamp()) {
        log::warn!("pre-log chunks could not be checked reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

fn repair_prelog(conn: &Connection, root: &Path, key: &SyncKey) {
    let Ok(Some(stream)) = session_events::existing_prelog_stream(conn) else { return };
    let rewrite = |first, last, bytes: &[u8]| write_chunk_file(&ensure_stream_dir(root, &stream)?, &chunk_name(first, last), bytes);
    repair_stream(conn, key, &stream, &stream_chunks(root, &stream), |p| read_file(p), Mend { sent_key: PRELOG_OUT_KEY, rewrite: &rewrite });
}

fn export(conn: &Connection, root: &Path, key: &SyncKey, own: &DeviceId, base: &str) -> Result<usize> {
    let dir = devices_dir(root).join(own.as_str());
    let out_key = out_key(base, key);
    let mut out = exported_up_to(conn, &out_key)?;
    if out > 0 && !chunk_files(&dir).iter().any(|(_, last, _)| *last == out) {
        out = 0;
    }
    anyhow::ensure!(real_dir(root), "{} is not there", root.display());
    let events = pending_events(conn, own, out)?;
    let Some(last) = events.last().map(|e| e.id.seq) else {
        return Ok(0);
    };
    let first = out + 1;
    let bytes = seal(key, random_bytes::<NONCE_LEN>(), own, first, last, &events).map_err(|e| anyhow::anyhow!("{e}"))?;
    ensure_stream_dir(root, own)?;
    let name = chunk_name(first, last);
    sweep_temp_files(&dir);
    write_chunk_file(&dir, &name, &bytes)?;
    record_export(conn, &out_key, last)?;
    log::debug!("chunk sent range={} events={}", moth_core::diag_log::range(first, last), events.len());
    Ok(events.len())
}

/// Writes a chunk to a temporary name, fsyncs it and renames it over `name`, so a reader sees the old file or the new one.
pub(crate) fn write_chunk_file(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let tmp = dir.join(format!(".tmp-{name}-{}", Uuid::new_v4().simple()));
    let written = (|| -> Result<()> {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&tmp, dir.join(name))?;
        Ok(())
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

fn sweep_temp_files(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_name().to_str().is_some_and(|n| n.starts_with(".tmp-")) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub(crate) fn real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

fn ensure_real_dir(path: &Path) -> Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => anyhow::ensure!(meta.is_dir(), "{} is not a folder", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir(path).with_context(|| format!("creating {}", path.display()))?,
        Err(e) => return Err(e).with_context(|| format!("looking at {}", path.display())),
    }
    anyhow::ensure!(real_dir(path), "{} is not a folder", path.display());
    Ok(())
}

/// The folder holding every device's chunks, only when it and the `Moth` folder above it are real folders.
pub(crate) fn shared_devices_dir(root: &Path) -> Option<PathBuf> {
    (real_dir(&root.join("Moth")) && real_dir(&devices_dir(root))).then(|| devices_dir(root))
}

fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    #[cfg(not(unix))]
    {
        a.len() == b.len() && a.modified().ok() == b.modified().ok()
    }
}

pub(crate) fn chunk_files(dir: &Path) -> Vec<(u64, u64, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let (first, last) = parse_chunk_name(e.file_name().to_str()?)?;
            let meta = std::fs::symlink_metadata(e.path()).ok()?;
            (meta.is_file() && meta.len() as usize <= MAX_CHUNK_BYTES).then(|| (first, last, e.path()))
        })
        .collect();
    found.sort();
    found
}

fn read_capped(path: &Path) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let opened = file.metadata()?;
    let named = std::fs::symlink_metadata(path)?;
    anyhow::ensure!(named.is_file() && opened.is_file() && same_file(&opened, &named), "{} is not a plain file", path.display());
    anyhow::ensure!(opened.len() as usize <= MAX_CHUNK_BYTES, "{} is too large", path.display());
    let mut bytes = Vec::new();
    file.take(MAX_CHUNK_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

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

const APPLY_PENDING: &str = "sets_apply_pending";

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

/// Takes in the held changes whose time has come, and applies what they carry.
fn release_held(conn: &Connection) -> Result<()> {
    release_held_at(conn, session_events::now_ms())
}

fn release_held_at(conn: &Connection, now_ms: u64) -> Result<()> {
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
        crate::data_changed::announce(moth_core::data_changed::after_pass(released.added, applied));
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

/// After events were taken in: sessions from consoles are reconciled (other devices' sets were applied with each chunk).
pub(crate) fn finish(conn: &Connection, report: &Report) -> Result<()> {
    if report.imported > 0 {
        crate::db::write(conn, console_events::reconcile)?;
        crate::placement::reduce_placed_or_warn(conn);
    }
    crate::data_changed::announce(moth_core::data_changed::after_pass(report.imported, report.applied));
    if report.applied > 0 {
        crate::data_changed::refill_covers();
    }
    Ok(())
}

/// Whether a device folder is this install's own: its id, or the pre-log stream it publishes.
pub(crate) fn is_ours(conn: &Connection, own: &DeviceId, device: &DeviceId) -> bool {
    device == own || session_events::existing_prelog_stream(conn).ok().flatten().as_ref() == Some(device)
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

fn import_device(conn: &Connection, dir: &Path, key: &SyncKey, device: &DeviceId, report: &mut Report) -> Result<()> {
    let foreign = read_about(conn, dir, key, device);
    let from = report.trouble.len();
    let result = import_chunks(conn, key, device, chunk_files(dir), |path| read_capped(path).map_err(|e| e.to_string()), report);
    for t in report.trouble[from..].iter_mut().filter(|t| t.reason == SyncReason::FileDamaged) {
        t.reason = moth_core::sync_failure::refusal_reason(foreign);
    }
    result
}

/// The file one device leaves in its own folder to ask `peer` to write its chunks again.
fn resend_file(peer: &str) -> String {
    format!("moth-resend-{peer}")
}

/// Leaves an ask in this device's folder for `peer` to seal its chunks again; the peer answers on its next pass.
pub(crate) fn ask_resend(conn: &Connection, root: &Path, peer: &DeviceId, now: i64) -> Result<()> {
    let own = session_events::device_id(conn)?;
    let dir = ensure_stream_dir(root, &own)?;
    write_chunk_file(&dir, &resend_file(peer.as_str()), now.to_string().as_bytes())?;
    log::info!("asked a device to send again peer={}", moth_core::diag_log::short_id(peer.as_str()));
    Ok(())
}

/// Answers the other devices' asks to send again: each new ask restarts this device's sweep over its own
/// chunks in the folder, which seals a damaged one again from the local log.
fn answer_resend_asks(conn: &Connection, root: &Path, own: &DeviceId) {
    let Some(entries) = shared_devices_dir(root).and_then(|d| std::fs::read_dir(d).ok()) else { return };
    let name = resend_file(own.as_str());
    for entry in entries.flatten() {
        let asker = entry.file_name().to_string_lossy().to_string();
        if asker == own.as_str() || !real_dir(&entry.path()) {
            continue;
        }
        let Some(asked) = read_file(&entry.path().join(&name)).ok().and_then(|b| String::from_utf8(b).ok()).and_then(|t| t.trim().parse::<i64>().ok()) else { continue };
        let answered_key = format!("resend_answered:{asker}");
        if !moth_core::sync_failure::resend_due(asked, install_number(conn, &answered_key)) {
            continue;
        }
        let restart = conn.execute(&format!("DELETE FROM install WHERE key GLOB '{RECHECK_KEY}@{OUT_KEY}:*' OR key GLOB '{RECHECK_AT_KEY}@{OUT_KEY}:*'"), []);
        if let Err(e) = restart {
            log::warn!("ask to send again not answered reason={}", moth_core::diag_log::value(&e.to_string()));
            continue;
        }
        set_install_number(conn, &answered_key, asked);
        log::info!("answering an ask to send again asker={}", moth_core::diag_log::short_id(&asker));
    }
}

/// Takes back this device's asks to send again from devices whose files came through this pass.
fn withdraw_answered_asks(root: &Path, own: &DeviceId, report: &Report, read: &[DeviceId]) {
    let Some(dir) = shared_devices_dir(root).map(|d| d.join(own.as_str())) else { return };
    for device in read {
        let device = moth_core::events::sessions::owner_of(device.as_str());
        if report.trouble.iter().any(|t| t.device == device) {
            continue;
        }
        let path = dir.join(resend_file(device));
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn unreadable_key(device: &DeviceId, first: u64, last: u64) -> String {
    format!("chunk_unreadable:{}:{first}:{last}", device.as_str())
}

fn unreadable_last_key(device: &DeviceId, first: u64, last: u64) -> String {
    format!("chunk_unreadable_last:{}:{first}:{last}", device.as_str())
}

fn unreadable_reported_key(device: &DeviceId) -> String {
    format!("chunk_unreadable_reported:{}", device.as_str())
}

/// How a SyncFileUnreadable problem's detail begins: the full device id.
fn unreadable_detail_start(device: &DeviceId) -> String {
    format!("device {}:", device.as_str())
}

fn install_number(conn: &Connection, key: &str) -> Option<i64> {
    let text: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [key], |r| r.get(0)).optional().ok()?;
    text?.parse().ok()
}

fn set_install_number(conn: &Connection, key: &str, value: i64) {
    let _ = conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![key, value.to_string()]);
}

/// Remembers that a chunk could not be read. Once the same chunk has been failing without a break for an
/// hour it is counted in the report and, at most once a day per device, recorded as a sync problem.
/// Failures further apart than a few passes are separate runs (`unreadable::run_started`). Answers whether it is persistent.
fn note_unreadable(conn: &Connection, device: &DeviceId, first: u64, last: u64, why: &str, now: i64) -> bool {
    let (key, last_key) = (unreadable_key(device, first, last), unreadable_last_key(device, first, last));
    let since = moth_core::events::unreadable::run_started(install_number(conn, &key), install_number(conn, &last_key), now);
    set_install_number(conn, &key, since);
    set_install_number(conn, &last_key, now);
    if !moth_core::events::unreadable::persistent(since, now) {
        return false;
    }
    let reported = unreadable_reported_key(device);
    if moth_core::events::lan::refusal_due(install_number(conn, &reported), now) {
        set_install_number(conn, &reported, now);
        crate::problems::record_catalog(moth_core::problem_report::ProblemKind::Sync, moth_core::error_catalog::CatalogKind::SyncFileUnreadable, Some(&format!("{} events {first} to {last}: {why}", unreadable_detail_start(device))));
    }
    true
}

/// Forgets the failure of one chunk and, when it was the device's last, closes the problem it raised.
fn clear_unreadable(conn: &Connection, device: &DeviceId, first: u64, last: u64, now: i64) {
    if install_number(conn, &unreadable_key(device, first, last)).is_none() {
        return;
    }
    let _ = conn.execute("DELETE FROM install WHERE key IN (?1, ?2)", [unreadable_key(device, first, last), unreadable_last_key(device, first, last)]);
    close_if_none_left(conn, device, now);
}

/// Forgets the failures of this device's chunks that are held already (`up_to`), or all of them.
fn clear_held_unreadable(conn: &Connection, device: &DeviceId, up_to: Option<u64>, now: i64) {
    let prefix = format!("chunk_unreadable:{}:", device.as_str());
    let keys: Vec<String> = conn
        .prepare("SELECT key FROM install WHERE substr(key, 1, ?2) = ?1")
        .and_then(|mut stmt| stmt.query_map(rusqlite::params![prefix, prefix.len() as i64], |r| r.get(0))?.collect())
        .unwrap_or_default();
    let mut cleared = false;
    for key in keys {
        let last: Option<u64> = key.rsplit(':').next().and_then(|t| t.parse().ok());
        if up_to.is_none_or(|held| last.is_none_or(|l| l <= held)) {
            let _ = conn.execute("DELETE FROM install WHERE key IN (?1, ?2)", [&key, &key.replacen("chunk_unreadable:", "chunk_unreadable_last:", 1)]);
            cleared = true;
        }
    }
    if cleared {
        close_if_none_left(conn, device, now);
    }
}

/// When this device has no failing chunk left, forgets its report stamp. A failure row whose last sighting is
/// older than `CONTINUOUS_GAP_SECS` is stale and is dropped first. The problem is one record for every device
/// (the catalog groups by title), so it is closed only when no device has a failure left; otherwise, when this
/// device had reported, the other devices' stamps go too, so a still-failing one records itself again next pass.
fn close_if_none_left(conn: &Connection, device: &DeviceId, now: i64) {
    drop_stale_unreadable(conn, now);
    let prefix = format!("chunk_unreadable:{}:", device.as_str());
    let left_here: i64 = conn.query_row("SELECT count(*) FROM install WHERE substr(key, 1, ?2) = ?1", rusqlite::params![prefix, prefix.len() as i64], |r| r.get(0)).unwrap_or(1);
    if left_here > 0 {
        return;
    }
    let had_stamp = install_number(conn, &unreadable_reported_key(device)).is_some();
    let _ = conn.execute("DELETE FROM install WHERE key = ?1", [unreadable_reported_key(device)]);
    let left: i64 = conn.query_row("SELECT count(*) FROM install WHERE key GLOB 'chunk_unreadable:*'", [], |r| r.get(0)).unwrap_or(1);
    if left == 0 {
        crate::problems::mark_fixed(moth_core::error_catalog::CatalogKind::SyncFileUnreadable, None);
    }
    if left == 0 || had_stamp {
        let _ = conn.execute("DELETE FROM install WHERE key GLOB 'chunk_unreadable_reported:*'", []);
    }
}

/// Forgets failure rows no pass has touched for longer than a failing run stays continuous.
fn drop_stale_unreadable(conn: &Connection, now: i64) {
    let keys: Vec<String> = conn.prepare("SELECT key FROM install WHERE key GLOB 'chunk_unreadable:*'").and_then(|mut stmt| stmt.query_map([], |r| r.get(0))?.collect()).unwrap_or_default();
    for key in keys {
        let last_key = key.replacen("chunk_unreadable:", "chunk_unreadable_last:", 1);
        let fresh = install_number(conn, &last_key).is_some_and(|seen| seen <= now && now - seen <= moth_core::events::unreadable::CONTINUOUS_GAP_SECS);
        if !fresh {
            let _ = conn.execute("DELETE FROM install WHERE key IN (?1, ?2)", [&key, &last_key]);
        }
    }
}

/// Takes in one device's chunks in order, stopping at a gap; `read` fetches a chunk's bytes.
pub(crate) fn import_chunks<T>(conn: &Connection, key: &SyncKey, device: &DeviceId, chunks: Vec<(u64, u64, T)>, read: impl Fn(&T) -> Result<Vec<u8>, String>, report: &mut Report) -> Result<()> {
    import_chunks_at(conn, key, device, chunks, read, report, chrono::Utc::now().timestamp())
}

/// `import_chunks` with the time in seconds given, which a read failure is dated and reported by. A range
/// held in several copies (Drive) is tried copy by copy; it only counts as unreadable when none reads. A chunk
/// that was refused or could not be read is recorded only if no later chunk then holds its range.
pub(crate) fn import_chunks_at<T>(conn: &Connection, key: &SyncKey, device: &DeviceId, chunks: Vec<(u64, u64, T)>, read: impl Fn(&T) -> Result<Vec<u8>, String>, report: &mut Report, now: i64) -> Result<()> {
    let (refused, unread, held) = import_chunks_collect(conn, key, device, chunks, read, report, now)?;
    for (first, last, _) in refused.iter().filter(|(_, last, _)| *last <= held) {
        crate::problems::mark_fixed(moth_core::error_catalog::CatalogKind::UnreadableChunk, Some(&format!("events {first} to {last}:")));
    }
    let (refused, unread) = moth_core::events::unreadable::standing(&refused, &unread, held);
    for (first, last, why) in &refused {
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
type Failures = (Vec<(u64, u64, String)>, Vec<(u64, u64, String)>, u64);

fn import_chunks_collect<T>(conn: &Connection, key: &SyncKey, device: &DeviceId, mut chunks: Vec<(u64, u64, T)>, read: impl Fn(&T) -> Result<Vec<u8>, String>, report: &mut Report, now: i64) -> Result<Failures> {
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
        clear_unreadable(conn, device, first, last, now);
        match take_chunk(conn, key, device, first, last, &bytes, report)? {
            Taken::Imported(imported) => {
                if moth_core::events::sessions::owner_of(device.as_str()) != device.as_str() && imported.added > 0 {
                    log::info!("pre-log history taken stream={} events={}", moth_core::diag_log::short_id(device.as_str()), imported.added);
                }
                report.imported += imported.added;
                have = last;
            }
            Taken::Refused(why) => refused.push((first, last, why)),
            Taken::Paused => break,
        }
    }
    report.applied += apply_pending_sets(conn)?;
    Ok((refused, unread, have))
}

/// One pass over a shared folder; see the README.
pub fn sync_folder(conn: &Connection, root: &Path, key: &SyncKey) -> Result<Report> {
    sync_folder_until(conn, root, key, &|| false)
}

/// `sync_folder` whose compaction and packing stop between steps once `stop` answers true (a delete, the exit).
pub fn sync_folder_until(conn: &Connection, root: &Path, key: &SyncKey, stop: &dyn Fn() -> bool) -> Result<Report> {
    let _op = crate::diag::op("sync");
    let started = std::time::Instant::now();
    log::debug!("pass start transport=folder");
    let result = sync_folder_pass(conn, root, key, stop);
    log_pass("folder", &result, started);
    result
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

fn sync_folder_pass(conn: &Connection, root: &Path, key: &SyncKey, stop: &dyn Fn() -> bool) -> Result<Report> {
    let _pass = begin(conn)?;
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

pub(crate) fn key_path(data_dir: &Path) -> PathBuf {
    data_dir.join("sync_key")
}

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
    let key = load_or_create_key(&key_path(data_dir))?;
    Ok(Some(sync_folder_until(conn, &folder, &key, stop)?))
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SyncView {
    pub folder: Option<String>,
    pub lan_listening: bool,
    pub lan_peers: Vec<String>,
    pub drive_available: bool,
    pub drive_connected: bool,
    /// Drive reads as not connected only because the keychain holding its sign-in is locked.
    pub drive_locked: bool,
}

#[derive(Serialize, Default)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct DeviceSyncOutcome {
    pub exported: usize,
    pub imported: usize,
    pub rejected: usize,
    pub problems: Vec<String>,
    pub failures: Vec<SyncFailureView>,
    /// The failures as they are kept until a sync goes through (`sync_problems`).
    #[serde(skip)]
    #[cfg_attr(test, ts(skip))]
    pub kept: Vec<SyncFailure>,
}

pub(crate) fn view(state: &AppState) -> Result<SyncView, String> {
    let conn = state.open()?;
    let e = |e: anyhow::Error| e.to_string();
    let drive = crate::drive_sync::token_state(&state.data_dir);
    Ok(SyncView {
        folder: chosen_folder(&conn).map_err(e)?.map(|p| p.display().to_string()),
        lan_listening: crate::lan_sync::listening(&conn).map_err(e)?,
        lan_peers: crate::lan_sync::peers(&conn).map_err(e)?,
        drive_available: crate::drive_sync::available(&state.data_dir),
        drive_connected: drive == moth_core::secrets::SecretState::Present,
        drive_locked: matches!(drive, moth_core::secrets::SecretState::Locked(_)),
    })
}

#[tauri::command(async)]
pub fn get_sync_view(state: State<AppState>) -> IpcResult<SyncView> {
    Ok(view(&state)?)
}

/// Opens the native folder dialog (the page never supplies a path); cancelling changes nothing.
#[tauri::command]
pub async fn sync_pick_folder(app: tauri::AppHandle) -> IpcResult<SyncView> {
    let picked = {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || crate::platform::pick_folder(&app)).await.map_err(|e| e.to_string())?
    };
    let text = match picked {
        Some(picked) => {
            let path = picked.into_path().map_err(|e| e.to_string())?;
            Some(path.to_str().ok_or_else(|| tr(app.state::<AppState>().open().map(|c| repo::language(&c)).unwrap_or_default(), "that folder's name isn't text Moth can keep"))?.to_string())
        }
        None => None,
    };
    crate::writer::run(&app, "sync_pick_folder", move |app| sync_pick_folder_now(tauri::Manager::state(app), tauri::Manager::state(app), text)).await
}

pub fn sync_pick_folder_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>, text: Option<String>) -> Result<SyncView, String> {
    wiping.check()?;
    if let Some(text) = text {
        choose_folder(&state.open()?, Some(&text)).map_err(|e| e.to_string())?;
    }
    view(&state)
}

#[tauri::command]
pub async fn sync_clear_folder(app: tauri::AppHandle) -> IpcResult<SyncView> {
    crate::writer::run(&app, "sync_clear_folder", move |app| sync_clear_folder_now(tauri::Manager::state(app), tauri::Manager::state(app))).await
}

pub fn sync_clear_folder_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>) -> Result<SyncView, String> {
    wiping.check()?;
    choose_folder(&state.open()?, None).map_err(|e| e.to_string())?;
    view(&state)
}

/// The failures one pass over `via` ended with: each device's trouble, or the step an error stopped at.
pub(crate) fn failures_of(via: SyncVia, result: &Result<Option<Report>>) -> Vec<SyncFailure> {
    match result {
        Ok(Some(r)) => r.trouble.iter().map(|t| SyncFailure { step: t.step, reason: t.reason, via, device: Some(t.device.clone()), detail: None }).collect(),
        Ok(None) => Vec::new(),
        Err(e) => e.downcast_ref::<StepError>().map(|step| SyncFailure { step: step.step, reason: step.reason, via, device: step.device.clone(), detail: None }).into_iter().collect(),
    }
}

fn add(lang: Lang, total: &mut DeviceSyncOutcome, via: SyncVia, who: &str, result: Result<Option<Report>>) {
    let failures = failures_of(via, &result);
    total.failures.extend(failures.iter().map(|f| describe(lang, f, None)));
    total.kept.extend(failures);
    match result {
        Ok(Some(r)) => {
            total.exported += r.exported;
            total.imported += r.imported;
            total.rejected += r.rejected;
            if r.paused > 0 {
                total.problems.push(tr_with(lang, "{}: another device saves in a newer format; update Moth here to receive its changes", &[who]));
            }
        }
        Ok(None) => {}
        Err(e) => total.problems.push(tr_with(lang, "{}: {}", &[who, &format!("{e:#}")])),
    }
}

/// One pass over every way this device is set up to sync.
#[tauri::command(async)]
pub fn sync_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>) -> IpcResult<DeviceSyncOutcome> {
    wiping.check()?;
    let conn = state.open()?;
    let mut total = DeviceSyncOutcome::default();
    let lang = crate::repo::language(&conn);
    add(lang, &mut total, SyncVia::Folder, &tr(lang, "Folder"), run_if_chosen(&conn, &state.data_dir, &|| wiping.active()));
    add(lang, &mut total, SyncVia::Drive, &tr(lang, "Google Drive"), crate::drive_sync::run_if_connected(&state, &|| wiping.active()));
    let network = crate::lan_sync::run_if_any(&conn, &state.data_dir, &|| wiping.active());
    add_network(lang, &mut total, network);
    crate::sync_problems::record(&conn, &crate::sync_problems::ALL_WAYS, total.kept.clone());
    let names = crate::sync_peers::names_by_owner(&conn).map(|(names, _)| names).unwrap_or_default();
    total.failures = total.kept.iter().map(|f| describe(lang, f, f.device.as_deref().and_then(|d| names.get(d)).map(String::as_str))).collect();
    Ok(total)
}

fn add_network(lang: Lang, total: &mut DeviceSyncOutcome, result: Result<Option<crate::lan_sync::PeerPass>>) {
    match result {
        Ok(Some(pass)) => {
            let network = tr(lang, "Network");
            add(lang, total, SyncVia::Network, &network, Ok(Some(pass.report)));
            for f in pass.failures {
                total.problems.push(tr_with(lang, "{}: {}", &[&network, &f.sentence]));
                let failure = SyncFailure { step: SyncStep::Reach, reason: moth_core::sync_failure::reason_of_fault(f.fault), via: SyncVia::Network, device: None, detail: Some(f.peer) };
                total.failures.push(describe(lang, &failure, None));
                total.kept.push(failure);
            }
        }
        Ok(None) => {}
        Err(e) => total.problems.push(tr_with(lang, "{}: {}", &[&tr(lang, "Network"), &format!("{e:#}")])),
    }
}

/// The code to type or scan on another device to give it this profile's key.
#[tauri::command]
pub async fn sync_show_code(app: tauri::AppHandle) -> IpcResult<String> {
    crate::writer::run(&app, "sync_show_code", move |app| sync_show_code_now(tauri::Manager::state(app), tauri::Manager::state(app))).await
}

pub fn sync_show_code_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>) -> Result<String, String> {
    wiping.check()?;
    log::info!("pairing code shown");
    load_or_create_key(&key_path(&state.data_dir)).map(|k| k.to_code()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sync_enter_code(app: tauri::AppHandle, code: String) -> IpcResult<()> {
    crate::writer::run(&app, "sync_enter_code", move |app| sync_enter_code_now(tauri::Manager::state(app), tauri::Manager::state(app), code)).await
}

pub fn sync_enter_code_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>, code: String) -> Result<(), String> {
    wiping.check()?;
    adopt_key(&key_path(&state.data_dir), &code).map_err(|e| e.to_string())?;
    crate::sync_peers::forget_none(&state.open()?).map_err(|e| e.to_string())
}

/// With no folder chosen no pass runs, so the tick takes a pass turn of its own for the daily compaction.
fn compact_alone(state: &AppState, stop: &dyn Fn() -> bool) {
    let Ok(conn) = state.open() else { return };
    compact_if_due(&conn, stop);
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

#[cfg(test)]
#[path = "sync/adversarial_tests.rs"]
mod adversarial_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::{self, NewSession, KIND_MANUAL};

    #[test]
    fn a_manual_pass_lists_the_peers_it_could_not_finish_with() {
        let mut total = DeviceSyncOutcome::default();
        let pass = crate::lan_sync::PeerPass { report: Report::default(), failures: vec![crate::lan_sync::PeerFailure { peer: "kitchen".into(), fault: moth_core::events::lan::Fault::PeerNewer, sentence: "kitchen runs a newer Moth. Update Moth on this device.".into() }] };
        add_network(moth_core::i18n::Lang::English, &mut total, Ok(Some(pass)));
        assert_eq!(total.problems, ["Network: kitchen runs a newer Moth. Update Moth on this device."]);
    }

    #[test]
    fn a_pass_that_met_a_damaged_file_names_the_receive_step_and_the_device() {
        let mut report = Report::default();
        report.note(SyncStep::Receive, SyncReason::FileDamaged, &DeviceId::new("db").unwrap());
        report.note(SyncStep::Receive, SyncReason::FileDamaged, &DeviceId::new("db").unwrap());
        let mut total = DeviceSyncOutcome::default();
        add(Lang::English, &mut total, SyncVia::Folder, "Folder", Ok(Some(report)));
        assert_eq!(total.failures.len(), 1);
        let f = &total.failures[0];
        assert_eq!((f.step, f.device.as_deref(), f.chip.label.as_str(), f.text.as_str()), (SyncStep::Receive, Some("db"), "Couldn't receive", "The other device's file is damaged."));
    }

    #[test]
    fn a_failed_step_keeps_its_old_problem_line_and_adds_a_structured_failure() {
        let mut total = DeviceSyncOutcome::default();
        let error = at::<Option<Report>>(Err(anyhow::anyhow!("/gone is not a folder")), SyncStep::Reach, SyncReason::FolderMissing, None);
        add(Lang::English, &mut total, SyncVia::Folder, "Folder", error);
        assert_eq!(total.problems, ["Folder: /gone is not a folder"]);
        assert_eq!((total.failures[0].step, total.failures[0].text.as_str()), (SyncStep::Reach, "The sync folder isn't reachable."));
    }

    #[test]
    fn an_error_without_a_step_stays_a_problem_line_only() {
        let mut total = DeviceSyncOutcome::default();
        add(Lang::English, &mut total, SyncVia::Folder, "Folder", Err(anyhow::anyhow!("boom")));
        assert_eq!((total.problems.len(), total.failures.len()), (1, 0));
    }

    #[test]
    fn a_peer_that_did_not_answer_is_a_reach_failure_with_the_peer_as_detail() {
        let mut total = DeviceSyncOutcome::default();
        let pass = crate::lan_sync::PeerPass { report: Report::default(), failures: vec![crate::lan_sync::PeerFailure { peer: "kitchen".into(), fault: moth_core::events::lan::Fault::Unreachable, sentence: "kitchen didn't answer.".into() }] };
        add_network(Lang::English, &mut total, Ok(Some(pass)));
        let f = &total.failures[0];
        assert_eq!((f.step, f.reason, f.detail.as_deref(), f.device.as_deref()), (SyncStep::Reach, SyncReason::NoAnswer, Some("kitchen"), None));
    }

    #[test]
    fn a_second_sync_pass_waits_its_turn_and_is_skipped_when_the_first_runs_on() {
        let file = Some(std::path::PathBuf::from("/tmp/moth-pass-turn-test.sqlite3"));
        let _first = take_pass_turn_within(file.clone(), std::time::Duration::from_secs(2)).unwrap();
        let waited = std::time::Instant::now();
        let refused = take_pass_turn_within(file.clone(), std::time::Duration::from_millis(100)).unwrap_err();
        assert!(waited.elapsed() >= std::time::Duration::from_millis(100));
        assert!(refused.to_string().contains("skipped"));
        drop(_first);
        assert!(take_pass_turn_within(file, std::time::Duration::from_secs(2)).is_ok());
    }

    fn mem() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-devsync-{name}-{}-{}", std::process::id(), Uuid::new_v4().simple()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn key(n: u8) -> SyncKey {
        SyncKey::from_bytes([n; 32])
    }

    fn manual(conn: &Connection, appid: &str, start: &str) {
        repo::append_session(conn, &NewSession { appid, start, end: "2026-10-01T21:00:00+02:00", minutes: 60.0, source: Some("manual"), edited: false, kind: KIND_MANUAL, device: Some("PC") }).unwrap();
    }

    fn sessions(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_session_travels_to_the_other_device_and_a_second_pass_changes_nothing() {
        let (a, b, dir) = (mem(), mem(), folder("travel"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        let first = sync_folder(&a, &dir, &key(1)).unwrap();
        assert!(first.exported > 0);
        let got = sync_folder(&b, &dir, &key(1)).unwrap();
        assert_eq!(got.imported, first.exported);
        assert_eq!(sessions(&b), 1);
        for _ in 0..2 {
            sync_folder(&a, &dir, &key(1)).unwrap();
            sync_folder(&b, &dir, &key(1)).unwrap();
        }
        assert_eq!(sync_folder(&b, &dir, &key(1)).unwrap(), Report::default());
        assert_eq!(sync_folder(&a, &dir, &key(1)).unwrap(), Report::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_session_that_cannot_be_applied_rolls_its_chunk_back_and_is_taken_again_next_pass() {
        let (a, b, dir) = (mem(), mem(), folder("refresh-fails"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let from = session_events::device_id(&a).unwrap();
        b.execute_batch("CREATE TEMP TRIGGER no_sessions BEFORE INSERT ON sessions BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
        assert!(sync_folder(&b, &dir, &key(1)).is_err(), "the failed session is a failed pass, not a quiet count");
        assert_eq!(have_up_to(&b, &from).unwrap(), 0, "nothing of the chunk was kept");
        let stored: i64 = b.query_row("SELECT count(*) FROM event_log WHERE device = ?1", [from.as_str()], |r| r.get(0)).unwrap();
        assert_eq!((stored, sessions(&b)), (0, 0));
        b.execute_batch("DROP TRIGGER no_sessions;").unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        assert!(have_up_to(&b, &from).unwrap() > 0);
        assert_eq!(sessions(&b), 1, "the next pass takes the chunk again and applies it");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn shelves(conn: &Connection) -> Vec<String> {
        repo::load_prefs(conn, &repo::current_user(conn).unwrap()).unwrap().shelves
    }

    fn set_shelves(conn: &Connection, names: &[&str]) {
        let uuid = repo::current_user(conn).unwrap();
        let mut prefs = repo::load_prefs(conn, &uuid).unwrap();
        prefs.shelves = names.iter().map(|s| s.to_string()).collect();
        repo::save_prefs(conn, &uuid, &prefs).unwrap();
        set_events::sync_lists(conn).unwrap();
    }

    fn pending(conn: &Connection) -> bool {
        conn.query_row("SELECT EXISTS (SELECT 1 FROM install WHERE key = ?1)", [APPLY_PENDING], |r| r.get(0)).unwrap()
    }

    fn sets_from(conn: &Connection, device: &DeviceId) -> i64 {
        conn.query_row("SELECT count(*) FROM event_log WHERE kind = 'set' AND device = ?1", [device.as_str()], |r| r.get(0)).unwrap()
    }

    /// Two chunks from `a`, each carrying a change of its shelves.
    fn shelf_chunks() -> (Connection, Connection, PathBuf) {
        let (a, b, dir) = (mem(), mem(), folder("set-chunks"));
        set_shelves(&a, &["Co-op"]);
        sync_folder(&a, &dir, &key(1)).unwrap();
        set_shelves(&a, &["Co-op", "Solo"]);
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        assert_eq!(chunk_files(&devices_dir(&dir).join(own.as_str())).len(), 2);
        (a, b, dir)
    }

    #[test]
    fn the_sets_of_many_chunks_are_applied_once_after_they_are_all_taken() {
        let (a, b, dir) = shelf_chunks();
        let got = sync_folder(&b, &dir, &key(1)).unwrap();
        assert!(got.applied > 0);
        assert_eq!(shelves(&b), shelves(&a));
        assert!(!pending(&b), "the pass applied what it took");
        assert_eq!(sync_folder(&b, &dir, &key(1)).unwrap().applied, 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn chunks_taken_by_a_pass_that_stopped_before_applying_are_applied_before_anything_local_is_recorded() {
        let (a, b, dir) = shelf_chunks();
        let from = session_events::device_id(&a).unwrap();
        let mine = session_events::device_id(&b).unwrap();
        let mut report = Report::default();
        for (first, last, file) in chunk_files(&devices_dir(&dir).join(from.as_str())) {
            assert!(matches!(take_chunk(&b, &key(1), &from, first, last, &std::fs::read(file).unwrap(), &mut report).unwrap(), Taken::Imported(_)));
        }
        assert!(pending(&b) && shelves(&b).is_empty(), "taken in, not applied yet");
        let sets_before = sets_from(&b, &mine);
        drop(begin(&b).unwrap());
        assert!(!pending(&b));
        assert_eq!(shelves(&b), shelves(&a));
        assert_eq!(sets_from(&b, &mine), sets_before, "the old local table was not recorded over the received change");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn each_device_leaves_its_sync_level_in_its_folder_and_learns_the_others() {
        let (a, b, dir) = (mem(), mem(), folder("about"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        manual(&b, "570", "2026-10-02T20:00:00+02:00");
        for _ in 0..2 {
            sync_folder(&a, &dir, &key(1)).unwrap();
            sync_folder(&b, &dir, &key(1)).unwrap();
        }
        let (id_a, id_b) = (session_events::device_id(&a).unwrap(), session_events::device_id(&b).unwrap());
        let about_a = devices_dir(&dir).join(id_a.as_str()).join(sync_compat::ABOUT_FILE);
        let written = std::fs::metadata(&about_a).unwrap().modified().unwrap();
        assert_eq!(sync_compat::open_about(&key(1), &id_a, &std::fs::read(&about_a).unwrap()), Some(SyncLevel::THIS_BUILD));
        assert!(chunk_files(about_a.parent().unwrap()).iter().all(|(_, _, p)| p != &about_a), "never listed as a chunk");
        let on_b = crate::sync_peers::peer_syncs(&b);
        assert_eq!((on_b.len(), on_b[0].level), (1, Some(SyncLevel::THIS_BUILD)), "b learnt a's level from the folder");
        assert_eq!(crate::sync_peers::peer_syncs(&a)[0].level, Some(SyncLevel::THIS_BUILD));
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert_eq!(std::fs::metadata(&about_a).unwrap().modified().unwrap(), written, "an unchanged level is not written again");
        std::fs::write(devices_dir(&dir).join(id_b.as_str()).join(sync_compat::ABOUT_FILE), b"garbage").unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert_eq!(crate::sync_peers::peer_syncs(&a)[0].level, Some(SyncLevel::THIS_BUILD), "an unreadable file changes nothing");
        std::fs::write(&about_a, b"garbage").unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert_eq!(sync_compat::open_about(&key(1), &id_a, &std::fs::read(&about_a).unwrap()), Some(SyncLevel::THIS_BUILD), "a damaged own file is written again");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn placed_after_a_store_sync(conn: &Connection) {
        let uuid = repo::current_user(conn).unwrap();
        conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', 'acct')", [uuid]).unwrap();
        for (at, minutes) in [("2026-08-12", 0), ("2026-08-14", 180)] {
            conn.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('acct', ?1, ?2)", rusqlite::params![at, minutes]).unwrap();
            conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('acct', ?1, '100', ?2)", rusqlite::params![at, minutes]).unwrap();
        }
        let id = crate::placement::Loaded::load(conn).unwrap().pending()[0].id();
        crate::placement::place(conn, &id, vec![moth_core::placement::PlacementDayInput { date: "2026-08-13".into(), start_time: "10:00".into(), minutes: 180 }]).unwrap();
    }

    fn placed_hours(conn: &Connection) -> f64 {
        conn.query_row("SELECT COALESCE(SUM(minutes), 0) FROM sessions WHERE source = 'store-hours'", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn play_recorded_on_another_device_takes_its_hours_off_a_placed_answer_whichever_pass_comes_first() {
        use chrono::TimeZone;
        let start = chrono::Local.with_ymd_and_hms(2026, 8, 13, 15, 0, 0).unwrap();
        let (begin, end) = (start.to_rfc3339(), (start + chrono::Duration::minutes(60)).to_rfc3339());
        for b_goes_first in [true, false] {
            let (a, b, dir) = (mem(), mem(), folder("placed_reduction"));
            placed_after_a_store_sync(&a);
            crate::choice_rules::remember(&a, moth_core::choices::ChoiceKind::PlacedVsRecorded, moth_core::choices::ANY, crate::choice_placed::REDUCE).unwrap();
            repo::append_session(&b, &NewSession { appid: "100", start: &begin, end: &end, minutes: 60.0, source: Some("manual"), edited: false, kind: KIND_MANUAL, device: Some("PC") }).unwrap();
            if !b_goes_first {
                sync_folder(&a, &dir, &key(1)).unwrap();
            }
            sync_folder(&b, &dir, &key(1)).unwrap();
            sync_folder(&a, &dir, &key(1)).unwrap();
            assert_eq!(placed_hours(&a), 120.0, "the hour recorded elsewhere counts once");
            for _ in 0..2 {
                sync_folder(&b, &dir, &key(1)).unwrap();
                sync_folder(&a, &dir, &key(1)).unwrap();
            }
            assert_eq!(placed_hours(&a), 120.0, "more passes change nothing");
            assert_eq!(crate::placement::Loaded::load(&a).unwrap().pending().len(), 0);
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    fn first_chunk_of(dir: &Path, conn: &Connection) -> PathBuf {
        let id = session_events::device_id(conn).unwrap();
        chunk_files(&devices_dir(dir).join(id.as_str())).remove(0).2
    }

    #[test]
    fn a_chunk_in_a_newer_format_pauses_that_device_only_and_nothing_is_lost() {
        let (a, b, c, dir) = (mem(), mem(), mem(), folder("newer_format"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        manual(&b, "440", "2026-10-02T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        let path = first_chunk_of(&dir, &a);
        let original = std::fs::read(&path).unwrap();
        let mut newer = original.clone();
        newer[4] += 1;
        std::fs::write(&path, newer).unwrap();
        let got = sync_folder(&c, &dir, &key(1)).unwrap();
        assert_eq!(got.paused, 1);
        assert_eq!(got.rejected, 0);
        assert_eq!(sessions(&c), 1, "the other device was still read");
        std::fs::write(&path, original).unwrap();
        let got = sync_folder(&c, &dir, &key(1)).unwrap();
        assert_eq!(got.paused, 0);
        assert_eq!(sessions(&c), 2, "after the update the paused device's events arrive");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_event_with_a_field_only_a_newer_version_knows_passes_through_this_one_unchanged() {
        let (a, b, c, dir) = (mem(), mem(), mem(), folder("unknown_field"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        a.execute("UPDATE event_log SET json = json_set(json, '$.future', 'x') WHERE seq = (SELECT min(seq) FROM event_log)", []).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        let held = |conn: &Connection| conn.query_row::<i64, _, _>("SELECT count(*) FROM event_log WHERE json LIKE '%\"future\":\"x\"%'", [], |r| r.get(0)).unwrap();
        assert_eq!(held(&b), 1, "kept when stored");
        sync_folder(&b, &dir, &key(1)).unwrap();
        sync_folder(&c, &dir, &key(1)).unwrap();
        assert_eq!(held(&c), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn queue(conn: &Connection) -> Vec<String> {
        let mut stmt = conn.prepare("SELECT appid FROM prefs_queue ORDER BY position").unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    fn prefs_of(conn: &Connection) -> crate::prefs::Prefs {
        let uuid = repo::current_user(conn).unwrap();
        repo::load_prefs(conn, &uuid).unwrap()
    }

    fn save(conn: &mut Connection, change: impl FnOnce(&mut crate::prefs::Prefs)) {
        let uuid = repo::current_user(conn).unwrap();
        let mut prefs = repo::load_prefs(conn, &uuid).unwrap();
        change(&mut prefs);
        repo::save_prefs(conn, &uuid, &prefs).unwrap();
    }

    #[test]
    fn lists_and_settings_follow_between_devices_and_removals_too() {
        let (mut a, mut b, dir) = (mem(), mem(), folder("lists"));
        assert_ne!(repo::current_user(&a).unwrap(), repo::current_user(&b).unwrap());
        save(&mut a, |p| {
            p.selected = vec!["730".into(), "440".into()];
            p.hidden = vec!["10".into()];
            p.completed.insert("99".into(), "2026-10-01".into());
            p.hour_fixes.insert("730".into(), 12.5);
            p.shelves = vec!["Co-op".into()];
        });
        for conn in [&a, &b] {
            println!("{:?}", sync_folder(conn, &dir, &key(1)).unwrap());
        }
        assert_eq!(queue(&b), ["730", "440"]);
        let got = prefs_of(&b);
        assert_eq!(got.hidden, ["10"]);
        assert_eq!(got.completed.get("99").map(String::as_str), Some("2026-10-01"));
        assert_eq!(got.hour_fixes.get("730"), Some(&12.5));
        assert_eq!(got.shelves, ["Co-op"]);
        assert_eq!(sync_folder(&b, &dir, &key(1)).unwrap().exported, 0);

        save(&mut b, |p| {
            p.selected = vec!["440".into()];
            p.hidden.clear();
        });
        sync_folder(&b, &dir, &key(1)).unwrap();
        let back = sync_folder(&a, &dir, &key(1)).unwrap();
        assert!(back.applied > 0);
        assert_eq!(queue(&a), ["440"]);
        assert!(prefs_of(&a).hidden.is_empty());
        assert_eq!(sync_folder(&a, &dir, &key(1)).unwrap().exported, 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    const DAY_MS: i64 = 24 * 3_600_000;

    fn skew_clock(conn: &Connection, ms: i64) {
        conn.execute("UPDATE event_log SET wall_ms = wall_ms + ?1, json = json_set(json, '$.hlc.wall_ms', wall_ms + ?1)", [ms]).unwrap();
    }

    fn held_count(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM event_held", [], |r| r.get(0)).unwrap()
    }

    fn newest_own_stamp(conn: &Connection) -> i64 {
        let own = session_events::device_id(conn).unwrap();
        conn.query_row("SELECT coalesce(max(wall_ms), 0) FROM event_log WHERE device = ?1", [own.as_str()], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_session_from_a_device_whose_clock_is_days_ahead_waits_and_arrives_when_this_clock_gets_there() {
        let (a, b, c, dir) = (mem(), mem(), mem(), folder("held_session"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        skew_clock(&a, 3 * DAY_MS);
        sync_folder(&a, &dir, &key(1)).unwrap();
        let first = sync_folder(&b, &dir, &key(1)).unwrap();
        assert_eq!((first.imported, first.held), (6, 1), "the old seed events are taken, the dated-ahead session is held");
        assert_eq!((sessions(&b), held_count(&b)), (0, 1));
        let origin = session_events::device_id(&a).unwrap();
        assert_eq!(have_up_to(&b, &origin).unwrap(), 7, "held counts as held, so the chunk is not read again");
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        for _ in 0..2 {
            assert_eq!(sync_folder(&b, &dir, &key(1)).unwrap(), Report::default(), "no ping-pong");
            assert_eq!(sync_folder(&a, &dir, &key(1)).unwrap(), Report::default());
        }
        assert_eq!(pending_events(&b, &origin, 0).unwrap().len(), 0, "a held event is not relayed");
        sync_folder(&c, &dir, &key(1)).unwrap();
        assert_eq!((sessions(&c), held_count(&c)), (0, 1), "every device holds it by its own clock");
        let now = session_events::now_ms();
        release_held_at(&b, now + 2 * DAY_MS as u64).unwrap();
        assert_eq!((sessions(&b), held_count(&b)), (0, 1), "two days is not enough");
        release_held_at(&b, now + 3 * DAY_MS as u64).unwrap();
        assert_eq!((sessions(&b), held_count(&b)), (1, 0));
        sync_folder(&b, &dir, &key(1)).unwrap();
        assert_eq!(sync_folder(&b, &dir, &key(1)).unwrap(), Report::default(), "once released it is an ordinary event");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_setting_from_a_skewed_device_does_not_win_and_wins_once_its_time_has_come() {
        let (mut a, mut b, dir) = (mem(), mem(), folder("held_setting"));
        save(&mut b, |p| { p.hour_fixes.insert("730".into(), 10.0); });
        save(&mut a, |p| { p.hour_fixes.insert("730".into(), 99.0); });
        set_events::sync_lists(&a).unwrap();
        skew_clock(&a, 30 * DAY_MS);
        for conn in [&a, &b] {
            sync_folder(conn, &dir, &key(1)).unwrap();
        }
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert_eq!(prefs_of(&b).hour_fixes.get("730"), Some(&10.0));
        assert!(held_count(&b) > 0);
        sync_folder(&b, &dir, &key(1)).unwrap();
        assert_eq!(prefs_of(&b).hour_fixes.get("730"), Some(&10.0), "later passes do not let it in either");
        release_held_at(&b, session_events::now_ms() + 31 * DAY_MS as u64).unwrap();
        assert_eq!(prefs_of(&b).hour_fixes.get("730"), Some(&99.0));
        assert_eq!(held_count(&b), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn receiving_a_far_future_event_does_not_run_this_devices_own_clock_away() {
        let (a, mut b, dir) = (mem(), mem(), folder("own_clock"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        skew_clock(&a, 365 * DAY_MS);
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        assert_eq!(held_count(&b), 1);
        save(&mut b, |p| p.shelves = vec!["Co-op".into()]);
        sync_folder(&b, &dir, &key(1)).unwrap();
        let ceiling = session_events::now_ms() as i64 + moth_core::events::horizon::HORIZON_MS as i64;
        assert!(newest_own_stamp(&b) <= ceiling, "own stamps stay with the real time");
        assert!(newest_own_stamp(&b) > ceiling - 3_600_000);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_clock_notice_is_recorded_as_a_sync_problem_saying_who_and_how_far() {
        let dir_logs = std::env::temp_dir().join(format!("moth-held-notice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir_logs);
        std::fs::create_dir_all(&dir_logs).unwrap();
        let held = [moth_core::events::horizon::PeerSkew { device: DeviceId::new("dphone0123456789").unwrap(), held: 2, ahead_ms: 3 * 3_600_000 }];
        crate::problems::record_catalog_in(&dir_logs, moth_core::problem_report::ProblemKind::Sync, moth_core::error_catalog::CatalogKind::ClockOutOfStep, Some(&moth_core::events::horizon::describe(&held)));
        let text = std::fs::read_to_string(dir_logs.join("problems.json")).unwrap();
        assert!(text.contains("clock_out_of_step") && text.contains("2 changes from device dphone01 dated about 3 hours ahead"), "{text}");
        let _ = std::fs::remove_dir_all(dir_logs);
    }

    fn link(conn: &Connection, appid: &str, canonical: &str) {
        conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES (?1, ?2) ON CONFLICT(appid) DO UPDATE SET canonical_id = excluded.canonical_id", [appid, canonical]).unwrap();
    }

    fn links(conn: &Connection) -> Vec<(String, String)> {
        let mut stmt = conn.prepare("SELECT appid, canonical_id FROM game_identity ORDER BY appid").unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    }

    #[test]
    fn a_link_added_without_being_recorded_is_caught_up_before_the_pass_and_travels() {
        let (a, b, dir) = (mem(), mem(), folder("links"));
        link(&a, "local:g", "9");
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        assert_eq!(links(&b), [("local:g".to_string(), "9".to_string())]);
        sync_folder(&b, &dir, &key(1)).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert_eq!(links(&a), links(&b), "applying a remote link does not unlink it again");
        a.execute("DELETE FROM game_identity", []).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        assert!(links(&b).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pass_that_changes_things_announces_the_areas_and_a_quiet_one_does_not() {
        let (mut a, b, dir) = (mem(), mem(), folder("announce"));
        save(&mut a, |p| p.shelves = vec!["Co-op".into()]);
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        crate::data_changed::heard();
        sync_folder(&b, &dir, &key(1)).unwrap();
        let heard: Vec<_> = crate::data_changed::heard().into_iter().flatten().collect();
        assert!(heard.contains(&moth_core::data_changed::DataArea::Sessions));
        assert!(heard.contains(&moth_core::data_changed::DataArea::Library));
        sync_folder(&b, &dir, &key(1)).unwrap();
        assert!(crate::data_changed::heard().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_copied_data_folder_takes_a_new_device_id_instead_of_writing_under_the_same_one() {
        let (a, b, dir) = (mem(), mem(), folder("sameid"));
        crate::session_events::device_id(&a).unwrap();
        let id_a: String = a.query_row("SELECT value FROM install WHERE key = 'device_id'", [], |r| r.get(0)).unwrap();
        b.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('device_id', ?1)", [&id_a]).unwrap();
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        manual(&b, "440", "2026-10-02T20:00:00+02:00");
        sync_folder(&b, &dir, &key(1)).unwrap();
        let id_b: String = b.query_row("SELECT value FROM install WHERE key = 'device_id'", [], |r| r.get(0)).unwrap();
        assert_ne!(id_a, id_b);
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        manual(&b, "570", "2026-10-03T20:00:00+02:00");
        sync_folder(&b, &dir, &key(1)).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert_eq!(sessions(&a), 2, "what b writes after the switch reaches a");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_fresh_device_does_not_overwrite_the_prefs_of_the_one_it_pairs_with() {
        let (mut a, b, dir) = (mem(), mem(), folder("seed"));
        save(&mut a, |p| {
            p.hours_per_week = 9.0;
            p.goal = "hundred".into();
            p.onboarding_done = true;
        });
        let _ = prefs_of(&b);
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        for conn in [&a, &b] {
            let p = prefs_of(conn);
            assert_eq!((p.hours_per_week, p.goal.as_str(), p.onboarding_done), (9.0, "hundred", true));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_first_run_on_the_new_device_before_pairing_does_not_overwrite_the_established_one() {
        let (mut a, b, dir) = (mem(), mem(), folder("first-run-seed"));
        save(&mut a, |p| {
            p.hours_per_week = 9.0;
            p.goal = "hundred".into();
            p.week_start = "sunday".into();
            p.onboarding_done = true;
        });
        let uuid = repo::current_user(&b).unwrap();
        let mut defaults = repo::load_prefs(&b, &uuid).unwrap();
        defaults.hours_per_week = 8.0;
        defaults.onboarding_done = true;
        repo::save_prefs_unchosen(&b, &uuid, &defaults).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        for conn in [&a, &b] {
            let p = prefs_of(conn);
            assert_eq!((p.hours_per_week, p.goal.as_str(), p.week_start.as_str()), (9.0, "hundred", "sunday"));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_first_run_default_never_replaces_a_value_that_was_chosen() {
        let (mut a, dir) = (mem(), folder("first-run-chosen"));
        save(&mut a, |p| p.hours_per_week = 11.0);
        let uuid = repo::current_user(&a).unwrap();
        let mut defaults = repo::load_prefs(&a, &uuid).unwrap();
        defaults.hours_per_week = 8.0;
        repo::save_prefs_unchosen(&a, &uuid, &defaults).unwrap();
        assert_eq!(prefs_of(&a).hours_per_week, 11.0);
        assert!(crate::set_events::prefs_chosen(&a).unwrap());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_folder_device_that_adopts_a_code_exports_again_and_a_bad_chunk_does_not_block_later_ones() {
        let (a, b, dir) = (mem(), mem(), folder("adopt"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        manual(&a, "440", "2026-10-02T20:00:00+02:00");
        assert!(sync_folder(&a, &dir, &key(2)).unwrap().exported >= 2);
        let got = sync_folder(&b, &dir, &key(2)).unwrap();
        assert!(got.rejected > 0);
        assert_eq!(sessions(&b), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn two_chunks_from_a() -> (Connection, Connection, PathBuf, Vec<(u64, u64, PathBuf)>) {
        let (a, b, dir) = (mem(), mem(), folder("read-error"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        manual(&a, "440", "2026-10-02T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let files = chunk_files(&devices_dir(&dir).join(own.as_str()));
        assert_eq!(files.len(), 2);
        (a, b, dir, files)
    }

    fn open_own(conn: &Connection, dir: &Path, key: &SyncKey) -> bool {
        let own = session_events::device_id(conn).unwrap();
        let files = chunk_files(&devices_dir(dir).join(own.as_str()));
        files.iter().all(|f| open(key, &own, f.0, f.1, &std::fs::read(&f.2).unwrap()).is_ok())
    }

    #[test]
    fn a_damaged_own_chunk_is_sealed_again_from_the_log_and_the_reader_then_imports_it() {
        let (a, b, dir) = (mem(), mem(), folder("reseal"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        manual(&a, "440", "2026-10-02T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let file = chunk_files(&devices_dir(&dir).join(own.as_str())).remove(0).2;
        std::fs::write(&file, vec![7u8; 90]).unwrap();
        assert!(!open_own(&a, &dir, &key(1)));
        let events_before: i64 = a.query_row("SELECT count(*) FROM event_log", [], |r| r.get(0)).unwrap();
        let report = sync_folder(&a, &dir, &key(1)).unwrap();
        assert!(open_own(&a, &dir, &key(1)), "the writer replaced the damaged file");
        assert_eq!(report.exported, 0, "nothing new was sent, only the old range sealed again");
        let events_after: i64 = a.query_row("SELECT count(*) FROM event_log", [], |r| r.get(0)).unwrap();
        assert_eq!(events_before, events_after, "the local log is untouched");
        assert!(std::fs::read_dir(devices_dir(&dir).join(own.as_str())).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".tmp-")));
        let got = sync_folder(&b, &dir, &key(1)).unwrap();
        assert_eq!((sessions(&b), got.rejected), (2, 0));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_newer_format_own_chunk_is_not_ours_to_replace() {
        let (a, dir) = (mem(), folder("reseal-format"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let file = chunk_files(&devices_dir(&dir).join(own.as_str())).remove(0).2;
        let mut bytes = std::fs::read(&file).unwrap();
        bytes[4] += 1;
        std::fs::write(&file, &bytes).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn denied_chunk() -> (Connection, PathBuf, Vec<(u64, u64, PathBuf)>, DeviceId) {
        let (a, b, dir) = (mem(), mem(), folder("denied"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let files = chunk_files(&devices_dir(&dir).join(own.as_str()));
        (b, dir, files, own)
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_stays_unreadable_for_an_hour_is_counted_and_reported_once_a_day_then_forgotten_when_it_reads() {
        use std::os::unix::fs::PermissionsExt;
        let (b, dir, files, own) = denied_chunk();
        let path = files[0].2.clone();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::File::open(&path).is_ok() {
            let _ = std::fs::remove_dir_all(dir);
            return;
        }
        let t0 = 1_800_000_000;
        let mut at = t0 - 600;
        let mut pass = |now: i64| {
            let mut report = Report::default();
            while at < now {
                at += 600;
                report = Report::default();
                import_chunks_at(&b, &key(1), &own, chunk_files(path.parent().unwrap()), |p| read_capped(p).map_err(|e| e.to_string()), &mut report, at).unwrap();
            }
            report.rejected
        };
        let stamp = |k: &str| install_number(&b, k);
        assert_eq!(pass(t0), 0);
        assert_eq!(stamp(&unreadable_key(&own, files[0].0, files[0].1)), Some(t0));
        assert_eq!(pass(t0 + 3000), 0, "not yet an hour");
        assert_eq!(pass(t0 + 3600), 1);
        let reported = format!("chunk_unreadable_reported:{}", own.as_str());
        assert_eq!(stamp(&reported), Some(t0 + 3600));
        assert_eq!(pass(t0 + 7200), 1, "still counted");
        assert_eq!(stamp(&reported), Some(t0 + 3600), "but told about only once a day");
        assert_eq!(pass(t0 + 3600 + 86_400), 1);
        assert_eq!(stamp(&reported), Some(t0 + 3600 + 86_400));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(pass(t0 + 90_600), 0);
        assert_eq!(stamp(&unreadable_key(&own, files[0].0, files[0].1)), None, "a chunk that reads is forgotten");
        assert_eq!(stamp(&unreadable_last_key(&own, files[0].0, files[0].1)), None);
        assert_eq!(stamp(&reported), None, "and so is the day's report stamp");
        assert_eq!(sessions(&b), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failure_that_clears_within_the_hour_is_never_reported() {
        let (b, dir, files, own) = denied_chunk();
        let failing = std::cell::Cell::new(true);
        let read = |p: &PathBuf| if failing.get() { Err("sharing violation".to_string()) } else { read_capped(p).map_err(|e| e.to_string()) };
        let mut report = Report::default();
        let chunks = || files.iter().map(|f| (f.0, f.1, f.2.clone())).collect::<Vec<_>>();
        import_chunks_at(&b, &key(1), &own, chunks(), read, &mut report, 5_000).unwrap();
        failing.set(false);
        import_chunks_at(&b, &key(1), &own, chunks(), read, &mut report, 5_100).unwrap();
        assert_eq!((report.rejected, report.imported > 0, install_number(&b, &unreadable_key(&own, files[0].0, files[0].1))), (0, true, None));
        assert_eq!(install_number(&b, &format!("chunk_unreadable_reported:{}", own.as_str())), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn failures_with_a_long_quiet_spell_between_are_not_one_hour_of_failing() {
        let (b, dir, files, own) = denied_chunk();
        let (first, last) = (files[0].0, files[0].1);
        assert!(!note_unreadable(&b, &own, first, last, "busy", 10_000));
        assert!(!note_unreadable(&b, &own, first, last, "busy", 10_000 + 3_600), "an hour after the first failure but nothing was seen in between");
        assert_eq!(install_number(&b, &unreadable_key(&own, first, last)), Some(13_600));
        let mut at = 13_600;
        while at < 13_600 + 3_300 {
            at += 300;
            note_unreadable(&b, &own, first, last, "busy", at);
        }
        assert!(!note_unreadable(&b, &own, first, last, "busy", at), "just under an hour");
        assert!(note_unreadable(&b, &own, first, last, "busy", 13_600 + 3_600), "unbroken for an hour");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failure_on_a_chunk_that_is_held_already_or_a_forgotten_device_is_dropped() {
        let (b, dir, files, own) = denied_chunk();
        let (first, last) = (files[0].0, files[0].1);
        note_unreadable(&b, &own, first, last, "busy", 1_000);
        note_unreadable(&b, &own, 90, 95, "busy", 1_000);
        let mut report = Report::default();
        import_chunks_at(&b, &key(1), &own, chunk_files(files[0].2.parent().unwrap()), |p| read_capped(p).map_err(|e| e.to_string()), &mut report, 1_100).unwrap();
        assert_eq!(install_number(&b, &unreadable_key(&own, first, last)), None, "the chunk was read and taken");
        assert!(install_number(&b, &unreadable_key(&own, 90, 95)).is_some(), "a chunk past what is held stays remembered");
        b.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('chunk_unreadable_reported:'||?1, '5')", [own.as_str()]).unwrap();
        crate::sync_peers::forget(&b, own.as_str()).unwrap();
        import_chunks_at(&b, &key(1), &own, Vec::<(u64, u64, PathBuf)>::new(), |p| read_capped(p).map_err(|e| e.to_string()), &mut report, 1_200).unwrap();
        let left: i64 = b.query_row("SELECT count(*) FROM install WHERE key LIKE 'chunk_unreadable%'", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "nothing about a forgotten device is kept");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn sweep_due(conn: &Connection) {
        conn.execute("DELETE FROM install WHERE key LIKE 'own_recheck_at%'", []).unwrap();
    }

    fn mend_nothing(sent_key: &str) -> Mend<'_> {
        Mend { sent_key, rewrite: &|_, _, _| Ok(()) }
    }

    #[test]
    fn an_own_chunk_that_cannot_be_read_is_not_opened_again_on_every_pass_but_left_to_the_daily_sweep() {
        let (a, dir) = (mem(), folder("own-unread"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let chunks = chunk_files(&devices_dir(&dir).join(own.as_str()));
        let marker = out_key(&format!("{VERIFIED_KEY}@{OUT_KEY}"), &key(1));
        a.execute("DELETE FROM install WHERE key LIKE 'own_verified%'", []).unwrap();
        let reads = std::cell::Cell::new(0);
        let failing = |_: &PathBuf| {
            reads.set(reads.get() + 1);
            Err("sharing violation".to_string())
        };
        assert!(!check_and_repair_own(&a, &key(1), &own, &chunks, failing, mend_nothing(OUT_KEY), 1_000).unwrap());
        assert_eq!((exported_up_to(&a, &marker).unwrap(), reads.get()), (chunks[0].1, 1), "the position moved on");
        assert!(!check_and_repair_own(&a, &key(1), &own, &chunks, failing, mend_nothing(OUT_KEY), 1_060).unwrap());
        assert_eq!(reads.get(), 1, "not looked at again the same day");
        sweep_due(&a);
        assert!(!check_and_repair_own(&a, &key(1), &own, &chunks, failing, mend_nothing(OUT_KEY), 1_120).unwrap());
        assert_eq!(reads.get(), 2, "the sweep tries it again");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_reseal_that_keeps_failing_is_tried_by_the_sweep_not_on_every_pass() {
        let (a, dir) = (mem(), folder("own-reseal-fails"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let file = chunk_files(&devices_dir(&dir).join(own.as_str())).remove(0).2;
        std::fs::write(&file, vec![7u8; 90]).unwrap();
        let tries = std::cell::Cell::new(0);
        let fails = |_: u64, _: u64, _: &[u8]| {
            tries.set(tries.get() + 1);
            anyhow::bail!("disk full")
        };
        a.execute("DELETE FROM install WHERE key LIKE 'own_verified%'", []).unwrap();
        for now in [1_000, 1_060, 1_120] {
            let chunks = chunk_files(file.parent().unwrap());
            let mend = Mend { sent_key: OUT_KEY, rewrite: &fails };
            assert!(!check_and_repair_own(&a, &key(1), &own, &chunks, |p| read_capped(p).map_err(|e| e.to_string()), mend, now).unwrap());
        }
        assert_eq!(tries.get(), 1, "one try for the first look, none per pass after");
        sweep_due(&a);
        let chunks = chunk_files(file.parent().unwrap());
        let mend = Mend { sent_key: OUT_KEY, rewrite: &fails };
        check_and_repair_own(&a, &key(1), &own, &chunks, |p| read_capped(p).map_err(|e| e.to_string()), mend, 2_000).unwrap();
        assert_eq!(tries.get(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn damage_that_comes_after_the_first_look_is_found_by_the_daily_sweep() {
        let (a, dir) = (mem(), folder("sweep"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let file = chunk_files(&devices_dir(&dir).join(own.as_str())).remove(0).2;
        std::fs::write(&file, vec![7u8; 90]).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert!(!open_own(&a, &dir, &key(1)), "not looked at again the same day");
        sweep_due(&a);
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert!(open_own(&a, &dir, &key(1)), "the sweep found it and sealed it again");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_chunk_of_an_earlier_code_covered_by_the_current_codes_export_is_left_alone_and_a_bad_current_one_is_mended() {
        let (a, dir) = (mem(), folder("key-switch"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        manual(&a, "440", "2026-10-02T20:00:00+02:00");
        sync_folder(&a, &dir, &key(2)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let files = chunk_files(&devices_dir(&dir).join(own.as_str()));
        assert_eq!(files.len(), 2, "the old chunk and the new full export");
        let opens = |f: &(u64, u64, PathBuf), k: u8| open(&key(k), &own, f.0, f.1, &std::fs::read(&f.2).unwrap()).is_ok();
        let old = files.iter().find(|f| opens(f, 1)).unwrap().2.clone();
        let old_bytes = std::fs::read(&old).unwrap();
        for _ in 0..2 {
            sweep_due(&a);
            sync_folder(&a, &dir, &key(2)).unwrap();
        }
        assert_eq!(std::fs::read(&old).unwrap(), old_bytes, "the old code's chunk is left as it is");
        let current = files.iter().find(|f| opens(f, 2)).unwrap().clone();
        std::fs::write(&current.2, vec![7u8; 90]).unwrap();
        sweep_due(&a);
        sync_folder(&a, &dir, &key(2)).unwrap();
        assert!(opens(&current, 2), "a bad chunk under the current code is mended");
        assert_eq!(std::fs::read(&old).unwrap(), old_bytes);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn going_back_to_an_earlier_code_whose_chunk_was_overwritten_seals_the_gap_again() {
        let (a, dir) = (mem(), folder("key-back"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&a, &dir, &key(2)).unwrap();
        assert!(!open_own(&a, &dir, &key(1)), "the second code's export took the name");
        assert!(open_own(&a, &dir, &key(2)));
        sweep_due(&a);
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert!(open_own(&a, &dir, &key(1)), "the range is a hole under the code again and is sealed under it");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_sweep_finds_a_late_chunk_of_a_copied_install_that_the_first_look_could_not_see() {
        let (a, b, dir) = (mem(), mem(), folder("late-clone"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        manual(&a, "440", "2026-10-02T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        b.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('device_id', ?1)", [own.as_str()]).unwrap();
        manual(&b, "570", "2026-10-03T20:00:00+02:00");
        skew_clock(&b, 5_000);
        let events = pending_events(&b, &own, 0).unwrap();
        let last = events.last().unwrap().id.seq;
        let existing = chunk_files(&devices_dir(&dir).join(own.as_str()));
        assert!(existing.iter().all(|f| (f.0, f.1) != (1, last)) && last <= existing[0].1, "a range of its own, inside what a holds");
        let bytes = seal(&key(1), random_bytes::<NONCE_LEN>(), &own, 1, last, &events).unwrap();
        write_chunk_file(&devices_dir(&dir).join(own.as_str()), &chunk_name(1, last), &bytes).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert_eq!(session_events::device_id(&a).unwrap(), own, "not looked at again the same day");
        sweep_due(&a);
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert_ne!(session_events::device_id(&a).unwrap(), own, "the sweep compared every own chunk and took a new id");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_chunk_that_only_failed_to_be_read_is_never_sealed_again() {
        let (a, dir) = (mem(), folder("never-mend-unread"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let file = chunk_files(&devices_dir(&dir).join(own.as_str())).remove(0).2;
        std::fs::write(&file, vec![7u8; 90]).unwrap();
        let sealed = std::cell::Cell::new(0);
        let count = |_: u64, _: u64, _: &[u8]| {
            sealed.set(sealed.get() + 1);
            Ok(())
        };
        a.execute("DELETE FROM install WHERE key LIKE 'own_verified%'", []).unwrap();
        let chunks = chunk_files(file.parent().unwrap());
        for now in [1_000, 100_000, 200_000] {
            sweep_due(&a);
            let mend = Mend { sent_key: OUT_KEY, rewrite: &count };
            assert!(!check_and_repair_own(&a, &key(1), &own, &chunks, |_: &PathBuf| Err("sharing violation".to_string()), mend, now).unwrap());
        }
        assert_eq!(sealed.get(), 0);
        let mend = Mend { sent_key: OUT_KEY, rewrite: &count };
        sweep_due(&a);
        check_and_repair_own(&a, &key(1), &own, &chunks, |p| read_capped(p).map_err(|e| e.to_string()), mend, 300_000).unwrap();
        assert_eq!(sealed.get(), 1, "a file that reads and does not open is");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Two sent chunks of one device under key 1 plus one chunk spanning both, with the bytes of each in memory.
    type Spanned = (Connection, PathBuf, DeviceId, Vec<(u64, u64, usize)>, Vec<Vec<u8>>);

    fn spanned_chunks() -> Spanned {
        let (a, b, dir, files) = two_chunks_from_a();
        drop(b);
        let own = session_events::device_id(&a).unwrap();
        let (last_small, last_all) = (files[0].1, files[1].1);
        let events = events_between(&a, &own, 1, last_all).unwrap();
        let wide = seal(&key(1), random_bytes::<NONCE_LEN>(), &own, 1, last_all, &events).unwrap();
        let mut bytes: Vec<Vec<u8>> = files.iter().map(|f| std::fs::read(&f.2).unwrap()).collect();
        bytes.push(wide);
        let chunks = vec![(1, last_small, 0), (files[1].0, last_all, 1), (1, last_all, 2)];
        (a, dir, own, chunks, bytes)
    }

    fn forget_checked(conn: &Connection) {
        conn.execute("DELETE FROM install WHERE key LIKE 'own_verified%'", []).unwrap();
        sweep_due(conn);
    }

    #[test]
    fn a_big_covering_chunk_is_read_once_however_many_damaged_ranges_it_covers() {
        let (a, dir, own, chunks, mut bytes) = spanned_chunks();
        bytes[0] = vec![7u8; 90];
        bytes[1] = vec![7u8; 90];
        forget_checked(&a);
        let reads = std::cell::RefCell::new([0usize; 3]);
        let read = |i: &usize| {
            reads.borrow_mut()[*i] += 1;
            Ok(bytes[*i].clone())
        };
        let sealed = std::cell::Cell::new(0);
        let count = |_: u64, _: u64, _: &[u8]| {
            sealed.set(sealed.get() + 1);
            Ok(())
        };
        assert!(!check_and_repair_own(&a, &key(1), &own, &chunks, read, Mend { sent_key: OUT_KEY, rewrite: &count }, 1_000).unwrap());
        assert_eq!(sealed.get(), 0, "the wide chunk opens and covers both");
        assert_eq!(reads.borrow()[2], 1, "opened once for the whole pass");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_overlapping_chunk_that_cannot_be_read_is_unknown_not_missing() {
        let (a, dir, own, chunks, mut bytes) = spanned_chunks();
        bytes[0] = vec![7u8; 90];
        forget_checked(&a);
        let sealed = std::cell::Cell::new(0);
        let count = |_: u64, _: u64, _: &[u8]| {
            sealed.set(sealed.get() + 1);
            Ok(())
        };
        let read = |i: &usize| if *i == 2 { Err("sharing violation".to_string()) } else { Ok(bytes[*i].clone()) };
        assert!(!check_and_repair_own(&a, &key(1), &own, &chunks, read, Mend { sent_key: OUT_KEY, rewrite: &count }, 1_000).unwrap());
        assert_eq!(sealed.get(), 0, "the unreadable chunk might cover the damaged one");
        let two_only = chunks[..2].to_vec();
        forget_checked(&a);
        let read = |i: &usize| Ok(bytes[*i].clone());
        check_and_repair_own(&a, &key(1), &own, &two_only, read, Mend { sent_key: OUT_KEY, rewrite: &count }, 2_000).unwrap();
        assert_eq!(sealed.get(), 1, "without it the damaged range is a hole");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_range_whose_only_copy_cannot_be_read_is_skipped_this_pass() {
        let (a, dir, own, chunks, bytes) = spanned_chunks();
        forget_checked(&a);
        let sealed = std::cell::Cell::new(0);
        let count = |_: u64, _: u64, _: &[u8]| {
            sealed.set(sealed.get() + 1);
            Ok(())
        };
        let copies = vec![(chunks[0].0, chunks[0].1, 0usize), (chunks[0].0, chunks[0].1, 9usize), (chunks[1].0, chunks[1].1, 1usize)];
        let read = |i: &usize| match *i {
            0 => Ok(vec![7u8; 90]),
            9 => Err("gone".to_string()),
            n => Ok(bytes[n].clone()),
        };
        assert!(!check_and_repair_own(&a, &key(1), &own, &copies, read, Mend { sent_key: OUT_KEY, rewrite: &count }, 1_000).unwrap());
        assert_eq!(sealed.get(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_hole_whose_tail_was_compacted_away_is_named_to_its_end() {
        let (a, dir, own, _chunks, _bytes) = spanned_chunks();
        let top: i64 = a.query_row("SELECT max(seq) FROM event_log WHERE device = ?1", [own.as_str()], |r| r.get(0)).unwrap();
        let end = top as u64 + 4;
        let sealed = std::cell::RefCell::new(Vec::new());
        let record = |f: u64, l: u64, _: &[u8]| {
            sealed.borrow_mut().push((f, l));
            Ok(())
        };
        assert_eq!(seal_holes(&a, &key(1), &own, &[(1, end)], &record), 1);
        assert_eq!(*sealed.borrow(), vec![(1, end)]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_event_too_large_for_any_chunk_is_left_out_and_the_rest_still_goes() {
        let a = mem();
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        manual(&a, "440", "2026-10-02T20:00:00+02:00");
        let own = session_events::device_id(&a).unwrap();
        let all = pending_events(&a, &own, 0).unwrap();
        assert!(all.len() >= 2);
        let big = all[0].id.seq;
        a.execute("UPDATE event_log SET json = json || printf('%*s', ?3, '') WHERE device = ?1 AND seq = ?2", rusqlite::params![own.as_str(), big as i64, MAX_BATCH_BYTES as i64]).unwrap();
        let sent = pending_events(&a, &own, 0).unwrap();
        assert_eq!(sent.len(), all.len() - 1);
        assert!(sent.iter().all(|e| e.id.seq != big));
    }

    #[test]
    fn a_hole_whose_events_were_all_compacted_away_is_sealed_as_an_empty_chunk() {
        let (a, dir, own, _chunks, _bytes) = spanned_chunks();
        let top: i64 = a.query_row("SELECT max(seq) FROM event_log WHERE device = ?1", [own.as_str()], |r| r.get(0)).unwrap();
        let (start, end) = (top as u64 + 1, top as u64 + 4);
        let sealed = std::cell::RefCell::new(Vec::new());
        let record = |f: u64, l: u64, bytes: &[u8]| {
            sealed.borrow_mut().push((f, l, bytes.to_vec()));
            Ok(())
        };
        assert_eq!(seal_holes(&a, &key(1), &own, &[(start, end)], &record), 1);
        let sealed = sealed.into_inner();
        assert_eq!((sealed[0].0, sealed[0].1), (start, end));
        assert!(moth_core::events::chunk::open(&key(1), &own, start, end, &sealed[0].2).unwrap().events.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_damaged_own_chunk_whose_events_were_all_compacted_away_is_sealed_again_as_an_empty_chunk() {
        let (a, dir, own, chunks, mut bytes) = spanned_chunks();
        let (first, last, _) = chunks[2];
        a.execute("DELETE FROM event_log WHERE device = ?1 AND seq BETWEEN ?2 AND ?3", rusqlite::params![own.as_str(), first as i64, last as i64]).unwrap();
        for b in &mut bytes {
            *b = vec![7u8; 90];
        }
        let sealed = std::cell::RefCell::new(Vec::new());
        let record = |f: u64, l: u64, b: &[u8]| {
            sealed.borrow_mut().push((f, l, b.to_vec()));
            Ok(())
        };
        let exported = exported_up_to(&a, &out_key(OUT_KEY, &key(1))).unwrap();
        let read = |i: &usize| Ok(bytes[*i].clone());
        let look = Look { conn: &a, key: &key(1), own: &own, chunks: &chunks, read, exported, mend: Mend { sent_key: OUT_KEY, rewrite: &record }, seen: Default::default() };
        look_at_range(&look, (first, last), &mut Vec::new()).unwrap();
        let sealed = sealed.into_inner();
        assert_eq!(sealed.len(), 1);
        assert!(moth_core::events::chunk::open(&key(1), &own, first, last, &sealed[0].2).unwrap().events.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_narrow_range_inside_a_wider_damaged_one_waits_for_the_wider_one() {
        let (a, dir, own, chunks, mut bytes) = spanned_chunks();
        for b in &mut bytes {
            *b = vec![7u8; 90];
        }
        let sealed = std::cell::RefCell::new(Vec::new());
        let count = |f: u64, l: u64, _: &[u8]| {
            sealed.borrow_mut().push((f, l));
            Ok(())
        };
        let exported = exported_up_to(&a, &out_key(OUT_KEY, &key(1))).unwrap();
        let read = |i: &usize| Ok(bytes[*i].clone());
        let look = Look { conn: &a, key: &key(1), own: &own, chunks: &chunks, read, exported, mend: Mend { sent_key: OUT_KEY, rewrite: &count }, seen: Default::default() };
        let mut mended = Vec::new();
        look_at_range(&look, (chunks[0].0, chunks[0].1), &mut mended).unwrap();
        assert!(sealed.borrow().is_empty(), "left to the wider range, which covers it once sealed");
        look_at_range(&look, (chunks[2].0, chunks[2].1), &mut mended).unwrap();
        assert_eq!(*sealed.borrow(), [(chunks[2].0, chunks[2].1)]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_range_a_later_code_took_over_leaves_no_standing_refusal_and_a_read_failure_before_a_wider_chunk_does_not_stop_the_import() {
        let (a, b, dir) = (mem(), mem(), folder("pairing-old-new"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        manual(&a, "440", "2026-10-02T20:00:00+02:00");
        sync_folder(&a, &dir, &key(2)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let files = chunk_files(&devices_dir(&dir).join(own.as_str()));
        assert_eq!(files.len(), 2);
        let mut report = Report::default();
        let (refused, unread, held) = import_chunks_collect(&b, &key(2), &own, files.clone(), |p| read_capped(p).map_err(|e| e.to_string()), &mut report, 1_000).unwrap();
        assert_eq!((refused.len(), report.rejected, sessions(&b)), (1, 1, 2));
        assert!(unread.is_empty() && held >= files[1].1);
        let (standing, _) = moth_core::events::unreadable::standing(&refused, &unread, held);
        assert!(standing.is_empty(), "the later chunk holds the refused range");
        let c = mem();
        let mut report = Report::default();
        let read = |p: &PathBuf| if *p == files[0].2 { Err("sharing violation".to_string()) } else { read_capped(p).map_err(|e| e.to_string()) };
        let all_new = files.iter().filter(|f| f.1 == files[1].1).cloned().collect::<Vec<_>>();
        let mut with_old = vec![(1, files[0].1, files[0].2.clone())];
        with_old.extend(all_new);
        import_chunks_at(&c, &key(2), &own, with_old, read, &mut report, 1_000).unwrap();
        assert_eq!((sessions(&c), report.rejected), (2, 0), "the later chunk was taken and the earlier failure is not counted");
        assert!(install_number(&c, &unreadable_key(&own, 1, files[0].1)).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unreadable_earlier_chunk_still_holds_back_a_chunk_that_starts_after_it() {
        let (a, b, dir, files) = two_chunks_from_a();
        let own = session_events::device_id(&a).unwrap();
        let read = |p: &PathBuf| if *p == files[0].2 { Err("sharing violation".to_string()) } else { read_capped(p).map_err(|e| e.to_string()) };
        let mut report = Report::default();
        import_chunks_at(&b, &key(1), &own, files.clone(), read, &mut report, 1_000).unwrap();
        assert_eq!(sessions(&b), 0);
        assert!(install_number(&b, &unreadable_key(&own, files[0].0, files[0].1)).is_some(), "the failure is remembered");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_chunk_deleted_from_the_middle_of_the_chain_is_sealed_again_by_the_sweep() {
        let (a, _b, dir, files) = two_chunks_from_a();
        let own = session_events::device_id(&a).unwrap();
        std::fs::remove_file(&files[0].2).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert!(!files[0].2.exists(), "not looked at again the same day");
        sweep_due(&a);
        sync_folder(&a, &dir, &key(1)).unwrap();
        let now = chunk_files(&devices_dir(&dir).join(own.as_str()));
        assert_eq!(now.iter().map(|f| (f.0, f.1)).collect::<Vec<_>>(), files.iter().map(|f| (f.0, f.1)).collect::<Vec<_>>());
        assert!(open_own(&a, &dir, &key(1)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn an_own_folder_that_is_a_link_is_neither_listed_nor_written_into() {
        let (a, dir) = (mem(), folder("own-link"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let real = devices_dir(&dir).join(own.as_str());
        let elsewhere = folder("own-link-target");
        let moved = elsewhere.join("chunks");
        std::fs::rename(&real, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &real).unwrap();
        let file = chunk_files(&moved).remove(0).2;
        std::fs::write(&file, vec![7u8; 90]).unwrap();
        forget_checked(&a);
        let _ = sync_folder(&a, &dir, &key(1));
        assert_eq!(std::fs::read(&file).unwrap(), vec![7u8; 90], "nothing was written through the link");
        assert!(stream_chunks(&dir, &own).is_empty());
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(elsewhere);
    }

    fn history_of(stream_dir: &Path, key: &SyncKey, stream: &DeviceId) -> bool {
        let files = chunk_files(stream_dir);
        !files.is_empty() && files.iter().all(|f| open(key, stream, f.0, f.1, &std::fs::read(&f.2).unwrap()).is_ok())
    }

    #[test]
    fn going_back_to_an_earlier_code_seals_the_pre_log_stream_again() {
        let (a, dir) = (with_history(&[("730", "2026-09-01T20:00:00+02:00")]), folder("prelog-back"));
        sync_folder(&a, &dir, &key(1)).unwrap();
        let stream = session_events::existing_prelog_stream(&a).unwrap().unwrap();
        let stream_dir = devices_dir(&dir).join(stream.as_str());
        assert!(history_of(&stream_dir, &key(1), &stream));
        sync_folder(&a, &dir, &key(2)).unwrap();
        assert!(!history_of(&stream_dir, &key(1), &stream) && history_of(&stream_dir, &key(2), &stream), "the second code's export took the name");
        sweep_due(&a);
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert!(history_of(&stream_dir, &key(1), &stream), "sealed again under the code it went back to");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn markers_written_before_each_transport_kept_its_own_are_carried_over_once_and_removed() {
        let (a, dir) = (mem(), folder("seed"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        a.execute("DELETE FROM install WHERE key LIKE 'own_%'", []).unwrap();
        let fp = key(1).fingerprint();
        for (k, v) in [("own_verified", "7"), ("own_recheck", "3"), ("own_recheck_at", "4000000000")] {
            a.execute("INSERT INTO install (key, value) VALUES (?1, ?2)", [format!("{k}:{fp}"), v.to_string()]).unwrap();
        }
        sync_folder(&a, &dir, &key(1)).unwrap();
        let old: i64 = a.query_row("SELECT count(*) FROM install WHERE key GLOB 'own_verified:*' OR key GLOB 'own_recheck:*' OR key GLOB 'own_recheck_at:*'", [], |r| r.get(0)).unwrap();
        assert_eq!(old, 0);
        for sent in ["sync_out", "sync_out_drive"] {
            assert_eq!(install_number(&a, &format!("own_recheck_at@{sent}:{fp}")), Some(4_000_000_000), "{sent}");
        }
        assert_eq!(install_number(&a, &format!("own_recheck@sync_out_drive:{fp}")), Some(3));
        assert_eq!(install_number(&a, &format!("own_verified@sync_out_drive:{fp}")), Some(7));
        assert!(install_number(&a, &format!("own_verified@sync_out:{fp}")).is_some_and(|v| v >= 7));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_device_that_never_reported_recovering_leaves_the_stamps_of_the_ones_that_did_and_stale_rows_are_dropped() {
        let (b, dir, _files, x) = denied_chunk();
        let y = DeviceId::new("dother").unwrap();
        let t = 10_000;
        for now in (0..=6).map(|i| t + i * 600) {
            note_unreadable(&b, &y, 1, 1, "busy", now);
        }
        let end = t + 3_600;
        assert!(install_number(&b, &unreadable_reported_key(&y)).is_some());
        note_unreadable(&b, &x, 5, 5, "busy", end);
        assert_eq!(install_number(&b, &unreadable_reported_key(&x)), None, "not failing for an hour yet");
        clear_unreadable(&b, &x, 5, 5, end + 60);
        assert!(install_number(&b, &unreadable_reported_key(&y)).is_some(), "a device that never reported does not reset the others");
        assert!(install_number(&b, &unreadable_key(&y, 1, 1)).is_some());
        note_unreadable(&b, &x, 5, 5, "busy", end + 120);
        clear_unreadable(&b, &x, 5, 5, end + 120 + moth_core::events::unreadable::CONTINUOUS_GAP_SECS + 1);
        assert_eq!(install_number(&b, &unreadable_key(&y, 1, 1)), None, "a row nothing has touched for a while is dropped");
        assert_eq!(install_number(&b, &unreadable_last_key(&y, 1, 1)), None);
        assert_eq!(install_number(&b, &unreadable_reported_key(&y)), None, "and with no failure left the stamps go");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn each_transport_keeps_its_own_checked_position_and_sweep() {
        let (a, dir) = (mem(), folder("two-transports"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let chunks = chunk_files(&devices_dir(&dir).join(own.as_str()));
        let read = |p: &PathBuf| read_capped(p).map_err(|e| e.to_string());
        let (folder_marker, drive_marker) = (out_key(&format!("{VERIFIED_KEY}@sync_out"), &key(1)), out_key(&format!("{VERIFIED_KEY}@sync_out_drive"), &key(1)));
        assert_eq!((exported_up_to(&a, &folder_marker).unwrap(), exported_up_to(&a, &drive_marker).unwrap()), (chunks[0].1, 0));
        check_and_repair_own(&a, &key(1), &own, &chunks, read, mend_nothing("sync_out_drive"), 5_000).unwrap();
        assert_eq!(exported_up_to(&a, &drive_marker).unwrap(), chunks[0].1, "the drive pass looked on its own");
        let at = |tag: &str| install_number(&a, &out_key(&format!("{RECHECK_AT_KEY}@{tag}"), &key(1)));
        assert_eq!(at("sync_out_drive"), Some(5_000));
        assert_ne!(at("sync_out"), Some(5_000), "the folder's sweep was not started by the drive pass");
        take_new_id(&a).unwrap();
        let left: i64 = a.query_row("SELECT count(*) FROM install WHERE key LIKE 'own_%' OR key LIKE 'sync_out%'", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0, "a new device id forgets all of them");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn one_device_recovering_does_not_close_the_problem_while_another_still_fails() {
        let (b, dir, _files, x) = denied_chunk();
        let y = DeviceId::new("dother").unwrap();
        let t = 10_000;
        for now in (0..=6).map(|i| t + i * 600) {
            for device in [&x, &y] {
                note_unreadable(&b, device, 1, 1, "busy", now);
            }
        }
        assert!(install_number(&b, &unreadable_reported_key(&x)).is_some() && install_number(&b, &unreadable_reported_key(&y)).is_some());
        install_number(&b, &unreadable_key(&x, 1, 1)).unwrap();
        clear_unreadable(&b, &x, 1, 1, t + 3_600);
        assert_eq!(install_number(&b, &unreadable_reported_key(&x)), None);
        assert_eq!(install_number(&b, &unreadable_reported_key(&y)), None, "the other device records itself again next pass");
        assert!(install_number(&b, &unreadable_key(&y, 1, 1)).is_some(), "its failure is still remembered");
        assert!(note_unreadable(&b, &y, 1, 1, "busy", t + 4_200));
        assert!(install_number(&b, &unreadable_reported_key(&y)).is_some());
        assert_eq!(unreadable_detail_start(&x), format!("device {}:", x.as_str()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_chunk_that_cannot_be_read_holds_back_the_later_ones_until_it_can() {
        let (a, b, dir, files) = two_chunks_from_a();
        let own = session_events::device_id(&a).unwrap();
        let failing = std::cell::Cell::new(true);
        let read = |index: &usize| {
            if *index == 0 && failing.get() {
                return Err("sharing violation".to_string());
            }
            std::fs::read(&files[*index].2).map_err(|e| e.to_string())
        };
        let chunks = || files.iter().enumerate().map(|(i, f)| (f.0, f.1, i)).collect::<Vec<_>>();
        let mut report = Report::default();
        import_chunks(&b, &key(1), &own, chunks(), read, &mut report).unwrap();
        assert_eq!((sessions(&b), report.rejected, report.imported), (0, 0, 0), "the later chunk waits behind the unreadable one");
        failing.set(false);
        import_chunks(&b, &key(1), &own, chunks(), read, &mut report).unwrap();
        assert_eq!(sessions(&b), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn refused_old_key_chunks_do_not_let_a_later_chunk_through_whatever_order_things_arrive_in() {
        let (a, b, dir, files) = two_chunks_from_a();
        let own = session_events::device_id(&a).unwrap();
        let bytes: Vec<Vec<u8>> = files.iter().map(|f| std::fs::read(&f.2).unwrap()).collect();
        let read = |index: &usize| Ok(bytes[*index].clone());
        let mut report = Report::default();
        let only_second = vec![(files[1].0, files[1].1, 1usize)];
        import_chunks(&b, &key(1), &own, only_second, read, &mut report).unwrap();
        assert_eq!(sessions(&b), 0, "the first chunk has not arrived");
        let refused_first = |index: &usize| if *index == 0 { Ok(vec![0u8; 64]) } else { Ok(bytes[*index].clone()) };
        let both = vec![(files[0].0, files[0].1, 0usize), (files[1].0, files[1].1, 1usize)];
        import_chunks(&b, &key(1), &own, both.clone(), refused_first, &mut report).unwrap();
        assert_eq!((sessions(&b), report.rejected), (0, 1), "a refused chunk is not skipped past");
        import_chunks(&b, &key(1), &own, both, read, &mut report).unwrap();
        assert_eq!(sessions(&b), 2, "once the first chunk is whole again both arrive");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_write_made_after_receiving_wins_over_the_older_remote_value() {
        let (mut a, mut b, dir) = (mem(), mem(), folder("lww"));
        save(&mut a, |p| p.selected = vec!["1".into()]);
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        save(&mut b, |p| p.hidden = vec!["7".into()]);
        sync_folder(&b, &dir, &key(1)).unwrap();
        sync_folder(&a, &dir, &key(1)).unwrap();
        assert_eq!((queue(&a), prefs_of(&a).hidden), (vec!["1".to_string()], vec!["7".to_string()]));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn file_db(dir: &Path, name: &str) -> PathBuf {
        dir.join(name)
    }

    #[test]
    fn a_pass_waits_for_a_local_write_in_another_connection_and_loses_neither_session() {
        let (a, dir) = (mem(), folder("two-conn"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let path = file_db(&dir, "b.sqlite3");
        let ui = crate::db::open(&path).unwrap();
        ui.execute_batch("BEGIN IMMEDIATE").unwrap();
        let (sync_dir, sync_path) = (dir.clone(), path.clone());
        let pass = std::thread::spawn(move || {
            let conn = crate::db::open(&sync_path).unwrap();
            sync_folder(&conn, &sync_dir, &key(1)).unwrap()
        });
        std::thread::sleep(std::time::Duration::from_millis(200));
        manual(&ui, "440", "2026-10-02T20:00:00+02:00");
        ui.execute_batch("COMMIT").unwrap();
        let report = pass.join().unwrap();
        assert!(report.imported > 0);
        let after = crate::db::open(&path).unwrap();
        assert_eq!(sessions(&after), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pass_does_not_start_while_delete_all_holds_the_pass_lock() {
        let (a, dir) = (mem(), folder("blocked"));
        let guard = block_passes();
        let (tx, rx) = std::sync::mpsc::channel();
        let sync_dir = dir.clone();
        let pass = std::thread::spawn(move || {
            let report = sync_folder(&a, &sync_dir, &key(1));
            tx.send(report.is_ok()).ok();
        });
        assert!(rx.recv_timeout(std::time::Duration::from_millis(300)).is_err(), "the pass ran while the lock was held");
        drop(guard);
        assert!(rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
        pass.join().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn both_devices_end_up_with_both_sessions() {
        let (a, b, dir) = (mem(), mem(), folder("both"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        manual(&b, "440", "2026-10-02T20:00:00+02:00");
        for conn in [&a, &b, &a] {
            sync_folder(conn, &dir, &key(1)).unwrap();
        }
        assert_eq!((sessions(&a), sessions(&b)), (2, 2));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_chunk_made_with_another_key_is_rejected_and_nothing_lands() {
        let (a, b, dir) = (mem(), mem(), folder("key"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let got = sync_folder(&b, &dir, &key(2)).unwrap();
        assert_eq!((got.imported, got.rejected), (0, 1));
        assert_eq!(sessions(&b), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_chunk_holds_back_the_later_ones_until_it_arrives() {
        let (a, b, dir) = (mem(), mem(), folder("gap"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        manual(&a, "440", "2026-10-02T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let files = chunk_files(&devices_dir(&dir).join(own.as_str()));
        assert_eq!(files.len(), 2);
        let held = std::fs::read(&files[0].2).unwrap();
        std::fs::remove_file(&files[0].2).unwrap();
        assert_eq!(sync_folder(&b, &dir, &key(1)).unwrap().imported, 0);
        std::fs::write(&files[0].2, held).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
        assert_eq!(sessions(&b), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn strays_renamed_chunks_and_linked_folders_are_ignored() {
        let (a, b, dir) = (mem(), mem(), folder("strays"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        let exported = sync_folder(&a, &dir, &key(1)).unwrap().exported;
        let own = session_events::device_id(&a).unwrap();
        let mine = devices_dir(&dir).join(own.as_str());
        std::fs::write(mine.join("notes.txt"), "x").unwrap();
        std::fs::write(mine.join(".tmp-chunk-000000000001-000000000009"), "x").unwrap();
        let liar = devices_dir(&dir).join("liar");
        std::fs::create_dir_all(&liar).unwrap();
        let (_, _, real) = chunk_files(&mine).remove(0);
        std::fs::copy(real, liar.join(chunk_name(1, 3))).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&mine, devices_dir(&dir).join("linked")).unwrap();
        let got = sync_folder(&b, &dir, &key(1)).unwrap();
        assert_eq!(got.imported, exported, "only the real chunk is read");
        assert!(got.rejected <= 1);
        assert_eq!(sessions(&b), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_moth_or_devices_folder_is_neither_read_nor_written() {
        for linked in ["Moth", "devices"] {
            let (a, b, dir) = (mem(), mem(), folder(&format!("linked-{linked}")));
            manual(&a, "730", "2026-10-01T20:00:00+02:00");
            sync_folder(&a, &dir, &key(1)).unwrap();
            let elsewhere = folder(&format!("elsewhere-{linked}"));
            let target = if linked == "Moth" { dir.join("Moth") } else { devices_dir(&dir) };
            std::fs::rename(&target, elsewhere.join("real")).unwrap();
            std::os::unix::fs::symlink(elsewhere.join("real"), &target).unwrap();
            if let Ok(got) = sync_folder(&b, &dir, &key(1)) {
                assert_eq!(got.imported, 0, "{linked} link read");
            }
            assert_eq!(sessions(&b), 0);
            manual(&b, "731", "2026-10-02T20:00:00+02:00");
            assert!(sync_folder(&b, &dir, &key(1)).is_err(), "{linked} link written through");
            let before = std::fs::read_dir(elsewhere.join("real")).unwrap().count();
            let _ = sync_folder(&b, &dir, &key(1));
            assert_eq!(std::fs::read_dir(elsewhere.join("real")).unwrap().count(), before);
            let _ = std::fs::remove_dir_all(dir);
            let _ = std::fs::remove_dir_all(elsewhere);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_chunk_swapped_for_a_link_is_not_read() {
        let (a, dir) = (mem(), folder("swap"));
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let (_, _, real) = chunk_files(&devices_dir(&dir).join(own.as_str())).remove(0);
        assert!(read_capped(&real).is_ok());
        let secret = dir.join("outside.txt");
        std::fs::write(&secret, "outside").unwrap();
        std::fs::remove_file(&real).unwrap();
        std::os::unix::fs::symlink(&secret, &real).unwrap();
        assert!(read_capped(&real).is_err());
        assert!(chunk_files(&devices_dir(&dir).join(own.as_str())).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn with_history(rows: &[(&str, &str)]) -> Connection {
        let mut conn = mem();
        for (appid, start) in rows {
            conn.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES (?1, ?2, ?2, 60.0)", [appid, start]).unwrap();
        }
        session_events::migrate(&mut conn).unwrap();
        conn
    }

    fn streams(conn: &Connection) -> Vec<String> {
        conn.prepare("SELECT DISTINCT device FROM event_log WHERE device LIKE 'origin-%' ORDER BY device").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    #[test]
    fn pre_log_history_is_published_once_under_the_stream_and_taken_once() {
        let (a, b, dir) = (with_history(&[("730", "2026-09-01T20:00:00+02:00"), ("440", "2026-09-02T20:00:00+02:00")]), mem(), folder("prelog"));
        let stream = session_events::existing_prelog_stream(&a).unwrap().unwrap();
        let sent = sync_folder(&a, &dir, &key(1)).unwrap();
        assert!(sent.exported >= 2);
        assert!(devices_dir(&dir).join(stream.as_str()).is_dir());
        sync_folder(&b, &dir, &key(1)).unwrap();
        assert_eq!(sessions(&b), 2);
        assert_eq!(streams(&b), [stream.as_str()]);
        let ids: Vec<String> = b.prepare("SELECT event_id FROM sessions ORDER BY start").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert!(ids.iter().all(|id| id.starts_with(&format!("{}:", stream.as_str()))));
        for _ in 0..2 {
            sync_folder(&a, &dir, &key(1)).unwrap();
            sync_folder(&b, &dir, &key(1)).unwrap();
        }
        assert_eq!(sync_folder(&b, &dir, &key(1)).unwrap(), Report::default());
        assert_eq!(sync_folder(&a, &dir, &key(1)).unwrap(), Report::default());
        assert_eq!((sessions(&a), sessions(&b)), (2, 2));
        assert!(session_events::verify(&b).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_copy_of_the_data_does_not_publish_or_take_the_history_twice() {
        let dir = folder("prelog-copy");
        let file = dir.join("a.sqlite3");
        let mut a = crate::db::open(&file).unwrap();
        a.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('730', '2026-09-01T20:00:00+02:00', '2026-09-01T21:00:00+02:00', 60.0)", []).unwrap();
        session_events::migrate(&mut a).unwrap();
        let share = dir.join("share");
        std::fs::create_dir_all(&share).unwrap();
        sync_folder(&a, &share, &key(1)).unwrap();
        let copy_file = dir.join("copy.sqlite3");
        a.execute("VACUUM INTO ?1", [copy_file.to_str().unwrap()]).unwrap();
        let copy = crate::db::open(&copy_file).unwrap();
        let b = mem();
        let from_copy = sync_folder(&copy, &share, &key(1)).unwrap();
        assert_eq!(from_copy.exported, 0, "the copy sends nothing new");
        sync_folder(&b, &share, &key(1)).unwrap();
        sync_folder(&a, &share, &key(1)).unwrap();
        sync_folder(&copy, &share, &key(1)).unwrap();
        sync_folder(&b, &share, &key(1)).unwrap();
        assert_eq!((sessions(&a), sessions(&copy), sessions(&b)), (1, 1, 1));
        assert_eq!(streams(&b).len(), 1);
        assert_eq!(streams(&copy), streams(&a));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn two_devices_with_the_same_history_keep_both_and_ask_which_to_do() {
        let (a, b, dir) = (with_history(&[("730", "2026-09-01T20:00:00+02:00")]), with_history(&[("730", "2026-09-01T20:00:00+02:00")]), folder("prelog-twins"));
        for _ in 0..2 {
            sync_folder(&a, &dir, &key(1)).unwrap();
            sync_folder(&b, &dir, &key(1)).unwrap();
        }
        assert_eq!((sessions(&a), sessions(&b)), (2, 2), "nothing is merged silently");
        let waiting = crate::session_twins::pending(&a).unwrap();
        assert_eq!(waiting.len(), 1);
        crate::session_twins::resolve(&a, &waiting[0].members, crate::session_twins::TwinChoice::Merge, None).unwrap();
        for _ in 0..2 {
            sync_folder(&a, &dir, &key(1)).unwrap();
            sync_folder(&b, &dir, &key(1)).unwrap();
        }
        assert_eq!((sessions(&a), sessions(&b)), (1, 1), "the other device follows the choice");
        assert!(crate::session_twins::pending(&b).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn random_bytes_are_not_shaped_like_a_uuid() {
        let (mut versions, mut variants) = (std::collections::HashSet::new(), std::collections::HashSet::new());
        for _ in 0..400 {
            let b = random_bytes::<16>();
            versions.insert(b[6] >> 4);
            variants.insert(b[8] >> 6);
        }
        assert!(versions.len() > 4 && variants.len() > 2);
        assert_ne!(random_bytes::<32>(), random_bytes::<32>());
    }

    #[test]
    fn the_folder_must_be_a_real_absolute_folder_and_can_be_cleared() {
        let (conn, dir) = (mem(), folder("choose"));
        assert!(run_if_chosen(&conn, &dir, &|| false).unwrap().is_none());
        assert!(choose_folder(&conn, Some("relative/path")).is_err());
        assert!(choose_folder(&conn, Some(dir.join("missing").to_str().unwrap())).is_err());
        choose_folder(&conn, Some(dir.to_str().unwrap())).unwrap();
        assert!(run_if_chosen(&conn, &dir, &|| false).unwrap().is_some());
        assert!(dir.join("sync_key").exists());
        choose_folder(&conn, None).unwrap();
        assert!(run_if_chosen(&conn, &dir, &|| false).unwrap().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_key_is_made_once_kept_private_and_can_be_replaced_by_a_shown_code() {
        let dir = folder("keyfile");
        let path = dir.join("sync_key");
        let made = load_or_create_key(&path).unwrap();
        assert_eq!(load_or_create_key(&path).unwrap(), made);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
        let adopted = adopt_key(&path, &key(9).to_code()).unwrap();
        assert_eq!(load_or_create_key(&path).unwrap(), adopted);
        assert!(adopt_key(&path, "nope").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
