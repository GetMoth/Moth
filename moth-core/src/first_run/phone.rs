//! The phone's four-step first run: Sync, phone games, stores, profile. Plain data in, every word out.
//! Rules and decisions are in src-tauri/README.md, "Phone first run".

use serde::Serialize;

use super::{plural, thousands, Dot, FirstRunInput, SourcesIn, Step};
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::pairing::preview::DeviceKind;
use crate::pairing::view::DeviceCard;

pub const PHONE_DOTS: usize = 4;

/// A synced run under this many seconds old reads "just now".
pub const JUST_NOW_SECS: i64 = 300;

/// The consoles: the phone can sign in to these itself, so it reads them while the other device is off.
pub const CONSOLE_IDS: [&str; 3] = ["xbox", "playstation", "nintendo"];

/// Every phone takes the same four steps; pairing changes what they show, not which there are.
pub fn steps_phone() -> Vec<Step> {
    vec![Step::Sync, Step::PhoneGames, Step::Stores, Step::Profile]
}

impl Step {
    /// Which of the phone's four dots the screen sits under, for the four phone steps.
    pub fn phone_dot(self) -> Option<usize> {
        steps_phone().iter().position(|s| *s == self)
    }

    /// Where a saved step lands in the four-step run, never further back than it was. A phone step keeps its place; from
    /// the older run, Hello goes to Sync, the old Sources screen and the desktop's Steam library step to Stores, and every step after Stores to Profile, the
    /// last phone step, where Finish is.
    pub fn phone_resume(self) -> Step {
        match self {
            Self::Hello | Self::Sync => Self::Sync,
            Self::PhoneGames => Self::PhoneGames,
            Self::Profile => Self::Profile,
            Self::Stores | Self::Sources | Self::SteamLibrary => Self::Stores,
            Self::Evenings | Self::Lighting | Self::Reveal | Self::FirstThree | Self::StartsTonight => Self::Profile,
        }
    }
}

fn phone_at(step: Step) -> usize {
    step.phone_resume().phone_dot().unwrap_or(0)
}

pub fn phone_dots(step: Step) -> Vec<Dot> {
    let at = phone_at(step);
    (0..PHONE_DOTS).map(|i| if i < at { Dot::Done } else if i == at { Dot::Current } else { Dot::ToCome }).collect()
}

