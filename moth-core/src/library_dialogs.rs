//! What the Swap, Log a session and Add a game dialogs show (v20 §8.12).

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

use crate::stores::store_of;
use crate::devices::{device_icon, store_default_device};
use crate::i18n::helpers::ago_text;
use crate::i18n::{tr, tr_with, Lang};
use crate::stats::WeekStart;
use crate::week_picks::{earlier_weeks, WeekPick};

const SWAP_LIMIT: usize = 6;
const DAYS_BACK: i64 = 14;
const DEFAULT_MINUTES: u32 = 60;
const MIN_SESSION_MINUTES: f64 = 5.0;
const ADD_HIT_LIMIT: usize = 3;
const PRESETS: [u32; 4] = [30, 60, 120, 180];
const STEP_MINUTES: u32 = 15;
const RECENT_LIMIT: usize = 8;
const DEVICES: [&str; 6] = ["PC", "Steam Deck", "Phone", "Switch", "Xbox Series X", "PS5"];

pub struct SwapGame {
    pub appid: String,
    pub name: String,
    pub store: String,
    pub days_quiet: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SwapCurrent {
    pub appid: String,
    pub name: String,
    /// "Recording now" or "Paused"
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SwapCandidate {
    pub appid: String,
    pub name: String,
    /// "Steam · 3 days ago"
    pub meta: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SwapView {
    pub title: String,
    pub body: String,
    pub current: Option<SwapCurrent>,
    pub candidates: Vec<SwapCandidate>,
}

/// The games played most recently, other than the live one.
pub fn swap_view(lang: Lang, current: Option<(&str, &str, bool)>, games: &[SwapGame]) -> SwapView {
    let mut pool: Vec<&SwapGame> = games.iter().filter(|g| g.days_quiet.is_some() && current.is_none_or(|c| c.0 != g.appid)).collect();
    pool.sort_by(|a, b| a.days_quiet.cmp(&b.days_quiet).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    SwapView {
        title: tr(lang, "What are you playing?"),
        body: tr(lang, "Moth keeps the timer running and moves this session to the game you pick."),
        current: current.map(|(appid, name, paused)| SwapCurrent { appid: appid.to_string(), name: name.to_string(), label: tr(lang, if paused { "Paused" } else { "Recording now" }) }),
        candidates: pool
            .into_iter()
            .take(SWAP_LIMIT)
            .map(|g| SwapCandidate { appid: g.appid.clone(), name: g.name.clone(), meta: tr_with(lang, "{} · {}", &[&g.store, &ago_text(lang, g.days_quiet)]) })
            .collect(),
    }
}

pub struct LogGame {
    pub appid: String,
    pub name: String,
}

pub struct LogInput {
    pub today: NaiveDate,
    pub week_start: WeekStart,
    pub hour: u32,
    pub minute: u32,
    pub games: Vec<LogGame>,
    /// The live game, else the last one played.
    pub default_appid: Option<String>,
    /// Stores that can have reported the session, besides logging by hand.
    pub stores: Vec<String>,
    /// Games by how recently they were played, newest first.
    pub recent: Vec<String>,
    /// The latest session on record, for "Same as last time".
    pub last_log: Option<LastLogIn>,
    /// The devices each game has been played on, most used first.
    pub played_devices: HashMap<String, Vec<String>>,
}

pub struct LastLogIn {
    pub appid: String,
    pub device: Option<String>,
    pub minutes: u32,
    pub day: NaiveDate,
    /// "20:14"
    pub from: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GameChoice {
    pub appid: String,
    pub name: String,
    /// The device this game is usually played on.
    pub default_device: String,
    /// Devices this game has been played on, most used first; the usual device alone when none is recorded.
    pub devices: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LastLogView {
    pub appid: String,
    pub name: String,
    pub device: String,
    pub day: String,
    pub from: String,
    pub minutes: u32,
    /// "1h 30m"
    pub length_label: String,
    /// "Yesterday, 20:14"
    pub when_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WhenChip {
    /// `now`, `earlier`, `yesterday` or `pick`.
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DayChoice {
    pub date: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LengthPreset {
    pub minutes: u32,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DeviceChoice {
    pub value: String,
    pub icon: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct KindChoice {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LogSessionView {
    pub title: String,
    pub save_label: String,
    pub games: Vec<GameChoice>,
    pub default_appid: Option<String>,
    pub days: Vec<DayChoice>,
    /// The weeks "Earlier…" lists, newest first.
    pub earlier_weeks: Vec<WeekPick>,
    pub default_day: String,
    /// "20:14", an hour before now.
    pub default_from: String,
    pub default_minutes: u32,
    pub min_minutes: u32,
    pub presets: Vec<LengthPreset>,
    pub stores: Vec<String>,
    pub default_store: String,
    pub devices: Vec<DeviceChoice>,
    pub kinds: Vec<KindChoice>,
    /// Games for the cover strip, most recently played first (at most 8).
    pub recent: Vec<String>,
    /// "Same as last time": the latest session's game, device, length and moment; `None` with no sessions yet.
    pub last_log: Option<LastLogView>,
    /// Minutes the length stepper moves by.
    pub step_minutes: u32,
    pub whens: Vec<WhenChip>,
}

fn length_label(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

fn preset_label(lang: Lang, minutes: u32) -> String {
    crate::format::fhm_l(lang, f64::from(minutes) / 60.0)
}

fn day_choices(lang: Lang, today: NaiveDate) -> Vec<DayChoice> {
    (0..DAYS_BACK)
        .map(|i| {
            let d = today - Duration::days(i);
            let label = match i {
                0 => tr(lang, "Today"),
                1 => tr(lang, "Yesterday"),
                _ => crate::i18n::day_label_dow(lang, d, chrono::Datelike::year(&today)),
            };
            DayChoice { date: d.to_string(), label }
        })
        .collect()
}

pub fn log_session_view(lang: Lang, inp: &LogInput) -> LogSessionView {
    let mut games: Vec<GameChoice> = inp
        .games
        .iter()
        .map(|g| {
            let default_device = store_default_device(store_of(&g.appid)).to_string();
            let devices = inp.played_devices.get(&g.appid).filter(|d| !d.is_empty()).cloned().unwrap_or_else(|| vec![default_device.clone()]);
            GameChoice { appid: g.appid.clone(), name: g.name.clone(), default_device, devices }
        })
        .collect();
    games.sort_by_key(|g| g.name.to_lowercase());
    let last_log = inp.last_log.as_ref().and_then(|l| {
        let name = games.iter().find(|g| g.appid == l.appid)?.name.clone();
        let minutes = l.minutes.max(MIN_SESSION_MINUTES as u32);
        let day = match (inp.today - l.day).num_days() {
            0 => tr(lang, "Today"),
            1 => tr(lang, "Yesterday"),
            _ => crate::i18n::day_label(lang, l.day, inp.today.year()),
        };
        let device = l.device.clone().unwrap_or_else(|| store_default_device(store_of(&l.appid)).to_string());
        Some(LastLogView { appid: l.appid.clone(), name, device, day: l.day.to_string(), from: l.from.clone(), minutes, length_label: length_label(minutes), when_label: tr_with(lang, "{}, {}", &[&day, &l.from]) })
    });
    let recent: Vec<String> = inp.recent.iter().filter(|a| games.iter().any(|g| &g.appid == *a)).take(RECENT_LIMIT).cloned().collect();
    let now_min = inp.hour * 60 + inp.minute;
    let from_min = (now_min + 24 * 60 - 60) % (24 * 60);
    let default_day = if now_min < 60 { inp.today - Duration::days(1) } else { inp.today };
    let mut stores = vec!["Manual".to_string()];
    stores.extend(inp.stores.iter().filter(|s| s.as_str() != "Manual").cloned());
    LogSessionView {
        title: tr(lang, "Log a session"),
        save_label: tr(lang, "Log it"),
        default_appid: inp.default_appid.clone().filter(|a| games.iter().any(|g| &g.appid == a)).or_else(|| games.first().map(|g| g.appid.clone())),
        games,
        days: day_choices(lang, inp.today),
        earlier_weeks: earlier_weeks(lang, inp.today, inp.week_start),
        default_day: default_day.to_string(),
        default_from: format!("{:02}:{:02}", from_min / 60, from_min % 60),
        default_minutes: DEFAULT_MINUTES,
        min_minutes: MIN_SESSION_MINUTES as u32,
        presets: PRESETS.iter().map(|&m| LengthPreset { minutes: m, label: preset_label(lang, m) }).collect(),
        default_store: "Manual".to_string(),
        stores,
        devices: DEVICES.iter().map(|d| DeviceChoice { value: d.to_string(), icon: device_icon(d).to_string() }).collect(),
        kinds: vec![
            KindChoice { key: "manual".to_string(), label: tr(lang, "Played, logged by hand") },
            KindChoice { key: "untracked".to_string(), label: tr(lang, "Play Moth missed") },
        ],
        recent,
        last_log,
        step_minutes: STEP_MINUTES,
        whens: [("now", "Now"), ("earlier", "Earlier today"), ("yesterday", "Yesterday"), ("pick", "Pick a day")]
            .iter()
            .filter(|(k, _)| *k != "earlier" || now_min >= 60)
            .map(|(k, l)| WhenChip { key: k.to_string(), label: tr(lang, l) })
            .collect(),
    }
}

pub struct AddCandidate {
    pub appid: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AddHit {
    pub appid: String,
    pub name: String,
    /// "Hades II · from your wishlist"
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AddGameView {
    pub title: String,
    pub body: String,
    pub placeholder: String,
    pub query: String,
    pub hits: Vec<AddHit>,
    /// Adding the typed name by hand; `None` when nothing is typed or the game is already there.
    pub manual_name: Option<String>,
    pub add_label: String,
    pub wishlist_label: String,
    pub blocked: Option<String>,
    /// The optional place the game lives, chosen with a native dialog Rust opens.
    pub location_hint: String,
    pub folder_label: String,
    pub program_label: String,
    pub clear_label: String,
    pub scan: AddScanCopy,
}

/// The "Scan games automatically" row at the top of the dialog; the page picks the phone or PC line.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AddScanCopy {
    pub label: String,
    pub scanning_label: String,
    pub phone_sub: String,
    pub pc_sub: String,
    pub divider: String,
    pub empty_title: String,
    pub empty_sub: String,
    pub no_access_title: String,
    pub no_access_sub: String,
    pub again_label: String,
}

/// Wishlist games matching the query, plus the typed name as a hand-made game.
pub fn add_game_view(lang: Lang, query: &str, wishlist: &[AddCandidate], library_names: &[String]) -> AddGameView {
    let q = query.trim();
    let low = q.to_lowercase();
    let in_library = library_names.iter().any(|n| n.to_lowercase() == low);
    let hits: Vec<AddHit> = if q.is_empty() {
        vec![]
    } else {
        wishlist
            .iter()
            .filter(|w| w.name.to_lowercase().contains(&low) && !library_names.contains(&w.name))
            .take(ADD_HIT_LIMIT)
            .map(|w| AddHit { appid: w.appid.clone(), name: w.name.clone(), label: tr_with(lang, "{} · from your wishlist", &[&w.name]) })
            .collect()
    };
    AddGameView {
        title: tr(lang, "Add a game"),
        body: tr(lang, "Search by name, or add your own."),
        placeholder: tr(lang, "Game name"),
        query: query.to_string(),
        hits,
        manual_name: (!q.is_empty() && !in_library).then(|| q.to_string()),
        add_label: tr(lang, "Add to Library"),
        wishlist_label: tr(lang, "Add to wishlist"),
        blocked: (!q.is_empty() && in_library).then(|| tr_with(lang, "{} is already in your Library.", &[q])),
        location_hint: tr(lang, "Optional: where it lives, so Moth can record it."),
        folder_label: tr(lang, "Choose folder…"),
        program_label: tr(lang, "Choose program…"),
        clear_label: tr(lang, "Clear"),
        scan: AddScanCopy {
            label: tr(lang, "Scan games automatically"),
            scanning_label: tr(lang, "Scanning…"),
            phone_sub: tr(lang, "Finds games installed on this phone"),
            pc_sub: tr(lang, "Looks through this PC and your game folders"),
            divider: tr(lang, "or add one by name"),
            empty_title: tr(lang, "Nothing new on this phone"),
            empty_sub: tr(lang, "The games Moth can see are already in your Library."),
            no_access_title: tr(lang, "Moth can't see your apps yet"),
            no_access_sub: tr(lang, "Allow usage access in Settings, under Tracking."),
            again_label: tr(lang, "Scan again"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swap_game(id: &str, name: &str, quiet: Option<i64>) -> SwapGame {
        SwapGame { appid: id.into(), name: name.into(), store: "Steam".into(), days_quiet: quiet }
    }

    #[test]
    fn swap_lists_recent_games_but_not_the_live_one_or_unplayed() {
        let games = vec![swap_game("1", "Live", Some(0)), swap_game("2", "Old", Some(30)), swap_game("3", "New", Some(1)), swap_game("4", "Never", None)];
        let v = swap_view(Lang::English, Some(("1", "Live", false)), &games);
        assert_eq!(v.candidates.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["New", "Old"]);
        assert_eq!(v.candidates[0].meta, "Steam · yesterday");
        assert_eq!(v.current.unwrap().label, "Recording now");
    }

    #[test]
    fn swap_caps_the_list() {
        let games: Vec<SwapGame> = (0..10).map(|i| swap_game(&i.to_string(), &format!("G{i}"), Some(i))).collect();
        assert_eq!(swap_view(Lang::English, None, &games).candidates.len(), SWAP_LIMIT);
    }

    #[test]
    fn log_form_defaults_to_an_hour_ago_today_and_the_games_usual_device() {
        let inp = LogInput {
            today: NaiveDate::from_ymd_opt(2026, 9, 26).unwrap(),
            week_start: WeekStart::Monday,
            hour: 21,
            minute: 14,
            games: vec![LogGame { appid: "gog:1".into(), name: "b".into() }, LogGame { appid: "1".into(), name: "A".into() }],
            default_appid: Some("gog:1".into()),
            stores: vec!["Steam".into()],
            recent: vec!["1".into(), "gone".into(), "gog:1".into()],
            last_log: Some(LastLogIn { appid: "1".into(), device: Some("Steam Deck".into()), minutes: 90, day: NaiveDate::from_ymd_opt(2026, 9, 25).unwrap(), from: "20:14".into() }),
            played_devices: HashMap::from([("1".to_string(), vec!["Steam Deck".to_string(), "PC".to_string()])]),
        };
        let v = log_session_view(Lang::English, &inp);
        assert_eq!((v.default_from.as_str(), v.days.len(), v.days[1].label.as_str()), ("20:14", 14, "Yesterday"));
        assert_eq!(v.games[0].name, "A");
        assert_eq!(v.default_appid.as_deref(), Some("gog:1"));
        assert_eq!(v.stores, ["Manual", "Steam"]);
        assert_eq!(v.recent, ["1", "gog:1"]);
        let last = v.last_log.unwrap();
        assert_eq!((last.name.as_str(), last.device.as_str(), last.length_label.as_str(), last.when_label.as_str()), ("A", "Steam Deck", "1h 30m", "Yesterday, 20:14"));
        assert_eq!(v.games[0].devices, ["Steam Deck", "PC"]);
        assert_eq!(v.games[1].devices, [v.games[1].default_device.clone()]);
        assert_eq!(v.whens.len(), 4);
        assert_eq!(v.presets.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), ["30m", "1h", "2h", "3h"]);
        assert_eq!(v.devices.len(), 6);
    }

    #[test]
    fn log_form_just_after_midnight_defaults_to_the_hour_before_on_yesterday() {
        let inp = LogInput { today: NaiveDate::from_ymd_opt(2026, 9, 26).unwrap(), week_start: WeekStart::Monday, hour: 0, minute: 20, games: vec![], default_appid: None, stores: vec![], recent: vec![], last_log: None, played_devices: HashMap::new() };
        let view = log_session_view(Lang::English, &inp);
        assert_eq!((view.default_from.as_str(), view.default_day.as_str()), ("23:20", "2026-09-25"));
        let keys: Vec<&str> = view.whens.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(keys, ["now", "yesterday", "pick"]);
    }

    #[test]
    fn the_earlier_weeks_follow_the_week_start() {
        let today = NaiveDate::from_ymd_opt(2026, 9, 26).unwrap();
        let view = |week_start| log_session_view(Lang::English, &LogInput { today, week_start, hour: 12, minute: 0, games: vec![], default_appid: None, stores: vec![], recent: vec![], last_log: None, played_devices: HashMap::new() });
        assert_eq!(view(WeekStart::Monday).earlier_weeks[0].value, "2026-09-14");
        assert_eq!(view(WeekStart::Sunday).earlier_weeks[0].value, "2026-09-13");
    }

    #[test]
    fn add_dialog_offers_wishlist_matches_and_the_typed_name() {
        let wish = vec![AddCandidate { appid: "9".into(), name: "Hades II".into() }, AddCandidate { appid: "8".into(), name: "Celeste 2".into() }];
        let lib = vec!["Hades".to_string()];
        let v = add_game_view(Lang::English, "hades i", &wish, &lib);
        assert_eq!(v.hits.len(), 1);
        assert_eq!(v.hits[0].label, "Hades II · from your wishlist");
        assert_eq!(v.manual_name.as_deref(), Some("hades i"));
        assert!(v.blocked.is_none() && add_game_view(Lang::English, "", &wish, &lib).hits.is_empty());
        let blocked = add_game_view(Lang::English, "Hades", &wish, &lib);
        assert!(blocked.manual_name.is_none() && blocked.blocked.unwrap().contains("already in your Library"));
    }
}
