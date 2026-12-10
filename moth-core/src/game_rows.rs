//! The Library card (`GameCard`) and the shaping that turns loaded rows into it. Pure: rows in, cards out.
//! See src-tauri/README.md "Layering (P14)".

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use serde::Serialize;
use serde_json::Value;

use crate::domain;
use crate::game_kind::KindState;
use crate::planner;
use crate::prefs::Prefs;
use crate::stats;

#[derive(Debug, Clone, Serialize)]
pub struct GameCard {
    pub appid: String,
    pub name: String,
    pub played_hours: f64,
    pub target_hours: Option<f64>,
    pub session_count: usize,
    pub needs_review: bool,
    pub started: bool,
    pub achievements: Option<Value>,
    pub completed_at: Option<String>,
    pub finished_before_moth: bool,
    pub endless: bool,
    pub manual_time: bool,
    pub genres: Vec<String>,
    pub derived_tags: Vec<String>,
    pub manual_tags: Vec<String>,
    pub state: String,
    /// Installed on this computer, from the installed-games scan (`installed_games`).
    pub installed: bool,
    /// Where the scan found it (`steam`, `epic`, `gog`, `itch`, `xbox`, `heroic`, `lutris`, `folder`, `manual`).
    pub installed_source: Option<String>,
    /// The install folder's own name (never the whole path), when the scan recorded a path.
    pub installed_folder: Option<String>,
    pub family_shared: bool,
    pub ownership: String,
    pub hidden: bool,
    pub dropped: bool,
    pub queue_position: Option<usize>,
    pub last_played: Option<String>,
    // Raw HowLongToBeat bands, independent of `target_hours` (which can be
    // a manual override or the "extra"/"full" goal instead of main) --
    // MOTH_V2_SPEC.md Phase 1's "You vs other players" needs all three.
    pub hltb_main: Option<f64>,
    pub hltb_extra: Option<f64>,
    pub hltb_completionist: Option<f64>,
    #[serde(skip)]
    pub goal_bands: [Option<f64>; 2],
    /// Where the three lengths above came from. A typed main-story time (`Prefs::manual_times`) is
    /// `Person`, and then it is the only length.
    pub time_source: crate::estimate::TimeSource,
    /// The HowLongToBeat length the person chose for this game's estimate (`Prefs::length_choice`); the main story unless
    /// they picked another. It only applies while `time_source` is HowLongToBeat.
    pub length_choice: crate::goal::Length,
    pub prediction: Option<crate::estimate::Estimate>,
    // MOTH_V2_SPEC.md Phase 4 Q5: true when the user explicitly set this game
    // aside (not yet cleared by a later session) -- `state` already reads
    // "stalled" in that case (planner::apply_set_aside), this just tells the
    // frontend it was a deliberate action rather than mere inactivity.
    pub set_aside: bool,
    pub set_aside_since: Option<String>,
    // MOTH_V2_SPEC.md Phase 8: honest release-date status; Steam appdetails only (Q6), never a fabricated date.
    pub release_status: crate::planner::ReleaseStatus,
    // MOTH_V2_SPEC.md Phase 8: wishlist "match %", reusing Phase 2's genre-mix taste model.
    pub wishlist_match_pct: Option<f64>,
    // MOTH_V2_SPEC.md Phase 8: per-game release-day alert bell.
    pub wishlist_alert: bool,
    /// Hours the user added to (or took off) what Moth tracked; already in `played_hours`.
    pub hour_fix: f64,
    /// Lifetime minutes the store reports for this copy.
    pub store_minutes: i64,
    /// Pre-Moth hours imported for this copy; already inside `played_hours` when no store reports the copy.
    #[serde(skip)]
    pub imported_hours: f64,
    /// Not a game (a soundtrack, DLC, tool...) unless the person said otherwise: kept out of the
    /// Library, Tonight, Up next and every count. Its row and sessions stay.
    pub not_game: bool,
    /// "Soundtrack", "DLC", "Demo"; empty for a game.
    pub kind_label: String,
    /// The person made the call, so the classifier cannot change it.
    pub kind_by_user: bool,
    /// Add-ons that belong to this game ("Content", "Digital Soundtrack").
    pub kind_includes: Vec<String>,
}

/// One game's hours across its copies. Where any copy has a store total, another copy's imported
/// hours do not count: store and imported hours are never added together.
pub fn group_played_hours(members: &[&GameCard]) -> f64 {
    let copies: Vec<(i64, f64, f64)> = members.iter().map(|c| (c.store_minutes, c.played_hours, c.imported_hours)).collect();
    crate::data_io::group_played_hours(&copies)
}

