//! Why HowLongToBeat lengths couldn't be fetched, and when to try again. Pure: kinds, wording and the
//! retry schedule only. src-tauri/src/hltb_status.rs stores it. See src-tauri/README.md "Lengths".

use serde::{Deserialize, Serialize};

use crate::i18n::{tr, tr_plural_with, tr_with, Lang};

/// Why a run could not read HowLongToBeat. "This game isn't listed" is not one of these: that is a
/// normal answer and is not stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// The site answered 401 or 403.
    Blocked,
    /// The site answered 429.
    RateLimited,
    /// No answer within the time limit.
    TimedOut,
    /// The site's search address could not be found or answered nothing for many games.
    NoSearch,
    /// Any other failure: no connection, a server error.
    Unreachable,
}

impl Problem {
    pub fn from_http(code: u16) -> Self {
        match code {
            401 | 403 => Self::Blocked,
            429 => Self::RateLimited,
            404 | 405 | 410 => Self::NoSearch,
            _ => Self::Unreachable,
        }
    }

    /// One fact, no fix: the fix is in the sentence around it.
    pub fn reason(self, lang: Lang) -> String {
        match self {
            Self::Blocked => tr(lang, "HowLongToBeat refused the request"),
            Self::RateLimited => tr(lang, "HowLongToBeat asked Moth to slow down"),
            Self::TimedOut => tr(lang, "HowLongToBeat didn't answer in time"),
            Self::NoSearch => tr(lang, "HowLongToBeat's search has changed"),
            Self::Unreachable => tr(lang, "HowLongToBeat can't be reached"),
        }
    }

    /// The sentence for a game with no length while this problem stands. The card's box offers the fixes beside it.
    pub fn game_note(self, lang: Lang) -> String {
        tr_with(lang, "{}. Moth uses IGDB meanwhile.", &[&self.reason(lang)])
    }
}

/// What was stored after the last run that could not read HowLongToBeat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub problem: Problem,
    /// UTC, RFC 3339: when the problem first appeared.
    pub since: String,
    /// Runs in a row that failed; sets the wait.
    pub tries: u32,
    /// UTC, RFC 3339: the earliest time to try again.
    pub retry_at: String,
    /// The Moth version that ran into it. Empty in files from before 0.1.6.
    #[serde(default)]
    pub version: String,
}

/// Minutes to wait after the nth failed run in a row: 15 minutes, 1 hour, 4 hours, then 12 hours.
pub fn wait_minutes(tries: u32) -> i64 {
    match tries {
        0 | 1 => 15,
        2 => 60,
        3 => 240,
        _ => 720,
    }
}

/// The status after one more failed run. `previous` keeps `since`; a different problem restarts the schedule.
pub fn failed_again(previous: Option<&Status>, problem: Problem, now: chrono::DateTime<chrono::Utc>) -> Status {
    let same = previous.filter(|p| p.problem == problem);
    let tries = same.map_or(0, |p| p.tries) + 1;
    let since = previous.map_or_else(|| now.to_rfc3339(), |p| p.since.clone());
    Status { problem, since, tries, retry_at: (now + chrono::Duration::minutes(wait_minutes(tries))).to_rfc3339(), version: String::new() }
}

/// A stored status whose time has come; a garbled time counts as due, so a bad file never blocks retries.
pub fn retry_due(status: &Status, now: chrono::DateTime<chrono::Utc>) -> bool {
    chrono::DateTime::parse_from_rfc3339(&status.retry_at).map_or(true, |at| now >= at)
}

/// The Notifications entry: title and a line saying why and what happens next. Its button (Type lengths) is the page's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HltbNotice {
    pub title: String,
    pub sub: String,
}

