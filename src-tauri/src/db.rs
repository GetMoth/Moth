use std::collections::HashSet;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;
use rusqlite::Connection;

const BUSY_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_READ_CONNS_PER_PATH: usize = 4;
const MAX_READ_POOLED_PATHS: usize = 4;

/// Every thread that opens the database (the watcher, the cover filler, each UI command) runs the
/// create-and-migrate steps below. Unserialised, two of them on a fresh or not-yet-migrated file both
/// see "no schema yet" and the loser fails with "table profiles already exists"; see src-tauri/README.md
/// "Opening the database".
static INIT_LOCK: Mutex<()> = Mutex::new(());
/// Files already created and migrated by this process. Every UI call opens the database, and the
/// full init (schema checks, `ensure_column`, the v20 migration's write transaction) used to run each
/// time, taking the write lock for a read (Phase 12f). A file that lost its schema (Delete all) is
/// set up again.
static READY: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// Files whose data is being deleted in this process. Nothing opens them again until restart, so a
/// loop that was already running cannot recreate the schema or write into the folder being wiped.
static WIPED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileId {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(not(unix))]
    created: std::time::SystemTime,
}

fn current_file_id(path: &Path) -> Option<FileId> {
    let meta = std::fs::metadata(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(FileId { dev: meta.dev(), ino: meta.ino() })
    }
    #[cfg(not(unix))]
    {
        Some(FileId { created: meta.created().ok()? })
    }
}

struct PooledConn {
    conn: Connection,
    file_id: FileId,
}

#[derive(Default)]
struct ReadPool {
    generation: u64,
    /// Small LRU list keyed by path (`len <= MAX_READ_POOLED_PATHS`).
    entries: Vec<(PathBuf, Vec<PooledConn>)>,
}

static READ_POOL: Mutex<ReadPool> = Mutex::new(ReadPool { generation: 0, entries: Vec::new() });

/// A read-only (`query_only = ON`) SQLite connection checked out from the process pool.
/// Returns to the pool on drop when healthy and the database has not been wiped or re-initialised.
pub struct ReadConn {
    path: PathBuf,
    generation: u64,
    file_id: Option<FileId>,
    conn: Option<Connection>,
}

impl Deref for ReadConn {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.conn.as_ref().expect("ReadConn only drops its connection in Drop")
    }
}

impl Drop for ReadConn {
    fn drop(&mut self) {
        let Some(conn) = self.conn.take() else { return };
        let Some(file_id) = self.file_id else { return };
        if self.path.as_os_str() == ":memory:" || opens_refused(&self.path) || !is_ready(&self.path) || !conn.is_autocommit() {
            return;
        }
        let mut pool = READ_POOL.lock().unwrap_or_else(|p| p.into_inner());
        if pool.generation != self.generation {
            return;
        }
        if let Some(pos) = pool.entries.iter().position(|(p, _)| p == &self.path) {
            let entry = pool.entries.remove(pos);
            let mut conns = entry.1;
            if conns.len() < MAX_READ_CONNS_PER_PATH {
                conns.push(PooledConn { conn, file_id });
            }
            pool.entries.push((entry.0, conns));
            return;
        }
        if pool.entries.len() >= MAX_READ_POOLED_PATHS {
            pool.entries.remove(0);
        }
        pool.entries.push((std::mem::take(&mut self.path), vec![PooledConn { conn, file_id }]));
    }
}

/// Closes any idle pooled read-only connections for `path` and invalidates in-flight checkouts
/// so they close instead of returning to the pool.
pub fn clear_read_pool(path: &Path) {
    let mut pool = READ_POOL.lock().unwrap_or_else(|p| p.into_inner());
    pool.generation = pool.generation.wrapping_add(1);
    pool.entries.retain(|(p, _)| p != path);
}

/// Closes all idle pooled read-only connections across every database path (e.g. on process exit).
pub fn clear_all_read_pools() {
    let mut pool = READ_POOL.lock().unwrap_or_else(|p| p.into_inner());
    pool.generation = pool.generation.wrapping_add(1);
    pool.entries.clear();
}

pub fn refuse_opens(path: &Path) {
    WIPED.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashSet::new).insert(path.to_path_buf());
    clear_read_pool(path);
}

