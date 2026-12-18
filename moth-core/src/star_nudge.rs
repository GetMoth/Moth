//! Star Moth on GitHub: the one-time nudge on Plan, its trigger, and the words of GitHub's device flow.
//! The flow itself runs in `src-tauri/src/github_star.rs`; the token it gets never leaves that file.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::i18n::i18n_key;

/// The Client ID of GetMoth's "Moth Tracker" GitHub App (github.com/apps/moth-tracker; Starring read/write only, Device Flow on).
pub const GITHUB_CLIENT_ID: &str = "Iv23liWB1jL100tJ3qVe";
pub const REPO: &str = "GetMoth/Moth";
/// The synced setting: `not_shown`, `starred` or `snoozed:YYYY-MM-DD` (the first day the nudge shows again).
pub const STATE_KEY: &str = "star_nudge";
pub const STATES: &[&str] = &["not_shown", "starred"];
pub const NOT_SHOWN: &str = "not_shown";
pub const STARRED: &str = "starred";
pub const SNOOZED_PREFIX: &str = "snoozed:";
pub const SNOOZE_DAYS: u64 = 7;
pub const NOT_SET_UP: &str = i18n_key("Starring Moth on GitHub isn't set up in this copy of Moth.");

pub fn client_id() -> Option<&'static str> {
    client_id_in(GITHUB_CLIENT_ID)
}

pub fn client_id_in(id: &str) -> Option<&str> {
    let id = id.trim();
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')).then_some(id)
}

pub fn snoozed_until(state: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(state.strip_prefix(SNOOZED_PREFIX)?, "%Y-%m-%d").ok()
}

pub fn state_allowed(state: &str) -> bool {
    STATES.contains(&state) || snoozed_until(state).is_some()
}

/// Whether the local `star_nudge` state outranks one sent by another device: `starred` stays over everything, and a later snooze stays over an earlier one or `not_shown`.
pub fn keeps_current(here: &str, sent: &str) -> bool {
    if !state_allowed(sent) || here == STARRED {
        return true;
    }
    if sent == STARRED {
        return false;
    }
    match (snoozed_until(here), snoozed_until(sent)) {
        (Some(h), Some(s)) => h >= s,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => true,
    }
}

/// The stored state after "Not now" on `today`.
pub fn snooze_from(today: NaiveDate) -> String {
    format!("{SNOOZED_PREFIX}{}", today + chrono::Days::new(SNOOZE_DAYS))
}

/// What decides whether the Plan nudge shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NudgeIn<'a> {
    pub state: &'a str,
    pub first_run_open: bool,
    pub recording: bool,
    pub today: NaiveDate,
}

pub fn show_nudge(input: &NudgeIn) -> bool {
    input.state != STARRED && !input.first_run_open && !input.recording && snoozed_until(input.state).is_none_or(|until| input.today >= until)
}

/// What the screens need: whether to show the Plan line, and whether the About row may run the flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StarNudge {
    pub show: bool,
    pub available: bool,
}

/// Where the device flow is. `expires_in` is GitHub's own lifetime of the code, in seconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum StarFlow {
    Idle,
    Waiting { user_code: String, verification_uri: String, expires_in: u32 },
    Done,
    Expired,
    Denied,
    Refused,
    Offline,
}

/// GitHub's answer to `POST /login/device/code`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u32,
    #[serde(default = "default_interval")]
    pub interval: u32,
}

fn default_interval() -> u32 {
    5
}

pub fn parse_device_code(body: &str) -> Option<DeviceCode> {
    let code: DeviceCode = serde_json::from_str(body).ok()?;
    let plain = |s: &str| !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c.is_control());
    (plain(&code.device_code) && plain(&code.user_code) && code.verification_uri.starts_with("https://github.com/") && plain(&code.verification_uri) && code.expires_in > 0).then_some(code)
}

/// One answer of `POST /login/oauth/access_token`. `Token` is dropped as soon as the star is set.
#[derive(PartialEq, Eq)]
pub enum Poll {
    Token(String),
    Pending,
    SlowDown,
    Expired,
    Denied,
    Unreadable,
}

impl std::fmt::Debug for Poll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Poll::Token(_) => f.write_str("Token(..)"),
            Poll::Pending => f.write_str("Pending"),
            Poll::SlowDown => f.write_str("SlowDown"),
            Poll::Expired => f.write_str("Expired"),
            Poll::Denied => f.write_str("Denied"),
            Poll::Unreadable => f.write_str("Unreadable"),
        }
    }
}

