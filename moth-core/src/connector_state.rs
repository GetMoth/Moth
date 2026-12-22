//! One store connector's state and the words its row and inbox item use (v22 request 08). Plain
//! data in, plain data out: the caller passes how long ago the last good sync was, so the same
//! row reads "Refreshed just now" and then "Last refreshed 3 h ago" without a clock in here.
//! Rationale in src-tauri/README.md, "Connector rows".

use serde::Serialize;

use crate::error_catalog::{classify, CatalogKind, Source};
use crate::game_card::Tone;
use crate::i18n::{self, tr, tr_plural, tr_plural_with, tr_with, Lang};

/// A refresh older than this reads "Last refreshed" and offers a quiet Refresh.
pub const STALE_AFTER_SECS: i64 = 3600;
/// A failing sync whose last good run is older than this is "keeps failing" and reaches the inbox.
pub const KEEPS_FAILING_AFTER_SECS: i64 = 24 * 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ConnectorState {
    NotConnected,
    Connecting,
    Connected,
    Syncing,
    LastSynced,
    Failed,
    KeepsFailing,
    /// The store answered in a shape this version can't read; Moth makes no call to it until an update.
    Changed,
    LoginExpired,
    KeyringLocked,
    TurnedOffByUser,
    TurnedOffRemote,
}

