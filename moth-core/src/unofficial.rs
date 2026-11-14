//! Experimental connectors (Phase 15b): the PlayStation and Nintendo play-time connectors read
//! services Sony and Nintendo haven't published. Everything about them says so (the maintainer, 2026-10-16:
//! "state it clearly that it's unofficial and experimental"): one switch in Settings → Stores, off by
//! default, and nothing unofficial shows while it's off; the "Unofficial · Experimental" tag on every
//! row and dialog; the warning before anything is entered; and a plain "Stopped working" when the
//! service changes, with no retrying until the next app update. Pure: copy and the rules.

use serde::Serialize;

pub use crate::remote_play::UNOFFICIAL_TAG;

/// The Settings switch's storage key.
pub const TOGGLE_KEY: &str = "experimental_connectors";

/// Everything pure about one experimental store. Adding a store adds one row to `SPECS`; the I/O
/// half is a `SourceConnector` in `src-tauri/src/connectors/`.
pub struct Spec {
    pub id: &'static str,
    pub name: &'static str,
    pub company: &'static str,
    /// The vendor app whose data Moth reads.
    pub their_app: &'static str,
    /// Prefix of the `store_account` the games are kept under: `<prefix>:<account>`.
    pub bucket_prefix: &'static str,
    /// The row's sentence while not connected.
    pub summary: &'static str,
    pub title: &'static str,
    /// An extra warning after the three shared ones.
    pub extra_warning: Option<&'static str>,
    pub requirement: Option<&'static str>,
    pub steps: &'static [&'static str],
    pub open_label: &'static str,
    pub open_url: &'static str,
    pub field_label: &'static str,
    pub field_placeholder: &'static str,
}

static SPECS: [Spec; 2] = [
    Spec {
        id: "playstation",
        name: "PlayStation",
        company: "Sony",
        their_app: "the PlayStation App",
        bucket_prefix: "playstation",
        summary: "Play time per game for PS4 and PS5, from the PlayStation App's play history.",
        title: "Connect PlayStation",
        extra_warning: None,
        requirement: None,
        steps: &[
            "Sign in on playstation.com in your browser.",
            "In the same browser, open the sign-in token page below. It shows a line like {\"npsso\":\"…\"}.",
            "Copy the 64 characters between the last quotes and paste them here.",
        ],
        open_label: "Open the token page",
        open_url: "https://ca.account.sony.com/api/v1/ssocookie",
        field_label: "Sign-in token (npsso)",
        field_placeholder: "64 letters and digits",
    },
    Spec {
        id: "nintendo",
        name: "Nintendo Switch",
        company: "Nintendo",
        their_app: "the Nintendo Switch Parental Controls app",
        bucket_prefix: "switch",
        summary: "Daily play time per game, from Nintendo's Parental Controls app.",
        title: "Connect Nintendo Switch",
        extra_warning: Some("Moth reads the daily play summaries only; it changes no Parental Controls setting."),
        requirement: Some("This works only if your Switch is already set up in Nintendo's Parental Controls app. Moth won't ask you to set that up just for this."),
        steps: &[
            "Open the Nintendo Account sign-in below and sign in.",
            "On the \"Linking an External Account\" page, right-click \"Select this person\" and copy the link.",
            "Paste the link here. It starts with npf54789befb391a838://auth.",
        ],
        open_label: "Open the Nintendo sign-in",
        open_url: "",
        field_label: "The copied link",
        field_placeholder: "npf54789befb391a838://auth#…",
    },
];

/// One experimental store: a handle on its row in `SPECS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Connector(&'static Spec);

impl std::fmt::Debug for Spec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id)
    }
}

impl PartialEq for Spec {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Spec {}

impl std::hash::Hash for Spec {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

#[allow(non_upper_case_globals)]
impl Connector {
    pub const PlayStation: Connector = Connector(&SPECS[0]);
    pub const Nintendo: Connector = Connector(&SPECS[1]);

    /// Every store, in the order Settings lists them.
    pub fn all() -> impl Iterator<Item = Connector> {
        SPECS.iter().map(Connector)
    }

