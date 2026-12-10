//! Pace maths for a game goal ("beat it before it's out"). Pure: sessions, hours and dates come in
//! as arguments, nothing is read from a clock or a store.

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::stats::WeekStart;

/// Days of play a goal needs before its own pace is trusted over the player's recent weeks.
pub const OWN_PACE_AFTER_DAYS: i64 = 7;
/// Weeks of the run drawn against the needed line.
pub const MAX_BARS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Everything already played counts toward the length.
    FinishRun,
    /// Only play since the goal started counts.
    NewRun,
}

/// Which length of the game the goal races.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Length {
    #[default]
    Main,
    Extras,
    Complete,
}

impl Length {
    pub fn key(self) -> &'static str {
        match self {
            Length::Main => "main",
            Length::Extras => "extras",
            Length::Complete => "complete",
        }
    }

    pub fn from_key(key: &str) -> Option<Length> {
        [Length::Main, Length::Extras, Length::Complete].into_iter().find(|l| l.key() == key)
    }
}

/// A goal as stored in `Prefs.game_goals`: one JSON body per game. The target date is not here; it stays in
/// `Prefs.plan_due` / `plan_due_release`, so a goal with no date is a body and no due row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameGoal {
    pub mode: Mode,
    pub length: Length,
    pub start_day: NaiveDate,
}

impl GameGoal {
    pub fn to_body(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn from_body(body: &str) -> Option<GameGoal> {
        serde_json::from_str(body).ok()
    }
}

/// The goal a game has: its stored one, or, for a game that only has an old Finish by date, a run of the main
/// length started on `today`.
pub fn goal_of(prefs: &crate::prefs::Prefs, members: &[String], today: NaiveDate) -> Option<GameGoal> {
    if let Some(g) = crate::library_ops::held(&prefs.game_goals, members).and_then(|b| GameGoal::from_body(b)) {
        return Some(g);
    }
    crate::library_ops::held(&prefs.plan_due, members).is_some().then_some(GameGoal { mode: Mode::FinishRun, length: Length::Main, start_day: today })
}

/// One session of the goal's game.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Play {
    pub day: NaiveDate,
    pub hours: f64,
}

