use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use anyhow::Result;
use moth_core::events::compact::{compacted_through, cutoff, droppable_session, droppable_sets, safe_now, WINDOW_MS};
use moth_core::events::{DeviceId, EventId, Fact, Payload, CURRENT_SCHEMA, KNOWN_KINDS};
use rusqlite::{params, Connection, OptionalExtension};

use crate::session_events::{self, parse_id};

const DONE_KEY: &str = "log_compacted_at";
const SKIPPED_KEY: &str = "log_compaction_skipped_at";
const EVERY_MS: u64 = 86_400_000;
const RETRY_AFTER_SKIP_MS: u64 = 3_600_000;
const BATCH: usize = 200;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Compacted {
    pub groups: usize,
    pub removed: usize,
}

fn through_key(device: &DeviceId) -> String {
    format!("log_compacted_through:{}", device.as_str())
}

fn number(conn: &Connection, key: &str) -> Option<u64> {
    let text: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [key], |r| r.get(0)).optional().ok()?;
    text?.parse().ok()
}

/// The highest sequence number of `device`'s own stream that compaction has removed from this log.
pub(crate) fn mark(conn: &Connection, device: &DeviceId) -> u64 {
    number(conn, &through_key(device)).unwrap_or(0)
}

/// Compaction is due when it never ran, ran more than a day ago, or is recorded in the future.
pub(crate) fn due(conn: &Connection, now_ms: u64) -> bool {
    number(conn, DONE_KEY).is_none_or(|at| at > now_ms || now_ms - at > EVERY_MS)
}

fn text_list(conn: &Connection, sql: &str, cutoff_ms: u64) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([cutoff_ms as i64], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The newest event of every stream, and what a held control aims at: neither is ever removed.
fn protected(conn: &Connection) -> Result<BTreeSet<EventId>> {
    let mut out = BTreeSet::new();
    let mut stmt = conn.prepare("SELECT device, max(seq) FROM event_log GROUP BY device")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (device, seq) = row?;
        if let Ok(device) = DeviceId::new(device) {
            out.insert(EventId { device, seq: seq as u64 });
        }
    }
    let mut held = conn.prepare("SELECT json FROM event_held")?;
    for text in held.query_map([], |r| r.get::<_, String>(0))? {
        if let Ok(event) = serde_json::from_str::<moth_core::events::Event>(&text?) {
            if let Payload::Fact(Fact::Reverted { target } | Fact::Restored { target }) = event.payload {
                out.insert(target);
            }
        }
    }
    Ok(out)
}

/// What one batch removes, loaded group by group.
fn batch_drops(conn: &Connection, keys: &[String], sessions: &[String], cutoff_ms: u64, protected: &BTreeSet<EventId>) -> Result<BTreeSet<EventId>> {
    let mut drop = BTreeSet::new();
    for key in keys {
        drop.extend(droppable_sets(&session_events::load_group(conn, key)?, key, cutoff_ms, protected));
    }
    for text in sessions {
        let Ok(target) = parse_id(text) else { continue };
        drop.extend(droppable_session(&session_events::load_group(conn, text)?, &target, cutoff_ms, protected));
    }
    Ok(drop)
}

fn remove_batch(conn: &Connection, drop: &BTreeSet<EventId>, streams: &[DeviceId]) -> Result<()> {
    for id in drop {
        conn.execute("DELETE FROM event_log WHERE device = ?1 AND seq = ?2", params![id.device.as_str(), id.seq as i64])?;
    }
    for stream in streams {
        let through = compacted_through(stream, drop, mark(conn, stream));
        if through > 0 {
            conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", params![through_key(stream), through.to_string()])?;
        }
    }
    Ok(())
}

/// Removes what the log no longer needs from before the window (`events/README.md`, "Compaction"), in batches
/// that each commit alone. Only a sync pass or the tick calls it, never the main or writer thread.
pub fn run_if_due(conn: &Connection, now_ms: u64) -> Result<Compacted> {
    if !due(conn, now_ms) {
        return Ok(Compacted::default());
    }
    if number(conn, SKIPPED_KEY).is_some_and(|at| at <= now_ms && now_ms - at < RETRY_AFTER_SKIP_MS) {
        return Ok(Compacted::default());
    }
    let Some(safe_ms) = safe_now_of(conn, now_ms)? else {
        conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", params![SKIPPED_KEY, now_ms.to_string()])?;
        return Ok(Compacted::default());
    };
    run(conn, now_ms, safe_ms)
}

