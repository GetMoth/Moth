#![allow(dead_code)]

use std::path::PathBuf;

use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags};

pub struct Scratch {
    pub dir: PathBuf,
    pub db: PathBuf,
    pub real_data_dir: PathBuf,
}

impl Scratch {
    /// Copies the real data dir's top-level files into a fresh temp dir. Skips
    /// subdirectories (art/, events/), DB backups and store credentials. The database is not
    /// copied as files (the app may be writing it): a read-only connection snapshots it with
    /// `VACUUM INTO`, so the copy is one consistent state.
    pub fn from_real_data(label: &str) -> Result<Self> {
        // MOTH_SMOKE_DATA_DIR points the copy at a prepared folder instead (a dry run that never reads the real data).
        let real_data_dir = std::env::var_os("MOTH_SMOKE_DATA_DIR").map(PathBuf::from).unwrap_or_else(moth_lib::json_io::default_data_dir);
        Self::from_dir(label, real_data_dir)
    }

    pub fn from_dir(label: &str, real_data_dir: PathBuf) -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("moth_{label}_smoke_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        for entry in std::fs::read_dir(&real_data_dir).with_context(|| format!("reading {}", real_data_dir.display()))? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.file_type()?.is_file() && should_copy(&name) {
                std::fs::copy(entry.path(), dir.join(&name))?;
            }
        }
        let db = dir.join("moth.sqlite3");
        let source = real_data_dir.join("moth.sqlite3");
        anyhow::ensure!(source.exists(), "no moth.sqlite3 in {}", real_data_dir.display());
        let target = db.to_str().context("the scratch path is not valid UTF-8, so the database copy cannot be taken")?;
        Connection::open_with_flags(&source, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
            .and_then(|src| src.execute("VACUUM INTO ?1", [target]))
            .context("taking a consistent copy of the database")?;
        println!("scratch copy (never the real data dir): {}", dir.display());
        Ok(Scratch { dir, db, real_data_dir })
    }

    /// `db::open` on the scratch DB, printing a row count before and after so
    /// a migration that loses rows shows up in the output.
    pub fn open_checked(&self, table: &str) -> Result<Connection> {
        let before = count_rows(&Connection::open(&self.db)?, table)?;
        let conn = moth_lib::db::open(&self.db)?;
        let after = count_rows(&conn, table)?;
        println!("{table} rows before/after db::open: {before}/{after}");
        Ok(conn)
    }

    pub fn tables_present(conn: &Connection, names: &[&str]) -> Result<Vec<String>> {
        let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")?;
        let all: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(all.into_iter().filter(|t| names.contains(&t.as_str())).collect())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

fn should_copy(name: &str) -> bool {
    !(name.starts_with("moth.sqlite3") || name.contains(".bak") || name.contains(".backup") || name.ends_with("_auth.json"))
}

fn count_rows(conn: &Connection, table: &str) -> Result<i64> {
    Ok(conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?)
}

/// What the startup path produced, for the upgrade tests and the cutover smoke bin.
#[derive(Debug)]
pub struct ViewCounts {
    pub sessions: usize,
    pub library_total: u32,
    pub library_tiles: usize,
    pub tonight_title: String,
    pub year_hours_label: String,
}

/// Builds Tonight, Library and Year the way the app does after `db::open`, so any panic or error fails the caller.
pub fn build_all_views(conn: &Connection, data_dir: &std::path::Path) -> Result<ViewCounts> {
    let tonight = moth_lib::tonight::build_view(conn, data_dir)?;
    let world = moth_lib::library::World::load(conn, data_dir)?;
    let library = moth_lib::library::library_view(&world);
    let year = moth_lib::year::build_view(conn, data_dir, moth_core::year_view::YearQuery::default())?;
    Ok(ViewCounts {
        sessions: world.sessions.len(),
        library_total: library.total,
        library_tiles: library.tiles.len(),
        tonight_title: tonight.header.title,
        year_hours_label: year.card.hours_label,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_database_is_snapshotted_not_copied_as_files() {
        let src = std::env::temp_dir().join(format!("moth_common_src_{}", std::process::id()));
        std::fs::remove_dir_all(&src).ok();
        std::fs::create_dir_all(&src).unwrap();
        let live = Connection::open(src.join("moth.sqlite3")).unwrap();
        live.pragma_update(None, "journal_mode", "WAL").unwrap();
        live.execute_batch("CREATE TABLE t (x); INSERT INTO t VALUES (1), (2);").unwrap();
        assert!(src.join("moth.sqlite3-wal").exists(), "premise: rows sit in the WAL");
        std::fs::write(src.join("prefs.json"), "{}").unwrap();
        std::fs::write(src.join("gog_auth.json"), "secret").unwrap();
        let scratch = Scratch::from_dir("common_test", src.clone()).unwrap();
        assert_eq!(count_rows(&Connection::open(&scratch.db).unwrap(), "t").unwrap(), 2);
        assert!(scratch.dir.join("prefs.json").exists() && !scratch.dir.join("gog_auth.json").exists());
        assert!(!scratch.dir.join("moth.sqlite3-wal").exists() && !scratch.dir.join("moth.sqlite3-shm").exists());
        drop(live);
        std::fs::remove_dir_all(&src).ok();
    }
}
