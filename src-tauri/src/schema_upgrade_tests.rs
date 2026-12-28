//! Upgrades of a realistic database (hundreds of games, sessions, settings rows) from every older schema
//! version to `VERSION`, and migrations interrupted part-way.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rusqlite::{params, Connection};
use sha2::Digest;

use super::*;
use crate::repo::{self, NewSession, KIND_MANUAL};

const STEAM: &str = "76561198000000001";
const GAMES: u32 = 300;
const SESSIONS: u32 = 300;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moth_upgrade_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn start_of(n: u32) -> String {
    format!("2026-{:02}-{:02}T{:02}:15:00+02:00", 1 + n / 28 % 12, 1 + n % 28, 8 + n % 12)
}

fn populate(conn: &Connection) {
    let uuid = repo::current_user(conn).unwrap();
    conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', ?2)", params![uuid, STEAM]).unwrap();
    for i in 0..GAMES {
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes, installed) VALUES (?1, ?2, ?3, ?4, ?5)", params![STEAM, (1000 + i).to_string(), format!("Game {i:03}"), i * 7, i % 2]).unwrap();
    }
    for i in 0..60 {
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('gog-acct', ?1, ?2, ?3)", params![format!("gog:{i}"), format!("Gog {i:02}"), i * 3]).unwrap();
    }
    for i in 0..40 {
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('gog-acct', ?1, ?2, 1)", params![(1000 + i).to_string(), format!("Copy {i:02}")]).unwrap();
    }
    conn.execute_batch("INSERT INTO shared_games (appid, name, minutes) SELECT appid, MIN(name), MAX(playtime_minutes) FROM owned_games GROUP BY appid;").unwrap();
    for (n, at) in ["2026-06-01", "2026-07-01", "2026-08-01"].into_iter().enumerate() {
        for i in 0..GAMES {
            conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES (?1, ?2, ?3, ?4)", params![STEAM, at, (1000 + i).to_string(), i * (n as u32 + 1)]).unwrap();
        }
    }
    conn.execute_batch("INSERT INTO library_snapshots (store_account, at, total_minutes) SELECT store_account, at, SUM(minutes) FROM library_snapshot_games GROUP BY store_account, at;").unwrap();
    for i in 0..200 {
        conn.execute("INSERT INTO hltb_times (appid, main_hours, main_extra_hours, completionist_hours, source) VALUES (?1, ?2, ?3, ?4, ?5)", params![(1000 + i).to_string(), f64::from(i) / 2.0, f64::from(i), f64::from(i) * 2.0, (i % 2 == 1).then_some("igdb")]).unwrap();
    }
    for i in 0..20 {
        conn.execute("INSERT INTO local_games (appid, name) VALUES (?1, ?2)", params![format!("local:game{i}"), format!("Local {i:02}")]).unwrap();
    }
    for i in 0..25 {
        conn.execute("INSERT INTO store_deltas VALUES (?1, ?2, '2026-08-01', '2026-08-02', 'Steam', ?3, 'placed', '[]', '2026-08-03')", params![STEAM, (1000 + i).to_string(), f64::from(i) * 10.0]).unwrap();
    }
    for i in 0..SESSIONS {
        let start = start_of(i);
        let appid = (1000 + i % 120).to_string();
        repo::append_session(conn, &NewSession { appid: &appid, start: &start, end: &start, minutes: f64::from(15 + i % 90), source: Some("manual"), edited: false, kind: KIND_MANUAL, device: Some("PC") }).unwrap();
    }
    let mut prefs = repo::load_prefs(conn, &uuid).unwrap();
    prefs.hours_per_week = 12.5;
    for i in 0..50 {
        prefs.hour_fixes.insert((1000 + i).to_string(), f64::from(i) - 10.0);
    }
    for i in 50..90 {
        prefs.completed.insert((1000 + i).to_string(), "2026-07-04".into());
    }
    prefs.hidden = (90..110).map(|i: u32| (1000 + i).to_string()).collect();
    prefs.wishlist = (0..30).map(|i| format!("{}", 5000 + i)).collect();
    prefs.selected = (110..120).map(|i: u32| (1000 + i).to_string()).collect();
    prefs.manual_times = (120..145).map(|i: u32| ((1000 + i).to_string(), f64::from(i) / 4.0)).collect();
    repo::save_prefs(conn, &uuid, &prefs).unwrap();
    for i in 0..30 {
        conn.execute("INSERT OR REPLACE INTO settings_values (uuid, key, value) VALUES (?1, ?2, ?3)", params![uuid, format!("robust_key_{i:02}"), format!("value {i}")]).unwrap();
    }
    crate::set_events::sync_lists(conn).unwrap();
}

