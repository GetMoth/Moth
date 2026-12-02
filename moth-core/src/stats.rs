use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, TimeZone, Timelike};

use crate::domain::{Game, Session};
use crate::numeric::round;

pub const SHORT_GAME_HOURS: f64 = 10.0;
pub const LONG_GAME_HOURS: f64 = 40.0;
// MOTH_V2_SPEC.md Phase 8: named so the wishlist taste-match reuses the same threshold Overview's genre_mix call already had inline.
pub const GENRE_MIX_MIN_HOURS: f64 = 20.0;

// MOTH_V2_SPEC.md Phase 3: the one place "which day starts a week" is
// decided, so every week bucket in the app (Sessions' own grid included)
// agrees with prefs.week_start instead of a second hardcoded Monday.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeekStart {
    Monday,
    Sunday,
}

impl WeekStart {
    pub fn from_pref(s: &str) -> Self {
        if s == "sunday" {
            WeekStart::Sunday
        } else {
            WeekStart::Monday
        }
    }

    pub fn week_start_of(self, d: NaiveDate) -> NaiveDate {
        d - Duration::days(self.days_since_start(d))
    }

    fn days_since_start(self, d: NaiveDate) -> i64 {
        match self {
            WeekStart::Monday => d.weekday().num_days_from_monday() as i64,
            WeekStart::Sunday => d.weekday().num_days_from_sunday() as i64,
        }
    }
}

fn local_date(session: &Session, tz: impl TimeZone + Copy) -> NaiveDate {
    session.start.with_timezone(&tz).date_naive()
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct GameTotals {
    pub hours: f64,
    pub sessions: i64,
    pub first: Option<String>,
    pub last: Option<String>,
    pub flagged: i64,
}

pub fn totals_by_game(sessions: &[Session], since: Option<NaiveDate>, until: Option<NaiveDate>) -> Vec<(String, GameTotals)> {
    let mut order: Vec<String> = Vec::new();
    let mut by_game: HashMap<String, GameTotals> = HashMap::new();

    for s in sessions {
        let start_date = s.start.date_naive();
        if since.is_some_and(|d| start_date < d) {
            continue;
        }
        if until.is_some_and(|d| start_date > d) {
            continue;
        }

        let g = by_game.entry(s.appid.clone()).or_insert_with(|| {
            order.push(s.appid.clone());
            GameTotals { hours: 0.0, sessions: 0, first: None, last: None, flagged: 0 }
        });
        g.hours += s.minutes / 60.0;
        g.sessions += 1;
        let day = start_date.to_string();
        g.first = Some(match &g.first {
            Some(f) => f.clone().min(day.clone()),
            None => day.clone(),
        });
        g.last = Some(match &g.last {
            Some(l) => l.clone().max(day.clone()),
            None => day.clone(),
        });
        if s.flagged {
            g.flagged += 1;
        }
    }

    let mut ordered: Vec<(String, GameTotals)> = order.into_iter().map(|appid| (appid.clone(), by_game.remove(&appid).unwrap())).collect();
    // Most hours first; a total that is not a number (a broken minutes value) goes last instead of panicking.
    ordered.sort_by(|a, b| b.1.hours.partial_cmp(&a.1.hours).unwrap_or_else(|| a.1.hours.is_nan().cmp(&b.1.hours.is_nan())));
    for (_, g) in ordered.iter_mut() {
        g.hours = round(g.hours, 1);
    }
    ordered
}

fn length_tag(game: &Game) -> Option<String> {
    let target = game.target_hours?;
    if target < SHORT_GAME_HOURS {
        Some("short".to_string())
    } else if target > LONG_GAME_HOURS {
        Some("long".to_string())
    } else {
        None
    }
}

fn time_of_day_tags(game_sessions: &[Session], tz: impl TimeZone + Copy, min_sessions: usize) -> Vec<String> {
    if game_sessions.len() < min_sessions {
        return Vec::new();
    }
    let local_starts: Vec<_> = game_sessions.iter().map(|s| s.start.with_timezone(&tz)).collect();
    let n = local_starts.len() as f64;
    let night = local_starts.iter().filter(|d| d.hour() >= 22 || d.hour() < 5).count() as f64;
    let weekend = local_starts.iter().filter(|d| d.weekday().num_days_from_monday() >= 5).count() as f64;
    let mut tags = Vec::new();
    if night / n > 0.5 {
        tags.push("night game".to_string());
    }
    if weekend / n > 0.5 {
        tags.push("weekend game".to_string());
    }
    tags
}

fn comfort_replay_tag(game: &Game, game_sessions: &[Session], tz: impl TimeZone + Copy) -> Option<String> {
    let completed_at = game.completed_at.as_deref()?;
    game_sessions.iter().any(|s| local_date(s, tz).to_string().as_str() > completed_at).then(|| "comfort replay".to_string())
}

pub fn derived_tags(game: &Game, game_sessions: &[Session], tz: impl TimeZone + Copy, min_sessions: usize) -> Vec<String> {
    let mut tags = Vec::new();
    tags.extend(length_tag(game));
    if game.state.as_deref() == Some("stalled") {
        tags.push("stalled".to_string());
    }
    tags.extend(time_of_day_tags(game_sessions, tz, min_sessions));
    tags.extend(comfort_replay_tag(game, game_sessions, tz));
    tags
}

/// Shared by genre_mix and genre_shares -- both bucket a session list's
/// hours by the genre(s) each session's game carries.
fn hours_by_genre<'a>(sessions: impl Iterator<Item = &'a Session>, genres: &HashMap<String, Vec<String>>) -> HashMap<String, f64> {
    let mut by_genre: HashMap<String, f64> = HashMap::new();
    for s in sessions {
        let Some(gs) = genres.get(&s.appid) else { continue };
        for genre in gs {
            *by_genre.entry(genre.clone()).or_insert(0.0) += s.minutes / 60.0;
        }
    }
    by_genre
}

