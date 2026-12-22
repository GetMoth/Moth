//! Experimental connectors (Phase 15b): the PlayStation, Nintendo, Xbox Live (G5) and EA app (G9)
//! connectors read services their companies haven't published. Everything about them says so (Nenad, 2026-10-16:
//! "state it clearly that it's unofficial and experimental"): one switch in Settings → Stores, off by
//! default, and nothing unofficial shows while it's off; the "Unofficial · Experimental" tag on every
//! row and dialog; the warning before anything is entered; and a plain "Can't read the game list" when
//! the service changes, with no retrying until the next app update. Pure: copy and the rules.

use serde::Serialize;

use crate::i18n::{i18n_key, tr, tr_plural, tr_with, Lang};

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
    /// Empty: nothing is pasted (the Microsoft sign-in comes back to Moth by itself).
    pub field_label: &'static str,
    pub field_placeholder: &'static str,
    /// The Connect button's words.
    pub connect_label: &'static str,
}

static SPECS: [Spec; 4] = [
    Spec {
        id: "playstation",
        name: "PlayStation",
        company: "Sony",
        their_app: i18n_key("the PlayStation App"),
        bucket_prefix: "playstation",
        summary: i18n_key("Play time per game for PS4 and PS5, from the PlayStation App's play history."),
        title: i18n_key("Connect PlayStation"),
        extra_warning: None,
        requirement: None,
        steps: &[
            i18n_key("Sign in on playstation.com in your browser."),
            i18n_key("In the same browser, open the sign-in token page below. It shows a line like {\"npsso\":\"…\"}."),
            i18n_key("Copy the 64 characters between the last quotes and paste them here."),
        ],
        open_label: i18n_key("Open the token page"),
        open_url: "https://ca.account.sony.com/api/v1/ssocookie",
        field_label: i18n_key("Sign-in token (npsso)"),
        field_placeholder: i18n_key("64 letters and digits"),
        connect_label: i18n_key("Connect"),
    },
    Spec {
        id: "nintendo",
        name: "Nintendo Switch",
        company: "Nintendo",
        their_app: i18n_key("the Nintendo Switch Parental Controls app"),
        bucket_prefix: "switch",
        summary: i18n_key("Daily play time per game, from Nintendo's Parental Controls app."),
        title: i18n_key("Connect Nintendo Switch"),
        extra_warning: Some(i18n_key("Moth reads the daily play summaries only; it changes no Parental Controls setting.")),
        requirement: Some(i18n_key("This works only if your Switch is already set up in Nintendo's Parental Controls app. Moth won't ask you to set that up just for this.")),
        steps: &[
            i18n_key("Open the Nintendo Account sign-in below and sign in."),
            i18n_key("On the \"Linking an External Account\" page, right-click \"Select this person\" and copy the link."),
            i18n_key("Paste the link here. It starts with npf54789befb391a838://auth."),
        ],
        open_label: i18n_key("Open the Nintendo sign-in"),
        open_url: "",
        field_label: i18n_key("The copied link"),
        field_placeholder: "npf54789befb391a838://auth#…",
        connect_label: i18n_key("Connect"),
    },
    Spec {
        id: "xboxlive",
        name: "Xbox",
        company: "Microsoft",
        their_app: i18n_key("the Xbox app"),
        bucket_prefix: "xboxlive",
        summary: i18n_key("Play time per game, sessions and achievements, from your Xbox account. Signs in with Microsoft."),
        title: i18n_key("Sign in with Microsoft"),
        extra_warning: None,
        requirement: None,
        steps: &[
            i18n_key("Press Sign in with Microsoft. Your browser opens Microsoft's sign-in page."),
            i18n_key("Sign in with the account your Xbox uses and allow Moth to read your Xbox profile."),
            i18n_key("Come back to Moth: it finishes by itself."),
        ],
        open_label: "",
        open_url: "",
        field_label: "",
        field_placeholder: "",
        connect_label: i18n_key("Sign in with Microsoft"),
    },
    Spec {
        id: "ea",
        name: "EA app",
        company: "EA",
        their_app: i18n_key("the EA app"),
        bucket_prefix: "ea",
        summary: i18n_key("Your EA app games and their play time, from your EA account."),
        title: i18n_key("Connect the EA app"),
        extra_warning: Some(i18n_key("EA's token lasts about four hours, and EA gives apps like Moth no lasting sign-in. Moth refreshes while it lasts; after that, open the token page again and paste the new one.")),
        requirement: None,
        steps: &[
            i18n_key("Sign in on ea.com in your browser."),
            i18n_key("In the same browser, open EA's token page below. It shows a line starting with {\"access_token\":\"…"),
            i18n_key("Copy the whole line and paste it here."),
        ],
        open_label: i18n_key("Open EA's token page"),
        open_url: crate::ea::TOKEN_PAGE,
        field_label: i18n_key("EA's token"),
        field_placeholder: "{\"access_token\":\"…\"}",
        connect_label: i18n_key("Connect"),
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
    /// Xbox Live with a Microsoft account (G5). Shown only in a build with a Microsoft client id.
    pub const XboxLive: Connector = Connector(&SPECS[2]);
    /// The EA app's library and play time (G9), from a token the person copies from EA's page.
    pub const Ea: Connector = Connector(&SPECS[3]);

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

    /// The page the connect dialog's first step opens; empty when there is none.
    pub fn open_url(self) -> &'static str {
        self.0.open_url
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

/// A `SPECS` text in `lang`; an empty one stays empty.
fn spec_text(lang: Lang, text: &'static str) -> String {
    if text.is_empty() { String::new() } else { tr(lang, text) }
}

pub fn connect_copy(lang: Lang, c: Connector) -> ConnectCopy {
    let co = c.company();
    let app = spec_text(lang, c.their_app());
    let mut warnings = vec![
        tr_with(lang, "{} doesn't offer this. Moth reads the same play history {} shows, through a service {} hasn't published. It can stop working at any time, and Moth will tell you when it does.", &[co, &app, co]),
        tr_with(lang, "The sign-in token works like your password. Moth keeps it only on this device, in the system keychain (the Keystore on Android; on a computer, a protected file if the keychain is unavailable or refuses), and sends it to {} only.", &[co]),
        tr_with(lang, "Using it may not be allowed by {}'s terms. Moth can't promise your account won't be affected.", &[co]),
    ];
    let spec = c.0;
    warnings.extend(spec.extra_warning.map(|w| spec_text(lang, w)));
    ConnectCopy {
        title: spec_text(lang, spec.title),
        tag: tr(lang, UNOFFICIAL_TAG),
        warnings,
        requirement: spec.requirement.map(|r| spec_text(lang, r)),
        steps: spec.steps.iter().map(|x| spec_text(lang, x)).collect(),
        open_label: spec_text(lang, spec.open_label),
        open_url: spec.open_url.into(),
        field_label: spec_text(lang, spec.field_label),
        field_placeholder: spec_text(lang, spec.field_placeholder),
        agree_label: tr(lang, "I understand this is unofficial and experimental"),
        connect_label: spec_text(lang, spec.connect_label),
        cancel_label: tr(lang, "Cancel"),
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
    /// The last sync's failure was a refused sign-in.
    pub sign_in_expired: bool,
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

/// GOG and Epic are community-documented, every `SPECS` store is unofficial: all carry the
/// Experimental label and an off switch.
pub fn is_experimental_store(id: &str) -> bool {
    matches!(id, "gog" | "epic") || Connector::from_id(id).is_some()
}

/// What a refused action says while the store's connector is switched off on this device.
pub fn turned_off_message(lang: Lang, name: &str) -> String {
    tr_with(lang, "{} is off on this device.", &[name])
}

/// The toast after a connector's off switch changes. Turning off keeps the sign-in, the games and the hours.
pub fn off_toast(lang: Lang, store: &str, off: bool) -> String {
    let name = match store {
        "gog" => "GOG",
        "epic" => "Epic",
        other => Connector::from_id(other).map_or(other, |c| c.name()),
    };
    if off {
        turned_off_message(lang, name)
    } else {
        tr_with(lang, "{} turned on. It refreshes again with the next refresh.", &[name])
    }
}

/// Whether a sync may run now: not while it's marked broken by this same app version.
pub fn may_sync(broken_in: Option<&str>, app_version: &str) -> bool {
    broken_in.is_none_or(|v| v != app_version)
}

/// The same words as a store's connector line in the Changed state, as one message.
pub fn stopped_working(lang: Lang, c: Connector) -> String {
    crate::connector_state::cant_read_sentence(lang, c.name())
}

/// Calm words for a refused sign-in; the sign-in is not tried again by itself until the person acts
/// or the backoff has passed.
pub fn sign_in_again(lang: Lang) -> String {
    tr(lang, "Sign in again to keep refreshing.")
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
pub fn couldnt_save(lang: Lang, c: Connector) -> String {
    tr_with(lang, "Couldn't save {} play time on this computer; Moth tries again later.", &[c.company()])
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
    /// "Can't read the game list from PlayStation. Moth needs an update.", or the last sync's error.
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
    /// Every connector, whatever the switch says: Settings lists all stores. Off stops them refreshing.
    pub rows: Vec<ConnectorRow>,
}

fn row(lang: crate::i18n::Lang, c: Connector, i: &ConnectorIn) -> ConnectorRow {
    let button = |kind, label: &str| ConnectorButton { kind, label: tr(lang, label) };
    let line = crate::connector_state::line(lang, &crate::connector_state::StateIn {
        name: c.name().into(),
        connected: i.connected,
        games: i.games,
        last_sync_secs: i.last_sync_secs,
        last_error: i.last_error.clone(),
        login_expired: i.sign_in_expired,
        off_by_user: i.off,
        off_by_moth: i.off_remote,
        changed_until_update: i.broken_in.is_some(),
        ..Default::default()
    });
    if i.off || i.off_remote {
        let actions = if i.off_remote && !i.off { vec![] } else { vec![button(ConnectorAction::TurnOn, "Resume refreshing")] };
        let sub = if i.off_remote { line.text.clone() } else { crate::settings_view::TURNED_OFF.to_string() };
        return ConnectorRow { id: c.id().into(), name: c.name().into(), tag: tr(lang, UNOFFICIAL_TAG), sub, problem: None, connected: false, off: true, actions, line };
    }
    let sub = if i.connected {
        let games = tr_plural(lang, i64::from(i.games), "{} game", "{} games");
        match &i.synced {
            Some(when) => tr_with(lang, "{} \u{b7} refreshed {}", &[&games, when]),
            None => games,
        }
    } else {
        spec_text(lang, c.0.summary)
    };
    let problem = if i.broken_in.is_some() { Some(stopped_working(lang, c)) } else { i.last_error.clone() };
    let actions = if i.connected {
        let mut a = vec![];
        if i.broken_in.is_none() {
            a.push(button(ConnectorAction::Sync, "Refresh"));
        }
        a.push(button(ConnectorAction::Disconnect, "Disconnect"));
        a
    } else {
        vec![button(ConnectorAction::Connect, c.0.connect_label)]
    };
    let mut actions = actions;
    if i.connected {
        let last = actions.len().saturating_sub(1);
        actions.insert(last, button(ConnectorAction::TurnOff, "Stop refreshing"));
    }
    ConnectorRow { id: c.id().into(), name: c.name().into(), tag: tr(lang, UNOFFICIAL_TAG), sub, problem, connected: i.connected, off: false, actions, line }
}

pub fn view(lang: crate::i18n::Lang, on: bool, connectors: &[(Connector, ConnectorIn)]) -> ExperimentalView {
    ExperimentalView {
        title: tr(lang, "Experimental connectors"),
        switch_label: tr(lang, "Use experimental connectors"),
        switch_sub: tr(lang, "PlayStation, Switch, Xbox and EA app play time through unpublished services. They can stop working at any time."),
        on,
        rows: connectors.iter().map(|(c, i)| row(lang, *c, i)).collect(),
    }
}

pub fn connected_toast(lang: Lang, c: Connector, games: u32) -> String {
    tr_with(lang, "{} connected \u{b7} {}. It's unofficial: if {} changes something, Moth will say so here.", &[c.name(), &tr_plural(lang, i64::from(games), "{} game", "{} games"), c.company()])
}

pub fn disconnect_toast(lang: Lang, c: Connector) -> String {
    tr_with(lang, "{} disconnected. Its sign-in token is deleted.", &[c.name()])
}

/// A second sync of the same connector while one is already running.
pub fn already_syncing(lang: Lang, c: Connector) -> String {
    tr_with(lang, "{} is already refreshing.", &[c.name()])
}

pub fn synced_toast(lang: Lang, c: Connector, sessions: u32) -> String {
    if sessions == 0 {
        tr_with(lang, "{} refreshed. No new play since last time.", &[c.name()])
    } else {
        tr_with(lang, "{} refreshed \u{b7} {}.", &[c.name(), &tr_plural(lang, i64::from(sessions), "{} new session", "{} new sessions")])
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
    fn every_connector_shows_whatever_the_switch_says() {
        let input = [(Connector::PlayStation, ConnectorIn::default()), (Connector::Nintendo, ConnectorIn::default())];
        assert_eq!(view(Lang::English, false, &input).rows.len(), 2);
        let on = view(Lang::English, true, &input);
        assert_eq!(on.rows.len(), 2);
        assert!(on.rows.iter().all(|r| r.tag == UNOFFICIAL_TAG));
        assert_eq!(on.rows[0].actions.last().unwrap().kind, ConnectorAction::Connect);
    }

    #[test]
    fn the_warning_comes_first_and_says_everything_plainly() {
        let ps = connect_copy(Lang::English, Connector::PlayStation);
        assert!(ps.warnings[0].starts_with("Sony doesn't offer this.") && ps.warnings[0].contains("can stop working at any time"));
        assert!(ps.warnings[1].contains("works like your password") && ps.warnings[1].contains("sends it to Sony only"));
        assert!(ps.warnings[2].contains("Sony's terms"));
        assert_eq!(ps.open_url, "https://ca.account.sony.com/api/v1/ssocookie");
        let nn = connect_copy(Lang::English, Connector::Nintendo);
        assert!(nn.warnings[0].starts_with("Nintendo doesn't offer this.") && nn.requirement.unwrap().contains("Parental Controls"));
        let xb = connect_copy(Lang::English, Connector::XboxLive);
        assert!(xb.warnings[0].starts_with("Microsoft doesn't offer this.") && xb.warnings[1].contains("sends it to Microsoft only"));
        assert_eq!((xb.field_label.as_str(), xb.open_label.as_str(), xb.connect_label.as_str()), ("", "", "Sign in with Microsoft"), "nothing to paste, nothing to open first");
        let row = &view(Lang::English, true, &[(Connector::XboxLive, ConnectorIn::default())]).rows[0];
        assert_eq!((row.name.as_str(), row.actions[0].label.as_str()), ("Xbox", "Sign in with Microsoft"));
    }

    #[test]
    fn the_ea_row_asks_for_the_token_page_and_says_the_token_runs_out() {
        let ea = connect_copy(Lang::English, Connector::Ea);
        assert!(ea.warnings[0].starts_with("EA doesn't offer this.") && ea.warnings[1].contains("sends it to EA only"));
        assert!(ea.warnings[3].contains("about four hours"), "the short-lived token is said before anything is pasted");
        assert_eq!(ea.open_url, crate::ea::TOKEN_PAGE);
        assert!(!ea.field_label.is_empty(), "the token is pasted");
        let row = &view(Lang::English, true, &[(Connector::Ea, ConnectorIn::default())]).rows[0];
        assert_eq!((row.id.as_str(), row.name.as_str(), row.actions[0].kind), ("ea", "EA app", ConnectorAction::Connect));
        assert!(is_experimental_store("ea") && off_toast(Lang::English, "ea", true) == "EA app is off on this device.");
        assert_eq!(Connector::from_id("ea"), Some(Connector::Ea));
        assert_eq!(stopped_working(Lang::English, Connector::Ea), "Can't read the game list from EA app. Moth needs an update.");
    }

    #[test]
    fn a_refused_sign_in_backs_off_to_at_most_a_day() {
        assert_eq!([1, 2, 3, 4, 5, 6, 20].map(|n| retry_after_secs(n) / 3600), [1, 2, 4, 8, 16, 24, 24]);
        assert!(may_retry(0, Some(0)) && !may_retry(1, Some(3599)) && may_retry(1, Some(3600)) && may_retry(2, None));
        assert!(may_retry(3, Some(-500)), "a clock set back is not a wait");
    }

    #[test]
    fn a_local_save_problem_is_calm_and_not_a_stop() {
        assert_eq!(couldnt_save(Lang::English, Connector::PlayStation), "Couldn't save Sony play time on this computer; Moth tries again later.");
        assert!(!couldnt_save(Lang::English, Connector::Nintendo).contains("Stopped"));
    }

    #[test]
    fn a_broken_connector_says_so_and_offers_manual_try_again() {
        let broken = ConnectorIn { connected: true, games: 12, synced: Some("2 days ago".into()), broken_in: Some("0.4.0".into()), ..Default::default() };
        let r = &view(Lang::English, true, &[(Connector::PlayStation, broken)]).rows[0];
        assert_eq!(r.problem.as_deref(), Some("Can't read the game list from PlayStation. Moth needs an update."));
        assert_eq!((r.line.state, r.line.text.as_str(), r.line.action.as_ref().map(|a| a.kind)), (crate::connector_state::ConnectorState::Changed, "Can't read the game list from PlayStation", Some(crate::connector_state::LineActionKind::TryAgain)), "the line offers manual Try again");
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
        assert!(off_toast(Lang::English, "gog", true) == "GOG is off on this device." && off_toast(Lang::English, "epic", false).contains("turned on"));
        assert!(["gog", "epic", "playstation", "nintendo", "xboxlive", "ea"].into_iter().all(is_experimental_store) && !is_experimental_store("steam") && !is_experimental_store("xbox"));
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