#[derive(Deserialize)]
struct PollAnswer {
    access_token: Option<String>,
    error: Option<String>,
}

pub fn parse_poll(body: &str) -> Poll {
    let Ok(answer) = serde_json::from_str::<PollAnswer>(body) else { return Poll::Unreadable };
    match (answer.access_token, answer.error.as_deref()) {
        (Some(token), None) if !token.is_empty() => Poll::Token(token),
        (_, Some("authorization_pending")) => Poll::Pending,
        (_, Some("slow_down")) => Poll::SlowDown,
        (_, Some("expired_token")) => Poll::Expired,
        (_, Some("access_denied")) => Poll::Denied,
        _ => Poll::Unreadable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(n: u64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 16).unwrap() + chrono::Days::new(n)
    }

    fn shows(state: &str, today: NaiveDate) -> bool {
        show_nudge(&NudgeIn { state, first_run_open: false, recording: false, today })
    }

    #[test]
    fn the_nudge_shows_during_normal_use_and_never_after_a_star() {
        assert!(shows(NOT_SHOWN, day(0)));
        assert!(!shows(STARRED, day(0)));
    }

    #[test]
    fn the_nudge_never_shows_during_first_run_or_while_recording() {
        assert!(!show_nudge(&NudgeIn { state: NOT_SHOWN, first_run_open: true, recording: false, today: day(0) }));
        assert!(!show_nudge(&NudgeIn { state: NOT_SHOWN, first_run_open: false, recording: true, today: day(0) }));
    }

    #[test]
    fn not_now_hides_the_nudge_for_a_week_and_each_not_now_snoozes_again() {
        let first = snooze_from(day(0));
        assert!(!shows(&first, day(0)));
        assert!(!shows(&first, day(6)));
        assert!(shows(&first, day(7)));
        let second = snooze_from(day(7));
        assert!(!shows(&second, day(13)));
        assert!(shows(&second, day(14)));
        assert!(state_allowed(&first));
    }

    #[test]
    fn an_unreadable_snooze_reads_as_not_snoozed() {
        assert!(shows("snoozed:soon", day(0)));
        assert!(!state_allowed("snoozed:soon"));
    }

    #[test]
    fn keeps_current_prefers_starred_then_later_snooze_then_not_shown() {
        assert!(keeps_current(STARRED, "snoozed:2026-12-31"));
        assert!(keeps_current(STARRED, NOT_SHOWN));
        assert!(!keeps_current("snoozed:2026-12-31", STARRED));
        assert!(!keeps_current(NOT_SHOWN, STARRED));
        assert!(keeps_current("snoozed:2026-12-30", "snoozed:2026-12-20"));
        assert!(keeps_current("snoozed:2026-12-30", "snoozed:2026-12-30"));
        assert!(!keeps_current("snoozed:2026-12-20", "snoozed:2026-12-30"));
        assert!(keeps_current("snoozed:2026-12-20", NOT_SHOWN));
        assert!(!keeps_current(NOT_SHOWN, "snoozed:2026-12-20"));
        assert!(keeps_current(NOT_SHOWN, "snoozed:soon"));
    }

    #[test]
    fn the_shipped_client_id_is_the_moth_tracker_app_and_bad_ids_are_refused() {
        assert_eq!(client_id(), Some("Iv23liWB1jL100tJ3qVe"));
        assert_eq!(client_id_in(" Iv23liAbC.d_e-F "), Some("Iv23liAbC.d_e-F"));
        assert_eq!(client_id_in("a b"), None);
    }

    #[test]
    fn github_answers_read_as_their_poll_steps() {
        assert_eq!(parse_poll(r#"{"access_token":"gho_x","token_type":"bearer","scope":""}"#), Poll::Token("gho_x".into()));
        assert_eq!(parse_poll(r#"{"error":"authorization_pending"}"#), Poll::Pending);
        assert_eq!(parse_poll(r#"{"error":"slow_down","interval":10}"#), Poll::SlowDown);
        assert_eq!(parse_poll(r#"{"error":"expired_token"}"#), Poll::Expired);
        assert_eq!(parse_poll(r#"{"error":"access_denied"}"#), Poll::Denied);
        assert_eq!(parse_poll(r#"{"error":"incorrect_client_credentials"}"#), Poll::Unreadable);
        assert_eq!(format!("{:?}", parse_poll(r#"{"access_token":"gho_secret"}"#)), "Token(..)");
        assert!(parse_device_code(r#"{"device_code":"d","user_code":"WDJB-MJHT","verification_uri":"https://evil.example/login/device","expires_in":900,"interval":5}"#).is_none());
    }
}
