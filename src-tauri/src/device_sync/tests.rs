use std::path::{Path, PathBuf};

use anyhow::Result;
use moth_core::events::chunk::{chunk_name, open, seal, SyncKey, NONCE_LEN};
use moth_core::events::DeviceId;
use moth_core::i18n::Lang;
use moth_core::sync_compat::{self, SyncLevel};
use moth_core::sync_failure::{SyncReason, SyncStep, SyncVia};
use rusqlite::Connection;
use uuid::Uuid;

use crate::repo::{self, NewSession, KIND_MANUAL};
use crate::{session_events, set_events};
use super::*;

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
        crate::choice::rules::remember(&a, moth_core::choices::ChoiceKind::PlacedVsRecorded, moth_core::choices::ANY, crate::choice::placed::REDUCE).unwrap();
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
fn a_refused_chunk_next_to_an_overlapping_unreadable_chunk_reports_only_the_unreadable_file() {
    let (a, b, dir) = (mem(), mem(), folder("refused-and-unread"));
    manual(&a, "730", "2026-10-01T20:00:00+02:00");
    sync_folder(&a, &dir, &key(1)).unwrap();
    manual(&a, "440", "2026-10-02T20:00:00+02:00");
    sync_folder(&a, &dir, &key(2)).unwrap();
    let own = session_events::device_id(&a).unwrap();
    let files = chunk_files(&devices_dir(&dir).join(own.as_str()));
    assert_eq!(files.len(), 2);
    // files[0] is the old-key chunk (refused under key(2)); files[1] is the wider new-key chunk, failing to read.
    let read = |p: &PathBuf| if *p == files[1].2 { Err("sharing violation".to_string()) } else { read_capped(p).map_err(|e| e.to_string()) };
    let t0 = 2_000_000_000;
    let mut last_report = Report::default();
    for step in 0..=6 {
        let mut report = Report::default();
        import_chunks_at(&b, &key(2), &own, files.clone(), read, &mut report, t0 + step * 600).unwrap();
        assert!(!report.trouble.iter().any(|t| t.reason == SyncReason::FileDamaged), "no different-sync-code warning while an overlapping file is unreadable");
        last_report = report;
    }
    assert!(last_report.trouble.iter().any(|t| t.reason == SyncReason::FileUnreadable), "the hour-long unreadable file is reported");
    // Same range with two copies (Drive): copy 0 fails download, copy 1 is an old-key refused copy.
    let c = mem();
    let old_bytes = std::fs::read(&files[0].2).unwrap();
    let copies = vec![(files[0].0, files[0].1, 0usize), (files[0].0, files[0].1, 1usize)];
    let read_copy = |i: &usize| if *i == 0 { Err("500".to_string()) } else { Ok(old_bytes.clone()) };
    for step in 0..=6 {
        let mut report = Report::default();
        import_chunks_at(&c, &key(2), &own, copies.clone(), read_copy, &mut report, t0 + step * 600).unwrap();
        assert!(!report.trouble.iter().any(|t| t.reason == SyncReason::FileDamaged));
        last_report = report;
    }
    assert!(last_report.trouble.iter().any(|t| t.reason == SyncReason::FileUnreadable), "refused copy did not reset the unreadable clock");
    // Once all copies read cleanly and still fail to open, FileDamaged is reported and the unreadable state clears.
    let mut report = Report::default();
    import_chunks_at(&c, &key(2), &own, vec![(files[0].0, files[0].1, 1usize)], read_copy, &mut report, t0 + 4_200).unwrap();
    assert!(report.trouble.iter().any(|t| t.reason == SyncReason::FileDamaged));
    assert_eq!(install_number(&c, &unreadable_key(&own, files[0].0, files[0].1)), None);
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
fn identical_sessions_auto_merge_on_sync_with_undo_while_differing_twins_ask() {
    let _ = crate::data_changed::heard_notices();
    let (a, b, dir) = (with_history(&[("730", "2026-09-01T20:00:00+02:00")]), with_history(&[("730", "2026-09-01T20:00:00+02:00")]), folder("prelog-twins"));
    for _ in 0..2 {
        sync_folder(&a, &dir, &key(1)).unwrap();
        sync_folder(&b, &dir, &key(1)).unwrap();
    }
    assert_eq!((sessions(&a), sessions(&b)), (1, 1), "identical twins auto-merged and converged across both devices");
    assert!(crate::session_twins::pending(&a).unwrap().is_empty());
    assert!(crate::session_twins::pending(&b).unwrap().is_empty());
    let notices = crate::data_changed::heard_notices();
    assert!(!notices.is_empty(), "auto-merge emits a user-visible notice");

    // Different games at the same start still wait for a human decision.
    let (mut c, d, dir2) = (with_history(&[("730", "2026-09-02T20:00:00+02:00")]), with_history(&[("440", "2026-09-02T20:00:00+02:00")]), folder("prelog-twins-diff"));
    for _ in 0..2 {
        sync_folder(&c, &dir2, &key(2)).unwrap();
        sync_folder(&d, &dir2, &key(2)).unwrap();
    }
    assert_eq!((sessions(&c), sessions(&d)), (2, 2), "different games are never merged automatically");
    let waiting = crate::session_twins::pending(&c).unwrap();
    assert_eq!(waiting.len(), 1);
    crate::session_twins::resolve(&c, &waiting[0].members, crate::session_twins::TwinChoice::KeepBoth, None).unwrap();
    for _ in 0..2 {
        sync_folder(&c, &dir2, &key(2)).unwrap();
        sync_folder(&d, &dir2, &key(2)).unwrap();
    }
    assert!(crate::session_twins::pending(&d).unwrap().is_empty());

    // Undo of an auto-merge restores the reverted session and does not re-merge on subsequent syncs.
    let mut e = with_history(&[("730", "2026-09-03T20:00:00+02:00")]);
    let mut f = with_history(&[("730", "2026-09-03T20:00:00+02:00")]);
    let dir3 = folder("prelog-twins-undo");
    sync_folder(&e, &dir3, &key(3)).unwrap();
    sync_folder(&f, &dir3, &key(3)).unwrap();
    sync_folder(&e, &dir3, &key(3)).unwrap();
    // Exactly one peer (the deterministic pair.first owner) auto-merged; undo on that peer and sync back.
    let reverted_on_f: Option<String> = f.query_row("SELECT target FROM event_log WHERE kind = 'reverted' LIMIT 1", [], |r| r.get(0)).optional().unwrap();
    let reverted_on_e: Option<String> = e.query_row("SELECT target FROM event_log WHERE kind = 'reverted' LIMIT 1", [], |r| r.get(0)).optional().unwrap();
    if let Some(reverted_id) = reverted_on_f {
        let target = crate::session_events::parse_id(&reverted_id).unwrap();
        crate::undo::apply(&mut f, crate::undo::UndoEntry::MergedTwins { targets: vec![target] }).unwrap();
        assert_eq!(sessions(&f), 2, "undo restores the reverted twin");
    } else if let Some(reverted_id) = reverted_on_e {
        let target = crate::session_events::parse_id(&reverted_id).unwrap();
        crate::undo::apply(&mut e, crate::undo::UndoEntry::MergedTwins { targets: vec![target] }).unwrap();
        assert_eq!(sessions(&e), 2, "undo restores the reverted twin");
    } else {
        panic!("expected one peer to auto-merge the identical twin");
    }
    for _ in 0..2 {
        sync_folder(&f, &dir3, &key(3)).unwrap();
        sync_folder(&e, &dir3, &key(3)).unwrap();
    }
    assert_eq!((sessions(&e), sessions(&f)), (2, 2), "undone pair stays kept across future syncs");
    assert!(crate::session_twins::pending(&e).unwrap().is_empty());
    assert!(crate::session_twins::pending(&f).unwrap().is_empty());
    let _ = &mut c;
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(dir2);
    let _ = std::fs::remove_dir_all(dir3);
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

#[test]
fn phone_background_wanted_tracks_folder_and_lan_peers() {
    let (conn, dir, shared) = (mem(), folder("bg-wanted-data"), folder("bg-wanted-shared"));
    assert!(!background_wanted(&conn, &dir));
    choose_folder(&conn, Some(shared.to_str().unwrap())).unwrap();
    assert!(background_wanted(&conn, &dir));
    choose_folder(&conn, None).unwrap();
    assert!(!background_wanted(&conn, &dir));
    crate::lan_sync::set_peers(&conn, &["127.0.0.1:47210".into()]).unwrap();
    assert!(background_wanted(&conn, &dir));
    crate::lan_sync::set_peers(&conn, &[]).unwrap();
    assert!(!background_wanted(&conn, &dir));
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(shared);
}

#[test]
fn phone_background_pass_syncs_folder_and_lan_peers_and_keeps_going_after_a_failure() {
    let (phone, folder_peer, lan_peer) = (mem(), mem(), mem());
    let (phone_dir, shared) = (folder("bg-pass-phone"), folder("bg-pass-shared"));
    let k = key(41);
    adopt_key(&key_path(&phone_dir), &k.to_code()).unwrap();

    manual(&folder_peer, "steam:413150", "2026-04-01T10:00:00Z");
    sync_folder(&folder_peer, &shared, &k).unwrap();

    manual(&lan_peer, "steam:367520", "2026-04-01T12:00:00Z");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let k_serve = k.clone();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        crate::lan_sync::serve(&lan_peer, &k_serve, stream).unwrap();
        let (stream2, _) = listener.accept().unwrap();
        manual(&lan_peer, "steam:620", "2026-04-01T14:00:00Z");
        crate::lan_sync::serve(&lan_peer, &k_serve, stream2).unwrap();
    });

    choose_folder(&phone, Some(shared.to_str().unwrap())).unwrap();
    crate::lan_sync::set_peers(&phone, &[addr.to_string()]).unwrap();

    let first = phone_pass(&phone, &phone_dir, true);
    assert!(first.changed);
    assert_eq!(sessions(&phone), 2);
    assert!(first.log.iter().any(|l| l.starts_with("INFO|sync|") && l.contains("via=folder")));
    assert!(first.log.iter().any(|l| l.starts_with("INFO|sync|") && l.contains("via=network")));

    std::fs::remove_dir_all(&shared).unwrap();
    let second = phone_pass(&phone, &phone_dir, true);
    server.join().unwrap();
    assert!(second.changed);
    assert_eq!(sessions(&phone), 3);
    assert!(second.log.iter().any(|l| l.starts_with("WARN|sync|") && l.contains("via=folder")));
    assert!(second.log.iter().any(|l| l.starts_with("INFO|sync|") && l.contains("via=network")));
    assert!(crate::sync_problems::load(&phone).failures.iter().any(|f| f.via == SyncVia::Folder && f.reason == SyncReason::FolderMissing));

    let _ = std::fs::remove_dir_all(phone_dir);
}

