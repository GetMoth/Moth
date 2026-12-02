//! Settings > Devices: one summary of how this profile's devices are keeping up, then the devices.
//! The full sync status screen is its own page; this section only opens it.

use serde::Serialize;

use super::{head, SectionHead};
use crate::connector_state::relative_age;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::sync_compat::Compat;

/// One other device as the caller knows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeerIn {
    pub name: String,
    /// `desktop`, `device-mobile` or `game-controller`.
    pub icon: String,
    pub last_sync_secs: Option<i64>,
    /// How far this peer's clock runs ahead of the others, when sync held its plays back for it.
    pub clock_ahead_secs: Option<i64>,
    /// `desktop`, `android` or `deck`; picks the "How to fix" note.
    pub platform: String,
    /// Whether one of the two has to update to keep syncing (`moth_core::sync_compat::judge`).
    pub compat: Compat,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DevicesIn {
    pub this_name: String,
    /// Seconds since this device last finished a pass with any other; none when it never has.
    pub last_sync_secs: Option<i64>,
    pub peers: Vec<PeerIn>,
    /// Questions sync left for the person (sessions that may be the same play, held clocks).
    pub decisions: u32,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DeviceEntry {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub sub: String,
    /// "This device" on the row for this computer, empty on the others.
    pub label: String,
    pub inert: bool,
    /// Shown under the device whose clock is ahead.
    pub clock_hint: Option<ClockHint>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ClockHint {
    pub text: String,
    pub fix_label: String,
    /// The steps for that device's platform.
    pub fix: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DevicesStatus {
    pub title: String,
    pub sub: String,
    pub open_label: String,
    /// Every other device is in step: the only case the status shows a check.
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DevicesSection {
    pub head: SectionHead,
    pub status: DevicesStatus,
    pub rows: Vec<DeviceEntry>,
    /// "2 need your decision"; none when nothing waits.
    pub decisions: Option<String>,
    pub pair_label: String,
    /// Heading of the panel with the one row that opens the Sync screen.
    pub sync_title: String,
}

fn synced_line(lang: Lang, secs: Option<i64>) -> String {
    secs.map_or_else(|| tr(lang, "Not synced yet"), |s| tr_with(lang, "Last synced {}", &[&relative_age(lang, s)]))
}

fn peer_sub(lang: Lang, p: &PeerIn) -> String {
    match p.compat {
        Compat::UpdateThis => tr(lang, "Saves in a newer format. Update Moth here."),
        Compat::UpdatePeer => tr(lang, "Needs an update to keep syncing"),
        Compat::InStep => synced_line(lang, p.last_sync_secs),
    }
}

fn clock_hint(lang: Lang, p: &PeerIn) -> Option<ClockHint> {
    let ahead = p.clock_ahead_secs.filter(|s| *s >= 120)?;
    let fix = match p.platform.as_str() {
        "android" => "Settings > System > Date and time: turn on Set time automatically.",
        "deck" => "Settings > System > Date and time: turn on Automatic time.",
        _ => "Turn on automatic time in your system's date and time settings.",
    };
    Some(ClockHint { text: tr_with(lang, "This clock is about {} ahead.", &[&duration_words(lang, ahead)]), fix_label: tr(lang, "How to fix"), fix: tr(lang, fix) })
}

fn duration_words(lang: Lang, secs: i64) -> String {
    match secs / 60 {
        m if m < 60 => tr_with(lang, "{} min", &[&m.to_string()]),
        m => tr_with(lang, "{} h", &[&(m / 60).to_string()]),
    }
}

fn decisions_line(lang: Lang, n: u32) -> Option<String> {
    match n {
        0 => None,
        n => Some(tr_plural(lang, i64::from(n), "{} needs your decision", "{} need your decision")),
    }
}

pub(super) fn devices(lang: Lang, i: &DevicesIn) -> DevicesSection {
    let this = if i.this_name.trim().is_empty() { tr(lang, "This device") } else { i.this_name.trim().to_string() };
    let update_here = i.peers.iter().any(|p| p.compat == Compat::UpdateThis);
    let update_there = i.peers.iter().any(|p| p.compat == Compat::UpdatePeer);
    let stale = update_here || update_there;
    let skewed = i.peers.iter().any(|p| clock_hint(lang, p).is_some());
    let (title, sub) = match () {
        _ if i.peers.is_empty() => (tr(lang, "No other devices yet"), tr(lang, "Pair a device to add up play across devices.")),
        _ if update_here => (tr(lang, "This device needs an update"), tr(lang, "Update Moth here to keep syncing with your other devices.")),
        _ if update_there => (tr(lang, "A device needs a newer Moth"), tr(lang, "Update Moth on that device to keep syncing with it.")),
        _ if skewed => (tr(lang, "A device's clock is off"), tr(lang, "Moth holds back new changes until the clocks match.")),
        _ => (tr(lang, "All your devices are up to date"), synced_line(lang, i.last_sync_secs)),
    };
    let mut rows = vec![DeviceEntry { id: "this".into(), name: this, icon: "desktop".into(), sub: tr(lang, "Records games as they launch"), label: tr(lang, "This device"), inert: false, clock_hint: None }];
    rows.extend(i.peers.iter().enumerate().map(|(n, p)| DeviceEntry { id: format!("peer{n}"), name: p.name.clone(), icon: p.icon.clone(), sub: peer_sub(lang, p), label: String::new(), inert: false, clock_hint: clock_hint(lang, p) }));
    DevicesSection {
        head: head(lang, "devices", "Devices", "Moth adds up each game across your devices."),
        status: DevicesStatus { title, sub, open_label: tr(lang, "Open sync status"), ok: !i.peers.is_empty() && !stale && !skewed },
        rows,
        decisions: decisions_line(lang, i.decisions),
        pair_label: tr(lang, "Pair a device"),
        sync_title: tr(lang, "Sync"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_gap_turns_the_summary_into_an_update_note_that_says_which_side_updates() {
        let peer = |compat| PeerIn { name: "Phone".into(), icon: "device-mobile".into(), last_sync_secs: Some(60), compat, ..Default::default() };
        let ok = devices(Lang::English, &DevicesIn { peers: vec![peer(Compat::InStep)], ..Default::default() });
        assert_eq!(ok.status.title, "All your devices are up to date");
        assert!(ok.status.ok, "only the in-step case shows a check");
        let here = devices(Lang::English, &DevicesIn { peers: vec![peer(Compat::UpdateThis)], ..Default::default() });
        assert_eq!((here.status.title.as_str(), here.status.ok), ("This device needs an update", false));
        assert_eq!(here.rows[1].sub, "Saves in a newer format. Update Moth here.");
        let there = devices(Lang::English, &DevicesIn { peers: vec![peer(Compat::UpdatePeer)], ..Default::default() });
        assert_eq!((there.status.title.as_str(), there.status.ok), ("A device needs a newer Moth", false));
        assert_eq!(there.rows[1].sub, "Needs an update to keep syncing");
        let both = devices(Lang::English, &DevicesIn { peers: vec![peer(Compat::UpdatePeer), peer(Compat::UpdateThis)], ..Default::default() });
        assert_eq!(both.status.title, "This device needs an update", "the update this device can make comes first");
    }

    #[test]
    fn a_lone_device_invites_pairing_and_a_pair_reads_the_last_pass() {
        let alone = devices(Lang::English, &DevicesIn { this_name: "Mira's PC".into(), ..Default::default() });
        assert_eq!((alone.status.title.as_str(), alone.rows.len(), alone.decisions), ("No other devices yet", 1, None));
        assert!(!alone.status.ok);
        assert_eq!(alone.rows[0].label, "This device");
        let two = devices(Lang::English, &DevicesIn {
            this_name: "Mira's PC".into(),
            last_sync_secs: Some(120),
            peers: vec![PeerIn { name: "Mira's phone".into(), icon: "device-mobile".into(), last_sync_secs: Some(300), ..Default::default() }],
            decisions: 2,
        });
        assert_eq!((two.status.title.as_str(), two.status.sub.as_str()), ("All your devices are up to date", "Last synced 2 min ago"));
        assert_eq!((two.decisions.as_deref(), two.rows[1].sub.as_str(), two.pair_label.as_str()), (Some("2 need your decision"), "Last synced 5 min ago", "Pair a device"));
    }

    #[test]
    fn only_a_clock_that_is_minutes_ahead_gets_a_hint_with_its_platform_note() {
        let peer = |ahead, platform: &str| PeerIn { name: "Phone".into(), icon: "device-mobile".into(), last_sync_secs: Some(1), clock_ahead_secs: ahead, platform: platform.into(), compat: Compat::InStep };
        assert!(clock_hint(Lang::English, &peer(Some(30), "android")).is_none());
        assert!(clock_hint(Lang::English, &peer(None, "android")).is_none());
        let h = clock_hint(Lang::English, &peer(Some(600), "android")).unwrap();
        assert!(h.text.contains("10 min ahead") && h.fix.contains("Set time automatically"), "{h:?}");
        assert!(clock_hint(Lang::English, &peer(Some(7_300), "deck")).unwrap().text.contains("2 h ahead"));
        assert!(clock_hint(Lang::English, &peer(Some(600), "desktop")).unwrap().fix.contains("system's date"));
    }

    #[test]
    fn one_question_reads_in_the_singular_and_a_never_synced_pair_says_so() {
        assert_eq!(decisions_line(Lang::English, 1).as_deref(), Some("1 needs your decision"));
        assert_eq!(synced_line(Lang::English, None), "Not synced yet");
    }
}
