use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use super::card::CardStat;
use super::dates::{day_label_dow, month_full_n, month_short, month_short_n};
use super::facts::{first_of_month, last_of_month, mono, pct, plain, Ctx, Span, WindowFacts};
use super::glance::{self, GlanceCard, ShelfBalance};
use super::standing::PlayerType;
use super::TextPart;
use crate::format::fh;
use crate::i18n::{tr, tr_with, Lang};
use crate::titles::{month_title, year_title, MonthInput};

const CHAPTER_GAMES: usize = 5;
const CHAPTER_STARTED: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CoverRef {
    pub appid: String,
    pub name: String,
}

/// What a strip cell covers: a calendar month, a week of the shown month, or a calendar year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub enum CellKind {
    Month,
    Week,
    Year,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct MonthCell {
    /// Calendar month, 1-12; 0 for a whole year in the all-time window.
    pub month: u32,
    /// The calendar year; set in the all-time window only, where each cell is one year.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub year: Option<i32>,
    /// "Sep", or "2025" in the all-time window.
    pub label: String,
    pub hours_label: String,
    /// The month's top game; only a month that is over has one, the running month is not lit yet.
    pub top: Option<CoverRef>,
    /// Over and played: the tile shows its cover. Other tiles sit dim.
    pub lit: bool,
    /// No play in the month: a dim tile that cannot be opened.
    pub empty: bool,
    /// Bar length against the strip's biggest month, 0-1.
    pub fraction: f64,
    pub best: bool,
    pub selected: bool,
    pub aria: String,
    /// The month's Rewind, when it is over and has one to play; set by
    /// `rewind_view::annotate`.
    pub rewind: Option<RewindScopeRef>,
    pub kind: CellKind,
    /// Distinct games played in the cell.
    pub games: u32,
    pub sessions: u32,
    /// The three games with most hours, most first (`top` stays the single lit cover).
    pub top3: Vec<CoverRef>,
    /// The cell's biggest night, "Sat 14 Nov · 3.2h"; empty when nothing was played.
    pub peak_label: String,
    /// What the cell spans: "September", "3–9 Nov", "2025".
    pub range_label: String,
    /// First day the cell covers (ISO date); for a week, the first in-month day.
    pub from: String,
    /// A week cut by the month's edge, so it holds fewer than seven days.
    pub partial: bool,
    /// The cell holds today: still running, never lit, and its bar is the least final.
    pub running: bool,
}

/// Which month's Rewind to open, and the button copy for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RewindScopeRef {
    pub year: i32,
    pub month: u32,
    /// "Play this month's recap"
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ChapterNav {
    pub month: u32,
    /// Set in the all-time window only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub year: Option<i32>,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ChapterGame {
    pub appid: String,
    pub name: String,
    pub hours_label: String,
    pub share_label: String,
    /// Against the month's top game, 0-1.
    pub fraction: f64,
    pub top: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Chapter {
    pub month: u32,
    /// Set in the all-time window only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub year: Option<i32>,
    /// "Chapter 9 · September"; "Chapter 2 · 2027" in the all-time window.
    pub kicker: String,
    pub title: String,
    pub line: Vec<TextPart>,
    /// Played, nights, games, finished.
    pub stats: Vec<CardStat>,
    /// The chapter is the month the card above already totals, so its four stats would only repeat it.
    pub stats_repeat_card: bool,
    pub hero: Option<CoverRef>,
    pub finished: Vec<CoverRef>,
    pub started: Vec<CoverRef>,
    pub games: Vec<ChapterGame>,
    pub prev: Option<ChapterNav>,
    pub next: Option<ChapterNav>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct OverviewView {
    pub lead: String,
    /// The strip's heading: "Day by day · November", "Week by week · 2026", "Month by month".
    pub heading: String,
    pub months: Vec<MonthCell>,
    /// The strip drawn above the chapter: days, weeks or months up to today.
    pub progress: Option<super::progress::ProgressStrip>,
    pub chapter: Option<Chapter>,
    pub kind: Option<PlayerType>,
    /// One fact from another tab each, following the period switch.
    pub glance: Vec<GlanceCard>,
    pub balance: Option<ShelfBalance>,
    /// Shown instead of the strip when nothing was played in the period.
    pub empty_note: String,
    /// The button that logs play Moth missed.
    pub add_missed: String,
}

struct MonthFacts<'a> {
    year: i32,
    /// 1-12, or 0 for a whole year in the all-time strip.
    month: u32,
    span: Span,
    over: bool,
    w: WindowFacts<'a>,
}

fn month_facts<'a>(ctx: &Ctx<'a>, since: NaiveDate, all: bool) -> Vec<MonthFacts<'a>> {
    // Periods with no play are left out, not drawn as empty columns.
    let Some(first) = ctx.first_day else { return vec![] };
    let mut from = first.max(since);
    if !all {
        from = first_of_month(from);
    }
    let mut out = vec![];
    while from <= ctx.today() {
        let end = if all { NaiveDate::from_ymd_opt(from.year(), 12, 31).unwrap_or(from) } else { last_of_month(from) };
        let span = Span { from, to: end.min(ctx.today()) };
        out.push(MonthFacts { year: from.year(), month: if all { 0 } else { from.month() }, span, over: end < ctx.today(), w: ctx.window_facts(span) });
        from = end + Duration::days(1);
    }
    out.retain(|m| m.w.hours > 0.0);
    out
}

