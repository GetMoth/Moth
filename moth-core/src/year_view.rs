//! The Year screen's view: the year card, Overview, Sessions and Time tabs
//! (v20 §8.4). Plain data in, plain data out: dates and the clock are inputs,
//! session times arrive as local wall-clock times already, and every label is
//! built here so no platform repeats the number formatting.

mod acquired;
mod card;
mod empty;
mod collection;
pub(crate) mod dates;
mod facts;
mod games;
mod glance;
mod live;
mod overview;
mod platforms;
mod progress;
mod shared;
mod sessions;
mod standing;
mod taste;
mod time;
mod untracked;

use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};

use crate::i18n::Lang;

pub use crate::tonight_view::TextPart;

pub(crate) use facts::{mono, plain, same_day_in_year, Ctx, Span, WindowFacts};

pub const MAX_WEEK_OFFSET: i64 = 52;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum YearWindow {
    /// The screen opens on This month, then offers This year and All time (Nenad, 2026-10-15). The
    /// Rust default stays the year because Rewind's year scope is built from `YearQuery::default()`.
    Month,
    #[default]
    Year,
    /// Everything Moth has recorded; brought back 2026-10-15 after v20 removed it.
    All,
}

/// What the screen is looking at. `month` is months back from this one and
/// only matters for the month window; `chapter` is a calendar month (1-12)
/// of the Overview chapter (with `chapter_year` in the all-time window); `week` is weeks back from this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct YearQuery {
    pub window: YearWindow,
    pub month: i32,
    pub chapter: Option<u32>,
    /// The chapter's calendar year; only the all-time window reads it, where months of every year
    /// are chapters and `chapter` alone is ambiguous.
    pub chapter_year: Option<i32>,
    #[cfg_attr(any(test, feature = "ts"), ts(type = "number"))]
    pub week: i64,
}

/// One recorded, logged or placed stretch of play, in local wall-clock time.
#[derive(Debug, Clone)]
pub struct YearSession {
    pub id: i64,
    /// The game's primary copy, so copies of one game add up.
    pub appid: String,
    pub start: NaiveDateTime,
    pub end: Option<NaiveDateTime>,
    pub minutes: f64,
    /// `auto`, `manual` or `untracked`.
    pub kind: String,
    pub source: Option<String>,
    pub device: String,
    /// The store of the copy played (`stores::store_of`).
    pub store: String,
    pub edited: bool,
    pub recovered: bool,
    /// Only while still unanswered: not kept, not edited.
    pub clock_off: Option<crate::events::ClockOff>,
}

/// When a game reached the library, as far as store syncs can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Acquired {
    /// No store sync saw it (hand-registered), or none to compare against.
    #[default]
    Unknown,
    /// Present at its store's first sync: owned before Moth looked.
    AlreadyHad,
    /// First seen in a later sync, on this day.
    Added(NaiveDate),
}