pub struct OwnedEntry {
    pub name: String,
    pub playtime_minutes: i64,
    pub installed_source: Option<String>,
    pub installed_folder: Option<String>,
    /// Not in the key's owned list: shared with the person by family.
    pub family_shared: bool,
    /// Pre-Moth hours from an import; `crate::data_io::played_hours` says when they count.
    pub imported_hours: f64,
}

pub struct HltbEstimate {
    pub main: Option<f64>,
    pub extra: Option<f64>,
    pub full: Option<f64>,
    pub needs_review: bool,
    /// HowLongToBeat or IGDB; a typed time lives in `Prefs::manual_times`, not here.
    pub source: crate::estimate::TimeSource,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReleaseDateEntry {
    pub date: String,
    pub coming_soon: bool,
}

/// What Steam says a game supports, per appid: its category numbers and platform keys.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoreDetails {
    pub categories: Vec<u32>,
    pub platforms: Vec<String>,
}

/// Everything `build_cards` reads, already loaded: storage and files stay in the caller.
pub struct CardsInput {
    pub owned: HashMap<String, OwnedEntry>,
    pub kinds: HashMap<String, KindState>,
    pub hltb: HashMap<String, HltbEstimate>,
    pub achievements: HashMap<String, Value>,
    pub genres: HashMap<String, Vec<String>>,
    pub release_dates: HashMap<String, ReleaseDateEntry>,
    pub session_hours: HashMap<String, f64>,
    /// Hours of `session_hours` recorded on a phone (`crate::devices::is_phone`).
    pub phone_hours: HashMap<String, f64>,
    pub session_counts: HashMap<String, usize>,
    pub sessions: Vec<domain::Session>,
    /// The language the release labels are written in.
    pub lang: crate::i18n::Lang,
}

fn last_played_by_appid(sessions: &[domain::Session]) -> HashMap<String, NaiveDate> {
    stats::totals_by_game(sessions, None, None)
        .into_iter()
        .filter_map(|(appid, data)| data.last.map(|d| (appid, crate::dateutil::parse_date(&d))))
        .collect()
}

pub fn estimate_game(g: &GameCard) -> crate::estimate::EstimateGame {
    crate::estimate::EstimateGame { hltb_main: g.hltb_main, hltb_extra: g.hltb_extra, hltb_completionist: g.hltb_completionist, length: Default::default() }.counting(g.length_choice, g.time_source)
}