fn cover(ctx: &Ctx, appid: &str) -> CoverRef {
    CoverRef { appid: appid.to_string(), name: ctx.name(appid) }
}

fn month_label(lang: Lang, m: &MonthFacts, all: bool) -> String {
    if all { m.year.to_string() } else { month_short(lang, m.span.from) }
}

struct Extras {
    games: u32,
    sessions: u32,
    top3: Vec<CoverRef>,
    peak_label: String,
}

fn extras(ctx: &Ctx, w: &WindowFacts) -> Extras {
    let peak = w.day_hours.iter().fold(None, |best: Option<(NaiveDate, f64)>, (d, h)| if best.is_none_or(|b| *h > b.1) { Some((*d, *h)) } else { best });
    Extras {
        games: w.game_hours.len() as u32,
        sessions: w.sessions.len() as u32,
        top3: w.game_hours.iter().take(3).map(|(a, _)| cover(ctx, a)).collect(),
        peak_label: peak.map_or(String::new(), |(d, h)| format!("{} · {}", day_label_dow(ctx.lang(), d, ctx.today().year()), fh(h))),
    }
}

fn empty_cell(kind: CellKind, month: u32, year: Option<i32>, label: String, range_label: String, from: NaiveDate, aria: String) -> MonthCell {
    MonthCell { month, year, aria, label, hours_label: String::new(), top: None, lit: false, empty: true, fraction: 0.0, best: false, selected: false, rewind: None, kind, games: 0, sessions: 0, top3: vec![], peak_label: String::new(), range_label, from: from.to_string(), partial: false, running: false }
}

fn strip(ctx: &Ctx, months: &[MonthFacts], selected: Option<usize>, all: bool, since: NaiveDate) -> Vec<MonthCell> {
    let max = months.iter().map(|m| m.w.hours).fold(0.0, f64::max);
    let best = months.iter().position(|m| m.w.hours == max && max > 0.0);
    let kind = if all { CellKind::Year } else { CellKind::Month };
    let lang = ctx.lang();
    let played = |i: usize, m: &MonthFacts| {
        let top = if m.over { m.w.game_hours.first().map(|(a, _)| cover(ctx, a)) } else { None };
        let label = month_label(lang, m, all);
        let aria = cell_aria(lang, &label, m.w.hours, top.as_ref());
        let x = extras(ctx, &m.w);
        MonthCell {
            month: m.month,
            year: all.then_some(m.year),
            range_label: month_name(lang, m, all),
            label,
            hours_label: fh(m.w.hours),
            lit: top.is_some(),
            top,
            empty: false,
            fraction: if max > 0.0 { m.w.hours / max } else { 0.0 },
            best: best == Some(i),
            selected: selected == Some(i),
            aria,
            rewind: None,
            kind,
            games: x.games,
            sessions: x.sessions,
            top3: x.top3,
            peak_label: x.peak_label,
            from: m.span.from.to_string(),
            partial: false,
            running: !m.over,
        }
    };
    if all {
        // One cell per calendar year from the first play to this year; a year with no play is a dim cell.
        let Some(first) = ctx.first_day else { return vec![] };
        return (first.year()..=ctx.today().year())
            .map(|y| match months.iter().position(|m| m.year == y) {
                Some(i) => played(i, &months[i]),
                None => empty_cell(CellKind::Year, 0, Some(y), y.to_string(), y.to_string(), NaiveDate::from_ymd_opt(y, 1, 1).unwrap_or(since), tr_with(lang, "{}, nothing played", &[&y.to_string()])),
            })
            .collect();
    }
    if months.is_empty() {
        return vec![];
    }
    (1..=12)
        .map(|month| match months.iter().position(|m| m.month == month && m.year == since.year()) {
            Some(i) => played(i, &months[i]),
            None => {
                let label = month_short_n(lang, month);
                let from = NaiveDate::from_ymd_opt(since.year(), month, 1).unwrap_or(since);
                empty_cell(CellKind::Month, month, None, label.clone(), month_full_n(lang, month), from, tr_with(lang, "{}, nothing played", &[&label]))
            }
        })
        .collect()
}

