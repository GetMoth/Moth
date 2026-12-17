use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use moth_core::events::{console, horizon};
use moth_core::events::sets::{newest_set, present_from_latest};
use moth_core::events::sessions::{classify, prelog_device, project, scoped_to_sender, session_of, session_state, SessionState};
use moth_core::events::{Attribution, ClockOff, DeviceId, Event, EventId, EventLog, Fact, Hlc, Payload, SessionAmended, SessionRecorded, Writer, CURRENT_SCHEMA};
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use crate::schema_v20::backup_before_migration_to;

const LEGACY_ORIGIN: &str = "origin";
const PRELOG_KEY: &str = "prelog_stream";
const SKEW_MS: u64 = horizon::HORIZON_MS;
const MAX_DIFFS: usize = 20;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS event_log (
    device TEXT NOT NULL, seq INTEGER NOT NULL, wall_ms INTEGER NOT NULL, counter INTEGER NOT NULL,
    kind TEXT NOT NULL, target TEXT, json TEXT NOT NULL, basis TEXT, PRIMARY KEY (device, seq)
);
CREATE INDEX IF NOT EXISTS event_log_target ON event_log (target);
CREATE TABLE IF NOT EXISTS install (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

const LOG_SHAPE: &str = "
CREATE INDEX IF NOT EXISTS event_log_stamp ON event_log (wall_ms, counter);
CREATE INDEX IF NOT EXISTS event_log_controls ON event_log (kind) WHERE kind IN ('reverted', 'restored');
CREATE INDEX IF NOT EXISTS event_log_basis ON event_log (basis) WHERE basis IS NOT NULL;
CREATE TABLE IF NOT EXISTS set_latest (
    key TEXT PRIMARY KEY, wall_ms INTEGER NOT NULL, counter INTEGER NOT NULL, hlc_device TEXT NOT NULL,
    device TEXT NOT NULL, seq INTEGER NOT NULL, value TEXT NOT NULL
);
";

const HELD_SHAPE: &str = "
CREATE TABLE IF NOT EXISTS event_held (
    device TEXT NOT NULL, seq INTEGER NOT NULL, wall_ms INTEGER NOT NULL, json TEXT NOT NULL, held_at INTEGER NOT NULL, PRIMARY KEY (device, seq)
);
CREATE INDEX IF NOT EXISTS event_held_due ON event_held (wall_ms);
";

const LAST_STAMP_SQL: &str = "SELECT wall_ms, counter FROM event_log WHERE wall_ms <= ?1 ORDER BY wall_ms DESC, counter DESC LIMIT 1";
const OWN_AHEAD_SQL: &str = "SELECT wall_ms, counter FROM event_log INDEXED BY event_log_stamp WHERE wall_ms > ?1 AND device = ?2 ORDER BY wall_ms DESC, counter DESC LIMIT 1";
const PREFIX_SQL: &str = "SELECT json FROM event_log WHERE target >= ?1 AND target < ?2";
const LATEST_SQL: &str = "SELECT key, wall_ms, counter, hlc_device, device, seq, value FROM set_latest WHERE key >= ?1 AND key < ?2";
const HAS_UNDER_SQL: &str = "SELECT EXISTS (SELECT 1 FROM event_log WHERE target >= ?1 AND target < ?2)";
const BASIS_SQL: &str = "SELECT basis, device, seq FROM event_log WHERE basis IS NOT NULL";

const ROW_COLUMNS: &str = "id, event_id, appid, start, end, minutes, source, flagged, note, edited, kind, device, recovered, clock_off, clock_kept";

pub fn id_text(id: &EventId) -> String {
    format!("{}:{}", id.device.as_str(), id.seq)
}

pub(crate) fn parse_id(text: &str) -> Result<EventId> {
    let (device, seq) = text.rsplit_once(':').with_context(|| format!("bad event id {text:?}"))?;
    Ok(EventId { device: DeviceId::new(device)?, seq: seq.parse()? })
}

pub(crate) fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let found = stmt.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?.iter().any(|c| c == column);
    Ok(found)
}

/// The indexes and the per-key latest-value table that keep hot paths off a full scan of the log.
/// Safe to repeat; `backfill_log_shape` fills them from a log that predates them.
pub(crate) fn ensure_log_shape(conn: &Connection) -> Result<()> {
    if !has_column(conn, "event_log", "basis")? {
        conn.execute_batch("ALTER TABLE event_log ADD COLUMN basis TEXT")?;
    }
    conn.execute_batch(LOG_SHAPE)?;
    Ok(())
}

/// Fills `basis` and `set_latest` from the events already stored, for a log written before they existed.
pub(crate) fn backfill_log_shape(conn: &Connection) -> Result<()> {
    conn.execute("UPDATE event_log SET basis = json_extract(json, '$.payload.data.basis') WHERE kind = 'session_recorded' AND basis IS NULL", [])?;
    rebuild_set_latest(conn)
}

/// The table that keeps other devices' events dated beyond the clock horizon until this device's time reaches them.
pub(crate) fn ensure_held_table(conn: &Connection) -> Result<()> {
    conn.execute_batch(HELD_SHAPE)?;
    Ok(())
}

pub(crate) fn ensure_label_columns(conn: &Connection) -> Result<()> {
    for (column, shape) in [("recovered", "INTEGER NOT NULL DEFAULT 0"), ("clock_off", "TEXT"), ("clock_kept", "INTEGER NOT NULL DEFAULT 0")] {
        if !has_column(conn, "sessions", column)? {
            conn.execute_batch(&format!("ALTER TABLE sessions ADD COLUMN {column} {shape}"))?;
        }
    }
    Ok(())
}

/// Writes the labels an older version kept in the log but had no columns for.
pub(crate) fn backfill_labels(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT target FROM event_log WHERE target IS NOT NULL AND ((kind = 'session_recorded' AND json_extract(json, '$.payload.data.recovered') = 1)
         OR (kind = 'session_amended' AND (json_extract(json, '$.payload.data.clock_off') IS NOT NULL OR json_extract(json, '$.payload.data.clock_kept') = 1)))",
    )?;
    let targets: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for target in targets {
        refresh(conn, &parse_id(&target)?, None)?;
    }
    Ok(())
}

pub fn ensure_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA)?;
    ensure_log_shape(conn)?;
    ensure_held_table(conn)?;
    let behind: bool = conn.query_row("SELECT NOT EXISTS (SELECT 1 FROM set_latest) AND EXISTS (SELECT 1 FROM event_log WHERE kind = 'set')", [], |r| r.get(0))?;
    if behind {
        backfill_log_shape(conn)?;
    }
    if !has_column(conn, "sessions", "event_id")? {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN event_id TEXT")?;
    }
    for column in ["precision", "attribution"] {
        if !has_column(conn, "sessions", column)? {
            conn.execute_batch(&format!("ALTER TABLE sessions ADD COLUMN {column} TEXT"))?;
        }
    }
    ensure_label_columns(conn)?;
    conn.execute_batch("CREATE UNIQUE INDEX IF NOT EXISTS sessions_event_id ON sessions (event_id)")?;
    Ok(())
}

const REFERENCES: [&str; 2] = ["session_checks", "session_timer"];

/// Tables that point at a session. They keep `start` for rows whose session is gone, and carry the
/// session's event id so a later edit of its start does not lose the answer or badge.
fn link_references(conn: &Connection) -> Result<()> {
    for table in REFERENCES {
        if !has_column(conn, table, "event_id")? {
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN event_id TEXT"))?;
        }
        conn.execute(&format!("UPDATE {table} SET event_id = (SELECT s.event_id FROM sessions s WHERE s.start = {table}.start) WHERE event_id IS NULL"), [])?;
    }
    Ok(())
}

/// The event id of the session starting at `start`, if there is one.
pub fn event_id_of_start(conn: &Connection, start: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT event_id FROM sessions WHERE start = ?1 ORDER BY id LIMIT 1", [start], |r| r.get(0)).optional()?.flatten())
}