/// What the caller knows about one connector.
#[derive(Debug, Clone, Default)]
pub struct StateIn {
    pub name: String,
    pub connected: bool,
    /// A sign-in window or paste is open.
    pub connecting: bool,
    pub syncing: bool,
    /// Games done and games in total while a sync runs, when the store gives a total.
    pub progress: Option<(u32, u32)>,
    pub games: u32,
    /// Seconds since the last good sync; none when it never synced.
    pub last_sync_secs: Option<i64>,
    pub last_error: Option<String>,
    /// The store refused the sign-in, known by kind rather than from `last_error`'s words.
    pub login_expired: bool,
    /// The keyring holding the sign-in is locked.
    pub locked: bool,
    pub off_by_user: bool,
    /// The update manifest turned this source off for everyone.
    pub off_by_moth: bool,
    /// This version couldn't read the store's answer (a typed `UnreadableAnswer` on a store, `broken_in`
    /// on an unofficial connector): Moth doesn't try it again until a newer version runs.
    pub changed_until_update: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum LineActionKind {
    Connect,
    Cancel,
    Retry,
    TryAgain,
    Reconnect,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LineAction {
    pub kind: LineActionKind,
    pub label: String,
}

/// The "Why?" popover on a source Moth turned off.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WhyCopy {
    pub button: String,
    pub title: String,
    pub body: String,
}

/// The inbox item a state earns: login expired, keyring locked, failing for over a day, or a store this
/// version can't read.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LineInbox {
    pub title: String,
    pub sub: String,
    /// None: the item only informs (a store this version can't read has nothing to press).
    pub action: Option<LineAction>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ConnectorLine {
    pub state: ConnectorState,
    /// Phosphor icon name (without `ph-`) beside the line; none for a plain "Not connected".
    pub icon: Option<String>,
    pub tone: Tone,
    pub text: String,
    /// The state's own button: Connect, Cancel, Retry, Try again or Reconnect.
    pub action: Option<LineAction>,
    /// The quiet Sync now beside a line that is over an hour old.
    pub sync_now: bool,
    pub why: Option<WhyCopy>,
    pub inbox: Option<LineInbox>,
}

/// "just now", "20 min ago", "3 h ago", "2 days ago".
pub fn relative_age(lang: Lang, secs: i64) -> String {
    let secs = secs.max(0);
    if secs < 90 {
        tr(lang, "just now")
    } else if secs < 3600 {
        tr_with(lang, "{} min ago", &[&((secs + 30) / 60).to_string()])
    } else if secs < 86_400 {
        tr_with(lang, "{} h ago", &[&(secs / 3600).to_string()])
    } else {
        tr_plural(lang, secs / 86_400, "{} day ago", "{} days ago")
    }
}

pub fn login_expired(error: &str) -> bool {
    classify(error, Source::Store) == Some(CatalogKind::StoreLoginExpired)
}

/// The Changed line's words: "Can't read the game list from GOG".
pub fn cant_read(lang: Lang, name: &str) -> String {
    tr_with(lang, "Can't read the game list from {}", &[name])
}

/// What comes under it: the store isn't asked again until a newer Moth runs.
pub fn needs_update(lang: Lang) -> String {
    tr(lang, "Moth needs an update.")
}

/// Both as one message, for a toast or a refused sync.
pub fn cant_read_sentence(lang: Lang, name: &str) -> String {
    tr_with(lang, "{}. {}", &[&cant_read(lang, name), &needs_update(lang)])
}

pub fn derive(i: &StateIn) -> ConnectorState {
    use ConnectorState as S;
    if i.off_by_moth {
        return S::TurnedOffRemote;
    }
    if i.off_by_user {
        return S::TurnedOffByUser;
    }
    if i.locked {
        return S::KeyringLocked;
    }
    if i.connecting {
        return S::Connecting;
    }
    if !i.connected {
        return if i.last_error.is_some() { S::Failed } else { S::NotConnected };
    }
    if i.syncing {
        return S::Syncing;
    }
    if i.changed_until_update {
        return S::Changed;
    }
    if i.login_expired || i.last_error.as_deref().is_some_and(login_expired) {
        return S::LoginExpired;
    }
    if i.last_error.is_some() {
        return if i.last_sync_secs.is_some_and(|s| s >= KEEPS_FAILING_AFTER_SECS) { S::KeepsFailing } else { S::Failed };
    }
    if i.last_sync_secs.is_some_and(|s| s >= STALE_AFTER_SECS) { S::LastSynced } else { S::Connected }
}

pub(crate) fn plural_grouped(lang: Lang, n: i64, one: &str, other: &str) -> String {
    let text = tr_plural(lang, n, one, other);
    if n.abs() < 1000 {
        return text;
    }
    text.replacen(&n.to_string(), &i18n::group(lang, n), 1)
}

fn games_prefix(lang: Lang, games: u32) -> String {
    if games == 0 {
        String::new()
    } else {
        format!("{} \u{b7} ", plural_grouped(lang, i64::from(games), "{} game", "{} games"))
    }
}

fn action(lang: Lang, kind: LineActionKind, label: &str) -> LineAction {
    LineAction { kind, label: tr(lang, label) }
}

fn days_phrase(lang: Lang, secs: i64) -> String {
    let days = secs / 86_400;
    if days <= 1 { tr(lang, "a day") } else { tr_plural(lang, days, "{} day", "{} days") }
}

pub fn line(lang: Lang, i: &StateIn) -> ConnectorLine {
    use ConnectorState as S;
    let state = derive(i);
    let name = i.name.as_str();
    let age = i.last_sync_secs.map(|s| relative_age(lang, s));
    let mut out = ConnectorLine { state, icon: None, tone: Tone::Plain, text: String::new(), action: None, sync_now: false, why: None, inbox: None };
    match state {
        S::NotConnected => out.text = tr(lang, "Not connected"),
        S::Connecting => {
            out.icon = Some("hourglass".into());
            out.text = tr(lang, "Waiting for the store window");
            out.action = Some(action(lang, LineActionKind::Cancel, "Cancel"));
        }
        S::Connected => {
            out.icon = Some("check-circle".into());
            out.tone = Tone::Good;
            out.text = tr_with(lang, "{}Refreshed {}", &[&games_prefix(lang, i.games), &age.unwrap_or_else(|| tr(lang, "just now"))]);
        }
        S::LastSynced => {
            out.icon = Some("clock".into());
            out.text = tr_with(lang, "{}Last refreshed {}", &[&games_prefix(lang, i.games), &age.unwrap_or_default()]);
            out.sync_now = true;
        }
        S::Syncing => {
            out.icon = Some("arrows-clockwise".into());
            out.text = match i.progress {
                Some((done, total)) if total > 0 => tr_plural_with(lang, total.into(), "Refreshing \u{b7} {2} of {1} game", "Refreshing \u{b7} {2} of {1} games", &[&done.to_string()]),
                _ => tr(lang, "Refreshing"),
            };
        }
        S::Failed => {
            out.icon = Some("warning-circle".into());
            out.tone = Tone::Late;
            out.text = if i.connected { tr(lang, "Refresh failed.") } else { tr(lang, "Can't connect.") };
            out.action = Some(action(lang, LineActionKind::Retry, "Retry"));
        }
        S::KeepsFailing => {
            out.icon = Some("warning-circle".into());
            out.tone = Tone::Late;
            let secs = i.last_sync_secs.unwrap_or(KEEPS_FAILING_AFTER_SECS);
            out.text = tr_with(lang, "Not refreshed for {}.", &[&days_phrase(lang, secs)]);
            let again = action(lang, LineActionKind::TryAgain, "Try again");
            out.inbox = Some(LineInbox { title: tr_with(lang, "{} not refreshed for {}", &[name, &days_phrase(lang, secs)]), sub: tr(lang, "Refresh keeps failing."), action: Some(again.clone()) });
            out.action = Some(again);
        }
        S::Changed => {
            out.icon = Some("warning-circle".into());
            out.tone = Tone::Late;
            out.text = cant_read(lang, name);
            let again = action(lang, LineActionKind::TryAgain, "Try again");
            out.why = Some(WhyCopy { button: tr(lang, "Why?"), title: cant_read(lang, name), body: needs_update(lang) });
            out.inbox = Some(LineInbox { title: cant_read(lang, name), sub: needs_update(lang), action: Some(again.clone()) });
            out.action = Some(again);
        }
        S::LoginExpired => {
            out.icon = Some("warning-circle".into());
            out.tone = Tone::Late;
            out.text = tr_with(lang, "{} sign-in expired.", &[name]);
            let reconnect = action(lang, LineActionKind::Reconnect, "Reconnect");
            out.inbox = Some(LineInbox { title: tr_with(lang, "{} sign-in expired", &[name]), sub: tr(lang, "Reconnect to refresh."), action: Some(reconnect.clone()) });
            out.action = Some(reconnect);
        }
        S::KeyringLocked => {
            out.icon = Some("lock-key".into());
            out.tone = Tone::Late;
            out.text = tr(lang, "Keyring locked. Unlock it, then retry.");
            let retry = action(lang, LineActionKind::Retry, "Retry");
            out.inbox = Some(LineInbox { title: tr(lang, "Keyring locked"), sub: tr_with(lang, "Unlock it to sign in to {}.", &[name]), action: Some(retry.clone()) });
            out.action = Some(retry);
        }
        S::TurnedOffByUser => {
            out.icon = Some("pause-circle".into());
            out.text = tr(lang, "Refreshing paused");
        }
        S::TurnedOffRemote => {
            out.icon = Some("pause-circle".into());
            out.text = tr(lang, "Stopped working.");
            out.why = Some(WhyCopy {
                button: tr(lang, "Why?"),
                title: tr_with(lang, "Why did {} stop?", &[name]),
                body: tr_with(lang, "Moth can't read {} anymore and paused it.", &[name]),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ConnectorState as S;

    fn base() -> StateIn {
        StateIn { name: "Epic".into(), connected: true, games: 1032, last_sync_secs: Some(5), ..Default::default() }
    }

    #[test]
    fn age_reads_in_plain_steps() {
        assert_eq!(relative_age(Lang::English, 10), "just now");
        assert_eq!(relative_age(Lang::English, 20 * 60), "20 min ago");
        assert_eq!(relative_age(Lang::English, 3 * 3600 + 100), "3 h ago");
        assert_eq!(relative_age(Lang::English, 2 * 86_400 + 5), "2 days ago");
        assert_eq!(relative_age(Lang::English, 86_400), "1 day ago");
        assert_eq!(relative_age(Lang::English, -4), "just now");
    }

    #[test]
    fn under_an_hour_has_no_button_and_over_an_hour_gets_a_quiet_one() {
        let fresh = line(Lang::English, &base());
        assert_eq!((fresh.state, fresh.text.as_str(), fresh.sync_now), (S::Connected, "1,032 games \u{b7} Refreshed just now", false));
        let twenty = line(Lang::English, &StateIn { last_sync_secs: Some(1200), ..base() });
        assert_eq!((twenty.state, twenty.text.as_str(), twenty.sync_now), (S::Connected, "1,032 games \u{b7} Refreshed 20 min ago", false));
        let stale = line(Lang::English, &StateIn { last_sync_secs: Some(3 * 3600), games: 64, ..base() });
        assert_eq!((stale.state, stale.text.as_str(), stale.sync_now), (S::LastSynced, "64 games \u{b7} Last refreshed 3 h ago", true));
        assert_eq!(derive(&StateIn { last_sync_secs: Some(3599), ..base() }), S::Connected);
        assert_eq!(derive(&StateIn { last_sync_secs: Some(3600), ..base() }), S::LastSynced);
    }

    #[test]
    fn a_running_sync_names_the_count_only_when_the_store_gave_a_total() {
        assert_eq!(line(Lang::English, &StateIn { syncing: true, progress: Some((18, 48)), ..base() }).text, "Refreshing \u{b7} 18 of 48 games");
        assert_eq!(line(Lang::English, &StateIn { syncing: true, ..base() }).text, "Refreshing");
        assert_eq!(line(Lang::English, &StateIn { syncing: true, progress: Some((3, 0)), ..base() }).text, "Refreshing");
        let one = |lang| line(lang, &StateIn { syncing: true, progress: Some((1, 1)), ..base() }).text;
        assert_eq!(one(Lang::English), "Refreshing \u{b7} 1 of 1 game");
        assert_eq!(one(Lang::German), "Aktualisiere \u{b7} 1 von 1 Spiel");
        assert_eq!(one(Lang::Finnish), "Haetaan uudelleen \u{b7} 1 / 1 peli");
        assert_eq!(line(Lang::German, &StateIn { syncing: true, progress: Some((18, 48)), ..base() }).text, "Aktualisiere \u{b7} 18 von 48 Spielen");
    }

    #[test]
    fn connecting_and_not_connected_and_failed_to_connect() {
        let idle = StateIn { connected: false, ..base() };
        assert_eq!(line(Lang::English, &idle).text, "Not connected");
        assert!(line(Lang::English, &idle).icon.is_none());
        let waiting = line(Lang::English, &StateIn { connecting: true, ..idle.clone() });
        assert_eq!((waiting.state, waiting.action.map(|a| a.label)), (S::Connecting, Some("Cancel".into())));
        let failed = line(Lang::English, &StateIn { last_error: Some("HTTP 500".into()), ..idle });
        assert_eq!((failed.state, failed.text.as_str()), (S::Failed, "Can't connect."));
        assert!(failed.inbox.is_none());
    }

    #[test]
    fn a_failure_is_quiet_until_it_has_lasted_a_day() {
        let soon = line(Lang::English, &StateIn { last_error: Some("HTTP 500".into()), last_sync_secs: Some(3 * 3600), ..base() });
        assert_eq!((soon.state, soon.text.as_str()), (S::Failed, "Refresh failed."));
        assert!(soon.inbox.is_none());
        let long = line(Lang::English, &StateIn { name: "Xbox".into(), last_error: Some("HTTP 500".into()), last_sync_secs: Some(2 * 86_400 + 60), ..base() });
        assert_eq!((long.state, long.text.as_str()), (S::KeepsFailing, "Not refreshed for 2 days."));
        let inbox = long.inbox.expect("inbox");
        assert_eq!((inbox.title.as_str(), inbox.sub.as_str(), inbox.action.map(|a| a.label).unwrap_or_default().as_str()), ("Xbox not refreshed for 2 days", "Refresh keeps failing.", "Try again"));
        assert_eq!(derive(&StateIn { last_error: Some("HTTP 500".into()), last_sync_secs: Some(86_400), ..base() }), S::KeepsFailing);
        assert_eq!(derive(&StateIn { last_error: Some("HTTP 500".into()), last_sync_secs: None, ..base() }), S::Failed);
    }

    #[test]
    fn an_expired_login_asks_for_reconnect_and_reaches_the_inbox() {
        let l = line(Lang::English, &StateIn { last_error: Some("couldn't refresh the Epic sign-in (it may have expired)".into()), ..base() });
        assert_eq!(l.state, S::LoginExpired);
        assert_eq!(l.text, "Epic sign-in expired.");
        assert_eq!(l.action.map(|a| (a.kind, a.label)), Some((LineActionKind::Reconnect, "Reconnect".into())));
        let inbox = l.inbox.expect("inbox");
        assert_eq!((inbox.title.as_str(), inbox.sub.as_str()), ("Epic sign-in expired", "Reconnect to refresh."));
        assert_eq!(derive(&StateIn { last_error: Some("Melde dich erneut an, damit weiter aktualisiert wird.".into()), login_expired: true, ..base() }), S::LoginExpired, "known by kind, in any language");
    }

    #[test]
    fn a_locked_keyring_wins_over_a_missing_connection() {
        let l = line(Lang::English, &StateIn { name: "GOG".into(), connected: false, locked: true, ..base() });
        assert_eq!(l.state, S::KeyringLocked);
        let inbox = l.inbox.expect("inbox");
        assert_eq!((inbox.title.as_str(), inbox.sub.as_str(), inbox.action.map(|a| a.label).unwrap_or_default().as_str()), ("Keyring locked", "Unlock it to sign in to GOG.", "Retry"));
    }

    #[test]
    fn turned_off_by_you_and_by_moth() {
        let by_you = line(Lang::English, &StateIn { off_by_user: true, ..base() });
        assert_eq!((by_you.state, by_you.text.as_str(), by_you.why.is_none()), (S::TurnedOffByUser, "Refreshing paused", true));
        let by_moth = line(Lang::English, &StateIn { name: "Nintendo".into(), off_by_moth: true, off_by_user: true, ..base() });
        assert_eq!(by_moth.state, S::TurnedOffRemote);
        assert_eq!(by_moth.text, "Stopped working.");
        let why = by_moth.why.expect("why");
        assert_eq!(why.title, "Why did Nintendo stop?");
        assert!(why.body == "Moth can't read Nintendo anymore and paused it.");
        assert!(by_moth.inbox.is_none());
    }

    #[test]
    fn only_four_states_reach_the_inbox() {
        let inboxed = |i: StateIn| line(Lang::English, &i).inbox.is_some();
        assert!(!inboxed(base()));
        assert!(!inboxed(StateIn { syncing: true, ..base() }));
        assert!(!inboxed(StateIn { last_sync_secs: Some(9 * 3600), ..base() }));
        assert!(!inboxed(StateIn { off_by_user: true, ..base() }));
        assert!(inboxed(StateIn { locked: true, ..base() }));
        assert!(inboxed(StateIn { changed_until_update: true, ..base() }));
    }

    #[test]
    fn a_store_this_version_cannot_read_waits_for_an_update_with_manual_try_again() {
        let gog = line(Lang::English, &StateIn { name: "GOG".into(), changed_until_update: true, last_error: None, ..base() });
        assert_eq!((gog.state, gog.text.as_str(), gog.tone), (S::Changed, "Can't read the game list from GOG", Tone::Late));
        let why = gog.why.expect("the second line");
        assert_eq!((why.title.as_str(), why.body.as_str()), ("Can't read the game list from GOG", "Moth needs an update."));
        let again = LineAction { kind: LineActionKind::TryAgain, label: "Try again".into() };
        assert_eq!(gog.action.as_ref(), Some(&again), "manual Try again is offered");
        assert!(!gog.sync_now, "no quiet Refresh");
        let inbox = gog.inbox.expect("an inbox item");
        assert_eq!((inbox.title.as_str(), inbox.sub.as_str(), inbox.action), ("Can't read the game list from GOG", "Moth needs an update.", Some(again)));
        assert_eq!(cant_read_sentence(Lang::English, "Steam"), "Can't read the game list from Steam. Moth needs an update.");
        let text_only = StateIn { last_error: Some("GOG sent a library page Moth could not read, so the reload was stopped.".into()), ..base() };
        assert_eq!(derive(&text_only), S::Failed, "the words of an error never classify it");
        assert_eq!(derive(&StateIn { changed_until_update: true, off_by_user: true, ..base() }), S::TurnedOffByUser);
    }
}