/// "Step 2 of 4".
pub fn phone_step_label(lang: Lang, step: Step) -> String {
    let at = phone_at(step);
    tr_with(lang, "Step {} of {}", &[&thousands(lang, (at + 1) as i64), &thousands(lang, PHONE_DOTS as i64)])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunPhoneResume"))]
pub struct PhoneResume {
    pub from: Step,
    pub to: Step,
}

/// One entry per stored ordinal, in ordinal order.
pub fn phone_resume() -> Vec<PhoneResume> {
    Step::BY_ORDINAL.iter().flatten().map(|s| PhoneResume { from: *s, to: s.phone_resume() }).collect()
}

/// The fixed words of the four phone steps.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunPhone"))]
pub struct PhoneCopy {
    pub sync_title: String,
    pub sync_body: String,
    /// "On the other device, open **Settings → Devices → Pair a device**.", cut around the bold place.
    pub sync_note: Vec<String>,
    pub scan: String,
    pub enter: String,
    pub show: String,
    pub alone: String,
    pub waiting_title: String,
    pub waiting_body: String,
    pub waiting_status: String,
    pub scan_instead: String,
    pub ask_title: String,
    pub ask_body: String,
    pub ask_steps: Vec<String>,
    pub open_settings: String,
    pub denied_title: String,
    pub denied_body: String,
    pub denied_status: String,
    pub open_again: String,
    pub by_hand: String,
    pub found_title: String,
    pub found_body: String,
    pub none_title: String,
    pub none_body: String,
    pub none_status: String,
    pub stores_title: String,
    pub stores_body: String,
    pub stores_label: String,
    pub consoles_label: String,
    pub optional_label: String,
    pub experimental_note: String,
    pub finish: String,
    pub continue_label: String,
    pub skip: String,
    pub back: String,
}

/// `template` with its one `{}` filled by `bold`, cut around it: [before, bold, after].
fn cut_around(template: &str, bold: &str) -> Vec<String> {
    match template.split_once("{}") {
        Some((before, after)) => vec![before.into(), bold.into(), after.into()],
        None => vec![template.into()],
    }
}

pub fn phone_copy(lang: Lang) -> PhoneCopy {
    PhoneCopy {
        sync_title: tr(lang, "Sync with your other device"),
        sync_body: tr(lang, "Have Moth on a PC, Steam Deck or another phone? Pair this phone with it and your library, play and lists come over. No server."),
        sync_note: cut_around(&tr(lang, "On the other device, open {}."), &tr(lang, "Settings → Devices → Pair a device")),
        scan: tr(lang, "Scan its code"),
        enter: tr(lang, "Enter the code"),
        show: tr(lang, "Show a code here"),
        alone: tr(lang, "I don't have Moth on another device"),
        waiting_title: tr(lang, "Scan this on your other device"),
        waiting_body: tr(lang, "On your other device, open Settings → Devices → Pair a device, then scan or type this."),
        waiting_status: tr(lang, "Waiting for your other device"),
        scan_instead: tr(lang, "Scan its code instead"),
        ask_title: tr(lang, "Let Moth see which games you open"),
        ask_body: tr(lang, "Moth reads only which games were open, never messages, sites or typing. It stays on this phone."),
        ask_steps: vec![tr(lang, "Tap Open settings"), tr(lang, "Find Moth in the list and switch it on"), tr(lang, "Come back here")],
        open_settings: tr(lang, "Open settings"),
        denied_title: tr(lang, "Moth can't see your phone games yet"),
        denied_body: tr(lang, "Usage access is still off. Turn it on, or log phone play by hand. You can also turn it on later in Settings."),
        denied_status: tr(lang, "Usage access is off for Moth"),
        open_again: tr(lang, "Open settings again"),
        by_hand: tr(lang, "Log by hand"),
        found_title: tr(lang, "These look like games"),
        found_body: tr(lang, "Ticked games are counted. Change this in Settings, under Recording."),
        none_title: tr(lang, "No games on this phone yet"),
        none_body: tr(lang, "Games you play later show up in Library, under Found on this phone. You can also add one by hand in Settings, under Recording."),
        none_status: tr(lang, "Usage access is on"),
        stores_title: tr(lang, "Connect your stores"),
        stores_body: tr(lang, "Optional. Each store signs in through your browser or a code. You can add more later in Settings."),
        stores_label: tr(lang, "Stores"),
        consoles_label: tr(lang, "Consoles"),
        optional_label: tr(lang, "Optional"),
        experimental_note: tr(lang, "Experimental: unofficial, it may stop working when the service changes."),
        finish: tr(lang, "Finish"),
        continue_label: tr(lang, "Continue"),
        skip: tr(lang, "Skip for now"),
        back: tr(lang, "Back"),
    }
}

/// One paired device, as the sync roster knows it.
#[derive(Debug, Clone, PartialEq)]
pub struct PeerIn {
    pub name: String,
    pub kind: DeviceKind,
    /// "Linux", "Windows": the platform line under a PC's name.
    pub os: String,
    /// Seconds since this device last heard from it; `None` when it never has.
    pub last_seen_secs: Option<i64>,
}

/// The device first run talks about: one heard from before one never heard from, then a PC or Steam Deck before another
/// phone (it holds the store sign-ins), then the one heard from most recently.
pub fn pick_peer(peers: &[PeerIn]) -> Option<&PeerIn> {
    peers.iter().min_by_key(|p| (p.last_seen_secs.is_none(), p.kind == DeviceKind::Phone, p.last_seen_secs.unwrap_or(0)))
}

/// What the caller knows about the pairing, for the Sync step, the stores step's "Synced from" group and the profile.
#[derive(Debug, Clone, PartialEq)]
pub struct PairedIn {
    pub peer: PeerIn,
    pub this_name: String,
    pub this_os: String,
    /// A sync pass is running and the other device still has changes for this one.
    pub syncing: bool,
    /// The display name came over from this device (its name), not typed here.
    pub name_from: Option<String>,
    pub avatar_from: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunPairedPhase"))]
#[serde(rename_all = "snake_case")]
pub enum PairedPhase {
    /// Paired, nothing has come over yet.
    Paired,
    /// Games are arriving.
    Syncing,
    /// The other device has nothing more for this one.
    Done,
}

/// Paired and waiting until the first games land, or until the other device was heard from at all (games already here are not
/// its games); syncing while a pass still brings changes; done once it stops, or once a pass ran and the other device simply
/// had no games.
pub fn paired_phase(syncing: bool, games: u32, heard: bool) -> PairedPhase {
    match (syncing, games) {
        (true, 0) => PairedPhase::Paired,
        (true, _) => PairedPhase::Syncing,
        (false, _) if !heard => PairedPhase::Paired,
        (false, _) => PairedPhase::Done,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunPairedStore"))]
pub struct PairedStore {
    pub id: String,
    pub name: String,
    pub games: u32,
    /// "Steam 812", in the meter's legend.
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunPaired"))]
pub struct PairedView {
    pub device_name: String,
    pub this_device: DeviceCard,
    pub other_device: DeviceCard,
    pub phase: PairedPhase,
    pub title: String,
    pub body: Option<String>,
    /// "Syncing with Mira's PC", "Synced with Mira's PC just now"; `None` while games are arriving.
    pub status: Option<String>,
    pub games: u32,
    pub games_text: String,
    /// "games found" while they arrive, "games" once done.
    pub games_label: String,
    pub hours_text: String,
    pub hours_label: String,
    /// The stores the library came from, largest first.
    pub stores: Vec<PairedStore>,
    pub stores_title: String,
    pub stores_body: String,
    pub synced_label: String,
    pub missing_label: String,
    /// Under a store not connected on either device: connect it there.
    pub connect_there: String,
    pub console_also: String,
    pub sign_in_here: String,
    pub profile_title: String,
    pub profile_sub: String,
    /// "Synced from Mira's PC" beside the name, when the name came over by sync.
    pub name_from: Option<String>,
    /// The same for the picture.
    pub avatar_from: Option<String>,
}

pub fn paired_view(lang: Lang, p: &PairedIn, input: &FirstRunInput, sources: &SourcesIn) -> PairedView {
    let device = &p.peer.name;
    let games = input.cards.len() as u32;
    let heard = p.peer.last_seen_secs.is_some();
    let phase = paired_phase(p.syncing, games, heard);
    let hours: f64 = input.cards.iter().map(|c| c.hours()).sum();
    let mut stores: Vec<PairedStore> = sources
        .sources
        .iter()
        .filter(|s| s.library_games > 0)
        .map(|s| {
            let name = super::sources::short_name(&s.id);
            PairedStore { id: s.id.clone(), name: name.into(), games: s.library_games, label: format!("{name} {}", thousands(lang, i64::from(s.library_games))) }
        })
        .collect();
    stores.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| a.id.cmp(&b.id)));
    let (title, body, status) = match phase {
        PairedPhase::Paired => (tr_with(lang, "Paired with {}", &[device]), Some(tr(lang, "Your library is on its way. Go on with setup while it syncs.")), Some(tr_with(lang, "Syncing with {}", &[device]))),
        PairedPhase::Syncing => (tr_with(lang, "Syncing with {}", &[device]), Some(tr(lang, "Covers and play come in after the games. You can go on, it keeps syncing.")), None),
        PairedPhase::Done => {
            let recent = p.peer.last_seen_secs.is_some_and(|s| s < JUST_NOW_SECS);
            let title = if games == 0 { tr_with(lang, "Paired with {}", &[device]) } else { tr(lang, "Your library is here") };
            (title, None, Some(if recent { tr_with(lang, "Synced with {} just now", &[device]) } else { tr_with(lang, "Synced with {}", &[device]) }))
        }
    };
    let from = |d: &Option<String>| d.as_ref().map(|d| tr_with(lang, "Synced from {}", &[d]));
    PairedView {
        device_name: device.clone(),
        this_device: DeviceCard { name: p.this_name.clone(), platform: DeviceKind::Phone.platform(&p.this_os), icon: DeviceKind::Phone.icon().into(), tag: Some(tr(lang, "this device")) },
        other_device: DeviceCard { name: device.clone(), platform: p.peer.kind.platform(&p.peer.os), icon: p.peer.kind.icon().into(), tag: None },
        phase,
        title,
        body,
        status,
        games,
        games_text: thousands(lang, i64::from(games)),
        games_label: if phase == PairedPhase::Done { tr_plural(lang, i64::from(games), "game", "games") } else { tr_plural(lang, i64::from(games), "game found", "games found") },
        hours_text: thousands(lang, hours.round() as i64),
        hours_label: tr(lang, "hours played"),
        stores,
        stores_title: tr(lang, "Your stores"),
        stores_body: tr_with(lang, "{} reads these, so there is nothing to sign in to here.", &[device]),
        synced_label: tr_with(lang, "Synced from {}", &[device]),
        missing_label: tr(lang, "Not connected yet"),
        connect_there: tr_with(lang, "Connect it on {}", &[device]),
        console_also: tr_with(lang, "Sign in here too and the phone reads it while {} is off.", &[device]),
        sign_in_here: tr(lang, "Sign in here"),
        profile_title: tr(lang, "Your profile"),
        profile_sub: tr_with(lang, "Your display name and picture came over from {}. Change them here or later in Settings.", &[device]),
        name_from: from(&p.name_from),
        avatar_from: from(&p.avatar_from),
    }
}

/// The line under a store that came over by sync: its games, or for a console, where it is connected.
pub fn synced_line(lang: Lang, id: &str, games: u32, device: &str) -> String {
    if CONSOLE_IDS.contains(&id) {
        tr_with(lang, "Connected on {}", &[device])
    } else {
        plural(lang, games, "{} game", "{} games")
    }
}

#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::super::{build, SourceIn};
    use super::*;

    fn pc(last_seen: Option<i64>) -> PeerIn {
        PeerIn { name: "Mira's PC".into(), kind: DeviceKind::Pc, os: "Linux".into(), last_seen_secs: last_seen }
    }

    fn paired(syncing: bool, last_seen: Option<i64>) -> PairedIn {
        PairedIn { peer: pc(last_seen), this_name: "Mira's phone".into(), this_os: "Android".into(), syncing, name_from: Some("Mira's PC".into()), avatar_from: None }
    }

    fn with_library(paired_in: Option<PairedIn>) -> SourcesIn {
        let s = |id: &str, connected: bool, library_games: u32| SourceIn { id: id.into(), connected, games: if connected { library_games } else { 0 }, library_games, ..SourceIn::default() };
        SourcesIn { sources: vec![s("steam", false, 812), s("epic", false, 179), s("gog", false, 296), s("itch", false, 0), s("xbox", true, 0), s("playstation", false, 64), s("nintendo", false, 0)], paired: paired_in, ..SourcesIn::default() }
    }

    #[test]
    fn every_phone_runs_the_same_four_steps_with_four_dots() {
        assert_eq!(steps_phone(), [Step::Sync, Step::PhoneGames, Step::Stores, Step::Profile]);
        assert_eq!(phone_dots(Step::Sync), [Dot::Current, Dot::ToCome, Dot::ToCome, Dot::ToCome]);
        assert_eq!(phone_dots(Step::Stores), [Dot::Done, Dot::Done, Dot::Current, Dot::ToCome]);
        assert_eq!(phone_dots(Step::Profile), [Dot::Done, Dot::Done, Dot::Done, Dot::Current]);
        let labels: Vec<String> = steps_phone().into_iter().map(|s| phone_step_label(Lang::English, s)).collect();
        assert_eq!(labels, ["Step 1 of 4", "Step 2 of 4", "Step 3 of 4", "Step 4 of 4"]);
        let v = build(Lang::English, &input(vec![], vec![]), &SourcesIn::default());
        assert_eq!(v.phone_steps, steps_phone());
        assert!(v.paired.is_none());
    }

    #[test]
    fn the_phone_steps_take_the_next_ordinals_and_older_saved_steps_move_forward() {
        assert_eq!((Step::Sync.ordinal(), Step::PhoneGames.ordinal()), (9, 10));
        assert_eq!((Step::from_ordinal(9), Step::from_ordinal(10), Step::from_ordinal(11)), (Some(Step::Sync), Some(Step::PhoneGames), Some(Step::SteamLibrary)));
        assert!(Step::Sync.rank() < Step::Evenings.rank() && Step::PhoneGames.rank() < Step::Evenings.rank(), "entering them writes no default hours");
        let to = |s: Step| s.phone_resume();
        assert_eq!(to(Step::Hello), Step::Sync);
        assert_eq!(to(Step::Profile), Step::Profile, "never back to Stores: the four-step run saves Profile under the same ordinal");
        assert_eq!((to(Step::Stores), to(Step::Sources)), (Step::Stores, Step::Stores));
        for later in [Step::Evenings, Step::Lighting, Step::Reveal, Step::FirstThree, Step::StartsTonight] {
            assert_eq!(to(later), Step::Profile, "{later:?}");
        }
        for s in steps_phone() {
            assert_eq!(to(s), s, "{s:?}");
        }
        let table = phone_resume();
        assert_eq!(table.len(), Step::BY_ORDINAL.len());
        assert!(table.iter().enumerate().all(|(n, r)| r.from.ordinal() as usize == n));
    }

    #[test]
    fn a_pc_or_deck_is_named_before_another_phone() {
        let phone = PeerIn { name: "Sam's phone".into(), kind: DeviceKind::Phone, os: "Android".into(), last_seen_secs: Some(1) };
        let deck = PeerIn { name: "Deck".into(), kind: DeviceKind::Deck, os: "SteamOS".into(), last_seen_secs: Some(90) };
        let never = PeerIn { last_seen_secs: None, ..pc(None) };
        assert_eq!(pick_peer(&[phone.clone(), never.clone(), deck.clone()]).map(|p| p.name.as_str()), Some("Deck"));
        assert_eq!(pick_peer(std::slice::from_ref(&phone)).map(|p| p.name.as_str()), Some("Sam's phone"), "phone to phone still pairs");
        assert_eq!(pick_peer(&[never.clone(), phone.clone()]).map(|p| p.name.as_str()), Some("Sam's phone"), "a PC paired a moment ago waits behind a phone that already synced");
        assert_eq!(pick_peer(&[]), None);
    }

    #[test]
    fn the_paired_block_follows_the_sync_from_paired_to_done() {
        assert_eq!(paired_phase(true, 0, true), PairedPhase::Paired);
        assert_eq!(paired_phase(false, 0, false), PairedPhase::Paired);
        assert_eq!(paired_phase(false, 1287, false), PairedPhase::Paired, "games already here did not come from a device never heard from");
        assert_eq!(paired_phase(true, 412, true), PairedPhase::Syncing);
        assert_eq!(paired_phase(false, 1287, true), PairedPhase::Done);
        assert_eq!(paired_phase(false, 0, true), PairedPhase::Done, "the other device had no games");

        let empty = build(Lang::English, &input(vec![], vec![]), &with_library(Some(paired(true, Some(2)))));
        let p = empty.paired.unwrap();
        assert_eq!((p.phase, p.title.as_str(), p.status.as_deref()), (PairedPhase::Paired, "Paired with Mira's PC", Some("Syncing with Mira's PC")));
        assert_eq!((p.this_device.tag.as_deref(), p.other_device.icon.as_str(), p.other_device.platform.as_str()), (Some("this device"), "desktop", "Linux"));

        let arriving = build(Lang::English, &input(lib(412), vec![]), &with_library(Some(paired(true, Some(2))))).paired.unwrap();
        assert_eq!((arriving.phase, arriving.title.as_str(), arriving.games_text.as_str(), arriving.games_label.as_str(), arriving.status), (PairedPhase::Syncing, "Syncing with Mira's PC", "412", "games found", None));

        let done = build(Lang::English, &input(lib(1287), vec![]), &with_library(Some(paired(false, Some(20))))).paired.unwrap();
        assert_eq!((done.title.as_str(), done.games_text.as_str(), done.games_label.as_str(), done.hours_text.as_str()), ("Your library is here", "1,287", "games", "1,287"));
        assert_eq!(done.status.as_deref(), Some("Synced with Mira's PC just now"));
        assert_eq!(done.stores.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(), ["Steam 812", "GOG 296", "Epic 179", "PlayStation 64"]);
        assert_eq!((done.name_from.as_deref(), done.avatar_from.as_deref()), (Some("Synced from Mira's PC"), None));
        assert_eq!(done.stores_body, "Mira's PC reads these, so there is nothing to sign in to here.");
        let nothing = build(Lang::English, &input(vec![], vec![]), &with_library(Some(paired(false, Some(20))))).paired.unwrap();
        assert_eq!((nothing.phase, nothing.title.as_str(), nothing.games_text.as_str()), (PairedPhase::Done, "Paired with Mira's PC", "0"), "no library to claim");
        let later = build(Lang::English, &input(lib(3), vec![]), &with_library(Some(paired(false, Some(4000))))).paired.unwrap();
        assert_eq!(later.status.as_deref(), Some("Synced with Mira's PC"));
        assert_eq!(later.console_also, "Sign in here too and the phone reads it while Mira's PC is off.");
        let one = build(Lang::English, &input(lib(1), vec![]), &with_library(Some(paired(false, Some(20))))).paired.unwrap();
        assert_eq!(one.games_label, "game");
    }

    #[test]
    fn the_games_figure_takes_the_plural_form_its_count_needs() {
        let label = |n: usize| build(Lang::Russian, &input(lib(n), vec![]), &with_library(Some(paired(false, Some(20))))).paired.unwrap().games_label;
        assert_eq!((label(1).as_str(), label(3).as_str(), label(21).as_str(), label(1287).as_str()), ("игра", "игры", "игра", "игр"));
    }

    #[test]
    fn a_deck_peer_is_named_where_the_pc_used_to_be() {
        let deck = PairedIn { peer: PeerIn { name: "Steam Deck".into(), kind: DeviceKind::Deck, os: "SteamOS".into(), last_seen_secs: Some(9) }, ..paired(false, Some(9)) };
        let p = build(Lang::English, &input(lib(2), vec![]), &with_library(Some(deck))).paired.unwrap();
        assert_eq!(p.console_also, "Sign in here too and the phone reads it while Steam Deck is off.");
        assert_eq!(p.other_device.icon, DeviceKind::Deck.icon());
    }

    #[test]
    fn stores_that_came_over_by_sync_say_where_they_are_connected() {
        let v = build(Lang::English, &input(vec![], vec![]), &with_library(Some(paired(false, Some(5)))));
        let tile = |id: &str| v.stores.tiles.iter().chain(&v.sources.tiles).find(|t| t.id == id).unwrap().clone();
        assert_eq!((tile("steam").synced_from.as_deref(), tile("steam").synced_line.as_deref()), (Some("Mira's PC"), Some("812 games")));
        assert_eq!(tile("playstation").synced_line.as_deref(), Some("Connected on Mira's PC"));
        assert_eq!(tile("itch").synced_from, None, "nothing came over for itch.io");
        assert_eq!(tile("xbox").synced_from, None, "connected on this phone itself");
        let alone = build(Lang::English, &input(vec![], vec![]), &with_library(None));
        assert!(alone.stores.tiles.iter().chain(&alone.sources.tiles).all(|t| t.synced_from.is_none()));
    }

    #[test]
    fn the_sync_note_is_cut_around_the_place_to_open() {
        let c = phone_copy(Lang::English);
        assert_eq!(c.sync_note, ["On the other device, open ", "Settings → Devices → Pair a device", "."]);
        assert_eq!(c.ask_steps.len(), 3);
    }
}