/// The starts of the sessions a reference table points at: by event id while the session exists
/// (wherever its start has moved to), by the stored start for rows with no session.
pub fn referenced_starts(conn: &Connection, table: &str, filter: &str, args: &[&dyn rusqlite::ToSql]) -> Result<std::collections::HashSet<String>> {
    let sql = format!(
        "SELECT s.start FROM {table} t JOIN sessions s ON s.event_id = t.event_id WHERE {filter} UNION SELECT t.start FROM {table} t WHERE {filter} AND (t.event_id IS NULL OR NOT EXISTS (SELECT 1 FROM sessions s WHERE s.event_id = t.event_id))"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(args, |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn word<T: serde::Serialize>(v: &T) -> Option<String> {
    serde_json::to_value(v).ok().and_then(|v| v.as_str().map(str::to_string))
}

fn set_meta(conn: &Connection, event: &Event) -> Result<()> {
    conn.execute("UPDATE sessions SET precision = ?2, attribution = ?3 WHERE event_id = ?1", params![id_text(&event.id), word(&event.precision), word(&event.attribution)])?;
    Ok(())
}

/// Rows without their recording event's precision and attribution get them.
fn fill_meta(conn: &Connection) -> Result<()> {
    let missing: i64 = conn.query_row("SELECT count(*) FROM sessions WHERE precision IS NULL AND event_id IS NOT NULL", [], |r| r.get(0))?;
    if missing == 0 {
        return Ok(());
    }
    let mut stmt = conn.prepare("SELECT event_id FROM sessions WHERE precision IS NULL AND event_id IS NOT NULL")?;
    let ids: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for text in ids {
        let id = parse_id(&text)?;
        if let Some(event) = load_for(conn, &id)?.get(&id) {
            set_meta(conn, event)?;
        }
    }
    Ok(())
}

pub(crate) fn device_id(conn: &Connection) -> Result<DeviceId> {
    let found: Option<String> = conn.query_row("SELECT value FROM install WHERE key = 'device_id'", [], |r| r.get(0)).optional()?;
    if let Some(text) = found {
        crate::diag::note_device(&text);
        return Ok(DeviceId::new(text)?);
    }
    let fresh = format!("d{}", Uuid::new_v4().simple());
    conn.execute("INSERT OR IGNORE INTO install (key, value) VALUES ('device_id', ?1)", [&fresh])?;
    let stored: String = conn.query_row("SELECT value FROM install WHERE key = 'device_id'", [], |r| r.get(0))?;
    crate::diag::note_device(&stored);
    log::info!("this device has a new id");
    Ok(DeviceId::new(stored)?)
}

fn writer(conn: &Connection, now_ms: u64) -> Result<Writer> {
    let device = device_id(conn)?;
    let next_seq: i64 = conn.query_row("SELECT coalesce(max(seq), 0) + 1 FROM event_log WHERE device = ?1", [device.as_str()], |r| r.get(0))?;
    let bound = now_ms.saturating_add(horizon::HORIZON_MS) as i64;
    let stamp = |r: &rusqlite::Row| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?));
    let seen: Option<(i64, i64)> = conn.query_row(LAST_STAMP_SQL, [bound], stamp).optional()?;
    let own_ahead: Option<(i64, i64)> = conn.query_row(OWN_AHEAD_SQL, params![bound, device.as_str()], stamp).optional()?;
    let last = own_ahead.or(seen);
    Ok(Writer::from_state(device, SKEW_MS, next_seq as u64, last.map(|(w, c)| (w as u64, c as u32))))
}

/// What `store` did with an event: new, already there (or losing to the stored one), or replacing the stored
/// one with the same id because it sorts first (`Event::sorts_before`, as `EventLog::insert`).
pub(crate) enum Stored {
    New,
    Known,
    Replaced(Box<Event>),
}

fn store(conn: &Connection, event: &Event) -> Result<Stored> {
    let target = session_of(&event.payload, &event.id)
        .map(|t| id_text(&t))
        .or_else(|| console::account_of(&event.payload).map(|a| format!("console:{a}")))
        .or_else(|| match &event.payload {
            Payload::Fact(Fact::Set { key, .. }) => Some(key.clone()),
            _ => None,
        });
    let basis = match &event.payload {
        Payload::Fact(Fact::SessionRecorded(r)) => r.basis.clone(),
        _ => None,
    };
    let json = serde_json::to_string(event)?;
    let row = params![event.id.device.as_str(), event.id.seq as i64, event.hlc.wall_ms as i64, event.hlc.counter, event.payload.kind(), target, json, basis];
    if conn.execute("INSERT OR IGNORE INTO event_log (device, seq, wall_ms, counter, kind, target, json, basis) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)", row)? > 0 {
        track_latest(conn, event)?;
        return Ok(Stored::New);
    }
    let text: Option<String> = conn.query_row("SELECT json FROM event_log WHERE device = ?1 AND seq = ?2", params![event.id.device.as_str(), event.id.seq as i64], |r| r.get(0)).optional()?;
    let Some(have) = text.and_then(|t| serde_json::from_str::<Event>(&t).ok()) else { return Ok(Stored::Known) };
    if have == *event || !event.sorts_before(&have) {
        return Ok(Stored::Known);
    }
    conn.execute("UPDATE event_log SET wall_ms = ?3, counter = ?4, kind = ?5, target = ?6, json = ?7, basis = ?8 WHERE device = ?1 AND seq = ?2", row)?;
    for changed in [&have, event] {
        match &changed.payload {
            Payload::Fact(Fact::Set { key, .. }) => rebuild_latest_of(conn, key)?,
            _ => track_latest(conn, changed)?,
        }
    }
    Ok(Stored::Replaced(Box::new(have)))
}

fn track_latest(conn: &Connection, event: &Event) -> Result<()> {
    match &event.payload {
        Payload::Fact(Fact::Set { key, value }) => {
            if is_controlled(conn, &event.id)? {
                return rebuild_latest_of(conn, key);
            }
            conn.execute(
                "INSERT INTO set_latest (key, wall_ms, counter, hlc_device, device, seq, value) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(key) DO UPDATE SET wall_ms = excluded.wall_ms, counter = excluded.counter, hlc_device = excluded.hlc_device, device = excluded.device, seq = excluded.seq, value = excluded.value
                 WHERE (excluded.wall_ms, excluded.counter, excluded.hlc_device, excluded.device, excluded.seq) > (set_latest.wall_ms, set_latest.counter, set_latest.hlc_device, set_latest.device, set_latest.seq)",
                params![key, event.hlc.wall_ms as i64, event.hlc.counter, event.hlc.device.as_str(), event.id.device.as_str(), event.id.seq as i64, value.to_string()],
            )?;
        }
        Payload::Fact(Fact::Reverted { target } | Fact::Restored { target }) => {
            let key: Option<Option<String>> =
                conn.query_row("SELECT target FROM event_log WHERE device = ?1 AND seq = ?2 AND kind = 'set'", params![target.device.as_str(), target.seq as i64], |r| r.get(0)).optional()?;
            if let Some(key) = key.flatten() {
                rebuild_latest_of(conn, &key)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn is_controlled(conn: &Connection, id: &EventId) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM event_log WHERE target = ?1 AND kind IN ('reverted', 'restored'))", [id_text(id)], |r| r.get(0))?)
}

fn put_latest(conn: &Connection, key: &str, stamp: Option<(Hlc, EventId, serde_json::Value)>) -> Result<()> {
    match stamp {
        Some((hlc, id, value)) => conn.execute(
            "INSERT OR REPLACE INTO set_latest (key, wall_ms, counter, hlc_device, device, seq, value) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![key, hlc.wall_ms as i64, hlc.counter, hlc.device.as_str(), id.device.as_str(), id.seq as i64, value.to_string()],
        )?,
        None => conn.execute("DELETE FROM set_latest WHERE key = ?1", [key])?,
    };
    Ok(())
}

/// Every event about `target` (a set key or a session id) and every control aimed at one of those events.
pub(crate) fn load_group(conn: &Connection, target: &str) -> Result<EventLog> {
    let mut stmt = conn.prepare("SELECT json FROM event_log WHERE target = ?1 OR target IN (SELECT device || ':' || seq FROM event_log WHERE target = ?1)")?;
    let mut log = EventLog::new();
    for text in stmt.query_map([target], |r| r.get::<_, String>(0))? {
        log.insert(serde_json::from_str(&text?)?);
    }
    Ok(log)
}

fn rebuild_latest_of(conn: &Connection, key: &str) -> Result<()> {
    put_latest(conn, key, newest_set(&load_group(conn, key)?, key))
}

/// Recomputes `set_latest` from the whole log. Runs once when the table is introduced.
pub(crate) fn rebuild_set_latest(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM set_latest", [])?;
    let mut stmt = conn.prepare("SELECT DISTINCT target FROM event_log WHERE kind = 'set' AND target IS NOT NULL")?;
    let keys: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for key in keys {
        rebuild_latest_of(conn, &key)?;
    }
    Ok(())
}

/// The winning set of every key under `prefix`, as stored, without touching the rest of the log.
pub(crate) fn latest_rows(conn: &Connection, prefix: &str) -> Result<Vec<(String, Hlc, EventId, serde_json::Value)>> {
    let mut stmt = conn.prepare(LATEST_SQL)?;
    let rows = stmt.query_map(params![prefix, prefix_end(prefix)], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, u32>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?, r.get::<_, String>(6)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (key, wall, counter, hlc_device, device, seq, value) = row?;
        let (Ok(hlc_device), Ok(device), Ok(value)) = (DeviceId::new(hlc_device), DeviceId::new(device), serde_json::from_str(&value)) else { continue };
        out.push((key, Hlc { wall_ms: wall as u64, counter, device: hlc_device }, EventId { device, seq: seq as u64 }, value));
    }
    Ok(out)
}

/// The live value of every key under `prefix` that is not removed, read from `set_latest`.
pub(crate) fn present_prefix(conn: &Connection, prefix: &str, norm: impl Fn(&str) -> String) -> Result<BTreeMap<String, serde_json::Value>> {
    Ok(present_from_latest(latest_rows(conn, prefix)?, prefix, norm))
}

/// The event whose set currently wins a key, a removal included.
pub(crate) fn latest_event_of(conn: &Connection, key: &str) -> Result<Option<EventId>> {
    let found: Option<(String, i64)> = conn.query_row("SELECT device, seq FROM set_latest WHERE key = ?1", [key], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    Ok(found.and_then(|(device, seq)| Some(EventId { device: DeviceId::new(device).ok()?, seq: seq as u64 })))
}

pub(crate) fn latest_value_of(conn: &Connection, key: &str) -> Result<Option<serde_json::Value>> {
    let text: Option<String> = conn.query_row("SELECT value FROM set_latest WHERE key = ?1", [key], |r| r.get(0)).optional()?;
    Ok(text.and_then(|t| serde_json::from_str(&t).ok()).filter(|v: &serde_json::Value| !v.is_null()))
}

pub(crate) fn set_values_by_others(conn: &Connection, key: &str, own: &str) -> Result<Vec<serde_json::Value>> {
    let mut stmt = conn.prepare("SELECT device, json_extract(json, '$.payload.data.value') FROM event_log WHERE kind = 'set' AND target = ?1")?;
    let rows = stmt.query_map([key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, rusqlite::types::Value>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (device, value) = row?;
        if moth_core::events::sessions::owner_of(&device) == moth_core::events::sessions::owner_of(own) {
            continue;
        }
        if let rusqlite::types::Value::Integer(n) = value {
            out.push(n.into());
        }
    }
    Ok(out)
}

/// The `install` key that marks one of this device's sets as made on first run's Profile step.
pub(crate) fn step_mark(id: &EventId) -> String {
    format!("{STEP_MARK_PREFIX}{}", id_text(id))
}

pub(crate) const STEP_MARK_PREFIX: &str = "profile_step:";

/// This device's own values of a key that the Profile step of the run under way wrote and nothing has reverted: the sets
/// it marked (`step_mark`), seeds and ordinary edits alike.
pub(crate) fn own_live_step_values_of(conn: &Connection, key: &str) -> Result<Vec<EventId>> {
    let device = device_id(conn)?;
    let mut stmt = conn.prepare(
        "SELECT seq FROM event_log e WHERE e.device = ?1 AND e.kind = 'set' AND e.target = ?2
         AND EXISTS (SELECT 1 FROM install i WHERE i.key = ?3 || e.device || ':' || e.seq)
         AND NOT EXISTS (SELECT 1 FROM event_log c WHERE c.target = e.device || ':' || e.seq AND c.kind IN ('reverted', 'restored')) ORDER BY seq",
    )?;
    let seqs = stmt.query_map(params![device.as_str(), key, STEP_MARK_PREFIX], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(seqs.into_iter().map(|seq| EventId { device: device.clone(), seq: seq as u64 }).collect())
}

/// Whether the log holds any event about a key under `prefix`, reverted or not.
pub(crate) fn has_events_under(conn: &Connection, prefix: &str) -> Result<bool> {
    Ok(conn.query_row(HAS_UNDER_SQL, params![prefix, prefix_end(prefix)], |r| r.get(0))?)
}

/// Whether the log holds any event about exactly this target, reverted or not.
pub(crate) fn has_events_for(conn: &Connection, target: &str) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM event_log WHERE target = ?1)", [target], |r| r.get(0))?)
}

fn prefix_end(prefix: &str) -> String {
    let mut end = prefix.to_string();
    if let Some(last) = end.pop() {
        end.push(char::from_u32(last as u32 + 1).unwrap_or(last));
    }
    end
}

pub(crate) struct Imported {
    pub added: usize,
    pub held: Vec<horizon::PeerSkew>,
}

/// A stored event whose session row could not be rebuilt; the import that met it is rolled back whole.
#[derive(Debug)]
pub(crate) struct ProjectionFailed;

impl std::fmt::Display for ProjectionFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a received session could not be applied")
    }
}

pub(crate) fn import(conn: &Connection, events: &[Event]) -> Result<Imported> {
    import_at(conn, events, now_ms())
}

/// Stores what is new in `events`, except the events of other devices dated beyond the horizon of
/// `now_ms`: those wait in `event_held` and take no part in any projection until `release_due`.
pub(crate) fn import_at(conn: &Connection, events: &[Event], now_ms: u64) -> Result<Imported> {
    let (ahead, events): (Vec<&Event>, Vec<&Event>) = events.iter().partition(|e| horizon::beyond(now_ms, horizon::HORIZON_MS, e));
    let held = hold(conn, &ahead, now_ms)?;
    let mut imported = import_events(conn, events)?;
    imported.held = held;
    Ok(imported)
}

fn hold(conn: &Connection, ahead: &[&Event], now_ms: u64) -> Result<Vec<horizon::PeerSkew>> {
    let mut fresh = Vec::new();
    for event in ahead {
        let known: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM event_log WHERE device = ?1 AND seq = ?2) OR EXISTS (SELECT 1 FROM event_held WHERE device = ?1 AND seq = ?2)",
            params![event.id.device.as_str(), event.id.seq as i64],
            |r| r.get(0),
        )?;
        if known {
            continue;
        }
        conn.execute(
            "INSERT OR IGNORE INTO event_held (device, seq, wall_ms, json, held_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![event.id.device.as_str(), event.id.seq as i64, event.hlc.wall_ms as i64, serde_json::to_string(event)?, now_ms as i64],
        )?;
        fresh.push((*event).clone());
    }
    Ok(horizon::summarize(now_ms, &fresh))
}

