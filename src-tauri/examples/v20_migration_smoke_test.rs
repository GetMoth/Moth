// Runs the v20 schema migration on a scratch copy of the real database and
// prints what it did. See src-tauri/README.md "v20 migration".
mod common;

use anyhow::Result;
use moth_lib::{repo, schema_v20};
use rusqlite::Connection;

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("v20_migration")?;

    let raw = Connection::open(&scratch.db)?;
    let profile_uuid: String = raw.query_row("SELECT uuid FROM profiles LIMIT 1", [], |r| r.get(0))?;
    let queue_before: Vec<String> = match raw.prepare("SELECT appid FROM prefs_selected WHERE uuid = ?1 ORDER BY rowid") {
        Ok(mut stmt) => stmt.query_map([&profile_uuid], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?,
        Err(_) => vec![],
    };
    drop(raw);

    let conn = scratch.open_checked("sessions")?;

    let export = scratch.dir.join(format!("{}.json", schema_v20::EXPORT_FILE_STEM));
    if export.exists() {
        let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&export)?)?;
        for (table, rows) in doc["tables"].as_object().into_iter().flatten() {
            println!("exported {table}: {} rows", rows.as_array().map_or(0, Vec::len));
        }
        println!("exported prefs rows: {}", doc["prefs"].as_array().map_or(0, Vec::len));
    } else {
        println!("no export written (nothing left to remove)");
    }

    let left = common::Scratch::tables_present(&conn, &schema_v20::REMOVED_TABLES)?;
    assert!(left.is_empty(), "removed tables still present: {left:?}");

    let uuid = repo::current_user(&conn)?;
    let prefs = repo::load_prefs(&conn, &uuid)?;
    println!("Up next before: {queue_before:?}\nUp next after:  {:?}", prefs.selected);
    assert_eq!(prefs.selected, queue_before, "Up next changed");

    let kinds: Vec<(String, i64)> = conn.prepare("SELECT kind, count(*) FROM sessions GROUP BY kind")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    println!("session kinds: {kinds:?}");
    println!("settings: {:?}", repo::load_settings_values(&conn, &uuid)?);

    drop(conn);
    let reopened = moth_lib::db::open(&scratch.db)?;
    let second_export = scratch.dir.join(format!("{}-2.json", schema_v20::EXPORT_FILE_STEM));
    assert!(!second_export.exists(), "a second open wrote another export");
    drop(reopened);

    println!("OK: v20 migration exported, dropped and migrated cleanly, and re-opening is a no-op.");
    Ok(())
}
