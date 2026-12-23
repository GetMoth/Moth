use std::path::Path;

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension};

const BASE_SCHEMA: &str = include_str!("../migrations/schema.sql");
const ADDED_TABLES: &str = include_str!("../migrations/added_tables.sql");
const LEGACY_EVENT_TABLES: [&str; 4] = ["events", "derivation_rules_meta", "derivation_rule_versions", "devices"];

/// The schema version this build writes (`PRAGMA user_version`). A file with a higher number was made
/// by a newer Moth and is opened read-only; see src-tauri/README.md "Schema version".
pub const VERSION: i64 = 31;

const REMOVED_PLAY_TABLE: &str = "CREATE TABLE IF NOT EXISTS removed_play (id INTEGER PRIMARY KEY, appid TEXT NOT NULL, start TEXT NOT NULL, end TEXT NOT NULL, minutes REAL NOT NULL);";

const LOST_PLAY_TABLE: &str = "CREATE TABLE IF NOT EXISTS lost_play (id INTEGER PRIMARY KEY, appid TEXT NOT NULL, start TEXT NOT NULL, noticed TEXT NOT NULL, standing TEXT NOT NULL, closed_at TEXT, chosen TEXT);";

const SHARED_GAMES_TABLE: &str = "CREATE TABLE IF NOT EXISTS shared_games (appid TEXT PRIMARY KEY, name TEXT NOT NULL, minutes INTEGER NOT NULL DEFAULT 0);";

pub(crate) const PROFILE_AVATAR_TABLE: &str = "CREATE TABLE IF NOT EXISTS profile_avatar (uuid TEXT PRIMARY KEY, data TEXT NOT NULL, applied TEXT);";

const ADOPTED_TABLE: &str = "CREATE TABLE IF NOT EXISTS set_adopted (list TEXT PRIMARY KEY);";

const HIDDEN_RULES_TABLE: &str = "CREATE TABLE IF NOT EXISTS hidden_rules (kind TEXT NOT NULL, scope TEXT NOT NULL, choice TEXT NOT NULL, PRIMARY KEY (kind, scope));";

