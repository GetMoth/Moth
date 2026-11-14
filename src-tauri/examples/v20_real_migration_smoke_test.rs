// Dry-runs the whole v20 migration on a scratch copy of the real database
// (never the real data dir) and prints before/after evidence. See
// src-tauri/README.md "v20 migration".
mod common;

use std::collections::BTreeMap;

use anyhow::Result;
use moth_lib::schema_v20;
use rusqlite::Connection;

fn tables(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")?;
    let names = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap_or(-1)
}

fn counts(conn: &Connection) -> BTreeMap<&'static str, i64> {
    ["sessions", "owned_games", "prefs_completed"].into_iter().map(|t| (t, count(conn, t))).collect()
}

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("v20_real")?;
    let before_conn = Connection::open(&scratch.db)?;
    let tables_before = tables(&before_conn)?;
    let counts_before = counts(&before_conn);
    drop(before_conn);
    println!("tables before ({}): {tables_before:?}", tables_before.len());
    println!("counts before: {counts_before:?}");

    let conn = moth_lib::db::open(&scratch.db)?;
    let tables_after = tables(&conn)?;
    let counts_after = counts(&conn);
    println!("tables after ({}): {tables_after:?}", tables_after.len());
    println!("counts after:  {counts_after:?}");
    println!("dropped: {:?}", tables_before.iter().filter(|t| !tables_after.contains(t)).collect::<Vec<_>>());
    println!("added:   {:?}", tables_after.iter().filter(|t| !tables_before.contains(t)).collect::<Vec<_>>());
    assert_eq!(counts_before, counts_after, "row counts changed");

    let export = scratch.dir.join(format!("{}.json", schema_v20::EXPORT_FILE_STEM));
    if export.exists() {
        let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&export)?)?;
        for (table, rows) in doc["tables"].as_object().into_iter().flatten() {
            println!("export {table}: {} rows", rows.as_array().map_or(0, Vec::len));
        }
        println!("export prefs rows: {}", doc["prefs"].as_array().map_or(0, Vec::len));
    } else {
        println!("no export written");
    }

    let backups: Vec<_> = std::fs::read_dir(&scratch.dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".pre-v20-"))
        .collect();
    for b in &backups {
        let old = Connection::open(b.path())?;
        let t = tables(&old)?;
        println!("backup {} ({} bytes): {} tables, sessions {}", b.file_name().to_string_lossy(), b.metadata()?.len(), t.len(), count(&old, "sessions"));
        assert_eq!(t, tables_before, "backup is not the pre-migration table set");
        assert_eq!(counts(&old), counts_before);
    }
    assert_eq!(backups.len(), 1, "expected exactly one pre-v20 backup");

    drop(conn);
    drop(moth_lib::db::open(&scratch.db)?);
    assert_eq!(std::fs::read_dir(&scratch.dir)?.filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().contains(".pre-v20-")).count(), 1, "re-open made another backup");
    println!("OK: real-DB copy migrated with matching counts, one backup, re-open is a no-op.");
    Ok(())
}
