//! The Rewind: the year (or a finished month) as up to 17 full-screen
//! chapters (v21 Rewind v4) ending on the share card and the end card. Plain data in, plain data out:
//! the date and the clock are inputs, and every label, line and fraction is
//! built here so no platform repeats the number formatting.
//!
//! It maps what `year_view` already knows to chapters and applies the skip
//! rule; the only new numbers are chapter 11 (achievement snapshots) and
//! chapter 6 (a dated timeline from existing facts). A month Rewind is the
//! same flow over that month's play (`scope::month_input`).

mod achievements;
mod all_time;
mod closing;
mod copy;
mod habits;
mod moments;
mod scope;
mod share;
mod shelf;
mod story;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_v4;

use std::collections::BTreeSet;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::tonight_view::TextPart;
use crate::year_view::{self, Ctx, RewindScopeRef, Span, WindowFacts, YearInput, YearView};

pub use achievements::AchievementIn;
pub use copy::{Choice, RewindCopy, ShareCopy};
pub use all_time::{AllTime, AllTimeYear, FinishedYear, MostPlayed};
pub use closing::{up_next_in, UpNextEntry, UpNextIn, YoyRow};
pub use habits::{NightSession, StoreBucket};
pub use share::{ShareBody, ShareFlags, ShareLead, ShareStat};
pub use shelf::{FinishedGame, ShelfCell, ShelfCover, ShelfStage};
pub use scope::validate as validate_scope;
pub use story::{MonthCard, OpeningStat, PodiumGame};

use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::year_view::dates::month_full_n;
use crate::year_view::{CoverRef, HourBar, TitleBadge, WeekdayCircle};

pub const PLAY_LABEL: &str = "Play your monthly recap";
pub const PLAY_MONTH_LABEL: &str = "Play this month's recap";
pub const LOCKED_LABEL: &str = "The monthly recap fills in as you play";

/// A Rewind needs this many content chapters besides the opening, the share
/// card and the end card before it is offered (Gate 2).
pub const MIN_CONTENT_CHAPTERS: usize = 3;

pub const CHAPTER_COUNT: usize = 17;

/// The chapter ids that are not content: they play whatever the data says.
const OPENING: usize = 1;
const SHARE: usize = 16;
const END: usize = 17;