#[test]
fn phone_background_pass_notes_long_silences_only_when_network_sync_is_on() {
    use moth_core::error_catalog::CatalogKind::LanDeviceUnreachable;

    let root = folder("bg-silence-root");
    let (root, data_dir) = crate::paths::normalise_app_dirs(&root);
    let logs_dir = root.join("logs");
    let phone = mem();
    let k = key(42);
    adopt_key(&key_path(&data_dir), &k.to_code()).unwrap();

    let two_days_ago_ms = (chrono::Utc::now().timestamp() - 48 * 3600).max(1) as u64 * 1000;
    crate::sync_peers::tests::theirs(&phone, "ddesk", 1, two_days_ago_ms);
    crate::sync_peers::note_paired(&phone, "ddesk", "Desk PC").unwrap();

    let _ = phone_pass(&phone, &data_dir, true);
    assert!(
        !crate::problems::recent(&logs_dir).iter().any(|p| p.catalog == Some(LanDeviceUnreachable)),
        "no notice when no LAN peer is saved"
    );

    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = closed.local_addr().unwrap();
    drop(closed);
    crate::lan_sync::set_peers(&phone, &[addr.to_string()]).unwrap();

    let _ = phone_pass(&phone, &data_dir, true);
    assert!(
        crate::problems::recent(&logs_dir)
            .iter()
            .any(|p| p.catalog == Some(LanDeviceUnreachable) && p.detail.as_deref() == Some("Desk PC") && p.fixed_at.is_none()),
        "phone background pass raises Can't reach after 24 h of silence"
    );

    crate::sync_peers::note_reached(&phone, "ddesk", &std::collections::BTreeMap::new());
    let _ = phone_pass(&phone, &data_dir, true);
    assert!(
        crate::problems::recent(&logs_dir)
            .iter()
            .filter(|p| p.catalog == Some(LanDeviceUnreachable))
            .all(|p| p.fixed_at.is_some()),
        "phone background pass clears Can't reach once the peer answers"
    );

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn phone_background_pass_skips_network_sync_when_metered_while_running_folder_sync() {
    let phone_dir = folder("bg-metered-phone");
    let shared = folder("bg-metered-shared");
    let pc = mem();
    let phone = mem();
    let k = key(77);
    adopt_key(&key_path(&phone_dir), &k.to_code()).unwrap();

    manual(&pc, "steam:1145360", "2026-04-01T10:00:00Z");
    sync_folder(&pc, &shared, &k).unwrap();

    // Closed peer would fail/record trouble if LAN sync were attempted.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = closed.local_addr().unwrap();
    drop(closed);
    choose_folder(&phone, Some(shared.to_str().unwrap())).unwrap();
    crate::lan_sync::set_peers(&phone, &[addr.to_string()]).unwrap();

    let out = phone_pass(&phone, &phone_dir, false);
    assert!(out.changed, "folder sync still imports on a metered network");
    assert_eq!(sessions(&phone), 1);
    assert!(out.log.iter().any(|l| l.starts_with("INFO|sync|background pass via=folder")));
    assert!(out.log.iter().any(|l| l == "INFO|sync|background pass skipped via=network reason=metered_network"), "{:?}", out.log);
    assert!(crate::sync_problems::load(&phone).failures.is_empty(), "skipping on metered records no failure");

    let _ = std::fs::remove_dir_all(phone_dir);
    let _ = std::fs::remove_dir_all(shared);
}

#[test]
fn folder_sync_exchanges_honest_held_receipts_and_updates_behind_by() {
    let shared = folder("honest-receipts");
    let pc = mem();
    let deck = mem();
    let k = key(81);
    choose_folder(&pc, Some(shared.to_str().unwrap())).unwrap();
    choose_folder(&deck, Some(shared.to_str().unwrap())).unwrap();

    // Both devices write one event and sync so they know each other.
    manual(&pc, "steam:1145360", "2026-04-01T10:00:00Z");
    manual(&deck, "steam:730", "2026-04-01T11:00:00Z");
    sync_folder(&pc, &shared, &k).unwrap();
    sync_folder(&deck, &shared, &k).unwrap();
    sync_folder(&pc, &shared, &k).unwrap();

    // After catching up, PC sees Deck with Via::Folder and behind_by == 0.
    let now = chrono::Utc::now().timestamp();
    let deck_id = session_events::device_id(&deck).unwrap();
    let r1 = crate::sync_peers::roster(&pc, now).unwrap();
    let peer1 = r1.peers.iter().find(|p| p.id == deck_id.as_str()).unwrap();
    assert_eq!((peer1.via, peer1.behind_by), (moth_core::sync_status::Via::Folder, 0));

    // PC writes two new events and exports; Deck has not synced yet -> behind_by == 2.
    manual(&pc, "steam:1145360", "2026-04-02T10:00:00Z");
    manual(&pc, "steam:1145360", "2026-04-03T10:00:00Z");
    sync_folder(&pc, &shared, &k).unwrap();
    let r2 = crate::sync_peers::roster(&pc, now + 5).unwrap();
    let peer2 = r2.peers.iter().find(|p| p.id == deck_id.as_str()).unwrap();
    assert_eq!(peer2.behind_by, 2);

    // Deck syncs (imports both events and updates its moth-held without writing any chunks of its own).
    sync_folder(&deck, &shared, &k).unwrap();
    // PC syncs and reads Deck's updated moth-held receipt -> behind_by drops back to 0.
    sync_folder(&pc, &shared, &k).unwrap();
    let r3 = crate::sync_peers::roster(&pc, now + 10).unwrap();
    let peer3 = r3.peers.iter().find(|p| p.id == deck_id.as_str()).unwrap();
    assert_eq!((peer3.via, peer3.behind_by), (moth_core::sync_status::Via::Folder, 0));

    let _ = std::fs::remove_dir_all(shared);
}

#[test]
fn rotating_key_clears_old_folder_streams_and_reexports_cleanly_under_the_new_key() {
    let data_dir = folder("rotate-data");
    let shared = folder("rotate-shared");
    let pc = mem();
    let old_peer = mem();
    let new_peer = mem();
    choose_folder(&pc, Some(shared.to_str().unwrap())).unwrap();

    let kp = key_path(&data_dir);
    let old_key = load_or_create_key(&kp).unwrap();
    let gen_before = key_generation();

    manual(&pc, "steam:1145360", "2026-04-01T10:00:00Z");
    sync_folder(&pc, &shared, &old_key).unwrap();
    let pc_id = session_events::device_id(&pc).unwrap();
    let pc_dir = shared_devices_dir(&shared).unwrap().join(pc_id.as_str());
    assert!(!chunk_files(&pc_dir).is_empty());
    assert!(pc_dir.join(moth_core::sync_compat::ABOUT_FILE).is_file());
    assert!(pc_dir.join(moth_core::sync_compat::HELD_FILE).is_file());

    // Rotate key and sweep own old-key folder files.
    let new_key = rotate_key(&kp).unwrap();
    assert_ne!(old_key.fingerprint(), new_key.fingerprint());
    assert!(key_generation() > gen_before);
    clear_own_folder_streams(&pc);
    assert!(chunk_files(&pc_dir).is_empty(), "old-key chunks removed");
    assert!(!pc_dir.join(moth_core::sync_compat::ABOUT_FILE).exists());
    assert!(!pc_dir.join(moth_core::sync_compat::HELD_FILE).exists());

    // Next sync re-exports cleanly under the new key.
    manual(&pc, "steam:1145360", "2026-04-02T10:00:00Z");
    let rep = sync_folder(&pc, &shared, &new_key).unwrap();
    assert!(rep.exported >= 2);

    // Device with the new key imports all events cleanly with zero rejections
    // (proving pc's old-key chunks were removed on rotation).
    let new_rep = sync_folder(&new_peer, &shared, &new_key).unwrap();
    assert_eq!(new_rep.imported, rep.exported);
    assert_eq!(new_rep.rejected, 0);
    assert_eq!(sessions(&new_peer), 2);

    // Old-key device cannot decrypt anything written under the new key.
    let old_rep = sync_folder(&old_peer, &shared, &old_key).unwrap();
    assert_eq!(old_rep.imported, 0);
    assert!(old_rep.rejected > 0);
    assert_eq!(sessions(&old_peer), 0);

    let _ = std::fs::remove_dir_all(data_dir);
    let _ = std::fs::remove_dir_all(shared);
}
