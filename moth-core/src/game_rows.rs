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
    /// Pre-Moth hours from an import; `crate::data_io::played_hours` says when they count.
    pub imported_hours: f64,
}

pub struct HltbEstimate {
    pub main: Option<f64>,
    pub extra: Option<f64>,
    pub full: Option<f64>,
    pub needs_review: bool,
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
}

fn last_played_by_appid(sessions: &[domain::Session]) -> HashMap<String, NaiveDate> {
    stats::totals_by_game(sessions, None, None)
        .into_iter()
        .filter_map(|(appid, data)| data.last.map(|d| (appid, crate::dateutil::parse_date(&d))))
        .collect()
}

pub fn estimate_game(g: &GameCard) -> crate::estimate::EstimateGame {
    crate::estimate::EstimateGame { hltb_main: g.hltb_main, hltb_extra: g.hltb_extra, hltb_completionist: g.hltb_completionist }
}

/// One card per owned or wishlisted game for a given today and zone: a "played day" is the day in `tz`.
pub fn build_cards<Tz: chrono::TimeZone + Copy>(input: CardsInput, prefs: &Prefs, today: NaiveDate, tz: Tz) -> Vec<GameCard> {
    let CardsInput { owned: all_owned, mut kinds, hltb: times, achievements, genres, release_dates, session_hours, phone_hours, session_counts, sessions: domain_sessions } = input;

   

    let last_played = last_played_by_appid(&domain_sessions);
    // MOTH_V2_SPEC.md Phase 8: reuses the same genre-hours model Overview's Taste tab uses, not a second scorer.
    let genre_mix_hours = stats::genre_mix(&domain_sessions, &genres, stats::GENRE_MIX_MIN_HOURS).unwrap_or_default();

    let mut domain_by: HashMap<String, Vec<domain::Session>> = HashMap::new();
    for s in domain_sessions {
        domain_by.entry(s.appid.clone()).or_default().push(s);
    }
    let endless: HashSet<&str> = prefs.endless.iter().map(String::as_str).collect();
    let wishlist: HashSet<&str> = prefs.wishlist.iter().map(String::as_str).collect();
    let hidden: HashSet<&str> = prefs.hidden.iter().map(String::as_str).collect();
    let wishlist_alerts: HashSet<&str> = prefs.wishlist_alerts.iter().map(String::as_str).collect();
    let goal_key = match prefs.goal.as_str() {
        "main" | "extra" | "full" => prefs.goal.as_str(),
        _ => "main",
    };
    let mut games: Vec<GameCard> = all_owned
        .into_iter()
        .map(|(appid, owned)| {
            let estimate = times.get(&appid);
            let target = prefs.manual_times.get(&appid).copied().or_else(|| {
                let time = |h: Option<f64>| h.filter(|h| *h > 0.0);
                estimate.and_then(|e| time(match goal_key {
                    "extra" => e.extra,
                    "full" => e.full,
                    _ => None,
                }).or(time(e.main)))
            });
            let hour_fix = prefs.hour_fixes.get(&appid).copied().unwrap_or(0.0);
            let played_hours = (crate::data_io::played_hours(owned.playtime_minutes, session_hours.get(&appid).copied().unwrap_or(0.0), owned.imported_hours, phone_hours.get(&appid).copied().unwrap_or(0.0)) + hour_fix).max(0.0);
            let completed_at = prefs.completed.get(&appid).cloned();
            let last = last_played.get(&appid).copied();
            let set_aside_at = prefs.set_aside.get(&appid).and_then(|s| crate::dateutil::try_parse_date(s));
            let base_state = planner::game_state(played_hours, target, last, today, completed_at.is_some(), endless.contains(appid.as_str()));
            let state = planner::apply_dropped(planner::apply_set_aside(base_state, last, set_aside_at), prefs.dropped.contains_key(&appid));
            let set_aside_active = set_aside_at.is_some_and(|since| last.is_none_or(|lp| lp <= since));
            let game_sessions = domain_by.get(&appid).map_or(&[][..], Vec::as_slice);
            let derived_tags = stats::derived_tags(
                &domain::Game { target_hours: target, state: Some(state.clone()), completed_at: completed_at.clone(), ..Default::default() },
                game_sessions,
                tz,
                3,
            );
            let game_genres = genres.get(&appid).cloned().unwrap_or_default();
            let release_entry = release_dates.get(&appid);
            let release_status = planner::release_status(release_entry.map(|e| e.date.as_str()), release_entry.is_some_and(|e| e.coming_soon), today);
            let wishlist_match_pct = planner::wishlist_taste_match_pct(&genre_mix_hours, &game_genres);
            let wishlist_alert = wishlist_alerts.contains(appid.as_str());
            let kind = kinds.remove(&appid).unwrap_or_default();

            GameCard {
                session_count: session_counts.get(&appid).copied().unwrap_or(0),
                needs_review: estimate.map(|e| e.needs_review).unwrap_or(false),
                started: planner::is_started(played_hours),
                achievements: achievements.get(&appid).cloned(),
                endless: endless.contains(appid.as_str()),
                manual_time: prefs.manual_times.contains_key(&appid),
                genres: game_genres,
                derived_tags,
                manual_tags: prefs.tags.get(&appid).cloned().unwrap_or_default(),
                installed: owned.installed_source.is_some(),
                installed_source: owned.installed_source,
                installed_folder: owned.installed_folder,
                ownership: if wishlist.contains(appid.as_str()) { "wishlist".into() } else { "owned".into() },
                hidden: hidden.contains(appid.as_str()),
                dropped: prefs.dropped.contains_key(&appid),
                queue_position: prefs.selected.iter().position(|a| a == &appid),
                last_played: last.map(|d| d.to_string()),
                hltb_main: estimate.and_then(|e| e.main).filter(|h| *h > 0.0),
                hltb_extra: estimate.and_then(|e| e.extra).filter(|h| *h > 0.0),
                hltb_completionist: estimate.and_then(|e| e.full).filter(|h| *h > 0.0),
                prediction: None,
                set_aside: set_aside_active,
                set_aside_since: set_aside_at.map(|d| d.to_string()),
                release_status,
                wishlist_match_pct,
                wishlist_alert,
                hour_fix,
                store_minutes: owned.playtime_minutes,
                imported_hours: owned.imported_hours,
                not_game: kind.effective.hidden,
                kind_label: kind.effective.reason,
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
        })
        .collect();

    for g in games.iter_mut() {
        g.prediction = if g.endless {
            None
        } else if g.ownership == "wishlist" {
            crate::estimate::predict_wishlist(g.hltb_main, 0.0)
        } else {
            crate::estimate::pred_for(&estimate_game(g), g.played_hours)
        };
    }

    games.sort_by(|a, b| {
        b.played_hours
            .partial_cmp(&a.played_hours)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    games
}
