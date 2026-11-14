//! Notification permission in context (v20 §8.9): Moth asks the first time a
//! reminder or alert is requested, never at launch. The words are built here;
//! the platform adapter owns the real permission call and reports its answer.

use serde::{Deserialize, Serialize};

use crate::i18n::{tr, tr_with, Lang};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PermissionState {
    /// Moth has not asked yet.
    #[default]
    Unasked,
    Granted,
    Denied,
}

impl PermissionState {
    pub fn as_str(self) -> &'static str {
        match self {
            PermissionState::Unasked => "unasked",
            PermissionState::Granted => "granted",
            PermissionState::Denied => "denied",
        }
    }

    pub fn parse(text: &str) -> Self {
        match text {
            "granted" => PermissionState::Granted,
            "denied" => PermissionState::Denied,
            _ => PermissionState::Unasked,
        }
    }
}

/// Why the dialog opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskReason {
    Release { game: String },
    Night { game: String, day: String },
    Settings,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PermissionKind {
    pub icon: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PermissionView {
    pub state: PermissionState,
    /// False once granted: the caller goes straight on to what the person asked for.
    pub should_ask: bool,
    pub title: String,
    pub why: String,
    pub kinds: Vec<PermissionKind>,
    pub note: String,
    pub not_now: String,
    pub allow: String,
    /// Said after the request was saved anyway when the person tapped Not now: the reminder or
    /// alert exists but cannot fire until notifications are allowed.
    pub declined_note: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PermissionAnswer {
    pub state: PermissionState,
    pub toast: Option<String>,
}

pub fn blocked_toast(lang: Lang) -> String {
    tr(lang, "Notifications are blocked. Allow them in your system settings.")
}

pub fn declined_note(lang: Lang) -> String {
    tr(lang, "Saved. Moth can't notify you until you allow notifications in Settings.")
}

pub fn allowed_toast(lang: Lang) -> String {
    tr(lang, "Notifications are on.")
}

fn why(lang: Lang, reason: &AskReason) -> String {
    match reason {
        AskReason::Release { game } => tr_with(lang, "So Moth can tell you the day {} comes out.", &[game]),
        AskReason::Night { game, day } => tr_with(lang, "So Moth can remind you about {} on {} evening.", &[game, day]),
        AskReason::Settings => tr(lang, "So reminders and alerts can reach you, even when Moth is closed."),
    }
}

pub fn view(lang: Lang, state: PermissionState, reason: &AskReason) -> PermissionView {
    let kind = |icon: &str, text: &str| PermissionKind { icon: icon.into(), text: tr(lang, text) };
    PermissionView {
        state,
        should_ask: state != PermissionState::Granted,
        title: tr(lang, "Let Moth send notifications?"),
        why: why(lang, reason),
        kinds: vec![
            kind("calendar-check", "Release alerts for games you're watching"),
            kind("moon-stars", "Free-night reminders you ask for"),
            kind("chart-line", "A Sunday recap, if you want one"),
        ],
        note: tr(lang, "At most one a day. Pick which ones in Settings any time."),
        not_now: tr(lang, "Not now"),
        allow: tr(lang, "Allow"),
        declined_note: declined_note(lang),
    }
}

pub fn answer(lang: Lang, state: PermissionState) -> PermissionAnswer {
    let toast = match state {
        PermissionState::Granted => Some(allowed_toast(lang)),
        PermissionState::Denied => Some(blocked_toast(lang)),
        PermissionState::Unasked => None,
    };
    PermissionAnswer { state, toast }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_shapes_the_sentence_and_granted_skips_the_ask() {
        let release = view(Lang::English, PermissionState::Unasked, &AskReason::Release { game: "Silksong".into() });
        assert_eq!(release.why, "So Moth can tell you the day Silksong comes out.");
        assert!(release.should_ask && release.note.starts_with("At most one a day."));
        let night = view(Lang::English, PermissionState::Denied, &AskReason::Night { game: "Hades".into(), day: "Sat 26 Sep".into() });
        assert!(night.why.contains("Hades on Sat 26 Sep evening") && night.should_ask);
        assert!(!view(Lang::English, PermissionState::Granted, &AskReason::Settings).should_ask);
        assert_eq!(release.declined_note, "Saved. Moth can't notify you until you allow notifications in Settings.");
    }

    #[test]
    fn states_round_trip_and_unknown_text_is_unasked() {
        for s in [PermissionState::Unasked, PermissionState::Granted, PermissionState::Denied] {
            assert_eq!(PermissionState::parse(s.as_str()), s);
        }
        assert_eq!(PermissionState::parse("???"), PermissionState::Unasked);
    }

    #[test]
    fn answers_carry_the_toast_and_not_now_is_silent() {
        assert_eq!(answer(Lang::English, PermissionState::Denied).toast.as_deref(), Some(blocked_toast(Lang::English).as_str()));
        assert!(answer(Lang::English, PermissionState::Unasked).toast.is_none());
    }
}
