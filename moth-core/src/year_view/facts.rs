use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Duration, NaiveDate, Timelike};

use super::{YearGame, YearInput, YearSession, YearWindow};
use super::dates::month_full_n;
use crate::i18n::{tr, tr_with, Lang};
use crate::tonight_view::TextPart;

pub const SOURCE_IMPORTED: &str = "imported";


pub(crate) fn plain(text: impl Into<String>) -> TextPart {
    TextPart { text: text.into(), mono: false }
}

pub(crate) fn mono(text: impl Into<String>) -> TextPart {
    TextPart { text: text.into(), mono: true }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Span {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

impl Span {
    pub fn contains(&self, d: NaiveDate) -> bool {
        d >= self.from && d <= self.to
    }
}

pub(crate) fn hours_of(s: &YearSession) -> f64 {
    s.minutes / 60.0
}

pub(crate) fn first_of_month(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap()
}

pub(crate) fn last_of_month(d: NaiveDate) -> NaiveDate {
    shift_months(first_of_month(d), 1) - Duration::days(1)
}

/// The first of the month `n` months from `d`'s month.
pub(crate) fn shift_months(d: NaiveDate, n: i32) -> NaiveDate {
    let index = i64::from(d.year()) * 12 + i64::from(d.month0()) + i64::from(n);
    let year = i32::try_from(index.div_euclid(12)).unwrap_or(d.year());
    NaiveDate::from_ymd_opt(year, index.rem_euclid(12) as u32 + 1, 1).unwrap_or_else(|| first_of_month(d))
}

pub(crate) const MAX_MONTH_OFFSET: i32 = 1200;

/// The same month and day in another year; 29 Feb lands on 28 Feb.
pub(crate) fn same_day_in_year(d: NaiveDate, year: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, d.month(), d.day()).or_else(|| NaiveDate::from_ymd_opt(year, d.month(), d.day() - 1)).unwrap()
}

pub(crate) fn per_day(sessions: &[&YearSession]) -> BTreeMap<NaiveDate, f64> {
    let mut out = BTreeMap::new();
    for s in sessions {
        *out.entry(s.start.date()).or_insert(0.0) += hours_of(s);
    }
    out
}

/// Hours per game, most played first.
pub(crate) fn per_game(sessions: &[&YearSession]) -> Vec<(String, f64)> {
    let mut by: HashMap<&str, f64> = HashMap::new();
    for s in sessions {
        *by.entry(s.appid.as_str()).or_insert(0.0) += hours_of(s);
    }
    let mut out: Vec<(String, f64)> = by.into_iter().map(|(a, h)| (a.to_string(), h)).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// Play spread over the wall-clock hours it covered, so a 3-hour sitting from
/// 21:00 lights 21, 22 and 23 rather than only 21.
pub(crate) fn hour_buckets(sessions: &[&YearSession]) -> [f64; 24] {
    let mut out = [0.0; 24];
    for s in sessions {
        let mut cursor = s.start;
        let mut left = s.minutes * 60.0;
        for _ in 0..72 {
            if left <= 0.0 {
                break;
            }
            let into_hour = (cursor.minute() * 60 + cursor.second()) as f64;
            let take = left.min(3600.0 - into_hour);
            out[cursor.hour() as usize] += take / 3600.0;
            cursor += Duration::seconds(take.ceil() as i64);
            left -= take;
        }
    }
    out
}

pub(crate) struct WindowFacts<'a> {
    pub span: Span,
    pub sessions: Vec<&'a YearSession>,
    /// Everything the window counts; in the all-time window this includes hours from before Moth.
    pub hours: f64,
    /// Hours of the dated sessions alone.
    pub dated_hours: f64,
    /// All-time window only: hours per game that no dated session accounts for, already inside `hours` and `game_hours`.
    pub pre_moth: Vec<(String, f64)>,
    pub day_hours: BTreeMap<NaiveDate, f64>,
    pub game_hours: Vec<(String, f64)>,
    pub hour_buckets: [f64; 24],
    pub finished: Vec<&'a YearGame>,
}

pub(crate) struct Ctx<'a> {
    pub input: &'a YearInput,
    /// Dated play only: imported rows end at import time, so they have no real day or hour.
    pub sessions: Vec<&'a YearSession>,
    pub first_day: Option<NaiveDate>,
    games: HashMap<&'a str, &'a YearGame>,
}

