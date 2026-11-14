//! The Games tab: records, comebacks, where the hours went, every game from
//! start to end, and You vs HowLongToBeat (v20 §8.4, Gate 1).

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Duration, NaiveDate, Timelike};
use serde::Serialize;

use super::dates::{day_label, day_label_dow};
use super::facts::{per_game, Ctx, WindowFacts};
use super::YearWindow;
use super::overview::CoverRef;
use super::shared::{along, cover, hours_map, join_clauses, key, month_axis, sentence_case, share_label, status_color, status_key, status_of, StatusKey};
use super::standing::play_days;
use super::time::{AxisTick, KeyFigure};
use super::YearSession;
use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::status::Status;
use crate::titles::{comebacks, longest_streak_run};

const COMEBACK_ROWS: usize = 6;
const TREEMAP_TILES: usize = 9;
/// Width over height of the treemap box, used to pick split directions.
const TREEMAP_ASPECT: f64 = 3.6;
const MIN_SPAN: f64 = 0.006;
const WITHIN: f64 = 0.15;
const MIN_DIFF_RANGE: f64 = 0.3;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GamesRecord {
    /// `longest_sitting`, `biggest_day`, `longest_streak`, `latest_night`, `most_returned` or `first_finish`.
    pub key: String,
    pub label: String,
    /// Phosphor name without `ph-`.
    pub icon: String,
    pub value: String,
    pub sub: String,
    /// The game to open.
    pub appid: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GamesRecords {
    pub lead: String,
    pub cards: Vec<GamesRecord>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GamesComeback {
    pub game: CoverRef,
    /// "98 days away"
    pub gap_label: String,
    /// "Back on 29 May"
    pub back_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GamesComebacks {
    pub lead: String,
    pub items: Vec<GamesComeback>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TreemapTile {
    pub game: CoverRef,
    pub hours: f64,
    pub hours_label: String,
    pub share_label: String,
    /// Position and size as fractions of the treemap box (0-1).
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Hours against the top game's, 0-1; drives the wash.
    pub weight: f64,
    pub peak: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GamesTreemap {
    pub key: KeyFigure,
    pub note: String,
    /// The box's width over its height the layout was made for.
    pub aspect: f64,
    pub tiles: Vec<TreemapTile>,
    pub caption: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SpanRow {
    pub game: CoverRef,
    pub hours_label: String,
    /// First and last day played, as 0-1 along the chart.
    pub start: f64,
    pub end: f64,
    pub status: String,
    pub color: String,
    /// Still playing: drawn with a glow.
    pub lit: bool,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GamesSpans {
    pub key: KeyFigure,
    pub note: String,
    pub legend: Vec<StatusKey>,
    pub axis: Vec<AxisTick>,
    pub rows: Vec<SpanRow>,
    pub caption: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HltbRow {
    pub game: CoverRef,
    pub hours: f64,
    pub main_hours: f64,
    /// "12.4h · +8%"
    pub label: String,
    pub diff_label: String,
    /// Signed difference from the main story time, in whole percent.
    pub diff_pct: i32,
    pub within: bool,
    /// Finished faster than the main story (teal, left of the line).
    pub faster: bool,
    /// Bar length out from the centre line, 0-1 of the half track.
    pub bar: f64,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GamesHltb {
    pub key: KeyFigure,
    pub note: String,
    /// The pale band's half width, as a fraction of the half track.
    pub band: f64,
    pub rows: Vec<HltbRow>,
    pub caption: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GamesView {
    pub records: Option<GamesRecords>,
    pub comebacks: Option<GamesComebacks>,
    pub treemap: Option<GamesTreemap>,
    pub spans: Option<GamesSpans>,
    pub hltb: Option<GamesHltb>,
}

fn is_all(ctx: &Ctx) -> bool {
    ctx.input.query.window == YearWindow::All
}

fn record(key: &str, label: String, icon: &str, value: String, sub: String, appid: Option<String>) -> GamesRecord {
    GamesRecord { key: key.into(), label, icon: icon.into(), value, sub, appid }
}

fn on_day<'a>(sessions: &[&'a YearSession], day: NaiveDate) -> Vec<&'a YearSession> {
    sessions.iter().copied().filter(|s| s.start.date() == day).collect()
}

fn longest_sitting(ctx: &Ctx, year: &WindowFacts) -> Option<GamesRecord> {
    let s = year.sessions.iter().max_by(|a, b| a.minutes.total_cmp(&b.minutes).then(b.start.cmp(&a.start)))?;
    let sub = tr_with(ctx.lang(), "{} · {}", &[&ctx.name(&s.appid), &day_label(ctx.lang(), s.start.date(), ctx.today().year())]);
    Some(record("longest_sitting", tr(ctx.lang(), "Longest sitting"), "hourglass-high", fh(s.minutes / 60.0), sub, Some(s.appid.clone())))
}

fn biggest_day(ctx: &Ctx, year: &WindowFacts) -> Option<GamesRecord> {
    let (day, hours) = year.day_hours.iter().fold(None, |b: Option<(NaiveDate, f64)>, (d, h)| if b.is_none_or(|x| *h > x.1) { Some((*d, *h)) } else { b })?;
    let top = per_game(&on_day(&year.sessions, day)).into_iter().next();
    let lang = ctx.lang();
    let when = day_label_dow(lang, day, ctx.today().year());
    let sub = match &top {
        Some((a, _)) => tr_with(lang, "{} · mostly {}", &[&when, &ctx.name(a)]),
        None => when,
    };
    Some(record("biggest_day", tr(lang, "Biggest day"), "sun-horizon", fh(hours), sub, top.map(|t| t.0)))
}

fn longest_streak_card(ctx: &Ctx, year: &WindowFacts) -> Option<GamesRecord> {
    if !ctx.input.goals_on {
        return None;
    }
    let (n, from, to) = longest_streak_run(&year.day_hours).filter(|r| r.0 >= 2)?;
    let top = per_game(&on_day(&year.sessions, to)).into_iter().next().map(|t| t.0);
    let y = ctx.today().year();
    let lang = ctx.lang();
    Some(record("longest_streak", tr(lang, "Longest streak"), "fire", tr_plural(lang, n as i64, "{} day", "{} days"), format!("{} – {}", day_label(lang, from, y), day_label(lang, to, y)), top))
}

fn end_minute(s: &YearSession) -> i64 {
    let end = s.end.unwrap_or(s.start + Duration::seconds((s.minutes * 60.0) as i64));
    ((end - s.start).num_seconds() + i64::from(s.start.num_seconds_from_midnight())) / 60
}

fn latest_night(ctx: &Ctx, year: &WindowFacts) -> Option<GamesRecord> {
    let s = year.sessions.iter().filter(|s| s.start.hour() >= 12).max_by_key(|s| end_minute(s))?;
    let at = end_minute(s) % 1440;
    let sub = tr_with(ctx.lang(), "{} · {}", &[&ctx.name(&s.appid), &day_label(ctx.lang(), s.start.date(), ctx.today().year())]);
    Some(record("latest_night", tr(ctx.lang(), "Latest night"), "moon-stars", format!("{:02}:{:02}", at / 60, at % 60), sub, Some(s.appid.clone())))
}

fn most_returned(ctx: &Ctx, year: &WindowFacts) -> Option<GamesRecord> {
    let mut n: BTreeMap<&str, usize> = BTreeMap::new();
    for s in &year.sessions {
        *n.entry(s.appid.as_str()).or_default() += 1;
    }
    let (appid, count) = n.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0)))?;
    let hours = year.game_hours.iter().find(|(a, _)| a == appid).map_or(0.0, |(_, h)| *h);
    Some(record("most_returned", tr(ctx.lang(), "Most returned to"), "arrows-clockwise", tr_plural(ctx.lang(), count as i64, "{} session", "{} sessions"), tr_with(ctx.lang(), "{} · {}", &[&ctx.name(appid), &fh(hours)]), Some(appid.to_string())))
}

fn first_finish(ctx: &Ctx, year: &WindowFacts) -> Option<GamesRecord> {
    let g = year.finished.first()?;
    let on = g.finished_on?;
    Some(record("first_finish", tr(ctx.lang(), "First finish"), "flag-checkered", day_label(ctx.lang(), on, ctx.today().year()), tr_with(ctx.lang(), "{} · {}", &[&g.name, &fh(g.lifetime_hours)]), Some(g.appid.clone())))
}

fn records(ctx: &Ctx, year: &WindowFacts) -> Option<GamesRecords> {
    let cards: Vec<GamesRecord> =
        [longest_sitting(ctx, year), biggest_day(ctx, year), longest_streak_card(ctx, year), latest_night(ctx, year), most_returned(ctx, year), first_finish(ctx, year)].into_iter().flatten().collect();
    (!cards.is_empty()).then(|| GamesRecords { lead: if is_all(ctx) { tr(ctx.lang(), "Your personal bests since Moth began watching.") } else { tr_with(ctx.lang(), "Your personal bests {}.", &[&ctx.period_phrase()]) }, cards, note: tr(ctx.lang(), "Open a record to see the game behind it.") })
}

fn comebacks_section(ctx: &Ctx, year: &WindowFacts) -> Option<GamesComebacks> {
    let y = ctx.today().year();
    let items: Vec<GamesComeback> = comebacks(&play_days(ctx))
        .into_iter()
        .filter(|c| year.span.contains(c.back_on))
        .take(COMEBACK_ROWS)
        .map(|c| GamesComeback { game: cover(ctx, &c.appid), gap_label: tr_plural(ctx.lang(), c.gap_days, "{} day away", "{} days away"), back_label: tr_with(ctx.lang(), "Back on {}", &[&day_label(ctx.lang(), c.back_on, y)]) })
        .collect();
    (!items.is_empty()).then(|| GamesComebacks { lead: tr(ctx.lang(), "Games you left for a month or more, then picked back up."), items })
}

#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Splits the weights into two runs of near-equal sum and recurses, cutting
/// the longer side of the box, so each tile's area follows its hours.
fn layout(items: &[(usize, f64)], r: Rect, out: &mut Vec<(usize, Rect)>) {
    if items.len() == 1 {
        out.push((items[0].0, r));
        return;
    }
    let total: f64 = items.iter().map(|i| i.1).sum();
    let mut acc = 0.0;
    let mut cut = 1;
    for (i, item) in items.iter().enumerate().take(items.len() - 1) {
        acc += item.1;
        cut = i + 1;
        if acc >= total / 2.0 {
            break;
        }
    }
    let frac = items[..cut].iter().map(|i| i.1).sum::<f64>() / total;
    let (a, b) = if r.w * TREEMAP_ASPECT >= r.h {
        (Rect { w: r.w * frac, ..r }, Rect { x: r.x + r.w * frac, w: r.w * (1.0 - frac), ..r })
    } else {
        (Rect { h: r.h * frac, ..r }, Rect { y: r.y + r.h * frac, h: r.h * (1.0 - frac), ..r })
    };
    layout(&items[..cut], a, out);
    layout(&items[cut..], b, out);
}

fn treemap(ctx: &Ctx, year: &WindowFacts) -> Option<GamesTreemap> {
    let top: Vec<&(String, f64)> = year.game_hours.iter().filter(|g| g.1 > 0.0).take(TREEMAP_TILES).collect();
    let first = top.first()?;
    let weights: Vec<(usize, f64)> = top.iter().enumerate().map(|(i, g)| (i, g.1)).collect();
    let mut placed = vec![];
    layout(&weights, Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }, &mut placed);
    placed.sort_by_key(|p| p.0);
    let tiles = placed
        .iter()
        .map(|(i, r)| {
            let (appid, h) = top[*i];
            TreemapTile { game: cover(ctx, appid), hours: *h, hours_label: fh(*h), share_label: share_label(h / year.hours), x: r.x, y: r.y, w: r.w, h: r.h, weight: h / first.1, peak: *i == 0 }
        })
        .collect();
    let top3: f64 = top.iter().take(3).map(|g| g.1).sum::<f64>() / year.hours;
    let lang = ctx.lang();
    let (name, hours, share) = (ctx.name(&first.0), fh(first.1), share_label(top3));
    let (lead, mut note) = if year.game_hours.len() > 3 {
        let note = match ctx.input.query.window {
            YearWindow::All => tr_with(lang, "{} took the most time, {}. Your top three are {} of all your hours.", &[&name, &hours, &share]),
            YearWindow::Month => tr_with(lang, "{} took the most time, {}. Your top three are {} of your month.", &[&name, &hours, &share]),
            YearWindow::Year => tr_with(lang, "{} took the most time, {}. Your top three are {} of your year.", &[&name, &hours, &share]),
        };
        (key(share_label(top3), tr(lang, "in your top 3")), note)
    } else {
        (key(share_label(first.1 / year.hours), tr_with(lang, "on {}", &[&name])), tr_with(lang, "{} took the most time, {}.", &[&name, &hours]))
    };
    if year.has_pre_moth() {
        note.push_str(&format!(" {}", tr_with(lang, "{} of the hours came from before Moth.", &[&fh(year.pre_moth_total())])));
    }
    Some(GamesTreemap {
        key: lead,
        note,
        aspect: TREEMAP_ASPECT,
        tiles,
        caption: if is_all(ctx) { tr(lang, "Each tile is a game, sized by all the hours you gave it, including those from before Moth.") } else { tr_with(lang, "Each tile is a game, sized by the hours you gave it {}.", &[&ctx.period_phrase()]) },
    })
}

fn first_last<'a>(year: &WindowFacts<'a>) -> HashMap<&'a str, (NaiveDate, NaiveDate)> {
    let mut out: HashMap<&str, (NaiveDate, NaiveDate)> = HashMap::new();
    for s in &year.sessions {
        let d = s.start.date();
        let e = out.entry(s.appid.as_str()).or_insert((d, d));
        *e = (e.0.min(d), e.1.max(d));
    }
    out
}

fn span_row(ctx: &Ctx, from: NaiveDate, appid: &str, hours: f64, days: (NaiveDate, NaiveDate)) -> Option<SpanRow> {
    let status = status_of(ctx.game(appid)?);
    let start = along(ctx, from, days.0);
    let y = ctx.today().year();
    let lang = ctx.lang();
    Some(SpanRow {
        game: cover(ctx, appid),
        hours_label: fh(hours),
        start,
        end: along(ctx, from, days.1).max((start + MIN_SPAN).min(1.0)),
        status: status.key().into(),
        color: status_color(status).into(),
        lit: status == Status::Playing,
        tip: format!("{} · {} · {} – {}", ctx.name(appid), fh(hours), day_label(lang, days.0, y), day_label(lang, days.1, y)),
    })
}

fn span_rows(ctx: &Ctx, year: &WindowFacts, from: NaiveDate) -> Vec<SpanRow> {
    let ranges = first_last(year);
    let hours = hours_map(year);
    let mut order: Vec<(&str, (NaiveDate, NaiveDate))> = ranges.iter().map(|(a, d)| (*a, *d)).collect();
    order.sort_by_key(|(a, d)| (d.0, *a));
    order.iter().filter_map(|(a, d)| span_row(ctx, from, a, hours.get(a).copied().unwrap_or(0.0), *d)).collect()
}

fn span_counts(rows: &[SpanRow]) -> [(Status, usize); 5] {
    [Status::Finished, Status::Playing, Status::Endless, Status::Aside, Status::Dropped].map(|s| (s, rows.iter().filter(|r| r.status == s.key()).count()))
}

fn span_note(lang: Lang, counts: &[(Status, usize); 5]) -> String {
    let n = |s: Status| counts.iter().find(|c| c.0 == s).map_or(0, |c| c.1);
    let mut clauses = vec![];
    if n(Status::Finished) > 0 {
        clauses.push(tr_plural(lang, n(Status::Finished) as i64, "{} game finished", "{} games finished"));
    }
    if n(Status::Playing) > 0 {
        clauses.push(tr_with(lang, "{} still going", &[&n(Status::Playing).to_string()]));
    }
    if n(Status::Endless) > 0 {
        clauses.push(tr_with(lang, "{} endless", &[&n(Status::Endless).to_string()]));
    }
    if n(Status::Aside) > 0 {
        clauses.push(tr_with(lang, "{} set aside", &[&n(Status::Aside).to_string()]));
    }
    if n(Status::Dropped) > 0 {
        clauses.push(tr_with(lang, "{} dropped", &[&n(Status::Dropped).to_string()]));
    }
    if clauses.is_empty() {
        tr(lang, "Nothing has ended yet.")
    } else {
        tr_with(lang, "{}.", &[&sentence_case(&join_clauses(lang, &clauses))])
    }
}

fn span_lead(lang: Lang, counts: &[(Status, usize); 5], total: usize) -> KeyFigure {
    let n = |s: Status| counts.iter().find(|c| c.0 == s).map_or(0, |c| c.1);
    if n(Status::Finished) > 0 {
        key(n(Status::Finished).to_string(), tr(lang, "finished"))
    } else if n(Status::Playing) > 0 {
        key(n(Status::Playing).to_string(), tr(lang, "still going"))
    } else {
        key(total.to_string(), if total == 1 { tr(lang, "game") } else { tr(lang, "games") })
    }
}

fn undated_note(lang: Lang, n: usize) -> String {
    match n {
        0 => String::new(),
        1 => format!(" {}", tr(lang, "1 game has only hours from before Moth, so it has no line.")),
        n => format!(" {}", tr_with(lang, "{} games have only hours from before Moth, so they have no line.", &[&n.to_string()])),
    }
}

fn spans(ctx: &Ctx, year: &WindowFacts) -> Option<GamesSpans> {
    let from = super::facts::watch_from(ctx, year.span.from);
    let rows = span_rows(ctx, year, from);
    if rows.is_empty() {
        return None;
    }
    let lang = ctx.lang();
    let month = ctx.input.query.window == YearWindow::Month;
    let counts = span_counts(&rows);
    let dated: std::collections::HashSet<&str> = year.sessions.iter().map(|s| s.appid.as_str()).collect();
    let undated = year.pre_moth.iter().filter(|(a, _)| !dated.contains(a.as_str())).count();
    let legend: Vec<StatusKey> = counts.iter().filter(|c| c.1 > 0).map(|c| status_key(lang, c.0, c.1)).collect();
    Some(GamesSpans {
        key: if month { key(rows.len().to_string(), if rows.len() == 1 { tr(lang, "game") } else { tr(lang, "games") }) } else { span_lead(lang, &counts, rows.len()) },
        note: if month { tr_with(lang, "{} {}. Colour shows where each one stands today.", &[&tr_plural(lang, rows.len() as i64, "{} game", "{} games"), &ctx.period_phrase()]) } else { span_note(lang, &counts) + &undated_note(lang, undated) },
        legend,
        axis: if ctx.input.query.window == YearWindow::Month { super::shared::week_axis(ctx, from) } else { month_axis(ctx, from) },
        rows,
        caption: if is_all(ctx) {
            tr(lang, "Each line runs from the first to the last day Moth saw you play a game. Hours shown include any from before Moth. Colour shows how it ended.")
        } else if month {
            tr_with(lang, "Each line runs from the first to the last day you played a game {}. Colour shows where it stands today.", &[&ctx.period_phrase()])
        } else {
            tr_with(lang, "Each line runs from the first to the last day you played a game {}. Colour shows how it ended.", &[&ctx.period_phrase()])
        },
    })
}

fn hltb_row(lang: Lang, g: &super::YearGame, main: f64) -> HltbRow {
    let diff = g.lifetime_hours / main - 1.0;
    let pct = (diff * 100.0).round() as i32;
    let diff_label = format!("{}{pct}%", if pct >= 0 { "+" } else { "" });
    HltbRow {
        game: CoverRef { appid: g.appid.clone(), name: g.name.clone() },
        hours: g.lifetime_hours,
        main_hours: main,
        label: format!("{} · {diff_label}", fh(g.lifetime_hours)),
        tip: tr_with(lang, "{}: {} against {} main story", &[&g.name, &fh(g.lifetime_hours), &fh(main)]),
        diff_label,
        diff_pct: pct,
        within: diff.abs() <= WITHIN,
        faster: diff < 0.0,
        bar: 0.0,
    }
}

fn hltb(lang: Lang, year: &WindowFacts) -> Option<GamesHltb> {
    let mut rows: Vec<HltbRow> = year.finished.iter().filter(|g| g.lifetime_hours > 0.0).filter_map(|g| g.hltb_main.filter(|m| *m > 0.0).map(|m| hltb_row(lang, g, m))).collect();
    if rows.is_empty() {
        return None;
    }
    let range = rows.iter().map(|r| (r.hours / r.main_hours - 1.0).abs()).fold(MIN_DIFF_RANGE, f64::max);
    for r in &mut rows {
        r.bar = ((r.hours / r.main_hours - 1.0).abs() / range).min(1.0);
    }
    let within = rows.iter().filter(|r| r.within).count();
    Some(GamesHltb {
        key: key(format!("{within}/{}", rows.len()), tr(lang, "within 15%")),
        note: tr_with(lang, "{} of {} finished games landed within 15% of HowLongToBeat's main story time.", &[&within.to_string(), &rows.len().to_string()]),
        band: WITHIN / range,
        rows,
        caption: tr(lang, "The centre line is HowLongToBeat's main story. Teal bars finished faster, pink bars took longer. The pale band is within 15%."),
    })
}

pub(crate) fn build(ctx: &Ctx, year: &WindowFacts) -> GamesView {
    GamesView { records: records(ctx, year), comebacks: comebacks_section(ctx, year), treemap: treemap(ctx, year), spans: spans(ctx, year), hltb: hltb(ctx.lang(), year) }
}
