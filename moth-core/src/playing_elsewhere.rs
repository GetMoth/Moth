//! The phone's line while another of the person's devices (the PC, the Deck) records a game. Plain data in,
//! plain data out; the LAN hello that carries the game and the Android glue live in `src-tauri`
//! (`peer_live.rs`, `playing_elsewhere.rs`, `android_background.rs`, `PlayingLine.kt`).
//!
//! The only source is the `live` line a paired device puts in its LAN hello (`events::lan::PeerLive`): it is
//! never stored or synced through Drive or a folder, so only a phone that reaches the device on the local
//! network learns of it. A line heard more than `LIVE_FRESH_SECS` ago no longer counts, so a device that went
//! quiet drops its notification at the next look. Each playing device gets its own notification; the
//! phone's own recording never does (it has its own line), nor does a game this phone is recording itself.
//! See src-tauri/README.md "Games on your other devices".

use serde::Serialize;

use crate::events::lan::{live_is_fresh, PeerLive};
use crate::i18n::{i18n_key, tr, tr_with, Lang};
use crate::phone_glance::{Note, NotePlan};

/// The on/off switch in Settings → Notifications (on out of the box).
pub const SWITCH_KEY: &str = "notify_other_devices";
pub const SWITCH_LABEL: &str = i18n_key("Games on your other devices");
pub const SWITCH_SUB: &str = i18n_key("Shows a notification on this phone while another of your devices records a game.");
/// The lines' notification channel, low importance (no sound, no pop-up), apart from the phone's own line.
pub const CHANNEL_ID: &str = "playing_elsewhere";
/// The first of the `SLOTS` notification ids these lines use; the phone's own lines are 7101-7103.
pub const FIRST_ID: i32 = 7110;
/// How many devices can have a line at once; every slot not in use is cleared at each look.
pub const SLOTS: usize = 16;
/// While a line shows, the phone looks again after this long, so it goes soon after play stops.
pub const RECHECK_MS: i64 = 2 * 60_000;
/// Android removes a line nobody refreshed for this long, so a stale one goes even when no look can run (Doze).
pub const TIMEOUT_MS: i64 = 20 * 60_000;
/// A look asks the paired devices again over the LAN when nothing was heard from any of them for this long.
/// The open app hears them every minute, so a look while it runs never dials.
pub const ASK_AFTER_SECS: i64 = 90;

/// One paired device's latest hello that named a game.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard<'a> {
    /// The device's id, as its hello gave it.
    pub device: &'a str,
    /// Its name in the paired-devices list; `None` when this phone does not know it.
    pub name: Option<&'a str>,
    pub live: &'a PeerLive,
    /// Seconds since that hello arrived.
    pub age_secs: i64,
}

pub struct ElsewhereIn<'a> {
    pub lang: Lang,
    /// The switch.
    pub on: bool,
    /// This phone's own device id: a hello under it is this install's own (a copied data folder), never a line.
    pub own_device: &'a str,
    /// The game this phone is recording itself, which keeps its own line.
    pub own_appid: Option<&'a str>,
    pub heard: &'a [Heard<'a>],
    pub now_ms: i64,
}

/// What the phone does with these lines at one look.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct ElsewherePlan {
    /// One line per playing device, each with its own id.
    pub show: Vec<Note>,
    /// Every other id of the range, to remove (removing one that is not shown does nothing).
    pub gone: Vec<i32>,
    pub channel_id: String,
    pub channel_name: String,
    pub channel_description: String,
    /// Look again after this long; `None` leaves it to the periodic job. Folded into the plan's own `recheck_ms`.
    #[serde(skip)]
    pub recheck_ms: Option<i64>,
}

/// The id a device's line uses this look: its hash picks a slot, and a slot already taken by a device that
/// sorts before it moves it on to the next free one. The same playing devices get the same ids at every look.
fn slots(devices: &[&str]) -> Vec<i32> {
    let mut taken = [false; SLOTS];
    devices
        .iter()
        .map(|d| {
            let mut slot = fnv1a(d) as usize % SLOTS;
            while taken[slot] {
                slot = (slot + 1) % SLOTS;
            }
            taken[slot] = true;
            FIRST_ID + slot as i32
        })
        .collect()
}

