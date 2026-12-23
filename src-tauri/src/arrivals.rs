//! "Bought now, or had before?" for bundles a sync brought in. The rule is
//! `moth_core::year_view::pending_batches`; this keeps the answers in `acquisition_decisions`.
//! See src-tauri/README.md "Arrivals".

use crate::ipc::IpcResult;
use std::collections::{BTreeMap, HashMap};

use anyhow::{bail, Result};
use moth_core::arrivals::{self, ArrivalVerdict, ArrivalsView};
use moth_core::year_view::{self, Batch, Decision};
use rusqlite::{Connection, OptionalExtension};
use tauri::State;

use crate::commands::AppState;
use crate::wiping::Wiping;

pub fn load_decisions(conn: &Connection) -> Result<HashMap<String, Decision>> {
    let mut stmt = conn.prepare("SELECT appid, verdict FROM acquisition_decisions")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = HashMap::new();
    for row in rows {
        let (appid, verdict) = row?;
        out.insert(appid, if verdict == "before" { Decision::Before } else { Decision::Bought });
    }
    Ok(out)
}

/// Batches from every shown account, the same one batch when two accounts of a store saw the same day.
pub fn pending(conn: &Connection) -> Result<Vec<Batch>> {
    let decisions = load_decisions(conn)?;
    let mut merged: BTreeMap<String, Batch> = BTreeMap::new();
    for account in crate::repo::current_shown_buckets(conn)? {
        for batch in year_view::pending_batches(&crate::repo::load_snapshots(conn, &account)?, &decisions) {
            let slot = merged.entry(arrivals::batch_id(&batch)).or_insert_with(|| Batch { appids: vec![], ..batch.clone() });
            slot.appids.extend(batch.appids);
        }
    }
    Ok(merged
        .into_values()
        .map(|mut b| {
            b.appids.sort();
            b.appids.dedup();
            b
        })
        .collect())
}

pub fn build_view(conn: &Connection) -> Result<ArrivalsView> {
    Ok(arrivals::view(crate::repo::language(conn), &pending(conn)?))
}

/// Records `verdict` for the undecided games of the open batch `id` and returns the toast. Only
/// games Moth itself still asks about can be written.
pub fn answer(conn: &Connection, id: &str, verdict: ArrivalVerdict) -> Result<String> {
    crate::db::write(conn, |tx| {
        let Some(batch) = pending(tx)?.into_iter().find(|b| arrivals::batch_id(b) == id) else {
            bail!("That question is already answered.");
        };
        let text = match verdict {
            ArrivalVerdict::Bought => "bought",
            ArrivalVerdict::Before => "before",
        };
        for appid in &batch.appids {
            let decided: Option<String> = tx.query_row("SELECT verdict FROM acquisition_decisions WHERE appid = ?1", [appid], |r| r.get(0)).optional()?;
            if decided.is_none() {
                crate::set_events::put(tx, "", "acquisition_decisions", &[appid], Some(serde_json::Value::from(text)))?;
                if verdict == ArrivalVerdict::Bought {
                    count_as_unplayed(tx, appid)?;
                }
            }
        }
        Ok(arrivals::answered_toast(crate::repo::language(tx), verdict, batch.appids.len()))
    })
}

/// A game bought now has no play behind it: in each bucket its first listing, when it carries no hours and no minutes, becomes a measured zero, so its first untracked play is offered.
/// Later listings, a bucket that already measured the game, a listing with minutes, a game with recorded play (kept or removed), and GOG and Epic (a first play after 0 is ignored there) stay as they are.
fn count_as_unplayed(tx: &Connection, appid: &str) -> Result<()> {
    if moth_core::stores::zero_means_unasked(appid) {
        return Ok(());
    }
    tx.execute(
        "UPDATE library_snapshot_games SET measured = 1 WHERE appid = ?1 AND measured = 0 AND minutes = 0
         AND at = (SELECT MIN(f.at) FROM library_snapshot_games f WHERE f.store_account = library_snapshot_games.store_account AND f.appid = ?1)
         AND NOT EXISTS (SELECT 1 FROM sessions WHERE appid = ?1) AND NOT EXISTS (SELECT 1 FROM removed_play WHERE appid = ?1)
         AND NOT EXISTS (SELECT 1 FROM library_snapshot_games m WHERE m.store_account = library_snapshot_games.store_account AND m.appid = ?1 AND m.measured = 1)",
        [appid],
    )?;
    Ok(())
}

