//! The source screen of first run, "Where do you play?": stores, consoles, pairing and the optional
//! price key on one screen. `stores_screen` and `sources_screen` still split the tiles (stores, then
//! itch.io and the consoles) so the screen can group them. Plain data in, every word out; the state
//! names come from `connector_state`.
//! Rationale in src-tauri/README.md, "First run model".

use serde::Serialize;

use crate::connector_state::{line, ConnectorLine, ConnectorState, LineAction, LineActionKind, StateIn};
use super::plural;
use crate::i18n::{tr, tr_plural, tr_plural_grouped_with, tr_with, Lang};
use crate::steam_public::{FIND_ID_URL, PRIVACY_SETTINGS_URL};

pub const STORE_IDS: [&str; 3] = ["steam", "epic", "gog"];
pub const OTHER_IDS: [&str; 4] = ["itch", "xbox", "playstation", "nintendo"];

const UNOFFICIAL: &str = "Unofficial. It may stop working when the service changes.";
const UNOFFICIAL_SWITCH: &str = "Unofficial. It may stop working when the service changes.";

/// What the caller knows about one source.
#[derive(Debug, Clone, Default)]
pub struct SourceIn {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub connecting: bool,
    pub importing: bool,
    pub games: u32,
    /// Games already in the library from this PC's own files while the store is not signed in; they count as found.
    pub found_here: u32,
    pub last_error: Option<String>,
    pub locked: bool,
    /// Steam answered, but the profile's game details are private.
    pub private_games: bool,
    pub off_by_user: bool,
    pub off_by_moth: bool,
    /// The signed-in account, when the store gave one ("Mira").
    pub account: Option<String>,
    /// Games in the library from this store, the ones another device synced over included.
    pub library_games: u32,
}

/// A synced-folder provider found on this computer.
#[derive(Debug, Clone)]
pub struct FolderIn {
    pub provider: String,
    /// Where Moth would keep its copy, as shown ("~/Dropbox/Moth").
    pub path: String,
    /// Already chosen.
    pub chosen: bool,
}

