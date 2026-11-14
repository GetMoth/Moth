//! The two source screens of first run (v22 requests 01 and 02): "Where do you play?" and
//! "Anywhere else?". Plain data in, every word out; the state names come from `connector_state`.
//! Rationale in src-tauri/README.md, "First run model".

use serde::Serialize;

use crate::connector_state::{line, ConnectorLine, ConnectorState, LineAction, LineActionKind, StateIn};
use super::plural;
use crate::i18n::{tr, tr_with, Lang};
use crate::steam_public::{FIND_ID_URL, PRIVACY_SETTINGS_URL};

pub const STORE_IDS: [&str; 3] = ["steam", "epic", "gog"];
pub const OTHER_IDS: [&str; 4] = ["itch", "xbox", "playstation", "nintendo"];

const UNOFFICIAL: &str = "Unofficial. It may stop working when the service changes.";
const UNOFFICIAL_SWITCH: &str = "Unofficial. It may stop working when the service changes. You can turn it off any time.";

/// What the caller knows about one source.
#[derive(Debug, Clone, Default)]
pub struct SourceIn {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub connecting: bool,
    pub importing: bool,
    pub games: u32,
    pub last_error: Option<String>,
    pub locked: bool,
    /// Steam answered, but the profile's game details are private.
    pub private_games: bool,
    pub off_by_user: bool,
    pub off_by_moth: bool,
    /// The signed-in account, when the store gave one ("Mira").
    pub account: Option<String>,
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
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunSteamPrivate"))]
pub struct SteamPrivate {
    pub heading: String,
    pub body: String,
    pub open_settings: String,
    pub settings_url: String,
    pub try_again: String,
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

fn meta(id: &str) -> (&'static str, bool, &'static str) {
    match id {
        "steam" => ("Steam", false, "Your library and play time, from your public profile"),
        "epic" => ("Epic", true, "Your library, and play time when Epic provides it"),
        "gog" => ("GOG", true, "Your library, and play time when GOG provides it"),
        "itch" => ("itch.io", false, "Your library. itch.io doesn't record play time."),
        "xbox" => ("Xbox", false, "Your library and play time"),
        "playstation" => ("PlayStation", true, "Your library and play time"),
        _ => ("Nintendo", true, "Your Switch play history"),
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
        locked: s.locked,
        off_by_user: s.off_by_user,
        off_by_moth: s.off_by_moth,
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
        C::KeyringLocked => tr(lang, "Your system keyring is locked. Unlock it and try again."),
        _ => l.text.clone(),
    }
}

pub fn tile(lang: Lang, s: &SourceIn) -> SourceTile {
    let (name, experimental, reads) = meta(&s.id);
    let named = SourceIn { name: name.into(), ..s.clone() };
    let mut l = line(lang, &state_in(&named));
    if l.state == ConnectorState::KeyringLocked {
        l.text = tr(lang, "Your system keyring is locked. Unlock it and try again.");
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
        cannot_open: tr_with(lang, "This device can't open the {} sign-in window. Sign in on another device and sync it here.", &[name]),
    }
}

fn tiles(lang: Lang, ids: &[&str], all: &[SourceIn]) -> Vec<SourceTile> {
    ids.iter()
        .map(|id| {
            let found = all.iter().find(|s| s.id == *id).cloned().unwrap_or_else(|| SourceIn { id: (*id).into(), ..SourceIn::default() });
            tile(lang, &found)
        })
        .collect()
}

pub fn stores_screen(lang: Lang, input: &SourcesIn) -> StoresScreen {
    let tiles = tiles(lang, &STORE_IDS, &input.sources);
    let connected = tiles.iter().filter(|t| t.can_disconnect).count() as u32;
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
        },
        steam_private: SteamPrivate {
            heading: tr(lang, "Steam can't see your games yet"),
            body: tr(lang, "Your game details are set to private. Set them to Public in Steam's privacy settings, then try again."),
            open_settings: tr(lang, "Open Steam privacy settings"),
            settings_url: PRIVACY_SETTINGS_URL.into(),
            try_again: tr(lang, "Try again"),
        },
        pair_button: tr(lang, "Pair a device"),
        continue_label: tr(lang, "Continue"),
        skip_label: tr(lang, "Skip for now"),
        back_label: tr(lang, "Back"),
        local_line: tr(lang, "Your library stays on this device."),
        offline_note: tr(lang, "You're offline. Stores need the internet to connect. Skip for now and add them later in Settings."),
        connected,
    }
}

