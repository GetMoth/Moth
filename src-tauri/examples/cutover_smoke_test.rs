// Phase 11 upgrade proof on a scratch copy of the real database (never the real data dir): open it
// through the startup path, then build Tonight, Library and Year and compare counts. Not a unit test
// because the real DB is not in CI; src-tauri/tests/upgrade_v2.rs covers a synthetic v2 DB there.
mod common;

use anyhow::Result;
use rusqlite::Connection;

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap_or(-1)
}

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("cutover")?;
    let before = Connection::open(&scratch.db)?;
    let (sessions_before, owned_before) = (count(&before, "sessions"), count(&before, "owned_games"));
    drop(before);

    let conn = moth_lib::db::open(&scratch.db)?;
    assert_eq!(count(&conn, "sessions"), sessions_before, "sessions changed on open");
    assert_eq!(count(&conn, "owned_games"), owned_before, "owned games changed on open");
    for t in ["prefs_queue", "shelves", "settings_values", "account", "live_state"] {
        assert!(count(&conn, t) >= 0, "v20 table {t} missing");
    }

    let counts = common::build_all_views(&conn, &scratch.dir)?;
    println!("{counts:?}");
    assert_eq!(counts.sessions as i64, sessions_before, "Tonight/Library see every session");
    assert!(counts.library_total > 0 || owned_before == 0, "Library is empty although games are owned");
    println!("OK: real-DB copy upgraded and Tonight, Library and Year build. sessions {sessions_before}, owned {owned_before}.");
    Ok(())
}
