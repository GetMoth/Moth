use std::collections::HashMap;

use chrono::{DateTime, FixedOffset, NaiveDate, TimeZone, Utc};

#[derive(Debug, Clone)]
pub struct Session {
    pub appid: String,
    pub start: DateTime<FixedOffset>,
    pub end: Option<DateTime<FixedOffset>>,
    pub minutes: f64,
    pub flagged: bool,
}

impl Session {
    /// The same instants written at the offsets `tz` had then, so `start.date_naive()` is the
    /// person's own day. Stored stamps carry whatever offset the writer had (the watcher writes UTC).
    pub fn in_zone<Tz: TimeZone>(mut self, tz: &Tz) -> Session {
        self.start = self.start.with_timezone(tz).fixed_offset();
        self.end = self.end.map(|e| e.with_timezone(tz).fixed_offset());
        self
    }
}

/// How one game came to be in a snapshot: when the store was read, and whether the snapshot books its minutes as a reading (the read carried them, or Moth counts the game as unplayed: a measured 0). A game with no entry in `Snapshot::reads` was measured at an unknown time (a row from before step 13).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GameRead {
    pub at: Option<DateTime<Utc>>,
    pub measured: bool,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub at: NaiveDate,
    pub total_minutes: i64,
    /// Every game the stores read that day named, with the minutes the app has for it; `read` says which are readings.
    pub games: HashMap<String, i64>,
    pub reads: HashMap<String, GameRead>,
}

impl Snapshot {
    pub fn read(&self, appid: &str) -> GameRead {
        self.reads.get(appid).copied().unwrap_or(GameRead { at: None, measured: true })
    }
}

#[derive(Debug, Clone, Default)]
pub struct Game {
    pub appid: String,
    pub name: String,
    pub played_hours: f64,
    pub target_hours: Option<f64>,
    pub state: Option<String>,
    pub completed_at: Option<String>,
    pub finished_before_moth: bool,
    pub started: bool,
    pub manual_time: bool,
    pub genres: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AchievementPoint {
    pub at: NaiveDate,
    pub unlocked: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Achievements {
    pub total: Option<i64>,
    pub unlocked: Option<i64>,
    pub history: Vec<AchievementPoint>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dateutil::{parse_date, parse_dt, test_zone::Europe};

    fn session(start: &str) -> Session {
        Session { appid: "1".into(), start: parse_dt(start), end: None, minutes: 60.0, flagged: false }
    }

    fn day(start: &str, tz: &impl TimeZone) -> NaiveDate {
        session(start).in_zone(tz).start.date_naive()
    }

    #[test]
    fn a_watcher_session_in_utc_minus_5_belongs_to_the_evening_it_was_played() {
        let tz = FixedOffset::west_opt(5 * 3600).unwrap();
        assert_eq!(session("2026-10-17T02:00:00+00:00").start.date_naive(), parse_date("2026-10-17"));
        assert_eq!(day("2026-10-17T02:00:00+00:00", &tz), parse_date("2026-10-16"));
    }

    #[test]
    fn a_watcher_session_in_utc_plus_13_belongs_to_the_next_morning() {
        let tz = FixedOffset::east_opt(13 * 3600).unwrap();
        assert_eq!(day("2026-10-16T20:00:00+00:00", &tz), parse_date("2026-10-17"));
    }

    #[test]
    fn the_midnight_boundary_is_local_midnight() {
        let tz = FixedOffset::west_opt(5 * 3600).unwrap();
        assert_eq!(day("2026-10-17T04:59:59+00:00", &tz), parse_date("2026-10-16"));
        assert_eq!(day("2026-10-17T05:00:00+00:00", &tz), parse_date("2026-10-17"));
    }

    #[test]
    fn the_offset_in_force_at_each_session_decides_its_day_across_a_clock_change() {
        assert_eq!(day("2026-10-24T22:30:00+00:00", &Europe), parse_date("2026-10-25"), "still summer time: 00:30");
        assert_eq!(day("2026-10-25T22:30:00+00:00", &Europe), parse_date("2026-10-25"), "winter time: 23:30");
        assert_eq!(day("2026-10-25T23:30:00+00:00", &Europe), parse_date("2026-10-26"), "winter time: 00:30");
        assert_eq!(day("2026-03-28T23:30:00+00:00", &Europe), parse_date("2026-03-29"), "winter time: 00:30");
    }

    #[test]
    fn the_end_moves_with_the_start_and_the_instants_do_not_change() {
        let mut s = session("2026-10-17T02:00:00+00:00");
        s.end = Some(parse_dt("2026-10-17T03:00:00+00:00"));
        let moved = s.clone().in_zone(&FixedOffset::west_opt(5 * 3600).unwrap());
        assert_eq!(moved.start, s.start);
        assert_eq!(moved.end, s.end);
        assert_eq!(moved.end.unwrap().to_rfc3339(), "2026-10-16T22:00:00-05:00");
    }
}
