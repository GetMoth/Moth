use serde::Serialize;

use super::{head, SectionHead, SettingsInput, Tone};
use crate::connect_copy::{code_dialog, login_window_copy, CodeDialogCopy, LoginWindowCopy, STEAM_KEY_PAGE};
use crate::i18n::{helpers::plural, tr, tr_with, Lang};
use crate::connector_state::{self, ConnectorLine, ConnectorState, StateIn};

/// One store as the caller found it.
#[derive(Debug, Clone, Default)]
pub struct StoreIn {
    /// `steam`, `gog`, `epic`, `itch`, `xbox` or `hoyoverse` (legacy name for hand-registered local games, which have no row).
    pub id: String,
    pub connected: bool,
    pub games: u32,
    /// "today", "4 days ago"; none when nothing synced.
    pub synced: Option<String>,
    /// Games whose hours differ from this store's.
    pub review: u32,
    /// Whole days since this store last synced; none when it never has.
    pub days_since_sync: Option<i64>,
    /// The short, key-free reason the last sync of this store failed; none when it worked.
    pub last_error: Option<String>,
    /// Games of this store that carry store hours. A connected Xbox with games and none of these
    /// says it brings games and achievements only.
    pub games_with_hours: u32,
    /// Not connected as far as Moth can tell, because the keychain holding its sign-in is locked.
    pub locked: bool,
    /// This device's switch for an unofficial connector is off: Moth makes no call to the store.
    pub off: bool,
    /// Seconds since the last good sync; none when it never synced.
    pub last_sync_secs: Option<i64>,
    /// The update manifest turned this connector off for everyone.
    pub off_remote: bool,
    /// The signed-in account as the store names it (a Steam profile name), when Moth knows it.
    pub account: Option<String>,
    /// This build can look a Steam account up by profile name instead of a key.
    pub profile_name_lookup: bool,
    /// A Steam Web API key is stored (not a profile name or sign-in): the key field shows "Saved" instead of empty.
    pub key_saved: bool,
    /// Steam only: signed in with the Steam app (a QR sign-in is saved), so the optional key adds nothing.
    pub signed_in: bool,
    /// Steam only: linked by the Steam window or a profile name, with no key saved, in a build where the key is the only
    /// way to connect (`steam_openid::STEAM_PROFILE_SHIPPED` off). Not a connection: the row reads as needing a key.
    pub needs_key: bool,
    /// Xbox only: this build has a Microsoft client id, experimental connectors are shown and the
    /// Microsoft route is not connected yet, so the row offers "Sign in with Microsoft" beside the key.
    pub microsoft_sign_in: bool,
    /// This version couldn't read the store's answer (`stores_unreadable.json`): no call until an update.
    pub changed_until_update: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum StoreActionKind {
    Connect,
    /// Steam, itch.io and Xbox: replace the saved key without disconnecting first.
    ChangeKey,
    Disconnect,
    Sync,
    /// Unofficial connectors only: this device calls the store again.
    TurnOn,
    /// Unofficial connectors only: this device stops calling the store.
    TurnOff,
    /// Xbox only: the second route, Xbox Live through a Microsoft sign-in (the experimental `xboxlive`
    /// connector's dialog).
    MicrosoftSignIn,
}

/// How Connect works for a store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ConnectFlow {
    /// Web API key and SteamID: Steam's flow while the QR sign-in and the Steam window are both off, and on a phone.
    SteamKeys,
    /// Steam: a QR code scanned with the Steam app first; the Steam window and the key are the other ways.
    SteamQr,
    /// Steam while the QR sign-in is off and the Steam window is on (`steam_openid::STEAM_WINDOW_SHIPPED`): the Steam
    /// window first, the key the other way.
    SteamWindow,
    /// Steam while the QR sign-in and the window are off and the profile route is on (`steam_openid::STEAM_PROFILE_SHIPPED`):
    /// the profile name first, the key the other way.
    SteamProfile,
    /// One pasted API key (itch.io, Xbox through OpenXBL); the dialog's words come from `get_store_setup`.
    ApiKey,
    /// Log in on the store's page, paste the code back.
    CodePaste,
    /// Log in inside a Moth window; Moth picks the code up itself. The code-paste dialog stays
    /// as a fallback.
    LoginWindow,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StoreAction {
    pub kind: StoreActionKind,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Health {
    pub label: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StoreRow {
    pub id: String,
    pub name: String,
    pub initial: String,
    pub sub: String,
    pub connected: bool,
    /// "Log by hand" until the store has a connector.
    pub by_hand: bool,
    pub health: Option<Health>,
    pub connect_flow: Option<ConnectFlow>,
    /// The code-paste dialog's words, for stores that use that flow.
    pub code_dialog: Option<CodeDialogCopy>,
    /// The login window's waiting words, for stores that use that flow (GOG).
    pub login_window: Option<LoginWindowCopy>,
    pub actions: Vec<StoreAction>,
    /// An unofficial connector (GOG, Epic): the row wears an Experimental tag and has an off switch.
    pub experimental: bool,
    /// Turned off on this device.
    pub off: bool,
    /// The one connector row's state and words; none for stores logged by hand.
    pub line: Option<ConnectorLine>,
    /// The connected account, shown under the store's name.
    pub account: Option<String>,
    /// Steam only: the optional Web API key field that sits inside the row.
    pub key_field: Option<KeyField>,
    /// Steam only: the words of its connect dialog.
    pub steam_connect: Option<SteamConnectCopy>,
}

/// Settings' Steam connect words without the QR code: the Steam window and the key as its other way (used only while the
/// Steam window is on), and why Moth does not sign in to Steam, which the key dialog shows as its note.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SteamConnectCopy {
    pub waiting: String,
    pub use_key: String,
    pub cancel: String,
    /// Shown whenever the QR sign-in is off.
    pub warning: Option<String>,
}

fn steam_connect_copy(lang: Lang) -> SteamConnectCopy {
    SteamConnectCopy { waiting: tr(lang, "Waiting for the Steam window"), use_key: tr(lang, "Use a key instead"), cancel: tr(lang, "Cancel"), warning: crate::steam_qr::connect_warning(lang) }
}

/// Steam's optional Web API key, inline in its row (v22 request 10). The key lives in the keyring and never syncs.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct KeyField {
    pub label: String,
    pub tag: String,
    pub placeholder: String,
    pub save_label: String,
    pub hint: String,
    pub link_label: String,
    pub link_url: String,
    /// "Use a profile name instead"; none while this build cannot look a profile name up.
    pub profile_name: Option<ProfileNameField>,
    /// A key is stored: show "Saved" (the key itself never leaves the keyring) and offer Change key.
    pub saved: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProfileNameField {
    pub link_label: String,
    pub label: String,
    pub placeholder: String,
    pub save_label: String,
}

fn key_field(lang: Lang, profile_name_lookup: bool, saved: bool) -> KeyField {
    KeyField {
        label: tr(lang, "Steam Web API key"),
        tag: if crate::steam_openid::STEAM_PROFILE_SHIPPED { tr(lang, "Optional") } else { String::new() },
        placeholder: tr(lang, "Paste your key"),
        save_label: tr(lang, "Save key"),
        hint: tr(lang, if crate::steam_openid::STEAM_PROFILE_SHIPPED {
            "Adds exact play time and achievements. Stored in your keyring, never synced."
        } else {
            "Moth reads your Steam library with this key. It stays in your keyring and never syncs."
        }),
        link_label: tr(lang, "Get a key from Steam"),
        link_url: STEAM_KEY_PAGE.into(),
        saved,
        profile_name: profile_name_lookup.then(|| ProfileNameField { link_label: tr(lang, "Use a profile name instead"), label: tr(lang, "Steam profile name"), placeholder: tr(lang, "Your profile name"), save_label: tr(lang, "Use name") }),
    }
}

/// The row's connector line. A Steam that needs a key reads as not connected and says so, never as a failure: a sync
/// error left from before it was a connection is not shown.
fn cloud_line(lang: Lang, name: &str, found: Option<&StoreIn>, needs_key: bool) -> ConnectorLine {
    let mut input = found.map_or_else(|| StateIn { name: name.into(), ..Default::default() }, |s| state_in(s, name));
    if needs_key {
        input.last_error = None;
    }
    let mut line = connector_state::line(lang, &input);
    if needs_key && line.state == ConnectorState::NotConnected {
        line.text = tr(lang, NEEDS_KEY);
    }
    line
}

fn state_in(s: &StoreIn, name: &str) -> StateIn {
    StateIn { name: name.into(), connected: s.connected, games: s.games, last_sync_secs: s.last_sync_secs, last_error: s.last_error.clone(), locked: s.locked, off_by_user: s.off, off_by_moth: s.off_remote, changed_until_update: s.changed_until_update, ..Default::default() }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncStatus {
    pub ok: bool,
    pub title: String,
    pub sub: String,
    /// "Review" opens Year, Sessions.
    pub review: Option<String>,
    /// "Refresh all stores", once any store is connected.
    pub sync_all: Option<String>,
    /// The button that stops a running sync.
    pub cancel: String,
    /// Why "Refresh all stores" is unavailable (no store connected); the page header and the palette show it.
    pub sync_all_off: Option<String>,
    /// The command-palette entry that starts the full sync.
    pub sync_command: String,
    /// The command-palette entry while a sync runs.
    pub cancel_command: String,
}

/// The one row that stands in for every store Moth can only log by hand; it expands in place.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ByHandLine {
    pub title: String,
    /// "PlayStation, Nintendo, Battle.net and 9 more"
    pub names: String,
    pub sub: String,
    pub show: String,
    pub hide: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StoresSection {
    pub head: SectionHead,
    pub status: SyncStatus,
    /// Every store; rows with `by_hand` sit behind `by_hand_line` until it is expanded.
    pub rows: Vec<StoreRow>,
    /// None when no store is log-by-hand only.
    pub by_hand_line: Option<ByHandLine>,
}

#[derive(Clone, Copy)]
enum Kind {
    Cloud(ConnectFlow),
    ByHand,
}

/// Hand-registered local games (STOVE, miHoYo): no store row, but a refresh still re-reads them.
const LOCAL_GAMES: &str = "hoyoverse";

/// How Steam connects in this build: the key dialog while the QR sign-in, the Steam window and the profile route are all off.
pub const STEAM_FLOW: ConnectFlow = if crate::steam_qr::STEAM_QR_SHIPPED {
    ConnectFlow::SteamQr
} else if crate::steam_openid::STEAM_WINDOW_SHIPPED {
    ConnectFlow::SteamWindow
} else if crate::steam_openid::STEAM_PROFILE_SHIPPED {
    ConnectFlow::SteamProfile
} else {
    ConnectFlow::SteamKeys
};

/// What a Steam linked without a key says while the key is the only way to connect Steam.
pub const NEEDS_KEY: &str = "Needs a Web API key";

/// The 16 stores in v20 order, with the line each reads while not connected.
const CATALOG: [(&str, &str, Kind, &str); 16] = [
    ("steam", "Steam", Kind::Cloud(STEAM_FLOW), "Not connected"),
    ("gog", "GOG", Kind::Cloud(ConnectFlow::LoginWindow), "Not connected"),
    ("xbox", "Xbox", Kind::Cloud(ConnectFlow::ApiKey), "Not connected · games and achievements through OpenXBL"),
    ("playstation", "PlayStation", Kind::ByHand, "Log by hand · Sony has no public library API"),
    ("epic", "Epic", Kind::Cloud(ConnectFlow::LoginWindow), "Not connected"),
    ("nintendo", "Nintendo", Kind::ByHand, "Log by hand · Nintendo has no play-history API"),
    ("battlenet", "Battle.net", Kind::ByHand, "Log by hand · Blizzard has no public library API"),
    ("ea", "EA app", Kind::ByHand, "Log by hand · EA has no public library API"),
    ("ubisoft", "Ubisoft Connect", Kind::ByHand, "Log by hand · Ubisoft has no public library API"),
    ("amazon", "Amazon Games", Kind::ByHand, "Log by hand · Amazon Games has no public library API"),
    ("itch", "itch.io", Kind::Cloud(ConnectFlow::ApiKey), "Not connected · owned games, no play time"),
    ("humble", "Humble", Kind::ByHand, "Log by hand · Humble has no public library API"),
    ("riot", "Riot", Kind::ByHand, "Log by hand · Riot has no public library API"),
    ("googleplay", "Google Play", Kind::ByHand, "Log by hand · Google Play has no public library API"),
    ("applearcade", "Apple Arcade", Kind::ByHand, "Log by hand · Apple shares no play history"),
    ("quest", "Meta Quest", Kind::ByHand, "Log by hand · Meta has no library or play-time API"),
];

fn connected_sub(lang: Lang, s: &StoreIn) -> String {
    let mut parts = vec![plural(lang, s.games, "{} game", "{} games")];
    if let Some(when) = s.synced.as_ref() {
        parts.push(tr_with(lang, "refreshed {}", &[when]));
    }
    if s.id == "xbox" && s.games > 0 && s.games_with_hours == 0 {
        parts.push(tr(lang, crate::api_key::GAMES_ONLY));
    }
    parts.join(" · ")
}

/// Days without a sync after which the chip asks for one.
const STALE_DAYS: i64 = 7;

/// The chip: a failed last sync first, then a stale one, then store-hours differences.
pub fn health(lang: Lang, s: &StoreIn) -> Health {
    if let Some(err) = &s.last_error {
        return Health { label: tr_with(lang, "Needs attention · {}", &[err]), tone: Tone::Late };
    }
    if let Some(days) = s.days_since_sync.filter(|d| *d > STALE_DAYS) {
        return Health { label: plural(lang, days as u32, "Not refreshed in {} day", "Not refreshed in {} days"), tone: Tone::Late };
    }
    Health { label: tr(lang, "Up to date"), tone: Tone::Good }
}

fn code_copy(lang: Lang, flow: ConnectFlow, name: &str) -> Option<CodeDialogCopy> {
    matches!(flow, ConnectFlow::CodePaste | ConnectFlow::LoginWindow).then(|| code_dialog(lang, name))
}

fn login_copy(lang: Lang, flow: ConnectFlow, name: &str) -> Option<LoginWindowCopy> {
    (flow == ConnectFlow::LoginWindow).then(|| login_window_copy(lang, name))
}

/// The toast after a store is disconnected. Nothing in the library or the session log is removed.
pub fn disconnect_toast(lang: Lang, id: &str) -> String {
    match id {
        "steam" => tr(lang, "Steam disconnected. Your sessions stay. Reconnect the same SteamID to restore your Steam library."),
        "itch" | "xbox" => {
            let name = CATALOG.iter().find(|(i, ..)| *i == id).map_or(id, |(_, n, ..)| *n);
            tr_with(lang, "{1} disconnected. Your sessions stay. Reconnect the same account to restore your {1} library.", &[name])
        }
        other => {
            let name = CATALOG.iter().find(|(i, ..)| *i == other).map_or(other, |(_, n, ..)| *n);
            tr_with(lang, "{} disconnected. Your games and sessions stay on this device.", &[name])
        }
    }
}

/// What a row says while its connector is switched off on this device.
pub const TURNED_OFF: &str = "Refreshing paused";

/// What an unconnected row says when the only reason is a locked keychain.
pub const UNLOCK_KEYCHAIN: &str = "Unlock your keyring";

fn row(lang: Lang, id: &str, name: &str, kind: Kind, idle_sub: &str, found: Option<&StoreIn>) -> StoreRow {
    let connected = found.is_some_and(|s| s.connected);
    let signed_in = crate::steam_qr::STEAM_QR_SHIPPED && found.is_some_and(|s| s.signed_in);
    let needs_key = id == "steam" && !connected && !crate::steam_openid::STEAM_PROFILE_SHIPPED && found.is_some_and(|s| s.needs_key);
    let base = StoreRow {
        id: id.into(),
        name: name.into(),
        initial: name.chars().next().map(|c| c.to_string()).unwrap_or_default(),
        sub: tr(lang, idle_sub),
        connected,
        by_hand: matches!(kind, Kind::ByHand) && !connected,
        health: None,
        connect_flow: None,
        code_dialog: None,
        login_window: None,
        actions: vec![],
        experimental: matches!(kind, Kind::Cloud(_)) && crate::unofficial::is_experimental_store(id),
        off: false,
        line: matches!(kind, Kind::Cloud(_)).then(|| cloud_line(lang, name, found, needs_key)),
        account: found.and_then(|s| s.account.clone()),
        key_field: (id == "steam" && connected && !signed_in).then(|| key_field(lang, found.is_some_and(|s| s.profile_name_lookup), found.is_some_and(|s| s.key_saved))),
        steam_connect: (id == "steam").then(|| steam_connect_copy(lang)),
    };
    if base.experimental && found.is_some_and(|s| s.off || s.off_remote) {
        let flow = match kind {
            Kind::Cloud(f) => Some(f),
            _ => None,
        };
        let remote = found.is_some_and(|s| s.off_remote);
        let actions = if remote { vec![] } else { vec![StoreAction { kind: StoreActionKind::TurnOn, label: tr(lang, "Resume refreshing") }] };
        let sub = if remote { base.line.as_ref().map_or_else(|| tr(lang, TURNED_OFF), |l| l.text.clone()) } else { tr(lang, TURNED_OFF) };
        return StoreRow { sub, off: true, connected: false, connect_flow: flow, actions, ..base };
    }
    let mut built = match (kind, found) {
        (Kind::Cloud(flow), Some(s)) if connected => {
            let mut actions = vec![StoreAction { kind: StoreActionKind::Sync, label: tr_with(lang, "Refresh {}", &[name]) }];
            if matches!(flow, ConnectFlow::SteamKeys | ConnectFlow::SteamProfile | ConnectFlow::SteamWindow | ConnectFlow::ApiKey) || (flow == ConnectFlow::SteamQr && !signed_in) {
                let keyless = id == "steam" && !s.key_saved && !signed_in;
                actions.push(StoreAction { kind: StoreActionKind::ChangeKey, label: tr(lang, if keyless { "Add a key" } else { "Change key" }) });
            }
            actions.push(StoreAction { kind: StoreActionKind::Disconnect, label: tr(lang, "Disconnect") });
            StoreRow { sub: connected_sub(lang, s), health: Some(health(lang, s)), actions, connect_flow: Some(flow), code_dialog: code_copy(lang, flow, name), login_window: login_copy(lang, flow, name), ..base }
        }
        (Kind::Cloud(flow), _) => {
            let mut actions = vec![StoreAction { kind: StoreActionKind::Connect, label: tr(lang, "Connect") }];
            if found.is_some_and(|s| s.microsoft_sign_in) {
                actions.push(StoreAction { kind: StoreActionKind::MicrosoftSignIn, label: tr(lang, "Sign in with Microsoft") });
            }
            let sub = if found.is_some_and(|s| s.locked) {
                tr(lang, UNLOCK_KEYCHAIN)
            } else if needs_key {
                tr(lang, NEEDS_KEY)
            } else {
                base.sub.clone()
            };
            StoreRow { sub, connect_flow: Some(flow), code_dialog: code_copy(lang, flow, name), login_window: login_copy(lang, flow, name), actions, ..base }
        }
        _ => base,
    };
    if built.experimental && built.connected {
        let last = built.actions.len().saturating_sub(1);
        built.actions.insert(last, StoreAction { kind: StoreActionKind::TurnOff, label: tr(lang, "Stop refreshing") });
    }
    built
}

fn status(lang: Lang, input: &SettingsInput, connected: usize) -> SyncStatus {
    let has_local = input.stores.iter().any(|s| s.id == LOCAL_GAMES && s.connected);
    let sync_all = (connected > 0 || has_local).then(|| tr(lang, "Refresh all stores"));
    let cancel = tr(lang, "Cancel");
    let sync_all_off = (connected == 0 && !has_local).then(|| tr(lang, "Connect a store to refresh."));
    let sync_command = tr(lang, "Refresh all stores");
    let cancel_command = tr(lang, "Cancel refresh");
    let stores = if connected == 0 { tr(lang, "No stores connected yet") } else { tr_with(lang, "{} connected", &[&plural(lang, connected as u32, "{} store", "{} stores")]) };
    let nothing = connected == 0 && !has_local;
    let (title, stores) = if nothing { (tr(lang, "No stores connected"), tr(lang, "Connect a store here, or pair a device to copy its games.")) } else { (tr(lang, "Everything is up to date"), stores) };
    SyncStatus { ok: !nothing, title, sub: stores, review: None, sync_all, cancel, sync_all_off, sync_command, cancel_command }
}

impl StoresSection {
    /// A phone has no second login window to watch, so those stores use the paste-the-code steps, and Steam
    /// asks for the key there (it cannot scan its own screen either).
    pub fn paste_code_only(&mut self) {
        for r in &mut self.rows {
            if r.connect_flow == Some(ConnectFlow::LoginWindow) {
                r.connect_flow = Some(ConnectFlow::CodePaste);
                r.login_window = None;
            }
            if matches!(r.connect_flow, Some(ConnectFlow::SteamQr | ConnectFlow::SteamWindow)) {
                r.connect_flow = Some(ConnectFlow::SteamKeys);
            }
        }
    }
}

pub(super) fn stores(input: &SettingsInput) -> StoresSection {
    let lang = input.lang;
    let mut rows: Vec<StoreRow> = CATALOG.iter().map(|(id, name, kind, sub)| row(lang, id, name, *kind, sub, input.stores.iter().find(|s| s.id == *id))).collect();
    rows.sort_by_key(|r| !r.connected);
    let connected = rows.iter().filter(|r| r.connected).count();
    let by_hand_line = by_hand_line(lang, &rows);
    StoresSection { head: head(lang, "stores", "Stores", "Connected stores supply your library and play history."), status: status(lang, input, connected), rows, by_hand_line }
}

/// How many names the collapsed row spells out before "and N more".
const BY_HAND_NAMED: usize = 3;

fn by_hand_line(lang: Lang, rows: &[StoreRow]) -> Option<ByHandLine> {
    let names: Vec<&str> = rows.iter().filter(|r| r.by_hand).map(|r| r.name.as_str()).collect();
    if names.is_empty() {
        return None;
    }
    let shown = names.iter().take(BY_HAND_NAMED).copied().collect::<Vec<_>>().join(", ");
    let rest = names.len().saturating_sub(BY_HAND_NAMED);
    let names_line = if rest == 0 { shown } else { tr_with(lang, "{} and {} more", &[&shown, &rest.to_string()]) };
    Some(ByHandLine {
        title: tr(lang, "Log by hand"),
        names: names_line,
        sub: tr(lang, "These stores have no API. Use Log missed play for them."),
        show: tr(lang, "Show"),
        hide: tr(lang, "Hide"),
    })
}