fn fnv1a(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

/// When this stretch of play began, for the line's running clock: the hello's start (pauses already taken
/// out by the sender), or when the hello arrived if the start does not read.
fn since_ms(h: &Heard, now_ms: i64) -> i64 {
    let start = chrono::DateTime::parse_from_rfc3339(&h.live.start).map(|d| d.timestamp_millis()).unwrap_or(now_ms - h.age_secs.max(0) * 1000);
    start.min(now_ms)
}

/// The lines for what the paired devices last said. The switch off, nothing fresh, or only this phone's own
/// game: every line goes.
pub fn plan(inp: &ElsewhereIn) -> ElsewherePlan {
    let lang = inp.lang;
    let mut playing: Vec<&Heard> = if inp.on {
        inp.heard
            .iter()
            .filter(|h| live_is_fresh(h.age_secs) && h.device != inp.own_device && Some(h.live.appid.as_str()) != inp.own_appid && !h.live.appid.is_empty())
            .collect()
    } else {
        Vec::new()
    };
    playing.sort_by(|a, b| a.device.cmp(b.device));
    playing.dedup_by(|a, b| a.device == b.device);
    playing.truncate(SLOTS);
    let ids = slots(&playing.iter().map(|h| h.device).collect::<Vec<_>>());
    let show: Vec<Note> = playing
        .iter()
        .zip(&ids)
        .map(|(h, id)| {
            let game = if h.live.name.trim().is_empty() { h.live.appid.clone() } else { h.live.name.clone() };
            let device = h.name.filter(|n| !n.trim().is_empty()).map_or_else(|| tr(lang, "another device"), str::to_string);
            Note { id: *id, title: tr_with(lang, "Playing {} on {}", &[&game, &device]), text: String::new(), since_ms: since_ms(h, inp.now_ms), timeout_ms: Some(TIMEOUT_MS) }
        })
        .collect();
    let gone = (0..SLOTS as i32).map(|s| FIRST_ID + s).filter(|id| !ids.contains(id)).collect();
    ElsewherePlan {
        recheck_ms: (!show.is_empty()).then_some(RECHECK_MS),
        show,
        gone,
        channel_id: CHANNEL_ID.to_string(),
        channel_name: tr(lang, SWITCH_LABEL),
        channel_description: tr(lang, SWITCH_SUB),
    }
}

/// Whether a look should ask the paired devices over the LAN before deciding: the switch on, a device to
/// ask, and nothing heard from any of them in `ASK_AFTER_SECS` (`None`: nothing since this process began).
pub fn should_ask(on: bool, peers: usize, last_heard_age_secs: Option<i64>) -> bool {
    on && peers > 0 && last_heard_age_secs.is_none_or(|age| !(0..=ASK_AFTER_SECS).contains(&age))
}

/// Whether the phone's periodic job should keep running for these lines: the switch on and a device saved to dial.
pub fn job_wanted(on: bool, peers: usize) -> bool {
    on && peers > 0
}

/// The phone's own line with these lines added: one plan for Kotlin, which looks again at the sooner of the two.
pub fn with_elsewhere(mut phone: NotePlan, other: ElsewherePlan) -> NotePlan {
    phone.recheck_ms = match (phone.recheck_ms, other.recheck_ms) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    phone.elsewhere = Some(other);
    phone
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_762_549_200_000; // 2025-11-07T21:00:00Z

    fn live(appid: &str, name: &str) -> PeerLive {
        PeerLive { appid: appid.into(), name: name.into(), start: "2025-11-07T20:30:00+00:00".into() }
    }

    fn input<'a>(heard: &'a [Heard<'a>]) -> ElsewhereIn<'a> {
        ElsewhereIn { lang: Lang::English, on: true, own_device: "phone", own_appid: None, heard, now_ms: NOW }
    }

    #[test]
    fn a_game_on_the_pc_gets_a_line_named_by_game_and_device_with_its_clock() {
        let hades = live("1145360", "Hades");
        let heard = [Heard { device: "pc", name: Some("Mira's PC"), live: &hades, age_secs: 30 }];
        let p = plan(&input(&heard));
        assert_eq!(p.show.len(), 1);
        let line = &p.show[0];
        assert_eq!(line.title, "Playing Hades on Mira's PC");
        assert_eq!((line.text.as_str(), line.since_ms, line.timeout_ms), ("", NOW - 30 * 60_000, Some(TIMEOUT_MS)));
        assert!((FIRST_ID..FIRST_ID + SLOTS as i32).contains(&line.id));
        assert_eq!(p.gone.len(), SLOTS - 1);
        assert!(!p.gone.contains(&line.id));
        assert_eq!((p.channel_id.as_str(), p.channel_name.as_str(), p.recheck_ms), (CHANNEL_ID, SWITCH_LABEL, Some(RECHECK_MS)));
    }

    #[test]
    fn each_playing_device_gets_its_own_line_and_keeps_its_id() {
        let (a, b) = (live("1", "Hades"), live("2", "Celeste"));
        let both = [Heard { device: "pc", name: Some("PC"), live: &a, age_secs: 10 }, Heard { device: "deck", name: Some("Deck"), live: &b, age_secs: 20 }];
        let p = plan(&input(&both));
        let titles: Vec<&str> = p.show.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["Playing Celeste on Deck", "Playing Hades on PC"]);
        assert_ne!(p.show[0].id, p.show[1].id);
        assert_eq!(p.gone.len(), SLOTS - 2);
        let pc_only = plan(&input(&both[..1]));
        assert_eq!(pc_only.show[0].id, p.show[1].id, "the PC's line keeps its id when the Deck stops");
        assert!(pc_only.gone.contains(&p.show[0].id), "and the Deck's goes");
    }

    #[test]
    fn a_stale_hello_the_switch_off_or_the_phone_s_own_game_shows_nothing_and_clears_every_line() {
        let hades = live("1145360", "Hades");
        let stale = [Heard { device: "pc", name: Some("PC"), live: &hades, age_secs: crate::events::lan::LIVE_FRESH_SECS + 1 }];
        let ahead = [Heard { device: "pc", name: Some("PC"), live: &hades, age_secs: -5 }];
        let own = [Heard { device: "phone", name: None, live: &hades, age_secs: 5 }];
        for heard in [&stale[..], &ahead[..], &own[..], &[]] {
            let p = plan(&input(heard));
            assert!(p.show.is_empty());
            assert_eq!((p.gone.len(), p.recheck_ms), (SLOTS, None));
        }
        let fresh = [Heard { device: "pc", name: Some("PC"), live: &hades, age_secs: 5 }];
        assert!(plan(&ElsewhereIn { on: false, ..input(&fresh) }).show.is_empty());
        assert!(plan(&ElsewhereIn { own_appid: Some("1145360"), ..input(&fresh) }).show.is_empty(), "the phone records that game itself");
        assert_eq!(plan(&ElsewhereIn { own_appid: Some("2"), ..input(&fresh) }).show.len(), 1);
    }

    #[test]
    fn an_unknown_device_and_a_nameless_game_still_read() {
        let blank = PeerLive { appid: "1145360".into(), name: " ".into(), start: "not a date".into() };
        let heard = [Heard { device: "pc", name: None, live: &blank, age_secs: 40 }];
        let p = plan(&input(&heard));
        assert_eq!(p.show[0].title, "Playing 1145360 on another device");
        assert_eq!(p.show[0].since_ms, NOW - 40_000, "an unreadable start counts from the hello");
    }

    #[test]
    fn the_words_follow_the_language() {
        let hades = live("1", "Hades");
        let heard = [Heard { device: "pc", name: Some("PC"), live: &hades, age_secs: 1 }];
        let p = plan(&ElsewhereIn { lang: Lang::German, ..input(&heard) });
        assert!(p.show[0].title.contains("Hades") && p.show[0].title.contains("PC"));
        assert_eq!(p.channel_name, tr(Lang::German, SWITCH_LABEL));
    }

    #[test]
    fn colliding_devices_still_get_different_ids_and_seventeen_devices_get_sixteen_lines() {
        let names: Vec<String> = (0..40).map(|i| format!("device-{i}")).collect();
        let ids = slots(&names.iter().take(SLOTS).map(String::as_str).collect::<Vec<_>>());
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), SLOTS);
        let game = live("1", "Hades");
        let heard: Vec<Heard> = names.iter().take(SLOTS + 1).map(|d| Heard { device: d, name: None, live: &game, age_secs: 1 }).collect();
        let p = plan(&input(&heard));
        assert_eq!((p.show.len(), p.gone.len()), (SLOTS, 0));
    }

    #[test]
    fn the_lan_is_asked_only_when_nothing_was_heard_lately() {
        assert!(should_ask(true, 1, None));
        assert!(should_ask(true, 1, Some(ASK_AFTER_SECS + 1)));
        assert!(should_ask(true, 1, Some(-1)), "a clock set back");
        assert!(!should_ask(true, 1, Some(ASK_AFTER_SECS)));
        assert!(!should_ask(true, 0, None));
        assert!(!should_ask(false, 1, None));
        assert!(job_wanted(true, 2) && !job_wanted(true, 0) && !job_wanted(false, 2));
    }

    #[test]
    fn the_merged_plan_looks_again_at_the_sooner_time_and_serialises_for_kotlin() {
        let hades = live("1", "Hades");
        let heard = [Heard { device: "pc", name: Some("PC"), live: &hades, age_secs: 1 }];
        let quiet = crate::phone_glance::note(None, &[], NOW);
        assert_eq!(quiet.recheck_ms, None);
        let merged = with_elsewhere(quiet.clone(), plan(&input(&heard)));
        assert_eq!(merged.recheck_ms, Some(RECHECK_MS));
        let nothing = with_elsewhere(quiet, plan(&input(&[])));
        assert_eq!(nothing.recheck_ms, None);
        let json: serde_json::Value = serde_json::to_value(&merged).unwrap();
        assert!(json["show"].is_null());
        assert_eq!(json["elsewhere"]["show"][0]["title"], "Playing Hades on PC");
        assert_eq!(json["elsewhere"]["show"][0]["timeout_ms"], TIMEOUT_MS);
        assert_eq!(json["elsewhere"]["channel_id"], CHANNEL_ID);
        assert_eq!(json["elsewhere"]["gone"].as_array().unwrap().len(), SLOTS - 1);
        assert!(json["elsewhere"].get("recheck_ms").is_none());
        let alone: serde_json::Value = serde_json::to_value(crate::phone_glance::note(None, &[], NOW)).unwrap();
        assert!(alone.get("elsewhere").is_none(), "the phone's own plan reads as before");
    }
}
