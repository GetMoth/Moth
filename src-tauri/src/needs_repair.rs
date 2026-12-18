use std::collections::HashSet;
use std::sync::Mutex;

use rusqlite::Connection;

use moth_core::error_catalog::CatalogKind;
use moth_core::problem_report::ProblemKind;

/// The event log and a table disagree after a migration step. The step changed nothing; the open
/// goes on without it (see src-tauri/README.md "Degraded open").
#[derive(Debug)]
pub struct Mismatch(pub String);

impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Mismatch {}

pub fn mismatch(message: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(Mismatch(message.into()))
}

static FLAGGED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn key(conn: &Connection) -> String {
    conn.path().unwrap_or("").to_string()
}

pub fn is_set(conn: &Connection) -> bool {
    FLAGGED.lock().unwrap_or_else(|p| p.into_inner()).as_ref().is_some_and(|s| s.contains(&key(conn)))
}

/// Runs one migration step. A mismatch is recorded as a problem and flags the database; any other
/// error still fails the open, so a locked file is retried rather than skipped.
pub fn degrade_on_mismatch(conn: &Connection, step: &str, result: anyhow::Result<()>) -> anyhow::Result<()> {
    match result {
        Err(e) if e.downcast_ref::<Mismatch>().is_some() => {
            let first_lines: String = format!("{e:#}").lines().take(5).collect::<Vec<_>>().join("\n");
            log::error!("open: {step} skipped: {first_lines}");
            crate::problems::record_catalog(ProblemKind::Sync, CatalogKind::SyncPausedForRepair, Some(&format!("{step} skipped\n{first_lines}")));
            crate::reports::state::set_failing_step(step);
            FLAGGED.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashSet::new).insert(key(conn));
            Ok(())
        }
        other => other,
    }
}

/// Sync passes stop here while a database is flagged.
pub fn refuse_sync(conn: &Connection) -> anyhow::Result<()> {
    if is_set(conn) {
        anyhow::bail!("sync is paused: the data needs repair");
    }
    Ok(())
}
