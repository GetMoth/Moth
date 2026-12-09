//! Game lengths shared between paired devices: the frame `lan_dates` carries next to its dates and kinds
//! (src-tauri/README.md "Game lengths between devices").

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::repo::TimeSource;

const MAX_ENTRIES: usize = 20_000;
const MAX_HOURS: f64 = 100_000.0;

/// The lengths of this device's own store games. Lengths of games it only knows from another device are not sent on.
pub(crate) fn bytes(conn: &Connection) -> Vec<u8> {
    let rows = (|| -> Result<Vec<Value>> {
        let mut stmt = conn.prepare(
            "SELECT appid, main_hours, main_extra_hours, completionist_hours, needs_review, source FROM hltb_times WHERE main_hours > 0 AND appid IN (SELECT appid FROM owned_games) LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([MAX_ENTRIES as i64], |r| {
                Ok(json!([r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, Option<f64>>(2)?, r.get::<_, Option<f64>>(3)?, r.get::<_, bool>(4)?, r.get::<_, Option<String>>(5)?]))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })();
    serde_json::to_vec(&rows.unwrap_or_default()).unwrap_or_else(|_| b"[]".to_vec())
}

struct Length {
    appid: String,
    hours: [Option<f64>; 3],
    needs_review: bool,
    source: TimeSource,
}

fn sane(hours: f64) -> bool {
    hours > 0.0 && hours <= MAX_HOURS
}

fn parse(row: &Value) -> Option<Length> {
    let [appid, main, extra, full, review, source] = <&[Value; 6]>::try_from(row.as_array()?.as_slice()).ok()?;
    let appid = appid.as_str().filter(|a| !a.is_empty() && a.len() <= 80)?;
    let main = main.as_f64().filter(|h| sane(*h))?;
    let optional = |v: &Value| v.as_f64().filter(|h| sane(*h));
    let source = match source {
        Value::Null => TimeSource::Hltb,
        Value::String(s) if s == "igdb" => TimeSource::from_key(Some(s)),
        _ => return None,
    };
    Some(Length { appid: appid.to_string(), hours: [Some(main), optional(extra), optional(full)], needs_review: review.as_bool()?, source })
}

fn rank(source: TimeSource, needs_review: bool) -> (bool, bool) {
    (source == TimeSource::Hltb, !needs_review)
}

/// Whether the incoming length should replace what is held for this game: a gap is always filled; a held length
/// changes only for a game this device owns no store copy of, and only for a better one.
fn wanted(conn: &Connection, new: &Length) -> Result<bool> {
    let (owned, shared): (bool, bool) = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM owned_games WHERE appid = ?1), EXISTS(SELECT 1 FROM shared_games WHERE appid = ?1)",
        [&new.appid],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if !owned && !shared {
        return Ok(false);
    }
    let held = conn
        .query_row("SELECT main_hours, needs_review, source FROM hltb_times WHERE appid = ?1", [&new.appid], |r| {
            Ok((r.get::<_, Option<f64>>(0)?, r.get::<_, bool>(1)?, TimeSource::from_key(r.get::<_, Option<String>>(2)?.as_deref())))
        })
        .optional()?;
    Ok(match held {
        None | Some((None, _, _)) => true,
        Some((_, review, source)) => !owned && rank(new.source, new.needs_review) > rank(source, review),
    })
}