/// Takes in the held events whose stamps this device's clock has now reached. The caller applies
/// the sets and reconciles the console sessions afterwards, as after any import.
pub(crate) fn release_due(conn: &Connection, now_ms: u64) -> Result<Imported> {
    let bound = now_ms.saturating_add(horizon::HORIZON_MS) as i64;
    let mut stmt = conn.prepare("SELECT device, seq, json, held_at FROM event_held WHERE wall_ms <= ?1 ORDER BY wall_ms, device, seq")?;
    let rows: Vec<(String, i64, String, i64)> = stmt.query_map([bound], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?;
    drop(stmt);
    let mut events = Vec::new();
    let mut held_at = Vec::new();
    for (device, seq, text, at) in rows.iter().filter(|(device, _, _, _)| !crate::sync_peers::is_forgotten(conn, device)) {
        match serde_json::from_str::<Event>(text) {
            Ok(event) => {
                events.push(event);
                held_at.push(*at);
            }
            Err(e) => log::warn!("a held change could not be read and was dropped peer={} seq={seq} reason={}", moth_core::diag_log::short_id(device), moth_core::diag_log::value(&e.to_string())),
        }
    }
    let imported = import_events(conn, events.iter().collect())?;
    for (event, at) in events.iter().zip(&held_at) {
        mark_clock(conn, event, *at)?;
    }
    for (device, seq, _, _) in &rows {
        conn.execute("DELETE FROM event_held WHERE device = ?1 AND seq = ?2", params![device, seq])?;
    }
    Ok(imported)
}

/// A session that arrived held back and ends further ahead of the receiver's clock than the horizon allows was
/// written by a device whose clock ran ahead. The mark is an event of its own, so every device shows it.
fn mark_clock(conn: &Connection, event: &Event, held_at_ms: i64) -> Result<()> {
    let Payload::Fact(Fact::SessionRecorded(r)) = &event.payload else { return Ok(()) };
    let Some(end) = moth_core::dateutil::try_parse_dt(r.end.as_deref().unwrap_or(&r.start)) else { return Ok(()) };
    let ahead_ms = end.timestamp_millis() - held_at_ms;
    if ahead_ms <= horizon::HORIZON_MS as i64 || session_state(&load_for(conn, &event.id)?, &event.id).is_none_or(|s| s.clock_off.is_some() || s.clock_kept || s.edited) {
        return Ok(());
    }
    let owner = moth_core::events::sessions::owner_of(event.id.device.as_str());
    let device = crate::sync_peers::peer_names(conn)?.remove(owner).unwrap_or_else(|| owner.to_string());
    let mut patch = SessionAmended::of(event.id.clone());
    patch.clock_off = Some(ClockOff { device, minutes: (ahead_ms as f64 / 60_000.0).round() as i64 });
    emit(conn, Fact::SessionAmended(patch), Some("clock"))?;
    refresh(conn, &event.id, None)?;
    Ok(())
}

fn import_events(conn: &Connection, events: Vec<&Event>) -> Result<Imported> {
    let mut sessions = Vec::new();
    let mut added = 0;
    for event in events {
        let event = &scoped_to_sender(event);
        let touched = match store(conn, event)? {
            Stored::Known => continue,
            Stored::New => vec![session_of(&event.payload, &event.id)],
            Stored::Replaced(old) => vec![session_of(&old.payload, &old.id), session_of(&event.payload, &event.id)],
        };
        added += 1;
        for id in touched.into_iter().flatten() {
            if !sessions.contains(&id) {
                sessions.push(id);
            }
        }
    }
    for id in sessions {
        refresh(conn, &id, None).map_err(|e| e.context(ProjectionFailed))?;
    }
    Ok(Imported { added, held: Vec::new() })
}

fn next_event(conn: &Connection, source: moth_core::events::Source, precision: moth_core::events::Precision, fact: Fact) -> Result<Event> {
    let now = now_ms();
    Ok(writer(conn, now)?.write(now, source, precision, Attribution::Exact, Payload::Fact(fact))?)
}

pub(crate) fn emit(conn: &Connection, fact: Fact, source: Option<&str>) -> Result<Event> {
    let (src, precision) = classify(source);
    crate::db::write(conn, |conn| {
        let event = next_event(conn, src, precision, fact)?;
        store(conn, &event)?;
        Ok(event)
    })
}

/// `emit` for a rewrite of a row that keeps the row's earlier stamp (one counter step after it), so the rewrite loses to anything a person wrote after the original.
pub(crate) fn emit_keeping_stamp(conn: &Connection, fact: Fact, source: Option<&str>, stamp: &Hlc) -> Result<Event> {
    let (src, precision) = classify(source);
    crate::db::write(conn, |conn| {
        let mut event = next_event(conn, src, precision, fact)?;
        event.hlc = Hlc { wall_ms: stamp.wall_ms, counter: stamp.counter.saturating_add(1), device: stamp.device.clone() };
        store(conn, &event)?;
        Ok(event)
    })
}

/// `emit` for a row the app seeded itself: the set is stamped with wall time 0, so it loses to any
/// value another device recorded for the same key.
pub(crate) fn emit_seed(conn: &Connection, fact: Fact, source: Option<&str>) -> Result<Event> {
    let (src, precision) = classify(source);
    crate::db::write(conn, |conn| {
        let mut event = next_event(conn, src, precision, fact)?;
        event.hlc = Hlc { wall_ms: 0, counter: 0, device: event.id.device.clone() };
        store(conn, &event)?;
        Ok(event)
    })
}

fn load_for(conn: &Connection, id: &EventId) -> Result<EventLog> {
    load_target(conn, &id_text(id))
}

pub(crate) fn load_target(conn: &Connection, target: &str) -> Result<EventLog> {
    let mut stmt = conn.prepare("SELECT json FROM event_log WHERE target = ?1")?;
    let mut log = EventLog::new();
    for text in stmt.query_map([target], |r| r.get::<_, String>(0))? {
        log.insert(serde_json::from_str(&text?)?);
    }
    Ok(log)
}

pub(crate) fn load_prefix(conn: &Connection, prefix: &str) -> Result<EventLog> {
    let mut stmt = conn.prepare(PREFIX_SQL)?;
    let mut log = EventLog::new();
    for text in stmt.query_map([prefix, &prefix_end(prefix)], |r| r.get::<_, String>(0))? {
        log.insert(serde_json::from_str(&text?)?);
    }
    Ok(log)
}

pub fn load_all(conn: &Connection) -> Result<EventLog> {
    let mut stmt = conn.prepare("SELECT json FROM event_log ORDER BY device, seq")?;
    let mut log = EventLog::new();
    for text in stmt.query_map([], |r| r.get::<_, String>(0))? {
        log.insert(serde_json::from_str(&text?)?);
    }
    Ok(log)
}

/// The console readings and polls of every account, with the undo events: what reconciling the sessions needs.
pub(crate) fn load_console(conn: &Connection) -> Result<EventLog> {
    let mut log = load_prefix(conn, "console:")?;
    let mut stmt = conn.prepare(
        "SELECT json FROM event_log WHERE kind IN ('reverted', 'restored') AND target IN (SELECT device || ':' || seq FROM event_log WHERE target >= 'console:' AND target < 'console;')",
    )?;
    for text in stmt.query_map([], |r| r.get::<_, String>(0))? {
        log.insert(serde_json::from_str(&text?)?);
    }
    Ok(log)
}

/// The sessions' derivation bases with the event that carries each, removed sessions included.
pub(crate) fn basis_pairs(conn: &Connection) -> Result<Vec<(String, EventId)>> {
    let mut stmt = conn.prepare(BASIS_SQL)?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (basis, device, seq) = row?;
        if let Ok(device) = DeviceId::new(device) {
            out.push((basis, EventId { device, seq: seq as u64 }));
        }
    }
    Ok(out)
}

struct Row {
    id: i64,
    event_id: Option<String>,
    state: SessionState,
}

fn row_of(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        event_id: r.get(1)?,
        state: SessionState {
            appid: r.get(2)?,
            start: r.get(3)?,
            end: r.get(4)?,
            minutes: r.get(5)?,
            source: r.get(6)?,
            flagged: r.get(7)?,
            note: r.get(8)?,
            edited: r.get(9)?,
            kind: r.get(10)?,
            place: r.get(11)?,
            recovered: r.get(12)?,
            clock_off: r.get::<_, Option<String>>(13)?.and_then(|text| serde_json::from_str(&text).ok()),
            clock_kept: r.get(14)?,
        },
    })
}

/// The name of this install's pre-log stream, fixed the first time it is needed: `origin-<device id then>`.
/// It stays the same if the device id changes later, so a copy of the data that takes a new id still
/// publishes the same events under the same ids and other devices keep one copy of each.
pub(crate) fn prelog_stream(conn: &Connection) -> Result<DeviceId> {
    let found: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [PRELOG_KEY], |r| r.get(0)).optional()?;
    if let Some(text) = found {
        return Ok(DeviceId::new(text)?);
    }
    let name = prelog_device(&device_id(conn)?).context("this device's id cannot name a history stream")?;
    conn.execute("INSERT OR IGNORE INTO install (key, value) VALUES (?1, ?2)", params![PRELOG_KEY, name.as_str()])?;
    let stored: String = conn.query_row("SELECT value FROM install WHERE key = ?1", [PRELOG_KEY], |r| r.get(0))?;
    Ok(DeviceId::new(stored)?)
}