/// What a restart does, for tests that open the file again after a delete.
#[cfg(test)]
pub(crate) fn allow_opens(path: &Path) {
    WIPED.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashSet::new).remove(path);
}

fn opens_refused(path: &Path) -> bool {
    WIPED.lock().unwrap_or_else(|p| p.into_inner()).as_ref().is_some_and(|s| s.contains(path))
}

fn is_ready(path: &Path) -> bool {
    READY.lock().unwrap_or_else(|p| p.into_inner()).as_ref().is_some_and(|s| s.contains(path))
}

#[cfg(test)]
pub fn forget_ready(path: &Path) {
    if let Some(s) = READY.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        s.remove(path);
    }
    clear_read_pool(path);
}

fn mark_ready(path: &Path) {
    READY.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashSet::new).insert(path.to_path_buf());
}

/// Files made by a newer Moth that this process opened read-only; each is reported once.
static NEWER: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

fn note_newer(path: &Path) {
    let first = NEWER.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashSet::new).insert(path.to_path_buf());
    if first {
        log::error!("open: {} was made by a newer Moth (schema version above {}); opened read-only", path.display(), crate::schema::VERSION);
        crate::problems::record(
            moth_core::problem_report::ProblemKind::Sync,
            moth_core::i18n::i18n_key("This data was made by a newer Moth, so this older version only reads it. Update Moth to change anything."),
            None,
        );
    }
}

/// True when this process opened `path` read-only because a newer Moth made it.
pub fn is_newer_file(path: &Path) -> bool {
    NEWER.lock().unwrap_or_else(|p| p.into_inner()).as_ref().is_some_and(|s| s.contains(path))
}

const SYNCHRONOUS: &str = if cfg!(test) { "OFF" } else { "NORMAL" };

pub fn open(path: &Path) -> Result<Connection> {
    if opens_refused(path) {
        anyhow::bail!("Moth is deleting its data, so this was stopped.");
    }
    let mut conn = Connection::open(path)?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    #[cfg(test)]
    conn.pragma_update(None, "synchronous", SYNCHRONOUS)?;
    conn.pragma_update(None, "foreign_keys", true)?;
    let in_memory = path.as_os_str() == ":memory:";
    if !in_memory && is_ready(path) && has_schema(&conn)? {
        conn.pragma_update(None, "synchronous", SYNCHRONOUS)?;
        return Ok(conn);
    }
    let _single_flight = INIT_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if crate::schema::newer_than_this_build(&conn)? {
        conn.pragma_update(None, "query_only", true)?;
        note_newer(path);
        return Ok(conn);
    }
    clear_read_pool(path);
    init(&mut conn, path)?;
    if !in_memory {
        if let Some(dir) = path.parent() {
            if let Err(e) = crate::game_kinds::ensure(&conn, dir) {
                log::warn!("open: could not classify the library: {e:#}");
            }
        }
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", SYNCHRONOUS)?;
        mark_ready(path);
    }
    Ok(conn)
}

/// Checks out a read-only (`query_only = ON`) connection from the process pool, opening a fresh one
/// if none is idle. Reusing warm connections avoids repeated SQLite open + WAL shm setup on hot UI reads.
pub fn open_read(path: &Path) -> Result<ReadConn> {
    if opens_refused(path) {
        anyhow::bail!("Moth is deleting its data, so this was stopped.");
    }
    let in_memory = path.as_os_str() == ":memory:";
    if !in_memory && is_ready(path) {
        let current_id = current_file_id(path);
        let popped = {
            let mut pool = READ_POOL.lock().unwrap_or_else(|p| p.into_inner());
            let generation = pool.generation;
            let entry = pool.entries.iter().position(|(p, _)| p == path).and_then(|pos| {
                let mut item = pool.entries.remove(pos);
                let conn = item.1.pop();
                if !item.1.is_empty() {
                    pool.entries.push(item);
                }
                conn
            });
            entry.map(|c| (c, generation))
        };
        if let Some((pooled, generation)) = popped {
            let same_file = current_id.is_some_and(|id| id == pooled.file_id);
            if !same_file {
                clear_read_pool(path);
            } else if pooled.conn.pragma_query_value(None, "data_version", |r| r.get::<_, i64>(0)).is_ok() {
                return Ok(ReadConn {
                    path: path.to_path_buf(),
                    generation,
                    file_id: Some(pooled.file_id),
                    conn: Some(pooled.conn),
                });
            }
        }
    }
    let gen_before = READ_POOL.lock().unwrap_or_else(|p| p.into_inner()).generation;
    let id_before = if in_memory { None } else { current_file_id(path) };
    let conn = open(path)?;
    conn.pragma_update(None, "query_only", true)?;
    let id_after = if in_memory { None } else { current_file_id(path) };
    let file_id = if id_before.is_some() && id_before == id_after { id_after } else { None };
    Ok(ReadConn {
        path: path.to_path_buf(),
        generation: gen_before,
        file_id,
        conn: Some(conn),
    })
}