#[tauri::command(async)]
pub fn get_arrivals(state: State<AppState>) -> IpcResult<ArrivalsView> {
    Ok(build_view(&*state.open_read()?).map_err(|e| e.to_string())?)
}

#[tauri::command]
pub async fn answer_arrivals(app: tauri::AppHandle, id: String, verdict: ArrivalVerdict) -> IpcResult<String> {
    crate::writer::run(&app, "answer_arrivals", move |app| answer_arrivals_now(tauri::Manager::state(app), tauri::Manager::state(app), id, verdict)).await
}

pub fn answer_arrivals_now(state: State<AppState>, wiping: State<Wiping>, id: String, verdict: ArrivalVerdict) -> Result<String, String> {
    wiping.check()?;
    let conn = state.open()?;
    answer(&conn, &id, verdict).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::domain::Snapshot;

    fn scratch() -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("moth-arrivals-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        let uuid = crate::repo::current_user(&conn).unwrap();
        conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', 'acct')", [uuid]).unwrap();
        (dir, conn)
    }

    fn snapshot(conn: &Connection, at: &str, ids: &[&str]) {
        conn.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('acct', ?1, 0)", [at]).unwrap();
        for id in ids {
            conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('acct', ?1, ?2, 0)", [at, id]).unwrap();
        }
    }

    #[test]
    fn a_bundle_is_asked_once_and_the_answer_sticks() {
        let (dir, conn) = scratch();
        snapshot(&conn, "2026-08-01", &["1"]);
        snapshot(&conn, "2026-08-09", &["1", "2", "3", "4"]);
        let view = build_view(&conn).unwrap();
        assert_eq!(view.prompts.len(), 1);
        assert_eq!(view.prompts[0].title, "3 games arrived from Steam");

        assert!(answer(&conn, "Steam|2026-01-01", ArrivalVerdict::Before).is_err(), "not an open question");
        assert_eq!(answer(&conn, &view.prompts[0].id, ArrivalVerdict::Before).unwrap(), "Counted 3 games as owned before.");
        assert!(build_view(&conn).unwrap().prompts.is_empty());
        assert!(answer(&conn, &view.prompts[0].id, ArrivalVerdict::Bought).is_err());
        assert_eq!(load_decisions(&conn).unwrap()["2"], Decision::Before);

        snapshot(&conn, "2026-08-10", &["1", "2", "3", "4", "5"]);
        assert!(build_view(&conn).unwrap().prompts.is_empty(), "a later sync keeps the answer");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bought_now_makes_an_unmeasured_zero_listing_a_measured_zero_but_not_one_with_minutes() {
        let (dir, conn) = scratch();
        snapshot(&conn, "2026-08-01", &["1"]);
        snapshot(&conn, "2026-08-09", &["1", "2", "3", "4"]);
        conn.execute("UPDATE library_snapshot_games SET measured = 0 WHERE at = '2026-08-09'", []).unwrap();
        conn.execute("UPDATE library_snapshot_games SET minutes = 50 WHERE appid = '3'", []).unwrap();
        let id = build_view(&conn).unwrap().prompts[0].id.clone();
        answer(&conn, &id, ArrivalVerdict::Bought).unwrap();
        let flags: Vec<(String, bool)> = conn.prepare("SELECT appid, measured FROM library_snapshot_games WHERE at = '2026-08-09' ORDER BY appid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(flags, vec![("1".to_string(), false), ("2".to_string(), true), ("3".to_string(), false), ("4".to_string(), true)]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bought_now_leaves_a_game_with_recorded_play_unmeasured() {
        let (dir, conn) = scratch();
        snapshot(&conn, "2026-08-01", &["1"]);
        snapshot(&conn, "2026-08-09", &["1", "2", "3", "4"]);
        conn.execute("UPDATE library_snapshot_games SET measured = 0 WHERE at > '2026-08-01'", []).unwrap();
        let session = crate::repo::SessionRow { id: 0, appid: "2".into(), start: "2026-08-09T19:00:00+00:00".into(), end: Some("2026-08-09T20:00:00+00:00".into()), minutes: Some(60.0), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        crate::repo::insert_sessions(&conn, &[session]).unwrap();
        conn.execute("INSERT INTO removed_play (appid, start, end, minutes) VALUES ('3', '2026-08-09T19:00:00+00:00', '2026-08-09T20:00:00+00:00', 60)", []).unwrap();
        let id = build_view(&conn).unwrap().prompts[0].id.clone();
        answer(&conn, &id, ArrivalVerdict::Bought).unwrap();
        let marked: Vec<String> = conn.prepare("SELECT appid FROM library_snapshot_games WHERE measured = 1 AND at > '2026-08-01' ORDER BY appid").unwrap().query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(marked, ["4"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bought_now_marks_only_the_first_listing_of_a_game() {
        let (dir, conn) = scratch();
        snapshot(&conn, "2026-08-01", &["1"]);
        snapshot(&conn, "2026-08-09", &["1", "2", "3", "4"]);
        snapshot(&conn, "2026-08-12", &["1", "2", "3", "4"]);
        conn.execute("UPDATE library_snapshot_games SET measured = 0 WHERE at > '2026-08-01'", []).unwrap();
        let id = build_view(&conn).unwrap().prompts[0].id.clone();
        answer(&conn, &id, ArrivalVerdict::Bought).unwrap();
        let marked: Vec<(String, String)> = conn.prepare("SELECT at, appid FROM library_snapshot_games WHERE measured = 1 AND at > '2026-08-01' ORDER BY at, appid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(marked, [("2026-08-09", "2"), ("2026-08-09", "3"), ("2026-08-09", "4")].map(|(a, b)| (a.to_string(), b.to_string())));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_answer_waits_for_a_concurrent_writer_instead_of_failing_on_a_stale_snapshot() {
        let (dir, conn) = scratch();
        snapshot(&conn, "2026-08-01", &["1"]);
        snapshot(&conn, "2026-08-09", &["1", "2", "3", "4"]);
        let id = build_view(&conn).unwrap().prompts[0].id.clone();
        let path = dir.join("moth.sqlite3");
        let writer = std::thread::spawn(move || {
            let other = crate::db::open(&path).unwrap();
            other.execute_batch("BEGIN IMMEDIATE").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(500));
            other.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('acct', '2026-08-10', 0)", []).unwrap();
            other.execute_batch("COMMIT").unwrap();
        });
        std::thread::sleep(std::time::Duration::from_millis(150));
        let result = answer(&conn, &id, ArrivalVerdict::Bought);
        writer.join().unwrap();
        assert!(result.is_ok(), "{result:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_verdict_reaches_the_acquisitions_the_year_view_reads() {
        let (dir, conn) = scratch();
        snapshot(&conn, "2026-08-01", &["1"]);
        snapshot(&conn, "2026-08-09", &["1", "2", "3", "4"]);
        let id = build_view(&conn).unwrap().prompts[0].id.clone();
        answer(&conn, &id, ArrivalVerdict::Before).unwrap();
        let snaps: Vec<Snapshot> = crate::repo::load_snapshots(&conn, "acct").unwrap();
        let out = year_view::acquisitions(&snaps, &load_decisions(&conn).unwrap());
        assert!(out.values().all(|a| *a == moth_core::year_view::Acquired::AlreadyHad));
        std::fs::remove_dir_all(&dir).ok();
    }
}