pub fn genre_mix(sessions: &[Session], genres: &HashMap<String, Vec<String>>, min_hours: f64) -> Option<HashMap<String, f64>> {
    let total: f64 = sessions.iter().map(|s| s.minutes).sum::<f64>() / 60.0;
    if total < min_hours {
        return None;
    }
    let mut by_genre = hours_by_genre(sessions.iter(), genres);
    for v in by_genre.values_mut() {
        *v = round(*v, 1);
    }
    Some(by_genre)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dateutil::{parse_date, parse_dt};
    use chrono::FixedOffset;

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }

    fn session(appid: &str, start: &str, minutes: f64, flagged: bool) -> Session {
        Session { appid: appid.to_string(), start: parse_dt(start), end: Some(parse_dt(start)), minutes, flagged }
    }

    fn game(appid: &str, state: &str, target_hours: Option<f64>, completed_at: Option<&str>) -> Game {
        Game {
            appid: appid.to_string(),
            name: String::new(),
            played_hours: 0.0,
            target_hours,
            state: Some(state.to_string()),
            completed_at: completed_at.map(String::from),
            finished_before_moth: false,
            started: false,
            manual_time: false,
            genres: vec![],
        }
    }

    #[test]
    fn totals_by_game_empty() {
        assert_eq!(totals_by_game(&[], None, None), vec![]);
    }

    #[test]
    fn totals_by_game_aggregates_and_sorts_descending() {
        let s = vec![
            session("100", "2026-08-01T10:00:00+00:00", 60.0, false),
            session("200", "2026-08-02T10:00:00+00:00", 180.0, false),
            session("100", "2026-08-05T10:00:00+00:00", 30.0, true),
        ];
        let out = totals_by_game(&s, None, None);
        assert_eq!(out.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(), vec!["200", "100"]);
        let map: HashMap<&str, &GameTotals> = out.iter().map(|(k, v)| (k.as_str(), v)).collect();
        assert_eq!(*map["100"], GameTotals { hours: 1.5, sessions: 2, first: Some("2026-08-01".into()), last: Some("2026-08-05".into()), flagged: 1 });
        assert_eq!(*map["200"], GameTotals { hours: 3.0, sessions: 1, first: Some("2026-08-02".into()), last: Some("2026-08-02".into()), flagged: 0 });
    }

    #[test]
    fn totals_by_game_with_a_minutes_value_that_is_not_a_number_does_not_panic() {
        let s = vec![
            session("100", "2026-08-01T10:00:00+00:00", 60.0, false),
            session("200", "2026-08-02T10:00:00+00:00", f64::NAN, false),
            session("300", "2026-08-03T10:00:00+00:00", 120.0, false),
        ];
        let out = totals_by_game(&s, None, None);
        assert_eq!(out.len(), 3);
        assert_eq!(out.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["300", "100", "200"], "most hours first, the unreadable total last");
    }

    #[test]
    fn totals_by_game_since_until_filters() {
        let s = vec![
            session("100", "2026-08-01T10:00:00+00:00", 60.0, false),
            session("100", "2026-08-10T10:00:00+00:00", 60.0, false),
            session("100", "2026-08-20T10:00:00+00:00", 60.0, false),
        ];
        let out = totals_by_game(&s, Some(parse_date("2026-08-05")), Some(parse_date("2026-08-15")));
        let (_, data) = &out[0];
        assert_eq!(data.sessions, 1);
        assert_eq!(data.first.as_deref(), Some("2026-08-10"));
        assert_eq!(data.last.as_deref(), Some("2026-08-10"));
    }

    #[test]
    fn genre_mix_below_threshold_is_none() {
        let s = vec![session("100", "2026-08-01T10:00:00+00:00", 60.0, false)];
        let genres = HashMap::from([("100".to_string(), vec!["RPG".to_string()])]);
        assert_eq!(genre_mix(&s, &genres, 20.0), None);
    }

    #[test]
    fn genre_mix_shares_by_hours() {
        let s = vec![
            session("100", "2026-08-01T10:00:00+00:00", 60.0 * 15.0, false),
            session("200", "2026-08-02T10:00:00+00:00", 60.0 * 10.0, false),
        ];
        let genres = HashMap::from([("100".to_string(), vec!["RPG".to_string()]), ("200".to_string(), vec!["RPG".to_string(), "Strategy".to_string()])]);
        let out = genre_mix(&s, &genres, 20.0).unwrap();
        assert_eq!(out, HashMap::from([("RPG".to_string(), 25.0), ("Strategy".to_string(), 10.0)]));
    }

    #[test]
    fn genre_mix_missing_genres_ignored() {
        let s = vec![session("100", "2026-08-01T10:00:00+00:00", 60.0 * 25.0, false)];
        assert_eq!(genre_mix(&s, &HashMap::new(), 20.0), Some(HashMap::new()));
    }

    #[test]
    fn derived_tags_short_and_long() {
        assert_eq!(derived_tags(&game("100", "playing", Some(5.0), None), &[], utc(), 3), vec!["short".to_string()]);
        assert_eq!(derived_tags(&game("100", "playing", Some(60.0), None), &[], utc(), 3), vec!["long".to_string()]);
        assert_eq!(derived_tags(&game("100", "playing", Some(20.0), None), &[], utc(), 3), Vec::<String>::new());
    }

    #[test]
    fn derived_tags_stalled_from_state() {
        assert!(derived_tags(&game("100", "stalled", None, None), &[], utc(), 3).contains(&"stalled".to_string()));
        assert!(!derived_tags(&game("100", "playing", None, None), &[], utc(), 3).contains(&"stalled".to_string()));
    }

    #[test]
    fn derived_tags_night_game_needs_a_real_pattern() {
        let one = vec![session("100", "2026-01-01T23:30:00+00:00", 60.0, false)];
        assert!(!derived_tags(&game("100", "playing", None, None), &one, utc(), 3).contains(&"night game".to_string()));

        let three: Vec<Session> = (1..4).map(|i| session("100", &format!("2026-01-0{i}T23:30:00+00:00"), 60.0, false)).collect();
        assert!(derived_tags(&game("100", "playing", None, None), &three, utc(), 3).contains(&"night game".to_string()));
    }

    #[test]
    fn derived_tags_weekend_game() {
        let s: Vec<Session> = [3, 4, 3].iter().map(|d| session("100", &format!("2026-01-0{d}T14:00:00+00:00"), 60.0, false)).collect();
        assert!(derived_tags(&game("100", "playing", None, None), &s, utc(), 3).contains(&"weekend game".to_string()));
    }

    #[test]
    fn derived_tags_comfort_replay() {
        let s = vec![session("100", "2026-02-01T10:00:00+00:00", 60.0, false)];
        assert!(derived_tags(&game("100", "playing", None, Some("2026-01-01")), &s, utc(), 3).contains(&"comfort replay".to_string()));
        assert!(!derived_tags(&game("100", "playing", None, Some("2026-03-01")), &s, utc(), 3).contains(&"comfort replay".to_string()));
        assert!(!derived_tags(&game("100", "playing", None, None), &s, utc(), 3).contains(&"comfort replay".to_string()));
    }

}