fn label_of(lang: Lang, id: usize) -> String {
    tr(
        lang,
        match id {
            1 => "This year",
            2 => "Top game",
            3 => "Top three",
            4 => "Month by month",
            5 => "Biggest day",
            6 => "Highlights",
            7 => "When you play",
            8 => "Devices",
            9 => "Backlog",
            10 => "Finished",
            11 => "Achievements",
            12 => "Year on year",
            13 => "All time",
            14 => "Titles",
            15 => "What's coming up",
            16 => "Share",
            _ => "The end",
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RewindScope {
    /// One finished calendar year, Jan 1 to Dec 31.
    Year { year: i32 },
    /// One finished calendar month.
    Month { year: i32, month: u32 },
}

/// Everything the Rewind reads. `year` is the whole history, not yet scoped.
#[derive(Debug, Clone)]
pub struct RewindInput {
    /// The scope `build` plays; the lists, the entry, the nudges and `annotate` ignore it.
    pub scope: RewindScope,
    pub year: YearInput,
    /// Tonight's Up next in Tonight's order (chapter 16); see `up_next_in`.
    pub up_next: Vec<UpNextIn>,
    /// One row per game with achievement snapshots (chapter 11).
    pub achievements: Vec<AchievementIn>,
    /// The Settings "Shared in your monthly recap" switches.
    pub share: ShareFlags,
    /// The profile's display name; the card falls back to "You".
    pub display_name: Option<String>,
    /// The account handle, with or without an "@"; no handle, no handle part.
    pub handle: Option<String>,
    /// The day the person joined Moth: the profile's tracking-since day, or the first sync day.
    pub joined: Option<NaiveDate>,
    /// Whether there is a support link to nudge towards.
    pub support_link: bool,
}

/// Year card button: "Play September's Rewind" (the newest finished month), or the disabled copy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RewindEntry {
    pub playable: bool,
    pub label: String,
    /// What the button plays; `None` while locked.
    pub scope: Option<RewindScope>,
}

impl RewindEntry {
    pub fn locked() -> Self {
        RewindEntry { playable: false, label: LOCKED_LABEL.to_string(), scope: None }
    }

    pub fn playing(scope: RewindScope, label: String) -> Self {
        RewindEntry { playable: true, label, scope: Some(scope) }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChapterBody {
    Opening { hours: f64, hours_label: String, unit: String, stats: Vec<OpeningStat>, marquee: Vec<CoverRef> },
    NumberOne { game: CoverRef, hours_label: String, share_label: String },
    Podium { games: Vec<PodiumGame>, line: String },
    Months { cards: Vec<MonthCard>, line: Vec<TextPart> },
    Night { date_label: String, duration_label: String, span_label: String, main: CoverRef, sessions: Vec<NightSession> },
    Moments { items: Vec<Moment>, count_label: String },
    Rhythm { peak_label: String, hours: Vec<HourBar>, week: Vec<WeekdayCircle>, top_night: String, line: Vec<TextPart>, streak: Option<Vec<TextPart>> },
    Devices { rows: Vec<DeviceBar>, line: String, store_strip: Vec<StoreBucket> },
    Shelf { added_label: String, owned_label: String, rows: Vec<ShelfStage>, line: String, note: String },
    Finished { games: Vec<FinishedGame>, note: Option<String> },
    Achievements { unlocked: u32, perfect: u32, line: String, games: Vec<AchievementGame> },
    YearOnYear { big: String, line: String, negative: bool, this_label: String, last_label: String, sub_line: Option<String>, rows: Vec<YoyRow> },
    AllTime(AllTime),
    Titles { lead: TitleBadge, list: Vec<TitleBadge>, count_label: String },
    UpNext { items: Vec<UpNextEntry>, cta: String },
    Share(ShareBody),
    End { covers: Vec<CoverRef>, tagline: String, farewell: String, watch_again: String, back: String },
}

/// One device in chapter 8, as the markup writes it: name, share, bar, then
/// "241.3h · 1.7h a sitting".
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DeviceBar {
    pub name: String,
    /// Phosphor name without `ph-`.
    pub icon: String,
    /// The bundled logo for the device's platform: `pc`, `steam_deck`, `android`, `switch`, `playstation`, `xbox` or `generic`.
    pub logo: String,
    pub color: String,
    pub hours: f64,
    pub hours_label: String,
    /// The game that took the most of this device's hours.
    pub top_game: Option<CoverRef>,
    /// That game's hours on this device, "68.4h".
    pub top_game_hours_label: Option<String>,
    /// "Recorded", or "Logged by hand" when most of the device's play was typed in.
    pub source_label: String,
    /// "66%"
    pub share_label: String,
    /// Bar length against the biggest device, 0-1.
    pub fraction: f64,
    pub detail: String,
    pub top: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AchievementGame {
    pub game: CoverRef,
    /// "51 this year", or "100%" when nothing new was unlocked.
    pub line: String,
    /// "51/62"
    pub tally: String,
    pub fraction: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Moment {
    /// ISO date, for ordering.
    pub date: String,
    /// "21 Mar"
    pub date_label: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RewindChapter {
    /// Position in the full 17, 1-17: picks the background and label.
    pub id: u32,
    /// Position among the chapters that play, from 1.
    pub index: u32,
    /// "3 of 11", as the markup's `n + " of " + RWN` writes it
    pub counter: String,
    /// Segment label: "Top three"
    pub label: String,
    pub kicker: String,
    pub headline: String,
    /// Per-chapter background, 1-17 (README §8.5).
    pub background: u32,
    pub body: ChapterBody,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RewindView {
    pub scope: RewindScope,
    /// "Rewind 2026" / "Rewind August 2026"
    pub title: String,
    /// "2026" / "August 2026"
    pub period_label: String,
    /// The chapters that play, in order.
    pub chapters: Vec<RewindChapter>,
    /// Chapters besides the opening, the share card and the end card.
    pub content_chapters: u32,
    pub playable: bool,
    /// "Play your monthly recap", or "The monthly recap fills in as you play".
    pub action_label: String,
    pub copy: RewindCopy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RewindYear {
    pub year: i32,
    /// "2026"
    pub label: String,
    pub hours_label: String,
    pub games: u32,
    pub playable: bool,
    pub action_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RewindMonth {
    pub year: i32,
    pub month: u32,
    /// "August 2026"
    pub label: String,
    pub hours_label: String,
    pub games: u32,
    pub playable: bool,
    pub action_label: String,
}

/// What a chapter builder returns; `assemble` adds the numbering.
pub(crate) struct Content {
    pub kicker: String,
    pub headline: String,
    pub body: ChapterBody,
}

/// Shared facts every chapter reads.
pub(crate) struct Rw<'a> {
    pub input: &'a RewindInput,
    pub view: &'a YearView,
    pub ctx: &'a Ctx<'a>,
    pub w: &'a WindowFacts<'a>,
    pub span: Span,
    pub month: bool,
    pub name: String,
    pub badges: Vec<TitleBadge>,
}

impl Rw<'_> {
    pub fn lang(&self) -> Lang {
        self.ctx.lang()
    }

    /// The profile's name when it has one; `name` falls back to "You".
    pub fn person(&self) -> Option<String> {
        self.input.display_name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string)
    }

    pub fn handle(&self) -> Option<String> {
        self.input.handle.as_deref().map(|h| h.trim().trim_start_matches('@').trim()).filter(|h| !h.is_empty()).map(str::to_string)
    }

    pub fn today_year(&self) -> i32 {
        self.ctx.today().year()
    }

    pub fn cover(&self, appid: &str) -> CoverRef {
        CoverRef { appid: appid.to_string(), name: self.ctx.name(appid) }
    }
}

pub(crate) fn plain(text: impl Into<String>) -> TextPart {
    year_view::plain(text)
}

pub(crate) fn mono(text: impl Into<String>) -> TextPart {
    year_view::mono(text)
}

type Builder = fn(&Rw) -> Option<Content>;

const BUILDERS: [Builder; CHAPTER_COUNT] = [
    story::opening,
    story::number_one,
    story::podium,
    story::months,
    habits::night,
    moments::chapter,
    habits::rhythm,
    habits::devices,
    shelf::shelf,
    shelf::finished,
    achievements::chapter,
    closing::year_on_year,
    all_time::chapter,
    closing::titles,
    closing::up_next,
    share::chapter,
    closing::end,
];

fn assemble(lang: Lang, id: usize, index: usize, count: usize, scope: RewindScope, c: Content) -> RewindChapter {
    let label = if id == OPENING && matches!(scope, RewindScope::Month { .. }) { tr(lang, "Month") } else { label_of(lang, id) };
    RewindChapter {
        id: id as u32,
        index: index as u32,
        counter: tr_with(lang, "{} of {}", &[&index.to_string(), &count.to_string()]),
        label,
        kicker: c.kicker,
        headline: c.headline,
        background: id as u32,
        body: c.body,
    }
}

/// "148.5 hours", "1 hour" or "45m": the figure as a sentence says it.
pub(crate) fn hours_phrase(lang: Lang, hours: f64) -> String {
    let label = recap_hours(hours);
    match label.strip_suffix('h') {
        Some(n) => match n.parse::<i64>() {
            Ok(whole) => tr_plural(lang, whole, "{} hour", "{} hours"),
            Err(_) => tr_with(lang, "{} hours", &[n]),
        },
        None => label,
    }
}

fn period_label(lang: Lang, scope: RewindScope) -> String {
    match scope {
        RewindScope::Year { year } => year.to_string(),
        RewindScope::Month { year, month } => tr_with(lang, "{} {}", &[&month_full_n(lang, month.clamp(1, 12)), &year.to_string()]),
    }
}

pub(crate) fn recap_hours(hours: f64) -> String {
    if hours >= 10.0 {
        format!("{:.0}h", hours.round())
    } else {
        fh(hours)
    }
}

fn action_label(lang: Lang, scope: RewindScope, playable: bool) -> String {
    match (playable, scope) {
        (false, RewindScope::Year { year }) => tr_with(lang, "Your recap for {} fills in as you play", &[&year.to_string()]),
        (false, RewindScope::Month { .. }) => tr(lang, "The monthly recap fills in as you play"),
        (true, RewindScope::Year { year }) => tr_with(lang, "Play your recap for {}", &[&year.to_string()]),
        (true, RewindScope::Month { .. }) => tr(lang, "Play this month's recap"),
    }
}

fn title_of(lang: Lang, scope: RewindScope, period: &str) -> String {
    match scope {
        RewindScope::Year { .. } => tr_with(lang, "Recap for {}", &[period]),
        RewindScope::Month { .. } => tr_with(lang, "Monthly recap {}", &[period]),
    }
}

/// A saved Rewind keeps its chapters as they were, but its title, labels and screen copy follow today's wording and language, so a copy saved before a rename or in another language reads like a fresh one.
pub fn refresh_chrome(lang: Lang, view: &mut RewindView) {
    view.period_label = period_label(lang, view.scope);
    view.title = title_of(lang, view.scope, &view.period_label);
    view.action_label = action_label(lang, view.scope, view.playable);
    view.copy = copy::build(lang);
}

fn view_of(lang: Lang, scope: RewindScope, built: Vec<(usize, Content)>) -> RewindView {
    let count = built.len();
    let content = built.iter().filter(|(id, _)| ![OPENING, SHARE, END].contains(id)).count();
    let playable = content >= MIN_CONTENT_CHAPTERS;
    let period = period_label(lang, scope);
    RewindView {
        scope,
        title: title_of(lang, scope, &period),
        period_label: period,
        chapters: built.into_iter().enumerate().map(|(i, (id, c))| assemble(lang, id, i + 1, count, scope, c)).collect(),
        content_chapters: content as u32,
        playable,
        action_label: action_label(lang, scope, playable),
        copy: copy::build(lang),
    }
}

fn name_of(input: &RewindInput) -> String {
    input.display_name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map_or_else(|| tr(input.year.lang, "You"), str::to_string)
}

/// The Rewind for `scope`, with every chapter that has something true to say.
pub fn build_scope(input: &RewindInput, scope: RewindScope) -> RewindView {
    let scoped = scope::scoped(&input.year, scope);
    let view = year_view::build(&scoped);
    let ctx = Ctx::new(&scoped);
    let span = scope::span(scope);
    let w = ctx.window_facts(span);
    let rw = Rw { input, view: &view, ctx: &ctx, w: &w, span, month: matches!(scope, RewindScope::Month { .. }), name: name_of(input), badges: year_view::title_badges(&ctx) };
    let built = BUILDERS.iter().enumerate().filter_map(|(i, b)| b(&rw).map(|c| (i + 1, c))).collect();
    view_of(ctx.lang(), scope, built)
}

pub fn build(input: &RewindInput) -> RewindView {
    build_scope(input, input.scope)
}

/// The Year card's button: the newest finished month that has a Rewind to play,
/// or locked with the day the current month ends.
pub fn entry(input: &RewindInput) -> RewindEntry {
    entry_from(input.year.lang, &months(input), input.year.today)
}

fn entry_from(lang: Lang, listed: &[RewindMonth], today: NaiveDate) -> RewindEntry {
    match listed.iter().find(|m| m.playable) {
        Some(m) => RewindEntry::playing(RewindScope::Month { year: m.year, month: m.month }, tr_with(lang, "Play the {} recap", &[&month_full_n(lang, m.month)])),
        None => {
            let (year, month) = next_month(today);
            let this = month_full_n(lang, today.month());
            let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(today);
            RewindEntry { playable: false, label: tr_with(lang, "The {} recap arrives on {}", &[&this, &crate::i18n::day_phrase(lang, first, today.year(), crate::i18n::DatePrep::On)]), scope: None }
        }
    }
}

/// The month after `today`'s, as (year, month).
fn next_month(today: NaiveDate) -> (i32, u32) {
    if today.month() == 12 {
        (today.year() + 1, 1)
    } else {
        (today.year(), today.month() + 1)
    }
}

/// Finished months with play, newest first. The current month is never listed.
pub fn months(input: &RewindInput) -> Vec<RewindMonth> {
    months_known(input, &[])
}

/// `months`, taking every scope in `known` as playable without building it (a saved Rewind is one that played).
pub fn months_known(input: &RewindInput, known: &[RewindScope]) -> Vec<RewindMonth> {
    let today = input.year.today;
    let lang = input.year.lang;
    let ctx = Ctx::new(&input.year);
    scope::finished_months(&ctx, today)
        .into_iter()
        .rev()
        .map(|(year, month)| {
            let scope = RewindScope::Month { year, month };
            let (playable, action_label) = if known.contains(&scope) {
                (true, action_label(lang, scope, true))
            } else {
                let v = build_scope(input, scope);
                (v.playable, v.action_label)
            };
            let (hours, games) = scope::month_totals(&ctx, year, month);
            RewindMonth { year, month, label: period_label(lang, scope), hours_label: recap_hours(hours), games, playable, action_label }
        })
        .collect()
}

/// Finished years with play, newest first. The current year is never listed.
pub fn years(input: &RewindInput) -> Vec<RewindYear> {
    let ctx = Ctx::new(&input.year);
    scope::finished_years(&ctx, input.year.today)
        .into_iter()
        .rev()
        .map(|year| {
            let scope = RewindScope::Year { year };
            let v = build_scope(input, scope);
            let (hours, games) = scope::year_totals(&ctx, year);
            RewindYear { year, label: period_label(input.year.lang, scope), hours_label: recap_hours(hours), games, playable: v.playable, action_label: v.action_label }
        })
        .collect()
}

/// A Needs-you item for the month (or, in January, the year) that just ended.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RewindNudge {
    /// The `inbox_dismissed` key: `rewind:2026-08`, or `rewind:2026` for a year.
    pub key: String,
    /// What the item plays.
    pub scope: RewindScope,
    pub year: i32,
    /// 0 for a year's nudge.
    pub month: u32,
    /// "Your August Rewind is ready"
    pub title: String,
    /// "22.6h across 4 games. Take a look back."
    pub line: String,
    pub action_label: String,
    /// The Needs-you item's tag: "Monthly recap"
    pub kind_label: String,
    pub dismiss_label: String,
}

pub fn nudge_key(year: i32, month: u32) -> String {
    format!("rewind:{year}-{month:02}")
}

pub fn year_nudge_key(year: i32) -> String {
    format!("rewind:{year}")
}

/// The month before `today`'s, as (year, month).
fn last_month(today: NaiveDate) -> (i32, u32) {
    if today.month() == 1 {
        (today.year() - 1, 12)
    } else {
        (today.year(), today.month() - 1)
    }
}

fn nudge_line(lang: Lang, hours: f64, games: u32) -> String {
    tr_with(lang, "{} across {}.", &[&recap_hours(hours), &tr_plural(lang, i64::from(games), "{} game", "{} games")])
}

/// Needs-you nudges: the month that just ended, and in January the year that
/// just ended, each once, if it has a Rewind to play and its key isn't
/// dismissed. Older ones stay reachable from Year.
pub fn nudges(input: &RewindInput, dismissed: &BTreeSet<String>) -> Vec<RewindNudge> {
    let today = input.year.today;
    let lang = input.year.lang;
    let ctx = Ctx::new(&input.year);
    let mut out = vec![];
    let (year, month) = last_month(today);
    let key = nudge_key(year, month);
    let scope = RewindScope::Month { year, month };
    if !dismissed.contains(&key) && scope::finished_months(&ctx, today).contains(&(year, month)) && build_scope(input, scope).playable {
        let (hours, games) = scope::month_totals(&ctx, year, month);
        let name = month_full_n(lang, month);
        out.push(RewindNudge {
            key,
            scope,
            year,
            month,
            title: tr_with(lang, "The {} recap is ready", &[&name]),
            line: nudge_line(lang, hours, games),
            action_label: tr(lang, "Play this month's recap"),
            kind_label: tr(lang, "Monthly recap"),
            dismiss_label: tr(lang, "Dismiss"),
        });
    }
    let last = today.year() - 1;
    let key = year_nudge_key(last);
    let scope = RewindScope::Year { year: last };
    if today.month() == 1 && !dismissed.contains(&key) && scope::finished_years(&ctx, today).contains(&last) && build_scope(input, scope).playable {
        let (hours, games) = scope::year_totals(&ctx, last);
        out.push(RewindNudge {
            key,
            scope,
            year: last,
            month: 0,
            title: tr_with(lang, "The {} recap is ready", &[&last.to_string()]),
            line: nudge_line(lang, hours, games),
            action_label: tr_with(lang, "Play your recap for {}", &[&last.to_string()]),
            kind_label: tr_with(lang, "Recap for {}", &[&last.to_string()]),
            dismiss_label: tr(lang, "Dismiss"),
        });
    }
    out
}

/// Fills the Year view's Rewind entry points: the card's button and each
/// finished month's "Play this month's recap". The Year view itself never
/// calls the Rewind (the Rewind builds a Year view), so the caller does.
pub fn annotate(view: &mut YearView, input: &RewindInput) {
    annotate_known(view, input, &[]);
}

/// Whether any finished month is missing from `known`, so listing the months would have to build a Rewind.
pub fn has_unbuilt_months(input: &RewindInput, known: &[RewindScope]) -> bool {
    let ctx = Ctx::new(&input.year);
    scope::finished_months(&ctx, input.year.today).into_iter().any(|(year, month)| !known.contains(&RewindScope::Month { year, month }))
}

/// `annotate`, without rebuilding the months in `known` (the ones with a saved Rewind).
pub fn annotate_known(view: &mut YearView, input: &RewindInput, known: &[RewindScope]) {
    let today = input.year.today;
    let listed = months_known(input, known);
    view.card.rewind = entry_from(input.year.lang, &listed, today);
    let playable: Vec<&RewindMonth> = listed.iter().filter(|m| m.playable).collect();
    for cell in view.overview.months.iter_mut().filter(|c| c.kind == crate::year_view::CellKind::Month) {
        cell.rewind = playable
            .iter()
            .find(|m| m.month == cell.month && m.year == cell.year.unwrap_or(today.year()))
            .map(|m| RewindScopeRef { year: m.year, month: m.month, label: m.action_label.clone() });
    }
}

/// Whether `scope` may be played on `today`: a month or a year must be over.
pub fn scope_allowed(scope: RewindScope, today: NaiveDate) -> bool {
    match scope {
        RewindScope::Year { year } => scope::is_finished_year(today, year),
        RewindScope::Month { year, month } => scope::is_finished_month(today, year, month),
    }
}
