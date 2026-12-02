use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::types::ValueRef;
use rusqlite::{params, Connection};
use serde_json::{json, Map, Value};

pub const REMOVED_TABLES: [&str; 10] = [
    "session_moods",
    "pending_checkins",
    "prefs_ratings",
    "prefs_notes",
    "prefs_list_prices",
    "prefs_full_prices",
    "purchases",
    "goals",
    "prefs_pinned_views",
    "prefs_dismissed_suggestions",
];
pub const REMOVED_PREFS_COLUMNS: [&str; 3] = ["display_currency", "yearly_cap", "monthly_cap"];
/// v2 Settings switches with no v20 equivalent.
const OBSOLETE_TOGGLES: [&str; 10] = [
    "track_idle_stop",
    "track_ignore_short",
    "track_count_emulators",
    "notify_price_drops",
    "notify_sync_problems",
    "notify_season_reminders",
    "notify_personal_records",
    "compact_cards",
    "share_spend",
    // Phase 12e: replaced by `offer_crash_reports`; it only ever recorded a choice.
    "share_anonymous_usage",
];
const LEGACY_ACCOUNT_COLUMNS: [&str; 6] = ["name", "email", "signed_in", "plan", "sync_on", "last_sync"];
pub const EXPORT_FILE_STEM: &str = "removed-features-export-2026";

