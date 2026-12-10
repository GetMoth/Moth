use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use super::TonightInput;
use crate::format::fh;
use crate::i18n::{day_phrase, tr, tr_plural, tr_with, DatePrep, Lang};
use crate::game_card::{BigStat, Tone};
use crate::goal::{self, GameGoal, GoalInput, GoalProgress, Length, Mode, Play, Verdict};
use crate::stats::WeekStart;

/// One goal the person made or confirmed, with the facts its maths needs.
#[derive(Debug, Clone)]
pub struct GoalIn {
    pub appid: String,
    pub name: String,
    pub goal: GameGoal,
    pub target: Option<NaiveDate>,
    /// The release the date follows ("Songs of the Path"), when it follows one.
    pub release_name: Option<String>,
    /// The raced length in hours; `None` when the game has no estimate for it.
    pub length_hours: Option<f64>,
    pub plays: Vec<Play>,
    /// Hours of a session running now on this game.
    pub live_hours: f64,
    pub first_in_queue: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GoalWeek {
    /// A short date under the bar; empty for bars that share their neighbour's label.
    pub label: String,
    /// 0.0 to 1.0 of the chart height.
    pub height: f64,
    pub now: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GoalSay {
    pub lead: String,
    pub rest: String,
    pub tone: Tone,
}

/// The goal shown in full.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GoalFull {
    pub appid: String,
    pub title: String,
    pub subtitle: String,
    /// Up to three big numbers: days until, hours to go, hours a week needed.
    pub stats: Vec<BigStat>,
    /// What the third number means in minutes a day, "about 19 min a day".
    pub need_note: Option<String>,
    pub fraction: f64,
    /// Where the player will be on the bar on the target date at their pace; `None` when they get there in time.
    pub pace_mark: Option<f64>,
    pub legend: Vec<String>,
    pub say: GoalSay,
    pub weeks: Vec<GoalWeek>,
    /// Height (0 to 1) of the dashed "needed" line.
    pub need_line: Option<f64>,
    pub weeks_note: String,
    pub first_in_queue: bool,
    pub live_note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GoalRow {
    pub appid: String,
    pub name: String,
    pub line: String,
    pub fraction: f64,
    pub tone: Tone,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GoalsView {
    pub full: Option<GoalFull>,
    pub others: Vec<GoalRow>,
}

fn length_name(lang: Lang, l: Length) -> String {
    match l {
        Length::Main => tr(lang, "main story"),
        Length::Extras => tr(lang, "main + extras"),
        Length::Complete => tr(lang, "everything"),
    }
}

fn mode_name(lang: Lang, m: Mode) -> String {
    match m {
        Mode::FinishRun => tr(lang, "Finish my run"),
        Mode::NewRun => tr(lang, "A new run"),
    }
}

fn progress_of(inp: &TonightInput, g: &GoalIn, length_hours: f64) -> GoalProgress {
    goal::progress(&GoalInput {
        mode: g.goal.mode,
        length_hours,
        start_day: g.goal.start_day,
        target_day: g.target,
        today: inp.today,
        week_start: if inp.week_starts_sunday { WeekStart::Sunday } else { WeekStart::Monday },
        sessions: &g.plays,
        live_hours: g.live_hours,
        recent_hours_per_week: inp.recent_hours_per_week,
    })
}

fn say_of(lang: Lang, p: &GoalProgress, g: &GoalIn, today: NaiveDate) -> GoalSay {
    let target = g.target;
    let when = target.map(|t| day_phrase(lang, t, today.year(), DatePrep::On)).unwrap_or_default();
    match &p.verdict {
        Verdict::Done => GoalSay { lead: tr(lang, "Goal reached."), rest: String::new(), tone: Tone::Good },
        // Waits for a release with no date yet: Moth checks every day, there is nothing to pick.
        Verdict::NoDate if g.release_name.is_some() => GoalSay { lead: tr(lang, "No date yet"), rest: String::new(), tone: Tone::Plain },
        Verdict::NoDate => GoalSay { lead: tr(lang, "No date set."), rest: tr(lang, "Pick a date or a release on the game to see the pace."), tone: Tone::Plain },
        Verdict::NoPace => GoalSay { lead: tr(lang, "Not enough play yet."), rest: tr_with(lang, "You'd need {} a week.", &[&fh(p.needed_per_week.unwrap_or(0.0))]), tone: Tone::Plain },
        Verdict::OnTrack { weeks_early } => {
            let lead = if *weeks_early > 0 { tr_with(lang, "On pace, {} early.", &[&tr_plural(lang, *weeks_early, "{} week", "{} weeks")]) } else { tr(lang, "On pace, just in time.") };
            let (pace, need) = (fh(p.pace_per_week), fh(p.needed_per_week.unwrap_or(0.0)));
            let rest = if p.pace_is_prior { tr_with(lang, "You've played {} a week lately; you need {}.", &[&pace, &need]) } else { tr_with(lang, "You've played {} a week this run; you need {}.", &[&pace, &need]) };
            GoalSay { lead, rest, tone: Tone::Good }
        }
        Verdict::Late { weeks_late, needed_per_week } => GoalSay {
            lead: tr_plural(lang, (*weeks_late).max(1), "{} week late", "{} weeks late"),
            rest: tr_with(lang, "at your pace of {} a week. Play {} a week from now to finish on {}.", &[&fh(p.pace_per_week), &fh(*needed_per_week), &when]),
            tone: Tone::Late,
        },
    }
}

fn weeks_of(lang: Lang, p: &GoalProgress) -> (Vec<GoalWeek>, Option<f64>) {
    let top = p.weeks.iter().map(|w| w.hours).chain(p.needed_per_week).fold(1.0_f64, f64::max) * 1.15;
    let last = p.weeks.len().saturating_sub(1);
    let weeks = p
        .weeks
        .iter()
        .enumerate()
        .map(|(i, w)| GoalWeek {
            label: if i == 0 || i == last || i % 3 == 0 { format!("{} {}", w.start.day(), crate::i18n::month_short(lang, w.start)) } else { String::new() },
            height: (w.hours / top).clamp(0.0, 1.0),
            now: i == last,
        })
        .collect();
    (weeks, p.needed_per_week.map(|n| (n / top).clamp(0.0, 1.0)))
}

fn full_of(inp: &TonightInput, g: &GoalIn, length_hours: f64, p: &GoalProgress) -> GoalFull {
    let (today, lang) = (inp.today, inp.lang);
    let title = if g.goal.mode == Mode::NewRun { tr_with(lang, "{}, new run", &[&g.name]) } else { g.name.clone() };
    let how = format!("{} · {}, {}", mode_name(lang, g.goal.mode), length_name(lang, g.goal.length), fh(length_hours));
    let subtitle = match (&g.release_name, g.target) {
        (Some(r), Some(t)) => format!("{} · {} · {how}", tr_with(lang, "before {}", &[r]), tr_with(lang, "out {}", &[&day_phrase(lang, t, today.year(), DatePrep::On)])),
        (None, Some(t)) => format!("{} · {how}", tr_with(lang, "by {}", &[&day_phrase(lang, t, today.year(), DatePrep::By)])),
        (Some(r), None) => format!("{} · {} · {how}", tr_with(lang, "before {}", &[r]), tr(lang, "no date yet")),
        (None, None) => format!("{} · {how}", tr(lang, "no date yet")),
    };
    let mut stats = vec![];
    if let Some(d) = p.days_left {
        stats.push(BigStat { label: if g.release_name.is_some() { tr(lang, "until it's out") } else { tr(lang, "until the date") }, value: d.abs().to_string(), tone: if d < 0 { Tone::Late } else { Tone::Plain } });
    }
    stats.push(BigStat { label: tr_with(lang, "to go of {}", &[&fh(length_hours)]), value: fh(p.to_go_hours), tone: Tone::Plain });
    if let Some(n) = p.needed_per_week.filter(|_| p.to_go_hours > 0.0) {
        stats.push(BigStat { label: tr(lang, "a week needed"), value: fh(n), tone: Tone::Good });
    }
    let need_note = p.needed_minutes_per_day.filter(|_| p.to_go_hours > 0.0).map(|m| tr_with(lang, "about {} min a day", &[&m.to_string()]));
    let pace_mark = match (&p.verdict, p.days_left) {
        (Verdict::Late { .. }, Some(d)) if length_hours > 0.0 => Some(((p.done_hours + p.pace_per_week * d.max(0) as f64 / 7.0) / length_hours).clamp(0.0, 1.0)),
        _ => None,
    };
    let mut legend = vec![tr_with(lang, "{} played this run · since {}", &[&fh(p.run_hours), &day_phrase(lang, g.goal.start_day, today.year(), DatePrep::Since)])];
    if let Some(f) = p.projected_finish.filter(|_| p.to_go_hours > 0.0 && p.pace_per_week > 0.0) {
        legend.push(tr_with(lang, "at your pace: {}", &[&crate::i18n::day_label(lang, f, today.year())]));
    }
    if let Some(t) = g.target {
        legend.push(if g.release_name.is_some() { tr_with(lang, "out {}", &[&day_phrase(lang, t, today.year(), DatePrep::On)]) } else { tr_with(lang, "by {}", &[&day_phrase(lang, t, today.year(), DatePrep::By)]) });
    }
    let (weeks, need_line) = weeks_of(lang, p);
    let weeks_note = match p.needed_per_week.filter(|_| p.to_go_hours > 0.0) {
        Some(n) => tr_with(lang, "Each week of this run. The dashed line is the {} a week you need.", &[&fh(n)]),
        None => tr(lang, "Each week of this run."),
    };
    GoalFull {
        appid: g.appid.clone(),
        title,
        subtitle,
        stats,
        need_note,
        fraction: p.fraction,
        pace_mark,
        legend,
        say: say_of(lang, p, g, today),
        weeks,
        need_line,
        weeks_note,
        first_in_queue: g.first_in_queue,
        live_note: (g.live_hours > 0.0).then(|| tr_with(lang, "+{} today", &[&fh(g.live_hours)])),
    }
}

fn row_of(inp: &TonightInput, g: &GoalIn, p: Option<&GoalProgress>) -> GoalRow {
    let (line, tone, fraction) = match p {
        None => (tr(inp.lang, "No estimate for this length yet"), Tone::Plain, 0.0),
        Some(p) => {
            let s = say_of(inp.lang, p, g, inp.today);
            let by = g.target.map(|t| format!("{} · ", crate::i18n::day_label(inp.lang, t, inp.today.year()))).unwrap_or_default();
            (format!("{by}{}", s.lead), s.tone, p.fraction)
        }
    };
    GoalRow { appid: g.appid.clone(), name: g.name.clone(), line, fraction, tone }
}

/// "Goal · 12 days" for a queued game whose goal has a date.
pub(super) fn goal_flag(inp: &TonightInput, appid: &str) -> Option<String> {
    let days = inp.goals.iter().find(|g| g.appid == appid)?.target.map(|t| (t - inp.today).num_days())?;
    Some(match days {
        d if d < 0 => tr_plural(inp.lang, -d, "Goal · {} day late", "Goal · {} days late"),
        0 => tr(inp.lang, "Goal · today"),
        d => tr_plural(inp.lang, d, "Goal · {} day", "Goal · {} days"),
    })
}

/// Tonight's goals: the nearest deadline in full, the rest as rows. Goals with no date come last.
pub(super) fn goals_view(inp: &TonightInput) -> GoalsView {
    let mut order: Vec<&GoalIn> = inp.goals.iter().collect();
    order.sort_by(|a, b| (a.target.is_none(), a.target, &a.name).cmp(&(b.target.is_none(), b.target, &b.name)));
    let mut full = None;
    let mut others = vec![];
    for g in order {
        let p = g.length_hours.map(|h| (h, progress_of(inp, g, h)));
        match (full.is_none(), &p) {
            (true, Some((h, p))) => full = Some(full_of(inp, g, *h, p)),
            _ => others.push(row_of(inp, g, p.as_ref().map(|(_, p)| p))),
        }
    }
    GoalsView { full, others }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn goal(appid: &str, target: Option<&str>, hours: Option<f64>) -> GoalIn {
        GoalIn {
            appid: appid.into(),
            name: appid.to_uppercase(),
            goal: GameGoal { mode: Mode::FinishRun, length: Length::Main, start_day: day("2026-10-01") },
            target: target.map(day),
            release_name: None,
            length_hours: hours,
            plays: vec![Play { day: day("2026-10-05"), hours: 10.0 }],
            live_hours: 0.0,
            first_in_queue: false,
        }
    }

    fn input(goals: Vec<GoalIn>) -> TonightInput {
        let mut inp = crate::fixture_scenes::tonight_base();
        inp.today = day("2026-11-09");
        inp.goals = goals;
        inp
    }

    #[test]
    fn the_nearest_deadline_is_shown_in_full_and_dateless_goals_come_last() {
        let v = goals_view(&input(vec![goal("c", None, Some(20.0)), goal("b", Some("2027-01-01"), Some(20.0)), goal("a", Some("2026-12-01"), Some(20.0))]));
        assert_eq!(v.full.unwrap().appid, "a");
        assert_eq!(v.others.iter().map(|r| r.appid.as_str()).collect::<Vec<_>>(), ["b", "c"]);
    }

    #[test]
    fn a_dateless_goal_beside_a_dated_one_is_a_row_that_says_no_date_set() {
        let v = goals_view(&input(vec![goal("a", Some("2026-12-01"), Some(20.0)), goal("de", None, Some(24.0))]));
        let row = v.others.iter().find(|r| r.appid == "de").unwrap();
        assert!(row.line.starts_with("No date set."), "{}", row.line);
        assert_eq!(row.tone, Tone::Plain);
    }

    #[test]
    fn a_goal_without_an_estimate_is_a_row_not_the_full_panel() {
        let v = goals_view(&input(vec![goal("a", Some("2026-12-01"), None)]));
        assert!(v.full.is_none());
        assert_eq!(v.others.len(), 1);
    }

    #[test]
    fn a_late_goal_says_how_many_weeks_and_what_to_play() {
        let v = goals_view(&input(vec![goal("a", Some("2026-11-20"), Some(60.0))]));
        let f = v.full.unwrap();
        assert_eq!(f.say.tone, Tone::Late);
        assert!(f.say.lead.contains("late"), "{}", f.say.lead);
        assert!(f.pace_mark.is_some());
        assert!(f.need_note.unwrap().ends_with("min a day"));
    }

    #[test]
    fn a_queued_game_with_a_dated_goal_gets_a_flag() {
        let inp = input(vec![goal("a", Some("2026-11-21"), Some(20.0)), goal("b", None, Some(20.0))]);
        assert_eq!(goal_flag(&inp, "a").as_deref(), Some("Goal · 12 days"));
        assert_eq!(goal_flag(&inp, "b"), None);
        assert_eq!(goal_flag(&inp, "zzz"), None);
    }

    #[test]
    fn a_goal_waiting_for_a_release_with_no_date_says_no_date_yet_and_is_neither_late_nor_due() {
        let mut g = goal("a", None, Some(60.0));
        g.release_name = Some("Songs of the Past".into());
        let inp = input(vec![g]);
        let f = goals_view(&inp).full.unwrap();
        assert_eq!((f.say.lead.as_str(), f.say.tone), ("No date yet", Tone::Plain));
        assert!(f.subtitle.starts_with("before Songs of the Past · no date yet · "), "{}", f.subtitle);
        assert!(f.pace_mark.is_none() && f.stats.iter().all(|s| s.tone != Tone::Late));
        assert_eq!(goal_flag(&inp, "a"), None, "no Goal · days flag in Up next");
    }

    #[test]
    fn a_running_session_shows_as_tonights_hours() {
        let mut g = goal("a", Some("2027-03-01"), Some(60.0));
        g.live_hours = 1.5;
        let f = goals_view(&input(vec![g])).full.unwrap();
        assert_eq!(f.live_note.as_deref(), Some("+1.5h today"));
    }
}