pub(crate) fn init(conn: &mut Connection, path: &Path) -> Result<()> {
    crate::schema::migrate(conn, path)
}

pub fn write<T, E: From<rusqlite::Error>>(conn: &Connection, f: impl FnOnce(&Connection) -> Result<T, E>) -> Result<T, E> {
    run_write(conn, f, E::from)
}

/// `write` for the commands whose error type is the message shown to the person.
pub fn write_msg<T>(conn: &Connection, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
    run_write(conn, f, |e| e.to_string())
}

thread_local! {
    static AFTER_COMMIT: std::cell::RefCell<Vec<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Runs `f` once the write this thread is inside has been saved; at once when no write is open. A write that
/// fails or rolls back drops it, so in-memory state never moves ahead of the database.
pub fn after_commit(conn: &Connection, f: impl FnOnce() + 'static) {
    if conn.is_autocommit() {
        f();
    } else {
        AFTER_COMMIT.with(|q| q.borrow_mut().push(Box::new(f)));
    }
}

fn queued_after_commit() -> usize {
    AFTER_COMMIT.with(|q| q.borrow().len())
}

fn settle_after_commit(keep: usize, saved: bool, nested: bool) {
    let run: Vec<Box<dyn FnOnce()>> = AFTER_COMMIT.with(|q| {
        let mut q = q.borrow_mut();
        match (saved, nested) {
            (true, false) => std::mem::take(&mut *q),
            (true, true) => Vec::new(),
            (false, _) => {
                q.truncate(keep);
                Vec::new()
            }
        }
    });
    run.into_iter().for_each(|f| f());
}

const BUSY_WARN: std::time::Duration = std::time::Duration::from_secs(1);

fn run_write<T, E>(conn: &Connection, f: impl FnOnce(&Connection) -> Result<T, E>, wrap: fn(rusqlite::Error) -> E) -> Result<T, E> {
    let nested = !conn.is_autocommit();
    if !nested {
        AFTER_COMMIT.with(|q| q.borrow_mut().clear());
    }
    let queued = queued_after_commit();
    let waiting = std::time::Instant::now();
    conn.execute_batch(if nested { "SAVEPOINT moth_write" } else { "BEGIN IMMEDIATE" }).map_err(wrap)?;
    if waiting.elapsed() >= BUSY_WARN {
        log::warn!("database busy: a write waited ms={}", waiting.elapsed().as_millis());
    }
    let outcome = f(conn).and_then(|v| {
        if conn.is_autocommit() {
            return Err(wrap(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ABORT), Some("the database undid this write before it could be saved".into()))));
        }
        conn.execute_batch(if nested { "RELEASE moth_write" } else { "COMMIT" }).map(|()| v).map_err(wrap)
    });
    if outcome.is_err() {
        if let Err(e) = conn.execute_batch(if nested { "ROLLBACK TO moth_write; RELEASE moth_write" } else { "ROLLBACK" }) {
            log::warn!("database: the rollback of a failed write did not run: {e}");
        }
    }
    settle_after_commit(queued, outcome.is_ok(), nested);
    outcome
}