/// Whether the log holds an event this build cannot read: of a kind it does not know or a newer schema.
fn holds_unreadable(conn: &Connection) -> Result<bool> {
    let kinds = KNOWN_KINDS.iter().map(|k| format!("'{k}'")).collect::<Vec<_>>().join(",");
    let sql = format!("SELECT EXISTS (SELECT 1 FROM event_log WHERE kind NOT IN ({kinds}) OR json_extract(json, '$.schema') > {CURRENT_SCHEMA})");
    Ok(conn.query_row(&sql, [], |r| r.get(0))?)
}

/// The clock the cutoff is measured from, or `None` when this run must be skipped (`events/README.md`, "Compaction").
fn safe_now_of(conn: &Connection, now_ms: u64) -> Result<Option<u64>> {
    if holds_unreadable(conn)? {
        return Ok(None);
    }
    let newest: i64 = conn.query_row("SELECT COALESCE(MAX(wall_ms), 0) FROM event_log", [], |r| r.get(0))?;
    let folder = crate::device_sync::chosen_folder(conn)?;
    let mut heard = vec![];
    for device in crate::sync_peers::peer_ids(conn)? {
        heard.push(crate::sync_peers::heard_from(conn, folder.as_deref(), &device)?.map(|(secs, _)| (secs.max(0) as u64).saturating_mul(1000)));
    }
    Ok(safe_now(now_ms, newest.max(0) as u64, &heard))
}

fn run(conn: &Connection, now_ms: u64, safe_ms: u64) -> Result<Compacted> {
    let started = Instant::now();
    let cutoff_ms = cutoff(safe_ms, WINDOW_MS);
    let keys = text_list(conn, "SELECT target FROM event_log WHERE kind = 'set' AND target IS NOT NULL AND wall_ms < ?1 GROUP BY target HAVING count(*) > 2", cutoff_ms)?;
    let sessions = text_list(
        conn,
        "SELECT DISTINCT c.target FROM event_log c JOIN event_log s ON c.target = s.device || ':' || s.seq
         WHERE c.kind = 'reverted' AND c.wall_ms < ?1 AND s.kind = 'session_recorded' AND s.basis IS NULL",
        cutoff_ms,
    )?;
    let protected = protected(conn)?;
    let mut streams = vec![session_events::device_id(conn)?];
    streams.extend(session_events::existing_prelog_stream(conn)?);
    let mut done = Compacted::default();
    let mut batches: BTreeMap<usize, (Vec<String>, Vec<String>)> = BTreeMap::new();
    for (n, key) in keys.into_iter().enumerate() {
        batches.entry(n / BATCH).or_default().0.push(key);
    }
    for (n, text) in sessions.into_iter().enumerate() {
        batches.entry(n / BATCH).or_default().1.push(text);
    }
    for (keys, sessions) in batches.into_values() {
        let removed = crate::db::write(conn, |conn| -> Result<usize> {
            let drop = batch_drops(conn, &keys, &sessions, cutoff_ms, &protected)?;
            remove_batch(conn, &drop, &streams)?;
            Ok(drop.len())
        })?;
        done.groups += keys.len() + sessions.len();
        done.removed += removed;
    }
    conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", params![DONE_KEY, now_ms.to_string()])?;
    log::info!("log compacted groups={} removed={} ms={}", done.groups, done.removed, started.elapsed().as_millis());
    Ok(done)
}

