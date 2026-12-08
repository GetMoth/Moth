//! The sync status screen (v22 04): what each paired device is doing, the one line on top, the ways devices
//! find each other, and the copy for all of it. Plain data in, plain data out; the caller reads the event log,
//! the transports and the clock, and passes ages as seconds.

use serde::Serialize;

use crate::connector_state::relative_age;
use crate::i18n::{helpers::plural, tr, tr_with, Lang};
use crate::game_card::Tone;

/// A device unseen this long while we hold changes for it is waiting.
pub const WAITING_AFTER_SECS: i64 = 24 * 3600;
/// A device this many changes behind, or unseen this long while we hold changes for it, is far behind.
pub const FAR_CHANGES: u32 = 1000;
pub const FAR_AFTER_SECS: i64 = 3 * 24 * 3600;
const CLOCK_NOTE_FROM_SECS: i64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum SyncState {
    Ok,
    Syncing,
    Waiting,
    FarBehind,
    Paused,
    FolderMissing,
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PeerState {
    Ok,
    Syncing,
    Behind,
    Waiting,
    Far,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Via {
    Network,
    Folder,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Desktop,
    Android,
    Deck,
}

impl Kind {
    pub fn parse(s: &str) -> Kind {
        match s {
            "android" => Kind::Android,
            "deck" => Kind::Deck,
            _ => Kind::Desktop,
        }
    }

    /// The name the "How to fix" notes key on.
    pub fn platform(self) -> &'static str {
        match self {
            Kind::Desktop => "desktop",
            Kind::Android => "android",
            Kind::Deck => "deck",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Kind::Desktop => "desktop",
            Kind::Android => "device-mobile",
            Kind::Deck => "game-controller",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PeerFacts {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// "Linux", "Windows", "Android", "SteamOS".
    pub os: String,
    pub last_seen_secs: Option<i64>,
    /// Changes we hold that this device has not been seen to have.
    pub behind_by: u32,
    pub via: Via,
    pub clock_ahead_secs: Option<i64>,
    pub syncing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FolderState {
    #[default]
    Ok,
    Missing,
    ReadOnly,
}

#[derive(Debug, Clone, Default)]
pub struct FolderIn {
    /// False where a shared folder does not exist (Android).
    pub available: bool,
    pub path: Option<String>,
    pub state: FolderState,
    /// A folder another sync tool already shares, offered when none is chosen.
    pub suggestion: Option<String>,
    pub last_wrote: Option<(String, i64)>,
}

#[derive(Debug, Clone, Default)]
pub struct NetworkIn {
    pub on: bool,
    pub found: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct StatusIn {
    pub this_name: String,
    pub this_kind: Kind,
    pub this_os: String,
    pub paused: bool,
    pub peers: Vec<PeerFacts>,
    /// `(done, total)` of a pass in flight, when the caller counts them.
    pub progress: Option<(u32, u32)>,
    pub pass_running: bool,
    pub folder: FolderIn,
    pub network: NetworkIn,
    pub decisions: u32,
    pub last_sync_secs: Option<i64>,
    /// The last 8 hex characters of the sync key's fingerprint.
    pub key_tail: Option<String>,
    /// The last sync's problems, already worded (`sync_failure::problems_view`).
    pub last_problems: Option<crate::sync_failure::SyncProblems>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncChip {
    pub label: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncFact {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ForgetDialog {
    pub label: String,
    pub title: String,
    pub text: String,
    pub confirm: String,
    pub cancel: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncDevice {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub this_device: bool,
    pub sub: String,
    pub state: PeerState,
    pub chip: SyncChip,
    /// The map line to this device: `ok`, `syncing`, `behind`, `far`, `paused`; none for this device.
    pub link: Option<String>,
    pub note: Option<String>,
    pub facts: Vec<SyncFact>,
    pub forget: Option<ForgetDialog>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PassProgress {
    pub done: u32,
    pub total: u32,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncNotice {
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct NetworkWay {
    pub title: String,
    pub sub: String,
    pub on: bool,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FolderWay {
    pub title: String,
    pub on: bool,
    pub path: String,
    pub change_label: String,
    pub status: String,
    pub notice: Option<SyncNotice>,
    pub suggestion: Option<FolderSuggestion>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FolderSuggestion {
    pub label: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncWays {
    pub heading: String,
    pub sub: String,
    pub network: NetworkWay,
    pub folder: Option<FolderWay>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncAdvanced {
    pub label: String,
    pub code_line: String,
    pub copy_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SyncStatusView {
    pub status: SyncState,
    pub back_label: String,
    pub title: String,
    pub sub: String,
    pub progress: Option<PassProgress>,
    pub sync_now_label: String,
    pub sync_now_enabled: bool,
    pub pair_label: String,
    pub devices_heading: String,
    pub devices_sub: String,
    pub devices: Vec<SyncDevice>,
    pub decisions: u32,
    pub ways: SyncWays,
    pub advanced: Option<SyncAdvanced>,
    pub offline: Option<String>,
    /// The last sync's problems until a later sync of the same way is clean; `None` when the last sync went through.
    pub last_problems: Option<crate::sync_failure::SyncProblems>,
}

/// One device's state. Far behind comes first, then waiting, then a plain count of what it still lacks.
pub fn peer_state(p: &PeerFacts, paused: bool) -> PeerState {
    let unseen = p.last_seen_secs.unwrap_or(i64::MAX);
    if paused {
        PeerState::Paused
    } else if p.behind_by >= FAR_CHANGES || (p.behind_by > 0 && unseen >= FAR_AFTER_SECS) {
        PeerState::Far
    } else if p.behind_by > 0 && unseen >= WAITING_AFTER_SECS {
        PeerState::Waiting
    } else if p.syncing {
        PeerState::Syncing
    } else if p.behind_by > 0 {
        PeerState::Behind
    } else {
        PeerState::Ok
    }
}

fn not_seen_for(lang: Lang, secs: i64) -> String {
    tr_with(lang, "Not seen for {}", &[&plural(lang, (secs / 86_400) as u32, "{} day", "{} days")])
}

fn chip(lang: Lang, state: PeerState, p: &PeerFacts) -> SyncChip {
    let (label, tone) = match state {
        PeerState::Ok => (tr(lang, "In sync"), Tone::Good),
        PeerState::Syncing => (tr(lang, "Syncing"), Tone::Plain),
        PeerState::Behind => (tr_with(lang, "Behind by {}", &[&plural(lang, p.behind_by, "{} change", "{} changes")]), Tone::Plain),
        PeerState::Waiting => (tr(lang, "Waiting"), Tone::Plain),
        PeerState::Far => (far_label(lang, p.last_seen_secs), Tone::Late),
        PeerState::Paused => (tr(lang, "Paused"), Tone::Plain),
    };
    SyncChip { label, tone }
}

fn far_label(lang: Lang, secs: Option<i64>) -> String {
    match secs {
        None => tr(lang, "Not seen yet"),
        Some(s) if s >= 86_400 => not_seen_for(lang, s),
        Some(s) => tr_with(lang, "Seen {}", &[&relative_age(lang, s)]),
    }
}

fn link_kind(state: PeerState) -> &'static str {
    match state {
        PeerState::Ok => "ok",
        PeerState::Syncing => "syncing",
        PeerState::Behind | PeerState::Waiting => "behind",
        PeerState::Far => "far",
        PeerState::Paused => "paused",
    }
}

fn hours_words(lang: Lang, secs: i64) -> String {
    match secs / 60 {
        m if m < 60 => plural(lang, m as u32, "{} minute", "{} minutes"),
        m => plural(lang, (m / 60) as u32, "{} hour", "{} hours"),
    }
}

fn clock_note(lang: Lang, p: &PeerFacts) -> Option<String> {
    let ahead = p.clock_ahead_secs.filter(|s| *s >= CLOCK_NOTE_FROM_SECS)?;
    Some(tr_with(lang, "{}'s clock is {} ahead. Its newest changes are held back until this device's clock reaches them.", &[&p.name, &hours_words(lang, ahead)]))
}

fn via_label(lang: Lang, via: Via, folder: &FolderIn) -> String {
    match via {
        Via::Network => tr(lang, "Same network"),
        Via::Folder => folder.path.as_ref().map_or_else(|| tr(lang, "Shared folder"), |p| tr_with(lang, "Shared folder · {}", &[p])),
        Via::Unknown => tr(lang, "Not yet"),
    }
}

fn via_short(lang: Lang, via: Via) -> String {
    tr(lang, match via {
        Via::Network => "Same network",
        Via::Folder => "Shared folder",
        Via::Unknown => "Not reached yet",
    })
}

fn forget_dialog(lang: Lang, name: &str) -> ForgetDialog {
    ForgetDialog {
        label: tr(lang, "Forget this device"),
        title: tr_with(lang, "Forget {}?", &[name]),
        text: tr(lang, "Stops syncing with it. Nothing is deleted."),
        confirm: tr(lang, "Forget"),
        cancel: tr(lang, "Cancel"),
    }
}

fn device_row(lang: Lang, p: &PeerFacts, paused: bool, folder: &FolderIn) -> SyncDevice {
    let state = peer_state(p, paused);
    let seen = p.last_seen_secs.map_or_else(|| tr(lang, "never"), |s| relative_age(lang, s));
    let sub = if paused { tr_with(lang, "{} · held while sync is paused", &[&p.os]) } else { tr_with(lang, "{} · {} · last seen {}", &[&p.os, &via_short(lang, p.via), &seen]) };
    SyncDevice {
        id: p.id.clone(),
        name: p.name.clone(),
        icon: p.kind.icon().into(),
        this_device: false,
        sub,
        state,
        chip: chip(lang, state, p),
        link: Some(link_kind(state).into()),
        note: clock_note(lang, p),
        facts: vec![
            SyncFact { label: tr(lang, "Platform"), value: p.os.clone() },
            SyncFact { label: tr(lang, "Last seen"), value: p.last_seen_secs.map_or_else(|| tr(lang, "Not seen yet"), |s| relative_age(lang, s)) },
            SyncFact { label: tr(lang, "Reached through"), value: via_label(lang, p.via, folder) },
            SyncFact { label: tr(lang, "State"), value: chip(lang, state, p).label },
        ],
        forget: Some(forget_dialog(lang, &p.name)),
    }
}

fn this_row(lang: Lang, i: &StatusIn) -> SyncDevice {
    let state = if i.paused { PeerState::Paused } else { PeerState::Ok };
    let label = tr(lang, if i.paused { "Paused" } else { "This device" });
    SyncDevice {
        id: "this".into(),
        name: i.this_name.clone(),
        icon: i.this_kind.icon().into(),
        this_device: true,
        sub: tr_with(lang, "{} · this device", &[&i.this_os]),
        state,
        chip: SyncChip { label: label.clone(), tone: Tone::Plain },
        link: None,
        note: None,
        facts: vec![SyncFact { label: tr(lang, "Platform"), value: i.this_os.clone() }, SyncFact { label: tr(lang, "State"), value: label }],
        forget: None,
    }
}

fn top_line(lang: Lang, i: &StatusIn, states: &[(PeerState, &PeerFacts)]) -> (SyncState, String, String) {
    let find = |want: PeerState| states.iter().find(|(s, _)| *s == want).map(|(_, p)| p.name.clone());
    if i.paused {
        return (SyncState::Paused, tr(lang, "Sync paused"), tr(lang, "Reading and editing still work"));
    }
    if i.peers.is_empty() {
        return (SyncState::Empty, tr(lang, "Only on this device"), tr(lang, "Nothing to sync yet"));
    }
    if i.pass_running {
        let sub = i.progress.map_or_else(|| tr(lang, "Receiving changes"), |(d, t)| tr_with(lang, "{} of {} changes", &[&d.to_string(), &t.to_string()]));
        return (SyncState::Syncing, tr(lang, "Syncing"), sub);
    }
    if let Some(name) = find(PeerState::Waiting) {
        return (SyncState::Waiting, tr_with(lang, "Waiting for {}", &[&name]), tr(lang, "It has changes the others don't have yet"));
    }
    if let Some(name) = find(PeerState::Far) {
        return (SyncState::FarBehind, tr_with(lang, "{} is far behind", &[&name]), tr(lang, "It syncs the next time it's on"));
    }
    if i.folder.path.is_some() && i.folder.state == FolderState::Missing {
        let sub = tr(lang, if i.network.on { "Same network still works" } else { "Choose the folder again" });
        return (SyncState::FolderMissing, tr(lang, "The sync folder is missing"), sub);
    }
    if states.iter().any(|(s, _)| matches!(s, PeerState::Syncing | PeerState::Behind)) {
        return (SyncState::Syncing, tr(lang, "Syncing"), tr(lang, "Receiving changes"));
    }
    let sub = i.last_sync_secs.map_or_else(|| tr(lang, "Not synced yet"), |s| tr_with(lang, "Last synced {}", &[&relative_age(lang, s)]));
    (SyncState::Ok, tr(lang, "All your devices are up to date"), sub)
}

fn ways(lang: Lang, i: &StatusIn) -> SyncWays {
    let f = &i.folder;
    let network_status = if !i.network.on {
        tr(lang, "Off")
    } else {
        i.network.found.as_ref().map_or_else(|| tr(lang, "Nothing found right now"), |n| tr_with(lang, "Working · found {}", &[n]))
    };
    let folder = f.available.then(|| {
        let on = f.path.is_some();
        let status = match (&f.path, f.state, &f.last_wrote) {
            (None, ..) => tr(lang, "Off"),
            (Some(_), FolderState::Missing, _) => tr(lang, "Not found"),
            (Some(_), FolderState::ReadOnly, _) => tr(lang, "Read-only"),
            (Some(_), FolderState::Ok, Some((who, secs))) => tr_with(lang, "Working · {} last wrote {}", &[who, &relative_age(lang, *secs)]),
            (Some(_), FolderState::Ok, None) => tr(lang, "Working"),
        };
        let notice = match f.state {
            FolderState::Missing if on => Some(SyncNotice { title: tr(lang, "Sync folder not found"), text: tr(lang, "The folder was moved or the drive isn't connected. Reconnect it or choose the folder again.") }),
            FolderState::ReadOnly if on => Some(SyncNotice { title: tr(lang, "Can't write to the sync folder"), text: tr(lang, "Moth can't save to this folder. Allow Moth to write there, or choose another.") }),
            _ => None,
        };
        let suggestion = if on { None } else { f.suggestion.as_ref().map(|p| FolderSuggestion { label: tr_with(lang, "Use {}", &[p]), path: p.clone() }) };
        FolderWay { title: tr(lang, "Shared folder"), on, path: f.path.clone().unwrap_or_else(|| tr(lang, "None chosen")), change_label: tr(lang, if on { "Change" } else { "Choose folder" }), status, notice, suggestion }
    });
    SyncWays {
        heading: tr(lang, "How devices find each other"),
        sub: tr(lang, "Directly or through a shared folder. No server."),
        network: NetworkWay { title: tr(lang, "Same network"), sub: tr(lang, "Finds Moth on other devices on this Wi-Fi."), on: i.network.on, status: network_status },
        folder,
    }
}

fn offline_line(lang: Lang, names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(tr_with(lang, "{} is offline.", &[one])),
        [init @ .., last] => Some(tr_with(lang, "{} are offline.", &[&tr_with(lang, "{} and {}", &[&init.join(", "), last])])),
    }
}

pub fn status(lang: Lang, i: &StatusIn) -> SyncStatusView {
    let states: Vec<(PeerState, &PeerFacts)> = i.peers.iter().map(|p| (peer_state(p, i.paused), p)).collect();
    let (status, title, sub) = top_line(lang, i, &states);
    let mut devices = vec![this_row(lang, i)];
    devices.extend(i.peers.iter().map(|p| device_row(lang, p, i.paused, &i.folder)));
    SyncStatusView {
        status,
        back_label: tr(lang, "Settings · Devices"),
        title,
        sub,
        progress: (status == SyncState::Syncing).then_some(i.progress).flatten().map(|(done, total)| PassProgress { done, total }),
        sync_now_label: tr(lang, "Sync now"),
        sync_now_enabled: !i.paused && !i.peers.is_empty(),
        pair_label: tr(lang, "Pair a device"),
        devices_heading: tr(lang, "Devices"),
        devices_sub: tr(lang, "Paired devices share library, play and lists."),
        devices,
        decisions: i.decisions,
        ways: ways(lang, i),
        advanced: i.key_tail.as_ref().map(|t| SyncAdvanced { label: tr(lang, "Advanced"), code_line: tr_with(lang, "Sync code on this device ends with {}", &[t]), copy_label: tr(lang, "Copy sync code") }),
        offline: offline_line(lang, &i.peers.iter().filter(|p| p.last_seen_secs.is_none_or(|s| s >= WAITING_AFTER_SECS)).map(|p| p.name.clone()).collect::<Vec<_>>()),
        last_problems: i.last_problems.clone(),
    }
}

/// The last 8 hex characters of a key fingerprint.
pub fn key_tail(fingerprint: &str) -> String {
    let hex: String = fingerprint.chars().filter(char::is_ascii_hexdigit).collect();
    hex[hex.len().saturating_sub(8)..].to_string()
}

/// A default name for a device: the profile name and the kind of device, with a number on the second and
/// later of the same name. The Steam Deck is just "Steam Deck".
pub fn default_names(profile: &str, kinds: &[Kind]) -> Vec<String> {
    let owner = profile.trim();
    let mut seen: Vec<String> = vec![];
    kinds
        .iter()
        .map(|k| {
            let base = match (k, owner.is_empty()) {
                (Kind::Deck, _) => "Steam Deck".to_string(),
                (Kind::Desktop, true) => "My PC".to_string(),
                (Kind::Android, true) => "My phone".to_string(),
                (Kind::Desktop, false) => format!("{owner}'s PC"),
                (Kind::Android, false) => format!("{owner}'s phone"),
            };
            let n = seen.iter().filter(|s| **s == base).count();
            seen.push(base.clone());
            if n == 0 { base } else { format!("{base} {}", n + 1) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3600;
    const D: i64 = 86_400;

    fn peer(name: &str, seen: i64, behind: u32) -> PeerFacts {
        PeerFacts { id: name.to_lowercase(), name: name.into(), os: "Android".into(), last_seen_secs: Some(seen), behind_by: behind, via: Via::Network, ..Default::default() }
    }

    fn input(peers: Vec<PeerFacts>) -> StatusIn {
        StatusIn { this_name: "Mira's PC".into(), this_os: "Linux".into(), peers, folder: FolderIn { available: true, ..Default::default() }, network: NetworkIn { on: true, found: None }, last_sync_secs: Some(120), ..Default::default() }
    }

    #[test]
    fn a_device_is_waiting_after_a_day_while_changes_are_held_for_it() {
        assert_eq!(peer_state(&peer("P", 23 * H, 5), false), PeerState::Behind);
        assert_eq!(peer_state(&peer("P", 24 * H, 5), false), PeerState::Waiting);
        assert_eq!(peer_state(&peer("P", 30 * D, 0), false), PeerState::Ok);
    }

    #[test]
    fn far_behind_is_a_thousand_changes_or_three_days_with_changes_held() {
        assert_eq!(peer_state(&peer("P", H, 999), false), PeerState::Behind);
        assert_eq!(peer_state(&peer("P", H, 1000), false), PeerState::Far);
        assert_eq!(peer_state(&peer("P", 3 * D - 1, 2), false), PeerState::Waiting);
        assert_eq!(peer_state(&peer("P", 3 * D, 2), false), PeerState::Far);
    }

    #[test]
    fn a_running_pass_marks_a_current_device_as_syncing_and_pause_wins_over_everything() {
        let mut p = peer("P", 60, 3);
        p.syncing = true;
        assert_eq!(peer_state(&p, false), PeerState::Syncing);
        assert_eq!(peer_state(&p, true), PeerState::Paused);
    }

    #[test]
    fn the_top_line_follows_the_frames() {
        let v = status(Lang::English, &input(vec![peer("Mira's phone", 60, 0)]));
        assert_eq!((v.status, v.title.as_str(), v.sub.as_str()), (SyncState::Ok, "All your devices are up to date", "Last synced 2 min ago"));
        let mut syncing = input(vec![peer("Mira's phone", 60, 12)]);
        syncing.pass_running = true;
        syncing.progress = Some((12, 340));
        let v = status(Lang::English, &syncing);
        assert_eq!((v.status, v.sub.as_str(), v.progress.as_ref().map(|p| p.total)), (SyncState::Syncing, "12 of 340 changes", Some(340)));
        let v = status(Lang::English, &input(vec![peer("Mira's phone", 30 * H, 4)]));
        assert_eq!((v.status, v.title.as_str(), v.sub.as_str()), (SyncState::Waiting, "Waiting for Mira's phone", "It has changes the others don't have yet"));
        let v = status(Lang::English, &input(vec![peer("Steam Deck", 3 * D, 40)]));
        assert_eq!((v.status, v.title.as_str(), v.sub.as_str()), (SyncState::FarBehind, "Steam Deck is far behind", "It syncs the next time it's on"));
        assert_eq!(v.devices[1].chip.label, "Not seen for 3 days");
        let mut paused = input(vec![peer("Mira's phone", 60, 0)]);
        paused.paused = true;
        let v = status(Lang::English, &paused);
        assert_eq!((v.status, v.title.as_str(), v.sync_now_enabled, v.devices[1].chip.label.as_str()), (SyncState::Paused, "Sync paused", false, "Paused"));
        let v = status(Lang::English, &input(vec![]));
        assert_eq!((v.status, v.title.as_str(), v.sub.as_str(), v.sync_now_enabled), (SyncState::Empty, "Only on this device", "Nothing to sync yet", false));
    }

    #[test]
    fn a_missing_folder_is_said_once_and_the_network_still_works() {
        let mut i = input(vec![peer("Mira's phone", 60, 0)]);
        i.folder.path = Some("~/Dropbox/Moth".into());
        i.folder.state = FolderState::Missing;
        let v = status(Lang::English, &i);
        assert_eq!((v.status, v.title.as_str(), v.sub.as_str()), (SyncState::FolderMissing, "The sync folder is missing", "Same network still works"));
        assert_eq!(v.ways.folder.as_ref().unwrap().notice.as_ref().unwrap().title, "Sync folder not found");
    }

    #[test]
    fn the_folder_row_offers_a_detected_folder_only_while_none_is_chosen() {
        let mut i = input(vec![]);
        i.folder.suggestion = Some("~/Dropbox".into());
        let f = status(Lang::English, &i).ways.folder.unwrap();
        assert_eq!((f.path.as_str(), f.change_label.as_str(), f.status.as_str()), ("None chosen", "Choose folder", "Off"));
        assert_eq!(f.suggestion.unwrap().label, "Use ~/Dropbox");
        i.folder.path = Some("~/Dropbox/Moth".into());
        i.folder.last_wrote = Some(("Steam Deck".into(), H));
        let f = status(Lang::English, &i).ways.folder.unwrap();
        assert_eq!((f.status.as_str(), f.change_label.as_str(), f.suggestion.is_none()), ("Working · Steam Deck last wrote 1 h ago", "Change", true));
        i.folder.state = FolderState::ReadOnly;
        assert_eq!(status(Lang::English, &i).ways.folder.unwrap().notice.unwrap().title, "Can't write to the sync folder");
        i.folder.available = false;
        assert!(status(Lang::English, &i).ways.folder.is_none());
    }

    #[test]
    fn the_network_row_names_what_it_found() {
        let mut i = input(vec![]);
        assert_eq!(status(Lang::English, &i).ways.network.status, "Nothing found right now");
        i.network.found = Some("Mira's phone".into());
        assert_eq!(status(Lang::English, &i).ways.network.status, "Working · found Mira's phone");
        i.network.on = false;
        assert_eq!(status(Lang::English, &i).ways.network.status, "Off");
    }

    #[test]
    fn a_clock_ahead_gets_a_note_and_forget_names_the_device() {
        let mut p = peer("Mira's phone", 60, 0);
        p.clock_ahead_secs = Some(3 * H);
        let v = status(Lang::English, &input(vec![p]));
        assert_eq!(v.devices[1].note.as_deref(), Some("Mira's phone's clock is 3 hours ahead. Its newest changes are held back until this device's clock reaches them."));
        let f = v.devices[1].forget.as_ref().unwrap();
        assert_eq!((f.title.as_str(), f.text.as_str()), ("Forget Mira's phone?", "Stops syncing with it. Nothing is deleted."));
        assert!(v.devices[0].forget.is_none() && v.devices[0].this_device);
    }

    #[test]
    fn the_sync_code_shows_only_its_last_eight_hex_characters() {
        assert_eq!(key_tail("aabbccdd-00112233"), "00112233");
        assert_eq!(key_tail("abc"), "abc");
        let mut i = input(vec![]);
        i.key_tail = Some("00112233".into());
        let advanced = status(Lang::English, &i).advanced.unwrap();
        assert_eq!(advanced.code_line, "Sync code on this device ends with 00112233");
        assert_eq!(advanced.label, "Advanced");
    }

    fn frames() -> Vec<(&'static str, StatusIn)> {
        let phone = |seen: i64, behind: u32| PeerFacts { id: "db".into(), kind: Kind::Android, ..peer("Mira's phone", seen, behind) };
        let deck = PeerFacts { id: "dc".into(), kind: Kind::Deck, os: "SteamOS".into(), ..peer("Steam Deck", 300, 0) };
        let base = |peers: Vec<PeerFacts>| {
            let mut i = input(peers);
            i.folder.path = Some("~/Dropbox/Moth".into());
            i.folder.last_wrote = Some(("Steam Deck".into(), H));
            i.network.found = Some("Mira's phone".into());
            i.key_tail = Some("00112233".into());
            i.decisions = 1;
            i
        };
        let mut syncing = base(vec![PeerFacts { syncing: true, ..phone(5, 12) }, deck.clone()]);
        syncing.pass_running = true;
        syncing.progress = Some((12, 340));
        let mut paused = base(vec![phone(60, 0)]);
        paused.paused = true;
        let mut missing = base(vec![phone(60, 0)]);
        missing.folder.state = FolderState::Missing;
        let mut readonly = base(vec![phone(60, 0)]);
        readonly.folder.state = FolderState::ReadOnly;
        let mut empty = input(vec![]);
        empty.folder.suggestion = Some("~/Dropbox".into());
        let mut off = base(vec![phone(60, 0), deck.clone()]);
        off.network.on = false;
        vec![
            ("ok", base(vec![phone(120, 0), deck.clone()])),
            ("syncing", syncing),
            ("waiting", base(vec![PeerFacts { clock_ahead_secs: Some(3 * H), ..phone(30 * H, 4) }])),
            ("far", base(vec![phone(5 * D, 40)])),
            ("paused", paused),
            ("folder-missing", missing),
            ("folder-readonly", readonly),
            ("empty", empty),
            ("offline", base(vec![phone(2 * D, 0)])),
            ("network-off", off),
        ]
    }

    #[test]
    fn write_sync_status_fixtures() {
        let app = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures");
        let put = |dir: std::path::PathBuf, name: String, v: &SyncStatusView| {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string_pretty(v).unwrap() + "\n").unwrap();
        };
        for (name, i) in frames() {
            put(app.join("sync-status"), name.to_string(), &status(Lang::English, &i));
            for code in crate::fixture_library::scene_langs() {
                put(app.join("i18n").join(code), format!("sync-status-{name}"), &status(Lang::from_code(code).unwrap(), &i));
            }
        }
    }

    #[test]
    fn the_offline_line_names_devices_not_ids() {
        let view = status(Lang::English, &input(vec![peer("Pixel", 30 * D, 0), peer("Deck", H, 0)]));
        assert_eq!(view.offline.as_deref(), Some("Pixel is offline."));
        let view = status(Lang::English, &input(vec![peer("Pixel", 30 * D, 0), peer("Deck", 2 * D, 0), peer("PC", 3 * D, 0)]));
        assert_eq!(view.offline.as_deref(), Some("Pixel, Deck and PC are offline."));
    }

    #[test]
    fn names_are_the_profile_and_the_device_type_and_duplicates_get_a_number() {
        assert_eq!(default_names("Mira", &[Kind::Desktop, Kind::Android, Kind::Deck, Kind::Desktop, Kind::Android, Kind::Android]), ["Mira's PC", "Mira's phone", "Steam Deck", "Mira's PC 2", "Mira's phone 2", "Mira's phone 3"]);
        assert_eq!(default_names("  ", &[Kind::Desktop]), ["My PC"]);
    }
}