/// The weeks of the shown month, in the person's week-start order. The first and last week are cut at the
/// month's edges (`partial`); a week still to come is a dim cell; the week holding today is not lit yet.
fn week_strip(ctx: &Ctx) -> Vec<MonthCell> {
    if ctx.first_day.is_none() {
        return vec![];
    }
    let month_start = ctx.window_month_start();
    let month_end = last_of_month(month_start);
    let today = ctx.today();
    let mut weeks = vec![];
    let mut monday = super::facts::week_start(ctx, month_start);
    while monday <= month_end {
        let from = monday.max(month_start);
        let to = (monday + Duration::days(6)).min(month_end);
        weeks.push((from, to, from > monday || to < monday + Duration::days(6)));
        monday += Duration::days(7);
    }
    let facts: Vec<Option<WindowFacts>> = weeks.iter().map(|(from, to, _)| (*from <= today).then(|| ctx.window_facts(Span { from: *from, to: (*to).min(today) }))).collect();
    let max = facts.iter().flatten().map(|w| w.hours).fold(0.0, f64::max);
    let best = facts.iter().position(|w| w.as_ref().is_some_and(|w| w.hours == max && max > 0.0));
    let lang = ctx.lang();
    let mon = month_short_n(lang, month_start.month());
    weeks
        .iter()
        .zip(&facts)
        .enumerate()
        .map(|(i, ((from, to, partial), w))| {
            let range = if from == to { tr_with(lang, "{} {}", &[&from.day().to_string(), &mon]) } else { tr_with(lang, "{}–{} {}", &[&from.day().to_string(), &to.day().to_string(), &mon]) };
            let label = if from == to { from.day().to_string() } else { format!("{}–{}", from.day(), to.day()) };
            let running = *from <= today && today <= *to;
            match w {
                Some(w) if w.hours > 0.0 => {
                    let top = if running { None } else { w.game_hours.first().map(|(a, _)| cover(ctx, a)) };
                    let x = extras(ctx, w);
                    MonthCell {
                        month: month_start.month(),
                        year: None,
                        aria: cell_aria(lang, &range, w.hours, top.as_ref()),
                        label,
                        hours_label: fh(w.hours),
                        lit: top.is_some(),
                        top,
                        empty: false,
                        fraction: w.hours / max,
                        best: best == Some(i),
                        selected: false,
                        rewind: None,
                        kind: CellKind::Week,
                        games: x.games,
                        sessions: x.sessions,
                        top3: x.top3,
                        peak_label: x.peak_label,
                        range_label: range,
                        from: from.to_string(),
                        partial: *partial,
                        running,
                    }
                }
                _ => {
                    let aria = if *from > today { tr_with(lang, "{}, still to come", &[&range]) } else { tr_with(lang, "{}, nothing played", &[&range]) };
                    let mut c = empty_cell(CellKind::Week, month_start.month(), None, label, range.clone(), *from, aria);
                    (c.partial, c.running) = (*partial, running);
                    c
                }
            }
        })
        .collect()
}

fn month_name(lang: Lang, m: &MonthFacts, all: bool) -> String {
    if all { m.year.to_string() } else { month_full_n(lang, m.month) }
}

fn cell_aria(lang: Lang, label: &str, hours: f64, top: Option<&CoverRef>) -> String {
    match top {
        Some(t) => tr_with(lang, "{}, {}, mostly {}", &[label, &fh(hours), &t.name]),
        None => tr_with(lang, "{}, {}", &[label, &fh(hours)]),
    }
}

fn heading(ctx: &Ctx, all: bool) -> String {
    if all {
        tr(ctx.lang(), "Month by month")
    } else if ctx.input.query.window == super::YearWindow::Month {
        tr_with(ctx.lang(), "Day by day · {}", &[&month_full_n(ctx.lang(), ctx.window_month_start().month())])
    } else {
        tr_with(ctx.lang(), "Week by week · {}", &[&ctx.year_span().from.year().to_string()])
    }
}

