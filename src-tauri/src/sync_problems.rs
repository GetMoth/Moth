use chrono::TimeZone;
use rusqlite::{Connection, OptionalExtension};

use moth_core::i18n::Lang;
use moth_core::sync_failure::{after_pass, problems_view, LastSync, SyncFailure, SyncProblems, SyncVia};

const KEY: &str = "sync_last_problems";

/// Every way a manual "Sync now" passes over.
pub const ALL_WAYS: [SyncVia; 3] = [SyncVia::Folder, SyncVia::Drive, SyncVia::Network];

pub fn load(conn: &Connection) -> LastSync {
    let text: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [KEY], |r| r.get(0)).optional().ok().flatten();
    text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Keeps what a pass over `ran` found next to the other ways' problems; a way that ran clean forgets its own.
pub fn record(conn: &Connection, ran: &[SyncVia], failures: Vec<SyncFailure>) {
    let before = load(conn);
    let after = after_pass(&before, ran, failures, chrono::Utc::now().timestamp());
    if after == before {
        return;
    }
    let written = if after.failures.is_empty() {
        conn.execute("DELETE FROM install WHERE key = ?1", [KEY])
    } else {
        let Ok(text) = serde_json::to_string(&after) else { return };
        conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![KEY, text])
    };
    if let Err(e) = written {
        log::warn!("sync problems not kept reason={}", moth_core::diag_log::value(&e.to_string()));
    }
}

fn local(secs: i64) -> chrono::NaiveDateTime {
    chrono::Local.timestamp_opt(secs, 0).single().map_or_else(|| chrono::Local::now().naive_local(), |t| t.naive_local())
}

/// The kept problems as Sync status and Notifications show them; `name` finds a device's name by id.
pub fn view(conn: &Connection, lang: Lang, name: &dyn Fn(&str) -> Option<String>) -> Option<SyncProblems> {
    let last = load(conn);
    problems_view(lang, &last, local(last.at), chrono::Local::now().naive_local(), name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::sync_failure::{SyncReason, SyncStep};

    fn failure(reason: SyncReason, via: SyncVia) -> SyncFailure {
        SyncFailure { step: SyncStep::Reach, reason, via, device: Some("db".into()), detail: None }
    }

    #[test]
    fn problems_are_kept_across_reads_and_go_once_the_way_syncs_clean() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        record(&conn, &ALL_WAYS, vec![failure(SyncReason::FileDamaged, SyncVia::Folder), failure(SyncReason::NoAnswer, SyncVia::Network)]);
        let names = |id: &str| (id == "db").then(|| "Mira's phone".to_string());
        let v = view(&conn, Lang::English, &names).unwrap();
        assert_eq!((v.title.as_str(), v.failures.len()), ("Last sync had 2 problems", 2));
        assert_eq!(v.failures[0].fix.as_ref().unwrap().label, "Ask Mira's phone to send again");
        record(&conn, &[SyncVia::Folder], vec![]);
        assert_eq!(load(&conn).failures, vec![failure(SyncReason::NoAnswer, SyncVia::Network)]);
        record(&conn, &ALL_WAYS, vec![]);
        assert!(view(&conn, Lang::English, &names).is_none());
        let rows: i64 = conn.query_row("SELECT count(*) FROM install WHERE key = ?1", [KEY], |r| r.get(0)).unwrap();
        assert_eq!(rows, 0, "a clean sync leaves no row behind");
    }

    #[test]
    fn an_unreadable_row_reads_as_no_problems() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO install (key, value) VALUES (?1, 'not json')", [KEY]).unwrap();
        assert_eq!(load(&conn), LastSync::default());
    }
}