/// `missing`: how many queued games have no length, when known.
pub fn notice(status: &Status, lang: Lang, missing: Option<usize>) -> HltbNotice {
    let reason = status.problem.reason(lang);
    let sub = match missing.filter(|n| *n > 0) {
        Some(n) => tr_plural_with(lang, n as i64, "{2}. Moth uses IGDB meanwhile; {1} game has no length.", "{2}. Moth uses IGDB meanwhile; {1} games have no length.", &[&reason]),
        None => status.problem.game_note(lang),
    };
    HltbNotice { title: tr(lang, "Game lengths can't be fetched"), sub }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32) -> chrono::DateTime<chrono::Utc> {
        chrono::Utc.with_ymd_and_hms(2026, 12, 3, h, m, 0).unwrap()
    }

    #[test]
    fn http_answers_map_to_a_problem() {
        assert_eq!(Problem::from_http(403), Problem::Blocked);
        assert_eq!(Problem::from_http(401), Problem::Blocked);
        assert_eq!(Problem::from_http(429), Problem::RateLimited);
        assert_eq!(Problem::from_http(404), Problem::NoSearch);
        assert_eq!(Problem::from_http(500), Problem::Unreachable);
    }

    #[test]
    fn the_wait_grows_with_each_failed_run_in_a_row_and_stops_at_twelve_hours() {
        let waits: Vec<i64> = (1..=6).map(wait_minutes).collect();
        assert_eq!(waits, [15, 60, 240, 720, 720, 720]);
    }

    #[test]
    fn a_repeated_problem_keeps_its_start_and_lengthens_the_wait() {
        let first = failed_again(None, Problem::RateLimited, at(10, 0));
        assert_eq!((first.tries, first.since.as_str()), (1, at(10, 0).to_rfc3339().as_str()));
        assert!(!retry_due(&first, at(10, 14)) && retry_due(&first, at(10, 15)));
        let second = failed_again(Some(&first), Problem::RateLimited, at(10, 15));
        assert_eq!((second.tries, second.since.as_str()), (2, first.since.as_str()));
        assert!(!retry_due(&second, at(11, 14)) && retry_due(&second, at(11, 15)));
    }

    #[test]
    fn a_different_problem_restarts_the_schedule_but_keeps_the_start() {
        let first = failed_again(None, Problem::Blocked, at(10, 0));
        let again = failed_again(Some(&first), Problem::TimedOut, at(10, 20));
        assert_eq!((again.problem, again.tries, again.since.as_str()), (Problem::TimedOut, 1, first.since.as_str()));
    }

    #[test]
    fn a_garbled_retry_time_is_due() {
        let status = Status { problem: Problem::Unreachable, since: String::new(), tries: 1, retry_at: "soon".into(), version: String::new() };
        assert!(retry_due(&status, at(10, 0)));
    }

    #[test]
    fn the_notice_names_the_problem_and_what_happens_next() {
        let status = failed_again(None, Problem::RateLimited, at(10, 0));
        let n = notice(&status, Lang::English, Some(3));
        assert_eq!(n.title, "Game lengths can't be fetched");
        assert_eq!(n.sub, "HowLongToBeat asked Moth to slow down. Moth uses IGDB meanwhile; 3 games have no length.");
        assert_eq!(notice(&status, Lang::English, Some(1)).sub, "HowLongToBeat asked Moth to slow down. Moth uses IGDB meanwhile; 1 game has no length.");
        for unknown in [None, Some(0)] {
            assert_eq!(notice(&status, Lang::English, unknown).sub, "HowLongToBeat asked Moth to slow down. Moth uses IGDB meanwhile.");
        }
        assert!(!n.sub.contains("Extra sources") && !n.sub.contains("Settings"));
    }

    #[test]
    fn every_problem_has_its_own_plain_reason() {
        let all = [Problem::Blocked, Problem::RateLimited, Problem::TimedOut, Problem::NoSearch, Problem::Unreachable];
        let reasons: std::collections::HashSet<String> = all.iter().map(|p| p.reason(Lang::English)).collect();
        assert_eq!(reasons.len(), all.len());
        assert_eq!(Problem::Blocked.game_note(Lang::English), "HowLongToBeat refused the request. Moth uses IGDB meanwhile.");
    }
}