fn week_lead(lang: Lang, cells: &[MonthCell]) -> String {
    let played: Vec<&MonthCell> = cells.iter().filter(|c| !c.empty).collect();
    match played.iter().find(|c| c.best) {
        Some(best) if played.len() > 1 => tr_with(lang, "{} was your biggest week, at {}.", &[&best.range_label, &best.hours_label]),
        Some(only) => tr_with(lang, "{} is the only week with play so far, at {}.", &[&only.range_label, &only.hours_label]),
        None => tr(lang, "Pick a week to open it."),
    }
}

fn lead(lang: Lang, months: &[MonthFacts], all: bool) -> String {
    if all {
        return if months.is_empty() { String::new() } else { tr(lang, "Pick a year to open it.") };
    }
    let max = months.iter().map(|m| m.w.hours).fold(0.0, f64::max);
    match months.iter().find(|m| m.w.hours == max && max > 0.0) {
        Some(best) if months.len() > 1 => tr_with(lang, "{} was your biggest month, at {}. Pick a month to open it.", &[&month_name(lang, best, all), &fh(max)]),
        Some(only) => tr_with(lang, "{} is the only month with play so far, at {}.", &[&month_name(lang, only, all), &fh(only.w.hours)]),
        None => String::new(),
    }
}

fn biggest_night(ctx: &Ctx, m: &MonthFacts) -> Option<(NaiveDate, f64, Option<String>)> {
    let (day, hours) = m.w.day_hours.iter().fold(None, |best: Option<(NaiveDate, f64)>, (d, h)| if best.is_none_or(|b| *h > b.1) { Some((*d, *h)) } else { best })?;
    let on_day: Vec<_> = m.w.sessions.iter().copied().filter(|s| s.start.date() == day).collect();
    let top = super::facts::per_game(&on_day).into_iter().next().map(|(a, _)| ctx.name(&a));
    Some((day, hours, top))
}

fn fill(template: &str, values: &[(String, bool)]) -> Vec<TextPart> {
    let mut out: Vec<TextPart> = vec![];
    let mut text = String::new();
    let mut next = 0usize;
    let mut rest = template;
    while let Some(at) = rest.find('{') {
        text.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        let Some(end) = tail.find('}').filter(|&e| tail[..e].chars().all(|c| c.is_ascii_digit())) else {
            text.push('{');
            rest = tail;
            continue;
        };
        let name = &tail[..end];
        let slot = if name.is_empty() { next += 1; next - 1 } else { name.parse::<usize>().unwrap_or(0).wrapping_sub(1) };
        if let Some((value, is_mono)) = values.get(slot) {
            if *is_mono {
                if !text.is_empty() {
                    out.push(plain(std::mem::take(&mut text)));
                }
                out.push(mono(value.clone()));
            } else {
                text.push_str(value);
            }
        }
        rest = &tail[end + 1..];
    }
    text.push_str(rest);
    if !text.is_empty() {
        out.push(plain(text));
    }
    out
}

fn chapter_line(ctx: &Ctx, m: &MonthFacts) -> Vec<TextPart> {
    let nights = m.w.day_hours.len();
    let lang = ctx.lang();
    let first = if nights == 1 { tr(lang, "{} over {} day.") } else { tr(lang, "{} over {} days.") };
    let mut out = fill(&first, &[(fh(m.w.hours), true), (nights.to_string(), true)]);
    if let Some((day, hours, game)) = biggest_night(ctx, m) {
        let (day, hours) = (day_label_dow(lang, day, ctx.today().year()), fh(hours));
        let mut second = match game {
            Some(g) => fill(&tr(lang, "Your biggest day was {}, {} of {}."), &[(day, true), (hours, true), (g, false)]),
            None => fill(&tr(lang, "Your biggest day was {}, {}."), &[(day, true), (hours, true)]),
        };
        if let Some(head) = second.first_mut().filter(|p| !p.mono) {
            head.text.insert(0, ' ');
        }
        out.extend(second);
    }
    out
}

fn chapter_games(ctx: &Ctx, m: &MonthFacts) -> Vec<ChapterGame> {
    let top = m.w.game_hours.first().map_or(1.0, |(_, h)| *h);
    m.w.game_hours
        .iter()
        .take(CHAPTER_GAMES)
        .enumerate()
        .map(|(i, (appid, h))| ChapterGame { appid: appid.clone(), name: ctx.name(appid), hours_label: fh(*h), share_label: pct(h / m.w.hours), fraction: h / top, top: i == 0 })
        .collect()
}

