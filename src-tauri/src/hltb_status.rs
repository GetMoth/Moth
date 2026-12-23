//! Whether the last run could read HowLongToBeat, kept in `hltb_status.json` so the app can say why games have no
//! length and Moth can try again later by itself. The file exists only while a problem stands. The kinds, wording
//! and retry schedule are in `moth_core::hltb_problem`. See src-tauri/README.md "Lengths".

use std::path::Path;

use chrono::{DateTime, Utc};
use moth_core::hltb_problem::{self as problem, Problem, Status};

const FILE: &str = "hltb_status.json";

/// A problem another version of Moth ran into is due at once: an update may have fixed how Moth asks.
pub fn load(data_dir: &Path) -> Option<Status> {
    let doc = crate::json_io::read_json(&data_dir.join(FILE)).ok()?;
    let mut status: Status = serde_json::from_value(doc).ok()?;
    if status.version != env!("CARGO_PKG_VERSION") {
        status.tries = 0;
        status.retry_at = status.since.clone();
    }
    Some(status)
}

/// What a run found out: a problem is stored (with a longer wait each time in a row), no problem removes the file.
pub fn record(data_dir: &Path, run: Option<Problem>, now: DateTime<Utc>) {
    record_paused(data_dir, run, now, None);
}

/// `record`, where a 429's `Retry-After` (`pause_secs`) moves the next try later than the usual wait.
pub fn record_paused(data_dir: &Path, run: Option<Problem>, now: DateTime<Utc>, pause_secs: Option<u64>) {
    let path = data_dir.join(FILE);
    let Some(found) = run else {
        if path.exists() {
            if let Err(e) = std::fs::remove_file(&path) {
                log::warn!("hltb status could not be cleared reason={}", moth_core::diag_log::value(&e.to_string()));
            }
        }
        return;
    };
    let mut status = problem::failed_again(load(data_dir).as_ref(), found, now);
    status.version = env!("CARGO_PKG_VERSION").to_string();
    if let Some(secs) = pause_secs {
        let until = now + chrono::Duration::seconds(secs as i64);
        if DateTime::parse_from_rfc3339(&status.retry_at).map_or(true, |at| at < until) {
            status.retry_at = until.to_rfc3339();
        }
    }
    match serde_json::to_value(&status) {
        Ok(doc) => {
            if let Err(e) = crate::json_io::write_json(&path, &doc) {
                log::warn!("hltb status could not be saved reason={}", moth_core::diag_log::value(&format!("{e:#}")));
            }
        }
        Err(e) => log::warn!("hltb status could not be written reason={}", moth_core::diag_log::value(&e.to_string())),
    }
}

/// HowLongToBeat asked Moth to slow down, or refused it (a 401/403 or its bot check), and the wait is not over: no lookup is sent.
pub fn lookups_held(data_dir: &Path, now: DateTime<Utc>) -> bool {
    load(data_dir).is_some_and(|s| matches!(s.problem, Problem::RateLimited | Problem::Blocked) && !problem::retry_due(&s, now))
}

/// The Notifications entry and the game cards read this.
pub fn current_problem(data_dir: &Path) -> Option<Problem> {
    load(data_dir).map(|s| s.problem)
}

/// The Notifications entry while a problem stands, with how many queued games wait for a length (Plan's own count).
#[tauri::command(async)]
pub fn get_hltb_notice(state: tauri::State<crate::commands::AppState>) -> Option<problem::HltbNotice> {
    let status = load(&state.data_dir)?;
    let conn = state.open_read().ok();
    let lang = conn.as_deref().map(crate::repo::language).unwrap_or_default();
    let missing = conn.as_deref().and_then(|c| crate::tonight::build_view(c, &state.data_dir).ok()).map(|v| v.plan.no_length_games.len());
    Some(problem::notice(&status, lang, missing))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-hltb-status-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn at(h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 3, h, 0, 0).unwrap()
    }

    #[test]
    fn a_wait_left_by_another_version_is_over_after_the_update() {
        let dir = dir("update");
        record(&dir, Some(Problem::Blocked), at(10));
        assert!(lookups_held(&dir, at(10)));
        let path = dir.join(FILE);
        let mut doc = crate::json_io::read_json(&path).unwrap();
        doc.as_object_mut().unwrap().remove("version");
        crate::json_io::write_json(&path, &doc).unwrap();
        assert!(!lookups_held(&dir, at(10)));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_problem_is_kept_with_a_longer_wait_each_run_and_a_good_run_removes_it() {
        let dir = dir("keep");
        assert!(load(&dir).is_none());
        record(&dir, Some(Problem::Blocked), at(10));
        record(&dir, Some(Problem::Blocked), at(11));
        let status = load(&dir).unwrap();
        assert_eq!((status.problem, status.tries), (Problem::Blocked, 2));
        assert_eq!(current_problem(&dir), Some(Problem::Blocked));
        record(&dir, None, at(12));
        assert!(load(&dir).is_none() && !&dir.join(FILE).exists(), "it clears by itself when HowLongToBeat works again");
        record(&dir, None, at(13));
    }

    #[test]
    fn a_garbled_file_reads_as_no_problem_and_the_next_run_replaces_it() {
        let dir = dir("garbled");
        std::fs::write(dir.join(FILE), "not json").unwrap();
        assert!(load(&dir).is_none());
        record(&dir, Some(Problem::TimedOut), at(10));
        assert_eq!(load(&dir).map(|s| (s.problem, s.tries)), Some((Problem::TimedOut, 1)));
    }

    #[test]
    fn a_429_waits_at_least_its_retry_after_and_a_rate_limit_or_refusal_holds_lookups() {
        let dir = dir("paused");
        record_paused(&dir, Some(Problem::RateLimited), at(10), Some(6 * 3600));
        assert_eq!(load(&dir).unwrap().retry_at, at(16).to_rfc3339());
        assert!(lookups_held(&dir, at(15)) && !lookups_held(&dir, at(16)));
        record_paused(&dir, Some(Problem::RateLimited), at(17), Some(1));
        assert!(load(&dir).unwrap().retry_at > (at(17) + chrono::Duration::seconds(1)).to_rfc3339(), "the usual wait when it is longer");
        record(&dir, Some(Problem::Blocked), at(18));
        assert!(lookups_held(&dir, at(18)), "a bot check is stored as Blocked and holds a manual Refresh too");
        record(&dir, Some(Problem::TimedOut), at(19));
        assert!(!lookups_held(&dir, at(19)), "other problems keep the normal lookups");
        std::fs::remove_dir_all(dir).ok();
    }
}