/// This install's pre-log stream when it has one, without making it.
pub(crate) fn existing_prelog_stream(conn: &Connection) -> Result<Option<DeviceId>> {
    let found: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [PRELOG_KEY], |r| r.get(0)).optional()?;
    Ok(found.and_then(|t| DeviceId::new(t).ok()))
}

/// Gives a row that has no event one in the pre-log stream (seq = its row id), so every row has a history.
/// Safe to repeat.
fn adopt(conn: &Connection, row: &Row) -> Result<EventId> {
    let id = EventId { device: prelog_stream(conn)?, seq: row.id as u64 };
    let (source, precision) = classify(row.state.source.as_deref());
    let event = Event {
        id: id.clone(),
        hlc: Hlc { wall_ms: 0, counter: row.id as u32, device: id.device.clone() },
        source,
        precision,
        attribution: Attribution::Exact,
        schema: CURRENT_SCHEMA,
        payload: Payload::Fact(Fact::SessionRecorded(SessionRecorded::from(row.state.clone()))),
        extra: Default::default(),
        payload_extra: Default::default(),
    };
    store(conn, &event)?;
    conn.execute("UPDATE sessions SET event_id = ?1 WHERE id = ?2", params![id_text(&id), row.id])?;
    Ok(id)
}

pub(crate) fn event_id_of_row(conn: &Connection, row_id: i64) -> Result<Option<EventId>> {
    let Some(row) = conn.query_row(&format!("SELECT {ROW_COLUMNS} FROM sessions WHERE id = ?1"), [row_id], row_of).optional()? else {
        return Ok(None);
    };
    match row.event_id {
        Some(text) => Ok(Some(parse_id(&text)?)),
        None => Ok(Some(adopt(conn, &row)?)),
    }
}

