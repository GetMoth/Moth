use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate};

use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_plural_with, tr_with, Lang};

/// A day counts toward a streak with at least 30 minutes of play (v20 §10.8).
pub const STREAK_DAY_HOURS: f64 = 0.5;
pub const COMEBACK_GAP_DAYS: i64 = 30;

/// Nights in a row up to today; today only counts once it has 30 minutes,
/// so the streak shown in the evening isn't broken before you've played.
pub fn current_streak(day_hours: &BTreeMap<NaiveDate, f64>, today: NaiveDate) -> u32 {
    let lit = |d: NaiveDate| day_hours.get(&d).copied().unwrap_or(0.0) >= STREAK_DAY_HOURS;
    let mut d = if lit(today) { today } else { today - Duration::days(1) };
    let mut n = 0;
    while lit(d) {
        n += 1;
        d -= Duration::days(1);
    }
    n
}

/// The longest run of streak days in the given days.
pub fn longest_streak(day_hours: &BTreeMap<NaiveDate, f64>) -> u32 {
    longest_streak_run(day_hours).map_or(0, |(n, _, _)| n)
}

/// The longest run with its first and last day; the earliest wins a tie.
pub fn longest_streak_run(day_hours: &BTreeMap<NaiveDate, f64>) -> Option<(u32, NaiveDate, NaiveDate)> {
    let mut best: Option<(u32, NaiveDate, NaiveDate)> = None;
    let mut run: Option<(u32, NaiveDate, NaiveDate)> = None;
    for (&d, &h) in day_hours {
        if h < STREAK_DAY_HOURS {
            run = None;
            continue;
        }
        run = Some(match run {
            Some((n, from, to)) if d - to == Duration::days(1) => (n + 1, from, d),
            _ => (1, d, d),
        });
        if let Some(r) = run {
            if best.is_none_or(|b| r.0 > b.0) {
                best = Some(r);
            }
        }
    }
    best
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Comeback {
    pub appid: String,
    pub gap_days: i64,
    pub back_on: NaiveDate,
}

/// Games picked back up after 30+ quiet days, biggest gap first (v20 `comebacks`).
pub fn comebacks(play_days: &BTreeMap<String, Vec<NaiveDate>>) -> Vec<Comeback> {
    let mut out: Vec<Comeback> = play_days
        .iter()
        .filter_map(|(appid, days)| {
            let mut days = days.clone();
            days.sort();
            days.dedup();
            days.windows(2)
                .map(|w| (w[1], (w[1] - w[0]).num_days()))
                .filter(|(_, gap)| *gap >= COMEBACK_GAP_DAYS)
                .max_by_key(|(_, gap)| *gap)
                .map(|(back_on, gap_days)| Comeback { appid: appid.clone(), gap_days, back_on })
        })
        .collect();
    out.sort_by_key(|c| std::cmp::Reverse(c.gap_days));
    out
}

/// Share of hours played between 21:00 and 03:59 (v20 `late`), from 24
/// hour-of-day buckets.
pub fn late_share(hours_by_hour: &[f64; 24]) -> f64 {
    let total: f64 = hours_by_hour.iter().sum();
    if total <= 0.0 {
        return 0.0;
    }
    [21, 22, 23, 0, 1, 2, 3].iter().map(|&h| hours_by_hour[h]).sum::<f64>() / total
}

#[derive(Debug, Clone, Default)]
pub struct TitleInput {
    pub finished: usize,
    pub goals_on: bool,
    pub longest_streak: u32,
    pub late_share: f64,
    /// Longest single sitting: (game name, hours).
    pub longest_sitting: Option<(String, f64)>,
    /// Most-played game: (name, share of the period's hours).
    pub top_game: Option<(String, f64)>,
    /// Biggest comeback: (game name, quiet days).
    pub comeback: Option<(String, i64)>,
    pub genre_count: usize,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Title {
    pub key: String,
    pub name: String,
    pub why: String,
}

fn title(key: &str, name: String, why: String) -> Title {
    Title { key: key.into(), name, why }
}

/// v20 `titlesOf`. "Streak keeper" needs goals and streaks switched on.
pub fn titles(lang: Lang, t: &TitleInput) -> Vec<Title> {
    let mut out = vec![];
    if t.finished >= 3 {
        out.push(title("finisher", tr(lang, "Finisher"), tr_plural(lang, t.finished as i64, "{} game finished", "{} games finished")));
    }
    if t.goals_on && t.longest_streak >= 7 {
        out.push(title("streak_keeper", tr(lang, "Streak keeper"), tr_plural(lang, i64::from(t.longest_streak), "{} day in a row", "{} days in a row")));
    }
    if t.late_share >= 0.4 {
        out.push(title("night_owl", tr(lang, "Night owl"), tr_with(lang, "{}% of your hours after 21:00", &[&(t.late_share * 100.0).round().to_string()])));
    }
    if let Some((game, hours)) = t.longest_sitting.as_ref().filter(|(_, h)| *h >= 4.0) {
        out.push(title("marathoner", tr(lang, "Marathoner"), tr_with(lang, "{} in one session of {}", &[&fh(*hours), game])));
    }
    if let Some((game, share)) = t.top_game.as_ref().filter(|(_, s)| *s >= 0.2) {
        out.push(title("devoted", tr(lang, "Devoted"), tr_with(lang, "{} took {}% of your year", &[game, &(share * 100.0).round().to_string()])));
    }
    if let Some((game, gap)) = &t.comeback {
        out.push(title("comeback", tr(lang, "Returned"), tr_plural_with(lang, *gap, "Back to {2} after {1} day", "Back to {2} after {1} days", &[game])));
    }
    if t.genre_count >= 4 {
        out.push(title("explorer", tr(lang, "Explorer"), tr_plural(lang, t.genre_count as i64, "{} genre this year", "{} genres this year")));
    }
    out
}

/// A month's games, most-played first: (name, hours).
pub struct MonthInput<'a> {
    pub games: &'a [(String, f64)],
    pub finished: usize,
}

/// v20 month chapter titles, first match wins.
pub fn month_title(lang: Lang, m: &MonthInput) -> String {
    period_title(lang, m, false)
}

/// The same titles for a year chapter in the all-time strip.
pub fn year_title(lang: Lang, m: &MonthInput) -> String {
    period_title(lang, m, true)
}

fn period_title(lang: Lang, m: &MonthInput, year: bool) -> String {
    let Some((top, top_hours)) = m.games.first() else { return tr(lang, if year { "A year with no play" } else { "A month with no play" }) };
    let total: f64 = m.games.iter().map(|(_, h)| h).sum();
    if total > 0.0 && top_hours / total >= 0.45 {
        tr_with(lang, "Top game: {}", &[top])
    } else if m.finished >= 2 {
        tr(lang, if year { "A year of finishes" } else { "A month of finishes" })
    } else if m.games.len() >= 6 {
        tr(lang, if year { "A year across many games" } else { "A month across many games" })
    } else {
        tr_with(lang, "Mostly {}", &[top])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn current_streak_waits_for_tonight_and_needs_half_an_hour() {
        let days = BTreeMap::from([(d("2026-09-24"), 1.0), (d("2026-09-25"), 0.6), (d("2026-09-26"), 0.2)]);
        assert_eq!(current_streak(&days, d("2026-09-26")), 2);
        let tonight = BTreeMap::from([(d("2026-09-25"), 1.0), (d("2026-09-26"), 0.5)]);
        assert_eq!(current_streak(&tonight, d("2026-09-26")), 2);
        assert_eq!(current_streak(&BTreeMap::from([(d("2026-09-24"), 1.0)]), d("2026-09-26")), 0);
    }

    #[test]
    fn longest_streak_breaks_on_short_or_missing_days() {
        let days = BTreeMap::from([
            (d("2026-01-01"), 1.0),
            (d("2026-01-02"), 1.0),
            (d("2026-01-03"), 0.1),
            (d("2026-01-04"), 1.0),
            (d("2026-01-05"), 1.0),
            (d("2026-01-06"), 1.0),
            (d("2026-01-08"), 1.0),
        ]);
        assert_eq!(longest_streak(&days), 3);
    }

    #[test]
    fn comebacks_need_thirty_quiet_days() {
        let play = BTreeMap::from([
            ("a".to_string(), vec![d("2026-01-01"), d("2026-03-01"), d("2026-03-02")]),
            ("b".to_string(), vec![d("2026-01-01"), d("2026-01-20")]),
        ]);
        let out = comebacks(&play);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].appid.as_str(), out[0].gap_days), ("a", 59));
    }

    #[test]
    fn late_share_counts_nine_pm_to_four_am() {
        let mut h = [0.0; 24];
        h[21] = 2.0;
        h[2] = 2.0;
        h[15] = 4.0;
        assert_eq!(late_share(&h), 0.5);
    }

    #[test]
    fn titles_follow_v20_thresholds_and_goals_gate_streaks() {
        let t = TitleInput {
            finished: 3,
            goals_on: false,
            longest_streak: 9,
            late_share: 0.59,
            longest_sitting: Some(("Elden Ring".into(), 4.5)),
            top_game: Some(("Hades".into(), 0.21)),
            comeback: Some(("Stardew Valley".into(), 98)),
            genre_count: 14,
        };
        let keys: Vec<String> = titles(Lang::English, &t).into_iter().map(|t| t.key).collect();
        assert_eq!(keys, ["finisher", "night_owl", "marathoner", "devoted", "comeback", "explorer"]);
        assert!(titles(Lang::English, &TitleInput { goals_on: true, ..t.clone() }).iter().any(|t| t.why == "9 days in a row"));
        assert_eq!(titles(Lang::English, &t)[1].why, "59% of your hours after 21:00");
    }

    #[test]
    fn month_titles_first_match_wins() {
        let g = |v: &[(&str, f64)]| v.iter().map(|(n, h)| (n.to_string(), *h)).collect::<Vec<_>>();
        assert_eq!(month_title(Lang::English, &MonthInput { games: &[], finished: 0 }), "A month with no play");
        assert_eq!(month_title(Lang::English, &MonthInput { games: &g(&[("Silksong", 50.0), ("Hades", 10.0)]), finished: 3 }), "Top game: Silksong");
        assert_eq!(month_title(Lang::English, &MonthInput { games: &g(&[("A", 4.0), ("B", 3.0), ("C", 3.0)]), finished: 2 }), "A month of finishes");
        let six = g(&[("A", 3.0), ("B", 3.0), ("C", 3.0), ("D", 3.0), ("E", 3.0), ("F", 3.0)]);
        assert_eq!(month_title(Lang::English, &MonthInput { games: &six, finished: 0 }), "A month across many games");
        assert_eq!(month_title(Lang::English, &MonthInput { games: &g(&[("A", 4.0), ("B", 3.0), ("C", 3.0)]), finished: 0 }), "Mostly A");
    }
}