/// A current-version file with realistic content, made once per test run and kept in memory; each test
/// writes its own copies.
fn template() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES.get_or_init(|| {
        let dir = scratch("template");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "synchronous", "OFF").unwrap();
        migrate(&mut conn, &path).unwrap();
        populate(&conn);
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        conn.pragma_update(None, "journal_mode", "DELETE").unwrap();
        drop(conn);
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        bytes
    })
}

fn copy_of_template(dir: &Path) -> PathBuf {
    let path = dir.join("moth.sqlite3");
    std::fs::write(&path, template()).unwrap();
    path
}

fn template_in(dir: &Path) -> Connection {
    let path = dir.join("template.sqlite3");
    std::fs::write(&path, template()).unwrap();
    Connection::open(path).unwrap()
}

fn user_tables(conn: &Connection) -> BTreeSet<String> {
    conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
}

fn indexes(conn: &Connection) -> BTreeSet<String> {
    conn.prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name NOT LIKE 'sqlite_%'").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
}

fn columns(conn: &Connection, table: &str) -> Vec<String> {
    conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}') ORDER BY cid")).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
}

fn rows(conn: &Connection, table: &str, cols: &[String]) -> Vec<String> {
    let select = cols.iter().map(|c| format!("quote(\"{c}\")")).collect::<Vec<_>>().join(" || '|' || ");
    let mut out: Vec<String> = conn.prepare(&format!("SELECT {select} FROM \"{table}\"")).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    out.sort();
    out
}

/// Every table's columns and rows, sorted, so two files can be compared whole.
fn contents(conn: &Connection) -> BTreeMap<String, (Vec<String>, Vec<String>)> {
    user_tables(conn).into_iter().map(|t| {
        let cols = columns(conn, &t);
        let data = rows(conn, &t, &cols);
        (t, (cols, data))
    }).collect()
}

const CHOICE_TABLES: [&str; 10] = ["choice_questions", "auto_choices", "placement_kept", "stream_kept", "psn_cap_answers", "csv_settled", "launcher_wrote", "launcher_kept", "folder_settled", "choice_rules"];