/// One card per owned or wishlisted game for a given today and zone: a "played day" is the day in `tz`.
pub fn build_cards<Tz: chrono::TimeZone + Copy>(input: CardsInput, prefs: &Prefs, today: NaiveDate, tz: Tz) -> Vec<GameCard> {
    let CardsInput { owned, mut kinds, hltb, achievements, genres, release_dates, session_hours, phone_hours, session_counts, sessions, lang } = input;
    let last_played = last_played_by_appid(&sessions);
    // MOTH_V2_SPEC.md Phase 8: reuses the same genre-hours model Overview's Taste tab uses, not a second scorer.
    let genre_mix_hours = stats::genre_mix(&sessions, &genres, stats::GENRE_MIX_MIN_HOURS).unwrap_or_default();
    let mut sessions_by: HashMap<String, Vec<domain::Session>> = HashMap::new();
    for s in sessions {
        sessions_by.entry(s.appid.clone()).or_default().push(s);
    }
    let shaper = CardShaper {
        prefs,
        today,
        tz,
        lang,
        hltb,
        achievements,
        genres,
        release_dates,
        session_hours,
        phone_hours,
        session_counts,
        last_played,
        genre_mix_hours,
        sessions_by,
        endless: str_set(&prefs.endless),
        wishlist: str_set(&prefs.wishlist),
        hidden: str_set(&prefs.hidden),
        wishlist_alerts: str_set(&prefs.wishlist_alerts),
    };
    let mut games: Vec<GameCard> = owned.into_iter().map(|(appid, owned)| {
        let kind = kinds.remove(&appid).unwrap_or_default();
        shaper.card(appid, owned, kind)
    }).collect();

    for g in games.iter_mut() {
        g.prediction = card_prediction(g);
    }

    games.sort_by(|a, b| {
        b.played_hours
            .partial_cmp(&a.played_hours)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    games
}

fn str_set(list: &[String]) -> HashSet<&str> {
    list.iter().map(String::as_str).collect()
}

fn card_prediction(g: &GameCard) -> Option<crate::estimate::Estimate> {
    let prediction = if g.endless {
        None
    } else if g.ownership == "wishlist" {
        crate::estimate::predict_wishlist(&estimate_game(g), 0.0)
    } else {
        crate::estimate::pred_for(&estimate_game(g), g.played_hours)
    };
    crate::estimate::with_source(prediction, g.time_source)
}

struct CardShaper<'a, Tz> {
    prefs: &'a Prefs,
    today: NaiveDate,
    tz: Tz,
    lang: crate::i18n::Lang,
    hltb: HashMap<String, HltbEstimate>,
    achievements: HashMap<String, Value>,
    genres: HashMap<String, Vec<String>>,
    release_dates: HashMap<String, ReleaseDateEntry>,
    session_hours: HashMap<String, f64>,
    phone_hours: HashMap<String, f64>,
    session_counts: HashMap<String, usize>,
    last_played: HashMap<String, NaiveDate>,
    genre_mix_hours: HashMap<String, f64>,
    sessions_by: HashMap<String, Vec<domain::Session>>,
    endless: HashSet<&'a str>,
    wishlist: HashSet<&'a str>,
    hidden: HashSet<&'a str>,
    wishlist_alerts: HashSet<&'a str>,
}

impl<Tz: chrono::TimeZone + Copy> CardShaper<'_, Tz> {
    fn target(&self, appid: &str, estimate: Option<&HltbEstimate>) -> Option<f64> {
        self.prefs.manual_times.get(appid).copied().or_else(|| {
            let time = |h: Option<f64>| h.filter(|h| *h > 0.0);
            let goal = |e: &HltbEstimate| match self.prefs.goal.as_str() {
                "extra" => e.extra,
                "full" => e.full,
                _ => None,
            };
            estimate.and_then(|e| time(goal(e)).or(time(e.main)))
        })
    }

    fn card(&self, appid: String, owned: OwnedEntry, kind: KindState) -> GameCard {
        let prefs = self.prefs;
        let estimate = self.hltb.get(&appid);
        let target = self.target(&appid, estimate);
        let typed = prefs.manual_times.get(&appid).copied().filter(|h| *h > 0.0);
        let hour_fix = prefs.hour_fixes.get(&appid).copied().unwrap_or(0.0);
        let hours_of = |m: &HashMap<String, f64>| m.get(&appid).copied().unwrap_or(0.0);
        let played_hours = (crate::data_io::played_hours(owned.playtime_minutes, hours_of(&self.session_hours), owned.imported_hours, hours_of(&self.phone_hours)) + hour_fix).max(0.0);
        let completed_at = prefs.completed.get(&appid).cloned();
        let last = self.last_played.get(&appid).copied();
        let set_aside_at = prefs.set_aside.get(&appid).and_then(|s| crate::dateutil::try_parse_date(s));
        let endless = self.endless.contains(appid.as_str());
        let base_state = planner::game_state(played_hours, target, last, self.today, completed_at.is_some(), endless);
        let state = planner::apply_dropped(planner::apply_set_aside(base_state, last, set_aside_at), prefs.dropped.contains_key(&appid));
        let game_sessions = self.sessions_by.get(&appid).map_or(&[][..], Vec::as_slice);
        let tagged = domain::Game { target_hours: target, state: Some(state.clone()), completed_at: completed_at.clone(), ..Default::default() };
        let genres = self.genres.get(&appid).cloned().unwrap_or_default();
        let release_entry = self.release_dates.get(&appid);
        let band = |pick: fn(&HltbEstimate) -> Option<f64>| estimate.filter(|_| typed.is_none()).and_then(pick).filter(|h| *h > 0.0);

        GameCard {
            session_count: self.session_counts.get(&appid).copied().unwrap_or(0),
            needs_review: typed.is_none() && estimate.map(|e| e.needs_review).unwrap_or(false),
            started: planner::is_started(played_hours),
            achievements: self.achievements.get(&appid).cloned(),
            endless,
            manual_time: prefs.manual_times.contains_key(&appid),
            derived_tags: stats::derived_tags(&tagged, game_sessions, self.tz, 3),
            wishlist_match_pct: planner::wishlist_taste_match_pct(&self.genre_mix_hours, &genres),
            genres,
            manual_tags: prefs.tags.get(&appid).cloned().unwrap_or_default(),
            installed: owned.installed_source.is_some(),
            installed_source: owned.installed_source,
            installed_folder: owned.installed_folder,
            family_shared: owned.family_shared,
            ownership: if self.wishlist.contains(appid.as_str()) { "wishlist".into() } else { "owned".into() },
            hidden: self.hidden.contains(appid.as_str()),
            dropped: prefs.dropped.contains_key(&appid),
            queue_position: prefs.selected.iter().position(|a| a == &appid),
            last_played: last.map(|d| d.to_string()),
            hltb_main: typed.or(estimate.and_then(|e| e.main).filter(|h| *h > 0.0)),
            hltb_extra: band(|e| e.extra),
            hltb_completionist: band(|e| e.full),
            goal_bands: [estimate.and_then(|e| e.extra), estimate.and_then(|e| e.full)].map(|h| h.filter(|h| *h > 0.0)),
            time_source: if typed.is_some() { crate::estimate::TimeSource::Person } else { estimate.map_or_else(Default::default, |e| e.source) },
            length_choice: crate::library_ops::length_choice(prefs, &appid),
            prediction: None,
            set_aside: set_aside_at.is_some_and(|since| last.is_none_or(|lp| lp <= since)),
            set_aside_since: set_aside_at.map(|d| d.to_string()),
            release_status: planner::release_status(self.lang, release_entry.map(|e| e.date.as_str()), release_entry.is_some_and(|e| e.coming_soon), self.today),
            wishlist_alert: self.wishlist_alerts.contains(appid.as_str()),
            hour_fix,
            store_minutes: owned.playtime_minutes,
            imported_hours: owned.imported_hours,
            not_game: kind.effective.hidden,
            kind_label: crate::i18n::tr(self.lang, &kind.effective.reason),
            kind_by_user: kind.effective.by_user,
            kind_includes: kind.includes,
            name: owned.name,
            played_hours,
            target_hours: target,
            finished_before_moth: completed_at.is_some() && prefs.finished_before_moth.iter().any(|a| a == &appid),
            completed_at,
            state,
            appid,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::estimate::TimeSource;

    fn input(times: &[(&str, Option<f64>, TimeSource)]) -> CardsInput {
        let owned = times.iter().map(|(a, _, _)| (a.to_string(), OwnedEntry { name: format!("Game {a}"), playtime_minutes: 120, installed_source: None, installed_folder: None, family_shared: false, imported_hours: 0.0 })).collect();
        let hltb = times.iter().map(|(a, main, source)| (a.to_string(), HltbEstimate { main: *main, extra: main.map(|m| m * 1.5), full: main.map(|m| m * 2.0), needs_review: false, source: *source })).collect();
        CardsInput { owned, kinds: HashMap::new(), hltb, achievements: HashMap::new(), genres: HashMap::new(), release_dates: HashMap::new(), session_hours: HashMap::new(), phone_hours: HashMap::new(), session_counts: HashMap::new(), sessions: vec![], lang: crate::i18n::Lang::English }
    }

    fn card<'a>(cards: &'a [GameCard], appid: &str) -> &'a GameCard {
        cards.iter().find(|c| c.appid == appid).unwrap()
    }

    #[test]
    fn each_card_says_where_its_lengths_came_from_and_a_typed_time_wins_alone() {
        let mut prefs = Prefs::default();
        prefs.manual_times.insert("3".into(), 7.0);
        prefs.manual_times.insert("5".into(), 40.0);
        let today = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        let cards = build_cards(input(&[("1", Some(10.0), TimeSource::Hltb), ("2", Some(10.0), TimeSource::Igdb), ("3", Some(10.0), TimeSource::Igdb), ("4", None, TimeSource::Hltb), ("5", Some(10.0), TimeSource::Hltb)]), &prefs, today, chrono::Utc);
        let hltb = card(&cards, "1");
        assert_eq!((hltb.time_source, hltb.hltb_extra, hltb.prediction.as_ref().unwrap().basis.as_str()), (TimeSource::Hltb, Some(15.0), "HowLongToBeat main story"));
        let igdb = card(&cards, "2");
        assert_eq!((igdb.time_source, igdb.prediction.as_ref().unwrap().basis.as_str()), (TimeSource::Igdb, "IGDB main story"));
        let typed = card(&cards, "3");
        assert_eq!((typed.time_source, typed.hltb_main, typed.hltb_extra, typed.hltb_completionist), (TimeSource::Person, Some(7.0), None, None));
        assert_eq!(crate::world::goal_lengths(&[typed]), [Some(7.0), Some(15.0), Some(20.0)]);
        assert_eq!(crate::world::goal_lengths(&[card(&cards, "1")]), [Some(10.0), Some(15.0), Some(20.0)]);
        assert_eq!(crate::world::goal_lengths(&[card(&cards, "5")]), [Some(40.0), None, None]);
        assert_eq!((typed.target_hours, typed.prediction.as_ref().unwrap().total), (Some(7.0), 7.0));
        assert!(card(&cards, "4").prediction.is_none());
    }

    #[test]
    fn a_chosen_length_moves_that_cards_estimate_and_only_for_howlongtobeat_times() {
        let mut prefs = Prefs::default();
        for appid in ["1", "2", "3", "4"] {
            prefs.length_choice.insert(appid.into(), "complete".into());
        }
        prefs.length_choice.insert("5".into(), "nonsense".into());
        prefs.manual_times.insert("3".into(), 7.0);
        prefs.wishlist = vec!["4".into()];
        let today = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        let cards = build_cards(input(&[("1", Some(10.0), TimeSource::Hltb), ("2", Some(10.0), TimeSource::Igdb), ("3", Some(10.0), TimeSource::Hltb), ("4", Some(10.0), TimeSource::Hltb), ("5", Some(10.0), TimeSource::Hltb), ("6", Some(10.0), TimeSource::Hltb)]), &prefs, today, chrono::Utc);
        let basis = |appid: &str| card(&cards, appid).prediction.as_ref().map(|p| (p.total, p.basis.clone())).unwrap();
        assert_eq!(basis("1"), (20.0, "HowLongToBeat completionist".to_string()));
        assert_eq!(basis("2"), (10.0, "IGDB main story".to_string()));
        assert_eq!(basis("3"), (7.0, "Main story time you typed".to_string()));
        assert_eq!(basis("4"), (20.0, "HowLongToBeat completionist".to_string()), "a wishlist game counts the chosen length too");
        assert_eq!(basis("5"), (10.0, "HowLongToBeat main story".to_string()), "an unknown stored value is the main story");
        assert_eq!(basis("6"), (10.0, "HowLongToBeat main story".to_string()), "no choice is the main story");
    }

    #[test]
    fn every_card_field_follows_its_prefs_sessions_and_store_rows() {
        let mut input = input(&[("1", Some(10.0), TimeSource::Hltb), ("2", Some(8.0), TimeSource::Hltb), ("3", Some(4.0), TimeSource::Hltb), ("4", Some(30.0), TimeSource::Hltb), ("5", Some(5.0), TimeSource::Hltb), ("6", None, TimeSource::Hltb)]);
        let at = |d: &str| chrono::DateTime::parse_from_rfc3339(d).unwrap();
        let session = |appid: &str, start: &str, minutes: f64| domain::Session { appid: appid.into(), start: at(start), end: None, minutes, flagged: false };
        input.sessions = vec![session("1", "2026-11-01T20:00:00Z", 1300.0), session("1", "2026-11-10T20:00:00Z", 60.0), session("4", "2026-10-01T20:00:00Z", 90.0)];
        input.session_hours = HashMap::from([("1".to_string(), 1360.0 / 60.0), ("4".to_string(), 1.5)]);
        input.phone_hours = HashMap::from([("4".to_string(), 0.5)]);
        input.session_counts = HashMap::from([("1".to_string(), 2), ("4".to_string(), 1)]);
        input.genres = HashMap::from([("1".to_string(), vec!["RPG".to_string()]), ("2".to_string(), vec!["RPG".to_string(), "Puzzle".to_string()])]);
        input.achievements = HashMap::from([("1".to_string(), serde_json::json!({"unlocked": 3, "total": 10}))]);
        input.release_dates = HashMap::from([("2".to_string(), ReleaseDateEntry { date: "Dec 1, 2026".into(), coming_soon: true })]);
        input.hltb.get_mut("5").unwrap().needs_review = true;
        let soundtrack = KindState { effective: crate::game_kind::effective(crate::game_kind::Kind::Soundtrack, "Soundtrack", None), includes: vec![] };
        let six_kind = soundtrack.effective.clone();
        input.kinds = HashMap::from([("6".to_string(), soundtrack)]);
        input.owned.get_mut("6").unwrap().installed_source = Some("steam".into());
        input.owned.get_mut("6").unwrap().installed_folder = Some("Six".into());
        input.owned.get_mut("5").unwrap().imported_hours = 3.0;

        let mut prefs = Prefs { goal: "extra".into(), selected: vec!["4".into(), "1".into()], wishlist: vec!["2".into()], wishlist_alerts: vec!["2".into()], endless: vec!["3".into()], hidden: vec!["3".into()], finished_before_moth: vec!["5".into()], ..Prefs::default() };
        prefs.hour_fixes.insert("1".into(), 1.5);
        prefs.hour_fixes.insert("3".into(), -10.0);
        prefs.tags.insert("1".into(), vec!["cosy".into()]);
        prefs.completed.insert("5".into(), "2026-09-01".into());
        prefs.set_aside.insert("4".into(), "2026-10-05".into());
        prefs.dropped.insert("3".into(), "2026-11-01".into());
        let today = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        let cards = build_cards(input, &prefs, today, chrono::Utc);

        let order: Vec<&str> = cards.iter().map(|c| c.appid.as_str()).collect();
        assert_eq!(order, ["1", "4", "2", "5", "6", "3"]);
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d);
        let one = card(&cards, "1");
        let one_state = planner::game_state(3.5, Some(15.0), day(2026, 11, 10), today, false, false);
        assert_eq!((one.played_hours, one.target_hours, one.hour_fix, one.session_count, one.queue_position), (3.5, Some(15.0), 1.5, 2, Some(1)));
        assert_eq!((one.last_played.as_deref(), one.started, one.manual_tags.clone(), one.achievements.clone()), (Some("2026-11-10"), true, vec!["cosy".to_string()], Some(serde_json::json!({"unlocked": 3, "total": 10}))));
        let one_tags = stats::derived_tags(&domain::Game { target_hours: Some(15.0), state: Some(one_state.clone()), ..Default::default() }, &[session("1", "2026-11-01T20:00:00Z", 1300.0), session("1", "2026-11-10T20:00:00Z", 60.0)], chrono::Utc, 3);
        assert_eq!((one.state.clone(), one.ownership.as_str(), one.genres.clone(), one.derived_tags.clone(), one.hltb_extra), (one_state, "owned", vec!["RPG".to_string()], one_tags, Some(15.0)));
        assert_eq!(one.prediction, crate::estimate::with_source(crate::estimate::pred_for(&estimate_game(one), 3.5), TimeSource::Hltb));
        let two = card(&cards, "2");
        assert_eq!((two.ownership.as_str(), two.wishlist_alert, two.wishlist_match_pct.is_some(), two.release_status.clone()), ("wishlist", true, true, planner::release_status(crate::i18n::Lang::English, Some("Dec 1, 2026"), true, today)));
        assert_eq!(two.prediction, crate::estimate::with_source(crate::estimate::predict_wishlist(&crate::estimate::EstimateGame { hltb_main: Some(8.0), ..Default::default() }, 0.0), TimeSource::Hltb));
        let three = card(&cards, "3");
        let three_state = planner::apply_dropped(planner::game_state(0.0, Some(6.0), None, today, false, true), true);
        assert_eq!((three.endless, three.hidden, three.dropped, three.played_hours, three.prediction.is_none(), three.state.clone()), (true, true, true, 0.0, true, three_state));
        let four = card(&cards, "4");
        assert_eq!((four.set_aside, four.set_aside_since.as_deref(), four.played_hours, four.queue_position, four.last_played.as_deref()), (true, Some("2026-10-05"), 2.5, Some(0), Some("2026-10-01")));
        assert_eq!(four.state, planner::apply_set_aside(planner::game_state(2.5, Some(45.0), day(2026, 10, 1), today, false, false), day(2026, 10, 1), day(2026, 10, 5)));
        let five = card(&cards, "5");
        assert_eq!((five.completed_at.as_deref(), five.finished_before_moth, five.needs_review, five.imported_hours, five.store_minutes), (Some("2026-09-01"), true, true, 3.0, 120));
        assert_eq!(five.state, planner::game_state(2.0, Some(7.5), None, today, true, false));
        let six = card(&cards, "6");
        assert_eq!((six.not_game, six.kind_label.clone(), six.kind_by_user, six.installed, six.installed_source.as_deref(), six.installed_folder.as_deref(), six.target_hours), (six_kind.hidden, six_kind.reason, six_kind.by_user, true, Some("steam"), Some("Six"), None));
    }
}
