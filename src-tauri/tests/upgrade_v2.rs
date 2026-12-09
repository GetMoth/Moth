//! The upgrade proof (MOTH_V20_SPEC.md Phase 11): a v2-shaped database opens through the startup
//! path (`db::open`, which migrates), then Tonight, Library and Year build with the expected counts.
//! Synthetic only, so it runs in CI; `cutover_smoke_test` does the same on a copy of the real DB.
#[path = "../examples/common/mod.rs"]
mod common;

use rusqlite::Connection;

const SCHEMA: &str = include_str!("../migrations/schema.sql");

const V2_EXTRAS: &str = "
    ALTER TABLE prefs ADD COLUMN display_currency TEXT;
    ALTER TABLE prefs ADD COLUMN yearly_cap REAL;
    ALTER TABLE prefs ADD COLUMN monthly_cap REAL;
    CREATE TABLE prefs_selected (uuid TEXT NOT NULL, appid TEXT NOT NULL, PRIMARY KEY (uuid, appid));
    CREATE TABLE prefs_tags (uuid TEXT NOT NULL, appid TEXT NOT NULL, tag TEXT NOT NULL, PRIMARY KEY (uuid, appid, tag));
    CREATE TABLE prefs_ratings (uuid TEXT NOT NULL, appid TEXT NOT NULL, rating INTEGER NOT NULL);
    CREATE TABLE goals (id TEXT PRIMARY KEY, uuid TEXT NOT NULL, type TEXT NOT NULL, target REAL NOT NULL);
    CREATE TABLE settings_toggles (uuid TEXT NOT NULL, key TEXT NOT NULL, enabled INTEGER NOT NULL, PRIMARY KEY (uuid, key));
    INSERT INTO profiles (uuid, display_name, tracking_since) VALUES ('u', 'Mira', '2026-01-01');
    INSERT INTO prefs (uuid, onboarding_done, yearly_cap) VALUES ('u', 1, 500);
    INSERT INTO linked_accounts VALUES ('u', 'steam', '76561198000000000');
    INSERT INTO owned_games (store_account, appid, name, playtime_minutes, installed) VALUES ('76561198000000000', '1', 'Hades', 600, 1), ('76561198000000000', '2', 'Celeste', 300, 0), ('76561198000000000', '3', 'Hollow Knight', 0, 0);
    INSERT INTO prefs_selected VALUES ('u', '2'), ('u', '1');
    INSERT INTO prefs_tags VALUES ('u', '1', 'Couch');
    INSERT INTO prefs_ratings VALUES ('u', '1', 5);
    INSERT INTO goals VALUES ('g', 'u', 'games_finished', 12);
    INSERT INTO settings_toggles VALUES ('u', 'track_auto', 1);
    INSERT INTO sessions (appid, start, end, minutes, source) VALUES
        ('1', '2026-09-01T20:00:00+02:00', '2026-09-01T21:30:00+02:00', 90, NULL),
        ('1', '2026-09-03T20:00:00+02:00', '2026-09-03T21:00:00+02:00', 60, 'manual'),
        ('2', '2026-09-05T19:00:00+02:00', '2026-09-05T19:45:00+02:00', 45, 'recovered');
";

fn v2_db(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("moth.sqlite3");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(SCHEMA).unwrap();
    conn.execute_batch(V2_EXTRAS).unwrap();
    path
}

fn tables(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
}

#[test]
fn a_v2_database_upgrades_on_open_and_every_main_view_builds() {
    let dir = std::env::temp_dir().join(format!("moth-upgrade-v2-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let path = v2_db(&dir);

    let conn = moth_lib::db::open(&path).unwrap();
    let names = tables(&conn);
    for want in ["prefs_queue", "shelves", "settings_values", "account", "live_state"] {
        assert!(names.iter().any(|n| n == want), "missing v20 table {want}");
    }
    for gone in ["prefs_selected", "prefs_tags", "prefs_ratings", "goals"] {
        assert!(!names.iter().any(|n| n == gone), "{gone} should have been migrated away");
    }

    let backups: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().contains(".pre-v20-")).collect();
    assert_eq!(backups.len(), 1, "exactly one pre-v20 backup");
    let old = Connection::open(backups[0].path()).unwrap();
    assert!(tables(&old).iter().any(|n| n == "prefs_ratings"), "the backup is the v2 shape");
    assert!(dir.join(format!("{}.json", moth_lib::schema_v20::EXPORT_FILE_STEM)).exists());

    let counts = common::build_all_views(&conn, &dir).unwrap();
    assert_eq!(counts.sessions, 3);
    assert_eq!(counts.library_total, 3);
    assert_eq!(counts.library_tiles, 3);
    assert!(!counts.tonight_title.is_empty() && !counts.year_hours_label.is_empty());

    drop(conn);
    drop(moth_lib::db::open(&path).unwrap());
    let again = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().contains(".pre-v20-")).count();
    assert_eq!(again, 1, "re-open must not make another backup");
    std::fs::remove_dir_all(&dir).ok();
}