/// Turns a current-version file into the shape version `version` had, newest step first, keeping every row
/// the older shape could hold.
fn reshape_to(conn: &Connection, version: i64) {
    let undo: Vec<(i64, String)> = vec![
        (31, "ALTER TABLE hltb_times DROP COLUMN igdb_checked_at; ALTER TABLE hltb_times DROP COLUMN gog_checked_at;".into()),
        (30, "ALTER TABLE hltb_times DROP COLUMN hltb_id; ALTER TABLE hltb_times DROP COLUMN checked_at;".into()),
        (29, "DROP TABLE pending_match_runs;".into()),
        (28, "DROP INDEX owned_games_appid;".into()),
        (27, "ALTER TABLE sessions DROP COLUMN recovered; ALTER TABLE sessions DROP COLUMN clock_off; ALTER TABLE sessions DROP COLUMN clock_kept; ALTER TABLE unofficial_state DROP COLUMN retry_at; ALTER TABLE unofficial_state DROP COLUMN sign_in_expired; DROP TABLE phone_dismissed;".into()),
        (26, "ALTER TABLE owned_games DROP COLUMN family_shared;".into()),
        (25, "DROP TABLE prefs_wishlist_added;".into()),
        (24, "DROP TABLE wishlist_price_history; DROP TABLE wishlist_prices; DROP TABLE wishlist_price_lows; DROP TABLE itad_matches;".into()),
        (23, "DROP TABLE prefs_length_choice; DELETE FROM set_adopted WHERE list = 'prefs_length_choice';".into()),
        (22, "ALTER TABLE hltb_times DROP COLUMN source;".into()),
        (21, "DROP TABLE game_goals; DELETE FROM set_adopted WHERE list = 'game_goals';".into()),
        (20, "ALTER TABLE shared_games DROP COLUMN minutes; DELETE FROM set_adopted WHERE list = 'shared_minutes';".into()),
        (18, "DROP TABLE shared_games; DELETE FROM set_adopted WHERE list = 'shared_games';".into()),
        (17, "DELETE FROM set_adopted;".into()),
        (
            16,
            "CREATE TABLE store_deltas_old (store_account TEXT NOT NULL, appid TEXT NOT NULL, from_at TEXT NOT NULL, to_at TEXT NOT NULL, store TEXT NOT NULL, minutes REAL NOT NULL, status TEXT NOT NULL, placement TEXT, decided_at TEXT NOT NULL, PRIMARY KEY (store_account, appid, from_at, to_at));
             INSERT INTO store_deltas_old SELECT * FROM store_deltas; DROP TABLE store_deltas; ALTER TABLE store_deltas_old RENAME TO store_deltas;"
                .into(),
        ),
        (
            15,
            "CREATE TABLE lost_play_old (id INTEGER PRIMARY KEY, appid TEXT NOT NULL, start TEXT NOT NULL, noticed TEXT NOT NULL, standing TEXT NOT NULL, closed_at TEXT, chosen TEXT);
             INSERT INTO lost_play_old SELECT * FROM lost_play; DROP TABLE lost_play; ALTER TABLE lost_play_old RENAME TO lost_play;"
                .into(),
        ),
        (14, "DROP INDEX library_snapshot_games_first_listing;".into()),
        (13, "ALTER TABLE library_snapshot_games DROP COLUMN read_at; ALTER TABLE library_snapshot_games DROP COLUMN measured;".into()),
        (12, CHOICE_TABLES.iter().map(|t| format!("DROP TABLE {t};")).collect()),
        (11, "DROP TABLE hidden_rules;".into()),
        (10, "DROP TABLE lost_play;".into()),
        (9, "DROP TABLE removed_play;".into()),
        (6, "DROP INDEX idx_sessions_start; CREATE UNIQUE INDEX idx_sessions_start ON sessions(start);".into()),
        (5, "DROP TABLE event_held;".into()),
        (4, "DROP TABLE set_latest; DROP INDEX event_log_stamp; DROP INDEX event_log_controls; DROP INDEX event_log_basis; ALTER TABLE event_log DROP COLUMN basis;".into()),
        (3, "DROP TABLE set_extras; DROP TABLE set_unapplied;".into()),
        (
            2,
            "CREATE TABLE events (event_id TEXT PRIMARY KEY, schema_version INTEGER, type TEXT, ts_local TEXT, utc_offset_minutes INTEGER, session_id TEXT, game_id TEXT);
             INSERT INTO events VALUES ('e1', 1, 'session_end', 't', 0, 's', 'g');
             CREATE TABLE devices (id TEXT PRIMARY KEY, uuid TEXT NOT NULL, name TEXT NOT NULL, kind TEXT NOT NULL, last_seen TEXT);"
                .into(),
        ),
    ];
    for (step, sql) in undo {
        if version < step {
            conn.execute_batch(&sql).unwrap_or_else(|e| panic!("undo step {step}: {e}"));
        }
    }
    conn.pragma_update(None, "user_version", version).unwrap();
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap()
}

/// What a migrated file must hold compared with the file before it was made old: the same tables, columns,
/// indexes and rows. A column the older shape did not have comes back empty (`hltb_times.source`).
fn assert_same_as_template(conn: &Connection, dir: &Path, from: i64) {
    let template = template_in(dir);
    assert_eq!(user_tables(conn), user_tables(&template), "from version {from}: tables");
    assert_eq!(indexes(conn), indexes(&template), "from version {from}: indexes");
    let (want, got) = (contents(&template), contents(conn));
    for (table, (cols, data)) in &want {
        let (got_cols, got_data) = &got[table];
        assert_eq!(got_cols, cols, "from version {from}: columns of {table}");
        if table == "hltb_times" && from < 31 {
            let kept: Vec<String> = cols.iter().filter(|c| !((from < 22 && *c == "source") || (from < 30 && (*c == "hltb_id" || *c == "checked_at")) || *c == "igdb_checked_at" || *c == "gog_checked_at")).cloned().collect();
            assert_eq!(rows(conn, table, &kept), rows(&template, table, &kept), "from version {from}: {table}");
            continue;
        }
        assert_eq!(got_data.len(), data.len(), "from version {from}: rows of {table}");
        assert!(got_data == data, "from version {from}: {table} differs; first difference {:?}", got_data.iter().zip(data).find(|(a, b)| a != b));
    }
}

