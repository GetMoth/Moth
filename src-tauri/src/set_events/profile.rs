use anyhow::Result;
use moth_core::events::sets::pref_key;
use moth_core::events::Fact;
use rusqlite::Connection;

use crate::session_events::emit;

use super::chosen::chosen_value_holds;
use super::record::{put_many, put_many_unchosen, sync_lists};
use super::recorded::{local_recorded, rows_of, scalar_key};
use super::tables::synced_table;
use super::write::{delete_row, write_row};

/// Records one profile row (`name` or `avatar`) as first run's Profile step (or the Undo of a finished setup) leaves
/// it. What the step puts there is this device's own step value, marked as the step's (`step_mark`): a seed while
/// nothing else holds the row, and an ordinary edit when it changes a value the person saw that this run's step did not
/// put there (another device's, or this device's from before the run). A removal, or an Undo, of the step's own value
/// retracts it and projects the row from what the log then holds, so what held the row before stands. A removal of a
/// value the step did not put there is the person's own removal of what they saw, recorded as an ordinary edit. README
/// "Synced profile".
pub fn record_profile_seed(conn: &Connection, field: &str, undoing: bool) -> Result<()> {
    crate::db::write(conn, |conn| {
        mark_open_run_seeds(conn)?;
        let key = pref_key("profile", &[field.to_string()]);
        let t = synced_table("profile").expect("profile is a synced list");
        let held = rows_of(conn, t)?.remove(&key).filter(|v| !v.is_null());
        let empty = held.as_ref().is_none_or(|v| field == "avatar" && v.as_str() == Some(""));
        let step_values = crate::session_events::own_live_step_values_of(conn, &key)?;
        let latest = crate::session_events::latest_event_of(conn, &key)?;
        let step_holds = latest.as_ref().is_some_and(|id| step_values.contains(id));
        let uuid = crate::repo::current_user(conn)?;
        if undoing || (empty && step_holds) {
            for target in step_values {
                emit(conn, Fact::Reverted { target }, Some("manual"))?;
            }
            if empty || crate::session_events::latest_event_of(conn, &key)?.is_some() {
                project_profile_row(conn, field, &key)?;
            } else {
                put_many_unchosen(conn, &uuid, vec![("profile", vec![field.to_string()], held)])?;
            }
        } else if empty {
            if latest.is_none() {
                project_profile_row(conn, field, &key)?;
            }
        } else if (latest.is_some() && !step_holds) || chosen_value_holds(conn, &key)? {
            if put_many(conn, &uuid, vec![("profile", vec![field.to_string()], held)])? > 0 {
                mark_step_value(conn, &key)?;
            }
        } else if put_many_unchosen(conn, &uuid, vec![("profile", vec![field.to_string()], held)])? > 0 {
            mark_step_value(conn, &key)?;
        }
        sync_lists(conn)?;
        Ok(())
    })
}

/// Marks the set this device just wrote for `key` as a value of the run's Profile step.
fn mark_step_value(conn: &Connection, key: &str) -> Result<()> {
    let own = crate::session_events::device_id(conn)?;
    if let Some(id) = crate::session_events::latest_event_of(conn, key)?.filter(|id| id.device == own) {
        conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![crate::session_events::step_mark(&id), key])?;
    }
    Ok(())
}

/// The `install` key that says the seeds of a build that did not mark them have been settled (`mark_open_run_seeds`).
const STEP_SEEDS_SETTLED: &str = "profile_step_seeds_settled";

/// Once per install, marks the seeds an older build wrote unmarked in the run still open. README "Synced profile".
pub(crate) fn mark_open_run_seeds(conn: &Connection) -> Result<()> {
    let settled: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM install WHERE key = ?1)", [STEP_SEEDS_SETTLED], |r| r.get(0))?;
    if settled {
        return Ok(());
    }
    let uuid = crate::repo::current_user(conn)?;
    if crate::first_run_state::is_open(crate::first_run_state::load(conn, &uuid)?.as_ref()) {
        let own = crate::session_events::device_id(conn)?;
        let [name, avatar] = ["name", "avatar"].map(|field| pref_key("profile", &[field.to_string()]));
        conn.execute(
            "INSERT OR IGNORE INTO install (key, value) SELECT ?1 || e.device || ':' || e.seq, e.target FROM event_log e
             WHERE e.device = ?2 AND e.kind = 'set' AND e.wall_ms = 0 AND e.target IN (?3, ?4)
             AND e.seq > coalesce((SELECT max(f.seq) FROM event_log f WHERE f.device = ?2 AND f.kind = 'set' AND f.target = ?5 AND (f.wall_ms > 0 OR json_extract(f.json, '$.payload.data.value') = 1)), 0)
             AND NOT EXISTS (SELECT 1 FROM event_log c WHERE c.target = e.device || ':' || e.seq AND c.kind IN ('reverted', 'restored'))",
            rusqlite::params![crate::session_events::STEP_MARK_PREFIX, own.as_str(), name, avatar, scalar_key("onboarding_done")],
        )?;
    }
    conn.execute("INSERT OR IGNORE INTO install (key, value) VALUES (?1, '1')", [STEP_SEEDS_SETTLED])?;
    Ok(())
}

/// A new run of first run (Settings' "Run setup again") starts with no step values: what an earlier run left is the
/// person's. Also called when this install takes a new device id, where the old marks name events it no longer owns.
pub fn forget_step_marks(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM install WHERE substr(key, 1, ?2) = ?1", rusqlite::params![crate::session_events::STEP_MARK_PREFIX, crate::session_events::STEP_MARK_PREFIX.len() as i64])?;
    conn.execute("INSERT OR IGNORE INTO install (key, value) VALUES (?1, '1')", [STEP_SEEDS_SETTLED])?;
    Ok(())
}

fn project_profile_row(conn: &Connection, field: &str, key: &str) -> Result<()> {
    let uuid = crate::repo::current_user(conn)?;
    let parts = [field.to_string()];
    match local_recorded(conn)?.get(key).filter(|v| !v.is_null()) {
        Some(v) => {
            write_row(conn, "profile", &uuid, &parts, v)?;
        }
        None => delete_row(conn, "profile", &uuid, &parts)?,
    }
    Ok(())
}

/// The paired device whose set holds the profile row (`name` or `avatar`), when it is not this install's: the row came
/// over by sync. First run's phone Profile step says so beside the field.
pub fn profile_writer(conn: &Connection, field: &str) -> Result<Option<String>> {
    let key = pref_key("profile", &[field.to_string()]);
    let own = crate::sync_peers::own_ids(conn)?;
    Ok(crate::session_events::latest_event_of(conn, &key)?.map(|id| moth_core::events::sessions::owner_of(id.device.as_str()).to_string()).filter(|d| !own.contains(d)))
}