fn chapter(ctx: &Ctx, months: &[MonthFacts], selected: Option<usize>, all: bool) -> Option<Chapter> {
    let i = selected?;
    let lang = ctx.lang();
    let m = &months[i];
    let named: Vec<(String, f64)> = m.w.game_hours.iter().map(|(a, h)| (ctx.name(a), *h)).collect();
    let nav = |x: &MonthFacts| ChapterNav { month: x.month, year: all.then_some(x.year), label: month_label(lang, x, all) };
    let stat = |value: String, label: String| CardStat { value, label, sub: String::new() };
    let n_games = m.w.game_hours.len();
    let card_month = ctx.window_month_start();
    let stats_repeat_card = ctx.input.query.window == super::YearWindow::Month && (m.year, m.month) == (card_month.year(), card_month.month());
    Some(Chapter {
        month: m.month,
        year: all.then_some(m.year),
        kicker: if all { month_name(lang, m, all) } else { month_full_n(lang, m.month) },
        title: (if all { year_title } else { month_title })(lang, &MonthInput { games: &named, finished: m.w.finished.len() }),
        line: chapter_line(ctx, m),
        stats: vec![
            stat(fh(m.w.hours), tr(lang, "played")),
            stat(m.w.day_hours.len().to_string(), tr(lang, "days")),
            stat(n_games.to_string(), if n_games == 1 { tr(lang, "game") } else { tr(lang, "games") }),
            stat(m.w.finished.len().to_string(), tr(lang, "finished")),
        ],
        stats_repeat_card,
        hero: m.w.game_hours.first().map(|(a, _)| cover(ctx, a)),
        finished: m.w.finished.iter().map(|g| cover(ctx, &g.appid)).collect(),
        started: ctx.started_in(m.span).iter().filter(|g| m.w.game_hours.iter().any(|(a, _)| *a == g.appid)).take(CHAPTER_STARTED).map(|g| cover(ctx, &g.appid)).collect(),
        games: chapter_games(ctx, m),
        prev: i.checked_sub(1).map(|p| nav(&months[p])),
        next: months.get(i + 1).map(nav),
    })
}

/// The chapter on show, as an index into `months`: the asked one, else the latest. In the all-time
/// window a chapter is a year and a month; asked by month alone it is that month's latest year. The month window shows its own month's chapter, and none when that month has no play or is
/// before the strip's first day; only the current month, with no play yet, falls back to the latest.
fn default_chapter(ctx: &Ctx, months: &[MonthFacts]) -> Option<usize> {
    let q = &ctx.input.query;
    if q.chapter.is_none() && q.window == super::YearWindow::Month {
        let start = ctx.window_month_start();
        let found = months.iter().rposition(|m| m.month == start.month() && m.year == start.year());
        let today = ctx.today();
        return if (start.year(), start.month()) == (today.year(), today.month()) { found.or_else(|| months.len().checked_sub(1)) } else { found };
    }
    let found = q.chapter.and_then(|c| months.iter().rposition(|m| m.month == c && q.chapter_year.is_none_or(|y| y == m.year)));
    found.or_else(|| months.len().checked_sub(1))
}

/// `since` is where the month strip and chapters begin: 1 January in the year and month windows, the
/// first recorded day in the all-time window. `window` is the
/// period the switch shows, which the glance cards and the shelf balance follow.
pub(crate) fn build(ctx: &Ctx, since: NaiveDate, window: &WindowFacts, kind: Option<PlayerType>) -> OverviewView {
    let all = ctx.input.query.window == super::YearWindow::All;
    let months = month_facts(ctx, since, all);
    let selected = default_chapter(ctx, &months);
    let by_week = ctx.input.query.window == super::YearWindow::Month;
    let cells = if by_week { week_strip(ctx) } else { strip(ctx, &months, selected, all, since) };
    let chapter = chapter(ctx, &months, selected, all);
    OverviewView {
        lead: if by_week { week_lead(ctx.lang(), &cells) } else { lead(ctx.lang(), &months, all) },
        heading: heading(ctx, all),
        months: cells,
        progress: super::progress::build(ctx, chapter.as_ref().map(|c| (c.month, c.year))),
        chapter,
        kind,
        glance: glance::cards(ctx, window),
        balance: glance::balance(ctx, window),
        empty_note: tr(ctx.lang(), "No play in this period yet."),
        add_missed: tr(ctx.lang(), "Log missed play"),
    }
}

#[cfg(test)]
mod fill_tests {
    use super::fill;

    #[test]
    fn numbered_slots_put_each_value_where_the_translation_wants_it() {
        let parts = fill("{2}: {1}", &[("Hades".to_string(), false), ("12h".to_string(), true)]);
        let text: String = parts.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(text, "12h: Hades");
        assert_eq!(fill("{} and {}", &[("a".to_string(), false), ("b".to_string(), false)]).iter().map(|p| p.text.as_str()).collect::<String>(), "a and b");
    }
}