    pub fn id(self) -> &'static str {
        self.0.id
    }

    pub fn from_id(id: &str) -> Option<Connector> {
        Connector::all().find(|c| c.id() == id)
    }

    pub fn name(self) -> &'static str {
        self.0.name
    }

    pub fn company(self) -> &'static str {
        self.0.company
    }

    pub fn bucket_prefix(self) -> &'static str {
        self.0.bucket_prefix
    }

    fn their_app(self) -> &'static str {
        self.0.their_app
    }
}

/// The connect dialog's words. The warning comes first, before anything is entered.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ConnectCopy {
    pub title: String,
    pub tag: String,
    /// What it reads, that it can stop working, the token, the terms: one sentence each.
    pub warnings: Vec<String>,
    /// Only Nintendo: what has to be set up already.
    pub requirement: Option<String>,
    /// The steps, in order.
    pub steps: Vec<String>,
    /// The page the first step opens.
    pub open_label: String,
    pub open_url: String,
    pub field_label: String,
    pub field_placeholder: String,
    pub agree_label: String,
    pub connect_label: String,
    pub cancel_label: String,
}

pub fn connect_copy(c: Connector) -> ConnectCopy {
    let (co, app) = (c.company(), c.their_app());
    let mut warnings = vec![
        format!(
            "{co} doesn't offer this. Moth reads the same play history {app} shows, through a service {co} hasn't published. It can stop working at any time, and Moth will tell you when it does."
        ),
        format!("The sign-in token works like your password. Moth keeps it only on this device, in the system keychain (the Keystore on Android; on a computer, a protected file if the keychain is unavailable or refuses), and sends it to {co} only."),
        format!("Using it may not be allowed by {co}'s terms. Moth can't promise your account won't be affected."),
    ];
    let spec = c.0;
    warnings.extend(spec.extra_warning.map(String::from));
    ConnectCopy {
        title: spec.title.into(),
        tag: UNOFFICIAL_TAG.into(),
        warnings,
        requirement: spec.requirement.map(String::from),
        steps: spec.steps.iter().map(|x| x.to_string()).collect(),
        open_label: spec.open_label.into(),
        open_url: spec.open_url.into(),
        field_label: spec.field_label.into(),
        field_placeholder: spec.field_placeholder.into(),
        agree_label: "I understand this is unofficial and experimental".into(),
        connect_label: "Connect".into(),
        cancel_label: "Cancel".into(),
    }
}

/// What the caller knows about one connector.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectorIn {
    pub connected: bool,
    pub games: u32,
    /// "today", "4 days ago"
    pub synced: Option<String>,
    /// The short reason the last sync failed, when it did and the service still answers.
    pub last_error: Option<String>,
    /// Set when the service changed shape: the app version that saw it. Moth doesn't try again
    /// until a newer version is running.
    pub broken_in: Option<String>,
    /// Switched off on this device: no calls, no background fetches.
    pub off: bool,
    /// Seconds since the last good sync; none when it never synced.
    pub last_sync_secs: Option<i64>,
    /// The update manifest turned this connector off for everyone.
    pub off_remote: bool,
}

/// GOG and Epic are community-documented, PlayStation and Nintendo are unofficial: all four carry the Experimental label and an off switch.
pub fn is_experimental_store(id: &str) -> bool {
    matches!(id, "gog" | "epic" | "playstation" | "nintendo")
}

/// What a refused action says while the store's connector is switched off on this device.
pub fn turned_off_message(name: &str) -> String {
    format!("{name} is turned off on this device. Turn it on in Settings, Stores.")
}

/// The toast after a connector's off switch changes. Turning off keeps the sign-in, the games and the hours.
pub fn off_toast(store: &str, off: bool) -> String {
    let name = match store {
        "gog" => "GOG",
        "epic" => "Epic",
        "playstation" => "PlayStation",
        "nintendo" => "Nintendo Switch",
        other => other,
    };
    if off {
        format!("{name} turned off on this device. Moth makes no calls to it; your games and hours stay.")
    } else {
        format!("{name} turned on. It refreshes again with the next refresh.")
    }
}