/// Every session row as the pair detection reads it.
pub(crate) fn twin_candidates(conn: &Connection) -> Result<Vec<moth_core::events::twins::Candidate>> {
    let mut stmt = conn.prepare("SELECT event_id, appid, start, minutes, device FROM sessions WHERE event_id IS NOT NULL")?;
    let rows = stmt.query_map([], |r| {
        Ok(moth_core::events::twins::Candidate { event_id: r.get(0)?, appid: r.get(1)?, start: r.get(2)?, minutes: r.get(3)?, place: r.get(4)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// One session row as the pair detection reads it.
pub(crate) fn twin_candidate(conn: &Connection, event_id: &str) -> Result<Option<moth_core::events::twins::Candidate>> {
    Ok(conn
        .query_row("SELECT event_id, appid, start, minutes, device FROM sessions WHERE event_id = ?1", [event_id], |r| {
            Ok(moth_core::events::twins::Candidate { event_id: r.get(0)?, appid: r.get(1)?, start: r.get(2)?, minutes: r.get(3)?, place: r.get(4)? })
        })
        .optional()?)
}

/// Retargets one event at the pre-log stream if it aims at the bare `origin` device.
fn retarget_legacy(event: &mut Event, stream: &DeviceId) -> bool {
    let target = match &mut event.payload {
        Payload::Fact(Fact::SessionAmended(a)) => &mut a.target,
        Payload::Fact(Fact::Reverted { target } | Fact::Restored { target }) => target,
        _ => return false,
    };
    if target.device.as_str() != LEGACY_ORIGIN {
        return false;
    }
    target.device = stream.clone();
    true
}

/// Moves what an earlier build kept under the bare device `origin` into this install's pre-log stream
/// `origin-<device>`: the adopted sessions themselves, this install's own edits and reverts of them, and the
/// event ids the tables hold. Safe to repeat. Answers how many events it moved or re-aimed.
pub(crate) fn move_prelog_stream(conn: &Connection) -> Result<usize> {
    let legacy: i64 = conn.query_row("SELECT count(*) FROM event_log WHERE device = ?1 OR target LIKE ?2", params![LEGACY_ORIGIN, format!("{LEGACY_ORIGIN}:%")], |r| r.get(0))?;
    let stale_rows: i64 = conn.query_row("SELECT count(*) FROM sessions WHERE event_id LIKE ?1", [format!("{LEGACY_ORIGIN}:%")], |r| r.get(0))?;
    if legacy == 0 && stale_rows == 0 {
        return Ok(0);
    }
    let stream = prelog_stream(conn)?;
    let mut moved = 0;
    let mut stmt = conn.prepare("SELECT json FROM event_log WHERE device = ?1 ORDER BY seq")?;
    let adopted: Vec<Event> = stmt.query_map([LEGACY_ORIGIN], |r| r.get::<_, String>(0))?.map(|t| Ok(serde_json::from_str(&t?)?)).collect::<Result<_>>()?;
    drop(stmt);
    for mut event in adopted {
        conn.execute("DELETE FROM event_log WHERE device = ?1 AND seq = ?2", params![LEGACY_ORIGIN, event.id.seq as i64])?;
        event.id.device = stream.clone();
        event.hlc.device = stream.clone();
        store(conn, &event)?;
        moved += 1;
    }
    let mut stmt = conn.prepare("SELECT device, seq, json FROM event_log WHERE target LIKE ?1")?;
    let aimed: Vec<(String, i64, String)> = stmt.query_map([format!("{LEGACY_ORIGIN}:%")], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    drop(stmt);
    for (device, seq, text) in aimed {
        let mut event: Event = serde_json::from_str(&text)?;
        if retarget_legacy(&mut event, &stream) {
            let target = session_of(&event.payload, &event.id).map(|t| id_text(&t));
            conn.execute("UPDATE event_log SET json = ?3, target = ?4 WHERE device = ?1 AND seq = ?2", params![device, seq, serde_json::to_string(&event)?, target])?;
            moved += 1;
        }
    }
    let renamed = format!("{}:", stream.as_str());
    for table in ["sessions", "session_checks", "session_timer"] {
        if has_column(conn, table, "event_id")? {
            conn.execute(&format!("UPDATE {table} SET event_id = ?1 || substr(event_id, {}) WHERE event_id LIKE ?2", LEGACY_ORIGIN.len() + 2), params![renamed, format!("{LEGACY_ORIGIN}:%")])?;
        }
    }
    let diffs = verify(conn)?;
    if !diffs.is_empty() {
        return Err(crate::needs_repair::mismatch(format!("the session history did not match the old table after the move of the old history into its own stream; nothing was changed:\n{}", diffs.join("\n"))));
    }
    Ok(moved)
}

fn clock_text(clock: &Option<ClockOff>) -> Option<String> {
    clock.as_ref().and_then(|c| serde_json::to_string(c).ok())
}

/// Makes the `sessions` row for one event match what the log says, inserting, updating or deleting it.
pub(crate) fn refresh(conn: &Connection, id: &EventId, want_row_id: Option<i64>) -> Result<Option<i64>> {
    let state = session_state(&load_for(conn, id)?, id);
    let text = id_text(id);
    let existing: Option<i64> = conn.query_row("SELECT id FROM sessions WHERE event_id = ?1", [&text], |r| r.get(0)).optional()?;
    match (state, existing) {
        (None, Some(row_id)) => {
            conn.execute("DELETE FROM sessions WHERE id = ?1", [row_id])?;
            Ok(None)
        }
        (None, None) => Ok(None),
        (Some(s), Some(row_id)) => {
            conn.execute(
                "UPDATE sessions SET appid = ?1, start = ?2, end = ?3, minutes = ?4, source = ?5, flagged = ?6, note = ?7, edited = ?8, kind = ?9, device = ?10, recovered = ?11, clock_off = ?12, clock_kept = ?13 WHERE id = ?14",
                params![s.appid, s.start, s.end, s.minutes, s.source, s.flagged, s.note, s.edited, s.kind, s.place, s.recovered, clock_text(&s.clock_off), s.clock_kept, row_id],
            )?;
            Ok(Some(row_id))
        }
        (Some(s), None) => {
            conn.execute(
                "INSERT INTO sessions (id, event_id, appid, start, end, minutes, source, flagged, note, edited, kind, device, recovered, clock_off, clock_kept) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                params![want_row_id, text, s.appid, s.start, s.end, s.minutes, s.source, s.flagged, s.note, s.edited, s.kind, s.place, s.recovered, clock_text(&s.clock_off), s.clock_kept],
            )?;
            let row_id = conn.last_insert_rowid();
            if let Some(event) = load_for(conn, id)?.get(id) {
                set_meta(conn, event)?;
            }
            Ok(Some(row_id))
        }
    }
}

/// Records a new session and returns its row id; `row_id` asks for a specific one (undo puts a
/// session back under the id the page knows it by).
pub fn record(conn: &Connection, state: SessionState, row_id: Option<i64>) -> Result<i64> {
    record_based(conn, state, row_id, None)
}

/// As `record`, for a session derived from console readings: `basis` names what it was worked out from.
pub fn record_based(conn: &Connection, state: SessionState, row_id: Option<i64>, basis: Option<&str>) -> Result<i64> {
    let source = state.source.clone();
    let clock_off = state.clock_off.clone();
    let mut recorded: SessionRecorded = state.into();
    recorded.basis = basis.map(str::to_string);
    crate::db::write(conn, |conn| {
        let event = emit(conn, Fact::SessionRecorded(recorded), source.as_deref())?;
        if let Some(clock_off) = clock_off {
            let mut patch = SessionAmended::of(event.id.clone());
            patch.clock_off = Some(clock_off);
            emit(conn, Fact::SessionAmended(patch), Some("clock"))?;
        }
        refresh(conn, &event.id, row_id)?.context("a recorded session produced no row")
    })
}

/// Changes part of one session. False when there is no such row.
pub fn amend(conn: &Connection, row_id: i64, change: impl FnOnce(&mut SessionAmended)) -> Result<bool> {
    crate::db::write(conn, |conn| {
        let Some(target) = event_id_of_row(conn, row_id)? else {
            return Ok(false);
        };
        let mut patch = SessionAmended::of(target.clone());
        change(&mut patch);
        emit(conn, Fact::SessionAmended(patch), Some("manual"))?;
        refresh(conn, &target, None)?;
        Ok(true)
    })
}

/// "Keep these times": the player answers a clock mark for good. It is an event, so it syncs, and no later mark brings the question back.
pub fn keep_clock(conn: &Connection, row_id: i64) -> Result<bool> {
    amend(conn, row_id, |a| a.clock_kept = Some(true))
}

/// Takes one session out of the list; the event stays, so the removal can be undone.
pub fn remove(conn: &Connection, row_id: i64) -> Result<bool> {
    crate::db::write(conn, |conn| {
        let Some(target) = event_id_of_row(conn, row_id)? else {
            return Ok(false);
        };
        emit(conn, Fact::Reverted { target: target.clone() }, Some("manual"))?;
        refresh(conn, &target, None)?;
        Ok(true)
    })
}

/// Rows the table and the log disagree on; empty when the projection matches field for field.
pub fn verify(conn: &Connection) -> Result<Vec<String>> {
    let projected = project(&load_all(conn)?);
    let mut stmt = conn.prepare(&format!("SELECT {ROW_COLUMNS} FROM sessions ORDER BY id"))?;
    let rows: Vec<Row> = stmt.query_map([], row_of)?.collect::<rusqlite::Result<_>>()?;
    let mut diffs = vec![];
    let mut seen: BTreeMap<EventId, i64> = BTreeMap::new();
    for row in &rows {
        let Some(text) = &row.event_id else {
            diffs.push(format!("row {} has no event", row.id));
            continue;
        };
        let id = parse_id(text)?;
        match projected.get(&id) {
            None => diffs.push(format!("row {} ({text}) is not in the log's projection", row.id)),
            Some(want) if *want != row.state => diffs.push(format!("row {} ({text}) differs: table {:?} vs log {:?}", row.id, row.state, want)),
            Some(_) => {}
        }
        seen.insert(id, row.id);
    }
    for id in projected.keys().filter(|id| !seen.contains_key(*id)) {
        diffs.push(format!("{} is in the log but has no row", id_text(id)));
    }
    diffs.truncate(MAX_DIFFS);
    Ok(diffs)
}

fn backup_path(db: &std::path::Path) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let name = db.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "moth.sqlite3".into());
    db.with_file_name(format!("{name}.pre-events-{stamp}"))
}

/// Runs on every open. Rows without an event get one in a single transaction and the projection
/// is checked against the table before it commits; any difference rolls everything back and the
/// app does not open. A copy of the database is made first.
pub fn migrate(conn: &mut Connection) -> Result<()> {
    ensure_schema(conn)?;
    let pending: i64 = conn.query_row("SELECT count(*) FROM sessions WHERE event_id IS NULL", [], |r| r.get(0))?;
    if pending == 0 {
        link_references(conn)?;
        return fill_meta(conn);
    }
    if let Some(db) = conn.path().filter(|p| !p.is_empty()).map(PathBuf::from) {
        backup_before_migration_to(conn, &backup_path(&db))?;
    }
    crate::db::write(conn, |tx| {
    let rows: Vec<Row> = {
        let mut stmt = tx.prepare(&format!("SELECT {ROW_COLUMNS} FROM sessions WHERE event_id IS NULL ORDER BY id"))?;
        let all = stmt.query_map([], row_of)?.collect::<rusqlite::Result<_>>()?;
        all
    };
    for row in &rows {
        adopt(tx, row)?;
    }
    let diffs = verify(tx)?;
    if !diffs.is_empty() {
        return Err(crate::needs_repair::mismatch(format!("the session history did not match the old table after the move to events; nothing was changed:\n{}", diffs.join("\n"))));
    }
    link_references(tx)?;
    fill_meta(tx)?;
    Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::{self, NewSession, KIND_MANUAL};
    use std::path::Path;

    fn mem() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn manual(conn: &Connection, appid: &str, start: &str, end: &str, minutes: f64) -> i64 {
        repo::append_session(conn, &NewSession { appid, start, end, minutes, source: Some("manual"), edited: false, kind: KIND_MANUAL, device: Some("PC") }).unwrap();
        conn.query_row("SELECT id FROM sessions WHERE start = ?1", [start], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_timer_badge_and_a_long_session_answer_follow_the_session_when_its_start_is_edited() {
        let conn = mem();
        let id = manual(&conn, "730", "2026-10-01T20:00:00+02:00", "2026-10-01T23:00:00+02:00", 180.0);
        let uuid = repo::current_user(&conn).unwrap();
        repo::mark_timer_session(&conn, id).unwrap();
        let event_id = event_id_of_start(&conn, "2026-10-01T20:00:00+02:00").unwrap().unwrap();
        conn.execute("INSERT INTO session_checks (uuid, start, answer, event_id) VALUES (?1, '2026-10-01T20:00:00+02:00', 'keep', ?2)", params![uuid, event_id]).unwrap();
        repo::update_session_by_id(&conn, id, "2026-10-01T19:30:00+02:00", "2026-10-01T22:30:00+02:00", 180.0).unwrap();
        let moved = "2026-10-01T19:30:00+02:00".to_string();
        assert!(repo::timer_starts(&conn).unwrap().contains(&moved));
        assert!(referenced_starts(&conn, "session_checks", "t.uuid = ?1", &[&uuid]).unwrap().contains(&moved));
    }

    #[test]
    fn references_from_before_event_ids_are_linked_once_and_a_gone_session_keeps_its_start() {
        let mut conn = mem();
        let _ = manual(&conn, "730", "2026-10-01T20:00:00+02:00", "2026-10-01T21:00:00+02:00", 60.0);
        conn.execute("INSERT INTO session_timer (start) VALUES ('2026-10-01T20:00:00+02:00'), ('2026-09-01T20:00:00+02:00')", []).unwrap();
        migrate(&mut conn).unwrap();
        let linked: i64 = conn.query_row("SELECT count(*) FROM session_timer WHERE event_id IS NOT NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(linked, 1);
        assert_eq!(repo::timer_starts(&conn).unwrap().len(), 2);
    }

    #[test]
    fn a_session_row_carries_how_precise_and_how_attributed_its_event_was() {
        let mut conn = mem();
        manual(&conn, "730", "2026-10-01T20:00:00+02:00", "2026-10-01T21:00:00+02:00", 60.0);
        repo::append_session(&conn, &NewSession { appid: "5", start: "2026-10-02T20:00:00+02:00", end: "2026-10-02T21:00:00+02:00", minutes: 60.0, source: Some("nintendo"), edited: false, kind: repo::KIND_AUTO, device: Some("Switch") }).unwrap();
        let read = |c: &Connection, appid: &str| c.query_row::<(Option<String>, Option<String>), _, _>("SELECT precision, attribution FROM sessions WHERE appid = ?1", [appid], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(read(&conn, "730"), (Some("measured".into()), Some("exact".into())));
        assert_eq!(read(&conn, "5"), (Some("derived".into()), Some("exact".into())));
        conn.execute("UPDATE sessions SET precision = NULL, attribution = NULL", []).unwrap();
        migrate(&mut conn).unwrap();
        assert_eq!(read(&conn, "5").0.as_deref(), Some("derived"));
    }

    #[test]
    fn an_edit_whose_row_refresh_fails_leaves_no_event_behind() {
        let conn = mem();
        let id = manual(&conn, "730", "2026-10-01T20:00:00+02:00", "2026-10-01T21:00:00+02:00", 60.0);
        let events = event_count(&conn);
        conn.execute_batch("CREATE TRIGGER refuse_update BEFORE UPDATE ON sessions BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        assert!(amend(&conn, id, |p| p.minutes = Some(30.0)).is_err());
        assert_eq!(event_count(&conn), events);
        conn.execute_batch("DROP TRIGGER refuse_update; CREATE TRIGGER refuse_delete BEFORE DELETE ON sessions BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        assert!(remove(&conn, id).is_err());
        assert_eq!(event_count(&conn), events);
    }

    fn event_count(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM event_log", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn old_rows_get_origin_events_keep_their_ids_and_match_the_table() {
        let mut conn = mem();
        conn.execute_batch(
            "INSERT INTO sessions (id, appid, start, end, minutes, source, flagged, note, edited, kind, device) VALUES
               (7, '730', '2026-10-01T20:00:00+02:00', '2026-10-01T21:00:00+02:00', 60.0, NULL, 0, NULL, 0, 'auto', NULL),
               (9, 'gog:1', '2026-10-02T20:00:00+02:00', NULL, 12.5, 'manual', 1, 'late', 1, 'manual', 'PS5'),
               (11, 'local:x', 'garbage', '', 3.0, 'nintendo', 0, NULL, 0, 'auto', 'Switch');",
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let ids: Vec<(i64, String)> = conn.prepare("SELECT id, event_id FROM sessions ORDER BY id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        let stream = existing_prelog_stream(&conn).unwrap().unwrap();
        assert_eq!(ids, [7, 9, 11].map(|n| (n, format!("{}:{n}", stream.as_str()))));
        assert!(verify(&conn).unwrap().is_empty());
        assert_eq!(event_count(&conn), 3);
        migrate(&mut conn).unwrap();
        assert_eq!(event_count(&conn), 3);
    }

    #[test]
    fn a_new_session_is_an_event_with_a_row_and_the_install_has_one_device_id() {
        let conn = mem();
        let id = manual(&conn, "730", "2026-10-01T20:00:00+02:00", "2026-10-01T21:00:00+02:00", 60.0);
        manual(&conn, "730", "2026-10-02T20:00:00+02:00", "2026-10-02T21:00:00+02:00", 60.0);
        let device = device_id(&conn).unwrap();
        let event_id: String = conn.query_row("SELECT event_id FROM sessions WHERE id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(event_id, format!("{}:1", device.as_str()));
        let seqs: Vec<i64> = conn.prepare("SELECT seq FROM event_log ORDER BY seq").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(seqs, [1, 2]);
        assert!(verify(&conn).unwrap().is_empty());
    }

    #[test]
    fn edit_move_and_delete_change_the_row_through_events_and_stay_verified() {
        let conn = mem();
        let id = manual(&conn, "730", "2026-10-01T20:00:00+02:00", "2026-10-01T21:00:00+02:00", 60.0);
        assert!(repo::update_session_by_id(&conn, id, "2026-10-01T20:05:00+02:00", "2026-10-01T20:35:00+02:00", 30.0).unwrap());
        let row = repo::session_by_id(&conn, id).unwrap().unwrap();
        assert_eq!((row.start.as_str(), row.minutes, row.edited, row.flagged), ("2026-10-01T20:05:00+02:00", Some(30.0), true, false));
        assert!(repo::move_session_by_id(&conn, id, "440").unwrap());
        assert_eq!(repo::session_by_id(&conn, id).unwrap().unwrap().appid, "440");
        assert!(verify(&conn).unwrap().is_empty());
        assert!(repo::delete_session_by_id(&conn, id).unwrap());
        assert!(repo::session_by_id(&conn, id).unwrap().is_none());
        assert!(!repo::delete_session_by_id(&conn, id).unwrap());
        assert!(verify(&conn).unwrap().is_empty());
        let kinds: Vec<String> = conn.prepare("SELECT kind FROM event_log ORDER BY seq").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(kinds, ["session_recorded", "session_amended", "session_amended", "reverted"]);
    }

    #[test]
    fn a_session_edited_by_raw_sql_before_any_event_is_adopted_on_first_change() {
        let conn = mem();
        conn.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('730', 'a', 'b', 5.0)", []).unwrap();
        let id: i64 = conn.query_row("SELECT id FROM sessions", [], |r| r.get(0)).unwrap();
        assert!(repo::move_session_by_id(&conn, id, "440").unwrap());
        assert_eq!(event_count(&conn), 2);
        assert!(verify(&conn).unwrap().is_empty());
    }

    #[test]
    fn undo_puts_a_deleted_session_back_under_the_same_id() {
        let conn = mem();
        let id = manual(&conn, "730", "2026-10-01T20:00:00+02:00", "2026-10-01T21:00:00+02:00", 60.0);
        let before = repo::session_by_id(&conn, id).unwrap().unwrap();
        repo::delete_session_by_id(&conn, id).unwrap();
        repo::restore_sessions_by_id(&conn, &[], std::slice::from_ref(&before)).unwrap();
        let after = repo::session_by_id(&conn, id).unwrap().unwrap();
        assert_eq!((after.appid.as_str(), after.start.as_str(), after.minutes), ("730", "2026-10-01T20:00:00+02:00", Some(60.0)));
        assert!(verify(&conn).unwrap().is_empty());
    }

    #[test]
    fn another_devices_edit_of_its_own_pre_migration_session_leaves_ours_alone() {
        let mut conn = mem();
        conn.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('730', 'a', 'b', 5.0)", []).unwrap();
        migrate(&mut conn).unwrap();
        let theirs = DeviceId::new("dtheirs").unwrap();
        let revert = Event {
            id: EventId { device: theirs.clone(), seq: 1 },
            hlc: Hlc { wall_ms: now_ms() + 1_000, counter: 0, device: theirs },
            source: classify(None).0,
            precision: classify(None).1,
            attribution: Attribution::Exact,
            schema: CURRENT_SCHEMA,
            payload: Payload::Fact(Fact::Reverted { target: EventId { device: DeviceId::new("origin-dtheirs").unwrap(), seq: 1 } }),
            extra: Default::default(),
            payload_extra: Default::default(),
        };
        let imported = import(&conn, &[revert]).unwrap();
        assert_eq!(imported.added, 1);
        let rows: i64 = conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 1);
        assert!(verify(&conn).unwrap().is_empty());
    }

    #[test]
    fn undo_of_an_edit_restores_the_earlier_values() {
        let conn = mem();
        let id = manual(&conn, "730", "2026-10-01T20:00:00+02:00", "2026-10-01T21:00:00+02:00", 60.0);
        let before = repo::session_by_id(&conn, id).unwrap().unwrap();
        repo::update_session_by_id(&conn, id, "2026-10-01T20:00:00+02:00", "2026-10-01T20:10:00+02:00", 10.0).unwrap();
        repo::restore_sessions_by_id(&conn, &[id], std::slice::from_ref(&before)).unwrap();
        let after = repo::session_by_id(&conn, id).unwrap().unwrap();
        assert_eq!((after.minutes, after.edited), (Some(60.0), false));
        assert!(verify(&conn).unwrap().is_empty());
    }

    #[test]
    fn restoring_by_id_removes_and_reinserts_through_events() {
        let conn = mem();
        let id = manual(&conn, "730", "2026-10-01T20:00:00+02:00", "2026-10-01T21:00:00+02:00", 60.0);
        let before = repo::sessions_of_games(&conn, &["730".to_string()]).unwrap();
        repo::restore_sessions_by_id(&conn, &[id], &before).unwrap();
        assert_eq!(repo::sessions_of_games(&conn, &["730".to_string()]).unwrap().len(), 1);
        assert!(verify(&conn).unwrap().is_empty());
    }

    #[test]
    fn verify_names_a_row_that_was_changed_behind_the_log() {
        let conn = mem();
        let id = manual(&conn, "730", "2026-10-01T20:00:00+02:00", "2026-10-01T21:00:00+02:00", 60.0);
        conn.execute("UPDATE sessions SET minutes = 61.0 WHERE id = ?1", [id]).unwrap();
        let diffs = verify(&conn).unwrap();
        assert_eq!(diffs.len(), 1);
        assert!(diffs[0].contains(&format!("row {id}")), "{diffs:?}");
        conn.execute("DELETE FROM sessions WHERE id = ?1", [id]).unwrap();
        assert!(verify(&conn).unwrap()[0].contains("has no row"));
    }

    #[test]
    fn a_mismatch_during_migration_changes_nothing() {
        let mut conn = mem();
        conn.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('730', 'a', 'b', 5.0)", []).unwrap();
        conn.execute("INSERT INTO event_log (device, seq, wall_ms, counter, kind, target, json) VALUES ('origin-dtheirs', 1, 0, 1, 'session_recorded', 'origin-dtheirs:1', ?1)", [bogus_origin_event()]).unwrap();
        let err = migrate(&mut conn).unwrap_err().to_string();
        assert!(err.contains("did not match"), "{err}");
        let adopted: i64 = conn.query_row("SELECT count(*) FROM sessions WHERE event_id IS NOT NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(adopted, 0);
    }

    #[test]
    fn a_forced_mismatch_still_opens_flags_the_file_and_pauses_sync() {
        let dir = std::env::temp_dir().join(format!("moth_degraded_open_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moth.sqlite3");
        drop(crate::db::open(&path).unwrap());
        let mut conn = Connection::open(&path).unwrap();
        conn.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('730', 'a', 'b', 5.0)", []).unwrap();
        conn.execute("INSERT INTO event_log (device, seq, wall_ms, counter, kind, target, json) VALUES ('origin-dtheirs', 1, 0, 1, 'session_recorded', 'origin-dtheirs:1', ?1)", [bogus_origin_event()]).unwrap();
        assert!(!crate::needs_repair::is_set(&conn));
        conn.pragma_update(None, "user_version", 0).unwrap();
        crate::db::init(&mut conn, &path).expect("a mismatch must not fail the open");
        assert!(crate::needs_repair::is_set(&conn));
        assert_eq!(crate::schema::stored_version(&conn).unwrap(), 0, "a skipped step leaves the version unset so the next open tries again");
        assert!(crate::device_sync::begin(&conn).unwrap_err().to_string().contains("needs repair"));
        let n: i64 = conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "reads keep working");
        conn.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('730', 'c', 'd', 5.0)", []).unwrap();
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_kept_under_the_bare_origin_device_moves_into_the_stream_with_its_edits_and_ids() {
        let conn = mem();
        conn.execute("INSERT INTO sessions (id, appid, start, end, minutes, kind, event_id) VALUES (1, 'other', 'a', 'b', 5.0, 'auto', 'origin:1')", []).unwrap();
        let legacy: Event = serde_json::from_str(&bogus_origin_event().replace("origin-dtheirs", "origin")).unwrap();
        store(&conn, &legacy).unwrap();
        let own = device_id(&conn).unwrap();
        let mut patch = SessionAmended::of(legacy.id.clone());
        patch.minutes = Some(7.0);
        let edit = Event { id: EventId { device: own.clone(), seq: 1 }, hlc: Hlc { wall_ms: now_ms(), counter: 0, device: own }, source: classify(None).0, precision: classify(None).1, attribution: Attribution::Exact, schema: CURRENT_SCHEMA, payload: Payload::Fact(Fact::SessionAmended(patch)), extra: Default::default(), payload_extra: Default::default() };
        store(&conn, &edit).unwrap();
        conn.execute("UPDATE sessions SET minutes = 7.0 WHERE id = 1", []).unwrap();
        assert!(move_prelog_stream(&conn).unwrap() >= 2);
        let stream = existing_prelog_stream(&conn).unwrap().unwrap();
        let ids: Vec<String> = conn.prepare("SELECT event_id FROM sessions").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(ids, [format!("{}:1", stream.as_str())]);
        let bare: i64 = conn.query_row("SELECT count(*) FROM event_log WHERE device = 'origin' OR target LIKE 'origin:%'", [], |r| r.get(0)).unwrap();
        assert_eq!(bare, 0);
        assert!(verify(&conn).unwrap().is_empty());
        assert_eq!(move_prelog_stream(&conn).unwrap(), 0, "safe to repeat");
    }

    #[test]
    fn a_session_with_an_implausible_length_from_a_peer_gets_no_row() {
        let conn = mem();
        let ok: Event = serde_json::from_str(&bogus_origin_event()).unwrap();
        let bad: Event = serde_json::from_str(&bogus_origin_event().replace("origin-dtheirs", "origin-dbad").replace("\"minutes\":5.0", "\"minutes\":1.7e12")).unwrap();
        assert!(bad.id != ok.id);
        for e in [&ok, &bad] {
            store(&conn, e).unwrap();
            refresh(&conn, &e.id, None).unwrap();
        }
        let rows: i64 = conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 1, "only the plausible session is a row");
    }

    fn bogus_origin_event() -> String {
        let state = SessionState { appid: "other".into(), start: "a".into(), end: Some("b".into()), minutes: Some(5.0), source: None, flagged: false, note: None, edited: false, kind: "auto".into(), place: None, recovered: false, clock_off: None, clock_kept: false };
        let id = EventId { device: DeviceId::new("origin-dtheirs").unwrap(), seq: 1 };
        let (source, precision) = classify(None);
        let event = Event { id: id.clone(), hlc: Hlc { wall_ms: 0, counter: 1, device: id.device }, source, precision, attribution: Attribution::Exact, schema: CURRENT_SCHEMA, payload: Payload::Fact(Fact::SessionRecorded(state.into())), extra: Default::default(), payload_extra: Default::default() };
        serde_json::to_string(&event).unwrap()
    }

    #[test]
    fn the_migration_backs_up_a_real_file_first() {
        let dir = std::env::temp_dir().join(format!("moth_session_events_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("moth.sqlite3");
        let mut conn = crate::db::open(&db).unwrap();
        conn.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('730', 'a', 'b', 5.0)", []).unwrap();
        migrate(&mut conn).unwrap();
        let backups: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().contains(".pre-events-")).collect();
        assert_eq!(backups.len(), 1);
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "set MOTH_DB_COPY to a copy of a real database"]
    fn a_copy_of_a_real_database_migrates_and_verifies() {
        let path = std::env::var("MOTH_DB_COPY").expect("MOTH_DB_COPY");
        let mut conn = crate::db::open(Path::new(&path)).unwrap();
        migrate(&mut conn).unwrap();
        assert!(verify(&conn).unwrap().is_empty());
        let rows: i64 = conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap();
        let events: i64 = conn.query_row("SELECT count(*) FROM event_log", [], |r| r.get(0)).unwrap();
        eprintln!("sessions {rows}, events {events}");
        assert_eq!(rows, events);
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;
    use moth_core::events::sets::{latest, PREF_PREFIX};
    use rusqlite::StatementStatus;
    use serde_json::{json, Value};
    use std::path::Path;

    fn mem() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn set(conn: &Connection, key: &str, value: Value) -> Event {
        emit(conn, Fact::Set { key: key.to_string(), value }, Some("manual")).unwrap()
    }

    fn remote(device: &str, seq: u64, wall: u64, payload: Fact) -> Event {
        let (source, precision) = classify(Some("manual"));
        Writer::from_state(DeviceId::new(device).unwrap(), SKEW_MS, seq, Some((wall, 0))).write(wall + 1, source, precision, Attribution::Exact, Payload::Fact(payload)).unwrap()
    }

    fn matches_whole_log(conn: &Connection, prefix: &str) {
        let want: BTreeMap<String, Value> = latest(&load_all(conn).unwrap()).into_iter().filter(|(k, v)| k.starts_with(prefix) && !v.is_null()).collect();
        assert_eq!(present_prefix(conn, prefix, str::to_string).unwrap(), want);
    }

    #[test]
    fn the_stored_latest_values_always_equal_a_fold_of_the_whole_log() {
        let conn = mem();
        let a = set(&conn, "pref:t:a", json!(1));
        set(&conn, "pref:t:b", json!(1));
        let a2 = set(&conn, "pref:t:a", json!(2));
        matches_whole_log(&conn, PREF_PREFIX);
        emit(&conn, Fact::Reverted { target: a2.id.clone() }, Some("manual")).unwrap();
        matches_whole_log(&conn, PREF_PREFIX);
        assert_eq!(present_prefix(&conn, PREF_PREFIX, str::to_string).unwrap()["pref:t:a"], json!(1), "a revert falls back to the value before it");
        emit(&conn, Fact::Restored { target: a2.id.clone() }, Some("manual")).unwrap();
        matches_whole_log(&conn, PREF_PREFIX);
        emit(&conn, Fact::Reverted { target: a.id.clone() }, Some("manual")).unwrap();
        set(&conn, "pref:t:b", Value::Null);
        matches_whole_log(&conn, PREF_PREFIX);
        let r1 = remote("dremote", 1, 1_000, Fact::Set { key: "pref:t:c".into(), value: json!(5) });
        let r2 = remote("dremote", 2, 1_001, Fact::Reverted { target: r1.id.clone() });
        import(&conn, &[r2]).unwrap();
        import(&conn, &[r1]).unwrap();
        matches_whole_log(&conn, PREF_PREFIX);
        assert!(!present_prefix(&conn, PREF_PREFIX, str::to_string).unwrap().contains_key("pref:t:c"), "a revert that arrived before its set still hides it");
        let older = remote("dremote", 3, 2, Fact::Set { key: "pref:t:a".into(), value: json!(99) });
        import(&conn, &[older]).unwrap();
        matches_whole_log(&conn, PREF_PREFIX);
    }

    type LogRow = (String, i64, i64, i64, String, Option<String>, String);

    fn log_rows(conn: &Connection) -> Vec<LogRow> {
        conn.prepare("SELECT device, seq, wall_ms, counter, kind, target, json FROM event_log ORDER BY device, seq")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn latest_table(conn: &Connection) -> Vec<(String, String)> {
        conn.prepare("SELECT key, device || ':' || seq || '=' || value FROM set_latest WHERE key >= 'pref:t:' AND key < 'pref:t;' ORDER BY key").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    #[test]
    fn two_events_with_one_id_end_as_the_same_row_whichever_arrives_first() {
        let tie_a = remote("dclash", 1, 1_000, Fact::Set { key: "pref:t:a".into(), value: json!(1) });
        let tie_b = remote("dclash", 1, 1_000, Fact::Set { key: "pref:t:b".into(), value: json!(2) });
        let older = remote("dclash", 2, 1_000, Fact::Set { key: "pref:t:a".into(), value: json!(3) });
        let newer = remote("dclash", 2, 5_000, Fact::Set { key: "pref:t:a".into(), value: json!(4) });
        let mut fold = EventLog::new();
        for e in [&tie_a, &tie_b, &older, &newer] {
            fold.insert(e.clone());
        }
        let (first, second) = (mem(), mem());
        import(&first, &[tie_a.clone(), newer.clone()]).unwrap();
        let replaced = import(&first, &[tie_b.clone(), older.clone()]).unwrap();
        import(&second, &[tie_b, older]).unwrap();
        let late = import(&second, &[tie_a, newer]).unwrap();
        assert_eq!(replaced.added + late.added, 2, "the older clock replaces once, the tie's winner once, losers never");
        assert_eq!(log_rows(&first), log_rows(&second));
        assert_eq!(latest_table(&first), latest_table(&second));
        assert_eq!(load_all(&first).unwrap().iter().cloned().collect::<Vec<_>>(), fold.iter().cloned().collect::<Vec<_>>(), "the same winners as the log in moth-core");
        matches_whole_log(&first, PREF_PREFIX);
        matches_whole_log(&second, PREF_PREFIX);
        let kept: i64 = first.query_row("SELECT json_extract(json, '$.payload.data.value') FROM event_log WHERE device = 'dclash' AND seq = 2", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, 3, "the older clock wins seq 2 whichever arrived first");
    }

    #[test]
    fn an_old_log_gets_its_latest_values_and_bases_filled_in_place() {
        let conn = mem();
        set(&conn, "pref:t:a", json!(1));
        set(&conn, "pref:t:a", json!(2));
        conn.execute("DELETE FROM set_latest", []).unwrap();
        backfill_log_shape(&conn).unwrap();
        matches_whole_log(&conn, PREF_PREFIX);
        assert_eq!(present_prefix(&conn, PREF_PREFIX, str::to_string).unwrap()["pref:t:a"], json!(2));
    }

    const NOW: u64 = 1_800_000_000_000;
    const HOUR: u64 = 3_600_000;

    fn held_rows(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM event_held", [], |r| r.get(0)).unwrap()
    }

    fn at(device: &str, seq: u64, wall: u64, key: &str, value: Value) -> Event {
        remote(device, seq, wall - 1, Fact::Set { key: key.into(), value })
    }

    #[test]
    fn held_changes_of_a_forgotten_device_are_dropped_not_kept_forever() {
        let conn = mem();
        crate::sync_peers::forget(&conn, "dgone").unwrap();
        import_at(&conn, &[at("dgone", 1, NOW + 5 * HOUR, "pref:t:a", json!(1))], NOW).unwrap();
        assert_eq!(held_rows(&conn), 1);
        assert_eq!(release_due(&conn, NOW + 5 * HOUR).unwrap().added, 0, "never taken in");
        assert_eq!(held_rows(&conn), 0, "and not left waiting");
        crate::sync_peers::forget_none(&conn).unwrap();
        import_at(&conn, &[at("dgone", 2, NOW + 9 * HOUR, "pref:t:a", json!(2)), at("origin-dgone", 1, NOW + 9 * HOUR, "pref:t:b", json!(2))], NOW).unwrap();
        assert_eq!(held_rows(&conn), 2);
        crate::sync_peers::forget(&conn, "dgone").unwrap();
        assert_eq!(held_rows(&conn), 0, "forgetting a device drops what was held from it");
    }

    #[test]
    fn an_event_dated_far_ahead_is_held_apart_and_wins_nothing_until_its_time_comes() {
        let conn = mem();
        let honest = at("dpc", 1, NOW, "pref:t:a", json!("honest"));
        let skewed = at("dphone", 1, NOW + 30 * 24 * HOUR, "pref:t:a", json!("skewed"));
        let got = import_at(&conn, &[honest, skewed.clone()], NOW).unwrap();
        assert_eq!((got.added, got.held.len()), (1, 1));
        assert_eq!((got.held[0].held, got.held[0].ahead_ms), (1, 30 * 24 * HOUR));
        assert_eq!(present_prefix(&conn, PREF_PREFIX, str::to_string).unwrap()["pref:t:a"], json!("honest"));
        assert_eq!(held_rows(&conn), 1);
        let in_log: i64 = conn.query_row("SELECT count(*) FROM event_log WHERE device = 'dphone'", [], |r| r.get(0)).unwrap();
        assert_eq!(in_log, 0);
        assert_eq!(release_due(&conn, NOW + 29 * 24 * HOUR).unwrap().added, 0);
        assert_eq!(held_rows(&conn), 1, "still ahead of the clock");
        let released = release_due(&conn, NOW + 30 * 24 * HOUR).unwrap();
        assert_eq!(released.added, 1);
        assert_eq!(held_rows(&conn), 0);
        assert_eq!(present_prefix(&conn, PREF_PREFIX, str::to_string).unwrap()["pref:t:a"], json!("skewed"));
        matches_whole_log(&conn, PREF_PREFIX);
    }

    fn skewed_session(device: &str, end_ms: u64) -> Event {
        let stamp = |ms: u64| chrono::DateTime::from_timestamp_millis(ms as i64).unwrap().to_rfc3339();
        let recorded = SessionRecorded { appid: "730".into(), start: stamp(end_ms - HOUR), end: Some(stamp(end_ms)), minutes: Some(60.0), source: None, flagged: false, note: None, edited: false, kind: "auto".into(), place: None, basis: None, recovered: false };
        remote(device, 1, end_ms + 1_000, Fact::SessionRecorded(recorded))
    }

    fn row_of_device(conn: &Connection, event: &Event) -> crate::repo::SessionRow {
        let id: i64 = conn.query_row("SELECT id FROM sessions WHERE event_id = ?1", [id_text(&event.id)], |r| r.get(0)).unwrap();
        crate::repo::session_by_id(conn, id).unwrap().unwrap()
    }

    #[test]
    fn a_session_from_a_clock_running_ahead_is_marked_with_the_device_and_keeping_the_times_clears_it_for_good() {
        let conn = mem();
        crate::sync_peers::note_paired(&conn, "dphone", "Pixel").unwrap();
        let skewed = skewed_session("dphone", NOW + 5 * HOUR);
        import_at(&conn, std::slice::from_ref(&skewed), NOW).unwrap();
        assert_eq!(release_due(&conn, NOW + 5 * HOUR).unwrap().added, 1);
        let row = row_of_device(&conn, &skewed);
        assert_eq!(row.clock_off, Some(ClockOff { device: "Pixel".into(), minutes: 300 }));
        assert!(!row.recovered && !row.edited);
        assert!(verify(&conn).unwrap().is_empty());
        let events_of = |c: &Connection| -> i64 { c.query_row("SELECT count(*) FROM event_log", [], |r| r.get(0)).unwrap() };
        let mark_events = events_of(&conn);

        assert!(keep_clock(&conn, row.id).unwrap());
        assert_eq!(row_of_device(&conn, &skewed).clock_off, None);
        assert_eq!(events_of(&conn), mark_events + 1, "the answer is an event, so it syncs");

        import_at(&conn, std::slice::from_ref(&skewed), NOW + 5 * HOUR).unwrap();
        release_due(&conn, NOW + 6 * HOUR).unwrap();
        assert_eq!(row_of_device(&conn, &skewed).clock_off, None, "meeting the same session again does not bring the mark back");
        assert!(verify(&conn).unwrap().is_empty());
    }

    #[test]
    fn a_kept_answer_that_arrives_from_another_device_settles_the_mark_whichever_comes_first() {
        let conn = mem();
        let skewed = skewed_session("dphone", NOW + 5 * HOUR);
        let mut keep = SessionAmended::of(skewed.id.clone());
        keep.clock_kept = Some(true);
        let keep = remote("dtablet", 1, NOW + 5 * HOUR + 2_000, Fact::SessionAmended(keep));
        import_at(&conn, std::slice::from_ref(&skewed), NOW).unwrap();
        import_at(&conn, &[keep], NOW + 5 * HOUR + 3_000).unwrap();
        release_due(&conn, NOW + 5 * HOUR + 3_000).unwrap();
        assert_eq!(row_of_device(&conn, &skewed).clock_off, None);
        assert!(verify(&conn).unwrap().is_empty());
    }

    #[test]
    fn undoing_keep_edit_or_delete_of_a_marked_session_brings_the_mark_back_and_a_move_does_not_clear_it() {
        let conn = mem();
        crate::sync_peers::note_paired(&conn, "dphone", "Pixel").unwrap();
        let skewed = skewed_session("dphone", NOW + 5 * HOUR);
        import_at(&conn, std::slice::from_ref(&skewed), NOW).unwrap();
        release_due(&conn, NOW + 5 * HOUR).unwrap();
        let id = row_of_device(&conn, &skewed).id;
        let now = |c: &Connection| crate::repo::session_by_id(c, id).unwrap().unwrap();
        let before = now(&conn);
        let mark = before.clock_off.clone();
        assert!(mark.is_some());
        let undo = |c: &Connection| crate::repo::restore_sessions_by_id(c, &[id], std::slice::from_ref(&before)).unwrap();

        assert!(keep_clock(&conn, id).unwrap());
        assert_eq!(now(&conn).clock_off, None);
        undo(&conn);
        assert_eq!(now(&conn).clock_off, mark);

        crate::repo::update_session_by_id(&conn, id, &before.start, before.end.as_deref().unwrap(), 45.0).unwrap();
        assert_eq!(now(&conn).clock_off, None);
        undo(&conn);
        assert_eq!(now(&conn).clock_off, mark);

        assert!(crate::repo::delete_session_by_id(&conn, id).unwrap());
        undo(&conn);
        assert_eq!(now(&conn).clock_off, mark);

        assert!(crate::repo::move_session_by_id(&conn, id, "440").unwrap());
        let moved = now(&conn);
        assert_eq!(moved.appid, "440");
        assert_eq!(moved.clock_off, mark, "moving a session to another game is not an answer about its times");
        undo(&conn);
        let back = now(&conn);
        assert!(back.appid == before.appid && back.clock_off == mark);
        assert!(verify(&conn).unwrap().is_empty());
    }

    #[test]
    fn a_session_from_an_honest_clock_gets_no_mark_and_an_edit_still_only_sets_edited() {
        let conn = mem();
        let honest = skewed_session("dpc", NOW - HOUR);
        import_at(&conn, std::slice::from_ref(&honest), NOW).unwrap();
        assert_eq!(row_of_device(&conn, &honest).clock_off, None);
        let skewed = skewed_session("dphone", NOW + 5 * HOUR);
        import_at(&conn, std::slice::from_ref(&skewed), NOW).unwrap();
        release_due(&conn, NOW + 5 * HOUR).unwrap();
        let row = row_of_device(&conn, &skewed);
        assert!(row.clock_off.is_some());
        crate::repo::update_session_by_id(&conn, row.id, &row.start, row.end.as_deref().unwrap(), 45.0).unwrap();
        let edited = row_of_device(&conn, &skewed);
        assert!(edited.edited && edited.clock_off.is_none(), "editing the times answers the question");
        assert!(verify(&conn).unwrap().is_empty());
    }

    #[test]
    fn the_horizon_is_five_minutes_and_normal_events_are_stored_as_they_always_were() {
        let conn = mem();
        let edge = at("dpc", 1, NOW + horizon::HORIZON_MS, "pref:t:a", json!(1));
        let past = at("dpc", 2, NOW + horizon::HORIZON_MS + 1, "pref:t:b", json!(2));
        let old = at("dpc", 3, 5, "pref:t:c", json!(3));
        let got = import_at(&conn, &[edge, past, old], NOW).unwrap();
        assert_eq!((got.added, got.held[0].held), (2, 1));
        let keys: Vec<String> = present_prefix(&conn, PREF_PREFIX, str::to_string).unwrap().into_keys().collect();
        assert_eq!(keys, ["pref:t:a", "pref:t:c"]);
        assert_eq!(horizon::HORIZON_MS, 300_000);
    }

    #[test]
    fn a_held_event_is_held_once_and_a_taken_one_is_never_held_again() {
        let conn = mem();
        let skewed = at("dphone", 1, NOW + 5 * HOUR, "pref:t:a", json!(1));
        assert_eq!(import_at(&conn, std::slice::from_ref(&skewed), NOW).unwrap().held.len(), 1);
        let again = import_at(&conn, std::slice::from_ref(&skewed), NOW).unwrap();
        assert!(again.held.is_empty() && again.added == 0);
        assert_eq!(held_rows(&conn), 1);
        release_due(&conn, NOW + 5 * HOUR).unwrap();
        let after = import_at(&conn, &[skewed], NOW).unwrap();
        assert!(after.held.is_empty(), "already in the log, so nothing is held");
        assert_eq!(held_rows(&conn), 0);
    }

    #[test]
    fn a_clock_far_behind_holds_what_others_wrote_and_takes_it_when_it_catches_up() {
        let conn = mem();
        let events: Vec<Event> = (1..=3).map(|i| at("dpc", i, NOW + i * 1_000, "pref:t:a", json!(i))).collect();
        let behind = NOW - 400 * 24 * HOUR;
        let got = import_at(&conn, &events, behind).unwrap();
        assert_eq!((got.added, held_rows(&conn)), (0, 3));
        assert!(present_prefix(&conn, PREF_PREFIX, str::to_string).unwrap().is_empty());
        assert_eq!(release_due(&conn, NOW).unwrap().added, 3);
        assert_eq!(present_prefix(&conn, PREF_PREFIX, str::to_string).unwrap()["pref:t:a"], json!(3));
    }

    #[test]
    fn the_writer_ignores_held_and_legacy_future_stamps_but_stays_after_its_own() {
        let conn = mem();
        import_at(&conn, &[at("dphone", 1, NOW + 9 * HOUR, "pref:t:a", json!(1))], NOW).unwrap();
        let w = writer(&conn, NOW).unwrap();
        assert!(w.last().wall_ms <= NOW);
        let legacy = at("dold", 1, NOW + 400 * 24 * HOUR, "pref:t:b", json!(1));
        store(&conn, &legacy).unwrap();
        let w = writer(&conn, NOW).unwrap();
        assert!(w.last().wall_ms <= NOW, "an old, already stored future stamp from another device does not drag the clock");
        let own = device_id(&conn).unwrap();
        let mine = remote(own.as_str(), 1, NOW + 2 * HOUR, Fact::Set { key: "pref:t:c".into(), value: json!(1) });
        store(&conn, &mine).unwrap();
        assert_eq!(writer(&conn, NOW).unwrap().last().wall_ms, NOW + 2 * HOUR + 1, "its own stamps stay in order");
    }

    #[test]
    fn writing_after_a_future_event_arrived_uses_the_real_time() {
        let conn = mem();
        import(&conn, &[at("dphone", 1, now_ms() + 400 * 24 * HOUR, "pref:t:a", json!(1))]).unwrap();
        let wrote = set(&conn, "pref:t:z", json!(1));
        assert!(wrote.hlc.wall_ms <= now_ms() + 1_000);
    }

    fn scans(conn: &Connection, sql: &str, args: &[&dyn rusqlite::ToSql]) -> (i32, i32) {
        let mut stmt = conn.prepare(sql).unwrap();
        let mut rows = stmt.query(args).unwrap();
        while rows.next().unwrap().is_some() {}
        drop(rows);
        (stmt.get_status(StatementStatus::FullscanStep), stmt.get_status(StatementStatus::Sort))
    }

    #[test]
    fn hot_paths_do_not_scan_or_sort_a_large_log() {
        let conn = mem();
        crate::db::write(&conn, |tx| {
            for i in 0..12_000u32 {
                set(tx, &format!("pref:table:{}", i % 400), json!(i));
            }
            for i in 0..4_000u32 {
                set(tx, &format!("identity:gog:{}", i % 300), json!(format!("{i}")));
            }
            Ok::<_, anyhow::Error>(())
        })
        .unwrap();
        let total: i64 = conn.query_row("SELECT count(*) FROM event_log", [], |r| r.get(0)).unwrap();
        assert_eq!(total, 16_000);
        let end = prefix_end(PREF_PREFIX);
        let (bound, own) = (i64::MAX / 2, "dtest");
        let queries: [(&str, &str, Vec<&dyn rusqlite::ToSql>); 5] = [
            ("the writer's last stamp", LAST_STAMP_SQL, vec![&bound]),
            ("the writer's own stamp beyond the horizon", OWN_AHEAD_SQL, vec![&bound, &own]),
            ("a prefix of the log", PREFIX_SQL, vec![&PREF_PREFIX, &end]),
            ("a prefix of the stored latest values", LATEST_SQL, vec![&PREF_PREFIX, &end]),
            ("whether a prefix has events", HAS_UNDER_SQL, vec![&PREF_PREFIX, &end]),
        ];
        for (what, sql, args) in &queries {
            let (full, sort) = scans(&conn, sql, args);
            assert!(full == 0 && sort == 0, "{what}: {full} full-scan steps, {sort} sorts");
        }
        let (full, _) = scans(&conn, "SELECT json FROM event_log WHERE substr(target, 1, 5) = 'pref:'", &[]);
        assert!(full >= 15_000, "the old prefix query did scan the log ({full}), so the counter is meaningful");
        let stored: i64 = conn.query_row("SELECT count(*) FROM set_latest", [], |r| r.get(0)).unwrap();
        assert_eq!(stored, 700, "one row per key, however long the log");
        assert_eq!(present_prefix(&conn, PREF_PREFIX, str::to_string).unwrap().len(), 400);
    }

    #[test]
    fn plans_use_the_new_indexes() {
        let conn = mem();
        let plan = |sql: &str, args: &[&dyn rusqlite::ToSql]| -> String {
            let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            stmt.query_map(args, |r| r.get::<_, String>(3)).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap().join(" | ")
        };
        assert!(plan(LAST_STAMP_SQL, &[&0i64]).contains("event_log_stamp"));
        assert!(plan(OWN_AHEAD_SQL, &[&0i64, &"d"]).contains("event_log_stamp"));
        assert!(plan(PREFIX_SQL, &[&"pref:", &"pref;"]).contains("event_log_target"));
        assert!(plan(HAS_UNDER_SQL, &[&"pref:", &"pref;"]).contains("event_log_target"));
        assert!(plan(BASIS_SQL, &[]).contains("event_log_basis"));
        assert!(plan(LATEST_SQL, &[&"pref:", &"pref;"]).contains("SEARCH"));
    }
}
