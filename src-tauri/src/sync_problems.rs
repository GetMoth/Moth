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

/// Drops any kept failures for a forgotten device (and any network failures for its dropped addresses,
/// or all network failures when no LAN peers remain).
pub fn forget_device(conn: &Connection, device: &str, dropped_addrs: &[String], no_lan_peers: bool) {
    prune_failures(conn, Some(device), dropped_addrs, no_lan_peers);
}

/// Drops kept network failures for removed LAN peer addresses (or all network failures when no peers remain).
pub fn prune_network(conn: &Connection, dropped_addrs: &[String], no_lan_peers: bool) {
    prune_failures(conn, None, dropped_addrs, no_lan_peers);
}

fn prune_failures(conn: &Connection, device: Option<&str>, dropped_addrs: &[String], no_lan_peers: bool) {
    let owner = device.map(moth_core::events::sessions::owner_of);
    let before = load(conn);
    if before.failures.is_empty() {
        return;
    }
    let mut after = before.clone();
    after.failures.retain(|f| {
        let same_device = owner.is_some_and(|o| f.device.as_deref().is_some_and(|d| moth_core::events::sessions::owner_of(d) == o));
        let dropped_network = f.via == SyncVia::Network && (no_lan_peers || f.detail.as_deref().is_some_and(|d| dropped_addrs.iter().any(|a| a == d)));
        !same_device && !dropped_network
    });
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
        log::warn!("sync problems not pruned reason={}", moth_core::diag_log::value(&e.to_string()));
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

    #[test]
    fn forgetting_a_device_drops_its_problems_and_keeps_other_peers() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let kept_folder = SyncFailure { step: SyncStep::Receive, reason: SyncReason::FileDamaged, via: SyncVia::Folder, device: Some("dc".into()), detail: None };
        let kept_lan = SyncFailure { step: SyncStep::Reach, reason: SyncReason::NoAnswer, via: SyncVia::Network, device: None, detail: Some("10.0.0.2:47210".into()) };
        let forgotten_folder = SyncFailure { step: SyncStep::Receive, reason: SyncReason::FileDamaged, via: SyncVia::Folder, device: Some("db".into()), detail: None };
        let forgotten_lan = SyncFailure { step: SyncStep::Reach, reason: SyncReason::NoAnswer, via: SyncVia::Network, device: None, detail: Some("10.0.0.1:47210".into()) };
        record(&conn, &ALL_WAYS, vec![kept_folder.clone(), kept_lan.clone(), forgotten_folder, forgotten_lan]);

        forget_device(&conn, "db", &["10.0.0.1:47210".into()], false);
        assert_eq!(load(&conn).failures, vec![kept_folder.clone(), kept_lan]);

        forget_device(&conn, "dc", &[], true);
        assert!(load(&conn).failures.is_empty());
        let rows: i64 = conn.query_row("SELECT count(*) FROM install WHERE key = ?1", [KEY], |r| r.get(0)).unwrap();
        assert_eq!(rows, 0);
    }
}