/// Takes the other device's lengths. Returns how many changed.
pub(crate) fn take(conn: &Connection, other: &[u8]) -> Result<usize> {
    let Ok(Value::Array(rows)) = serde_json::from_slice::<Value>(other) else { return Ok(0) };
    let mut changed = 0;
    crate::db::write(conn, |tx| {
        for new in rows.iter().take(MAX_ENTRIES).filter_map(parse) {
            if wanted(tx, &new)? {
                crate::repo::upsert_time(tx, &new.appid, new.hours, new.needs_review, new.source)?;
                changed += 1;
            }
        }
        anyhow::Ok(())
    })?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE shared_games (appid TEXT PRIMARY KEY);
             CREATE TABLE owned_games (appid TEXT);
             CREATE TABLE hltb_times (appid TEXT PRIMARY KEY, main_hours REAL, main_extra_hours REAL, completionist_hours REAL, needs_review INTEGER NOT NULL DEFAULT 0, source TEXT);",
        )
        .unwrap();
        conn
    }

    fn main_of(conn: &Connection, appid: &str) -> Option<f64> {
        conn.query_row("SELECT main_hours FROM hltb_times WHERE appid = ?1", [appid], |r| r.get(0)).optional().unwrap().flatten()
    }

    #[test]
    fn a_phone_takes_the_lengths_of_games_it_knows_and_never_sends_them_on() {
        let pc = db();
        pc.execute_batch(
            "INSERT INTO owned_games VALUES ('a'), ('b'), ('unknown');
             INSERT INTO hltb_times VALUES ('a', 10, 15, 20, 0, NULL), ('b', NULL, NULL, NULL, 1, NULL), ('unknown', 3, NULL, NULL, 0, 'igdb'), ('elsewhere', 4, NULL, NULL, 0, NULL);",
        )
        .unwrap();
        let sent = bytes(&pc);
        assert_eq!(serde_json::from_slice::<Vec<Value>>(&sent).unwrap().len(), 2, "own games with a length only");

        let phone = db();
        phone.execute_batch("INSERT INTO shared_games VALUES ('a'), ('b');").unwrap();
        assert_eq!(take(&phone, &sent).unwrap(), 1);
        assert_eq!(main_of(&phone, "a"), Some(10.0));
        assert_eq!(main_of(&phone, "unknown"), None);
        assert_eq!(take(&phone, &sent).unwrap(), 0);
        assert_eq!(bytes(&phone), b"[]");
    }

    #[test]
    fn gaps_are_filled_and_a_held_length_gives_way_only_to_a_better_one_for_a_game_not_owned_here() {
        let phone = db();
        phone.execute_batch(
            "INSERT INTO shared_games VALUES ('gap'), ('fixed'), ('weaker'), ('same'); INSERT INTO owned_games VALUES ('mine');
             INSERT INTO hltb_times VALUES ('gap', NULL, NULL, NULL, 1, NULL), ('fixed', 8, NULL, NULL, 1, NULL), ('weaker', 8, NULL, NULL, 0, NULL), ('same', 8, NULL, NULL, 0, NULL), ('mine', 8, NULL, NULL, 0, NULL);",
        )
        .unwrap();
        let other = json!([["gap", 5.0, null, null, false, "igdb"], ["fixed", 9.0, null, null, false, null], ["weaker", 2.0, null, null, false, "igdb"], ["mine", 9.0, null, null, false, null], ["same", 9.0, null, null, false, null]]);
        assert_eq!(take(&phone, other.to_string().as_bytes()).unwrap(), 2);
        assert_eq!(["gap", "fixed", "weaker", "mine", "same"].map(|a| main_of(&phone, a)), [Some(5.0), Some(9.0), Some(8.0), Some(8.0), Some(8.0)]);
    }

    #[test]
    fn rows_of_the_wrong_shape_are_left_out() {
        let phone = db();
        phone.execute_batch("INSERT INTO shared_games VALUES ('a');").unwrap();
        for bad in [json!([["a", -1.0, null, null, false, null]]), json!([["a", 1e9, null, null, false, null]]), json!([["a", "10", null, null, false, null]]), json!([["a", 10.0]]), json!([["a", 10.0, null, null, false, "person"]]), json!([["a", 10.0, null, null, false, "newer"]]), json!({"a": 10})] {
            assert_eq!(take(&phone, bad.to_string().as_bytes()).unwrap(), 0, "{bad}");
        }
        assert_eq!(take(&phone, b"not json").unwrap(), 0);
    }
}