pub struct GoalInput<'a> {
    pub mode: Mode,
    /// The length being raced, in hours (main, + extras or all).
    pub length_hours: f64,
    pub start_day: NaiveDate,
    pub target_day: Option<NaiveDate>,
    pub today: NaiveDate,
    pub week_start: WeekStart,
    /// Every session of the game.
    pub sessions: &'a [Play],
    /// Hours of a session running now, not yet in `sessions`.
    pub live_hours: f64,
    /// Hours a week the player averaged over the four weeks before the goal started or today
    /// (all games), used until the goal has a pace of its own.
    pub recent_hours_per_week: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Done,
    NoDate,
    /// Finishes this many whole weeks before the target at the current pace.
    OnTrack { weeks_early: i64 },
    /// Finishes this many whole weeks after it; `needed_per_week` is what makes it.
    Late { weeks_late: i64, needed_per_week: f64 },
    /// No pace to project from yet.
    NoPace,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WeekBar {
    pub start: NaiveDate,
    pub hours: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GoalProgress {
    pub length_hours: f64,
    /// Hours counted toward the length (includes a running session).
    pub done_hours: f64,
    pub to_go_hours: f64,
    /// 0.0 to 1.0.
    pub fraction: f64,
    pub days_left: Option<i64>,
    pub needed_per_week: Option<f64>,
    pub needed_minutes_per_day: Option<u32>,
    pub pace_per_week: f64,
    /// The pace is the player's recent weeks, because the goal is too young.
    pub pace_is_prior: bool,
    pub projected_finish: Option<NaiveDate>,
    /// Hours and sessions since the goal started (a running session counts as hours).
    pub run_hours: f64,
    pub run_sessions: u32,
    pub this_week_hours: f64,
    pub weeks: Vec<WeekBar>,
    pub verdict: Verdict,
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn hours_in(sessions: &[Play], from: NaiveDate, to: NaiveDate) -> f64 {
    sessions.iter().filter(|s| s.day >= from && s.day <= to).map(|s| s.hours).sum()
}

pub fn progress(i: &GoalInput) -> GoalProgress {
    let length = i.length_hours.max(0.0);
    let live = i.live_hours.max(0.0);
    let since_start: Vec<&Play> = i.sessions.iter().filter(|s| s.day >= i.start_day && s.day <= i.today).collect();
    let run_hours = since_start.iter().map(|s| s.hours).sum::<f64>() + live;
    let total: f64 = i.sessions.iter().map(|s| s.hours).sum::<f64>() + live;
    let done = match i.mode {
        Mode::FinishRun => total,
        Mode::NewRun => run_hours,
    }
    .min(length.max(total));
    let to_go = (length - done).max(0.0);
    let fraction = if length > 0.0 { (done / length).clamp(0.0, 1.0) } else { 0.0 };

    let days_left = i.target_day.map(|t| (t - i.today).num_days());
    let weeks_left = days_left.map(|d| (d.max(0) as f64) / 7.0);
    let needed_per_week = match (weeks_left, to_go > 0.0) {
        (Some(w), true) => Some(if w > 0.0 { to_go / w } else { to_go }),
        _ => None,
    };
    let needed_minutes_per_day = needed_per_week.map(|w| (w / 7.0 * 60.0).round() as u32);

    let age_days = (i.today - i.start_day).num_days().max(0);
    let pace_is_prior = age_days < OWN_PACE_AFTER_DAYS;
    let pace = if pace_is_prior { i.recent_hours_per_week.max(0.0) } else { run_hours / (age_days as f64 / 7.0) };

    let projected_finish = if to_go <= 0.0 {
        Some(i.today)
    } else if pace > 0.0 {
        i.today.checked_add_signed(Duration::days((to_go / pace * 7.0).ceil().min(36_500.0) as i64))
    } else {
        None
    };

    let this_week_start = i.week_start.week_start_of(i.today);
    let this_week_hours = hours_in(i.sessions, this_week_start, i.today) + live;

    let first_week = i.week_start.week_start_of(i.start_day);
    let mut weeks = Vec::new();
    let mut at = this_week_start;
    while at >= first_week && weeks.len() < MAX_BARS {
        let end = (at + Duration::days(6)).min(i.today);
        let from = at.max(i.start_day);
        let mut hours = hours_in(i.sessions, from, end);
        if at == this_week_start {
            hours += live;
        }
        weeks.push(WeekBar { start: at, hours: round2(hours) });
        at -= Duration::days(7);
    }
    weeks.reverse();

    let verdict = if to_go <= 0.0 {
        Verdict::Done
    } else if i.target_day.is_none() {
        Verdict::NoDate
    } else if let (Some(finish), Some(target)) = (projected_finish, i.target_day) {
        let gap = (target - finish).num_days();
        if gap >= 0 {
            Verdict::OnTrack { weeks_early: gap / 7 }
        } else {
            Verdict::Late { weeks_late: ((-gap) as f64 / 7.0).ceil() as i64, needed_per_week: round2(needed_per_week.unwrap_or(0.0)) }
        }
    } else {
        Verdict::NoPace
    };

    GoalProgress {
        length_hours: round2(length),
        done_hours: round2(done),
        to_go_hours: round2(to_go),
        fraction,
        days_left,
        needed_per_week: needed_per_week.map(round2),
        needed_minutes_per_day,
        pace_per_week: round2(pace),
        pace_is_prior,
        projected_finish,
        run_hours: round2(run_hours),
        run_sessions: since_start.len() as u32,
        this_week_hours: round2(this_week_hours),
        weeks,
        verdict,
    }
}

pub fn effective_length([main, extras, full]: [Option<f64>; 3], length: Length) -> Length {
    match length {
        Length::Complete if full.is_some() => Length::Complete,
        Length::Complete | Length::Extras if extras.is_some() => Length::Extras,
        Length::Complete | Length::Extras if main.is_some() => Length::Main,
        other => other,
    }
}

pub fn saved_length_hours(lengths: [Option<f64>; 3], length: Length) -> Option<f64> {
    let [main, extras, full] = lengths;
    match effective_length(lengths, length) {
        Length::Main => main,
        Length::Extras => extras,
        Length::Complete => full,
    }
}

#[cfg(test)]
mod stored_tests {
    use super::*;
    use crate::prefs::Prefs;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn a_goal_round_trips_through_its_body() {
        let g = GameGoal { mode: Mode::NewRun, length: Length::Extras, start_day: day("2026-11-09") };
        assert_eq!(GameGoal::from_body(&g.to_body()), Some(g));
        assert_eq!(GameGoal::from_body("nonsense"), None);
    }

    #[test]
    fn an_old_finish_by_date_reads_as_a_main_length_run_started_today() {
        let mut p = Prefs::default();
        p.plan_due.insert("1".into(), "2026-12-01".into());
        let g = goal_of(&p, &["1".to_string()], day("2026-11-09")).unwrap();
        assert_eq!((g.mode, g.length, g.start_day), (Mode::FinishRun, Length::Main, day("2026-11-09")));
        assert!(goal_of(&p, &["2".to_string()], day("2026-11-09")).is_none());
        p.game_goals.insert("2".into(), g.to_body());
        assert!(goal_of(&p, &["2".to_string()], day("2026-11-09")).is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn input<'a>(sessions: &'a [Play]) -> GoalInput<'a> {
        GoalInput {
            mode: Mode::FinishRun,
            length_hours: 52.0,
            start_day: d("2026-10-01"),
            target_day: Some(d("2026-12-01")),
            today: d("2026-11-09"),
            week_start: WeekStart::Monday,
            sessions,
            live_hours: 0.0,
            recent_hours_per_week: 5.0,
        }
    }

    fn play(day: &str, hours: f64) -> Play {
        Play { day: d(day), hours }
    }

    #[test]
    fn hours_to_go_and_what_a_week_needs() {
        let s = [play("2026-10-02", 10.0), play("2026-10-20", 12.0)];
        let p = progress(&input(&s));
        assert_eq!((p.done_hours, p.to_go_hours, p.days_left), (22.0, 30.0, Some(22)));
        let need = p.needed_per_week.unwrap();
        assert!((need - 30.0 / (22.0 / 7.0)).abs() < 0.01);
        assert_eq!(p.needed_minutes_per_day, Some((need / 7.0 * 60.0).round() as u32));
    }

    #[test]
    fn a_new_run_counts_only_play_since_the_start() {
        let s = [play("2026-09-01", 40.0), play("2026-10-05", 6.0)];
        let mut i = input(&s);
        i.mode = Mode::NewRun;
        let p = progress(&i);
        assert_eq!((p.done_hours, p.run_hours, p.run_sessions), (6.0, 6.0, 1));
        i.mode = Mode::FinishRun;
        assert_eq!(progress(&i).done_hours, 46.0);
    }

    #[test]
    fn a_young_goal_uses_the_recent_weeks_and_says_so() {
        let s = [play("2026-11-08", 2.0)];
        let mut i = input(&s);
        i.start_day = d("2026-11-07");
        let p = progress(&i);
        assert!(p.pace_is_prior);
        assert_eq!(p.pace_per_week, 5.0);
    }

    #[test]
    fn an_old_goal_uses_its_own_pace_and_is_late_or_on_track() {
        let s = [play("2026-10-02", 7.0), play("2026-10-20", 7.0)];
        let mut i = input(&s);
        i.mode = Mode::NewRun;
        let p = progress(&i);
        assert!(!p.pace_is_prior);
        assert!((p.pace_per_week - 14.0 / (39.0 / 7.0)).abs() < 0.01);
        assert!(matches!(p.verdict, Verdict::Late { .. }));
        let mut easy = input(&s);
        easy.length_hours = 20.0;
        easy.mode = Mode::NewRun;
        assert!(matches!(progress(&easy).verdict, Verdict::OnTrack { .. }));
    }

    #[test]
    fn no_date_finished_and_no_pace() {
        let s = [play("2026-10-02", 10.0)];
        let mut i = input(&s);
        i.target_day = None;
        assert_eq!(progress(&i).verdict, Verdict::NoDate);
        i.length_hours = 5.0;
        assert_eq!(progress(&i).verdict, Verdict::Done);
        let mut none = input(&[]);
        none.start_day = d("2026-11-08");
        none.recent_hours_per_week = 0.0;
        assert_eq!(progress(&none).verdict, Verdict::NoPace);
    }

    #[test]
    fn a_live_session_grows_the_bar_and_this_week() {
        let s = [play("2026-11-09", 1.0)];
        let mut i = input(&s);
        i.live_hours = 2.1;
        let p = progress(&i);
        assert_eq!(p.this_week_hours, 3.1);
        assert_eq!(p.done_hours, 3.1);
        assert_eq!(p.weeks.last().unwrap().hours, 3.1);
    }

    #[test]
    fn weeks_run_from_the_goal_start_oldest_first_and_stop_at_the_cap() {
        let s = [play("2026-10-02", 3.0), play("2026-11-03", 4.0)];
        let p = progress(&input(&s));
        assert_eq!(p.weeks.first().unwrap().start, d("2026-09-28"));
        assert_eq!(p.weeks.last().unwrap().start, d("2026-11-09"));
        assert_eq!(p.weeks.iter().find(|w| w.start == d("2026-11-02")).unwrap().hours, 4.0);
        let mut old = input(&s);
        old.start_day = d("2025-01-01");
        assert_eq!(progress(&old).weeks.len(), MAX_BARS);
    }
}

#[cfg(test)]
mod saved_length_tests {
    use super::*;

    #[test]
    fn a_saved_goal_without_its_length_races_the_next_shorter_one() {
        let only_main = [Some(40.0), None, None];
        assert_eq!(saved_length_hours(only_main, Length::Complete), Some(40.0));
        assert_eq!(saved_length_hours(only_main, Length::Extras), Some(40.0));
        assert_eq!(saved_length_hours([Some(10.0), Some(15.0), None], Length::Complete), Some(15.0));
        assert_eq!(saved_length_hours([None, None, None], Length::Complete), None);
        assert_eq!(effective_length(only_main, Length::Extras), Length::Main);
        assert_eq!(effective_length([Some(10.0), Some(15.0), None], Length::Complete), Length::Extras);
        assert_eq!(effective_length([None, None, None], Length::Complete), Length::Complete);
    }
}