impl<'a> Ctx<'a> {
    pub fn new(input: &'a YearInput) -> Self {
        let sessions: Vec<&YearSession> = input.sessions.iter().filter(|s| s.source.as_deref() != Some(SOURCE_IMPORTED) && s.minutes > 0.0).collect();
        let first_day = sessions.iter().map(|s| s.start.date()).min();
        let games = input.games.iter().map(|g| (g.appid.as_str(), g)).collect();
        Ctx { input, sessions, first_day, games }
    }

    pub fn lang(&self) -> Lang {
        self.input.lang
    }

    pub fn today(&self) -> NaiveDate {
        self.input.today
    }

    pub fn game(&self, appid: &str) -> Option<&'a YearGame> {
        self.games.get(appid).copied()
    }

    pub fn name(&self, appid: &str) -> String {
        self.game(appid).map_or_else(|| appid.to_string(), |g| g.name.clone())
    }

    pub fn year_span(&self) -> Span {
        Span { from: NaiveDate::from_ymd_opt(self.today().year(), 1, 1).unwrap(), to: self.today() }
    }

    pub fn window_month_start(&self) -> NaiveDate {
        shift_months(first_of_month(self.today()), self.input.query.month.clamp(-MAX_MONTH_OFFSET, 0))
    }

    pub fn window_span(&self) -> Span {
        match self.input.query.window {
            YearWindow::Year => self.year_span(),
            YearWindow::Month => {
                let from = self.window_month_start();
                Span { from, to: last_of_month(from).min(self.today()) }
            }
            YearWindow::All => Span { from: self.first_day.map_or(self.year_span().from, |d| d.min(self.year_span().from)), to: self.today() },
        }
    }

    /// How the tabs name the period they show: "this year", "this month", or "in August" when paged back.
    pub fn period_phrase(&self) -> String {
        if self.input.query.window != YearWindow::Month || self.input.query.month == 0 {
            return self.period_name();
        }
        let lang = self.lang();
        let m = self.window_month_start();
        let year = (m.year() != self.today().year()).then_some(m.year());
        if let Some(phrase) = crate::i18n::in_month(lang, m.month(), year) {
            return phrase;
        }
        let name = month_full_n(lang, m.month());
        match year {
            None => tr_with(lang, "in {}", &[&name]),
            Some(y) => tr_with(lang, "in {} {}", &[&name, &y.to_string()]),
        }
    }

    /// The period without its "in": "this year", "this month", "August" or "August 2025".
    pub fn period_name(&self) -> String {
        let lang = self.lang();
        if self.input.query.window != YearWindow::Month {
            return tr(lang, "this year");
        }
        if self.input.query.month == 0 {
            return tr(lang, "this month");
        }
        let m = self.window_month_start();
        let name = month_full_n(lang, m.month());
        if m.year() == self.today().year() { name } else { format!("{name} {}", m.year()) }
    }

    pub fn prev_month_available(&self) -> bool {
        self.first_day.is_some_and(|d| d < self.window_month_start())
    }

    pub fn has_last_year(&self) -> bool {
        self.sessions.iter().any(|s| s.start.date().year() < self.today().year())
    }

    pub fn watching_note(&self) -> Option<String> {
        let first = self.first_day?;
        (first > self.year_span().from).then(|| tr_with(self.lang(), "Moth has been recording since {}.", &[&crate::i18n::day_phrase(self.lang(), first, self.today().year(), crate::i18n::DatePrep::Since)]))
    }

    pub fn sessions_in(&self, span: Span) -> Vec<&'a YearSession> {
        self.sessions.iter().copied().filter(|s| span.contains(s.start.date())).collect()
    }

    /// A finish that happened after setup, within `span`.
    pub fn finished_in(&self, span: Span) -> Vec<&'a YearGame> {
        let after = self.input.tracking_since;
        let mut out: Vec<&YearGame> =
            self.input.games.iter().filter(|g| !g.finished_before_moth && g.finished_on.is_some_and(|d| span.contains(d) && after.is_none_or(|t| d > t))).collect();
        out.sort_by_key(|g| (g.finished_on, g.appid.clone()));
        out
    }

    pub fn window_facts(&self, span: Span) -> WindowFacts<'a> {
        let sessions = self.sessions_in(span);
        let hours = sessions.iter().map(|s| hours_of(s)).sum();
        WindowFacts {
            span,
            hours,
            dated_hours: hours,
            pre_moth: vec![],
            day_hours: per_day(&sessions),
            game_hours: per_game(&sessions),
            hour_buckets: hour_buckets(&sessions),
            finished: self.finished_in(span),
            sessions,
        }
    }

    /// The whole library over `span`: dated play plus every game's hours from before Moth, and every
    /// finish since setup whatever its day.
    pub fn library_facts(&self, span: Span) -> WindowFacts<'a> {
        let mut w = self.window_facts(span);
        w.finished = self.finished_in(Span { from: NaiveDate::MIN, to: span.to });
        let mut by: HashMap<String, f64> = w.game_hours.iter().cloned().collect();
        let pre = self.pre_moth_hours();
        for (a, h) in &pre {
            *by.entry(a.to_string()).or_insert(0.0) += h;
        }
        w.game_hours = by.into_iter().collect();
        w.game_hours.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        w.hours += pre.iter().map(|(_, h)| h).sum::<f64>();
        w.pre_moth = pre.into_iter().map(|(a, h)| (a.to_string(), h)).collect();
        w.pre_moth.sort_by(|a, b| a.0.cmp(&b.0));
        w
    }

    /// Lifetime hours per game that no dated session accounts for.
    pub fn pre_moth_hours(&self) -> Vec<(&'a str, f64)> {
        let mut recorded: HashMap<&str, f64> = HashMap::new();
        for s in &self.sessions {
            *recorded.entry(s.appid.as_str()).or_insert(0.0) += hours_of(s);
        }
        self.input.games.iter().map(|g| (g.appid.as_str(), (g.lifetime_hours - recorded.get(g.appid.as_str()).copied().unwrap_or(0.0)).max(0.0))).filter(|(_, h)| *h > 0.0).collect()
    }

    pub fn hours_between(&self, span: Span) -> f64 {
        self.sessions.iter().filter(|s| span.contains(s.start.date())).map(|s| hours_of(s)).sum()
    }

    /// Games whose first ever dated session is in `span` and whose lifetime
    /// hours Moth saw in full, so they really were new then.
    pub fn started_in(&self, span: Span) -> Vec<&'a YearGame> {
        let mut recorded: HashMap<&str, f64> = HashMap::new();
        let mut first: HashMap<&str, NaiveDate> = HashMap::new();
        for s in &self.sessions {
            *recorded.entry(s.appid.as_str()).or_insert(0.0) += hours_of(s);
            let e = first.entry(s.appid.as_str()).or_insert(s.start.date());
            *e = (*e).min(s.start.date());
        }
        let mut out: Vec<&YearGame> = self
            .input
            .games
            .iter()
            .filter(|g| first.get(g.appid.as_str()).is_some_and(|d| span.contains(*d)))
            .filter(|g| g.lifetime_hours - recorded.get(g.appid.as_str()).copied().unwrap_or(0.0) < 0.05)
            .collect();
        out.sort_by_key(|g| g.appid.clone());
        out
    }
}