/// Whether a sync may run now: not while it's marked broken by this same app version.
pub fn may_sync(broken_in: Option<&str>, app_version: &str) -> bool {
    broken_in.is_none_or(|v| v != app_version)
}

pub fn stopped_working(c: Connector) -> String {
    format!("Stopped working · {} changed something", c.company())
}

/// Calm words for a refused sign-in; the sign-in is not tried again by itself until the person acts
/// or the backoff has passed.
pub fn sign_in_again() -> String {
    "Sign in again to keep refreshing.".into()
}

/// After the `fails`-th refused sign-in in a row, how long automatic syncs wait: 1 hour, doubling,
/// never more than a day.
pub fn retry_after_secs(fails: u32) -> i64 {
    let hours = 1i64 << fails.saturating_sub(1).min(5);
    hours.min(24) * 3600
}

/// Whether an automatic sync may try again: no refused sign-in yet, or the backoff has passed.
pub fn may_retry(fails: u32, secs_since_fail: Option<i64>) -> bool {
    fails == 0 || secs_since_fail.is_none_or(|s| s < 0 || s >= retry_after_secs(fails))
}

/// Why an answer couldn't be read: not JSON at all (a captive portal, a maintenance page: the network's
/// fault, tried again later), or JSON of a shape the connector doesn't know (the service changed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    NotJson,
    Shape(String),
}

impl ParseError {
    pub fn why(&self) -> &str {
        match self {
            ParseError::NotJson => "the answer wasn't JSON",
            ParseError::Shape(why) => why,
        }
    }
}