fn folder_card(lang: Lang, f: &FolderIn) -> FolderSuggestion {
    FolderSuggestion {
        provider: f.provider.clone(),
        title: tr_with(lang, "We found a {} folder. Use it to keep devices in sync?", &[&f.provider]),
        sub: tr_with(lang, "Moth will keep an encrypted copy in {}", &[&f.path]),
        accept: tr(lang, "Use it"),
        decline: tr(lang, "Not now"),
        done: tr_with(lang, "Syncing through {}", &[&f.path]),
        chosen: f.chosen,
    }
}

pub fn sources_screen(lang: Lang, input: &SourcesIn) -> SourcesScreen {
    let tiles = tiles(lang, &OTHER_IDS, &input.sources).into_iter().map(|mut t| {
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
            title: tr(lang, "Use Moth on your phone or another computer"),
            body: tr(lang, "Pair them and your library, play and lists stay the same on both. Nothing goes through a server."),
            show_code: tr(lang, "Show a code on this device"),
            enter_code: tr(lang, "Enter a code from another device"),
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
        offline_note: tr(lang, "You're offline. These sources need the internet to connect. Pairing still works on the same network."),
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
        assert_eq!(s.tiles[0].reads, "Your library and play time, from your public profile");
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
        assert_eq!(failed.status, "Couldn't connect. Try again");
        assert_eq!(failed.line.action.as_ref().unwrap().label, "Retry");
        let locked = tile(Lang::English, &SourceIn { locked: true, ..steam.clone() });
        assert_eq!(locked.status, "Your system keyring is locked. Unlock it and try again.");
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
        assert_eq!(s.tiles[1].cannot_open, "This device can't open the Epic sign-in window. Sign in on another device and sync it here.");
        assert_eq!(s.pair_button, "Pair a device");
    }

    #[test]
    fn steam_private_and_fallback_copy_are_exact() {
        let s = stores_screen(Lang::English, &with(vec![]));
        assert_eq!(s.steam_private.heading, "Steam can't see your games yet");
        assert_eq!(s.steam_private.body, "Your game details are set to private. Set them to Public in Steam's privacy settings, then try again.");
        assert_eq!((s.steam_private.open_settings.as_str(), s.steam_private.try_again.as_str()), ("Open Steam privacy settings", "Try again"));
        assert_eq!(s.steam_fallback.label, "Steam profile name or ID");
        assert_eq!(s.steam_fallback.use_window, "Use the Steam window instead");
        assert_eq!(s.steam_fallback.find_link, "Where do I find this?");
        assert_eq!(s.steam_fallback.waiting, "Waiting for the Steam window");
        assert_eq!(s.steam_fallback.use_name, "Use a profile name instead");
        let private = SourceIn { id: "steam".into(), connected: true, private_games: true, ..SourceIn::default() };
        assert!(tile(Lang::English, &private).private_games);
        assert!(!tile(Lang::English, &SourceIn { id: "epic".into(), connected: true, private_games: true, ..SourceIn::default() }).private_games);
    }

    #[test]
    fn the_offline_notes_are_exact() {
        assert_eq!(stores_screen(Lang::English, &with(vec![])).offline_note, "You're offline. Stores need the internet to connect. Skip for now and add them later in Settings.");
        let o = sources_screen(Lang::English, &with(vec![]));
        assert_eq!(o.offline_note, "You're offline. These sources need the internet to connect. Pairing still works on the same network.");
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
                ("itch", "Your library. itch.io doesn't record play time."),
                ("xbox", "Your library and play time"),
                ("playstation", "Your library and play time"),
                ("nintendo", "Your Switch play history"),
            ]
        );
        let flags: Vec<bool> = s.tiles.iter().map(|t| t.experimental).collect();
        assert_eq!(flags, [false, false, true, true]);
        assert_eq!(s.tiles[2].unofficial.as_deref(), Some("Unofficial. It may stop working when the service changes. You can turn it off any time."));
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
        assert_eq!(t.status, "Turned off for now. This source stopped working and we're fixing it.");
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
        assert_eq!(s.pair.title, "Use Moth on your phone or another computer");
        assert_eq!(s.pair.body, "Pair them and your library, play and lists stay the same on both. Nothing goes through a server.");
        assert_eq!((s.pair.show_code.as_str(), s.pair.enter_code.as_str()), ("Show a code on this device", "Enter a code from another device"));
        let f = s.folder.unwrap();
        assert_eq!(f.title, "We found a Dropbox folder. Use it to keep devices in sync?");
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
}