impl WindowFacts<'_> {
    pub fn pre_moth_total(&self) -> f64 {
        self.pre_moth.iter().map(|(_, h)| h).sum()
    }

    pub fn pre_moth_of(&self, appid: &str) -> f64 {
        self.pre_moth.iter().find(|(a, _)| a == appid).map_or(0.0, |(_, h)| *h)
    }

    pub fn has_pre_moth(&self) -> bool {
        self.pre_moth_total() > 0.0
    }
}

pub(crate) fn pct(share: f64) -> String {
    format!("{}%", (share * 100.0).round() as i64)
}

pub(crate) fn late_hours_share(w: &WindowFacts) -> f64 {
    crate::titles::late_share(&w.hour_buckets)
}

pub(crate) fn week_start(ctx: &Ctx, d: NaiveDate) -> NaiveDate {
    let start = if ctx.input.week_starts_sunday { crate::stats::WeekStart::Sunday } else { crate::stats::WeekStart::Monday };
    start.week_start_of(d)
}

/// Where the recorded history begins within `from`'s span.
pub(crate) fn watch_from(ctx: &Ctx, from: NaiveDate) -> NaiveDate {
    ctx.first_day.map_or(from, |d| d.max(from))
}

#[cfg(test)]
mod shift_tests {
    use super::*;

    #[test]
    fn huge_offsets_do_not_panic() {
        let d = NaiveDate::from_ymd_opt(2026, 10, 23).unwrap();
        assert_eq!(shift_months(d, i32::MIN), first_of_month(d));
        assert_eq!(shift_months(d, i32::MAX), first_of_month(d));
        assert_eq!(shift_months(d, -MAX_MONTH_OFFSET).year(), 2026 - 100);
        assert_eq!(shift_months(d, -1), NaiveDate::from_ymd_opt(2026, 9, 1).unwrap());
    }
}