pub(crate) fn has_schema(conn: &Connection) -> Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'profiles'",
        [],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn race(path: &Path, threads: usize) -> Vec<String> {
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(threads));
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                let (path, barrier) = (path.to_path_buf(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    open(&path).err().map(|e| format!("{e:#}"))
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().unwrap()).collect()
    }

    #[test]
    fn concurrent_first_opens_of_a_fresh_dir_all_succeed() {
        for round in 0..5 {
            let dir = std::env::temp_dir().join(format!("moth_db_race_{}_{round}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let errors = race(&dir.join("moth.sqlite3"), 6);
            std::fs::remove_dir_all(&dir).ok();
            assert!(errors.is_empty(), "round {round}: {errors:?}");
        }
    }
}

#[cfg(test)]
mod rolled_back_write_tests {
    use super::*;

    #[test]
    fn a_write_that_sqlite_already_rolled_back_is_an_error_not_a_success() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE t (x)").unwrap();
        let outcome: Result<(), rusqlite::Error> = write(&conn, |c| {
            c.execute("INSERT INTO t VALUES (1)", [])?;
            c.execute_batch("ROLLBACK")?;
            Ok(())
        });
        assert!(outcome.is_err());
        assert!(conn.is_autocommit());
        assert_eq!(conn.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}

#[cfg(test)]
mod open_tests {
    use super::*;

    #[test]
    fn a_file_is_set_up_once_in_wal_and_again_after_it_lost_its_schema() {
        let dir = std::env::temp_dir().join(format!("moth-db-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moth.sqlite3");
        let first = open(&path).unwrap();
        let mode: String = first.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode, "wal");
        assert!(is_ready(&path));
        drop(first);
        let again = open(&path).unwrap();
        assert!(has_schema(&again).unwrap());
        drop(again);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(dir.join(format!("moth.sqlite3{suffix}")));
        }
        let wiped = open(&path).unwrap();
        assert!(has_schema(&wiped).unwrap(), "a wiped file is created again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_made_by_a_newer_moth_opens_read_only_and_is_not_changed() {
        let dir = std::env::temp_dir().join(format!("moth-db-newer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moth.sqlite3");
        let conn = open(&path).unwrap();
        conn.pragma_update(None, "user_version", crate::schema::VERSION + 1).unwrap();
        conn.execute_batch("ALTER TABLE prefs ADD COLUMN from_the_future TEXT").unwrap();
        drop(conn);
        READY.lock().unwrap().as_mut().unwrap().remove(&path);
        let newer = open(&path).unwrap();
        assert!(is_newer_file(&path));
        assert!(newer.execute("UPDATE prefs SET hours_per_week = 99", []).is_err(), "writes are refused");
        let hours: f64 = newer.query_row("SELECT hours_per_week FROM prefs", [], |r| r.get(0)).unwrap();
        assert_ne!(hours, 99.0);
        assert_eq!(crate::schema::stored_version(&newer).unwrap(), crate::schema::VERSION + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_being_wiped_is_not_opened_or_recreated() {
        let dir = std::env::temp_dir().join(format!("moth-db-wiped-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moth.sqlite3");
        drop(open(&path).unwrap());
        refuse_opens(&path);
        assert!(open(&path).unwrap_err().to_string().contains("deleting"));
        assert!(open(Path::new(":memory:")).is_ok(), "other files are untouched");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod write_tests {
    use super::*;

    fn scratch() -> Connection {
        let conn = open(Path::new(":memory:")).unwrap();
        conn.execute_batch("CREATE TABLE scratch (x INTEGER)").unwrap();
        conn
    }

    fn count(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM scratch", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_write_commits_when_it_succeeds_and_rolls_back_when_it_fails() {
        let conn = scratch();
        write(&conn, |tx| Ok::<_, anyhow::Error>(tx.execute("INSERT INTO scratch VALUES (1)", [])?)).unwrap();
        assert_eq!(count(&conn), 1);
        let failed: Result<()> = write(&conn, |tx| {
            tx.execute("INSERT INTO scratch VALUES (2)", [])?;
            anyhow::bail!("stop")
        });
        assert!(failed.is_err());
        assert_eq!(count(&conn), 1);
        assert!(conn.is_autocommit());
    }

    #[test]
    fn a_nested_write_joins_the_outer_one_and_rolls_back_alone() {
        let conn = scratch();
        let outcome: Result<()> = write(&conn, |tx| {
            tx.execute("INSERT INTO scratch VALUES (1)", [])?;
            let inner: Result<()> = write(tx, |t| {
                t.execute("INSERT INTO scratch VALUES (2)", [])?;
                anyhow::bail!("inner fails")
            });
            assert!(inner.is_err());
            write(tx, |t| Ok::<_, anyhow::Error>(t.execute("INSERT INTO scratch VALUES (3)", [])?))?;
            Ok(())
        });
        outcome.unwrap();
        let rows: Vec<i64> = conn.prepare("SELECT x FROM scratch ORDER BY x").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(rows, vec![1, 3]);
        let whole: Result<()> = write(&conn, |tx| {
            write(tx, |t| Ok::<_, anyhow::Error>(t.execute("INSERT INTO scratch VALUES (9)", [])?))?;
            anyhow::bail!("outer fails")
        });
        assert!(whole.is_err());
        assert_eq!(count(&conn), 2, "an inner write that succeeded goes with its outer one");
    }

    #[test]
    fn a_string_error_write_rolls_back_too() {
        let conn = scratch();
        let failed: Result<(), String> = write_msg(&conn, |tx| {
            tx.execute("INSERT INTO scratch VALUES (1)", []).map_err(|e| e.to_string())?;
            Err("no".to_string())
        });
        assert_eq!(failed.unwrap_err(), "no");
        assert_eq!(count(&conn), 0);
    }

    #[test]
    fn after_commit_runs_only_once_the_outer_write_is_saved() {
        let conn = open(std::path::Path::new(":memory:")).unwrap();
        let ran = std::rc::Rc::new(std::cell::Cell::new(0));
        let bump = |n: i32| {
            let ran = ran.clone();
            move || ran.set(ran.get() + n)
        };
        let _ = write(&conn, |c| {
            after_commit(c, bump(1));
            Err::<(), rusqlite::Error>(rusqlite::Error::QueryReturnedNoRows)
        });
        assert_eq!(ran.get(), 0, "a failed write drops it");
        write(&conn, |c| {
            after_commit(c, bump(10));
            let _ = write(c, |c| {
                after_commit(c, bump(100));
                Err::<(), rusqlite::Error>(rusqlite::Error::QueryReturnedNoRows)
            });
            write(c, |c| {
                after_commit(c, bump(1000));
                Ok::<_, rusqlite::Error>(())
            })?;
            assert_eq!(ran.get(), 0, "nothing runs before the outer commit");
            Ok::<_, rusqlite::Error>(())
        })
        .unwrap();
        assert_eq!(ran.get(), 1010, "the rolled-back inner step never runs");
        after_commit(&conn, bump(1));
        assert_eq!(ran.get(), 1011, "outside a write it runs at once");
    }

    #[test]
    fn a_read_then_write_waits_for_the_other_writer_instead_of_failing_on_commit() {
        let dir = std::env::temp_dir().join(format!("moth-db-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moth.sqlite3");
        let a = open(&path).unwrap();
        a.execute_batch("CREATE TABLE scratch (x INTEGER); INSERT INTO scratch VALUES (0)").unwrap();
        let b = open(&path).unwrap();
        let (started, go) = std::sync::mpsc::channel();
        let other = std::thread::spawn(move || {
            write(&b, |tx| {
                started.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(300));
                Ok::<_, anyhow::Error>(tx.execute("UPDATE scratch SET x = x + 1", [])?)
            })
            .unwrap();
        });
        go.recv().unwrap();
        write(&a, |tx| {
            let seen: i64 = tx.query_row("SELECT x FROM scratch", [], |r| r.get(0))?;
            assert_eq!(seen, 1, "the read happens after the other writer committed");
            Ok::<_, anyhow::Error>(tx.execute("UPDATE scratch SET x = ?1", [seen + 1])?)
        })
        .unwrap();
        other.join().unwrap();
        let end: i64 = a.query_row("SELECT x FROM scratch", [], |r| r.get(0)).unwrap();
        assert_eq!(end, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_source_file_outside_db_rs_opens_a_transaction_of_its_own() {
        let forbidden = [".transaction(", "transaction_with_behavior", "unchecked_transaction", ".savepoint(", "new_unchecked", "\"BEGIN", "\"COMMIT", "\"SAVEPOINT", "\"RELEASE", "\"ROLLBACK"];
        let mut offenders = Vec::new();
        let mut dirs = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                    continue;
                }
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if !name.ends_with(".rs") || name == "db.rs" || name == "tests.rs" || name.ends_with("_tests.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                let production = text.split("#[cfg(test)]").next().unwrap_or("");
                for word in forbidden {
                    if production.contains(word) {
                        offenders.push(format!("{} uses {word}", path.display()));
                    }
                }
            }
        }
        assert!(offenders.is_empty(), "use db::write: {offenders:#?}");
    }
}

#[cfg(test)]
mod read_pool_tests {
    use super::*;

    fn pooled_count(path: &Path) -> usize {
        READ_POOL
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entries
            .iter()
            .find(|(p, _)| p == path)
            .map_or(0, |(_, v)| v.len())
    }

    #[test]
    fn open_read_reuses_pooled_connections_enforces_query_only_and_sees_new_writes() {
        if std::env::var_os("MOTH_POOL_TEST").is_none() {
            let name = "db::read_pool_tests::open_read_reuses_pooled_connections_enforces_query_only_and_sees_new_writes";
            let alone = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", name]).env("MOTH_POOL_TEST", "1").output().unwrap();
            assert!(alone.status.success(), "{}", String::from_utf8_lossy(&alone.stdout));
            assert!(String::from_utf8_lossy(&alone.stdout).contains("1 passed"));
            return;
        }
        let dir = std::env::temp_dir().join(format!("moth-db-read-pool-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moth.sqlite3");

        let writer = open(&path).unwrap();
        writer.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('pool_probe', 'v1')", []).unwrap();

        {
            let ro = open_read(&path).unwrap();
            let v: String = ro.query_row("SELECT value FROM install WHERE key = 'pool_probe'", [], |r| r.get(0)).unwrap();
            assert_eq!(v, "v1");
            assert!(ro.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('pool_probe', 'bad')", []).is_err(), "pooled conn must remain query_only");
        }
        assert_eq!(pooled_count(&path), 1, "first read conn returns to pool on drop");

        writer.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('pool_probe', 'v2')", []).unwrap();
        {
            let ro = open_read(&path).unwrap();
            assert_eq!(pooled_count(&path), 0, "checkout took the pooled conn");
            let v: String = ro.query_row("SELECT value FROM install WHERE key = 'pool_probe'", [], |r| r.get(0)).unwrap();
            assert_eq!(v, "v2", "reused WAL read conn sees subsequent writes");
        }
        assert_eq!(pooled_count(&path), 1);

        // Concurrent checkouts above the cap return at most MAX_READ_CONNS_PER_PATH.
        let held: Vec<ReadConn> = (0..(MAX_READ_CONNS_PER_PATH + 2)).map(|_| open_read(&path).unwrap()).collect();
        drop(held);
        assert_eq!(pooled_count(&path), MAX_READ_CONNS_PER_PATH);

        // Replacing the file on disk (new inode on Unix) drains ALL stale pooled connections, not just one.
        #[cfg(unix)]
        {
            drop(writer);
            let replacement = dir.join("moth-new.sqlite3");
            let new_w = open(&replacement).unwrap();
            new_w.execute("INSERT OR REPLACE INTO install (key, value) VALUES ('pool_probe', 'replaced')", []).unwrap();
            let _: (i64, i64, i64) = new_w.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
            drop(new_w);
            forget_ready(&replacement);
            let _ = std::fs::remove_file(dir.join("moth.sqlite3-wal"));
            let _ = std::fs::remove_file(dir.join("moth.sqlite3-shm"));
            std::fs::rename(&replacement, &path).unwrap();
            let ro = open_read(&path).unwrap();
            let v: String = ro.query_row("SELECT value FROM install WHERE key = 'pool_probe'", [], |r| r.get(0)).unwrap();
            assert_eq!(v, "replaced");
            assert_eq!(pooled_count(&path), 0, "all stale pooled connections for the old inode were drained");
            drop(ro);
            assert_eq!(pooled_count(&path), 1, "only the fresh replacement connection entered the pool");
        }

        // Wipe drains idle connections and invalidates in-flight checkouts.
        let in_flight = open_read(&path).unwrap();
        refuse_opens(&path);
        assert_eq!(pooled_count(&path), 0);
        drop(in_flight);
        assert_eq!(pooled_count(&path), 0);
        assert!(open_read(&path).is_err());

        allow_opens(&path);
        forget_ready(&path);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
