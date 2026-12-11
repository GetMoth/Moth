use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::{session_events, set_events};
use super::*;
use crate::repo::{self, NewSession, KIND_MANUAL};

const WITHIN_HORIZON_MS: i64 = 4 * 60 * 1000;

fn mem() -> Connection {
    crate::db::open(Path::new(":memory:")).unwrap()
}

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("moth-adv-{name}-{}-{}", std::process::id(), Uuid::new_v4().simple()));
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

fn fix_of(conn: &Connection, appid: &str) -> Option<f64> {
    let uuid = repo::current_user(conn).unwrap();
    repo::load_prefs(conn, &uuid).unwrap().hour_fixes.get(appid).copied()
}

fn set_fix(conn: &mut Connection, appid: &str, hours: f64) {
    let uuid = repo::current_user(conn).unwrap();
    let mut prefs = repo::load_prefs(conn, &uuid).unwrap();
    prefs.hour_fixes.insert(appid.into(), hours);
    repo::save_prefs(conn, &uuid, &prefs).unwrap();
}

fn shift_log(conn: &Connection, ms: i64) {
    conn.execute("UPDATE event_log SET wall_ms = wall_ms + ?1, json = json_set(json, '$.hlc.wall_ms', wall_ms + ?1)", [ms]).unwrap();
}

