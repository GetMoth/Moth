//! Where the person is in first run, so a closed window resumes on the same screen and a library
//! that filled up mid-run still counts as first run. One row per profile in `first_run_state`;
//! see src-tauri/README.md "First run".

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

pub const MAX_STEP: u8 = moth_core::first_run::Step::MAX_ORDINAL;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub step: u8,
    pub hours_set: bool,
    pub started_at: String,
    pub finished_at: Option<String>,
}

/// What the page needs to resume: the `FirstRunStep` ordinal (hello 0 ... starts-tonight 7, profile 8, sync 9, phone games 10, steam library 11), the
/// whether the evenings default has been written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FirstRunResume {
    pub step: u8,
    pub hours_set: bool,
    pub finished: bool,
}

impl From<Option<&Row>> for FirstRunResume {
    fn from(row: Option<&Row>) -> Self {
        row.map_or(FirstRunResume { step: 0, hours_set: false, finished: false }, |r| FirstRunResume {
            step: r.step,
            hours_set: r.hours_set,
            finished: r.finished_at.is_some(),
        })
    }
}

pub fn load(conn: &Connection, uuid: &str) -> Result<Option<Row>> {
    Ok(conn
        .query_row("SELECT step, hours_set, started_at, finished_at FROM first_run_state WHERE uuid = ?1", params![uuid], |r| {
            Ok(Row { step: r.get::<_, i64>(0)?.clamp(0, i64::from(MAX_STEP)) as u8, hours_set: r.get::<_, i64>(1)? != 0, started_at: r.get(2)?, finished_at: r.get(3)? })
        })
        .optional()?)
}

pub fn save(conn: &Connection, uuid: &str, row: &Row) -> Result<()> {
    conn.execute(
        "INSERT INTO first_run_state (uuid, step, hours_set, started_at, finished_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(uuid) DO UPDATE SET step = excluded.step, hours_set = excluded.hours_set, started_at = excluded.started_at, finished_at = excluded.finished_at",
        params![uuid, i64::from(row.step), row.hours_set, row.started_at, row.finished_at],
    )?;
    Ok(())
}

pub fn delete(conn: &Connection, uuid: &str) -> Result<()> {
    conn.execute("DELETE FROM first_run_state WHERE uuid = ?1", params![uuid])?;
    Ok(())
}

/// Puts the row back to what an undo snapshot holds (or removes it).
pub fn restore(conn: &Connection, uuid: &str, before: &Option<Row>) -> Result<()> {
    match before {
        Some(row) => save(conn, uuid, row),
        None => delete(conn, uuid),
    }
}

pub fn validate(step: u8) -> Result<(), String> {
    if step > MAX_STEP {
        return Err(format!("step {step} is outside 0..={MAX_STEP}"));
    }
    if moth_core::first_run::Step::from_ordinal(step).is_none() {
        return Err(format!("step {step} is not a screen on this device"));
    }
    Ok(())
}

/// Records the screen the person is on. A first call starts the run; `hours_set` only ever turns on.
pub fn set_step(conn: &Connection, uuid: &str, step: u8, now: &str) -> Result<Row> {
    let mut row = load(conn, uuid)?.unwrap_or(Row { step: 0, hours_set: false, started_at: now.to_string(), finished_at: None });
    row.step = step;
    save(conn, uuid, &row)?;
    conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", params![shown_key(uuid), row.started_at])?;
    Ok(row)
}

/// Replay setup: first run starts again from Hello, and the person's weekly hours are not reset.
pub fn start_replay(conn: &Connection, uuid: &str, now: &str) -> Result<()> {
    save(conn, uuid, &Row { step: 0, hours_set: true, started_at: now.to_string(), finished_at: None })
}

pub fn mark_finished(conn: &Connection, uuid: &str, now: &str) -> Result<()> {
    let mut row = load(conn, uuid)?.unwrap_or(Row { step: moth_core::first_run::Step::StartsTonight.ordinal(), hours_set: true, started_at: now.to_string(), finished_at: None });
    row.finished_at = Some(now.to_string());
    save(conn, uuid, &row)
}

fn shown_key(uuid: &str) -> String {
    format!("first_run_shown:{uuid}")
}

/// Whether this version of the app has shown a screen of the run that started at `started_at` on this device.
pub fn shown_here(conn: &Connection, uuid: &str, started_at: &str) -> Result<bool> {
    let held: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [shown_key(uuid)], |r| r.get(0)).optional()?;
    Ok(held.as_deref() == Some(started_at))
}

/// A run is open when a row exists and is not finished.
pub fn is_open(row: Option<&Row>) -> bool {
    row.is_some_and(|r| r.finished_at.is_none())
}

/// The weekly hours and week start a run's baseline holds, with the sets that held them (`set_events::pref_holder`), kept
/// so Undo of Finish after a restart mid-run still goes back to the values from before the run. Tied to the run by
/// `started_at`. See src-tauri/README.md "Undo of Finish leaves another device's hours alone".
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedBaseline {
    pub started_at: String,
    pub hours_per_week: f64,
    pub week_start: String,
    pub holders: [Option<crate::set_events::PrefStamp>; 2],
}

fn baseline_key(uuid: &str) -> String {
    format!("first_run_baseline:{uuid}")
}

/// Keeps the baseline of the run under way unless one is already kept for it.
pub fn keep_baseline(conn: &Connection, uuid: &str, baseline: &SavedBaseline) -> Result<()> {
    if load_baseline(conn, uuid, &baseline.started_at)?.is_none() {
        conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", params![baseline_key(uuid), serde_json::to_string(baseline)?])?;
    }
    Ok(())
}

/// The kept baseline, when it belongs to the run that started at `started_at`.
pub fn load_baseline(conn: &Connection, uuid: &str, started_at: &str) -> Result<Option<SavedBaseline>> {
    let text: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [baseline_key(uuid)], |r| r.get(0)).optional()?;
    Ok(text.and_then(|t| serde_json::from_str::<SavedBaseline>(&t).ok()).filter(|b| b.started_at == started_at))
}

pub fn forget_baseline(conn: &Connection, uuid: &str) -> Result<()> {
    conn.execute("DELETE FROM install WHERE key = ?1", [baseline_key(uuid)])?;
    Ok(())
}