pub(crate) const NEW_TABLES: &str = "
CREATE TABLE IF NOT EXISTS prefs_queue (uuid TEXT NOT NULL, appid TEXT NOT NULL, position INTEGER NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS prefs_dropped (uuid TEXT NOT NULL, appid TEXT NOT NULL, dropped_at TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS shelves (id INTEGER PRIMARY KEY AUTOINCREMENT, uuid TEXT NOT NULL, name TEXT NOT NULL, UNIQUE (uuid, name));
CREATE TABLE IF NOT EXISTS shelf_games (shelf_id INTEGER NOT NULL REFERENCES shelves(id) ON DELETE CASCADE, appid TEXT NOT NULL, PRIMARY KEY (shelf_id, appid));
CREATE TABLE IF NOT EXISTS plan_pins (uuid TEXT NOT NULL, appid TEXT NOT NULL, lane INTEGER NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS plan_due (uuid TEXT NOT NULL, appid TEXT NOT NULL, due TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS game_goals (uuid TEXT NOT NULL, appid TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS wishlist_prices (appid TEXT NOT NULL, shop TEXT NOT NULL, amount_cents INTEGER NOT NULL, currency TEXT NOT NULL, regular_cents INTEGER, cut INTEGER, url TEXT, matched_title TEXT, checked_at TEXT NOT NULL, PRIMARY KEY (appid, shop));
CREATE TABLE IF NOT EXISTS wishlist_price_lows (appid TEXT PRIMARY KEY, amount_cents INTEGER NOT NULL, currency TEXT NOT NULL, checked_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS itad_matches (appid TEXT PRIMARY KEY, itad_id TEXT, matched_title TEXT, source TEXT NOT NULL, matched_at TEXT NOT NULL, checked_at TEXT, history_checked_at TEXT);
CREATE TABLE IF NOT EXISTS wishlist_price_history (appid TEXT NOT NULL, shop TEXT NOT NULL, ts TEXT NOT NULL, amount_cents INTEGER, currency TEXT, cut INTEGER, PRIMARY KEY (appid, shop, ts));
CREATE TABLE IF NOT EXISTS prefs_length_choice (uuid TEXT NOT NULL, appid TEXT NOT NULL, length TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS saved_views (uuid TEXT NOT NULL, id TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (uuid, id));
CREATE TABLE IF NOT EXISTS plan_due_release (uuid TEXT NOT NULL, appid TEXT NOT NULL, release_appid TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS plan_due_moved (uuid TEXT NOT NULL, appid TEXT NOT NULL, release_appid TEXT NOT NULL, from_day TEXT NOT NULL, to_day TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS plan_reminders (uuid TEXT NOT NULL, day TEXT NOT NULL, appid TEXT NOT NULL, PRIMARY KEY (uuid, day));
CREATE TABLE IF NOT EXISTS game_identity (appid TEXT PRIMARY KEY, canonical_id TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS prefs_ownership (uuid TEXT NOT NULL, appid TEXT NOT NULL, kind TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS prefs_hour_fixes (uuid TEXT NOT NULL, appid TEXT NOT NULL, hours REAL NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS recon_ignored (uuid TEXT NOT NULL, appid TEXT NOT NULL, store TEXT NOT NULL, store_minutes INTEGER NOT NULL, PRIMARY KEY (uuid, appid, store));
CREATE TABLE IF NOT EXISTS inbox_dismissed (uuid TEXT NOT NULL, key TEXT NOT NULL, dismissed_at TEXT NOT NULL, PRIMARY KEY (uuid, key));
CREATE TABLE IF NOT EXISTS settings_values (uuid TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY (uuid, key));
CREATE TABLE IF NOT EXISTS account (uuid TEXT PRIMARY KEY, handle TEXT);
CREATE TABLE IF NOT EXISTS game_launchers (appid TEXT PRIMARY KEY, launcher TEXT NOT NULL, launch_ref TEXT NOT NULL, runner TEXT);
CREATE TABLE IF NOT EXISTS live_state (uuid TEXT PRIMARY KEY, state TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS moth_ran_days (uuid TEXT NOT NULL, day TEXT NOT NULL, PRIMARY KEY (uuid, day));
CREATE TABLE IF NOT EXISTS imported_hours (uuid TEXT NOT NULL, appid TEXT NOT NULL, hours REAL NOT NULL, source TEXT NOT NULL, imported_at TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS store_deltas (store_account TEXT NOT NULL, appid TEXT NOT NULL, from_at TEXT NOT NULL, to_at TEXT NOT NULL, store TEXT NOT NULL, minutes REAL NOT NULL, status TEXT NOT NULL, placement TEXT, decided_at TEXT NOT NULL, PRIMARY KEY (store_account, appid, from_at, to_at));
CREATE TABLE IF NOT EXISTS pending_matches (key TEXT PRIMARY KEY, name TEXT NOT NULL, example_cmdline TEXT NOT NULL, first_seen TEXT NOT NULL, last_seen TEXT NOT NULL, minutes_seen REAL NOT NULL, run_start TEXT NOT NULL, run_end TEXT NOT NULL, run_minutes REAL NOT NULL);
CREATE TABLE IF NOT EXISTS ignored_processes (key TEXT PRIMARY KEY, ignored_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS choice_questions (id TEXT PRIMARY KEY, kind TEXT NOT NULL, question TEXT NOT NULL, context TEXT NOT NULL, raised_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS auto_choices (id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, text TEXT NOT NULL, undo TEXT, decided_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS placement_kept (key TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS stream_kept (key TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS psn_cap_answers (basis TEXT PRIMARY KEY, choice TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS csv_settled (key TEXT PRIMARY KEY, choice TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS launcher_wrote (appid TEXT NOT NULL, place TEXT NOT NULL, path TEXT NOT NULL, PRIMARY KEY (appid, place));
CREATE TABLE IF NOT EXISTS launcher_kept (appid TEXT NOT NULL, place TEXT NOT NULL, path TEXT NOT NULL, PRIMARY KEY (appid, place, path));
CREATE TABLE IF NOT EXISTS folder_settled (key TEXT PRIMARY KEY, choice TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS choice_rules (kind TEXT NOT NULL, scope TEXT NOT NULL, choice TEXT NOT NULL, decided_at TEXT NOT NULL, PRIMARY KEY (kind, scope));
CREATE TABLE IF NOT EXISTS store_sync (store TEXT PRIMARY KEY, last_sync_at TEXT, last_error TEXT);
CREATE TABLE IF NOT EXISTS game_kinds (appid TEXT PRIMARY KEY, kind TEXT NOT NULL, reason TEXT NOT NULL DEFAULT '', source TEXT NOT NULL, confidence TEXT NOT NULL, parent TEXT, meta TEXT NOT NULL DEFAULT '', decided_at TEXT NOT NULL, announced INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS prefs_finished_before_moth (uuid TEXT NOT NULL, appid TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS prefs_kind_choice (uuid TEXT NOT NULL, appid TEXT NOT NULL, choice TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS fill_hours_dismissed (appid TEXT PRIMARY KEY, dismissed_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS prefs_wishlist_origin (uuid TEXT NOT NULL, appid TEXT NOT NULL, origin TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS prefs_wishlist_added (uuid TEXT NOT NULL, appid TEXT NOT NULL, added TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS prefs_wishlist_dismissed (uuid TEXT NOT NULL, appid TEXT NOT NULL, PRIMARY KEY (uuid, appid));
CREATE TABLE IF NOT EXISTS rewind_saved (uuid TEXT NOT NULL, scope_key TEXT NOT NULL, saved_at TEXT NOT NULL, json TEXT NOT NULL, PRIMARY KEY (uuid, scope_key));
";

/// Brings any database up to the v20 schema. Idempotent: safe on every open.
/// `export_dir` is where removed features' data is written before it's
/// dropped; `None` (in-memory test databases) refuses to drop real data.
pub fn migrate(conn: &mut Connection, export_dir: Option<&Path>) -> Result<()> {
    let removed = removed_data_present(conn)?;
    if removed.has_any() && export_dir.is_none() {
        anyhow::bail!("removed-feature tables exist but there is no directory to export them to");
    }
    if needs_backup(conn, &removed)? {
        backup_before_migration(conn, "pre-v20")?;
    }
    conn.execute_batch(NEW_TABLES)?;
    if !legacy_account_columns(conn)?.is_empty() {
        backup_before_migration(conn, "pre-account-drop")?;
    }
    if removed.has_any() {
        write_export(conn, export_dir.expect("checked above"), &removed)?;
    }

    crate::db::write(conn, |tx| {
    ensure_session_columns(tx)?;
    for column in legacy_account_columns(tx)? {
        tx.execute_batch(&format!("ALTER TABLE account DROP COLUMN {column}"))?;
    }
    if table_exists(tx, "first_run_state")? && column_names(tx, "first_run_state")?.iter().any(|c| c == "account") {
        tx.execute_batch("ALTER TABLE first_run_state DROP COLUMN account")?;
    }
    if table_exists(tx, "prefs_selected")? {
        tx.execute_batch(
            "INSERT OR IGNORE INTO prefs_queue (uuid, appid, position)
               SELECT uuid, appid, (SELECT count(*) FROM prefs_selected p2 WHERE p2.uuid = p1.uuid AND p2.rowid < p1.rowid)
               FROM prefs_selected p1;
             DROP TABLE prefs_selected;",
        )?;
    }
    if table_exists(tx, "prefs_tags")? {
        tx.execute_batch(
            "INSERT OR IGNORE INTO shelves (uuid, name) SELECT DISTINCT uuid, tag FROM prefs_tags;
             INSERT OR IGNORE INTO shelf_games (shelf_id, appid)
               SELECT s.id, t.appid FROM prefs_tags t JOIN shelves s ON s.uuid = t.uuid AND s.name = t.tag;
             DROP TABLE prefs_tags;",
        )?;
    }
    if table_exists(tx, "settings_toggles")? {
        tx.execute("UPDATE OR IGNORE settings_toggles SET key = 'detect_games' WHERE key = 'track_auto'", [])?;
        tx.execute(
            &format!("DELETE FROM settings_toggles WHERE key IN ({})", OBSOLETE_TOGGLES.map(|k| format!("'{k}'")).join(", ")),
            [],
        )?;
    }
    for table in &removed.tables {
        tx.execute_batch(&format!("DROP TABLE {table}"))?;
    }
    for column in &removed.prefs_columns {
        tx.execute_batch(&format!("ALTER TABLE prefs DROP COLUMN {column}"))?;
    }
    Ok(())
    })
}

fn needs_backup(conn: &Connection, removed: &RemovedData) -> Result<bool> {
    if removed.has_any() || table_exists(conn, "prefs_selected")? || table_exists(conn, "prefs_tags")? {
        return Ok(true);
    }
    if table_exists(conn, "sessions")? && !column_names(conn, "sessions")?.iter().any(|c| c == "kind") {
        let n: i64 = conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0))?;
        return Ok(n > 0);
    }
    Ok(false)
}

fn legacy_account_columns(conn: &Connection) -> Result<Vec<&'static str>> {
    let existing = column_names(conn, "account")?;
    Ok(LEGACY_ACCOUNT_COLUMNS.into_iter().filter(|c| existing.iter().any(|e| e == c)).collect())
}

fn backup_path_tagged(db: &Path, tag: &str, stamp: &str) -> PathBuf {
    let name = db.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "moth.sqlite3".into());
    let first = db.with_file_name(format!("{name}.{tag}-{stamp}"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| db.with_file_name(format!("{name}.{tag}-{stamp}-{n}"))).find(|p| !p.exists()).expect("unbounded range")
}

/// Copies the whole database (WAL contents included) next to itself before
/// anything destructive runs. In-memory databases have no file to protect.
pub(crate) fn backup_before_migration(conn: &Connection, tag: &str) -> Result<()> {
    let Some(db) = conn.path().filter(|p| !p.is_empty()).map(PathBuf::from) else {
        return Ok(());
    };
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    backup_before_migration_to(conn, &backup_path_tagged(&db, tag, &stamp))
}

pub(crate) fn backup_before_migration_to(conn: &Connection, target: &Path) -> Result<()> {
    anyhow::ensure!(!target.exists(), "backup target {} already exists; refusing to overwrite it", target.display());
    let target_str = target.to_str().context("backup path is not valid UTF-8")?;
    conn.execute("VACUUM INTO ?1", params![target_str])
        .with_context(|| format!("backing up the database to {} before the v20 migration; migration aborted", target.display()))?;
    Ok(())
}

pub fn export_path_for(dir: &Path) -> PathBuf {
    let first = dir.join(format!("{EXPORT_FILE_STEM}.json"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| dir.join(format!("{EXPORT_FILE_STEM}-{n}.json"))).find(|p| !p.exists()).expect("unbounded range")
}

struct RemovedData {
    tables: Vec<&'static str>,
    prefs_columns: Vec<&'static str>,
}

impl RemovedData {
    fn has_any(&self) -> bool {
        !self.tables.is_empty() || !self.prefs_columns.is_empty()
    }
}

fn removed_data_present(conn: &Connection) -> Result<RemovedData> {
    let mut tables = vec![];
    for t in REMOVED_TABLES {
        if table_exists(conn, t)? {
            tables.push(t);
        }
    }
    let existing = column_names(conn, "prefs")?;
    let prefs_columns = REMOVED_PREFS_COLUMNS.into_iter().filter(|c| existing.iter().any(|e| e == c)).collect();
    Ok(RemovedData { tables, prefs_columns })
}

fn write_export(conn: &Connection, dir: &Path, removed: &RemovedData) -> Result<()> {
    let mut tables = Map::new();
    for t in &removed.tables {
        tables.insert(t.to_string(), Value::Array(dump_rows(conn, &format!("SELECT * FROM {t}"))?));
    }
    let prefs = if removed.prefs_columns.is_empty() {
        vec![]
    } else {
        dump_rows(conn, &format!("SELECT uuid, {} FROM prefs", removed.prefs_columns.join(", ")))?
    };
    let doc = json!({
        "exported_at": chrono::Local::now().to_rfc3339(),
        "why": "Moth v20 removed moods, ratings, notes, money and the old goals. This is everything those features stored, written once before their tables were dropped.",
        "tables": tables,
        "prefs": prefs,
    });
    let path = export_path_for(dir);
    let file = std::fs::File::create(&path).with_context(|| format!("creating {}", path.display()))?;
    serde_json::to_writer_pretty(&file, &doc)?;
    file.sync_all()?;
    Ok(())
}

fn dump_rows(conn: &Connection, sql: &str) -> Result<Vec<Value>> {
    let mut stmt = conn.prepare(sql)?;
    let names: Vec<String> = stmt.column_names().into_iter().map(String::from).collect();
    let mut rows = stmt.query([])?;
    let mut out = vec![];
    while let Some(row) = rows.next()? {
        let mut obj = Map::new();
        for (i, name) in names.iter().enumerate() {
            obj.insert(name.clone(), value_json(row.get_ref(i)?));
        }
        out.push(Value::Object(obj));
    }
    Ok(out)
}

fn value_json(v: ValueRef) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
        ValueRef::Blob(b) => json!(b),
    }
}

fn ensure_session_columns(conn: &Connection) -> Result<()> {
    let cols = column_names(conn, "sessions")?;
    if !cols.iter().any(|c| c == "device") {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN device TEXT")?;
    }
    if !cols.iter().any(|c| c == "kind") {
        conn.execute_batch(
            "ALTER TABLE sessions ADD COLUMN kind TEXT NOT NULL DEFAULT 'auto';
             UPDATE sessions SET kind = CASE WHEN source = 'recovered' THEN 'untracked' ELSE 'manual' END WHERE source IS NOT NULL;",
        )?;
    }
    Ok(())
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool> {
    let n: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", params![name], |r| r.get(0))?;
    Ok(n > 0)
}

fn column_names(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = stmt.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V2_TABLES: &str = "
        CREATE TABLE prefs (uuid TEXT PRIMARY KEY, hours_per_week REAL, display_currency TEXT, yearly_cap REAL, monthly_cap REAL);
        CREATE TABLE sessions (id INTEGER PRIMARY KEY, appid TEXT, start TEXT, end TEXT, minutes REAL, source TEXT);
        CREATE TABLE settings_toggles (uuid TEXT NOT NULL, key TEXT NOT NULL, enabled INTEGER NOT NULL, PRIMARY KEY (uuid, key));
        CREATE TABLE prefs_selected (uuid TEXT NOT NULL, appid TEXT NOT NULL, PRIMARY KEY (uuid, appid));
        CREATE TABLE prefs_tags (uuid TEXT NOT NULL, appid TEXT NOT NULL, tag TEXT NOT NULL, PRIMARY KEY (uuid, appid, tag));
        CREATE TABLE prefs_ratings (uuid TEXT NOT NULL, appid TEXT NOT NULL, rating INTEGER NOT NULL);
        CREATE TABLE goals (id TEXT PRIMARY KEY, uuid TEXT NOT NULL, type TEXT NOT NULL, target REAL NOT NULL);
        INSERT INTO prefs VALUES ('u', 10, 'EUR', 500, 50);
        INSERT INTO sessions (appid, start, minutes, source) VALUES ('1', 'a', 60, NULL), ('1', 'b', 30, 'manual'), ('1', 'c', 30, 'recovered');
        INSERT INTO settings_toggles VALUES ('u', 'track_auto', 0), ('u', 'share_spend', 1), ('u', 'reduce_motion', 1);
        INSERT INTO prefs_selected VALUES ('u', 'zeta'), ('u', 'alpha'), ('u', 'mid');
        INSERT INTO prefs_tags VALUES ('u', '1', 'Couch'), ('u', '2', 'Couch'), ('u', '2', 'Short');
        INSERT INTO prefs_ratings VALUES ('u', '1', 5);
        INSERT INTO goals VALUES ('g1', 'u', 'games_finished', 12);
    ";

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth_schema_v20_{name}_{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn v2_db(dir: &Path) -> Connection {
        let conn = Connection::open(dir.join("moth.sqlite3")).unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        conn.execute_batch(V2_TABLES).unwrap();
        conn
    }

    fn strings(conn: &Connection, sql: &str) -> Vec<String> {
        conn.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    #[test]
    fn migrate_exports_then_drops_removed_data() {
        let dir = scratch_dir("export");
        let mut conn = v2_db(&dir);
        migrate(&mut conn, Some(&dir)).unwrap();

        let doc: Value = serde_json::from_slice(&std::fs::read(dir.join(format!("{EXPORT_FILE_STEM}.json"))).unwrap()).unwrap();
        assert_eq!(doc["tables"]["prefs_ratings"][0]["rating"], 5);
        assert_eq!(doc["tables"]["goals"][0]["target"], 12.0);
        assert_eq!(doc["prefs"][0]["yearly_cap"], 500.0);
        assert!(!table_exists(&conn, "prefs_ratings").unwrap());
        assert!(!table_exists(&conn, "goals").unwrap());
        assert!(!column_names(&conn, "prefs").unwrap().iter().any(|c| c == "yearly_cap"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrate_keeps_queue_order_and_turns_tags_into_shelves() {
        let dir = scratch_dir("queue");
        let mut conn = v2_db(&dir);
        migrate(&mut conn, Some(&dir)).unwrap();

        assert_eq!(strings(&conn, "SELECT appid FROM prefs_queue WHERE uuid = 'u' ORDER BY position"), ["zeta", "alpha", "mid"]);
        assert_eq!(strings(&conn, "SELECT name FROM shelves ORDER BY name"), ["Couch", "Short"]);
        assert_eq!(
            strings(&conn, "SELECT s.name || ':' || g.appid FROM shelf_games g JOIN shelves s ON s.id = g.shelf_id ORDER BY 1"),
            ["Couch:1", "Couch:2", "Short:2"]
        );
        assert!(!table_exists(&conn, "prefs_selected").unwrap());
        assert!(!table_exists(&conn, "prefs_tags").unwrap());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrate_backfills_session_kind_and_renames_settings() {
        let dir = scratch_dir("kinds");
        let mut conn = v2_db(&dir);
        migrate(&mut conn, Some(&dir)).unwrap();

        assert_eq!(strings(&conn, "SELECT kind FROM sessions ORDER BY start"), ["auto", "manual", "untracked"]);
        assert_eq!(strings(&conn, "SELECT key FROM settings_toggles ORDER BY key"), ["detect_games", "reduce_motion"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrate_twice_writes_one_export_and_changes_nothing() {
        let dir = scratch_dir("twice");
        let mut conn = v2_db(&dir);
        migrate(&mut conn, Some(&dir)).unwrap();
        migrate(&mut conn, Some(&dir)).unwrap();

        assert!(dir.join(format!("{EXPORT_FILE_STEM}.json")).exists());
        assert!(!dir.join(format!("{EXPORT_FILE_STEM}-2.json")).exists());
        assert_eq!(strings(&conn, "SELECT appid FROM prefs_queue ORDER BY position"), ["zeta", "alpha", "mid"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrate_refuses_to_drop_data_with_nowhere_to_export_it() {
        let dir = scratch_dir("nowhere");
        let mut conn = v2_db(&dir);
        assert!(migrate(&mut conn, None).is_err());
        assert!(table_exists(&conn, "prefs_ratings").unwrap());
        std::fs::remove_dir_all(&dir).ok();
    }

    fn backups(dir: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.file_name().unwrap().to_string_lossy().contains(".pre-v20-"))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn migrate_backs_up_the_database_first_and_the_backup_holds_the_old_tables() {
        let dir = scratch_dir("backup");
        let mut conn = v2_db(&dir);
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.execute("INSERT INTO sessions (appid, start, minutes, source) VALUES ('9', 'wal-row', 5, NULL)", []).unwrap();
        migrate(&mut conn, Some(&dir)).unwrap();

        let found = backups(&dir);
        assert_eq!(found.len(), 1);
        let old = Connection::open(&found[0]).unwrap();
        assert!(table_exists(&old, "prefs_ratings").unwrap());
        assert!(table_exists(&old, "prefs_selected").unwrap());
        let n: i64 = old.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 4);

        migrate(&mut conn, Some(&dir)).unwrap();
        assert_eq!(backups(&dir).len(), 1, "an up-to-date database is not backed up again");
        std::fs::remove_dir_all(&dir).ok();
    }

    const OLD_ACCOUNT: &str = "
        CREATE TABLE account (uuid TEXT PRIMARY KEY, handle TEXT, name TEXT, email TEXT, signed_in INTEGER NOT NULL DEFAULT 0, plan TEXT NOT NULL DEFAULT 'free', sync_on INTEGER NOT NULL DEFAULT 0, last_sync TEXT);
        INSERT INTO account VALUES ('u1', 'mira', 'Mira', 'm@x.io', 1, 'supporter', 1, '2026-01-01');
    ";

    fn account_backups(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.file_name().unwrap().to_string_lossy().contains(".pre-account-drop-")).collect()
    }

    #[test]
    fn legacy_account_columns_are_dropped_keeping_uuid_and_handle_after_a_backup() {
        let dir = scratch_dir("account_drop");
        let mut conn = v2_db(&dir);
        conn.execute_batch(OLD_ACCOUNT).unwrap();
        migrate(&mut conn, Some(&dir)).unwrap();

        assert_eq!(column_names(&conn, "account").unwrap(), ["uuid", "handle"]);
        let row: (String, String) = conn.query_row("SELECT uuid, handle FROM account", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(row, ("u1".into(), "mira".into()));
        let found = account_backups(&dir);
        assert_eq!(found.len(), 1);
        let old = Connection::open(&found[0]).unwrap();
        let email: String = old.query_row("SELECT email FROM account", [], |r| r.get(0)).unwrap();
        assert_eq!(email, "m@x.io");

        migrate(&mut conn, Some(&dir)).unwrap();
        assert_eq!(account_backups(&dir).len(), 1, "a second open is a no-op");
        assert_eq!(column_names(&conn, "account").unwrap(), ["uuid", "handle"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_fresh_database_gets_the_two_column_account_table_and_no_backup() {
        let dir = scratch_dir("account_fresh");
        let mut conn = v2_db(&dir);
        migrate(&mut conn, Some(&dir)).unwrap();
        assert_eq!(column_names(&conn, "account").unwrap(), ["uuid", "handle"]);
        assert!(account_backups(&dir).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn backup_path_never_overwrites() {
        let dir = scratch_dir("backup_paths");
        let db = dir.join("moth.sqlite3");
        std::fs::write(dir.join("moth.sqlite3.pre-v20-T"), "keep").unwrap();
        assert_eq!(backup_path_tagged(&db, "pre-v20", "T"), dir.join("moth.sqlite3.pre-v20-T-2"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrate_aborts_untouched_when_the_backup_cannot_be_made() {
        let dir = scratch_dir("backup_fail");
        let conn = v2_db(&dir);
        conn.execute("INSERT INTO sessions (appid, start, minutes, source) VALUES ('9', 'x', 5, NULL)", []).unwrap();
        let blocked = dir.join("moth.sqlite3.pre-v20-occupied");
        std::fs::write(&blocked, "occupied").unwrap();
        let err = backup_before_migration_to(&conn, &blocked);
        assert!(err.is_err());
        assert_eq!(std::fs::read_to_string(&blocked).unwrap(), "occupied");
        assert!(table_exists(&conn, "prefs_ratings").unwrap());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrate_handles_the_real_old_prefs_shape() {
        let dir = scratch_dir("real_prefs");
        let mut conn = Connection::open(dir.join("moth.sqlite3")).unwrap();
        conn.execute_batch(
            "CREATE TABLE prefs (uuid TEXT PRIMARY KEY, hours_per_week REAL, goal TEXT, sort_order TEXT, milestones_seen_at TEXT,
                display_currency TEXT, plan_slots TEXT, tracking_since TEXT, yearly_cap REAL, monthly_cap REAL,
                onboarding_done INTEGER NOT NULL DEFAULT 1, week_start TEXT NOT NULL DEFAULT 'monday');
             CREATE TABLE sessions (id INTEGER PRIMARY KEY, appid TEXT, start TEXT, end TEXT, minutes REAL, source TEXT);
             CREATE TABLE settings_toggles (uuid TEXT NOT NULL, key TEXT NOT NULL, enabled INTEGER NOT NULL, PRIMARY KEY (uuid, key));
             INSERT INTO prefs VALUES ('u', 7, 'finish', 'recent', '2026-01-01', 'USD', '[1,2]', '2025-05-05', 300, 30, 1, 'sunday');
             INSERT INTO sessions (appid, start, minutes, source) VALUES ('1', 'a', 60, NULL);",
        )
        .unwrap();
        migrate(&mut conn, Some(&dir)).unwrap();

        let cols = column_names(&conn, "prefs").unwrap();
        assert_eq!(cols, ["uuid", "hours_per_week", "goal", "sort_order", "milestones_seen_at", "plan_slots", "tracking_since", "onboarding_done", "week_start"]);
        let row: (f64, String, String) =
            conn.query_row("SELECT hours_per_week, plan_slots, week_start FROM prefs WHERE uuid = 'u'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(row, (7.0, "[1,2]".to_string(), "sunday".to_string()));
        let doc: Value = serde_json::from_slice(&std::fs::read(dir.join(format!("{EXPORT_FILE_STEM}.json"))).unwrap()).unwrap();
        assert_eq!(doc["prefs"][0]["display_currency"], "USD");
        assert_eq!(backups(&dir).len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrating_a_database_from_before_the_finished_before_moth_table_keeps_every_finish() {
        let dir = scratch_dir("before_moth");
        let mut conn = Connection::open(dir.join("moth.sqlite3")).unwrap();
        conn.execute_batch(include_str!("../migrations/schema.sql")).unwrap();
        conn.execute_batch("INSERT INTO profiles (uuid, tracking_since) VALUES ('u', '2026-01-01'); INSERT INTO prefs_completed (uuid, appid, completed_at) VALUES ('u', '1', '2026-03-01');").unwrap();
        assert!(!table_exists(&conn, "prefs_finished_before_moth").unwrap());
        migrate(&mut conn, Some(&dir)).unwrap();
        migrate(&mut conn, Some(&dir)).unwrap();
        assert!(table_exists(&conn, "prefs_finished_before_moth").unwrap());
        assert_eq!(strings(&conn, "SELECT completed_at FROM prefs_completed WHERE uuid = 'u'"), ["2026-03-01"]);
        assert!(strings(&conn, "SELECT appid FROM prefs_finished_before_moth").is_empty());
        conn.execute("INSERT INTO prefs_finished_before_moth (uuid, appid) VALUES ('u', '1')", []).unwrap();
        assert_eq!(strings(&conn, "SELECT appid FROM prefs_finished_before_moth"), ["1"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrating_a_database_from_before_the_wishlist_sources_adds_the_tables_and_keeps_the_wishlist() {
        let dir = scratch_dir("wishlist_origin");
        let mut conn = Connection::open(dir.join("moth.sqlite3")).unwrap();
        conn.execute_batch(include_str!("../migrations/schema.sql")).unwrap();
        conn.execute_batch("INSERT INTO profiles (uuid, tracking_since) VALUES ('u', '2026-01-01'); INSERT INTO prefs_wishlist (uuid, appid) VALUES ('u', '570');").unwrap();
        assert!(!table_exists(&conn, "prefs_wishlist_origin").unwrap());
        migrate(&mut conn, Some(&dir)).unwrap();
        migrate(&mut conn, Some(&dir)).unwrap();
        assert!(table_exists(&conn, "prefs_wishlist_origin").unwrap() && table_exists(&conn, "prefs_wishlist_dismissed").unwrap());
        assert_eq!(strings(&conn, "SELECT appid FROM prefs_wishlist WHERE uuid = 'u'"), ["570"]);
        assert!(strings(&conn, "SELECT appid FROM prefs_wishlist_origin").is_empty() && strings(&conn, "SELECT appid FROM prefs_wishlist_dismissed").is_empty());
        conn.execute("INSERT INTO prefs_wishlist_origin (uuid, appid, origin) VALUES ('u', '570', 'steam')", []).unwrap();
        assert_eq!(strings(&conn, "SELECT origin FROM prefs_wishlist_origin"), ["steam"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn migrating_a_database_from_before_saved_rewinds_adds_the_table_and_changes_nothing_else() {
        let dir = scratch_dir("rewind_saved");
        let mut conn = Connection::open(dir.join("moth.sqlite3")).unwrap();
        conn.execute_batch(include_str!("../migrations/schema.sql")).unwrap();
        conn.execute_batch("INSERT INTO profiles (uuid, tracking_since) VALUES ('u', '2026-01-01'); INSERT INTO prefs_wishlist (uuid, appid) VALUES ('u', '570');").unwrap();
        assert!(!table_exists(&conn, "rewind_saved").unwrap());
        migrate(&mut conn, Some(&dir)).unwrap();
        conn.execute("INSERT INTO rewind_saved (uuid, scope_key, saved_at, json) VALUES ('u', 'month:2026-09', '2026-10-01T00:00:00+00:00', '{}')", []).unwrap();
        migrate(&mut conn, Some(&dir)).unwrap();
        assert!(table_exists(&conn, "rewind_saved").unwrap());
        assert_eq!(strings(&conn, "SELECT scope_key FROM rewind_saved WHERE uuid = 'u'"), ["month:2026-09"], "a second migrate keeps the saved copy");
        assert_eq!(strings(&conn, "SELECT appid FROM prefs_wishlist WHERE uuid = 'u'"), ["570"]);
        assert!(conn.execute("INSERT INTO rewind_saved (uuid, scope_key, saved_at, json) VALUES ('u', 'month:2026-09', 'x', '{}')", []).is_err(), "one copy per scope");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn export_path_never_overwrites() {
        let dir = scratch_dir("paths");
        std::fs::write(dir.join(format!("{EXPORT_FILE_STEM}.json")), "{}").unwrap();
        assert_eq!(export_path_for(&dir), dir.join(format!("{EXPORT_FILE_STEM}-2.json")));
        std::fs::remove_dir_all(&dir).ok();
    }
}
