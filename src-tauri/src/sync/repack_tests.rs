//! Packing own chunks into pieces after compaction, over a shared folder: three devices, a device far
//! behind, a reader that knows only chunk format 1, a crash between writing and removing, removals that
//! failed for some of the replaced chunks, recent chunks.

use std::path::{Path, PathBuf};

use moth_core::events::chunk::{open, SyncKey};
use moth_core::events::{console, sessions, sets, EventLog};
use rusqlite::Connection;
use uuid::Uuid;

use super::*;
use crate::device_sync::{chunk_files, repack_folder_at, sync_folder};
use crate::repo::{self, NewSession, KIND_MANUAL};
use crate::session_events::{device_id, load_all, now_ms};

thread_local! {
    /// The lines `keep` logged on this thread, for the tests to read back.
    pub(super) static KEPT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

const DAY: u64 = 86_400_000;

fn mem() -> Connection {
    crate::db::open(Path::new(":memory:")).unwrap()
}

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("moth-repack-{name}-{}-{}", std::process::id(), Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn key() -> SyncKey {
    SyncKey::from_bytes([3; 32])
}

fn later() -> u64 {
    now_ms() + 100 * DAY
}

fn pass(conn: &Connection, dir: &Path) {
    sync_folder(conn, dir, &key()).unwrap();
}

fn own_dir(conn: &Connection, dir: &Path) -> PathBuf {
    dir.join("Moth").join("devices").join(device_id(conn).unwrap().as_str())
}

fn own_ranges(conn: &Connection, dir: &Path) -> Vec<(u64, u64)> {
    chunk_files(&own_dir(conn, dir)).into_iter().map(|(f, l, _)| (f, l)).collect()
}

fn tiles(ranges: &[(u64, u64)]) -> bool {
    ranges.first().is_some_and(|r| r.0 == 1) && ranges.windows(2).all(|w| w[0].1 + 1 == w[1].0)
}

fn pack(conn: &Connection, dir: &Path, at: u64) -> Repacked {
    repack_folder_at(conn, dir, &key(), &device_id(conn).unwrap(), &|| false, at).unwrap()
}

fn save(conn: &mut Connection, change: impl FnOnce(&mut crate::prefs::Prefs)) {
    let uuid = repo::current_user(conn).unwrap();
    let mut prefs = repo::load_prefs(conn, &uuid).unwrap();
    change(&mut prefs);
    repo::save_prefs(conn, &uuid, &prefs).unwrap();
}

fn manual(conn: &Connection, appid: &str, start: &str) {
    repo::append_session(conn, &NewSession { appid, start, end: start, minutes: 45.0, source: Some("manual"), edited: false, kind: KIND_MANUAL, device: Some("PC") }).unwrap();
}

fn start_of(day: u32, hour: u32) -> String {
    format!("2026-{:02}-{:02}T{hour:02}:00:00+02:00", 1 + day / 28, 1 + day % 28)
}

fn psn(conn: &Connection, minutes: i64, nth: i64) {
    let title = moth_core::psn::Title { title_id: "CUSA0001".into(), name: "Astro".into(), category: "ps5_native_game".into(), minutes, last_played: None };
    let list = crate::unofficial_connectors::PsnList { titles: vec![title], unreadable: vec![], skipped: 0, complete: true, images: vec![] };
    crate::unofficial_connectors::apply_psn(conn, "me", &list, None, chrono::Utc::now() + chrono::Duration::seconds(nth)).unwrap();
}

/// One day of use: settings changed twice, a session kept, one added and removed, and every third day a
/// PlayStation reading that grew.
fn day_of_play(conn: &mut Connection, day: u32) {
    save(conn, |p| {
        p.hour_fixes.insert("730".into(), f64::from(day));
    });
    save(conn, |p| p.hours_per_week = 10.0 + f64::from(day % 7));
    manual(conn, "440", &start_of(day, 20));
    if day.is_multiple_of(4) {
        manual(conn, "999", &start_of(day, 22));
        let rows = repo::sessions_of_games(conn, &["999".to_string()]).unwrap();
        let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
        repo::restore_sessions_by_id(conn, &ids, &[]).unwrap();
    }
    if day.is_multiple_of(3) {
        psn(conn, 60 * i64::from(day + 1), i64::from(day));
    }
}

/// Everything a person sees that sync carries: settings and lists, sessions, the winning sets and the
/// PlayStation baselines.
fn projection(conn: &Connection) -> String {
    let uuid = repo::current_user(conn).unwrap();
    let p = repo::load_prefs(conn, &uuid).unwrap();
    let fixes: std::collections::BTreeSet<String> = p.hour_fixes.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let rows = |sql: &str| -> Vec<String> { conn.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap() };
    let sessions = rows("SELECT appid || '|' || start || '|' || minutes FROM sessions ORDER BY start, appid");
    let latest = rows("SELECT key || '|' || device || '|' || seq || '|' || value FROM set_latest ORDER BY key");
    let psn = rows("SELECT appid || '|' || minutes || '|' || coalesce(lower, '') FROM psn_minutes ORDER BY appid");
    format!("{:?} {} {:?} {fixes:?}\n{sessions:?}\n{latest:?}\n{psn:?}", p.selected, p.hours_per_week, p.shelves)
}

fn log_size(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM event_log", [], |r| r.get(0)).unwrap()
}

/// What a build that knows nothing of compaction or pieces makes of the folder: every chunk of every device,
/// opened as format 1 and put in one log.
fn read_like_an_older_build(dir: &Path) -> EventLog {
    let mut log = EventLog::new();
    for entry in std::fs::read_dir(dir.join("Moth").join("devices")).unwrap().flatten() {
        let device = moth_core::events::DeviceId::new(entry.file_name().to_str().unwrap()).unwrap();
        for (first, last, path) in chunk_files(&entry.path()) {
            let chunk = open(&key(), &device, first, last, &std::fs::read(path).unwrap()).expect("every chunk opens as format 1");
            for event in chunk.events {
                log.insert(event);
            }
        }
    }
    log
}

#[test]
fn many_small_chunks_become_one_piece_and_every_device_sees_the_same() {
    let (mut a, b, dir) = (mem(), mem(), folder("three"));
    for day in 0..40 {
        day_of_play(&mut a, day);
        pass(&a, &dir);
        if day.is_multiple_of(5) {
            pass(&b, &dir);
        }
    }
    for conn in [&a, &b, &a] {
        pass(conn, &dir);
    }
    let files = own_ranges(&a, &dir);
    assert!(files.len() >= 40 && tiles(&files));
    let (size, at) = (log_size(&a), later());
    let compacted = crate::compaction::run_at(&a, at, &|| false).unwrap();
    assert!(compacted.removed > 0 && log_size(&a) < size);
    let packed = pack(&a, &dir, at);
    assert_eq!((packed.pieces, packed.left), (1, 0));
    assert_eq!(packed.removed, files.len(), "every small chunk is inside the piece");
    let after = own_ranges(&a, &dir);
    assert_eq!(after, [(1, files.last().unwrap().1)], "one piece holds the whole stream");
    assert_eq!(pack(&a, &dir, at), Repacked::default(), "once a day");

    let c = mem();
    for conn in [&c, &b, &c, &a] {
        pass(conn, &dir);
    }
    assert_eq!(projection(&a), projection(&b));
    assert_eq!(projection(&c), projection(&b), "a new device reads the piece");
    assert!(log_size(&c) < log_size(&b), "and holds only what the compacted stream still has");

    day_of_play(&mut a, 60);
    for conn in [&a, &b, &c, &a] {
        pass(conn, &dir);
    }
    assert_eq!(projection(&a), projection(&b));
    assert_eq!(projection(&c), projection(&b));
    let now = own_ranges(&a, &dir);
    assert!(tiles(&now) && now.len() == 2, "new changes go on after the piece: {now:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_device_far_behind_catches_up_from_the_piece_and_keeps_its_own_change() {
    let (mut a, mut b, dir) = (mem(), mem(), folder("behind"));
    day_of_play(&mut a, 0);
    for conn in [&a, &b, &a] {
        pass(conn, &dir);
    }
    save(&mut b, |p| p.shelves = vec!["Couch".into()]);
    for day in 1..30 {
        day_of_play(&mut a, day);
        pass(&a, &dir);
    }
    pass(&a, &dir);
    let at = later();
    crate::compaction::run_at(&a, at, &|| false).unwrap();
    assert!(pack(&a, &dir, at).pieces > 0);
    assert_eq!(own_ranges(&a, &dir).len(), 1);
    for conn in [&b, &a, &b] {
        pass(conn, &dir);
    }
    assert_eq!(projection(&a), projection(&b));
    assert_eq!(repo::load_prefs(&a, &repo::current_user(&a).unwrap()).unwrap().shelves, ["Couch"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_older_build_reading_only_chunk_format_one_folds_the_pieces_to_the_same_answers() {
    let (mut a, b, dir) = (mem(), mem(), folder("older"));
    for day in 0..24 {
        day_of_play(&mut a, day);
        pass(&a, &dir);
    }
    for conn in [&b, &a] {
        pass(conn, &dir);
    }
    let at = later();
    crate::compaction::run_at(&a, at, &|| false).unwrap();
    assert!(pack(&a, &dir, at).pieces > 0);
    let older = read_like_an_older_build(&dir);
    let full = load_all(&b).unwrap();
    assert!(older.len() < full.len(), "the piece left compacted events out");
    assert_eq!(sets::latest(&older), sets::latest(&full));
    assert_eq!(sessions::project(&older), sessions::project(&full));
    assert_eq!(console::psn_fold(&older, "me"), console::psn_fold(&full, "me"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_removal_that_failed_leaves_a_name_readers_skip_and_the_next_run_removes_it() {
    let (mut a, dir) = (mem(), folder("crash"));
    for day in 0..12 {
        day_of_play(&mut a, day);
        pass(&a, &dir);
    }
    pass(&a, &dir);
    let before = own_ranges(&a, &dir);
    let own = device_id(&a).unwrap();
    let at = later();
    let chunks = chunk_files(&own_dir(&a, &dir));
    let write = |first, last, bytes: &[u8]| crate::device_sync::write_chunk_file(&own_dir(&a, &dir), &moth_core::events::chunk::chunk_name(first, last), bytes);
    let size = |p: &PathBuf| std::fs::metadata(p).ok().map(|m| m.len());
    let read = |p: &PathBuf| std::fs::read(p).map_err(|e| e.to_string());
    let refuse = |_: &PathBuf| -> anyhow::Result<()> { anyhow::bail!("the folder is read-only") };
    let place = Place { sent_key: "sync_out", chunks: &chunks, size: &size, read: &read, write: &write, remove: &refuse, overwrites: true };
    let first = run_if_due(&a, &key(), &own, &place, &|| false, at).unwrap();
    assert_eq!((first.pieces, first.removed), (1, 0));
    let crashed = own_ranges(&a, &dir);
    assert_eq!(crashed.len(), before.len() + 1, "the old names are all still there beside the piece");

    let c = mem();
    for conn in [&c, &a, &c] {
        pass(conn, &dir);
    }
    assert_eq!(projection(&c), projection(&a), "a reader with leftovers beside the piece still converges");

    let second = pack(&a, &dir, at + 2 * DAY);
    assert_eq!((second.pieces, second.removed), (0, before.len()), "the piece is read back and every name inside it goes");
    assert_eq!(own_ranges(&a, &dir), [(1, before.last().unwrap().1)]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn recent_chunks_stay_as_they_are_and_a_stopped_run_stays_due() {
    let (mut a, dir) = (mem(), folder("recent"));
    for day in 0..6 {
        day_of_play(&mut a, day);
        pass(&a, &dir);
    }
    pass(&a, &dir);
    let before = own_ranges(&a, &dir);
    assert_eq!(pack(&a, &dir, now_ms()), Repacked::default(), "nothing is a week old yet");
    assert_eq!(own_ranges(&a, &dir), before);

    let at = later();
    let stopped = repack_folder_at(&a, &dir, &key(), &device_id(&a).unwrap(), &|| true, at).unwrap();
    assert_eq!((stopped.pieces, stopped.left), (0, 1));
    assert_eq!(own_ranges(&a, &dir), before);
    assert!(due(&a, "sync_out", &key(), at).unwrap(), "a stopped run is not recorded");
    assert_eq!(pack(&a, &dir, at).pieces, 1);
    assert!(!due(&a, "sync_out", &key(), at + DAY / 2).unwrap());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn chunks_not_yet_compared_with_the_log_are_not_packed() {
    let (mut a, dir) = (mem(), folder("unchecked"));
    for day in 0..5 {
        day_of_play(&mut a, day);
        pass(&a, &dir);
    }
    let before = own_ranges(&a, &dir);
    let packed = pack(&a, &dir, later());
    let after = own_ranges(&a, &dir);
    assert_eq!(after.last(), before.last(), "the chunk the last pass wrote was not compared yet and stays");
    assert!(packed.pieces <= 1 && tiles(&after));
    let _ = std::fs::remove_dir_all(dir);
}

fn name_of(path: &Path) -> (u64, u64) {
    moth_core::events::chunk::parse_chunk_name(path.file_name().unwrap().to_str().unwrap()).unwrap()
}

/// One packing run over the folder whose removals go through `remove`.
fn pack_removing(conn: &Connection, dir: &Path, at: u64, remove: &dyn Fn(&PathBuf) -> anyhow::Result<()>) -> Repacked {
    let own = own_dir(conn, dir);
    let chunks = chunk_files(&own);
    let write = |first, last, bytes: &[u8]| crate::device_sync::write_chunk_file(&own, &moth_core::events::chunk::chunk_name(first, last), bytes);
    let size = |p: &PathBuf| std::fs::metadata(p).ok().map(|m| m.len());
    let read = |p: &PathBuf| std::fs::read(p).map_err(|e| e.to_string());
    let place = Place { sent_key: "sync_out", chunks: &chunks, size: &size, read: &read, write: &write, remove, overwrites: true };
    run_if_due(conn, &key(), &device_id(conn).unwrap(), &place, &|| false, at).unwrap()
}

/// A device with `days` of use in many small chunks, a peer that took every one of them, and the device's log
/// compacted at the returned time; the chunk names before packing come back too.
fn compacted_scene(name: &str, days: u32) -> (Connection, Connection, PathBuf, Vec<(u64, u64)>, u64) {
    let (mut a, b, dir) = (mem(), mem(), folder(name));
    for day in 0..days {
        day_of_play(&mut a, day);
        pass(&a, &dir);
    }
    for conn in [&b, &a] {
        pass(conn, &dir);
    }
    let before = own_ranges(&a, &dir);
    assert!(before.len() >= days as usize && tiles(&before));
    let at = later();
    assert!(crate::compaction::run_at(&a, at, &|| false).unwrap().removed > 0);
    (a, b, dir, before, at)
}

fn locked(name: (u64, u64)) -> impl Fn(&PathBuf) -> anyhow::Result<()> {
    move |path: &PathBuf| {
        anyhow::ensure!(name_of(path) != name, "the file is locked");
        Ok(std::fs::remove_file(path)?)
    }
}

fn own_rows(conn: &Connection, own: &moth_core::events::DeviceId) -> i64 {
    conn.query_row("SELECT count(*) FROM event_log WHERE device = ?1", [own.as_str()], |r| r.get(0)).unwrap()
}

#[test]
fn a_removal_that_failed_for_the_first_chunk_only_does_not_stop_packing_for_good() {
    let (mut a, _b, dir, before, at) = compacted_scene("partial", 12);
    let whole = (1, before.last().unwrap().1);
    let run = pack_removing(&a, &dir, at, &locked(before[0]));
    assert_eq!((run.pieces, run.removed), (1, before.len() - 1));
    assert_eq!(own_ranges(&a, &dir), [before[0], whole], "the first chunk stayed beside the piece");
    let next = pack(&a, &dir, at + 2 * DAY);
    assert_eq!((next.pieces, next.removed), (0, 1), "the piece is read back and the leftover goes");
    assert_eq!(own_ranges(&a, &dir), [whole]);
    for day in 12..20 {
        day_of_play(&mut a, day);
        pass(&a, &dir);
    }
    pass(&a, &dir);
    let grown = own_ranges(&a, &dir);
    assert!(grown.len() > 2 && tiles(&grown));
    let at = later() + 4 * DAY;
    crate::compaction::run_at(&a, at, &|| false).unwrap();
    assert_eq!(pack(&a, &dir, at).pieces, 1, "packing goes on after the leftover");
    assert_eq!(own_ranges(&a, &dir), [(1, grown.last().unwrap().1)]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_crash_between_writing_the_piece_and_the_first_removal_is_finished_by_the_next_run() {
    let (a, b, dir, before, at) = compacted_scene("crash-first", 10);
    let crash = |_: &PathBuf| -> anyhow::Result<()> { panic!("the process ends before the first removal") };
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pack_removing(&a, &dir, at, &crash)));
    assert!(crashed.is_err());
    assert_eq!(own_ranges(&a, &dir).len(), before.len() + 1, "the piece is written and nothing is removed");
    assert!(due(&a, "sync_out", &key(), at).unwrap(), "the crashed run was not recorded");
    let resumed = pack(&a, &dir, at);
    assert_eq!((resumed.pieces, resumed.removed, resumed.left), (0, before.len(), 0));
    assert_eq!(own_ranges(&a, &dir), [(1, before.last().unwrap().1)]);
    let c = mem();
    for conn in [&c, &b, &a, &c, &b] {
        pass(conn, &dir);
    }
    assert_eq!(projection(&c), projection(&a));
    assert_eq!(projection(&b), projection(&a));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_locked_removal_is_retried_on_later_runs_until_the_file_can_go() {
    let (a, _b, dir, before, at) = compacted_scene("locked", 12);
    let middle = before[before.len() / 2];
    let whole = (1, before.last().unwrap().1);
    assert_eq!(pack_removing(&a, &dir, at, &locked(middle)).removed, before.len() - 1);
    assert_eq!(own_ranges(&a, &dir), [whole, middle]);
    let still = pack_removing(&a, &dir, at + 2 * DAY, &locked(middle));
    assert_eq!((still.pieces, still.removed, still.left), (0, 0, 0), "still locked: kept, and the run is not an error");
    assert_eq!(own_ranges(&a, &dir), [whole, middle]);
    let freed = pack(&a, &dir, at + 4 * DAY);
    assert_eq!((freed.pieces, freed.removed), (0, 1));
    assert_eq!(own_ranges(&a, &dir), [whole]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_leftover_is_kept_when_its_piece_does_not_hold_the_same_events() {
    let (a, _b, dir, before, at) = compacted_scene("mismatch", 10);
    let whole = (1, before.last().unwrap().1);
    pack_removing(&a, &dir, at, &locked(before[1]));
    let piece = own_dir(&a, &dir).join(moth_core::events::chunk::chunk_name(whole.0, whole.1));
    let own = device_id(&a).unwrap();
    let mut events = moth_core::events::chunk::open(&key(), &own, whole.0, whole.1, &std::fs::read(&piece).unwrap()).unwrap().events;
    let dropped = *events_in(&a, &own, before[1]).last().expect("the leftover holds an event the log kept");
    events.retain(|e| e.id.seq != dropped);
    let short = moth_core::events::chunk::seal(&key(), [7; moth_core::events::chunk::NONCE_LEN], &own, whole.0, whole.1, &events).unwrap();
    std::fs::write(&piece, short).unwrap();
    assert_eq!(pack(&a, &dir, at + 2 * DAY).removed, 0, "a piece missing one of the leftover's events never replaces it");
    assert!(own_ranges(&a, &dir).contains(&before[1]));
    std::fs::write(&piece, b"not a chunk").unwrap();
    assert_eq!(pack(&a, &dir, at + 4 * DAY).removed, 0, "a piece that does not open never replaces anything");
    assert!(own_ranges(&a, &dir).contains(&before[1]));
    let _ = std::fs::remove_dir_all(dir);
}

/// The seqs a listed own file holds.
fn seqs_in_file(conn: &Connection, dir: &Path, (first, last): (u64, u64)) -> std::collections::BTreeSet<u64> {
    let path = own_dir(conn, dir).join(moth_core::events::chunk::chunk_name(first, last));
    open(&key(), &device_id(conn).unwrap(), first, last, &std::fs::read(path).unwrap()).unwrap().events.iter().map(|e| e.id.seq).collect()
}

#[test]
fn a_leftover_holding_an_event_above_the_compaction_mark_that_its_piece_lacks_stays_and_is_logged() {
    let (a, _b, dir, before, at) = compacted_scene("above-mark", 10);
    let own = device_id(&a).unwrap();
    let mark = crate::compaction::mark(&a, &own);
    assert!(mark > 0);
    let leftover = *before.iter().rev().find(|r| events_in(&a, &own, **r).iter().any(|s| *s > mark)).expect("a chunk holds an event above the mark");
    let missing = *events_in(&a, &own, leftover).iter().rev().find(|s| **s > mark).unwrap();
    pack_removing(&a, &dir, at, &locked(leftover));
    let whole = (1, before.last().unwrap().1);
    let piece = own_dir(&a, &dir).join(moth_core::events::chunk::chunk_name(whole.0, whole.1));
    let mut events = open(&key(), &own, whole.0, whole.1, &std::fs::read(&piece).unwrap()).unwrap().events;
    assert!(events.iter().any(|e| e.id.seq == missing));
    events.retain(|e| e.id.seq != missing);
    std::fs::write(&piece, moth_core::events::chunk::seal(&key(), [9; moth_core::events::chunk::NONCE_LEN], &own, whole.0, whole.1, &events).unwrap()).unwrap();
    KEPT.with(|kept| kept.borrow_mut().clear());
    assert_eq!(pack(&a, &dir, at + 2 * DAY).removed, 0, "an event above the mark is never excused");
    assert!(own_ranges(&a, &dir).contains(&leftover));
    let range = moth_core::diag_log::range(leftover.0, leftover.1);
    let lines = KEPT.with(|kept| kept.borrow().clone());
    assert!(lines.iter().any(|l| l.starts_with("leftover own chunk kept: its piece holds other events") && l.contains(&format!("range={range} "))), "{lines:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_leftover_whose_missing_events_were_compacted_goes_and_a_peer_that_never_had_them_converges_from_the_piece() {
    let (a, b, dir, before, at) = compacted_scene("below-mark", 12);
    let own = device_id(&a).unwrap();
    let mark = crate::compaction::mark(&a, &own);
    let (leftover, gone) = before
        .iter()
        .find_map(|r| {
            let local: std::collections::BTreeSet<u64> = events_in(&a, &own, *r).into_iter().collect();
            seqs_in_file(&a, &dir, *r).into_iter().find(|s| *s <= mark && !local.contains(s)).map(|s| (*r, s))
        })
        .expect("a chunk holds an event compaction removed");
    pack_removing(&a, &dir, at, &locked(leftover));
    let whole = (1, before.last().unwrap().1);
    assert!(!seqs_in_file(&a, &dir, whole).contains(&gone), "the piece lacks the compacted event");
    assert!(seqs_in_file(&a, &dir, leftover).contains(&gone), "the leftover still holds it");
    KEPT.with(|kept| kept.borrow_mut().clear());
    assert_eq!(pack(&a, &dir, at + 2 * DAY).removed, 1, "a missing event at or below the mark that the log no longer holds is excused");
    assert!(KEPT.with(|kept| kept.borrow().is_empty()));
    assert_eq!(own_ranges(&a, &dir), [whole]);
    let fresh = mem();
    for conn in [&fresh, &a, &fresh, &b] {
        pass(conn, &dir);
    }
    let has = |conn: &Connection| -> bool { conn.query_row("SELECT EXISTS (SELECT 1 FROM event_log WHERE device = ?1 AND seq = ?2)", rusqlite::params![own.as_str(), gone as i64], |r| r.get(0)).unwrap() };
    assert!(!has(&fresh), "the new peer never had the compacted event");
    assert!(has(&b), "the old peer still has it");
    assert_eq!(answers(&fresh), answers(&a), "the new peer converges through the piece alone");
    assert_eq!(answers(&b), answers(&a));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_leftover_goes_when_compaction_removes_its_events_after_its_piece_was_written() {
    let (mut a, b, dir) = (mem(), mem(), folder("after-piece"));
    for day in 0..8 {
        day_of_play(&mut a, day);
        pass(&a, &dir);
    }
    for conn in [&b, &a] {
        pass(conn, &dir);
    }
    let before = own_ranges(&a, &dir);
    let whole = (1, before.last().unwrap().1);
    let at = later();
    // Write the piece BEFORE compaction while `before[0]` is locked so it stays as a leftover.
    pack_removing(&a, &dir, at, &locked(before[0]));
    assert_eq!(own_ranges(&a, &dir), [before[0], whole]);
    // Now compact the log: events from `before[0]` are removed from `event_log` and `mark` advances,
    // while the already-written piece still holds the pre-compaction events of `before[0]`.
    assert!(crate::compaction::run_at(&a, at, &|| false).unwrap().removed > 0);
    let own = device_id(&a).unwrap();
    let local: std::collections::BTreeSet<u64> = events_in(&a, &own, before[0]).into_iter().collect();
    let in_leftover = seqs_in_file(&a, &dir, before[0]);
    assert!(in_leftover.iter().any(|s| !local.contains(s)), "compaction dropped at least one event of the leftover");
    KEPT.with(|kept| kept.borrow_mut().clear());
    assert_eq!(pack(&a, &dir, at + 2 * DAY).removed, 1, "a piece still holding the leftover's pre-compaction events still replaces it");
    assert!(KEPT.with(|kept| kept.borrow().is_empty()));
    assert_eq!(own_ranges(&a, &dir), [whole]);
    let _ = std::fs::remove_dir_all(dir);
}

fn events_in(conn: &Connection, own: &moth_core::events::DeviceId, (first, last): (u64, u64)) -> Vec<u64> {
    conn.prepare("SELECT seq FROM event_log WHERE device = ?1 AND seq BETWEEN ?2 AND ?3 ORDER BY seq")
        .unwrap()
        .query_map(rusqlite::params![own.as_str(), first as i64, last as i64], |r| r.get::<_, i64>(0).map(|s| s as u64))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn an_older_reader_of_a_folder_with_leftovers_beside_the_piece_folds_each_event_once_to_the_same_answers() {
    let (a, b, dir, before, at) = compacted_scene("mixed", 16);
    pack_removing(&a, &dir, at, &locked(before[2]));
    let ranges = own_ranges(&a, &dir);
    assert!(ranges.contains(&before[2]) && ranges.len() == 2);
    let older = read_like_an_older_build(&dir);
    let mut files = 0;
    for (first, last, path) in chunk_files(&own_dir(&a, &dir)) {
        files += open(&key(), &device_id(&a).unwrap(), first, last, &std::fs::read(path).unwrap()).unwrap().events.len();
    }
    let distinct = older.iter().filter(|e| e.id.device == device_id(&a).unwrap()).count();
    assert!(files > distinct, "the leftover repeats events of the piece on disk");
    let full = load_all(&b).unwrap();
    assert_eq!(sets::latest(&older), sets::latest(&full));
    assert_eq!(sessions::project(&older), sessions::project(&full));
    assert_eq!(console::psn_fold(&older, "me"), console::psn_fold(&full, "me"));
    let c = mem();
    for conn in [&c, &a, &c] {
        pass(conn, &dir);
    }
    assert_eq!(projection(&c), projection(&a), "a new reader of the mixed folder loses nothing and doubles nothing");
    let sessions_of = |conn: &Connection| -> i64 { conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap() };
    assert_eq!(sessions_of(&c), sessions_of(&a));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_peer_that_already_took_the_leftover_takes_nothing_twice_when_it_goes() {
    let (a, b, dir, before, at) = compacted_scene("peer-has", 12);
    let own = device_id(&a).unwrap();
    let (rows, seen) = (own_rows(&b, &own), projection(&b));
    pack_removing(&a, &dir, at, &locked(before[0]));
    pass(&b, &dir);
    assert_eq!(own_rows(&b, &own), rows, "the piece beside the leftover adds nothing to a peer that has both");
    assert_eq!(pack(&a, &dir, at + 2 * DAY).removed, 1);
    for conn in [&b, &a, &b] {
        pass(conn, &dir);
    }
    assert_eq!(own_rows(&b, &own), rows);
    assert_eq!(projection(&b), seen);
    assert_eq!(projection(&b), projection(&a));
    let _ = std::fs::remove_dir_all(dir);
}

/// Where a packing run dies: inside the piece's write (the temp file is there, the rename never happened),
/// after this many removals, or after every removal but before the run is recorded as done.
#[derive(Clone, Copy, Debug)]
enum Crash {
    InWrite,
    AfterRemovals(usize),
    BeforeRecord,
}

/// How many of the device's own files hold each seq.
fn copies_on_disk(conn: &Connection, dir: &Path) -> std::collections::BTreeMap<u64, usize> {
    let own = device_id(conn).unwrap();
    let mut out = std::collections::BTreeMap::new();
    for (first, last, path) in chunk_files(&own_dir(conn, dir)) {
        for event in open(&key(), &own, first, last, &std::fs::read(path).unwrap()).unwrap().events {
            *out.entry(event.id.seq).or_insert(0) += 1;
        }
    }
    out
}

fn crashing_run(conn: &Connection, dir: &Path, at: u64, crash: Crash) {
    let own = own_dir(conn, dir);
    let chunks = chunk_files(&own);
    let write = |first, last, bytes: &[u8]| -> anyhow::Result<()> {
        let name = moth_core::events::chunk::chunk_name(first, last);
        if matches!(crash, Crash::InWrite) {
            std::fs::write(own.join(format!(".tmp-{name}-crashed")), bytes)?;
            panic!("the process ends before the rename");
        }
        crate::device_sync::write_chunk_file(&own, &name, bytes)
    };
    let removed = std::cell::Cell::new(0);
    let remove = |path: &PathBuf| -> anyhow::Result<()> {
        if matches!(crash, Crash::AfterRemovals(k) if k == removed.get()) {
            panic!("the process ends after {} removals", removed.get());
        }
        removed.set(removed.get() + 1);
        Ok(std::fs::remove_file(path)?)
    };
    let asked = std::cell::Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        assert!(!(matches!(crash, Crash::BeforeRecord) && asked.get() > 1), "the process ends before the run is recorded");
        false
    };
    let size = |p: &PathBuf| std::fs::metadata(p).ok().map(|m| m.len());
    let read = |p: &PathBuf| std::fs::read(p).map_err(|e| e.to_string());
    let place = Place { sent_key: "sync_out", chunks: &chunks, size: &size, read: &read, write: &write, remove: &remove, overwrites: true };
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_if_due(conn, &key(), &device_id(conn).unwrap(), &place, &stop, at)));
    assert!(ran.is_err(), "{crash:?}: the run was cut");
}

/// `projection` without which device's identical seed value won a key: what the person sees.
fn answers(conn: &Connection) -> String {
    let uuid = repo::current_user(conn).unwrap();
    let p = repo::load_prefs(conn, &uuid).unwrap();
    let fixes: std::collections::BTreeSet<String> = p.hour_fixes.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let rows = |sql: &str| -> Vec<String> { conn.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap() };
    let sessions = rows("SELECT appid || '|' || start || '|' || minutes FROM sessions ORDER BY start, appid");
    let latest = rows("SELECT key || '|' || value FROM set_latest ORDER BY key");
    let psn = rows("SELECT appid || '|' || minutes || '|' || coalesce(lower, '') FROM psn_minutes ORDER BY appid");
    format!("{:?} {} {:?} {fixes:?}\n{sessions:?}\n{latest:?}\n{psn:?}", p.selected, p.hours_per_week, p.shelves)
}

#[test]
fn a_crash_at_any_step_of_packing_is_finished_by_the_next_run_with_every_kept_event_on_disk_once() {
    for step in 0..5 {
        let (mut a, b, dir, before, at) = compacted_scene(&format!("crash-step-{step}"), 8);
        let n = before.len();
        let crash = match step {
            0 => Crash::InWrite,
            1 => Crash::AfterRemovals(1),
            2 => Crash::AfterRemovals(n / 2),
            3 => Crash::AfterRemovals(n - 1),
            _ => Crash::BeforeRecord,
        };
        let own = device_id(&a).unwrap();
        let (seen, rows_on_b) = (answers(&a), own_rows(&b, &own));
        let log: std::collections::BTreeSet<u64> = events_in(&a, &own, (1, i64::MAX as u64)).into_iter().collect();
        crashing_run(&a, &dir, at, crash);
        assert!(due(&a, "sync_out", &key(), at).unwrap(), "{crash:?}: a cut run is not recorded");
        let between = mem();
        for conn in [&between, &a, &between] {
            pass(conn, &dir);
        }
        assert_eq!(answers(&between), seen, "{crash:?}: a reader in the middle of it loses nothing");
        let expected: std::collections::BTreeSet<u64> = if matches!(crash, Crash::InWrite) {
            events_in(&a, &own, (1, i64::MAX as u64)).into_iter().collect()
        } else {
            log
        };
        let resumed = pack(&a, &dir, at);
        assert_eq!(resumed.left, 0, "{crash:?}");
        assert_eq!(own_ranges(&a, &dir), [(1, before.last().unwrap().1)], "{crash:?}");
        let copies = copies_on_disk(&a, &dir);
        assert!(copies.values().all(|n| *n == 1), "{crash:?}: an event is on disk twice");
        assert_eq!(copies.keys().copied().collect::<std::collections::BTreeSet<_>>(), expected, "{crash:?}: the disk holds exactly what the log kept");
        assert_eq!(answers(&a), seen, "{crash:?}");
        let fresh = mem();
        for conn in [&fresh, &b, &a, &fresh, &b] {
            pass(conn, &dir);
        }
        assert_eq!(answers(&fresh), seen, "{crash:?}: a new device folds the same");
        assert_eq!(answers(&b), seen, "{crash:?}");
        assert_eq!(own_rows(&b, &own), rows_on_b, "{crash:?}: the peer took nothing twice");
        day_of_play(&mut a, 40);
        pass(&a, &dir);
        let leftovers: Vec<_> = std::fs::read_dir(own_dir(&a, &dir)).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".tmp-")).collect();
        assert!(leftovers.is_empty(), "{crash:?}: a temp file is swept by the next export");
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A pass by a device on a build from before the sync-level advert: it reads and writes chunks like any
/// build (format 1), and leaves no `moth-about` file in its folder.
fn pass_unupdated(conn: &Connection, dir: &Path) {
    pass(conn, dir);
    let _ = std::fs::remove_file(own_dir(conn, dir).join(moth_core::sync_compat::ABOUT_FILE));
}

fn strip_on(conn: &Connection, this: moth_core::sync_compat::SyncLevel) -> Option<moth_core::sync_compat::SyncStrip> {
    moth_core::sync_compat::strip(moth_core::i18n::Lang::English, this, None, &crate::sync_peers::peer_syncs(conn), true)
}

fn write_about(conn: &Connection, dir: &Path, level: moth_core::sync_compat::SyncLevel) {
    let bytes = moth_core::sync_compat::seal_about(&key(), [5; moth_core::events::chunk::NONCE_LEN], &device_id(conn).unwrap(), level);
    std::fs::write(own_dir(conn, dir).join(moth_core::sync_compat::ABOUT_FILE), bytes).unwrap();
}

#[test]
fn a_compacted_and_packed_stream_is_read_whole_by_a_device_that_was_not_updated_and_nobody_is_told_to_update() {
    use moth_core::sync_compat::{SyncLevel, MIN_READER, SYNC_VERSION};
    let (mut a, mut old, dir) = (mem(), mem(), folder("compat-new-writes"));
    save(&mut old, |p| p.shelves = vec!["Couch".into()]);
    for day in 0..16 {
        day_of_play(&mut a, day);
        pass(&a, &dir);
        if day.is_multiple_of(5) {
            pass_unupdated(&old, &dir);
        }
    }
    pass(&a, &dir);
    pass_unupdated(&old, &dir);
    let at = later();
    crate::compaction::run_at(&a, at, &|| false).unwrap();
    assert!(pack(&a, &dir, at).pieces > 0);
    let late = mem();
    for _ in 0..2 {
        pass_unupdated(&old, &dir);
        pass_unupdated(&late, &dir);
        pass(&a, &dir);
    }
    assert_eq!(answers(&old), answers(&a), "the device that saw the small chunks loses nothing");
    assert_eq!(answers(&late), answers(&a), "a device on the old build that only ever saw the piece loses nothing");
    let full = load_all(&old).unwrap();
    let older = read_like_an_older_build(&dir);
    assert_eq!(sets::latest(&older), sets::latest(&full));
    assert_eq!(sessions::project(&older), sessions::project(&full));
    assert_eq!(MIN_READER, 1, "pieces are format-1 chunks, so writing them did not raise the oldest reader");
    assert!(crate::sync_peers::peer_syncs(&a).iter().all(|p| p.level.is_none()), "the old devices never said their level");
    assert_eq!(strip_on(&a, SyncLevel::THIS_BUILD), None, "the compacting device does not ask the old ones to update");
    assert_eq!(strip_on(&old, SyncLevel::THIS_BUILD), None);

    let raised = SyncLevel { version: SYNC_VERSION.max(2), min_reader: 2 };
    let told = strip_on(&a, raised).expect("once a build writes what sync 1 cannot read, the old devices are named");
    assert!(!told.update_here && told.action.is_none() && (told.text.ends_with("needs an update") || told.text.ends_with("need an update")), "{told:?}");
    write_about(&a, &dir, SyncLevel { version: SYNC_VERSION + 1, min_reader: SYNC_VERSION + 1 });
    day_of_play(&mut a, 30);
    crate::device_sync::sync_folder(&a, &dir, &key()).unwrap();
    write_about(&a, &dir, SyncLevel { version: SYNC_VERSION + 1, min_reader: SYNC_VERSION + 1 });
    pass_unupdated(&old, &dir);
    let here = strip_on(&old, SyncLevel::THIS_BUILD).expect("a peer that says it writes what this build cannot read turns the strip on here");
    assert!(here.update_here && here.text.starts_with("Update Moth to keep syncing"), "{here:?}");
    assert_eq!(answers(&old), answers(&a), "the notice only informs: what this build can read still arrives");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_stream_from_a_device_that_was_not_updated_is_read_whole_and_compacting_it_here_takes_nothing_twice() {
    use moth_core::sync_compat::SyncLevel;
    let (mut old, new, dir) = (mem(), mem(), folder("compat-old-writes"));
    for day in 0..14 {
        day_of_play(&mut old, day);
        pass_unupdated(&old, &dir);
        if day.is_multiple_of(4) {
            pass(&new, &dir);
        }
    }
    for _ in 0..2 {
        pass(&new, &dir);
        pass_unupdated(&old, &dir);
    }
    assert_eq!(answers(&new), answers(&old));
    let theirs = device_id(&old).unwrap();
    let before = own_rows(&new, &theirs);
    let at = later();
    assert!(crate::compaction::run_at(&new, at, &|| false).unwrap().removed > 0, "the new device compacts the old one's sets in its own log");
    let compacted = own_rows(&new, &theirs);
    assert!(compacted < before);
    assert_eq!(answers(&new), answers(&old));
    for _ in 0..3 {
        pass(&new, &dir);
        pass_unupdated(&old, &dir);
    }
    assert_eq!(own_rows(&new, &theirs), compacted, "what compaction removed is not read again from the old device's chunks");
    assert_eq!(answers(&new), answers(&old));
    assert!(own_ranges(&old, &dir).len() >= 14, "the old device's chunks are never packed by anyone else");
    assert_eq!(crate::sync_peers::peer_syncs(&new)[0].level, None);
    assert_eq!(strip_on(&new, SyncLevel::THIS_BUILD), None, "an old device that reads and writes format 1 needs no notice");
    let _ = std::fs::remove_dir_all(dir);
}