#[derive(Debug, Clone)]
pub struct NearbyIn {
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct SourcesIn {
    pub sources: Vec<SourceIn>,
    pub folder: Option<FolderIn>,
    pub nearby: Vec<NearbyIn>,
    /// The folder suggestion applies to this device (desktop and Deck, not a phone).
    pub folder_allowed: bool,
    /// The device this one is paired with, for the phone's Sync step and its "Synced from" stores.
    pub paired: Option<super::PairedIn>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunSourceTile"))]
pub struct SourceTile {
    pub id: String,
    pub name: String,
    pub experimental: bool,
    /// "What we read".
    pub reads: String,
    /// The unofficial warning, shown before connecting.
    pub unofficial: Option<String>,
    pub state: ConnectorState,
    pub line: ConnectorLine,
    /// The line under the name: "Found 1,032 games", "Waiting for the Steam window" or the state's own words.
    pub status: String,
    pub account: Option<String>,
    pub games: u32,
    pub private_games: bool,
    pub can_disconnect: bool,
    pub can_turn_off: bool,
    pub off: bool,
    pub off_by_moth: bool,
    pub switch_label: String,
    pub disconnect_label: String,
    /// The toast after Disconnect (no Undo).
    pub disconnect_toast: String,
    /// "Needs the internet", shown instead of the status while offline.
    pub offline_status: String,
    /// What the tile says on a device that cannot open the sign-in window.
    pub cannot_open: String,
    /// The paired device whose library brought this store's games, while it is not connected here.
    pub synced_from: Option<String>,
    /// "812 games", or "Connected on Mira's PC" for a console.
    pub synced_line: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunSteamFallback"))]
pub struct SteamFallback {
    pub waiting: String,
    pub cancel: String,
    pub use_name: String,
    pub label: String,
    pub find_link: String,
    pub find_url: String,
    pub connect: String,
    pub use_window: String,
    pub placeholder: String,
    /// Connect starts with the QR code (`steam_qr::STEAM_QR_SHIPPED`); otherwise with the Steam window when `window`,
    /// else with the profile name when `profile`, else with the key dialog.
    pub qr: bool,
    /// The Steam window is offered (`steam_openid::STEAM_WINDOW_SHIPPED`). Off: the key is the only way to connect Steam.
    pub window: bool,
    /// Connect starts with the profile name (`steam_openid::STEAM_PROFILE_SHIPPED`), the key the other way. No sign-in.
    pub profile: bool,
    /// "Use a key instead", beside the QR code or the Steam window.
    pub use_key: String,
    /// Why Moth does not sign in to Steam, shown on the Steam tile while the QR sign-in is off.
    pub warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunSteamPrivate"))]
pub struct SteamPrivate {
    pub heading: String,
    pub body: String,
    pub open_settings: String,
    pub settings_url: String,
    pub try_again: String,
}

/// The box for a Steam whose game details are private: first run's Stores step and the Steam dialog both show it.
pub fn steam_private(lang: Lang) -> SteamPrivate {
    SteamPrivate {
        heading: tr(lang, "Steam can't see your games yet"),
        body: tr(lang, "Your Steam game details are private. Set them to Public in Steam privacy settings, then retry."),
        open_settings: tr(lang, "Open Steam privacy settings"),
        settings_url: PRIVACY_SETTINGS_URL.into(),
        try_again: tr(lang, "Try again"),
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunStoresScreen"))]
pub struct StoresScreen {
    pub title: String,
    pub sub: String,
    pub tiles: Vec<SourceTile>,
    pub steam_fallback: SteamFallback,
    pub steam_private: SteamPrivate,
    pub pair_button: String,
    pub continue_label: String,
    pub skip_label: String,
    pub back_label: String,
    pub local_line: String,
    pub offline_note: String,
    pub connected: u32,
    /// Group labels on the merged screen: "Stores", "Consoles and other devices", "Optional".
    pub stores_label: String,
    pub devices_label: String,
    pub optional_label: String,
    /// Games found across every connected source, as shown ("1,287") and its label ("games found").
    pub total: u32,
    pub total_text: String,
    pub total_label: String,
    /// "Continue with 1,287 games", or plain "Continue" while nothing is found.
    pub continue_with: String,
    pub prices: PricesRow,
}

/// The optional price key row: an IsThereAnyDeal key now, instead of later in Settings.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunPricesRow"))]
pub struct PricesRow {
    pub title: String,
    pub body: String,
    pub add: String,
    pub saved: String,
    pub change: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunPairCard"))]
pub struct PairCard {
    pub title: String,
    pub body: String,
    pub show_code: String,
    pub enter_code: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunFolderSuggestion"))]
pub struct FolderSuggestion {
    pub provider: String,
    pub title: String,
    pub sub: String,
    pub accept: String,
    pub decline: String,
    /// What the card says once chosen.
    pub done: String,
    pub chosen: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunNearbySuggestion"))]
pub struct NearbySuggestion {
    pub name: String,
    pub title: String,
    pub accept: String,
    pub decline: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunSourcesScreen"))]
pub struct SourcesScreen {
    pub title: String,
    pub sub: String,
    pub tiles: Vec<SourceTile>,
    pub pair: PairCard,
    pub folder: Option<FolderSuggestion>,
    pub nearby: Vec<NearbySuggestion>,
    pub continue_label: String,
    pub skip_label: String,
    pub back_label: String,
    pub offline_note: String,
}

fn found(lang: Lang, games: u32) -> String {
    tr_with(lang, "Found {}", &[&plural(lang, games, "{} game", "{} games")])
}

/// The Steam tile reads the public profile while a Steam can connect by profile name, else the key.
fn meta(id: &str) -> (&'static str, bool, &'static str) {
    match id {
        "steam" if crate::steam_openid::STEAM_PROFILE_SHIPPED => ("Steam", false, "Your library, and play time where your public profile shows it"),
        "steam" => ("Steam", false, "Your library and play time, read with a Steam Web API key"),
        "epic" => ("Epic", true, "Your library, and play time when Epic provides it"),
        "gog" => ("GOG", true, "Your library, and play time when GOG provides it"),
        "itch" => ("itch.io", false, "Your library. itch.io doesn't share play time."),
        "xbox" => ("Xbox", false, "Your library and play time"),
        "playstation" => ("PlayStation", true, "Your library and play time"),
        _ => ("Nintendo", true, "Switch play history"),
    }
}

fn state_in(s: &SourceIn) -> StateIn {
    StateIn {
        name: s.name.clone(),
        connected: s.connected,
        connecting: s.connecting,
        syncing: s.importing,
        progress: None,
        games: s.games,
        last_sync_secs: None,
        last_error: s.last_error.clone(),
        login_expired: false,
        locked: s.locked,
        off_by_user: s.off_by_user,
        off_by_moth: s.off_by_moth,
        changed_until_update: false,
    }
}

fn status_of(lang: Lang, s: &SourceIn, l: &ConnectorLine) -> String {
    use ConnectorState as C;
    let counted = |games: u32| if s.id == "nintendo" { tr_with(lang, "Found {} with play history", &[&plural(lang, games, "{} game", "{} games")]) } else { found(lang, games) };
    match l.state {
        C::Connecting => tr_with(lang, "Waiting for the {} window", &[&s.name]),
        C::Connected | C::LastSynced if s.games > 0 => counted(s.games),
        C::Connected | C::LastSynced => tr(lang, "Connected"),
        C::Syncing if s.games > 0 => tr_with(lang, "Importing \u{b7} {} so far", &[&plural(lang, s.games, "{} game", "{} games")]),
        C::Syncing => tr(lang, "Importing\u{2026}"),
        C::KeyringLocked => tr(lang, "Keyring locked. Unlock it, then retry."),
        _ => l.text.clone(),
    }
}

pub fn tile(lang: Lang, s: &SourceIn) -> SourceTile {
    let (name, experimental, reads) = meta(&s.id);
    let named = SourceIn { name: name.into(), ..s.clone() };
    let mut l = line(lang, &state_in(&named));
    if l.state == ConnectorState::KeyringLocked {
        l.text = tr(lang, "Keyring locked. Unlock it, then retry.");
        l.action = Some(LineAction { kind: LineActionKind::Retry, label: tr(lang, "Retry") });
        l.inbox = None;
    }
    if l.state == ConnectorState::Connecting {
        l.text = tr_with(lang, "Waiting for the {} window", &[name]);
    }
    let status = status_of(lang, &named, &l);
    let off = matches!(l.state, ConnectorState::TurnedOffByUser);
    let disconnect_toast = if s.id == "steam" { tr(lang, "Disconnected Steam. Your Steam games are hidden until you reconnect.") } else { tr_with(lang, "Disconnected {}. Your games stay.", &[name]) };
    SourceTile {
        id: s.id.clone(),
        name: name.into(),
        experimental,
        reads: tr(lang, reads),
        unofficial: experimental.then(|| tr(lang, UNOFFICIAL)),
        state: l.state,
        line: l,
        status,
        account: s.account.clone().filter(|_| s.connected).map(|a| tr_with(lang, "Signed in as {}", &[&a])),
        games: s.games,
        private_games: s.private_games && s.id == "steam" && s.connected,
        can_disconnect: s.connected && !s.off_by_moth,
        can_turn_off: experimental && s.connected && !s.off_by_moth,
        off,
        off_by_moth: s.off_by_moth,
        switch_label: tr_with(lang, "Use {}", &[name]),
        disconnect_label: tr(lang, "Disconnect"),
        disconnect_toast,
        offline_status: tr(lang, "Needs the internet"),
        cannot_open: tr_with(lang, "This device can't open the {} sign-in. Sign in on another device, then sync.", &[name]),
        synced_from: None,
        synced_line: None,
    }
}

/// The store's own short name ("Epic", "Nintendo").
pub fn short_name(id: &str) -> &'static str {
    meta(id).0
}

fn tiles(lang: Lang, ids: &[&str], input: &SourcesIn) -> Vec<SourceTile> {
    let device = input.paired.as_ref().map(|p| p.peer.name.as_str());
    ids.iter()
        .map(|id| {
            let found = input.sources.iter().find(|s| s.id == *id).cloned().unwrap_or_else(|| SourceIn { id: (*id).into(), ..SourceIn::default() });
            let mut t = tile(lang, &found);
            if let Some(device) = device.filter(|_| !found.connected && found.library_games > 0) {
                t.synced_from = Some(device.to_string());
                t.synced_line = Some(super::phone::synced_line(lang, id, found.library_games, device));
            }
            t
        })
        .collect()
}

pub fn stores_screen(lang: Lang, input: &SourcesIn) -> StoresScreen {
    let tiles = tiles(lang, &STORE_IDS, input);
    let connected = tiles.iter().filter(|t| t.can_disconnect).count() as u32;
    let total: u32 = input.sources.iter().map(|s| if s.connected || s.importing { s.games } else { s.found_here }).sum();
    StoresScreen {
        title: tr(lang, "Where do you play?"),
        sub: tr(lang, "Connect any, or none. You can add more later in Settings."),
        tiles,
        steam_fallback: SteamFallback {
            waiting: tr(lang, "Waiting for the Steam window"),
            cancel: tr(lang, "Cancel"),
            use_name: tr(lang, "Use a profile name instead"),
            label: tr(lang, "Steam profile name or ID"),
            find_link: tr(lang, "Where do I find this?"),
            find_url: FIND_ID_URL.into(),
            connect: tr(lang, "Connect"),
            use_window: tr(lang, "Use the Steam window instead"),
            placeholder: tr(lang, "Your profile name, or the number in its address"),
            qr: crate::steam_qr::STEAM_QR_SHIPPED,
            window: crate::steam_openid::STEAM_WINDOW_SHIPPED,
            profile: crate::steam_openid::STEAM_PROFILE_SHIPPED,
            use_key: tr(lang, "Use a key instead"),
            warning: crate::steam_qr::connect_warning(lang),
        },
        steam_private: steam_private(lang),
        pair_button: tr(lang, "Pair a device"),
        continue_label: tr(lang, "Continue"),
        skip_label: tr(lang, "Skip for now"),
        back_label: tr(lang, "Back"),
        local_line: tr(lang, "Your library stays on this device."),
        offline_note: tr(lang, "You're offline. Stores need internet. Add them later in Settings."),
        connected,
        stores_label: tr(lang, "Stores"),
        devices_label: tr(lang, "Consoles and other devices"),
        optional_label: tr(lang, "Optional"),
        total,
        total_text: super::thousands(lang, i64::from(total)),
        total_label: tr_plural(lang, i64::from(total), "game found", "games found"),
        continue_with: if total == 0 { tr(lang, "Continue") } else { tr_plural_grouped_with(lang, i64::from(total), "Continue with {} game", "Continue with {} games", &[]) },
        prices: PricesRow {
            title: tr(lang, "Prices"),
            body: tr(lang, "Deals on your wishlist and DLC in every store, with a free IsThereAnyDeal key"),
            add: tr(lang, "Add a price key"),
            saved: tr(lang, "Price key saved"),
            change: tr(lang, "Change"),
        },
    }
}

fn folder_card(lang: Lang, f: &FolderIn) -> FolderSuggestion {
    let named = !f.provider.is_empty();
    FolderSuggestion {
        provider: if named { f.provider.clone() } else { tr(lang, "A shared folder") },
        title: if named { tr_with(lang, "Moth found a {} folder. Use it to sync your devices?", &[&f.provider]) } else { tr(lang, "Moth found a shared folder. Use it to sync your devices?") },
        sub: tr_with(lang, "Moth will keep an encrypted copy in {}", &[&f.path]),
        accept: tr(lang, "Use it"),
        decline: tr(lang, "Not now"),
        done: tr_with(lang, "Syncing through {}", &[&f.path]),
        chosen: f.chosen,
    }
}

pub fn sources_screen(lang: Lang, input: &SourcesIn) -> SourcesScreen {
    let tiles = tiles(lang, &OTHER_IDS, input).into_iter().map(|mut t| {
        if t.experimental {
            t.unofficial = Some(tr(lang, UNOFFICIAL_SWITCH));
        }
        t
    });
    SourcesScreen {
        title: tr(lang, "Anywhere else?"),
        sub: tr(lang, "All optional. You can add any of these later in Settings."),
        tiles: tiles.collect(),
        pair: PairCard {
            title: tr(lang, "Your phone or another computer"),
            body: tr(lang, "Library, play and lists match on both. No server."),
            show_code: tr(lang, "Show a code"),
            enter_code: tr(lang, "Enter a code"),
        },
        folder: input.folder.as_ref().filter(|_| input.folder_allowed).map(|f| folder_card(lang, f)),
        nearby: input
            .nearby
            .iter()
            .map(|n| NearbySuggestion { name: n.name.clone(), title: tr_with(lang, "{} is on this network. Pair with it?", &[&n.name]), accept: tr(lang, "Pair"), decline: tr(lang, "Not now") })
            .collect(),
        continue_label: tr(lang, "Continue"),
        skip_label: tr(lang, "Skip for now"),
        back_label: tr(lang, "Back"),
        offline_note: tr(lang, "You're offline. Stores need internet. Pairing works on the same network."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(id: &str) -> SourceIn {
        SourceIn { id: id.into(), ..SourceIn::default() }
    }

    fn with(list: Vec<SourceIn>) -> SourcesIn {
        SourcesIn { sources: list, folder_allowed: true, ..SourcesIn::default() }
    }

    #[test]
    fn screen_one_has_three_stores_and_the_exact_words() {
        let s = stores_screen(Lang::English, &with(vec![]));
        assert_eq!(s.title, "Where do you play?");
        assert_eq!(s.sub, "Connect any, or none. You can add more later in Settings.");
        let ids: Vec<&str> = s.tiles.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["steam", "epic", "gog"]);
        assert_eq!(s.tiles[0].reads, "Your library and play time, read with a Steam Web API key");
        assert_eq!(s.tiles[1].reads, "Your library, and play time when Epic provides it");
        assert_eq!(s.tiles[2].reads, "Your library, and play time when GOG provides it");
        assert_eq!(s.local_line, "Your library stays on this device.");
        assert_eq!((s.continue_label.as_str(), s.skip_label.as_str()), ("Continue", "Skip for now"));
    }

    #[test]
    fn epic_and_gog_carry_the_experimental_warning_and_steam_does_not() {
        let s = stores_screen(Lang::English, &with(vec![]));
        assert!(!s.tiles[0].experimental && s.tiles[0].unofficial.is_none());
        for t in &s.tiles[1..] {
            assert!(t.experimental);
            assert_eq!(t.unofficial.as_deref(), Some("Unofficial. It may stop working when the service changes."));
        }
    }

    #[test]
    fn every_tile_state_reads_as_the_frames_say() {
        let steam = SourceIn { id: "steam".into(), ..SourceIn::default() };
        assert_eq!(tile(Lang::English, &steam).status, "Not connected");
        assert_eq!(tile(Lang::English, &SourceIn { connecting: true, ..steam.clone() }).status, "Waiting for the Steam window");
        let up = SourceIn { connected: true, games: 1032, account: Some("Mira".into()), ..steam.clone() };
        let t = tile(Lang::English, &up);
        assert_eq!(t.status, "Found 1,032 games");
        assert_eq!(t.account.as_deref(), Some("Signed in as Mira"));
        assert!(t.can_disconnect);
        assert_eq!(tile(Lang::English, &SourceIn { connected: true, games: 1, ..steam.clone() }).status, "Found 1 game");
        let failed = tile(Lang::English, &SourceIn { last_error: Some("boom".into()), ..steam.clone() });
        assert_eq!(failed.status, "Can't connect.");
        assert_eq!(failed.line.action.as_ref().unwrap().label, "Retry");
        let locked = tile(Lang::English, &SourceIn { locked: true, ..steam.clone() });
        assert_eq!(locked.status, "Keyring locked. Unlock it, then retry.");
        assert_eq!(locked.line.action.as_ref().unwrap().kind, LineActionKind::Retry);
        assert_eq!(tile(Lang::English, &SourceIn { connected: true, importing: true, games: 40, ..steam }).status, "Importing \u{b7} 40 games so far");
    }

    #[test]
    fn disconnect_never_deletes_and_says_so() {
        let s = stores_screen(Lang::English, &with(vec![]));
        assert_eq!(s.tiles[0].disconnect_toast, "Disconnected Steam. Your Steam games are hidden until you reconnect.");
        assert_eq!(s.tiles[1].disconnect_toast, "Disconnected Epic. Your games stay.");
        assert_eq!(s.tiles[2].disconnect_toast, "Disconnected GOG. Your games stay.");
    }

    #[test]
    fn the_deck_line_names_the_store() {
        let s = stores_screen(Lang::English, &with(vec![]));
        assert_eq!(s.tiles[1].cannot_open, "This device can't open the Epic sign-in. Sign in on another device, then sync.");
        assert_eq!(s.pair_button, "Pair a device");
    }

    #[test]
    fn steam_private_and_fallback_copy_are_exact() {
        let s = stores_screen(Lang::English, &with(vec![]));
        assert_eq!(s.steam_private.heading, "Steam can't see your games yet");
        assert_eq!(s.steam_private.body, "Your Steam game details are private. Set them to Public in Steam privacy settings, then retry.");
        assert_eq!((s.steam_private.open_settings.as_str(), s.steam_private.try_again.as_str()), ("Open Steam privacy settings", "Try again"));
        assert_eq!(s.steam_fallback.label, "Steam profile name or ID");
        assert_eq!(s.steam_fallback.use_window, "Use the Steam window instead");
        assert_eq!(s.steam_fallback.find_link, "Where do I find this?");
        assert_eq!(s.steam_fallback.waiting, "Waiting for the Steam window");
        assert_eq!(s.steam_fallback.use_name, "Use a profile name instead");
        assert!(!s.steam_fallback.qr && !s.steam_fallback.window && !s.steam_fallback.profile, "Connect opens the key dialog: no profile name, no QR code, no Steam window");
        assert_eq!(s.steam_fallback.use_key, "Use a key instead");
        assert_eq!(s.steam_fallback.warning.as_deref(), Some("Moth doesn't sign in to your Steam account. Steam's security can treat third-party sign-ins as a stolen session."));
        let private = SourceIn { id: "steam".into(), connected: true, private_games: true, ..SourceIn::default() };
        assert!(tile(Lang::English, &private).private_games);
        assert!(!tile(Lang::English, &SourceIn { id: "epic".into(), connected: true, private_games: true, ..SourceIn::default() }).private_games);
    }

    #[test]
    fn the_offline_notes_are_exact() {
        assert_eq!(stores_screen(Lang::English, &with(vec![])).offline_note, "You're offline. Stores need internet. Add them later in Settings.");
        let o = sources_screen(Lang::English, &with(vec![]));
        assert_eq!(o.offline_note, "You're offline. Stores need internet. Pairing works on the same network.");
        assert_eq!(o.tiles[0].offline_status, "Needs the internet");
    }

    #[test]
    fn screen_two_rows_and_their_lines() {
        let s = sources_screen(Lang::English, &with(vec![]));
        assert_eq!(s.title, "Anywhere else?");
        assert_eq!(s.sub, "All optional. You can add any of these later in Settings.");
        let reads: Vec<(&str, &str)> = s.tiles.iter().map(|t| (t.id.as_str(), t.reads.as_str())).collect();
        assert_eq!(
            reads,
            [
                ("itch", "Your library. itch.io doesn't share play time."),
                ("xbox", "Your library and play time"),
                ("playstation", "Your library and play time"),
                ("nintendo", "Switch play history"),
            ]
        );
        let flags: Vec<bool> = s.tiles.iter().map(|t| t.experimental).collect();
        assert_eq!(flags, [false, false, true, true]);
        assert_eq!(s.tiles[2].unofficial.as_deref(), Some("Unofficial. It may stop working when the service changes."));
    }

    #[test]
    fn nintendo_counts_games_with_play_history() {
        let n = tile(Lang::English, &SourceIn { id: "nintendo".into(), connected: true, games: 18, ..SourceIn::default() });
        assert_eq!(n.status, "Found 18 games with play history");
        assert!(n.can_turn_off);
    }

    #[test]
    fn the_switch_appears_only_for_a_connected_experimental_source() {
        assert!(!tile(Lang::English, &src("playstation")).can_turn_off);
        assert!(!tile(Lang::English, &SourceIn { id: "xbox".into(), connected: true, ..SourceIn::default() }).can_turn_off);
        let on = tile(Lang::English, &SourceIn { id: "playstation".into(), connected: true, games: 3, ..SourceIn::default() });
        assert!(on.can_turn_off && !on.off);
        let off = tile(Lang::English, &SourceIn { id: "playstation".into(), connected: true, off_by_user: true, ..SourceIn::default() });
        assert!(off.can_turn_off && off.off);
        assert_eq!(off.status, "Refreshing paused");
    }

    #[test]
    fn a_source_turned_off_by_moth_explains_itself() {
        let t = tile(Lang::English, &SourceIn { id: "playstation".into(), connected: true, off_by_moth: true, ..SourceIn::default() });
        assert_eq!(t.status, "Stopped working.");
        assert_eq!(t.line.why.as_ref().unwrap().button, "Why?");
        assert!(!t.can_turn_off && !t.can_disconnect);
    }

    #[test]
    fn the_pair_card_and_suggestions_read_as_the_frames_say() {
        let folder = FolderIn { provider: "Dropbox".into(), path: "~/Dropbox/Moth".into(), chosen: false };
        let mut input = with(vec![]);
        input.folder = Some(folder.clone());
        input.nearby = vec![NearbyIn { name: "Mira's phone".into() }];
        let s = sources_screen(Lang::English, &input);
        assert_eq!(s.pair.title, "Your phone or another computer");
        assert_eq!(s.pair.body, "Library, play and lists match on both. No server.");
        assert_eq!((s.pair.show_code.as_str(), s.pair.enter_code.as_str()), ("Show a code", "Enter a code"));
        let f = s.folder.unwrap();
        assert_eq!(f.title, "Moth found a Dropbox folder. Use it to sync your devices?");
        assert_eq!(f.sub, "Moth will keep an encrypted copy in ~/Dropbox/Moth");
        assert_eq!((f.accept.as_str(), f.decline.as_str(), f.done.as_str()), ("Use it", "Not now", "Syncing through ~/Dropbox/Moth"));
        assert_eq!(s.nearby[0].title, "Mira's phone is on this network. Pair with it?");
        assert_eq!(s.nearby[0].accept, "Pair");
    }

    #[test]
    fn a_phone_is_not_offered_a_shared_folder() {
        let mut input = with(vec![]);
        input.folder = Some(FolderIn { provider: "Dropbox".into(), path: "~/Dropbox/Moth".into(), chosen: false });
        input.folder_allowed = false;
        assert!(sources_screen(Lang::English, &input).folder.is_none());
    }

    #[test]
    fn the_merged_screen_counts_every_connected_source_and_says_so_on_continue() {
        let none = stores_screen(Lang::English, &with(vec![]));
        assert_eq!((none.total, none.continue_with.as_str()), (0, "Continue"));
        let steam = SourceIn { connected: true, games: 812, ..src("steam") };
        let itch = SourceIn { connected: true, games: 475, ..src("itch") };
        let idle = SourceIn { games: 9, ..src("gog") };
        let s = stores_screen(Lang::English, &with(vec![steam, itch, idle]));
        assert_eq!((s.total, s.total_text.as_str(), s.total_label.as_str()), (1287, "1,287", "games found"));
        assert_eq!(s.continue_with, "Continue with 1,287 games");
        assert_eq!((s.stores_label.as_str(), s.devices_label.as_str(), s.optional_label.as_str()), ("Stores", "Consoles and other devices", "Optional"));
        assert_eq!(s.prices.add, "Add a price key");
        let one = stores_screen(Lang::English, &with(vec![SourceIn { connected: true, games: 1, ..src("steam") }]));
        assert_eq!((one.total_label.as_str(), one.continue_with.as_str()), ("game found", "Continue with 1 game"));
    }

    #[test]
    fn games_found_on_this_pc_count_until_a_sign_in_takes_over() {
        let found = SourceIn { games: 40, found_here: 40, ..src("gog") };
        let s = stores_screen(Lang::English, &with(vec![found.clone(), SourceIn { connected: true, games: 100, ..src("steam") }]));
        assert_eq!((s.total, s.continue_with.as_str()), (140, "Continue with 140 games"));
        let signed_in = SourceIn { connected: true, games: 250, found_here: 0, ..found };
        assert_eq!(stores_screen(Lang::English, &with(vec![signed_in])).total, 250);
    }
}