const SKEW_TABLES: &str = "
CREATE TABLE IF NOT EXISTS set_extras (key TEXT PRIMARY KEY, extras TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS set_unapplied (key TEXT PRIMARY KEY, value TEXT NOT NULL, local TEXT, reason TEXT NOT NULL);
";

pub fn stored_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

pub fn newer_than_this_build(conn: &Connection) -> Result<bool> {
    Ok(stored_version(conn)? > VERSION)
}

/// Brings the file up to `VERSION`, one numbered step at a time. Step 1 is every shape the schema had
/// before versions existed, applied by idempotent checks; later steps record the new number and are
/// idempotent.
pub fn migrate(conn: &mut Connection, path: &Path) -> Result<()> {
    let version = stored_version(conn)?;
    if version >= VERSION && crate::db::has_schema(conn)? {
        if version == VERSION {
            conn.execute_batch(crate::schema_v20::NEW_TABLES)?;
        }
        return crate::repo::ensure_identity_rows(conn);
    }
    log::info!("migration start from={version} to={VERSION}");
    let started = std::time::Instant::now();
    if version < 1 || !crate::db::has_schema(conn)? {
        timed("1", || step_1_before_versions(conn, path))?;
        if crate::needs_repair::is_set(conn) {
            log::warn!("migration stopped at step 1: the data needs repair");
            return crate::repo::ensure_identity_rows(conn);
        }
        conn.pragma_update(None, "user_version", 1)?;
    }
    if stored_version(conn)? < 2 {
        timed("2", || step_2_legacy_storage_and_identity_rows(conn, path))?;
    }
    if stored_version(conn)? < 3 {
        timed("3", || step_3_set_skew_tables(conn))?;
    }
    if stored_version(conn)? < 4 {
        timed("4", || step_4_log_indexes_and_latest_sets(conn))?;
    }
    if stored_version(conn)? < 5 {
        timed("5", || step_5_held_events(conn))?;
    }
    if stored_version(conn)? < 6 {
        timed("6", || step_6_sessions_by_event(conn))?;
    }
    if stored_version(conn)? < 7 {
        timed("7", || step_7_prelog_stream(conn))?;
    }
    if stored_version(conn)? < 8 {
        timed("8", || step_8_compacted_log(conn))?;
    }
    if stored_version(conn)? < 9 {
        timed("9", || step_9_removed_play(conn))?;
    }
    if stored_version(conn)? < 10 {
        timed("10", || step_10_lost_play(conn))?;
    }
    if stored_version(conn)? < 11 {
        timed("11", || step_11_hidden_rules(conn))?;
    }
    if stored_version(conn)? < 12 {
        timed("12", || step_12_tables_added_after_versions(conn))?;
    }
    if stored_version(conn)? < 13 {
        timed("13", || step_13_snapshot_read_times(conn))?;
    }
    if stored_version(conn)? < 14 {
        timed("14", || step_14_snapshot_headers_and_first_listing_index(conn))?;
    }
    if stored_version(conn)? < 15 {
        timed("15", || step_15_lost_play_ids_never_reused(conn))?;
    }
    if stored_version(conn)? < 16 {
        timed("16", || step_16_answers_of_one_kind_per_key(conn))?;
    }
    if stored_version(conn)? < 17 {
        timed("17", || step_17_adopted_sync_lists(conn))?;
    }
    if stored_version(conn)? < 18 {
        timed("18", || step_18_shared_games(conn))?;
    }
    if stored_version(conn)? < 19 {
        timed("19", || step_19_synced_profile(conn, path))?;
    }
    if stored_version(conn)? < 20 {
        timed("20", || step_20_shared_minutes(conn))?;
    }
    if stored_version(conn)? < 21 {
        timed("21", || step_21_game_goals(conn))?;
    }
    if stored_version(conn)? < 22 {
        timed("22", || step_22_time_sources(conn))?;
    }
    if stored_version(conn)? < 23 {
        timed("23", || step_23_length_choice(conn))?;
    }
    if stored_version(conn)? < 24 {
        timed("24", || step_24_wishlist_prices(conn))?;
    }
    if stored_version(conn)? < 25 {
        timed("25", || step_25_wishlist_added(conn))?;
    }
    if stored_version(conn)? < 26 {
        timed("26", || step_26_family_shared(conn))?;
    }
    if stored_version(conn)? < 27 {
        timed("27", || step_27_additions_that_skipped_their_step(conn))?;
    }
    if stored_version(conn)? < 28 {
        timed("28", || step_28_owned_games_appid_index(conn))?;
    }
    if stored_version(conn)? < 29 {
        timed("29", || step_29_pending_match_runs(conn))?;
    }
    if stored_version(conn)? < 30 {
        timed("30", || step_30_hltb_cache(conn))?;
    }
    if stored_version(conn)? < 31 {
        timed("31", || step_31_length_checks(conn))?;
    }
    log::info!("migration end from={version} to={} ms={}", stored_version(conn).unwrap_or(0), started.elapsed().as_millis());
    Ok(())
}

fn timed<T>(step: &str, run: impl FnOnce() -> Result<T>) -> Result<T> {
    let started = std::time::Instant::now();
    let result = run();
    let ms = started.elapsed().as_millis();
    match &result {
        Ok(_) => log::info!("migration step={step} ms={ms} ok"),
        Err(e) => log::warn!("migration step={step} ms={ms} failed reason={}", moth_core::diag_log::value(&format!("{e:#}"))),
    }
    result
}

fn step_1_before_versions(conn: &mut Connection, path: &Path) -> Result<()> {
    if !crate::db::has_schema(conn)? {
        conn.execute_batch(BASE_SCHEMA)?;
    }
    ensure_column(conn, "prefs", "onboarding_done", "INTEGER NOT NULL DEFAULT 1")?;
    ensure_column(conn, "prefs", "week_start", "TEXT NOT NULL DEFAULT 'monday'")?;
    conn.execute_batch(ADDED_TABLES)?;
    conn.execute_batch(PROFILE_AVATAR_TABLE)?;
    conn.execute_batch(SKEW_TABLES)?;
    ensure_column(conn, "remote_play_open", "last_seen", "TEXT")?;
    ensure_column(conn, "emu_folders", "was_mount", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "launch_configs", "proton", "TEXT")?;
    ensure_column(conn, "launch_configs", "env", "TEXT NOT NULL DEFAULT '[]'")?;
    ensure_column(conn, "launch_configs", "remembered", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "unofficial_state", "fail_count", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "unofficial_state", "last_fail", "TEXT")?;
    ensure_column(conn, "unofficial_state", "identity", "TEXT")?;
    ensure_column(conn, "unofficial_state", "changed_count", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "unofficial_state", "retry_at", "TEXT")?;
    ensure_column(conn, "unofficial_state", "sign_in_expired", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "psn_minutes", "lower", "INTEGER")?;
    migrate_switch_days(conn)?;
    crate::schema_v20::migrate(conn, path.parent())?;
    let step = crate::session_events::migrate(conn);
    crate::needs_repair::degrade_on_mismatch(conn, "the session history move", step)?;
    let step = crate::console_events::migrate(conn);
    crate::needs_repair::degrade_on_mismatch(conn, "the console history move", step)?;
    conn.execute_batch(ADOPTED_TABLE)?;
    let step = crate::set_events::migrate(conn);
    crate::needs_repair::degrade_on_mismatch(conn, "the lists and settings move", step)?;
    crate::pending_matches::import_legacy_on_open(conn, path);
    Ok(())
}

fn step_2_legacy_storage_and_identity_rows(conn: &mut Connection, path: &Path) -> Result<()> {
    if legacy_event_tables_hold_rows(conn)? {
        crate::schema_v20::backup_before_migration(conn, "pre-schema-2")?;
    }
    crate::db::write(conn, |tx| {
        for table in LEGACY_EVENT_TABLES {
            tx.execute_batch(&format!("DROP TABLE IF EXISTS {table}"))?;
        }
        crate::repo::ensure_identity_rows(tx)?;
        tx.pragma_update(None, "user_version", 2)?;
        Ok::<_, anyhow::Error>(())
    })?;
    if let Some(dir) = path.parent().filter(|_| path.as_os_str() != ":memory:") {
        let _ = std::fs::remove_dir_all(dir.join("events"));
    }
    Ok(())
}

fn step_3_set_skew_tables(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(SKEW_TABLES)?;
        tx.pragma_update(None, "user_version", 3)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_4_log_indexes_and_latest_sets(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        crate::session_events::ensure_log_shape(tx)?;
        crate::session_events::backfill_log_shape(tx)?;
        tx.pragma_update(None, "user_version", 4)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_5_held_events(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        crate::session_events::ensure_held_table(tx)?;
        tx.pragma_update(None, "user_version", 5)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_6_sessions_by_event(conn: &mut Connection) -> Result<()> {
    let sessions: i64 = conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0))?;
    if sessions > 0 {
        crate::schema_v20::backup_before_migration(conn, "pre-schema-6")?;
    }
    crate::db::write(conn, |tx| {
        tx.execute_batch("DROP INDEX IF EXISTS idx_sessions_start; CREATE INDEX idx_sessions_start ON sessions(start);")?;
        tx.pragma_update(None, "user_version", 6)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_7_prelog_stream(conn: &mut Connection) -> Result<()> {
    let old: i64 = conn.query_row("SELECT count(*) FROM event_log WHERE device = 'origin' OR target LIKE 'origin:%'", [], |r| r.get(0))?;
    if old > 0 {
        crate::schema_v20::backup_before_migration(conn, "pre-schema-7")?;
    }
    let moved = crate::db::write(conn, |tx| {
        let moved = crate::session_events::move_prelog_stream(tx)?;
        tx.pragma_update(None, "user_version", 7)?;
        Ok::<_, anyhow::Error>(moved)
    });
    let moved = match moved {
        Err(e) if e.downcast_ref::<crate::needs_repair::Mismatch>().is_some() => {
            return crate::needs_repair::degrade_on_mismatch(conn, "the move of the old history into its own stream", Err(e));
        }
        other => other?,
    };
    log::info!("pre-log stream events_moved={moved}");
    Ok(())
}

/// Records that this build compacts the event log. Nothing is rewritten: the number only stops an older build,
/// which would read a log with holes as damaged, from opening the file for writing.
fn step_8_compacted_log(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.pragma_update(None, "user_version", 8)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_9_removed_play(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(REMOVED_PLAY_TABLE)?;
        tx.pragma_update(None, "user_version", 9)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_10_lost_play(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(LOST_PLAY_TABLE)?;
        tx.pragma_update(None, "user_version", 10)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_12_tables_added_after_versions(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(crate::schema_step12::TABLES)?;
        tx.pragma_update(None, "user_version", 12)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_13_snapshot_read_times(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        ensure_column(tx, "library_snapshot_games", "read_at", "TEXT")?;
        ensure_column(tx, "library_snapshot_games", "measured", "INTEGER NOT NULL DEFAULT 1")?;
        tx.pragma_update(None, "user_version", 13)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_14_snapshot_headers_and_first_listing_index(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(
            "INSERT OR IGNORE INTO library_snapshots (store_account, at, total_minutes) \
             SELECT store_account, at, SUM(minutes) FROM library_snapshot_games GROUP BY store_account, at; \
             CREATE INDEX IF NOT EXISTS library_snapshot_games_first_listing ON library_snapshot_games (store_account, appid, measured, at);",
        )?;
        tx.pragma_update(None, "user_version", 14)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_17_adopted_sync_lists(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(ADOPTED_TABLE)?;
        tx.execute_batch(SHARED_GAMES_TABLE)?;
        crate::set_events::adopt_new_lists(tx)?;
        tx.pragma_update(None, "user_version", 17)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_18_shared_games(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(SHARED_GAMES_TABLE)?;
        tx.execute_batch("INSERT OR IGNORE INTO shared_games (appid, name) SELECT appid, MIN(name) FROM owned_games GROUP BY appid;")?;
        crate::set_events::adopt_new_lists(tx)?;
        tx.pragma_update(None, "user_version", 18)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_21_game_goals(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(crate::schema_v20::NEW_TABLES)?;
        crate::set_events::adopt_new_lists(tx)?;
        tx.pragma_update(None, "user_version", 21)?;
        Ok::<_, anyhow::Error>(())
    })
}

/// Which source a game's lengths came from: no value is HowLongToBeat (every row before this step),
/// `igdb` is IGDB. A typed time is kept in `prefs_manual_times`, not here.
fn step_22_time_sources(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        ensure_column(tx, "hltb_times", "source", "TEXT")?;
        tx.pragma_update(None, "user_version", 22)?;
        Ok::<_, anyhow::Error>(())
    })
}

/// The HowLongToBeat length a game's estimate counts (`prefs_length_choice`, synced; no row is the main story).
fn step_23_length_choice(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(crate::schema_v20::NEW_TABLES)?;
        crate::set_events::adopt_new_lists(tx)?;
        tx.pragma_update(None, "user_version", 23)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_24_wishlist_prices(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(crate::schema_v20::NEW_TABLES)?;
        tx.pragma_update(None, "user_version", 24)?;
        Ok::<_, anyhow::Error>(())
    })
}

/// The day a game went on the wishlist (`prefs_wishlist_added`, synced). Rows already on the wishlist are dated on the next load (`watch::chores`).
fn step_25_wishlist_added(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(crate::schema_v20::NEW_TABLES)?;
        crate::set_events::adopt_new_lists(tx)?;
        tx.pragma_update(None, "user_version", 25)?;
        Ok::<_, anyhow::Error>(())
    })
}

/// `owned_games.family_shared`: 1 for a game read from Steam's files on this PC that the Web API key's list does not hold (a family-shared game). Rows from every other source stay 0.
fn step_26_family_shared(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        let has_column: i64 = tx.query_row("SELECT count(*) FROM pragma_table_info('owned_games') WHERE name = 'family_shared'", [], |r| r.get(0))?;
        if has_column == 0 {
            tx.execute_batch("ALTER TABLE owned_games ADD COLUMN family_shared INTEGER NOT NULL DEFAULT 0;")?;
        }
        tx.pragma_update(None, "user_version", 26)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_27_additions_that_skipped_their_step(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        crate::session_events::ensure_label_columns(tx)?;
        crate::session_events::backfill_labels(tx)?;
        ensure_column(tx, "unofficial_state", "retry_at", "TEXT")?;
        ensure_column(tx, "unofficial_state", "sign_in_expired", "INTEGER NOT NULL DEFAULT 0")?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS phone_dismissed (package TEXT PRIMARY KEY);")?;
        tx.pragma_update(None, "user_version", 27)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_28_owned_games_appid_index(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch("CREATE INDEX IF NOT EXISTS owned_games_appid ON owned_games (appid);")?;
        tx.pragma_update(None, "user_version", 28)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_29_pending_match_runs(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS pending_match_runs (key TEXT NOT NULL, start TEXT NOT NULL, end TEXT NOT NULL, minutes REAL NOT NULL, PRIMARY KEY (key, start)); \
             INSERT OR IGNORE INTO pending_match_runs (key, start, end, minutes) SELECT key, run_start, run_end, run_minutes FROM pending_matches WHERE run_minutes > 0;",
        )?;
        tx.pragma_update(None, "user_version", 29)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_30_hltb_cache(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        ensure_column(tx, "hltb_times", "hltb_id", "INTEGER")?;
        ensure_column(tx, "hltb_times", "checked_at", "TEXT")?;
        tx.pragma_update(None, "user_version", 30)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_31_length_checks(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        ensure_column(tx, "hltb_times", "igdb_checked_at", "TEXT")?;
        ensure_column(tx, "hltb_times", "gog_checked_at", "TEXT")?;
        tx.pragma_update(None, "user_version", 31)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_20_shared_minutes(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        let has_column: i64 = tx.query_row("SELECT count(*) FROM pragma_table_info('shared_games') WHERE name = 'minutes'", [], |r| r.get(0))?;
        if has_column == 0 {
            tx.execute_batch("ALTER TABLE shared_games ADD COLUMN minutes INTEGER NOT NULL DEFAULT 0;")?;
        }
        tx.execute_batch("UPDATE shared_games SET minutes = coalesce((SELECT MAX(playtime_minutes) FROM owned_games WHERE owned_games.appid = shared_games.appid), 0) WHERE minutes < coalesce((SELECT MAX(playtime_minutes) FROM owned_games WHERE owned_games.appid = shared_games.appid), 0);")?;
        crate::set_events::adopt_new_lists(tx)?;
        tx.pragma_update(None, "user_version", 20)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_19_synced_profile(conn: &mut Connection, path: &Path) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(PROFILE_AVATAR_TABLE)?;
        crate::set_events::adopt_profile(tx, path.parent().filter(|_| path.as_os_str() != ":memory:"))?;
        tx.pragma_update(None, "user_version", 19)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_16_answers_of_one_kind_per_key(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        let sql: Option<String> = tx.query_row("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'store_deltas'", [], |r| r.get(0)).optional()?;
        if sql.is_some_and(|s| !s.contains("to_at, status)")) {
            tx.execute_batch(
                "CREATE TABLE store_deltas_next (store_account TEXT NOT NULL, appid TEXT NOT NULL, from_at TEXT NOT NULL, to_at TEXT NOT NULL, store TEXT NOT NULL, minutes REAL NOT NULL, status TEXT NOT NULL, placement TEXT, decided_at TEXT NOT NULL, PRIMARY KEY (store_account, appid, from_at, to_at, status)); \
                 INSERT INTO store_deltas_next SELECT store_account, appid, from_at, to_at, store, minutes, status, placement, decided_at FROM store_deltas; \
                 DROP TABLE store_deltas; \
                 ALTER TABLE store_deltas_next RENAME TO store_deltas;",
            )?;
        }
        tx.pragma_update(None, "user_version", 16)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_15_lost_play_ids_never_reused(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        let sql: Option<String> = tx.query_row("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'lost_play'", [], |r| r.get(0)).optional()?;
        if sql.is_some_and(|s| !s.to_ascii_uppercase().contains("AUTOINCREMENT")) {
            tx.execute_batch(
                "CREATE TABLE lost_play_next (id INTEGER PRIMARY KEY AUTOINCREMENT, appid TEXT NOT NULL, start TEXT NOT NULL, noticed TEXT NOT NULL, standing TEXT NOT NULL, closed_at TEXT, chosen TEXT); \
                 INSERT INTO lost_play_next (id, appid, start, noticed, standing, closed_at, chosen) SELECT id, appid, start, noticed, standing, closed_at, chosen FROM lost_play; \
                 DROP TABLE lost_play; \
                 ALTER TABLE lost_play_next RENAME TO lost_play;",
            )?;
        }
        tx.pragma_update(None, "user_version", 15)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn step_11_hidden_rules(conn: &mut Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute_batch(HIDDEN_RULES_TABLE)?;
        tx.pragma_update(None, "user_version", 11)?;
        Ok::<_, anyhow::Error>(())
    })
}

fn legacy_event_tables_hold_rows(conn: &Connection) -> Result<bool> {
    for table in LEGACY_EVENT_TABLES {
        let present: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [table], |r| r.get(0))?;
        if present > 0 && conn.query_row(&format!("SELECT EXISTS (SELECT 1 FROM {table})"), [], |r| r.get::<_, bool>(0))? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Rows of the old `switch_days` (one per date and game, no console, no session start) move to
/// `switch_play` under the stable console key `unknown`; see src-tauri/README.md "Experimental connectors".
pub(crate) fn migrate_switch_days(conn: &Connection) -> Result<()> {
    let old: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'switch_days'", [], |r| r.get(0))?;
    if old > 0 {
        crate::db::write(conn, |tx| {
            tx.execute_batch(&format!(
                "INSERT OR IGNORE INTO switch_play (device, date, application_id, minutes, start) SELECT '{}', date, application_id, minutes, NULL FROM switch_days;
                 DROP TABLE switch_days;",
                moth_core::nintendo::UNKNOWN_CONSOLE
            ))
        })?;
    }
    Ok(())
}

fn ensure_column(conn: &Connection, table: &str, column: &str, decl: &str) -> Result<()> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let exists = stmt.query_map([], |r| r.get::<_, String>(1))?.filter_map(|r| r.ok()).any(|name| name == column);
    drop(stmt);
    if !exists {
        conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"), [])?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "schema_upgrade_tests.rs"]
mod upgrade_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moth_schema_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn tables(conn: &Connection) -> Vec<String> {
        conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap()
    }

    #[test]
    #[cfg(unix)]
    #[ignore = "set MOTH_MIGRATE_SRC to a copy of a real database file"]
    fn a_copy_of_a_real_file_migrates_and_keeps_games_snapshots_and_sessions() {
        let src = std::path::PathBuf::from(std::env::var("MOTH_MIGRATE_SRC").unwrap());
        let dir = scratch("real");
        let path = dir.join("moth.sqlite3");
        for suffix in ["", "-wal", "-shm"] {
            let from = std::path::PathBuf::from(format!("{}{suffix}", src.display()));
            if from.exists() {
                let to = dir.join(format!("moth.sqlite3{suffix}"));
                std::fs::copy(&from, &to).unwrap();
                std::fs::set_permissions(&to, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
            }
        }
        let before = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let version: i64 = before.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        let counts: Vec<(String, i64)> = tables(&before).into_iter().filter(|t| !t.starts_with("sqlite_")).map(|t| { let n = count(&before, &format!("\"{t}\"")); (t, n) }).collect();
        drop(before);
        let conn = crate::db::open(&path).unwrap();
        let after: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(after, VERSION);
        assert_eq!(crate::repo::load_sessions(&conn).unwrap().len() as i64, count(&conn, "sessions"));
        let now = tables(&conn);
        let mut moved = vec![];
        for (table, n) in &counts {
            if !now.contains(table) {
                moved.push(format!("{table} ({n} rows) moved or removed by a numbered step"));
            } else if count(&conn, &format!("\"{table}\"")) != *n {
                moved.push(format!("{table}: {n} rows became {}", count(&conn, &format!("\"{table}\""))));
            }
        }
        for table in ["owned_games", "library_snapshots", "library_snapshot_games", "sessions"] {
            if let Some((_, n)) = counts.iter().find(|(t, _)| t == table) {
                assert_eq!(count(&conn, table), *n, "{table} rows changed");
            }
        }
        eprintln!("{}", moved.join("\n"));
        for table in ["choice_rules", "hidden_rules", "lost_play", "library_snapshots"] {
            assert!(now.iter().any(|t| t == table), "{table} missing after migrating from version {version}");
        }
        std::fs::remove_dir_all(&dir).ok();
        eprintln!("migrated {} from version {version} to {after}: {} tables", src.display(), now.len());
    }

    #[test]
    fn a_fresh_file_is_at_the_current_version_with_a_profile_and_prefs_row_and_no_legacy_tables() {
        let dir = scratch("fresh");
        let mut conn = Connection::open(dir.join("moth.sqlite3")).unwrap();
        migrate(&mut conn, &dir.join("moth.sqlite3")).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        assert_eq!((count(&conn, "profiles"), count(&conn, "prefs")), (1, 1));
        let names = tables(&conn);
        assert!(LEGACY_EVENT_TABLES.iter().all(|t| !names.iter().any(|n| n == t)));
        let again = count(&conn, "profiles");
        migrate(&mut conn, &dir.join("moth.sqlite3")).unwrap();
        assert_eq!(count(&conn, "profiles"), again);
        std::fs::remove_dir_all(&dir).ok();
    }

    fn unversioned_database_with_legacy_rows(dir: &Path) -> Connection {
        let conn = Connection::open(dir.join("moth.sqlite3")).unwrap();
        conn.execute_batch(BASE_SCHEMA).unwrap();
        conn.execute_batch(
            "INSERT INTO profiles (uuid, display_name, avatar, tracking_since) VALUES ('kept', 'Mira', NULL, '2026-01-01');
             INSERT INTO prefs (uuid, hours_per_week) VALUES ('kept', 9);
             CREATE TABLE events (event_id TEXT PRIMARY KEY, schema_version INTEGER, type TEXT, ts_local TEXT, utc_offset_minutes INTEGER, session_id TEXT, game_id TEXT);
             INSERT INTO events VALUES ('e1', 1, 'session_end', 't', 0, 's', 'g');
             CREATE TABLE devices (id TEXT PRIMARY KEY, uuid TEXT NOT NULL, name TEXT NOT NULL, kind TEXT NOT NULL, last_seen TEXT);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn an_unversioned_file_is_backed_up_then_loses_only_the_legacy_tables_and_keeps_its_profile() {
        let dir = scratch("legacy");
        let path = dir.join("moth.sqlite3");
        drop(unversioned_database_with_legacy_rows(&dir));
        std::fs::create_dir_all(dir.join("events")).unwrap();
        std::fs::write(dir.join("events").join("2026-10.jsonl"), "{}").unwrap();
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        let names = tables(&conn);
        assert!(LEGACY_EVENT_TABLES.iter().all(|t| !names.iter().any(|n| n == t)));
        let (uuid, hours): (String, f64) = conn.query_row("SELECT p.uuid, f.hours_per_week FROM profiles p JOIN prefs f ON f.uuid = p.uuid", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((uuid.as_str(), hours), ("kept", 9.0));
        let backups: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().contains("pre-schema-2")).collect();
        assert_eq!(backups.len(), 1, "rows were dropped, so a copy was kept");
        assert!(!dir.join("events").exists(), "the unread JSONL log is gone");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn empty_legacy_tables_are_dropped_without_a_backup() {
        let dir = scratch("empty_legacy");
        let path = dir.join("moth.sqlite3");
        let conn = unversioned_database_with_legacy_rows(&dir);
        conn.execute_batch("DELETE FROM events").unwrap();
        drop(conn);
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        assert!(!std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).any(|e| e.file_name().to_string_lossy().contains("pre-schema-2")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_from_a_newer_build_is_recognised_and_left_alone() {
        let dir = scratch("newer");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.pragma_update(None, "user_version", VERSION + 1).unwrap();
        assert!(newer_than_this_build(&conn).unwrap());
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION + 1, "a newer number is never lowered");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_current_version_file_missing_a_table_added_later_gets_it() {
        let dir = scratch("late-table");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.execute_batch("DROP TABLE plan_due_release; DROP TABLE saved_views;").unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        migrate(&mut conn, &path).unwrap();
        let n: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE name IN ('plan_due_release', 'saved_views')", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_3_file_gets_the_log_indexes_and_its_latest_values_filled_in() {
        let dir = scratch("v3");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        crate::session_events::emit(&conn, moth_core::events::Fact::Set { key: "pref:t:a".into(), value: serde_json::json!(1) }, Some("manual")).unwrap();
        conn.execute_batch("DROP TABLE set_latest; DROP INDEX event_log_stamp; DROP INDEX event_log_controls; DROP INDEX event_log_basis; ALTER TABLE event_log DROP COLUMN basis; PRAGMA user_version = 3;").unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        let present = crate::session_events::present_prefix(&conn, "pref:", str::to_string).unwrap();
        assert_eq!(present["pref:t:a"], serde_json::json!(1));
        let indexes: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'index' AND name IN ('event_log_stamp', 'event_log_controls', 'event_log_basis')", [], |r| r.get(0)).unwrap();
        assert_eq!(indexes, 3);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_4_file_gets_the_table_for_held_events() {
        let dir = scratch("v4");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.execute_batch("DROP TABLE event_held; PRAGMA user_version = 4;").unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        assert_eq!(count(&conn, "event_held"), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_8_file_gets_the_table_for_removed_sessions() {
        let dir = scratch("v8");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.execute_batch("DROP TABLE removed_play; PRAGMA user_version = 8;").unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        assert_eq!(count(&conn, "removed_play"), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_9_file_gets_the_table_for_lost_play() {
        let dir = scratch("v9");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.execute_batch("DROP TABLE lost_play; PRAGMA user_version = 9;").unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        assert_eq!(count(&conn, "lost_play"), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_17_file_gets_a_shared_games_row_per_owned_appid_named_by_the_smallest_name() {
        let dir = scratch("v17");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.execute_batch(
            "DROP TABLE shared_games; DELETE FROM set_adopted WHERE list = 'shared_games'; \
             INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('a', '1', 'Zed', 5), ('b', '1', 'Alpha', 6), ('a', '2', 'Two', 0); \
             PRAGMA user_version = 17;",
        )
        .unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        assert_eq!(count(&conn, "shared_games"), 2);
        assert_eq!(count(&conn, "shared_games WHERE appid = '1' AND name = 'Alpha'"), 1);
        assert_eq!(count(&conn, "owned_games"), 3, "owned_games is left as it was");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_19_file_gets_the_stores_lifetime_minutes_on_its_shared_games() {
        let dir = scratch("v19");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.execute_batch(
            "ALTER TABLE shared_games DROP COLUMN minutes; DELETE FROM set_adopted WHERE list = 'shared_minutes'; \
             INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('a', '1', 'One', 30), ('b', '1', 'One', 90), ('a', '2', 'Two', 0); \
             INSERT INTO shared_games (appid, name) VALUES ('1', 'One'), ('2', 'Two'), ('3', 'Peer'); \
             PRAGMA user_version = 19;",
        )
        .unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        let minutes = |conn: &Connection, appid: &str| -> i64 { conn.query_row("SELECT minutes FROM shared_games WHERE appid = ?1", [appid], |r| r.get(0)).unwrap() };
        assert_eq!((minutes(&conn, "1"), minutes(&conn, "2"), minutes(&conn, "3")), (90, 0, 0), "the largest account's minutes; a game this device does not own stays 0 until the owner syncs");
        migrate(&mut conn, &path).unwrap();
        assert_eq!(minutes(&conn, "1"), 90, "running the step again changes nothing");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_16_file_takes_in_the_other_devices_games_at_step_17_before_anything_is_recorded() {
        let dir = scratch("v16");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::set_events::put(&conn, &uuid, "local_games", &["local:from-a"], Some(serde_json::json!("From A"))).unwrap();
        conn.execute_batch("DELETE FROM local_games; DELETE FROM set_adopted; PRAGMA user_version = 16;").unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        assert_eq!(count(&conn, "local_games"), 1, "the log's game is written into the table, not read as a removal");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_16_file_drops_a_game_the_other_device_removed_instead_of_bringing_it_back() {
        let dir = scratch("v16-removed");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::set_events::put(&conn, &uuid, "local_games", &["local:gone"], Some(serde_json::json!("Gone"))).unwrap();
        crate::set_events::put(&conn, &uuid, "local_games", &["local:gone"], None).unwrap();
        conn.execute_batch("INSERT INTO local_games (appid, name) VALUES ('local:gone', 'Gone'); DELETE FROM set_adopted; PRAGMA user_version = 16;").unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(count(&conn, "local_games"), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_16_file_does_not_bring_back_a_game_that_was_merged_into_another_but_keeps_a_same_game_copy() {
        let dir = scratch("v16-merged");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        crate::set_events::put_merged_identity(&conn, "local:old", "1145360").unwrap();
        crate::set_events::put_identity(&conn, "gog:1", Some("1145360")).unwrap();
        crate::set_events::put_merged_identity(&conn, "local:self", "local:self").unwrap();
        conn.execute_batch("INSERT INTO local_games (appid, name) VALUES ('local:old', 'Old'), ('gog:1', 'Copy'), ('local:self', 'Self'); DELETE FROM set_adopted; PRAGMA user_version = 16;").unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(count(&conn, "local_games"), 3);
        assert_eq!(count(&conn, "local_games WHERE appid IN ('gog:1', 'local:self')"), 2);
        assert_eq!(count(&conn, "local_games WHERE appid = '1145360' AND name = 'Old'"), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_15_answer_table_keeps_its_rows_and_holds_one_answer_of_each_kind_per_key() {
        let dir = scratch("v15");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.execute_batch(
            "DROP TABLE store_deltas; \
             CREATE TABLE store_deltas (store_account TEXT NOT NULL, appid TEXT NOT NULL, from_at TEXT NOT NULL, to_at TEXT NOT NULL, store TEXT NOT NULL, minutes REAL NOT NULL, status TEXT NOT NULL, placement TEXT, decided_at TEXT NOT NULL, PRIMARY KEY (store_account, appid, from_at, to_at)); \
             INSERT INTO store_deltas VALUES ('a', '1', '2026-08-01', '2026-08-01', 'Steam', 60, 'placed', '[]', 'd'); \
             PRAGMA user_version = 15;",
        )
        .unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        conn.execute("INSERT INTO store_deltas VALUES ('a', '1', '2026-08-01', '2026-08-01', 'Steam', 30, 'not_play', NULL, 'd')", []).unwrap();
        assert_eq!(count(&conn, "store_deltas"), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_14_lost_play_table_keeps_its_rows_and_never_reuses_an_id() {
        let dir = scratch("v14");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.execute_batch(
            "DROP TABLE lost_play; \
             CREATE TABLE lost_play (id INTEGER PRIMARY KEY, appid TEXT NOT NULL, start TEXT NOT NULL, noticed TEXT NOT NULL, standing TEXT NOT NULL, closed_at TEXT, chosen TEXT); \
             INSERT INTO lost_play (id, appid, start, noticed, standing) VALUES (4, '1', 's', 'n', 'open'), (9, '2', 's', 'n', 'open'); \
             PRAGMA user_version = 14;",
        )
        .unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        assert_eq!(count(&conn, "lost_play"), 2);
        conn.execute("DELETE FROM lost_play WHERE id = 9", []).unwrap();
        conn.execute("INSERT INTO lost_play (appid, start, noticed, standing) VALUES ('3', 's', 'n', 'open')", []).unwrap();
        let newest: i64 = conn.query_row("SELECT MAX(id) FROM lost_play", [], |r| r.get(0)).unwrap();
        assert_eq!(newest, 10, "a deleted row's id is not handed to the next one");
        migrate(&mut conn, &path).unwrap();
        assert_eq!(count(&conn, "lost_play"), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_10_file_gets_the_table_for_hidden_rules() {
        let dir = scratch("v10");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.execute_batch("DROP TABLE hidden_rules; PRAGMA user_version = 10;").unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        assert_eq!(count(&conn, "hidden_rules"), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_from_before_the_remembered_choice_tables_got_them_in_step_12() {
        let dir = scratch("v11");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        let tables = ["choice_questions", "auto_choices", "placement_kept", "stream_kept", "psn_cap_answers", "csv_settled", "launcher_wrote", "launcher_kept", "folder_settled", "choice_rules"];
        for t in tables {
            conn.execute_batch(&format!("DROP TABLE {t};")).unwrap();
        }
        conn.execute_batch("PRAGMA user_version = 11;").unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        for t in tables {
            assert_eq!(count(&conn, t), 0, "{t}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_12_file_gains_the_read_columns_and_keeps_its_snapshot_rows_as_measured_readings_of_unknown_time() {
        let dir = scratch("v12");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.execute_batch("DROP INDEX library_snapshot_games_first_listing; ALTER TABLE library_snapshot_games DROP COLUMN read_at; ALTER TABLE library_snapshot_games DROP COLUMN measured; PRAGMA user_version = 12;").unwrap();
        conn.execute_batch("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('acct', '2026-08-01', 60); INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('acct', '2026-08-01', '10', 60); INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('cloud', '2026-07-01', 'gog:1', 25);").unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        let (read_at, measured): (Option<String>, bool) = conn.query_row("SELECT read_at, measured FROM library_snapshot_games WHERE store_account = 'acct'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((read_at, measured), (None, true));
        let snaps = crate::repo::load_snapshots(&conn, "acct").unwrap();
        assert_eq!((snaps[0].games.get("10"), snaps[0].read("10").at, snaps[0].read("10").measured), (Some(&60), None, true));
        let moved = crate::repo::load_snapshots(&conn, "cloud").unwrap();
        assert_eq!((moved.len(), moved[0].total_minutes), (1, 25), "a day whose header was lost gets one back");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_populated_version_5_file_is_backed_up_and_loses_nothing_when_starts_stop_being_unique() {
        let dir = scratch("v5");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        conn.execute_batch("DROP INDEX idx_sessions_start; CREATE UNIQUE INDEX idx_sessions_start ON sessions(start); PRAGMA user_version = 5;").unwrap();
        for n in 1..=3 {
            conn.execute("INSERT INTO sessions (id, appid, start, end, minutes) VALUES (?1, '730', ?2, ?2, 10.0)", rusqlite::params![n * 2, format!("2026-09-0{n}T20:00:00+02:00")]).unwrap();
        }
        let before: Vec<(i64, String)> = conn.prepare("SELECT id, start FROM sessions ORDER BY id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        let after: Vec<(i64, String)> = conn.prepare("SELECT id, start FROM sessions ORDER BY id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(before, after);
        let backups = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().contains("pre-schema-6")).count();
        assert_eq!(backups, 1);
        conn.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('440', '2026-09-01T20:00:00+02:00', '2026-09-01T21:00:00+02:00', 5.0)", []).unwrap();
        assert_eq!(count(&conn, "sessions"), 4);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_version_7_file_upgrades_and_keeps_its_log() {
        let dir = scratch("v7");
        let path = dir.join("moth.sqlite3");
        let mut conn = Connection::open(&path).unwrap();
        migrate(&mut conn, &path).unwrap();
        crate::session_events::emit(&conn, moth_core::events::Fact::Set { key: "pref:t:a".into(), value: serde_json::json!(1) }, Some("manual")).unwrap();
        conn.pragma_update(None, "user_version", 7).unwrap();
        migrate(&mut conn, &path).unwrap();
        assert_eq!(stored_version(&conn).unwrap(), VERSION);
        assert_eq!(count(&conn, "event_log"), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