#[test]
fn version_29_gains_hltb_cache_columns_and_keeps_existing_times() {
    let dir = scratch("v29_hltb_cache");
    let path = copy_of_template(&dir);
    let conn = Connection::open(&path).unwrap();
    reshape_to(&conn, 29);
    assert!(!columns(&conn, "hltb_times").contains(&"hltb_id".to_string()));
    assert!(!columns(&conn, "hltb_times").contains(&"checked_at".to_string()));
    drop(conn);
    let mut conn = Connection::open(&path).unwrap();
    migrate(&mut conn, &path).unwrap();
    assert_eq!(stored_version(&conn).unwrap(), VERSION);
    let cols = columns(&conn, "hltb_times");
    assert!(cols.contains(&"hltb_id".to_string()) && cols.contains(&"checked_at".to_string()));
    assert_eq!(count(&conn, "hltb_times"), 200);
    conn.execute("UPDATE hltb_times SET hltb_id = 68151, checked_at = '2026-12-22T00:00:00+00:00' WHERE appid = '1000'", []).unwrap();
    let (id, checked): (Option<i64>, Option<String>) = conn.query_row("SELECT hltb_id, checked_at FROM hltb_times WHERE appid = '1000'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((id, checked.as_deref()), (Some(68151), Some("2026-12-22T00:00:00+00:00")));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn version_30_gains_the_igdb_and_gog_dates_and_keeps_existing_times() {
    let dir = scratch("v30_igdb_checked");
    let path = copy_of_template(&dir);
    let conn = Connection::open(&path).unwrap();
    reshape_to(&conn, 30);
    assert!(!columns(&conn, "hltb_times").contains(&"igdb_checked_at".to_string()));
    drop(conn);
    let mut conn = Connection::open(&path).unwrap();
    migrate(&mut conn, &path).unwrap();
    assert_eq!(stored_version(&conn).unwrap(), VERSION);
    assert!(["igdb_checked_at", "gog_checked_at"].iter().all(|c| columns(&conn, "hltb_times").contains(&c.to_string())));
    assert_eq!(count(&conn, "hltb_times"), 200);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn version_24_gains_the_wishlist_day_table_keeps_its_wishlist_and_a_day_can_then_be_saved() {
    let dir = scratch("v24_wishlist_added");
    let path = copy_of_template(&dir);
    let conn = Connection::open(&path).unwrap();
    reshape_to(&conn, 24);
    assert!(!user_tables(&conn).contains("prefs_wishlist_added"));
    drop(conn);
    let mut conn = Connection::open(&path).unwrap();
    migrate(&mut conn, &path).unwrap();
    assert_eq!(stored_version(&conn).unwrap(), VERSION);
    assert!(user_tables(&conn).contains("prefs_wishlist_added"));
    let uuid = repo::current_user(&conn).unwrap();
    let mut prefs = repo::load_prefs(&conn, &uuid).unwrap();
    assert_eq!(prefs.wishlist.len(), 30);
    assert!(prefs.wishlist_added.is_empty());
    assert!(moth_core::wishlist_import::stamp_added(&mut prefs, &Default::default(), "2026-11-28"));
    repo::save_prefs(&conn, &uuid, &prefs).unwrap();
    let again = repo::load_prefs(&conn, &uuid).unwrap();
    assert_eq!(again.wishlist_added.len(), 30);
    assert!(again.wishlist_added.values().all(|d| d == "2026-11-28"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_tables_change_only_together_with_the_version() {
    let dir = scratch("shape");
    let conn = template_in(&dir);
    let shape: Vec<String> = user_tables(&conn).into_iter().map(|t| format!("{t}({})", columns(&conn, &t).join(","))).collect();
    let digest: String = sha2::Sha256::digest(shape.join(";")).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!((VERSION, digest.as_str()), (31, "627e70fc31305132d2f5d22459408768ca08adb755e5f235525616eff9401d4a"), "a table or column changed: add a numbered step, raise VERSION, undo it in reshape_to, then update this pair");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_library_from_0_1_3_opens_with_its_sessions_and_the_labels_a_newer_device_sent() {
    let dir = scratch("from_0_1_3");
    let path = copy_of_template(&dir);
    let conn = Connection::open(&path).unwrap();
    let (start, end) = ("2027-01-01T20:00:00+00:00", "2027-01-01T21:00:00+00:00");
    let id = repo::append_tracked_session(&conn, &repo::TrackedSession { appid: "1001", start, end, minutes: 60.0, flagged: false, note: None, device: None, recovered: true }).unwrap();
    crate::session_events::amend(&conn, id, |a| a.clock_off = Some(moth_core::events::ClockOff { device: "Phone".into(), minutes: 30, seen_by: None })).unwrap();
    reshape_to(&conn, 26);
    drop(conn);
    let conn = crate::db::open(&path).unwrap();
    let sessions = repo::load_sessions(&conn).unwrap();
    assert_eq!(sessions.len(), SESSIONS as usize + 1);
    let labelled: Vec<_> = sessions.iter().filter(|s| s.recovered).map(|s| (s.id, s.clock_off.as_ref().map(|c| c.minutes))).collect();
    assert_eq!(labelled, [(id, Some(30))]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn version_27_gains_the_owned_games_appid_index() {
    let dir = scratch("v27_owned_games_appid");
    let path = copy_of_template(&dir);
    let conn = Connection::open(&path).unwrap();
    reshape_to(&conn, 27);
    assert!(!indexes(&conn).contains("owned_games_appid"));
    drop(conn);
    let mut conn = Connection::open(&path).unwrap();
    migrate(&mut conn, &path).unwrap();
    assert_eq!(stored_version(&conn).unwrap(), VERSION);
    assert!(indexes(&conn).contains("owned_games_appid"));
    let plan: String = conn.query_row("EXPLAIN QUERY PLAN SELECT name FROM owned_games WHERE appid = '1000'", [], |r| r.get(3)).unwrap();
    assert!(plan.contains("owned_games_appid"), "{plan}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn version_28_gains_pending_match_runs_and_backfills_existing_runs() {
    let dir = scratch("v28_pending_match_runs");
    let path = copy_of_template(&dir);
    let conn = Connection::open(&path).unwrap();
    reshape_to(&conn, 28);
    assert!(!user_tables(&conn).contains("pending_match_runs"));
    conn.execute(
        "INSERT INTO pending_matches (key, name, example_cmdline, first_seen, last_seen, minutes_seen, run_start, run_end, run_minutes) VALUES ('/g/Old', 'Old', 'old.exe', '2026-10-14T20:00:00Z', '2026-10-14T20:30:00Z', 90.0, '2026-10-14T20:00:00Z', '2026-10-14T20:30:00Z', 30.0)",
        [],
    )
    .unwrap();
    drop(conn);
    let mut conn = Connection::open(&path).unwrap();
    migrate(&mut conn, &path).unwrap();
    assert_eq!(stored_version(&conn).unwrap(), VERSION);
    assert!(user_tables(&conn).contains("pending_match_runs"));
    let runs = crate::pending_matches::load_all(&conn).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].runs.len(), 1);
    assert_eq!(runs[0].runs[0].minutes, 30.0);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_realistic_file_upgrades_from_every_older_version_and_keeps_every_row() {
    let counts = scratch("counts");
    let template_conn = template_in(&counts);
    assert_eq!(count(&template_conn, "owned_games"), i64::from(GAMES) + 100);
    assert_eq!(count(&template_conn, "sessions"), i64::from(SESSIONS));
    assert!(count(&template_conn, "settings_values") >= 30);
    assert!(count(&template_conn, "event_log") > i64::from(SESSIONS));
    drop(template_conn);
    std::fs::remove_dir_all(&counts).ok();
    for version in 1..VERSION {
        let dir = scratch(&format!("from_{version}"));
        let path = copy_of_template(&dir);
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "synchronous", "OFF").unwrap();
        reshape_to(&conn, version);
        assert_eq!(count(&conn, "owned_games"), i64::from(GAMES) + 100);
        drop(conn);
        let mut conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "synchronous", "OFF").unwrap();
        migrate(&mut conn, &path).unwrap_or_else(|e| panic!("from version {version}: {e:#}"));
        assert_eq!(stored_version(&conn).unwrap(), VERSION, "from version {version}");
        assert_same_as_template(&conn, &dir, version);
        let uuid = repo::current_user(&conn).unwrap();
        let prefs = repo::load_prefs(&conn, &uuid).unwrap();
        assert_eq!((prefs.hours_per_week, prefs.hour_fixes.len(), prefs.completed.len(), prefs.hidden.len(), prefs.wishlist.len(), prefs.manual_times.len()), (12.5, 50, 40, 20, 30, 25), "from version {version}");
        assert!(prefs.length_choice.is_empty(), "from version {version}: no game has a chosen length yet");
        let mut chosen = prefs;
        chosen.length_choice.insert("1001".into(), "extras".into());
        repo::save_prefs(&conn, &uuid, &chosen).unwrap();
        assert_eq!(repo::load_prefs(&conn, &uuid).unwrap().length_choice.get("1001").map(String::as_str), Some("extras"), "from version {version}: a chosen length is kept");
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[test]
fn a_realistic_file_from_before_versions_existed_upgrades_and_keeps_games_sessions_and_lists() {
    let dir = scratch("from_0");
    let path = dir.join("moth.sqlite3");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(BASE_SCHEMA).unwrap();
    conn.execute_batch("INSERT INTO profiles (uuid, display_name, tracking_since) VALUES ('u', 'Mira', '2026-01-01'); INSERT INTO prefs (uuid, hours_per_week, onboarding_done) VALUES ('u', 7.5, 1);").unwrap();
    conn.execute("INSERT INTO linked_accounts VALUES ('u', 'steam', ?1)", [STEAM]).unwrap();
    for i in 0..GAMES {
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES (?1, ?2, ?3, ?4)", params![STEAM, (1000 + i).to_string(), format!("Game {i:03}"), i * 7]).unwrap();
        conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES (?1, '2026-08-01', ?2, ?3)", params![STEAM, (1000 + i).to_string(), i * 7]).unwrap();
    }
    conn.execute("INSERT INTO library_snapshots VALUES (?1, '2026-08-01', 99)", [STEAM]).unwrap();
    for i in 0..200 {
        conn.execute("INSERT INTO hltb_times (appid, main_hours) VALUES (?1, ?2)", params![(1000 + i).to_string(), f64::from(i)]).unwrap();
    }
    for i in 0..SESSIONS {
        let source = if i % 3 == 0 { None } else { Some("manual") };
        conn.execute("INSERT INTO sessions (appid, start, end, minutes, source) VALUES (?1, ?2, ?2, ?3, ?4)", params![(1000 + i % 120).to_string(), start_of(i), f64::from(10 + i % 50), source]).unwrap();
    }
    for i in 0..40 {
        conn.execute("INSERT INTO prefs_completed VALUES ('u', ?1, '2026-05-01')", [(1000 + i).to_string()]).unwrap();
    }
    for i in 40..60 {
        conn.execute("INSERT INTO prefs_hidden VALUES ('u', ?1)", [(1000 + i).to_string()]).unwrap();
    }
    for i in 0..30 {
        conn.execute("INSERT INTO prefs_wishlist VALUES ('u', ?1)", [(5000 + i).to_string()]).unwrap();
    }
    for i in 60..85 {
        conn.execute("INSERT INTO prefs_manual_times VALUES ('u', ?1, ?2)", params![(1000 + i).to_string(), f64::from(i)]).unwrap();
    }
    let sessions_before = rows(&conn, "sessions", &["appid".into(), "start".into(), "end".into(), "minutes".into()]);
    drop(conn);
    let mut conn = Connection::open(&path).unwrap();
    migrate(&mut conn, &path).unwrap();
    assert_eq!(stored_version(&conn).unwrap(), VERSION);
    assert_eq!((count(&conn, "owned_games"), count(&conn, "library_snapshot_games"), count(&conn, "hltb_times")), (i64::from(GAMES), i64::from(GAMES), 200));
    assert_eq!(rows(&conn, "sessions", &["appid".into(), "start".into(), "end".into(), "minutes".into()]), sessions_before);
    assert_eq!(count(&conn, "sessions WHERE event_id IS NULL"), 0, "every session is on the log");
    assert_eq!(count(&conn, "event_log WHERE kind = 'session_recorded'"), i64::from(SESSIONS));
    let prefs = repo::load_prefs(&conn, "u").unwrap();
    assert_eq!((prefs.hours_per_week, prefs.completed.len(), prefs.hidden.len(), prefs.wishlist.len(), prefs.manual_times.len()), (7.5, 40, 20, 30, 25));
    let again = contents(&conn);
    migrate(&mut conn, &path).unwrap();
    assert!(contents(&conn) == again, "a second open changes nothing");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn every_step_run_again_after_it_was_applied_but_before_its_number_was_saved_changes_nothing() {
    for redo_from in 1..=VERSION {
        let dir = scratch(&format!("redo_{redo_from}"));
        let path = copy_of_template(&dir);
        let mut conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", redo_from - 1).unwrap();
        migrate(&mut conn, &path).unwrap_or_else(|e| panic!("redo from step {redo_from}: {e:#}"));
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        assert!(!crate::needs_repair::is_set(&conn), "redo from step {redo_from}: flagged for repair");
        assert_same_as_template(&conn, &dir, VERSION);
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[test]
fn a_step_half_done_without_a_transaction_finishes_on_the_next_open() {
    let dir = scratch("half_13");
    let path = copy_of_template(&dir);
    let conn = Connection::open(&path).unwrap();
    reshape_to(&conn, 12);
    conn.execute_batch("ALTER TABLE library_snapshot_games ADD COLUMN read_at TEXT;").unwrap();
    drop(conn);
    let mut conn = Connection::open(&path).unwrap();
    migrate(&mut conn, &path).unwrap();
    assert_eq!(stored_version(&conn).unwrap(), VERSION);
    assert_same_as_template(&conn, &dir, 12);
    std::fs::remove_dir_all(&dir).ok();
}

/// A failure inside a step that runs in one write (`db::write`): it is made to fail after its first
/// statements, by a trigger the step's later statement runs into.
fn interrupted(name: &str, version: i64, trap: &str, untrap: &str, applied_inside: &str) {
    let dir = scratch(name);
    let path = copy_of_template(&dir);
    let conn = Connection::open(&path).unwrap();
    reshape_to(&conn, version);
    conn.execute_batch(trap).unwrap();
    let before = (contents(&conn), indexes(&conn));
    drop(conn);
    let mut conn = Connection::open(&path).unwrap();
    let failed = migrate(&mut conn, &path);
    assert!(failed.is_err(), "{name}: the trap stops the step");
    assert!(conn.is_autocommit(), "{name}: no write is left open");
    assert_eq!(stored_version(&conn).unwrap(), version, "{name}: the number is not moved");
    assert!(before == (contents(&conn), indexes(&conn)), "{name}: nothing the step did inside its write is kept");
    let half: i64 = conn.query_row(applied_inside, [], |r| r.get(0)).unwrap();
    assert_eq!(half, 0, "{name}: the statement that ran before the failure was rolled back");
    let integrity: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(integrity, "ok");
    drop(conn);
    let mut conn = Connection::open(&path).unwrap();
    conn.execute_batch(untrap).unwrap();
    migrate(&mut conn, &path).unwrap_or_else(|e| panic!("{name}: re-run {e:#}"));
    assert_eq!(stored_version(&conn).unwrap(), VERSION);
    assert_same_as_template(&conn, &dir, version);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_step_that_fails_half_way_rolls_back_whole_and_runs_again_on_the_next_open() {
    interrupted(
        "step_4",
        3,
        "CREATE TRIGGER trap BEFORE UPDATE ON event_log BEGIN SELECT RAISE(ABORT, 'crash'); END;",
        "DROP TRIGGER trap;",
        "SELECT count(*) FROM pragma_table_info('event_log') WHERE name = 'basis'",
    );
    interrupted(
        "step_14",
        13,
        "DELETE FROM library_snapshots WHERE at = '2026-06-01'; CREATE TRIGGER trap BEFORE INSERT ON library_snapshots BEGIN SELECT RAISE(ABORT, 'crash'); END;",
        "DROP TRIGGER trap;",
        "SELECT count(*) FROM sqlite_master WHERE name = 'library_snapshot_games_first_listing'",
    );
    interrupted(
        "step_20",
        19,
        "CREATE TRIGGER trap BEFORE UPDATE ON shared_games BEGIN SELECT RAISE(ABORT, 'crash'); END;",
        "DROP TRIGGER trap;",
        "SELECT count(*) FROM pragma_table_info('shared_games') WHERE name = 'minutes'",
    );
}