/// A sync that couldn't save on this computer (disk full, the database busy): nothing changed at the
/// company, so it is retried and never marks the connector as stopped.
pub fn couldnt_save(c: Connector) -> String {
    format!("Couldn't save {} play time on this computer; Moth tries again later.", c.company())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ConnectorAction {
    Connect,
    Sync,
    Disconnect,
    TurnOn,
    TurnOff,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ConnectorButton {
    pub kind: ConnectorAction,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ConnectorRow {
    pub id: String,
    pub name: String,
    pub tag: String,
    pub sub: String,
    /// "Stopped working · Sony changed something", or the last sync's error.
    pub problem: Option<String>,
    pub connected: bool,
    pub off: bool,
    pub actions: Vec<ConnectorButton>,
    /// The shared connector row's state and words.
    pub line: crate::connector_state::ConnectorLine,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ExperimentalView {
    pub title: String,
    pub switch_label: String,
    pub switch_sub: String,
    pub on: bool,
    /// Empty while the switch is off: nothing unofficial shows.
    pub rows: Vec<ConnectorRow>,
}

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn row(lang: crate::i18n::Lang, c: Connector, i: &ConnectorIn) -> ConnectorRow {
    let button = |kind, label: &str| ConnectorButton { kind, label: label.into() };
    let line = crate::connector_state::line(lang, &crate::connector_state::StateIn {
        name: c.name().into(),
        connected: i.connected,
        games: i.games,
        last_sync_secs: i.last_sync_secs,
        last_error: i.last_error.clone(),
        off_by_user: i.off,
        off_by_moth: i.off_remote,
        ..Default::default()
    });
    if i.off || i.off_remote {
        let actions = if i.off_remote && !i.off { vec![] } else { vec![button(ConnectorAction::TurnOn, "Resume refreshing")] };
        let sub = if i.off_remote { line.text.clone() } else { crate::settings_view::TURNED_OFF.to_string() };
        return ConnectorRow { id: c.id().into(), name: c.name().into(), tag: UNOFFICIAL_TAG.into(), sub, problem: None, connected: false, off: true, actions, line };
    }
    let sub = if i.connected {
        let mut parts = vec![plural(i.games, "game", "games")];
        if let Some(when) = &i.synced {
            parts.push(format!("refreshed {when}"));
        }
        parts.join(" · ")
    } else {
        c.0.summary.into()
    };
    let problem = if i.broken_in.is_some() { Some(stopped_working(c)) } else { i.last_error.clone() };
    let actions = if i.connected {
        let mut a = vec![];
        if i.broken_in.is_none() {
            a.push(button(ConnectorAction::Sync, "Refresh"));
        }
        a.push(button(ConnectorAction::Disconnect, "Disconnect"));
        a
    } else {
        vec![button(ConnectorAction::Connect, "Connect")]
    };
    let mut actions = actions;
    if i.connected {
        let last = actions.len().saturating_sub(1);
        actions.insert(last, button(ConnectorAction::TurnOff, "Stop refreshing"));
    }
    ConnectorRow { id: c.id().into(), name: c.name().into(), tag: UNOFFICIAL_TAG.into(), sub, problem, connected: i.connected, off: false, actions, line }
}

pub fn view(lang: crate::i18n::Lang, on: bool, connectors: &[(Connector, ConnectorIn)]) -> ExperimentalView {
    ExperimentalView {
        title: "Experimental connectors".into(),
        switch_label: "Show experimental connectors".into(),
        switch_sub: "PlayStation and Switch play time through unpublished services. They can stop working at any time.".into(),
        on,
        rows: if on { connectors.iter().map(|(c, i)| row(lang, *c, i)).collect() } else { vec![] },
    }
}

pub fn connected_toast(c: Connector, games: u32) -> String {
    format!("{} connected · {}. It's unofficial: if {} changes something, Moth will say so here.", c.name(), plural(games, "game", "games"), c.company())
}

pub fn disconnect_toast(c: Connector) -> String {
    format!("{} disconnected. Its sign-in token is deleted; your games and hours stay.", c.name())
}

/// A second sync of the same connector while one is already running.
pub fn already_syncing(c: Connector) -> String {
    format!("{} is already refreshing.", c.name())
}

pub fn synced_toast(c: Connector, sessions: u32) -> String {
    if sessions == 0 {
        format!("{} refreshed. No new play since last time.", c.name())
    } else {
        format!("{} refreshed · {}.", c.name(), plural(sessions, "new session", "new sessions"))
    }
}

/// What a key-connected store's (itch.io, Xbox) read may do to the rows already saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyLibraryApply {
    /// The list is whole: the saved rows become exactly it.
    Replace,
    /// The list may be cut short: its games are added or updated, none is removed.
    Merge,
    /// An empty answer while games are saved is not believed: nothing is written and the sync fails.
    Refuse,
}

/// `complete` is true when the read ended the way a finished one does; `fetched` and `stored` are the
/// game counts of the answer and of the saved bucket.
pub fn key_library_apply(complete: bool, fetched: usize, stored: usize) -> KeyLibraryApply {
    match (fetched > 0, complete) {
        (true, true) => KeyLibraryApply::Replace,
        (true, false) => KeyLibraryApply::Merge,
        (false, _) if stored == 0 => KeyLibraryApply::Replace,
        (false, _) => KeyLibraryApply::Refuse,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    #[test]
    fn nothing_unofficial_shows_while_the_switch_is_off() {
        let input = [(Connector::PlayStation, ConnectorIn::default()), (Connector::Nintendo, ConnectorIn::default())];
        assert!(view(Lang::English, false, &input).rows.is_empty());
        let on = view(Lang::English, true, &input);
        assert_eq!(on.rows.len(), 2);
        assert!(on.rows.iter().all(|r| r.tag == UNOFFICIAL_TAG));
        assert_eq!(on.rows[0].actions.last().unwrap().kind, ConnectorAction::Connect);
    }

    #[test]
    fn the_warning_comes_first_and_says_everything_plainly() {
        let ps = connect_copy(Connector::PlayStation);
        assert!(ps.warnings[0].starts_with("Sony doesn't offer this.") && ps.warnings[0].contains("can stop working at any time"));
        assert!(ps.warnings[1].contains("works like your password") && ps.warnings[1].contains("sends it to Sony only"));
        assert!(ps.warnings[2].contains("Sony's terms"));
        assert_eq!(ps.open_url, "https://ca.account.sony.com/api/v1/ssocookie");
        let nn = connect_copy(Connector::Nintendo);
        assert!(nn.warnings[0].starts_with("Nintendo doesn't offer this.") && nn.requirement.unwrap().contains("Parental Controls"));
    }

    #[test]
    fn a_refused_sign_in_backs_off_to_at_most_a_day() {
        assert_eq!([1, 2, 3, 4, 5, 6, 20].map(|n| retry_after_secs(n) / 3600), [1, 2, 4, 8, 16, 24, 24]);
        assert!(may_retry(0, Some(0)) && !may_retry(1, Some(3599)) && may_retry(1, Some(3600)) && may_retry(2, None));
        assert!(may_retry(3, Some(-500)), "a clock set back is not a wait");
    }

    #[test]
    fn a_local_save_problem_is_calm_and_not_a_stop() {
        assert_eq!(couldnt_save(Connector::PlayStation), "Couldn't save Sony play time on this computer; Moth tries again later.");
        assert!(!couldnt_save(Connector::Nintendo).contains("Stopped"));
    }

    #[test]
    fn a_broken_connector_says_so_and_waits_for_an_app_update() {
        let broken = ConnectorIn { connected: true, games: 12, synced: Some("2 days ago".into()), broken_in: Some("0.4.0".into()), ..Default::default() };
        let r = &view(Lang::English, true, &[(Connector::PlayStation, broken)]).rows[0];
        assert_eq!(r.problem.as_deref(), Some("Stopped working · Sony changed something"));
        assert_eq!(r.actions.iter().map(|a| a.kind).collect::<Vec<_>>(), [ConnectorAction::TurnOff, ConnectorAction::Disconnect], "no Sync until an update");
        assert_eq!(r.sub, "12 games · refreshed 2 days ago");
        assert!(!may_sync(Some("0.4.0"), "0.4.0") && may_sync(Some("0.4.0"), "0.4.1") && may_sync(None, "0.4.0"));
    }

    #[test]
    fn a_turned_off_connector_shows_turned_off_and_offers_only_turn_on() {
        let off = ConnectorIn { connected: true, games: 12, off: true, ..Default::default() };
        let r = &view(Lang::English, true, &[(Connector::Nintendo, off)]).rows[0];
        assert!(r.off && !r.connected && r.problem.is_none());
        assert_eq!(r.sub, "Refreshing paused");
        assert_eq!(r.actions.iter().map(|a| a.kind).collect::<Vec<_>>(), [ConnectorAction::TurnOn]);
        let on = &view(Lang::English, true, &[(Connector::Nintendo, ConnectorIn { connected: true, ..Default::default() })]).rows[0];
        assert!(on.actions.iter().any(|a| a.kind == ConnectorAction::TurnOff));
        let never = &view(Lang::English, true, &[(Connector::Nintendo, ConnectorIn::default())]).rows[0];
        assert_eq!(never.actions.iter().map(|a| a.kind).collect::<Vec<_>>(), [ConnectorAction::Connect]);
        assert!(off_toast("gog", true).contains("makes no calls") && off_toast("epic", false).contains("turned on"));
        assert!(["gog", "epic", "playstation", "nintendo"].into_iter().all(is_experimental_store) && !is_experimental_store("steam"));
    }

    #[test]
    fn a_key_store_read_replaces_only_when_whole_and_never_empties_a_saved_library() {
        use KeyLibraryApply::*;
        assert_eq!([key_library_apply(true, 5, 5), key_library_apply(true, 1, 9), key_library_apply(true, 0, 0)], [Replace, Replace, Replace]);
        assert_eq!([key_library_apply(false, 5, 9), key_library_apply(false, 1, 0)], [Merge, Merge]);
        assert_eq!([key_library_apply(true, 0, 3), key_library_apply(false, 0, 3)], [Refuse, Refuse]);
        assert_eq!(key_library_apply(false, 0, 0), Replace);
    }
}