#[derive(Debug, Clone, Default)]
pub struct YearGame {
    pub appid: String,
    pub name: String,
    pub genres: Vec<String>,
    pub endless: bool,
    pub finished_on: Option<NaiveDate>,
    pub finished_before_moth: bool,
    pub set_aside: bool,
    pub dropped: bool,
    /// Everything the game has, recorded or not.
    pub lifetime_hours: f64,
    pub hours_left: Option<f64>,
    pub playing: bool,
    /// Stores the game's copies live on, primary copy first.
    pub stores: Vec<String>,
    /// HowLongToBeat main story, hours.
    pub hltb_main: Option<f64>,
    /// From Steam's release date; None when unknown or not a plain date.
    pub release_year: Option<i32>,
    pub acquired: Acquired,
    /// Derived and hand-made tags.
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct YearInput {
    pub lang: Lang,
    pub today: NaiveDate,
    pub query: YearQuery,
    pub week_starts_sunday: bool,
    pub goals_on: bool,
    pub goal_hours: f64,
    pub display_name: Option<String>,
    /// Address of the profile picture, when there is one; the caller owns the file.
    pub avatar_url: Option<String>,
    /// Finishes on or before this day are setup, not 2026 finishes.
    pub tracking_since: Option<NaiveDate>,
    pub sessions: Vec<YearSession>,
    pub games: Vec<YearGame>,
    /// Store-hours differences, pending and answered.
    pub untracked: Vec<UntrackedIn>,
    /// The session being recorded right now.
    pub live: Option<LiveSession>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct YearView {
    pub window: WindowView,
    /// "Moth has been watching since 13 Aug." while the year has days before that.
    pub watching_note: Option<String>,
    pub card: card::CardView,
    pub overview: overview::OverviewView,
    pub sessions: sessions::SessionsView,
    pub time: time::TimeView,
    pub games: games::GamesView,
    pub collection: collection::CollectionView,
    pub platforms: platforms::PlatformsView,
    pub taste: taste::TasteView,
    /// What each tab says when none of its sections has anything to show.
    pub empty: empty::EmptyLines,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WindowView {
    pub window: YearWindow,
    pub month: i32,
    pub has_data: bool,
    pub prev_month_available: bool,
}

pub use crate::rewind_view::RewindEntry;
pub use card::{CardStat, CardView, DeltaChip, Identity, TopGame};
pub use glance::{GlanceCard, ShelfBalance};
pub use progress::{ProgressGroup, ProgressKind, ProgressStat, SameTop, ProgressStrip, ProgressUnit, ProgressZoom, ZoomBar, ZoomSpan};
pub use overview::{CellKind, Chapter, ChapterGame, ChapterNav, CoverRef, MonthCell, OverviewView, RewindScopeRef};
pub use acquired::{acquisitions, combine as combine_acquired, owned_since, pending_batches, Batch, Decision, OwnedSince, ASK_ABOVE};
pub use standing::{PlayerType, TitleBadge};
pub use collection::*;
pub use games::*;
pub use platforms::*;
pub use taste::*;
pub use empty::EmptyLines;
pub use live::{LiveSession, LIVE_ID};
pub use untracked::{UntrackedIn, UntrackedState, UntrackedStatus, CHOOSE_DAYS};
pub use sessions::{ColumnPart, DayLog, KeyGame, SessionItem, SessionsView, UntrackedRow, WeekColumn, SessionsWeek};
pub use time::{AxisTick, BeforeMoth, DayPart, HeatCell, HeatChart, HeatWeek, HourBar, HourChart, KeyFigure, LengthBucket, LengthChart, MonthHoursBar, MonthsChart, Point, RunningChart, TimeView, WeekChart, WeekdayCircle};

pub fn build(input: &YearInput) -> YearView {
    let with_live = live::with_live(input);
    let input = with_live.as_ref().unwrap_or(input);
    let ctx = Ctx::new(input);
    let all = input.query.window == YearWindow::All;
    let window = if all { ctx.library_facts(ctx.window_span()) } else { ctx.window_facts(ctx.window_span()) };
    let year = ctx.window_facts(ctx.year_span());
    let whole = if all { &window } else { &year };
    let history = Span { from: ctx.first_day.map_or(ctx.year_span().from, |d| d.min(ctx.year_span().from)), to: ctx.today() };
    let kind = standing::kind(&ctx, whole);
    YearView {
        window: WindowView {
            window: input.query.window,
            month: input.query.month.clamp(-facts::MAX_MONTH_OFFSET, 0),
            has_data: !ctx.sessions.is_empty(),
            prev_month_available: ctx.prev_month_available(),
        },
        watching_note: ctx.watching_note(),
        card: card::build(&ctx, &window),
        overview: overview::build(&ctx, if all { history.from } else { year.span.from }, &window, kind),
        sessions: sessions::build(&ctx),
        time: time::build(&ctx, &window, whole),
        games: games::build(&ctx, &window),
        collection: collection::build(&ctx, &window, whole),
        platforms: platforms::build(&ctx, &window),
        taste: taste::build(&ctx, &window),
        empty: empty::lines(input.lang),
    }
}

/// The sessions of one day (with the one being recorded), for Stats › Day by day's day sheet.
pub fn build_day(input: &YearInput, day: NaiveDate) -> DayLog {
    let with_live = live::with_live(input);
    let input = with_live.as_ref().unwrap_or(input);
    sessions::day_log(&Ctx::new(input), day)
}

/// Tonight's Last 7 nights panel: seven days ending today (or the seven before, per `week`) and this calendar week's palette, without building the rest of Year.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct NightsView {
    pub sessions: sessions::SessionsView,
    /// This calendar week's key games, whichever nights `sessions` shows; Tonight's Week panel colours its days by them.
    pub top: Vec<KeyGame>,
}

pub fn build_nights(input: &YearInput) -> NightsView {
    let with_live = live::with_live(input);
    let input = with_live.as_ref().unwrap_or(input);
    let ctx = Ctx::new(input);
    let sessions = sessions::build_rolling(&ctx);
    let top = if input.query.week == 0 {
        sessions::build(&ctx).week.palette
    } else {
        let mut now = input.clone();
        now.query.week = 0;
        sessions::build(&Ctx::new(&now)).week.palette
    };
    NightsView { sessions, top }
}

/// The year's titles, for Rewind chapter 14 and its streak moment; the Year page no longer shows them.
pub(crate) fn title_badges(ctx: &Ctx) -> Vec<TitleBadge> {
    let facts = if ctx.input.query.window == YearWindow::All { ctx.library_facts(ctx.window_span()) } else { ctx.window_facts(ctx.year_span()) };
    standing::badges(ctx, &facts)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tab_tests;