fn newest_stamp(conn: &Connection) -> (i64, i64) {
    conn.query_row("SELECT wall_ms, counter FROM event_log ORDER BY wall_ms DESC, counter DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

fn chunks_of(dir: &Path, conn: &Connection) -> Vec<(u64, u64, PathBuf)> {
    let id = session_events::device_id(conn).unwrap();
    chunk_files(&devices_dir(dir).join(id.as_str()))
}

fn round(conns: &[&Connection], dir: &Path, k: &SyncKey) {
    for _ in 0..3 {
        for c in conns {
            sync_folder(c, dir, k).unwrap();
        }
    }
}

#[test]
fn three_devices_that_set_the_same_value_at_the_same_instant_all_end_on_one_winner() {
    let (mut a, mut b, mut c, dir) = (mem(), mem(), mem(), folder("tie"));
    let at = session_events::now_ms() as i64 + 60_000;
    for (conn, hours) in [(&mut a, 11.0), (&mut b, 22.0), (&mut c, 33.0)] {
        set_fix(conn, "730", hours);
        set_events::sync_lists(conn).unwrap();
        let key = "pref:prefs_hour_fixes:730";
        let moved = conn.execute("UPDATE event_log SET wall_ms = ?1, counter = 0, json = json_set(json, '$.hlc.wall_ms', ?1, '$.hlc.counter', 0) WHERE seq = (SELECT max(seq) FROM event_log WHERE kind = 'set' AND target = ?2)", rusqlite::params![at, key]).unwrap();
        assert_eq!(moved, 1);
        assert_eq!(conn.execute("UPDATE set_latest SET wall_ms = ?1, counter = 0 WHERE key = ?2", rusqlite::params![at, key]).unwrap(), 1);
    }
    round(&[&a, &b, &c], &dir, &key(1));
    let seen = [fix_of(&a, "730"), fix_of(&b, "730"), fix_of(&c, "730")];
    assert!(seen[0].is_some(), "{seen:?}");
    assert_eq!(seen[0], seen[1], "{seen:?}");
    assert_eq!(seen[1], seen[2], "{seen:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_device_whose_clock_was_corrected_backwards_still_stamps_after_what_it_wrote() {
    let (mut a, b, dir) = (mem(), mem(), folder("rewound"));
    set_fix(&mut a, "730", 10.0);
    set_events::sync_lists(&a).unwrap();
    shift_log(&a, WITHIN_HORIZON_MS);
    sync_folder(&a, &dir, &key(1)).unwrap();
    let before = newest_stamp(&a);
    set_fix(&mut a, "730", 20.0);
    sync_folder(&a, &dir, &key(1)).unwrap();
    assert!(newest_stamp(&a) > before, "a clock put back must not stamp under its own earlier events");
    round(&[&a, &b], &dir, &key(1));
    assert_eq!(fix_of(&b, "730"), Some(20.0), "the later edit wins everywhere, not the one with the bigger clock reading");
    assert_eq!(fix_of(&a, "730"), Some(20.0));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_edit_made_after_receiving_wins_even_when_the_editors_clock_is_behind() {
    let (mut a, mut b, dir) = (mem(), mem(), folder("behind"));
    set_fix(&mut a, "730", 10.0);
    set_events::sync_lists(&a).unwrap();
    shift_log(&a, WITHIN_HORIZON_MS);
    sync_folder(&a, &dir, &key(1)).unwrap();
    sync_folder(&b, &dir, &key(1)).unwrap();
    assert_eq!(fix_of(&b, "730"), Some(10.0));
    set_fix(&mut b, "730", 99.0);
    round(&[&a, &b], &dir, &key(1));
    assert_eq!(fix_of(&a, "730"), Some(99.0), "B's clock is two hours behind A's stamp, but B saw A's value first");
    assert_eq!(fix_of(&b, "730"), Some(99.0));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_edit_made_before_receiving_by_a_device_two_hours_behind_loses_and_everyone_agrees() {
    let (mut a, mut b, dir) = (mem(), mem(), folder("blind"));
    set_fix(&mut b, "730", 99.0);
    set_events::sync_lists(&b).unwrap();
    set_fix(&mut a, "730", 10.0);
    set_events::sync_lists(&a).unwrap();
    shift_log(&a, WITHIN_HORIZON_MS);
    round(&[&a, &b], &dir, &key(1));
    assert_eq!(fix_of(&a, "730"), fix_of(&b, "730"), "concurrent edits resolve the same on both");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_forgotten_device_keeps_writing_and_nothing_is_taken_or_skipped_until_it_is_welcomed_back() {
    let (a, b, dir) = (mem(), mem(), folder("forgotten"));
    manual(&b, "440", "2026-10-02T20:00:00+02:00");
    round(&[&a, &b], &dir, &key(1));
    let b_id = session_events::device_id(&b).unwrap();
    assert_eq!(sessions(&a), 1);
    crate::sync_peers::forget(&a, b_id.as_str()).unwrap();
    manual(&b, "730", "2026-10-03T20:00:00+02:00");
    round(&[&a, &b], &dir, &key(1));
    assert_eq!(sessions(&a), 1, "a forgotten device's new sessions are not taken in");
    assert_eq!(sessions(&b), 2);
    let held_at = have_up_to(&a, &b_id).unwrap();
    crate::sync_peers::forget_none(&a).unwrap();
    round(&[&a, &b], &dir, &key(1));
    assert_eq!(sessions(&a), 2, "welcomed back, the sessions written meanwhile arrive");
    assert!(have_up_to(&a, &b_id).unwrap() > held_at, "the read position did not run past what was refused");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_third_device_joining_late_gets_both_histories_once_and_then_changes_nothing() {
    let (mut a, b, dir) = (mem(), mem(), folder("late_third"));
    manual(&a, "730", "2026-10-01T20:00:00+02:00");
    manual(&b, "440", "2026-10-02T20:00:00+02:00");
    set_fix(&mut a, "730", 12.0);
    round(&[&a, &b], &dir, &key(1));
    let c = mem();
    round(&[&c], &dir, &key(1));
    assert_eq!(sessions(&c), 2);
    assert_eq!(fix_of(&c, "730"), Some(12.0));
    round(&[&a, &b, &c], &dir, &key(1));
    for _ in 0..2 {
        for conn in [&a, &b, &c] {
            assert_eq!(sync_folder(conn, &dir, &key(1)).unwrap().imported, 0);
        }
    }
    manual(&c, "10", "2026-10-04T20:00:00+02:00");
    round(&[&a, &b, &c], &dir, &key(1));
    assert_eq!((sessions(&a), sessions(&b), sessions(&c)), (3, 3, 3));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_device_with_another_key_in_the_same_folder_changes_nothing_and_blocks_nobody() {
    let (a, b, stranger, dir) = (mem(), mem(), mem(), folder("stranger"));
    manual(&stranger, "999", "2026-10-05T20:00:00+02:00");
    manual(&a, "730", "2026-10-01T20:00:00+02:00");
    sync_folder(&stranger, &dir, &key(2)).unwrap();
    round(&[&a, &b], &dir, &key(1));
    assert_eq!((sessions(&a), sessions(&b)), (1, 1), "the stranger's session never lands");
    assert_eq!(sessions(&stranger), 1, "and the stranger gets nothing of ours");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_old_chunk_moved_over_a_newer_name_is_refused_and_the_real_one_still_arrives() {
    let (a, b, dir) = (mem(), mem(), folder("replay"));
    manual(&a, "730", "2026-10-01T20:00:00+02:00");
    sync_folder(&a, &dir, &key(1)).unwrap();
    sync_folder(&b, &dir, &key(1)).unwrap();
    let old = std::fs::read(&chunks_of(&dir, &a)[0].2).unwrap();
    manual(&a, "440", "2026-10-02T20:00:00+02:00");
    sync_folder(&a, &dir, &key(1)).unwrap();
    let files = chunks_of(&dir, &a);
    let newest = files.last().unwrap().2.clone();
    let real = std::fs::read(&newest).unwrap();
    assert_ne!(files.len(), 0);
    std::fs::write(&newest, &old).unwrap();
    let report = sync_folder(&b, &dir, &key(1)).unwrap();
    assert_eq!(sessions(&b), 1, "a replayed chunk adds nothing");
    assert!(report.rejected > 0 || report.imported == 0);
    std::fs::write(&newest, real).unwrap();
    sync_folder(&b, &dir, &key(1)).unwrap();
    assert_eq!(sessions(&b), 2, "put back, the real chunk is taken");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_flipped_byte_in_a_chunk_is_refused_without_a_partial_import() {
    let (a, b, dir) = (mem(), mem(), folder("flip"));
    manual(&a, "730", "2026-10-01T20:00:00+02:00");
    manual(&a, "440", "2026-10-02T20:00:00+02:00");
    sync_folder(&a, &dir, &key(1)).unwrap();
    let path = chunks_of(&dir, &a)[0].2.clone();
    let good = std::fs::read(&path).unwrap();
    for at in [good.len() - 1, good.len() / 2, 30.min(good.len() - 1)] {
        let mut bad = good.clone();
        bad[at] ^= 0x01;
        std::fs::write(&path, bad).unwrap();
        let report = sync_folder(&b, &dir, &key(1)).unwrap();
        assert_eq!((sessions(&b), report.imported), (0, 0), "byte {at}");
    }
    std::fs::write(&path, good).unwrap();
    sync_folder(&b, &dir, &key(1)).unwrap();
    assert_eq!(sessions(&b), 2);
    let _ = std::fs::remove_dir_all(dir);
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn import(conn: &Connection, appid: &str, hours: f64) {
    let uuid = repo::current_user(conn).unwrap();
    crate::imported_hours::upsert(conn, &uuid, &crate::imported_hours::ImportedRow { appid: appid.into(), hours, source: "csv".into(), imported_at: "2026-10-01".into() }).unwrap();
}

#[test]
fn a_hand_added_game_and_its_imported_hours_reach_the_other_device_and_a_removal_follows() {
    let (a, b, dir) = (mem(), mem(), folder("hand-added"));
    repo::insert_local_game(&a, "local:celeste", "Celeste").unwrap();
    import(&a, "local:celeste", 7.5);
    round(&[&a, &b], &dir, &key(1));
    let name: String = b.query_row("SELECT name FROM local_games WHERE appid = 'local:celeste'", [], |r| r.get(0)).unwrap();
    let hours: f64 = b.query_row("SELECT hours FROM imported_hours WHERE appid = 'local:celeste'", [], |r| r.get(0)).unwrap();
    assert_eq!((name.as_str(), hours), ("Celeste", 7.5));
    repo::remove_local_games(&a, &["local:celeste".to_string()]).unwrap();
    let ua = repo::current_user(&a).unwrap();
    crate::imported_hours::restore(&a, &ua, &["local:celeste".to_string()], &[]).unwrap();
    round(&[&a, &b], &dir, &key(1));
    assert_eq!(count(&b, "SELECT (SELECT count(*) FROM local_games) + (SELECT count(*) FROM imported_hours)"), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn emulator_games_stay_on_the_device_that_found_them() {
    let (a, b, dir) = (mem(), mem(), folder("emu-games"));
    repo::insert_local_game(&a, "emu:snes:chrono-trigger", "Chrono Trigger").unwrap();
    repo::insert_local_game(&a, "local:celeste", "Celeste").unwrap();
    round(&[&a, &b], &dir, &key(1));
    assert_eq!(count(&b, "SELECT count(*) FROM local_games WHERE appid LIKE 'emu:%'"), 0);
    assert_eq!(count(&b, "SELECT count(*) FROM local_games WHERE appid = 'local:celeste'"), 1);
    assert_eq!(count(&a, "SELECT count(*) FROM local_games WHERE appid LIKE 'emu:%'"), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_game_added_between_two_passes_survives_the_next_chunk_that_is_applied() {
    let (a, b, dir) = (mem(), mem(), folder("between-passes"));
    repo::insert_local_game(&b, "local:other", "Other").unwrap();
    round(&[&a, &b], &dir, &key(1));
    repo::insert_local_game(&a, "local:fresh", "Fresh").unwrap();
    import(&a, "local:fresh", 3.0);
    let ua = repo::current_user(&a).unwrap();
    crate::set_events::apply_remote(&a, &ua).unwrap();
    assert_eq!(count(&a, "SELECT count(*) FROM local_games WHERE appid = 'local:fresh'"), 1);
    assert_eq!(count(&a, "SELECT count(*) FROM imported_hours WHERE appid = 'local:fresh'"), 1);
    round(&[&a, &b], &dir, &key(1));
    assert_eq!(count(&b, "SELECT count(*) FROM local_games"), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_device_that_updates_later_takes_in_the_other_devices_games_before_it_records_its_own() {
    let (a, b, dir) = (mem(), mem(), folder("upgrade-order"));
    repo::insert_local_game(&a, "local:from-a", "From A").unwrap();
    import(&a, "local:from-a", 4.0);
    round(&[&a, &b], &dir, &key(1));
    b.execute("DELETE FROM local_games", []).unwrap();
    b.execute("DELETE FROM imported_hours", []).unwrap();
    b.execute("DELETE FROM set_adopted", []).unwrap();
    b.execute("INSERT INTO local_games (appid, name) VALUES ('local:from-b', 'From B')", []).unwrap();
    crate::set_events::migrate(&b).unwrap();
    assert_eq!(count(&b, "SELECT count(*) FROM local_games WHERE appid = 'local:from-a'"), 1, "the other device's game is written first");
    assert_eq!(count(&b, "SELECT count(*) FROM imported_hours WHERE appid = 'local:from-a'"), 1);
    round(&[&a, &b], &dir, &key(1));
    for conn in [&a, &b] {
        assert_eq!(count(conn, "SELECT count(*) FROM local_games"), 2, "nothing was removed on either device");
        assert_eq!(count(conn, "SELECT count(*) FROM imported_hours"), 1);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn undoing_an_import_leaves_a_number_the_other_device_changed_since() {
    let (a, b, dir) = (mem(), mem(), folder("undo-since"));
    import(&a, "local:celeste", 7.5);
    import(&a, "local:hades", 2.0);
    round(&[&a, &b], &dir, &key(1));
    import(&b, "local:celeste", 20.0);
    round(&[&a, &b], &dir, &key(1));
    let ua = repo::current_user(&a).unwrap();
    crate::imported_hours::restore(&a, &ua, &["local:celeste".to_string(), "local:hades".to_string()], &[]).unwrap();
    let hours: f64 = a.query_row("SELECT hours FROM imported_hours WHERE appid = 'local:celeste'", [], |r| r.get(0)).unwrap();
    assert_eq!(hours, 20.0, "the other device's number stays");
    assert_eq!(count(&a, "SELECT count(*) FROM imported_hours WHERE appid = 'local:hades'"), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_merge_on_one_device_leaves_the_other_with_the_main_games_name_and_the_summed_hours_and_no_alias() {
    let (a, b, dir) = (mem(), mem(), folder("merge-names"));
    repo::insert_local_game(&a, "local:hades", "Hades").unwrap();
    import(&a, "local:hades", 3.0);
    import(&a, "gog:9", 4.0);
    round(&[&a, &b], &dir, &key(1));
    crate::merge::merge_games(&a, "local:hades", "gog:9").unwrap();
    round(&[&a, &b], &dir, &key(1));
    round(&[&a, &b], &dir, &key(1));
    for c in [&a, &b] {
        assert_eq!(count(c, "SELECT count(*) FROM local_games WHERE appid = 'local:hades'"), 0);
        assert_eq!(count(c, "SELECT count(*) FROM local_games WHERE appid = 'gog:9'"), 1);
        assert_eq!(count(c, "SELECT count(*) FROM imported_hours WHERE appid = 'local:hades'"), 0);
        let hours: f64 = c.query_row("SELECT hours FROM imported_hours WHERE appid = 'gog:9'", [], |r| r.get(0)).unwrap();
        assert_eq!(hours, 7.0);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_device_with_sessions_keeps_a_game_name_the_other_device_removed_and_gives_it_back_once() {
    let (a, b, dir) = (mem(), mem(), folder("played-guard"));
    repo::insert_local_game(&a, "local:celeste", "Celeste").unwrap();
    round(&[&a, &b], &dir, &key(1));
    manual(&b, "local:celeste", "2026-10-01T10:00:00");
    repo::remove_local_games(&a, &["local:celeste".to_string()]).unwrap();
    round(&[&a, &b], &dir, &key(1));
    round(&[&a, &b], &dir, &key(1));
    for c in [&a, &b] {
        assert_eq!(count(c, "SELECT count(*) FROM local_games WHERE appid = 'local:celeste'"), 1);
    }
    let events = |c: &Connection| count(c, "SELECT count(*) FROM event_log");
    let (ea, eb) = (events(&a), events(&b));
    round(&[&a, &b], &dir, &key(1));
    assert_eq!((events(&a), events(&b)), (ea, eb));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_games_a_pc_owns_reach_a_phone_with_no_store_and_a_dropped_game_follows() {
    let (a, b, dir) = (mem(), mem(), folder("shared-games"));
    let owned = |n: &str| repo::OwnedGame { name: n.into(), playtime_minutes: 120, installed: None };
    repo::replace_owned_games(&a, "7656", &[("10".to_string(), owned("Ten")), ("20".to_string(), owned("Twenty"))].into()).unwrap();
    round(&[&a, &b], &dir, &key(1));
    assert_eq!(count(&b, "SELECT count(*) FROM shared_games"), 2);
    assert_eq!(count(&b, "SELECT count(*) FROM owned_games"), 0);
    let name: String = b.query_row("SELECT name FROM shared_games WHERE appid = '10'", [], |r| r.get(0)).unwrap();
    assert_eq!(name, "Ten");
    repo::replace_owned_games(&a, "7656", &[("10".to_string(), owned("Ten Renamed"))].into()).unwrap();
    round(&[&a, &b], &dir, &key(1));
    assert_eq!(count(&b, "SELECT count(*) FROM shared_games WHERE appid = '20'"), 0);
    let name: String = b.query_row("SELECT name FROM shared_games WHERE appid = '10'", [], |r| r.get(0)).unwrap();
    assert_eq!(name, "Ten Renamed");
    round(&[&a, &b], &dir, &key(1));
    assert_eq!(count(&a, "SELECT count(*) FROM shared_games"), 1, "the phone's copy of a row is never recorded as a removal");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_phone_that_already_held_the_games_log_still_keeps_them_when_it_updates_and_syncs() {
    let (a, b, dir) = (mem(), mem(), folder("shared-games-adopt"));
    repo::replace_owned_games(&a, "7656", &[("10".to_string(), repo::OwnedGame { name: "Ten".into(), playtime_minutes: 0, installed: None })].into()).unwrap();
    round(&[&a], &dir, &key(1));
    b.execute("DELETE FROM set_adopted WHERE list = 'shared_games'", []).unwrap();
    round(&[&b, &a], &dir, &key(1));
    assert_eq!(count(&b, "SELECT count(*) FROM shared_games"), 1);
    assert_eq!(count(&a, "SELECT count(*) FROM shared_games"), 1);
    let _ = std::fs::remove_dir_all(dir);
}

mod profile {
    use super::*;
    use crate::undo::UndoStore;
    use moth_core::events::Fact;
    use serde_json::json;

    fn device(dir: &Path) -> Connection {
        std::fs::create_dir_all(dir).unwrap();
        crate::db::open(&dir.join("moth.sqlite3")).unwrap()
    }

    fn picture(seed: u8) -> Vec<u8> {
        let rgb = image::ImageBuffer::from_fn(300, 300, |x, y| image::Rgb([(x as u8).wrapping_mul(seed), (y as u8) ^ seed, seed]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(rgb).write_to(&mut out, image::ImageFormat::Png).unwrap();
        crate::avatar::process(&out.into_inner()).unwrap()
    }

    fn set_picture(conn: &Connection, dir: &Path, png: &[u8]) {
        crate::avatar::store(dir, png).unwrap();
        crate::avatar::record(conn, dir).unwrap();
    }

    fn name(conn: &Connection) -> Option<String> {
        repo::load_profile(conn).unwrap().display_name
    }

    fn handle(conn: &Connection) -> Option<String> {
        crate::profile::load_handle(conn, &repo::current_user(conn).unwrap()).unwrap()
    }

    fn events(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM event_log", [], |r| r.get(0)).unwrap()
    }

    fn rename(conn: &Connection, to: &str) {
        crate::profile::set_name(conn, &UndoStore::default(), to).unwrap().unwrap();
    }

    #[test]
    fn name_handle_and_picture_reach_the_other_device_and_the_newer_edit_wins_both_ways() {
        let (dir_a, dir_b, share) = (folder("profile-a"), folder("profile-b"), folder("profile-share"));
        let (a, b) = (device(&dir_a), device(&dir_b));
        rename(&a, "Mira");
        crate::profile::set_handle(&a, &UndoStore::default(), "mira.plays").unwrap().unwrap();
        let original = picture(7);
        set_picture(&a, &dir_a, &original);
        round(&[&a, &b], &share, &key(1));
        assert_eq!((name(&b).as_deref(), handle(&b).as_deref()), (Some("Mira"), Some("mira.plays")));
        let arrived = crate::avatar::current(&dir_b).expect("the picture arrives");
        let small = image::load_from_memory(&arrived).unwrap();
        assert_eq!((small.width(), small.height()), (256, 256));
        assert_eq!(crate::avatar::current(&dir_a).unwrap(), original, "the sender keeps its full-size original");

        rename(&b, "Nora");
        set_picture(&b, &dir_b, &picture(90));
        round(&[&a, &b], &share, &key(1));
        assert_eq!(name(&a).as_deref(), Some("Nora"));
        assert_ne!(crate::avatar::current(&dir_a).unwrap(), original);
        assert_eq!(image::load_from_memory(&crate::avatar::current(&dir_a).unwrap()).unwrap().width(), 256);

        rename(&a, "Mira again");
        round(&[&a, &b], &share, &key(1));
        assert_eq!((name(&a).as_deref(), name(&b).as_deref()), (Some("Mira again"), Some("Mira again")));

        let (ea, eb) = (events(&a), events(&b));
        round(&[&a, &b], &share, &key(1));
        assert_eq!((events(&a), events(&b)), (ea, eb), "an adopted value is never recorded back as a new edit");
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn a_device_that_skipped_its_profile_step_takes_the_name_and_picture_and_sends_nothing_back() {
        let (dir_a, dir_b, share) = (folder("profile-skip-a"), folder("profile-skip-b"), folder("profile-skip-share"));
        let a = device(&dir_a);
        rename(&a, "Mira");
        let original = picture(21);
        set_picture(&a, &dir_a, &original);
        round(&[&a], &share, &key(3));
        let b = device(&dir_b);
        round(&[&b, &a], &share, &key(3));
        round(&[&b, &a], &share, &key(3));
        assert_eq!((name(&a).as_deref(), name(&b).as_deref()), (Some("Mira"), Some("Mira")));
        assert!(crate::avatar::current(&dir_b).is_some(), "the picture arrives on the device that skipped");
        assert_eq!(crate::avatar::current(&dir_a).unwrap(), original, "the device that set it keeps its own");
        let profile_events = |c: &Connection| -> i64 { c.query_row("SELECT count(DISTINCT device) FROM event_log WHERE target LIKE 'pref:profile:%'", [], |r| r.get(0)).unwrap() };
        assert_eq!((profile_events(&a), profile_events(&b)), (1, 1), "skipping sets nothing, so only a's profile edits exist on either device");
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    fn first_run_profile(conn: &Connection, dir: &Path, name: &str, png: &[u8]) {
        crate::profile::set_name_as(conn, &UndoStore::default(), name, true).unwrap().unwrap();
        crate::avatar::store(dir, png).unwrap();
        crate::avatar::record_as(conn, dir, true, false).unwrap();
    }

    #[test]
    fn a_profile_set_on_first_run_never_replaces_the_one_chosen_on_an_already_synced_device() {
        let (dir_a, dir_b, share) = (folder("profile-seed-a"), folder("profile-seed-b"), folder("profile-seed-share"));
        let a = device(&dir_a);
        rename(&a, "Mira");
        let original = picture(31);
        set_picture(&a, &dir_a, &original);
        round(&[&a], &share, &key(6));
        let b = device(&dir_b);
        let typed = picture(77);
        first_run_profile(&b, &dir_b, "Typed anyway", &typed);
        round(&[&b, &a], &share, &key(6));
        round(&[&b, &a], &share, &key(6));
        assert_eq!((name(&a).as_deref(), name(&b).as_deref()), (Some("Mira"), Some("Mira")));
        assert_eq!(crate::avatar::current(&dir_a).unwrap(), original, "the synced device keeps its own picture");
        assert_ne!(crate::avatar::current(&dir_b).unwrap(), typed, "the first-run picture gave way to the chosen one");
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    fn finish_and_undo(conn: &mut Connection, dir: &Path, draft: &crate::onboarding::FirstRunDraft) {
        let undo = UndoStore::default();
        let done = crate::onboarding::finish(conn, draft, &undo, dir, &crate::onboarding::FinishArgs { picks: &[], start_first: false, hours_per_week: Some(8), week_start: Some("monday") }).unwrap();
        crate::undo::apply(conn, undo.take(&done.undo).unwrap()).unwrap();
    }

    fn chosen(conn: &Connection, field: &str) -> bool {
        crate::set_events::chosen_value_holds(conn, &moth_core::events::sets::pref_key("profile", &[field.to_string()])).unwrap()
    }

    #[test]
    fn undoing_a_finished_setup_never_wipes_the_name_and_picture_chosen_on_the_device_paired_next() {
        let (dir_a, dir_b, share) = (folder("profile-undo-a"), folder("profile-undo-b"), folder("profile-undo-share"));
        let a = device(&dir_a);
        rename(&a, "Mira");
        let original = picture(51);
        set_picture(&a, &dir_a, &original);
        round(&[&a], &share, &key(9));
        let mut b = device(&dir_b);
        let draft = crate::onboarding::FirstRunDraft::default();
        crate::onboarding::set_step(&mut b, &draft, &dir_b, 8, None, None).unwrap();
        first_run_profile(&b, &dir_b, "Owl", &picture(52));
        finish_and_undo(&mut b, &dir_b, &draft);
        assert_eq!(name(&b), None, "Undo puts back the empty profile");
        assert!(crate::avatar::current(&dir_b).is_none());
        assert!(!chosen(&b, "name") && !chosen(&b, "avatar"), "what Undo put back is a seed, not a newer chosen value");
        round(&[&b, &a], &share, &key(9));
        round(&[&b, &a], &share, &key(9));
        assert_eq!((name(&a).as_deref(), name(&b).as_deref()), (Some("Mira"), Some("Mira")));
        assert_eq!(crate::avatar::current(&dir_a).unwrap(), original, "the paired device keeps its picture");
        assert!(crate::avatar::current(&dir_b).is_some(), "and its picture reaches the device that undid its setup");
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    fn device_named(dir: &Path, id: &str) -> Connection {
        let conn = device(dir);
        conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('device_id', ?1)", [id]).unwrap();
        conn
    }

    #[test]
    fn undoing_a_setup_never_wipes_the_profile_another_device_seeded_whichever_device_id_is_larger() {
        for (case, (id_a, id_b, sync_before_undo)) in [("da", "db", false), ("db", "da", false), ("da", "db", true), ("db", "da", true)].into_iter().enumerate() {
            let (dir_a, dir_b, share) = (folder(&format!("profile-undo-seeds-a{case}")), folder(&format!("profile-undo-seeds-b{case}")), folder(&format!("profile-undo-seeds-share{case}")));
            let a = device_named(&dir_a, id_a);
            let mut b = device_named(&dir_b, id_b);
            first_run_profile(&a, &dir_a, "Kit", &picture(71));
            let draft = crate::onboarding::FirstRunDraft::default();
            crate::onboarding::set_step(&mut b, &draft, &dir_b, 8, None, None).unwrap();
            first_run_profile(&b, &dir_b, "Owl", &picture(72));
            let undo = UndoStore::default();
            let done = crate::onboarding::finish(&mut b, &draft, &undo, &dir_b, &crate::onboarding::FinishArgs { picks: &[], start_first: false, hours_per_week: Some(8), week_start: Some("monday") }).unwrap();
            if sync_before_undo {
                round(&[&a, &b], &share, &key(11));
            }
            crate::undo::apply(&mut b, undo.take(&done.undo).unwrap()).unwrap();
            round(&[&a, &b], &share, &key(11));
            round(&[&a, &b], &share, &key(11));
            assert_eq!(name(&a).as_deref(), Some("Kit"), "case {case}: the other device keeps its name");
            assert!(crate::avatar::current(&dir_a).is_some(), "case {case}: the other device keeps its picture");
            assert_eq!(name(&b), name(&a), "case {case}: both devices end on the same name");
            assert!(crate::avatar::current(&dir_b).is_some(), "case {case}: and the undone device takes the other's picture");
            assert!(!chosen(&a, "name") && !chosen(&b, "name"), "case {case}: nothing became a chosen value");
            for d in [dir_a, dir_b, share] {
                let _ = std::fs::remove_dir_all(d);
            }
        }
    }

    #[test]
    fn removing_the_picture_on_the_profile_step_stays_removed_after_another_device_seeded_one() {
        for (case, (id_a, id_b)) in [("da", "db"), ("db", "da")].into_iter().enumerate() {
            let (dir_a, dir_b, share) = (folder(&format!("profile-remove-a{case}")), folder(&format!("profile-remove-b{case}")), folder(&format!("profile-remove-share{case}")));
            let a = device_named(&dir_a, id_a);
            let mut b = device_named(&dir_b, id_b);
            first_run_profile(&a, &dir_a, "Kit", &picture(81));
            let draft = crate::onboarding::FirstRunDraft::default();
            crate::onboarding::set_step(&mut b, &draft, &dir_b, 8, None, None).unwrap();
            round(&[&a, &b], &share, &key(12));
            round(&[&a, &b], &share, &key(12));
            assert!(crate::avatar::current(&dir_b).is_some(), "case {case}: the seeded picture reached the device in first run");
            crate::avatar::remove(&dir_b);
            crate::avatar::record_as(&b, &dir_b, true, false).unwrap();
            assert!(crate::avatar::current(&dir_b).is_none(), "case {case}: Remove takes the picture off");
            round(&[&a, &b], &share, &key(12));
            round(&[&a, &b], &share, &key(12));
            assert!(crate::avatar::current(&dir_b).is_none(), "case {case}: it stays removed after another sync");
            assert!(crate::avatar::current(&dir_a).is_none(), "case {case}: and the removal reaches the other device");
            for d in [dir_a, dir_b, share] {
                let _ = std::fs::remove_dir_all(d);
            }
        }
    }

    #[test]
    fn removing_its_own_seeded_picture_on_the_profile_step_never_wipes_a_picture_chosen_on_the_device_paired_next() {
        let (dir_a, dir_b, share) = (folder("profile-own-seed-chosen-a"), folder("profile-own-seed-chosen-b"), folder("profile-own-seed-chosen-share"));
        let a = device(&dir_a);
        rename(&a, "Mira");
        let original = picture(91);
        set_picture(&a, &dir_a, &original);
        round(&[&a], &share, &key(13));
        let mut b = device(&dir_b);
        let draft = crate::onboarding::FirstRunDraft::default();
        crate::onboarding::set_step(&mut b, &draft, &dir_b, 8, None, None).unwrap();
        crate::avatar::store(&dir_b, &picture(92)).unwrap();
        crate::avatar::record_as(&b, &dir_b, true, false).unwrap();
        crate::avatar::remove(&dir_b);
        crate::avatar::record_as(&b, &dir_b, true, false).unwrap();
        assert!(!chosen(&b, "avatar"), "removing its own seed records nothing chosen");
        round(&[&a, &b], &share, &key(13));
        round(&[&a, &b], &share, &key(13));
        assert_eq!(crate::avatar::current(&dir_a).unwrap(), original, "the picture chosen in Settings survives the pairing");
        assert!(crate::avatar::current(&dir_b).is_some(), "and reaches the device that removed its own seed");
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn removing_its_own_seeded_picture_on_the_profile_step_never_wipes_a_picture_the_other_device_seeded_either_id_order() {
        for (case, (id_a, id_b)) in [("da", "db"), ("db", "da")].into_iter().enumerate() {
            let (dir_a, dir_b, share) = (folder(&format!("profile-own-seed-seed-a{case}")), folder(&format!("profile-own-seed-seed-b{case}")), folder(&format!("profile-own-seed-seed-share{case}")));
            let a = device_named(&dir_a, id_a);
            let mut b = device_named(&dir_b, id_b);
            first_run_profile(&a, &dir_a, "Kit", &picture(93));
            let draft = crate::onboarding::FirstRunDraft::default();
            crate::onboarding::set_step(&mut b, &draft, &dir_b, 8, None, None).unwrap();
            crate::avatar::store(&dir_b, &picture(94)).unwrap();
            crate::avatar::record_as(&b, &dir_b, true, false).unwrap();
            crate::avatar::remove(&dir_b);
            crate::avatar::record_as(&b, &dir_b, true, false).unwrap();
            assert!(!chosen(&b, "avatar"), "case {case}: removing its own seed records nothing chosen");
            round(&[&a, &b], &share, &key(14));
            round(&[&a, &b], &share, &key(14));
            assert!(crate::avatar::current(&dir_a).is_some(), "case {case}: the other device keeps its picture");
            assert!(crate::avatar::current(&dir_b).is_some(), "case {case}: and it shows on the device that removed its own seed");
            assert!(!chosen(&a, "avatar"), "case {case}: nothing became a chosen value");
            for d in [dir_a, dir_b, share] {
                let _ = std::fs::remove_dir_all(d);
            }
        }
    }

    fn avatar_key() -> String {
        moth_core::events::sets::pref_key("profile", &["avatar".to_string()])
    }

    fn own_events_on(conn: &Connection, key: &str) -> i64 {
        let id = session_events::device_id(conn).unwrap();
        conn.query_row("SELECT count(*) FROM event_log WHERE device = ?1 AND target = ?2", rusqlite::params![id.as_str(), key], |r| r.get(0)).unwrap()
    }

    fn avatar_row(conn: &Connection) -> Option<String> {
        conn.query_row("SELECT data FROM profile_avatar", [], |r| r.get::<_, String>(0)).ok().filter(|d| !d.is_empty())
    }

    fn pick_on_step(conn: &Connection, dir: &Path, png: &[u8]) {
        crate::avatar::store(dir, png).unwrap();
        crate::avatar::record_as(conn, dir, true, false).unwrap();
    }

    fn remove_on_step(conn: &Connection, dir: &Path) {
        crate::avatar::remove(dir);
        crate::avatar::record_as(conn, dir, true, false).unwrap();
    }

    fn open_setup(conn: &mut Connection, dir: &Path) -> crate::onboarding::FirstRunDraft {
        let draft = crate::onboarding::FirstRunDraft::default();
        crate::onboarding::set_step(conn, &draft, dir, 8, None, None).unwrap();
        draft
    }

    #[test]
    fn a_seed_retracted_after_a_sync_is_never_recorded_back_as_a_removal_so_a_third_devices_picture_travels() {
        for (case, (id_a, id_b, id_c, b_acts)) in [("da", "db", "dc", true), ("dc", "db", "da", true), ("da", "db", "dc", false), ("dc", "db", "da", false)].into_iter().enumerate() {
            let (dir_a, dir_b, dir_c, share) = (folder(&format!("echo-a{case}")), folder(&format!("echo-b{case}")), folder(&format!("echo-c{case}")), folder(&format!("echo-share{case}")));
            let a = device_named(&dir_a, id_a);
            rename(&a, "Mira");
            let mut b = device_named(&dir_b, id_b);
            open_setup(&mut b, &dir_b);
            if b_acts {
                pick_on_step(&b, &dir_b, &picture(122));
            }
            round(&[&a, &b], &share, &key(22));
            if b_acts {
                assert!(crate::avatar::current(&dir_a).is_some(), "case {case}: the seed reached the set-up device");
                remove_on_step(&b, &dir_b);
            }
            round(&[&a, &b], &share, &key(22));
            round(&[&a, &b], &share, &key(22));
            assert_eq!(own_events_on(&a, &avatar_key()), 0, "case {case}: the device that only received the seed records nothing when it is taken back");
            assert!(!chosen(&a, "avatar") && !chosen(&b, "avatar"), "case {case}: nothing became a chosen removal");
            assert!(crate::avatar::current(&dir_a).is_none() && avatar_row(&a).is_none(), "case {case}: the taken-back seed is gone from the set-up device");
            let mut c = device_named(&dir_c, id_c);
            open_setup(&mut c, &dir_c);
            let own_c = picture(123);
            pick_on_step(&c, &dir_c, &own_c);
            round(&[&a, &b, &c], &share, &key(22));
            round(&[&a, &b, &c], &share, &key(22));
            for (who, conn, dir) in [("a", &a, &dir_a), ("b", &b, &dir_b), ("c", &c, &dir_c)] {
                assert_eq!(avatar_row(conn), crate::avatar::synced_copy(&own_c), "case {case}: the third device's picture holds on {who}");
                assert!(crate::avatar::current(dir).is_some(), "case {case}: and is on disk on {who}");
            }
            for d in [dir_a, dir_b, dir_c, share] {
                let _ = std::fs::remove_dir_all(d);
            }
        }
    }

    #[test]
    fn undoing_a_setup_after_a_sync_takes_its_picture_back_everywhere_without_a_removal_being_recorded() {
        for (case, (id_a, id_b, id_c)) in [("da", "db", "dc"), ("dc", "db", "da")].into_iter().enumerate() {
            let (dir_a, dir_b, dir_c, share) = (folder(&format!("undo-echo-a{case}")), folder(&format!("undo-echo-b{case}")), folder(&format!("undo-echo-c{case}")), folder(&format!("undo-echo-share{case}")));
            let a = device_named(&dir_a, id_a);
            let mut b = device_named(&dir_b, id_b);
            let draft = open_setup(&mut b, &dir_b);
            first_run_profile(&b, &dir_b, "Owl", &picture(131));
            let undo = UndoStore::default();
            let done = crate::onboarding::finish(&mut b, &draft, &undo, &dir_b, &crate::onboarding::FinishArgs { picks: &[], start_first: false, hours_per_week: Some(8), week_start: Some("monday") }).unwrap();
            round(&[&a, &b], &share, &key(23));
            assert!(crate::avatar::current(&dir_a).is_some() && name(&a).as_deref() == Some("Owl"), "case {case}: the seeded profile reached the other device");
            crate::undo::apply(&mut b, undo.take(&done.undo).unwrap()).unwrap();
            round(&[&a, &b], &share, &key(23));
            round(&[&a, &b], &share, &key(23));
            for field in ["avatar", "name"] {
                let key = moth_core::events::sets::pref_key("profile", &[field.to_string()]);
                assert_eq!(own_events_on(&a, &key), 0, "case {case}: the other device records no {field} of its own");
                assert!(!chosen(&a, field) && !chosen(&b, field), "case {case}: no {field} became a chosen value");
            }
            assert!(crate::avatar::current(&dir_a).is_none() && name(&a).is_none(), "case {case}: the undone profile is gone from the other device too");
            let mut c = device_named(&dir_c, id_c);
            open_setup(&mut c, &dir_c);
            pick_on_step(&c, &dir_c, &picture(132));
            round(&[&a, &b, &c], &share, &key(23));
            round(&[&a, &b, &c], &share, &key(23));
            for (who, dir) in [("a", &dir_a), ("b", &dir_b), ("c", &dir_c)] {
                assert!(crate::avatar::current(dir).is_some(), "case {case}: the third device's picture shows on {who}");
            }
            for d in [dir_a, dir_b, dir_c, share] {
                let _ = std::fs::remove_dir_all(d);
            }
        }
    }

    #[test]
    fn removing_a_picture_picked_over_the_one_shown_on_the_profile_step_puts_the_shown_one_back_everywhere() {
        for (case, (id_a, id_b, a_chosen)) in [("da", "db", true), ("db", "da", true), ("da", "db", false), ("db", "da", false)].into_iter().enumerate() {
            let (dir_a, dir_b, share) = (folder(&format!("pick-over-a{case}")), folder(&format!("pick-over-b{case}")), folder(&format!("pick-over-share{case}")));
            let a = device_named(&dir_a, id_a);
            let original = picture(141);
            if a_chosen {
                rename(&a, "Mira");
                set_picture(&a, &dir_a, &original);
            } else {
                first_run_profile(&a, &dir_a, "Kit", &original);
            }
            let mut b = device_named(&dir_b, id_b);
            open_setup(&mut b, &dir_b);
            round(&[&a, &b], &share, &key(24));
            assert!(crate::avatar::current(&dir_b).is_some(), "case {case}: the other device's picture shows on the step");
            let own = picture(142);
            pick_on_step(&b, &dir_b, &own);
            assert_eq!(crate::avatar::current(&dir_b).as_deref(), Some(&own[..]), "case {case}: the pick shows");
            round(&[&a, &b], &share, &key(24));
            assert_ne!(crate::avatar::current(&dir_a).as_deref(), Some(&original[..]), "case {case}: a pick over a picture the person saw is their choice and travels");
            remove_on_step(&b, &dir_b);
            assert!(crate::avatar::current(&dir_b).is_some(), "case {case}: taking the pick back shows the picture that was there");
            round(&[&a, &b], &share, &key(24));
            round(&[&a, &b], &share, &key(24));
            assert!(crate::avatar::current(&dir_a).is_some(), "case {case}: the other device has its picture again");
            assert_eq!(avatar_row(&a), crate::avatar::synced_copy(&original), "case {case}: the one it had before the pick");
            assert_eq!(avatar_row(&b), avatar_row(&a), "case {case}: both devices agree");
            for d in [dir_a, dir_b, share] {
                let _ = std::fs::remove_dir_all(d);
            }
        }
    }

    #[test]
    fn undoing_a_setup_that_changed_the_name_shown_on_the_profile_step_puts_that_name_back_everywhere() {
        let (dir_a, dir_b, share) = (folder("name-over-a"), folder("name-over-b"), folder("name-over-share"));
        let a = device(&dir_a);
        rename(&a, "Mira");
        let mut b = device(&dir_b);
        let draft = open_setup(&mut b, &dir_b);
        round(&[&a, &b], &share, &key(25));
        assert_eq!(name(&b).as_deref(), Some("Mira"));
        crate::profile::set_name_as(&b, &UndoStore::default(), "Owl", true).unwrap().unwrap();
        let undo = UndoStore::default();
        let done = crate::onboarding::finish(&mut b, &draft, &undo, &dir_b, &crate::onboarding::FinishArgs { picks: &[], start_first: false, hours_per_week: Some(8), week_start: Some("monday") }).unwrap();
        round(&[&a, &b], &share, &key(25));
        assert_eq!(name(&a).as_deref(), Some("Owl"), "the name typed over the one shown travels");
        crate::undo::apply(&mut b, undo.take(&done.undo).unwrap()).unwrap();
        round(&[&a, &b], &share, &key(25));
        round(&[&a, &b], &share, &key(25));
        assert_eq!((name(&a).as_deref(), name(&b).as_deref()), (Some("Mira"), Some("Mira")), "Undo takes the typed name back instead of sending no name");
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Held {
        Chosen,
        Seeded,
        Empty,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Act {
        Pick,
        PickThenRemove,
        PickThenUndo,
        RemoveWhatShows,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Sync {
        NoneBefore,
        Before,
        AfterPick,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Who {
        A,
        B,
        C,
    }

    /// What the person on B saw when they pressed Remove.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Saw {
        Nothing,
        OwnPick,
        Other,
    }

    /// The picture every device should end on, from what each person meant: the newest value somebody chose on purpose
    /// (a pick or a removal of a picture they saw) wins; with none, the seed of the largest device id; with no seed, none.
    fn expected(chosen: &[Option<Who>], seeds: &[(Who, &str)]) -> Option<Who> {
        match chosen.last() {
            Some(value) => *value,
            None => seeds.iter().max_by_key(|(_, id)| *id).map(|(who, _)| *who),
        }
    }

    #[test]
    fn every_profile_step_picture_scenario_keeps_choices_over_seeds_and_takes_back_only_its_own_pick_when_a_chose_one() {
        profile_step_matrix(Held::Chosen);
    }

    #[test]
    fn every_profile_step_picture_scenario_keeps_choices_over_seeds_and_takes_back_only_its_own_pick_when_a_seeded_one() {
        profile_step_matrix(Held::Seeded);
    }

    #[test]
    fn every_profile_step_picture_scenario_keeps_choices_over_seeds_and_takes_back_only_its_own_pick_when_a_has_none() {
        profile_step_matrix(Held::Empty);
    }

    /// A folder in memory where the system has one, so the matrix's many passes are not slowed by disk syncs.
    fn memory_folder(name: &str) -> PathBuf {
        let shm = Path::new("/dev/shm");
        if !shm.is_dir() {
            return folder(name);
        }
        let d = shm.join(format!("moth-adv-{name}-{}-{}", std::process::id(), Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn profile_step_matrix(held: Held) {
        let mut failures = Vec::new();
        let mut ran = 0;
        let (pa, pb, pc) = (picture(151), picture(152), picture(153));
        let copies = [crate::avatar::synced_copy(&pa).unwrap(), crate::avatar::synced_copy(&pb).unwrap(), crate::avatar::synced_copy(&pc).unwrap()];
        for act in [Act::Pick, Act::PickThenRemove, Act::PickThenUndo, Act::RemoveWhatShows] {
            for sync in [Sync::NoneBefore, Sync::Before, Sync::AfterPick] {
                for ids in [["da", "db", "dc"], ["dc", "db", "da"]] {
                    for devices in [2, 3] {
                        let tag = format!("{held:?}/{act:?}/{sync:?}/{}{}{}/{devices}", ids[0], ids[1], ids[2]);
                        let n = ran;
                        ran += 1;
                        let (dir_a, dir_b, dir_c, share) = (memory_folder(&format!("mx-{held:?}-a{n}")), memory_folder(&format!("mx-{held:?}-b{n}")), memory_folder(&format!("mx-{held:?}-c{n}")), memory_folder(&format!("mx-{held:?}-s{n}")));
                        let mut chosen_values: Vec<Option<Who>> = Vec::new();
                        let mut seeds: Vec<(Who, &str)> = Vec::new();
                        let a = device_named(&dir_a, ids[0]);
                        match held {
                            Held::Chosen => {
                                set_picture(&a, &dir_a, &pa);
                                chosen_values.push(Some(Who::A));
                            }
                            Held::Seeded => {
                                first_run_profile(&a, &dir_a, "Kit", &pa);
                                seeds.push((Who::A, ids[0]));
                            }
                            Held::Empty => {}
                        }
                        let a_events = own_events_on(&a, &avatar_key());
                        let mut b = device_named(&dir_b, ids[1]);
                        let draft = open_setup(&mut b, &dir_b);
                        if sync == Sync::Before {
                            round(&[&a, &b], &share, &key(30));
                        }
                        let mut saw = Saw::Nothing;
                        let mut undo_token = None;
                        let undo = UndoStore::default();
                        if act != Act::RemoveWhatShows {
                            let replaced_a_shown_picture = crate::avatar::current(&dir_b).is_some();
                            pick_on_step(&b, &dir_b, &pb);
                            if replaced_a_shown_picture {
                                chosen_values.push(Some(Who::B));
                            } else {
                                seeds.push((Who::B, ids[1]));
                            }
                            if act == Act::PickThenUndo {
                                undo_token = Some(crate::onboarding::finish(&mut b, &draft, &undo, &dir_b, &crate::onboarding::FinishArgs { picks: &[], start_first: false, hours_per_week: Some(8), week_start: Some("monday") }).unwrap().undo);
                            }
                        }
                        if sync == Sync::AfterPick {
                            round(&[&a, &b], &share, &key(30));
                        }
                        match act {
                            Act::PickThenRemove | Act::RemoveWhatShows => {
                                saw = match crate::avatar::current(&dir_b) {
                                    None => Saw::Nothing,
                                    Some(p) if p == pb => Saw::OwnPick,
                                    Some(_) => Saw::Other,
                                };
                                if saw != Saw::Nothing {
                                    remove_on_step(&b, &dir_b);
                                }
                            }
                            Act::PickThenUndo => crate::undo::apply(&mut b, undo.take(&undo_token.unwrap()).unwrap()).unwrap(),
                            Act::Pick => {}
                        }
                        match saw {
                            Saw::OwnPick => {
                                chosen_values.retain(|v| *v != Some(Who::B));
                                seeds.retain(|(w, _)| *w != Who::B);
                            }
                            Saw::Other => chosen_values.push(None),
                            Saw::Nothing => {}
                        }
                        if act == Act::PickThenUndo {
                            chosen_values.retain(|v| *v != Some(Who::B));
                            seeds.retain(|(w, _)| *w != Who::B);
                        }
                        round(&[&a, &b], &share, &key(30));
                        round(&[&a, &b], &share, &key(30));
                        let mut all: Vec<(Who, &Connection, &Path)> = vec![(Who::A, &a, &dir_a), (Who::B, &b, &dir_b)];
                        let c;
                        if devices == 3 {
                            let mut fresh = device_named(&dir_c, ids[2]);
                            open_setup(&mut fresh, &dir_c);
                            pick_on_step(&fresh, &dir_c, &pc);
                            seeds.push((Who::C, ids[2]));
                            c = fresh;
                            all.push((Who::C, &c, &dir_c));
                            let conns: Vec<&Connection> = all.iter().map(|(_, conn, _)| *conn).collect();
                            round(&conns, &share, &key(30));
                            round(&conns, &share, &key(30));
                        }
                        let want = expected(&chosen_values, &seeds).map(|who| copies[who as usize].clone());
                        let mut problems = Vec::new();
                        for (who, conn, dir) in &all {
                            if avatar_row(conn) != want {
                                problems.push(format!("{who:?} ends on the wrong picture"));
                            }
                            if crate::avatar::current(dir).is_some() != want.is_some() {
                                problems.push(format!("{who:?}'s file does not match its row"));
                            }
                            if chosen_values.is_empty() && chosen(conn, "avatar") {
                                problems.push(format!("{who:?} holds a chosen value nobody chose"));
                            }
                        }
                        if own_events_on(&a, &avatar_key()) != a_events {
                            problems.push("A recorded a picture event it never made".to_string());
                        }
                        if !problems.is_empty() {
                            failures.push(format!("{tag} (B saw {saw:?}): {}", problems.join("; ")));
                        }
                        for d in [dir_a, dir_b, dir_c, share] {
                            let _ = std::fs::remove_dir_all(d);
                        }
                    }
                }
            }
        }
        assert_eq!(ran, 48);
        assert!(failures.is_empty(), "{} of {ran} scenarios broke a rule:\n{}", failures.len(), failures.join("\n"));
    }

    #[test]
    fn undoing_a_finished_setup_puts_a_chosen_name_and_picture_back_as_edits() {
        let (dir_a, dir_b, share) = (folder("profile-undo-chosen-a"), folder("profile-undo-chosen-b"), folder("profile-undo-chosen-share"));
        let a = device(&dir_a);
        rename(&a, "Older");
        let mut b = device(&dir_b);
        rename(&b, "Nora");
        let chosen_picture = picture(61);
        set_picture(&b, &dir_b, &chosen_picture);
        let draft = crate::onboarding::FirstRunDraft::default();
        crate::onboarding::set_step(&mut b, &draft, &dir_b, 8, None, None).unwrap();
        first_run_profile(&b, &dir_b, "Owl", &picture(62));
        assert!(chosen(&b, "name"), "changing a chosen name on the step is an edit");
        finish_and_undo(&mut b, &dir_b, &draft);
        assert_eq!(name(&b).as_deref(), Some("Nora"));
        assert_eq!(crate::avatar::current(&dir_b).unwrap(), chosen_picture);
        assert!(chosen(&b, "name") && chosen(&b, "avatar"), "a value somebody chose comes back as a chosen edit");
        round(&[&b, &a], &share, &key(10));
        round(&[&b, &a], &share, &key(10));
        assert_eq!((name(&a).as_deref(), name(&b).as_deref()), (Some("Nora"), Some("Nora")), "the restored name is the newer edit");
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn a_settings_edit_after_first_run_is_an_ordinary_edit_and_the_newer_one_wins() {
        let (dir_a, dir_b, share) = (folder("profile-seed-edit-a"), folder("profile-seed-edit-b"), folder("profile-seed-edit-share"));
        let a = device(&dir_a);
        rename(&a, "Mira");
        round(&[&a], &share, &key(7));
        let b = device(&dir_b);
        first_run_profile(&b, &dir_b, "Typed", &picture(12));
        round(&[&b, &a], &share, &key(7));
        assert_eq!(name(&b).as_deref(), Some("Mira"));
        rename(&b, "Nora");
        set_picture(&b, &dir_b, &picture(13));
        round(&[&b, &a], &share, &key(7));
        assert_eq!((name(&a).as_deref(), name(&b).as_deref()), (Some("Nora"), Some("Nora")));
        assert!(crate::avatar::current(&dir_a).is_some(), "the picture chosen in Settings reaches the other device");
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn a_profile_set_on_first_run_travels_when_no_device_chose_one() {
        let (dir_a, dir_b, share) = (folder("profile-seed-only-a"), folder("profile-seed-only-b"), folder("profile-seed-only-share"));
        let (a, b) = (device(&dir_a), device(&dir_b));
        first_run_profile(&b, &dir_b, "NightOwl", &picture(44));
        round(&[&b, &a], &share, &key(8));
        assert_eq!((name(&a).as_deref(), name(&b).as_deref()), (Some("NightOwl"), Some("NightOwl")));
        assert!(crate::avatar::current(&dir_a).is_some());
        let (ea, eb) = (events(&a), events(&b));
        round(&[&b, &a], &share, &key(8));
        assert_eq!((events(&a), events(&b)), (ea, eb), "a seed is not recorded again as an edit");
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn removing_the_picture_removes_it_on_the_other_device() {
        let (dir_a, dir_b, share) = (folder("profile-rm-a"), folder("profile-rm-b"), folder("profile-rm-share"));
        let (a, b) = (device(&dir_a), device(&dir_b));
        set_picture(&a, &dir_a, &picture(3));
        round(&[&a, &b], &share, &key(1));
        assert!(crate::avatar::current(&dir_b).is_some());
        crate::avatar::remove(&dir_a);
        crate::avatar::record(&a, &dir_a).unwrap();
        round(&[&a, &b], &share, &key(1));
        assert!(crate::avatar::current(&dir_b).is_none());
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn a_name_on_only_one_device_wins_and_two_names_leave_both_devices_with_the_same_one() {
        let (dir_a, dir_b, share) = (folder("profile-first-a"), folder("profile-first-b"), folder("profile-first-share"));
        let (a, b) = (device(&dir_a), device(&dir_b));
        rename(&a, "Mira");
        round(&[&a, &b], &share, &key(1));
        assert_eq!((name(&a).as_deref(), name(&b).as_deref()), (Some("Mira"), Some("Mira")));

        let (dir_c, dir_d, share2) = (folder("profile-both-c"), folder("profile-both-d"), folder("profile-both-share"));
        let (c, d) = (device(&dir_c), device(&dir_d));
        rename(&c, "Ana");
        rename(&d, "Dee");
        set_picture(&c, &dir_c, &picture(5));
        round(&[&c, &d], &share2, &key(2));
        assert!(name(&c).is_some());
        assert_eq!(name(&c), name(&d));
        assert!(crate::avatar::current(&dir_c).is_some(), "the device that had a picture keeps one");
        assert_eq!(crate::avatar::current(&dir_c).is_some(), crate::avatar::current(&dir_d).is_some());
        for x in [dir_a, dir_b, share, dir_c, dir_d, share2] {
            let _ = std::fs::remove_dir_all(x);
        }
    }

    #[test]
    fn a_bad_picture_or_name_from_a_peer_is_refused_and_changes_nothing() {
        let (dir, _) = (folder("profile-bad"), ());
        let conn = device(&dir);
        rename(&conn, "Mira");
        let kept = picture(11);
        set_picture(&conn, &dir, &kept);
        let uuid = repo::current_user(&conn).unwrap();
        let png_of = |side: u32| {
            let img = image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(side, side, image::Rgba([1, 2, 3, 255])));
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).unwrap();
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, out.into_inner())
        };
        let bad = [
            ("avatar", json!("not base64 !!")),
            ("avatar", json!(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b"GIF89a-not-a-png"))),
            ("avatar", json!("x".repeat(200_000))),
            ("avatar", json!(png_of(2000))),
            ("avatar", json!(png_of(4))),
            ("avatar", json!(5)),
            ("name", json!("x".repeat(100))),
            ("name", json!("")),
            ("handle", json!("has space")),
        ];
        for (field, value) in bad {
            let key = moth_core::events::sets::pref_key("profile", &[field.to_string()]);
            crate::session_events::emit(&conn, Fact::Set { key, value }, Some("manual")).unwrap();
        }
        set_events::apply_remote(&conn, &uuid).unwrap();
        assert_eq!(name(&conn).as_deref(), Some("Mira"));
        assert_eq!(handle(&conn), None);
        assert_eq!(crate::avatar::current(&dir), Some(kept));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_synced_copy_of_a_busy_picture_stays_small_enough_to_travel() {
        let noisy: Vec<u8> = {
            let mut x = 12345u32;
            let img = image::ImageBuffer::from_fn(256, 256, |_, _| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                image::Rgba([(x >> 8) as u8, (x >> 16) as u8, (x >> 24) as u8, 255])
            });
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let copy = crate::avatar::synced_copy(&noisy).expect("fits");
        assert!(copy.len() <= 512 * 1024 && crate::avatar::synced_valid(&copy));
    }

    #[test]
    fn the_first_open_that_knows_the_synced_profile_keeps_what_is_here_and_fills_only_what_is_missing() {
        let dir = folder("profile-adopt");
        let conn = device(&dir);
        let uuid = repo::current_user(&conn).unwrap();
        conn.execute("UPDATE profiles SET display_name = 'Mine' WHERE uuid = ?1", [&uuid]).unwrap();
        crate::avatar::store(&dir, &picture(9)).unwrap();
        for (field, value) in [("name", "Theirs"), ("handle", "theirs")] {
            let key = moth_core::events::sets::pref_key("profile", &[field.to_string()]);
            crate::session_events::emit(&conn, Fact::Set { key, value: json!(value) }, Some("manual")).unwrap();
        }
        conn.execute_batch("DELETE FROM set_adopted WHERE list = 'profile'; DELETE FROM profile_avatar;").unwrap();
        set_events::adopt_profile(&conn, Some(&dir)).unwrap();
        assert_eq!((name(&conn).as_deref(), handle(&conn).as_deref()), (Some("Mine"), Some("theirs")));
        assert_eq!(count(&conn, "SELECT count(*) FROM profile_avatar WHERE data <> ''"), 1, "the picture already here becomes its synced copy");
        assert!(crate::avatar::current(&dir).is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn finish_setup(conn: &mut Connection, draft: &crate::onboarding::FirstRunDraft, dir: &Path, undo: &UndoStore) -> String {
        crate::onboarding::finish(conn, draft, undo, dir, &crate::onboarding::FinishArgs { picks: &[], start_first: false, hours_per_week: Some(8), week_start: Some("monday") }).unwrap().undo
    }

    fn step_marks(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM install WHERE substr(key, 1, 13) = 'profile_step:'", [], |r| r.get(0)).unwrap()
    }

    /// The state a build before marked seeds left: its seeds unmarked and the one-time settling not done.
    fn as_left_by_an_older_build(conn: &Connection) {
        conn.execute("DELETE FROM install WHERE substr(key, 1, 12) = 'profile_step'", []).unwrap();
    }

    fn rerun_setup(conn: &mut Connection, dir: &Path, draft: &crate::onboarding::FirstRunDraft) -> crate::onboarding::FirstRunDraft {
        crate::onboarding::replay(conn, draft).unwrap();
        open_setup(conn, dir)
    }

    #[test]
    fn removing_on_run_setup_again_the_picture_an_earlier_run_seeded_is_a_choice_either_id_order() {
        for (case, (id_a, id_b)) in [("da", "db"), ("db", "da")].into_iter().enumerate() {
            let (dir_a, dir_b, share) = (folder(&format!("rerun-seed-a{case}")), folder(&format!("rerun-seed-b{case}")), folder(&format!("rerun-seed-s{case}")));
            let a = device_named(&dir_a, id_a);
            first_run_profile(&a, &dir_a, "Kit", &picture(171));
            let mut b = device_named(&dir_b, id_b);
            let draft = open_setup(&mut b, &dir_b);
            first_run_profile(&b, &dir_b, "Owl", &picture(172));
            finish_setup(&mut b, &draft, &dir_b, &UndoStore::default());
            round(&[&a, &b], &share, &key(40));
            assert!(crate::avatar::current(&dir_b).is_some(), "case {case}: a seeded picture shows when the run starts again");
            rerun_setup(&mut b, &dir_b, &draft);
            remove_on_step(&b, &dir_b);
            round(&[&a, &b], &share, &key(40));
            round(&[&a, &b], &share, &key(40));
            assert!(chosen(&b, "avatar") && chosen(&a, "avatar"), "case {case}: removing what an earlier run left is the person's removal");
            assert!(crate::avatar::current(&dir_a).is_none() && crate::avatar::current(&dir_b).is_none(), "case {case}: and no seed brings a picture back");
            for d in [dir_a, dir_b, share] {
                let _ = std::fs::remove_dir_all(d);
            }
        }
    }

    #[test]
    fn typing_over_an_earlier_runs_seeded_name_on_run_setup_again_is_a_choice_a_later_seed_never_beats() {
        let (dir_b, dir_c, share) = (folder("rerun-name-b"), folder("rerun-name-c"), folder("rerun-name-s"));
        let mut b = device_named(&dir_b, "db");
        let draft = open_setup(&mut b, &dir_b);
        crate::profile::set_name_as(&b, &UndoStore::default(), "Owl", true).unwrap().unwrap();
        finish_setup(&mut b, &draft, &dir_b, &UndoStore::default());
        let draft = rerun_setup(&mut b, &dir_b, &draft);
        crate::profile::set_name_as(&b, &UndoStore::default(), "Nova", true).unwrap().unwrap();
        finish_setup(&mut b, &draft, &dir_b, &UndoStore::default());
        assert!(chosen(&b, "name"), "a name typed over the one an earlier run left is an ordinary edit");
        let mut c = device_named(&dir_c, "dc");
        open_setup(&mut c, &dir_c);
        crate::profile::set_name_as(&c, &UndoStore::default(), "Zed", true).unwrap().unwrap();
        round(&[&b, &c], &share, &key(41));
        round(&[&b, &c], &share, &key(41));
        assert_eq!((name(&b).as_deref(), name(&c).as_deref()), (Some("Nova"), Some("Nova")), "a fresh device's seed never overwrites it");
        for d in [dir_b, dir_c, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn removing_a_pick_made_over_this_devices_own_settings_picture_on_run_setup_again_puts_that_picture_back_alone_and_paired() {
        for paired in [false, true] {
            let tag = if paired { "paired" } else { "alone" };
            let (dir_a, dir_b, share) = (folder(&format!("rerun-own-a{tag}")), folder(&format!("rerun-own-b{tag}")), folder(&format!("rerun-own-s{tag}")));
            let a = device_named(&dir_a, "da");
            let mut b = device_named(&dir_b, "db");
            let draft = open_setup(&mut b, &dir_b);
            finish_setup(&mut b, &draft, &dir_b, &UndoStore::default());
            let x = picture(211);
            set_picture(&b, &dir_b, &x);
            if paired {
                round(&[&a, &b], &share, &key(45));
            }
            rerun_setup(&mut b, &dir_b, &draft);
            pick_on_step(&b, &dir_b, &picture(212));
            remove_on_step(&b, &dir_b);
            assert_eq!(avatar_row(&b), crate::avatar::synced_copy(&x), "{tag}: the Settings picture holds the row again");
            assert!(crate::avatar::current(&dir_b).is_some(), "{tag}: and shows at once");
            assert!(chosen(&b, "avatar"), "{tag}: it is still the person's chosen picture");
            if paired {
                round(&[&a, &b], &share, &key(45));
                round(&[&a, &b], &share, &key(45));
                assert_eq!(avatar_row(&a), crate::avatar::synced_copy(&x), "{tag}: the other device keeps it too");
                assert_eq!(avatar_row(&b), avatar_row(&a), "{tag}: both devices agree");
            }
            for d in [dir_a, dir_b, share] {
                let _ = std::fs::remove_dir_all(d);
            }
        }
    }

    #[test]
    fn undoing_a_setup_after_the_other_device_renamed_in_settings_keeps_the_newer_name() {
        let (dir_a, dir_b, share) = (folder("undo-elsewhere-a"), folder("undo-elsewhere-b"), folder("undo-elsewhere-s"));
        let a = device_named(&dir_a, "da");
        rename(&a, "Mira");
        let mut b = device_named(&dir_b, "db");
        let draft = open_setup(&mut b, &dir_b);
        round(&[&a, &b], &share, &key(42));
        crate::profile::set_name_as(&b, &UndoStore::default(), "Owl", true).unwrap().unwrap();
        let undo = UndoStore::default();
        let token = finish_setup(&mut b, &draft, &dir_b, &undo);
        round(&[&a, &b], &share, &key(42));
        rename(&a, "Nora");
        round(&[&a, &b], &share, &key(42));
        crate::undo::apply(&mut b, undo.take(&token).unwrap()).unwrap();
        round(&[&a, &b], &share, &key(42));
        round(&[&a, &b], &share, &key(42));
        assert_eq!((name(&a).as_deref(), name(&b).as_deref()), (Some("Nora"), Some("Nora")));
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn the_profile_steps_marks_go_when_a_new_run_starts_or_the_device_id_changes() {
        let (dir_a, dir_b, share) = (folder("marks-a"), folder("marks-b"), folder("marks-s"));
        let a = device_named(&dir_a, "da");
        rename(&a, "Mira");
        set_picture(&a, &dir_a, &picture(181));
        let mut b = device_named(&dir_b, "db");
        let draft = open_setup(&mut b, &dir_b);
        round(&[&a, &b], &share, &key(43));
        for i in 0..5u8 {
            crate::profile::set_name_as(&b, &UndoStore::default(), &format!("Owl{i}"), true).unwrap().unwrap();
            pick_on_step(&b, &dir_b, &picture(190 + i));
        }
        assert_eq!(step_marks(&b), 10, "every value the step wrote is marked");
        finish_setup(&mut b, &draft, &dir_b, &UndoStore::default());
        rename(&b, "Zed");
        set_picture(&b, &dir_b, &picture(199));
        assert_eq!(step_marks(&b), 10, "Settings edits are never marked");
        crate::avatar::remove(&dir_b);
        crate::avatar::record(&b, &dir_b).unwrap();
        round(&[&a, &b], &share, &key(43));
        assert!(crate::avatar::current(&dir_a).is_none() && crate::avatar::current(&dir_b).is_none() && chosen(&b, "avatar"), "a removal in Settings is an ordinary removal");
        let draft = rerun_setup(&mut b, &dir_b, &draft);
        assert_eq!(step_marks(&b), 0, "a new run starts with no step values");
        pick_on_step(&b, &dir_b, &picture(200));
        assert_eq!(step_marks(&b), 1);
        crate::device_sync::take_new_id(&b).unwrap();
        assert_eq!(step_marks(&b), 0, "a new device id drops the marks of events it no longer owns");
        drop(draft);
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn undoing_a_setup_after_a_later_settings_pick_on_the_same_device_keeps_that_pick_everywhere() {
        let (dir_a, dir_b, share) = (folder("undo-own-settings-a"), folder("undo-own-settings-b"), folder("undo-own-settings-s"));
        let a = device_named(&dir_a, "da");
        set_picture(&a, &dir_a, &picture(201));
        let mut b = device_named(&dir_b, "db");
        let draft = open_setup(&mut b, &dir_b);
        round(&[&a, &b], &share, &key(44));
        pick_on_step(&b, &dir_b, &picture(202));
        let undo = UndoStore::default();
        let token = finish_setup(&mut b, &draft, &dir_b, &undo);
        let p3 = picture(203);
        set_picture(&b, &dir_b, &p3);
        crate::undo::apply(&mut b, undo.take(&token).unwrap()).unwrap();
        assert_eq!(avatar_row(&b), crate::avatar::synced_copy(&p3), "the Settings pick stays on the device that undid its setup");
        assert!(crate::avatar::current(&dir_b).is_some(), "and shows there");
        round(&[&a, &b], &share, &key(44));
        round(&[&a, &b], &share, &key(44));
        assert_eq!(avatar_row(&a), crate::avatar::synced_copy(&p3), "and reaches the other device");
        assert_eq!(avatar_row(&b), crate::avatar::synced_copy(&p3));
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn a_first_run_under_way_when_the_app_updates_still_takes_back_the_seeds_it_wrote_before() {
        for undo_it in [false, true] {
            let dir = folder(&format!("upgrade-open-{undo_it}"));
            let mut b = device_named(&dir, "db");
            let draft = open_setup(&mut b, &dir);
            first_run_profile(&b, &dir, "Owl", &picture(221));
            as_left_by_an_older_build(&b);
            if undo_it {
                let undo = UndoStore::default();
                let token = finish_setup(&mut b, &draft, &dir, &undo);
                crate::undo::apply(&mut b, undo.take(&token).unwrap()).unwrap();
                assert_eq!(name(&b), None, "Undo takes the name the run seeded before the update back");
            } else {
                remove_on_step(&b, &dir);
            }
            assert!(crate::avatar::current(&dir).is_none() && avatar_row(&b).is_none(), "undo {undo_it}: the seeded picture is taken back");
            assert!(!chosen(&b, "avatar") && !chosen(&b, "name"), "undo {undo_it}: nothing became a chosen value");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn run_setup_again_under_way_when_the_app_updates_takes_back_only_its_own_seed_and_leaves_the_earlier_runs() {
        let dir = folder("upgrade-rerun");
        let mut b = device_named(&dir, "db");
        let draft = open_setup(&mut b, &dir);
        let earlier = picture(231);
        pick_on_step(&b, &dir, &earlier);
        finish_setup(&mut b, &draft, &dir, &UndoStore::default());
        rerun_setup(&mut b, &dir, &draft);
        let later = picture(232);
        crate::avatar::store(&dir, &later).unwrap();
        let copy = crate::avatar::synced_copy(&later).unwrap();
        let uuid = repo::current_user(&b).unwrap();
        set_events::put_many_unchosen(&b, &uuid, vec![("profile", vec!["avatar".to_string()], Some(json!(copy)))]).unwrap();
        b.execute("UPDATE profile_avatar SET applied = data", []).unwrap();
        as_left_by_an_older_build(&b);
        remove_on_step(&b, &dir);
        assert_eq!(avatar_row(&b), crate::avatar::synced_copy(&earlier), "the seed of the run under way is taken back and the earlier run's stands");
        assert!(crate::avatar::current(&dir).is_some() && !chosen(&b, "avatar"));
        remove_on_step(&b, &dir);
        assert!(crate::avatar::current(&dir).is_none() && chosen(&b, "avatar"), "removing what the earlier run left is the person's removal");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Field {
        Name,
        Picture,
    }

    /// What B holds when its Profile step opens: nothing (first run), or a value an earlier run left, chosen in
    /// Settings or seeded on that run's step (then "Run setup again").
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Earlier {
        Fresh,
        RunChosen,
        RunSeeded,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Val {
        A,
        B0,
        B1,
        B2,
    }

    struct Values {
        names: [&'static str; 4],
        pictures: [Vec<u8>; 4],
    }

    impl Values {
        fn new() -> Values {
            Values { names: ["Ann", "Bea", "Bel", "Bix"], pictures: [picture(241), picture(242), picture(243), picture(244)] }
        }

        fn set(&self, field: Field, conn: &Connection, dir: &Path, v: Val, on_step: bool) {
            match field {
                Field::Name => {
                    crate::profile::set_name_as(conn, &UndoStore::default(), self.names[v as usize], on_step).unwrap().unwrap();
                }
                Field::Picture if on_step => pick_on_step(conn, dir, &self.pictures[v as usize]),
                Field::Picture => set_picture(conn, dir, &self.pictures[v as usize]),
            }
        }

        /// The value a device holds, as one of the four, or `None` for none.
        fn held(&self, field: Field, conn: &Connection) -> Option<Option<Val>> {
            let all = [Val::A, Val::B0, Val::B1, Val::B2];
            match field {
                Field::Name => match name(conn) {
                    None => Some(None),
                    Some(n) => all.into_iter().find(|v| self.names[*v as usize] == n).map(Some),
                },
                Field::Picture => match avatar_row(conn) {
                    None => Some(None),
                    Some(row) => all.into_iter().find(|v| crate::avatar::synced_copy(&self.pictures[*v as usize]).as_deref() == Some(row.as_str())).map(Some),
                },
            }
        }

        fn shows(&self, field: Field, conn: &Connection, dir: &Path) -> Option<Val> {
            match field {
                Field::Name => self.held(field, conn).flatten(),
                Field::Picture => crate::avatar::current(dir).and_then(|_| self.held(field, conn).flatten()),
            }
        }
    }

    #[test]
    fn every_profile_step_history_keeps_choices_over_seeds_for_the_picture_on_a_first_run() {
        profile_history_matrix(Field::Picture, Earlier::Fresh);
    }

    #[test]
    fn every_profile_step_history_keeps_choices_over_seeds_for_the_picture_after_a_settings_pick_and_run_setup_again() {
        profile_history_matrix(Field::Picture, Earlier::RunChosen);
    }

    #[test]
    fn every_profile_step_history_keeps_choices_over_seeds_for_the_picture_after_a_seeded_run_and_run_setup_again() {
        profile_history_matrix(Field::Picture, Earlier::RunSeeded);
    }

    #[test]
    fn every_profile_step_history_keeps_choices_over_seeds_for_the_name_on_a_first_run() {
        profile_history_matrix(Field::Name, Earlier::Fresh);
    }

    #[test]
    fn every_profile_step_history_keeps_choices_over_seeds_for_the_name_after_a_settings_edit_and_run_setup_again() {
        profile_history_matrix(Field::Name, Earlier::RunChosen);
    }

    #[test]
    fn every_profile_step_history_keeps_choices_over_seeds_for_the_name_after_a_seeded_run_and_run_setup_again() {
        profile_history_matrix(Field::Name, Earlier::RunSeeded);
    }

    /// Every combination of A's value (chosen, seeded, none), B's own earlier run, B's act on the step, a Settings edit
    /// on B after the step (before the Undo, for Undo), a sync before the step or not, and both device-id orders. The
    /// model is the one in `expected`: the newest value somebody chose wins, else the seed of the largest device id.
    fn profile_history_matrix(field: Field, earlier: Earlier) {
        let values = Values::new();
        let field_key = moth_core::events::sets::pref_key("profile", &[if field == Field::Name { "name" } else { "avatar" }.to_string()]);
        let field_name = if field == Field::Name { "name" } else { "avatar" };
        let acts: &[Act] = if field == Field::Name { &[Act::Pick, Act::PickThenUndo] } else { &[Act::Pick, Act::PickThenRemove, Act::PickThenUndo, Act::RemoveWhatShows] };
        let mut failures = Vec::new();
        let mut ran = 0;
        for held in [Held::Chosen, Held::Seeded, Held::Empty] {
            for &act in acts {
                for settings_after in [false, true] {
                    for sync_before in [false, true] {
                        for ids in [["da", "db"], ["db", "da"]] {
                            let tag = format!("{field:?}/{earlier:?}/{held:?}/{act:?}/settings-after:{settings_after}/sync-before:{sync_before}/{}{}", ids[0], ids[1]);
                            let n = ran;
                            ran += 1;
                            let label = format!("hx-{field:?}-{earlier:?}");
                            let (dir_a, dir_b, share) = (memory_folder(&format!("{label}-a{n}")), memory_folder(&format!("{label}-b{n}")), memory_folder(&format!("{label}-s{n}")));
                            let mut chosen_values: Vec<Option<Val>> = Vec::new();
                            let mut seeds: Vec<(Val, &str)> = Vec::new();
                            let a = device_named(&dir_a, ids[0]);
                            match held {
                                Held::Chosen => {
                                    values.set(field, &a, &dir_a, Val::A, false);
                                    chosen_values.push(Some(Val::A));
                                }
                                Held::Seeded => {
                                    values.set(field, &a, &dir_a, Val::A, true);
                                    seeds.push((Val::A, ids[0]));
                                }
                                Held::Empty => {}
                            }
                            let a_events = own_events_on(&a, &field_key);
                            let mut b = device_named(&dir_b, ids[1]);
                            let mut draft = open_setup(&mut b, &dir_b);
                            if earlier != Earlier::Fresh {
                                if earlier == Earlier::RunSeeded {
                                    values.set(field, &b, &dir_b, Val::B0, true);
                                    seeds.push((Val::B0, ids[1]));
                                }
                                finish_setup(&mut b, &draft, &dir_b, &UndoStore::default());
                                if earlier == Earlier::RunChosen {
                                    values.set(field, &b, &dir_b, Val::B0, false);
                                    chosen_values.push(Some(Val::B0));
                                }
                                draft = rerun_setup(&mut b, &dir_b, &draft);
                            }
                            if sync_before {
                                round(&[&a, &b], &share, &key(50));
                            }
                            let undo = UndoStore::default();
                            if act != Act::RemoveWhatShows {
                                let shown = values.shows(field, &b, &dir_b).is_some();
                                values.set(field, &b, &dir_b, Val::B1, true);
                                if shown {
                                    chosen_values.push(Some(Val::B1));
                                } else {
                                    seeds.push((Val::B1, ids[1]));
                                }
                            }
                            match act {
                                Act::PickThenUndo => {
                                    let token = finish_setup(&mut b, &draft, &dir_b, &undo);
                                    if settings_after {
                                        values.set(field, &b, &dir_b, Val::B2, false);
                                        chosen_values.push(Some(Val::B2));
                                    }
                                    crate::undo::apply(&mut b, undo.take(&token).unwrap()).unwrap();
                                    chosen_values.retain(|v| *v != Some(Val::B1));
                                    seeds.retain(|(v, _)| *v != Val::B1);
                                }
                                Act::PickThenRemove | Act::RemoveWhatShows => {
                                    match values.shows(field, &b, &dir_b) {
                                        None => {}
                                        Some(Val::B1) => {
                                            chosen_values.retain(|v| *v != Some(Val::B1));
                                            seeds.retain(|(v, _)| *v != Val::B1);
                                            remove_on_step(&b, &dir_b);
                                        }
                                        Some(_) => {
                                            chosen_values.push(None);
                                            remove_on_step(&b, &dir_b);
                                        }
                                    }
                                }
                                Act::Pick => {}
                            }
                            if settings_after && act != Act::PickThenUndo {
                                values.set(field, &b, &dir_b, Val::B2, false);
                                chosen_values.push(Some(Val::B2));
                            }
                            round(&[&a, &b], &share, &key(50));
                            let want = match chosen_values.last() {
                                Some(v) => *v,
                                None => seeds.iter().max_by_key(|(_, id)| *id).map(|(v, _)| *v),
                            };
                            let mut problems = Vec::new();
                            for (who, conn, dir) in [("A", &a, &dir_a), ("B", &b, &dir_b)] {
                                let got = values.held(field, conn);
                                if got != Some(want) {
                                    problems.push(format!("{who} holds {got:?}, wants {want:?}"));
                                }
                                if field == Field::Picture && crate::avatar::current(dir).is_some() != want.is_some() {
                                    problems.push(format!("{who}'s file does not match its row"));
                                }
                                if chosen(conn, field_name) != !chosen_values.is_empty() {
                                    problems.push(format!("{who}'s value is {}chosen, wants {}chosen", if chosen(conn, field_name) { "" } else { "not " }, if chosen_values.is_empty() { "not " } else { "" }));
                                }
                            }
                            if own_events_on(&a, &field_key) != a_events {
                                problems.push("A recorded an event it never made".to_string());
                            }
                            if !problems.is_empty() {
                                failures.push(format!("{tag}: {}", problems.join("; ")));
                            }
                            for d in [dir_a, dir_b, share] {
                                let _ = std::fs::remove_dir_all(d);
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(ran, 3 * acts.len() * 8);
        assert!(failures.is_empty(), "{} of {ran} scenarios broke a rule:\n{}", failures.len(), failures.join("\n"));
    }

    #[test]
    fn removing_an_earlier_runs_picture_after_an_update_is_a_choice_when_the_log_held_the_done_flag_from_another_device() {
        let (dir_a, dir_b, share) = (folder("late-done-a"), folder("late-done-b"), folder("late-done-s"));
        let mut a = device_named(&dir_a, "da");
        let da = open_setup(&mut a, &dir_a);
        finish_setup(&mut a, &da, &dir_a, &UndoStore::default());
        let mut b = device_named(&dir_b, "db");
        let draft = open_setup(&mut b, &dir_b);
        pick_on_step(&b, &dir_b, &picture(252));
        round(&[&a, &b], &share, &key(61));
        finish_setup(&mut b, &draft, &dir_b, &UndoStore::default());
        rerun_setup(&mut b, &dir_b, &draft);
        as_left_by_an_older_build(&b);
        remove_on_step(&b, &dir_b);
        assert!(chosen(&b, "avatar"), "removing an earlier run's seed is a choice (README rule 3)");
        for d in [dir_a, dir_b, share] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