/// Runs compaction from a sync pass without letting a failure fail the pass.
pub(crate) fn after_pass(conn: &Connection) {
    if let Err(e) = run_if_due(conn, session_events::now_ms()) {
        log::warn!("log compaction failed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use moth_core::events::chunk::SyncKey;
    use uuid::Uuid;

    use super::*;
    use crate::device_sync::{have_up_to, sync_folder};
    use crate::repo::{self, NewSession, KIND_MANUAL};
    use crate::session_events::{device_id, now_ms};

    const DAY: u64 = 86_400_000;

    fn mem() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-compact-{name}-{}-{}", std::process::id(), Uuid::new_v4().simple()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn key() -> SyncKey {
        SyncKey::from_bytes([1; 32])
    }

    fn later() -> u64 {
        now_ms() + 100 * DAY
    }

    fn force(conn: &Connection, at: u64) -> Result<Compacted> {
        run(conn, at, at)
    }

    fn manual(conn: &Connection, appid: &str, start: &str) {
        repo::append_session(conn, &NewSession { appid, start, end: "2026-10-01T21:00:00+02:00", minutes: 60.0, source: Some("manual"), edited: false, kind: KIND_MANUAL, device: Some("PC") }).unwrap();
    }

    fn sessions(conn: &Connection) -> Vec<(String, String)> {
        conn.prepare("SELECT appid, start FROM sessions ORDER BY start, appid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    fn prefs_of(conn: &Connection) -> crate::prefs::Prefs {
        let uuid = repo::current_user(conn).unwrap();
        repo::load_prefs(conn, &uuid).unwrap()
    }

    fn shape(conn: &Connection) -> String {
        let p = prefs_of(conn);
        let sorted = |m: &std::collections::HashMap<String, f64>| m.iter().map(|(k, v)| format!("{k}={v}")).collect::<std::collections::BTreeSet<_>>();
        let completed: std::collections::BTreeSet<String> = p.completed.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!("{:?} {:?} {:?} {:?} {:?}", p.selected, p.hidden, p.shelves, sorted(&p.hour_fixes), completed)
    }

    fn save(conn: &mut Connection, change: impl FnOnce(&mut crate::prefs::Prefs)) {
        let uuid = repo::current_user(conn).unwrap();
        let mut prefs = repo::load_prefs(conn, &uuid).unwrap();
        change(&mut prefs);
        repo::save_prefs(conn, &uuid, &prefs).unwrap();
        crate::set_events::sync_lists(conn).unwrap();
    }

    fn fix(conn: &mut Connection, hours: f64) {
        save(conn, |p| {
            p.hour_fixes.insert("730".into(), hours);
        });
    }

    fn churn(conn: &mut Connection, times: u32) {
        for n in 1..=times {
            fix(conn, n as f64);
        }
    }

    fn latest(conn: &Connection) -> Vec<String> {
        conn.prepare("SELECT key || '|' || wall_ms || '|' || counter || '|' || hlc_device || '|' || device || '|' || seq || '|' || value FROM set_latest ORDER BY key")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn log_size(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM event_log", [], |r| r.get(0)).unwrap()
    }

    fn rounds(conns: &[&Connection], dir: &Path) {
        for _ in 0..3 {
            for conn in conns {
                sync_folder(conn, dir, &key()).unwrap();
            }
        }
    }

    #[test]
    fn one_device_compacting_and_one_not_end_with_the_same_state() {
        let (mut a, mut b, dir) = (mem(), mem(), folder("two"));
        churn(&mut a, 6);
        save(&mut a, |p| p.shelves = vec!["Co-op".into()]);
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        rounds(&[&a, &b], &dir);
        let before = (shape(&b), sessions(&b));
        let size = log_size(&a);
        let done = force(&a, later()).unwrap();
        assert!(done.removed > 0 && log_size(&a) < size && log_size(&a) == size - done.removed as i64);
        assert_eq!((shape(&a), sessions(&a)), before);
        fix(&mut a, 70.0);
        save(&mut b, |p| p.shelves = vec!["Co-op".into(), "Solo".into()]);
        manual(&b, "440", "2026-10-02T20:00:00+02:00");
        rounds(&[&a, &b], &dir);
        assert_eq!(shape(&a), shape(&b));
        assert_eq!(sessions(&a), sessions(&b));
        assert_eq!(sessions(&a).len(), 2);
        assert_eq!(prefs_of(&a).hour_fixes.get("730"), Some(&70.0));
        assert_eq!(latest(&a), latest(&b));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_cached_latest_values_stay_what_a_rebuild_gives() {
        let mut a = mem();
        churn(&mut a, 8);
        fix(&mut a, 1.0);
        save(&mut a, |p| {
            p.hour_fixes.remove("730");
        });
        let before = latest(&a);
        assert!(force(&a, later()).unwrap().removed > 0);
        assert_eq!(latest(&a), before);
        crate::session_events::rebuild_set_latest(&a).unwrap();
        assert_eq!(latest(&a), before);
    }

    #[test]
    fn a_device_that_was_away_for_a_long_time_converges_and_its_old_edit_does_not_win() {
        let (mut a, mut b, dir) = (mem(), mem(), folder("away"));
        churn(&mut a, 3);
        rounds(&[&a, &b], &dir);
        fix(&mut b, 500.0);
        churn(&mut a, 6);
        fix(&mut a, 77.0);
        sync_folder(&a, &dir, &key()).unwrap();
        force(&a, later()).unwrap();
        rounds(&[&b, &a], &dir);
        assert_eq!(shape(&a), shape(&b));
        assert_eq!(latest(&a), latest(&b));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_device_joining_after_compaction_loses_its_seed_to_the_kept_newest_value() {
        let (mut a, c, dir) = (mem(), mem(), folder("join"));
        for n in 1..=6 {
            save(&mut a, |p| p.hours_per_week = 10.0 + n as f64);
        }
        sync_folder(&a, &dir, &key()).unwrap();
        assert!(force(&a, later()).unwrap().removed > 0);
        rounds(&[&c, &a], &dir);
        assert_eq!(prefs_of(&c).hours_per_week, 16.0);
        assert_eq!(prefs_of(&a).hours_per_week, 16.0);
        assert_eq!(latest(&a), latest(&c));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn undo_still_works_after_compaction() {
        let mut a = mem();
        churn(&mut a, 6);
        let before = prefs_of(&a);
        fix(&mut a, 42.0);
        let after = prefs_of(&a);
        assert!(force(&a, later()).unwrap().removed > 0);
        let uuid = repo::current_user(&a).unwrap();
        let undone = crate::set_events::revert_prefs(&a, &uuid, &before, &after).unwrap();
        assert_eq!((undone.flipped, undone.blocked), (1, 0));
        assert_eq!(prefs_of(&a).hour_fixes.get("730"), Some(&6.0));

        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        let rows = repo::sessions_of_games(&a, &["730".to_string()]).unwrap();
        let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
        repo::restore_sessions_by_id(&a, &ids, &[]).unwrap();
        assert!(sessions(&a).is_empty());
        let removed = force(&a, later() + 2 * DAY).unwrap();
        assert!(removed.removed > 0, "the removed session left the log");
        repo::restore_sessions_by_id(&a, &[], &rows).unwrap();
        assert_eq!(sessions(&a).len(), 1);
    }

    #[test]
    fn sequence_numbers_and_what_a_sync_has_are_unchanged_by_compaction() {
        let (mut a, dir) = (mem(), folder("seq"));
        churn(&mut a, 6);
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_folder(&a, &dir, &key()).unwrap();
        let own = device_id(&a).unwrap();
        let heads = crate::report_gather::event_log_heads(&a);
        let have = have_up_to(&a, &own).unwrap();
        assert!(force(&a, later()).unwrap().removed > 0);
        assert_eq!(crate::report_gather::event_log_heads(&a), heads);
        assert_eq!(have_up_to(&a, &own).unwrap(), have);
        let next = crate::session_events::emit(&a, moth_core::events::Fact::Set { key: "pref:t:z".into(), value: serde_json::json!(1) }, Some("manual")).unwrap();
        assert_eq!(next.id.seq, have + 1);
        assert!(mark(&a, &own) > 0 && mark(&a, &own) < have);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_recheck_of_an_own_chunk_does_not_mistake_a_compacted_hole_for_another_install() {
        let (mut a, dir) = (mem(), folder("recheck"));
        churn(&mut a, 6);
        sync_folder(&a, &dir, &key()).unwrap();
        let own = device_id(&a).unwrap();
        assert!(force(&a, later()).unwrap().removed > 0);
        a.execute("DELETE FROM install WHERE key = 'own_verified'", []).unwrap();
        a.execute("DELETE FROM install WHERE key LIKE 'own_checked%'", []).unwrap();
        sync_folder(&a, &dir, &key()).unwrap();
        assert_eq!(device_id(&a).unwrap(), own);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn it_runs_once_a_day_and_again_when_its_record_is_in_the_future() {
        let mut a = mem();
        churn(&mut a, 6);
        let now = later();
        assert!(due(&a, now));
        run_if_due(&a, now).unwrap();
        assert!(!due(&a, now + DAY / 2));
        assert_eq!(run_if_due(&a, now + DAY / 2).unwrap(), Compacted::default());
        assert!(due(&a, now + DAY + 1));
        assert!(due(&a, now - 1));
    }

    #[test]
    fn a_peer_returning_after_the_window_with_two_reverts_still_converges() {
        let (mut a, mut b, dir) = (mem(), mem(), folder("returning"));
        for n in 1..=3 {
            fix(&mut a, n as f64);
        }
        rounds(&[&a, &b], &dir);
        let s3 = prefs_of(&b);
        fix(&mut b, 4.0);
        let s4 = prefs_of(&b);
        fix(&mut b, 5.0);
        let s5 = prefs_of(&b);
        rounds(&[&b, &a], &dir);
        assert_eq!(run_if_due(&a, later()).unwrap(), Compacted::default());
        let uuid = repo::current_user(&b).unwrap();
        crate::set_events::revert_prefs(&b, &uuid, &s4, &s5).unwrap();
        crate::set_events::revert_prefs(&b, &uuid, &s3, &s4).unwrap();
        rounds(&[&b, &a], &dir);
        assert_eq!(shape(&a), shape(&b));
        assert_eq!(latest(&a), latest(&b));
        assert_eq!(prefs_of(&a).hour_fixes.get("730"), Some(&3.0));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_clock_far_ahead_compacts_nothing_newer_than_the_newest_event_minus_the_window() {
        let mut a = mem();
        churn(&mut a, 8);
        let size = log_size(&a);
        assert_eq!(run_if_due(&a, later()).unwrap(), Compacted::default());
        assert_eq!(log_size(&a), size);
    }

    #[test]
    fn a_paired_device_never_heard_from_skips_the_run_and_it_is_tried_again() {
        let mut a = mem();
        churn(&mut a, 8);
        crate::sync_peers::tests::theirs(&a, "dphone", 1, 0);
        let size = log_size(&a);
        let now = later();
        assert_eq!(safe_now_of(&a, now).unwrap(), None);
        assert_eq!(run_if_due(&a, now).unwrap(), Compacted::default());
        assert_eq!(log_size(&a), size);
        assert!(due(&a, now), "a skipped run is not recorded as done");
    }

    #[test]
    fn a_skipped_run_is_not_retried_for_an_hour_and_then_is() {
        let mut a = mem();
        churn(&mut a, 8);
        crate::sync_peers::tests::theirs(&a, "dphone", 1, 0);
        let now = later();
        run_if_due(&a, now).unwrap();
        assert_eq!(number(&a, SKIPPED_KEY), Some(now));
        a.execute("UPDATE install SET value = ?1 WHERE key = ?2", params![(now - 1).to_string(), SKIPPED_KEY]).unwrap();
        run_if_due(&a, now + RETRY_AFTER_SKIP_MS - 2).unwrap();
        assert_eq!(number(&a, SKIPPED_KEY), Some(now - 1), "inside the hour the safe-clock check is not run again");
        run_if_due(&a, now + RETRY_AFTER_SKIP_MS).unwrap();
        assert_eq!(number(&a, SKIPPED_KEY), Some(now + RETRY_AFTER_SKIP_MS), "after the hour it is tried and skipped again");
    }

    #[test]
    fn an_event_of_an_unknown_kind_or_a_newer_schema_skips_the_run() {
        let mut a = mem();
        churn(&mut a, 8);
        assert!(!holds_unreadable(&a).unwrap());
        a.execute("INSERT INTO event_log (device, seq, wall_ms, counter, kind, json) VALUES ('dfuture', 1, 5, 0, 'hologram', '{\"schema\":1}')", []).unwrap();
        assert!(holds_unreadable(&a).unwrap());
        assert_eq!(safe_now_of(&a, later()).unwrap(), None);
        a.execute("DELETE FROM event_log WHERE device = 'dfuture'", []).unwrap();
        a.execute("INSERT INTO event_log (device, seq, wall_ms, counter, kind, json) VALUES ('dfuture', 2, 5, 0, 'set', ?1)", [format!("{{\"schema\":{}}}", CURRENT_SCHEMA + 1)]).unwrap();
        assert!(holds_unreadable(&a).unwrap());
        assert_eq!(run_if_due(&a, later()).unwrap(), Compacted::default());
    }
}
