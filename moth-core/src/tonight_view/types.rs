use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::estimate::Estimate;
use crate::glow::{Glow, PullStatus};



#[derive(Debug, Clone, Default)]
pub struct ViewGame {
    pub appid: String,
    pub name: String,
    pub store: String,
    pub played_hours: f64,
    pub session_count: u32,
    pub endless: bool,
    pub wishlist: bool,
    /// The stores this game is wishlisted on (one entry per store copy of the same game).
    pub stores: Vec<String>,
    /// The day it was put on the wishlist; `None` when unknown.
    pub wishlist_added: Option<NaiveDate>,
    pub estimate: Option<Estimate>,
    pub days_quiet: Option<i64>,
    pub hours_last_14_days: f64,
    pub status: PullStatus,
    pub usual_session_hours: Option<f64>,
    pub played_today: bool,
    /// Days until release (negative once out); `None` when unknown.
    pub release_in_days: Option<i64>,
    pub hltb_main: Option<f64>,
    pub has_alert: bool,
    pub pinned_lane: Option<usize>,
    pub due: Option<NaiveDate>,
    /// Playing, endless or otherwise eligible for "Suggestions".
    pub pick_candidate: bool,
    /// Installed on this computer; `None` when nothing has been scanned, so nothing is labelled.
    pub installed: Option<bool>,
    pub hidden: bool,
    /// Marked as being played (and not finished, dropped or set aside).
    pub playing: bool,
    /// When a store sync first listed the game; `None` for a game no sync saw.
    pub owned_since: Option<crate::year_view::OwnedSince>,
}

/// A DLC of a game the user owns, with a release date from the store.
#[derive(Debug, Clone)]
pub struct DlcIn {
    pub appid: String,
    pub name: String,
    pub parent_appid: String,
    pub parent_name: String,
    /// Days until release (negative once out).
    pub release_in_days: i64,
}

#[derive(Debug, Clone)]
pub struct LiveIn {
    pub appid: String,
    pub paused: bool,
    pub started_clock: String,
    pub source_label: String,
    pub played_secs: f64,
}

#[derive(Debug, Clone)]
pub struct TonightInput {
    pub lang: crate::i18n::Lang,
    pub dlc: Vec<DlcIn>,
    pub today: NaiveDate,
    pub hour: u32,
    pub minute: u32,
    pub goals_on: bool,
    pub goal_hours: f64,
    pub lanes: usize,
    pub week_starts_sunday: bool,
    pub games: Vec<ViewGame>,
    /// Up next in order, already limited to games that can be shown.
    pub queue: Vec<String>,
    pub live: Option<LiveIn>,
    /// The appid a paired device is recording right now, if any.
    pub elsewhere_appid: Option<String>,
    pub elsewhere_raw_appid: Option<String>,
    pub day_hours: BTreeMap<NaiveDate, f64>,
    pub day_games: BTreeMap<NaiveDate, Vec<(String, f64)>>,
    pub total_session_hours: f64,
    pub session_count: usize,
    pub last_played_appid: Option<String>,
    /// planned night (ISO date) -> game
    pub reminders: HashMap<String, String>,
    /// The label of the length chip picked this evening ("1 hour"), when one was; selects that chip again on a fresh load.
    pub chosen_label: Option<String>,
    /// Goals the person made or confirmed.
    pub goals: Vec<super::GoalIn>,
    /// Hours a week over the four weeks before today, all games; a goal's pace until it has its own.
    pub recent_hours_per_week: f64,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TonightView {
    pub header: HeaderView,
    pub now: NowView,
    pub picks: PicksView,
    pub up_next: UpNextView,
    pub plan: PlanView,
    pub week: WeekView,
    pub radar: RadarView,
    /// Games played in the last 14 days but not yet this week (those are in the week's top games), most hours first.
    pub lately: Vec<LatelyItem>,
    /// Heads-up notes, most urgent kind first; the page shows the first three and offers the rest.
    pub notes: Vec<NoteItem>,
    /// "Finish before a release": goals the person made, the nearest deadline in full.
    pub goals: super::GoalsView,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HeaderView {
    /// "Saturday night"
    pub title: String,
    /// "26 Sep · 21:14"
    pub meta: String,
    pub date: String,
    pub streak: Option<StreakView>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StreakView {
    pub nights: u32,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum NowState {
    Recording,
    Paused,
    Idle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum EstimateKind {
    /// "About 11h left for you. At 7h a week you'll see the credits around 5 Oct."
    Left,
    /// Past every estimate: "the credits could roll any night now".
    PastEstimate,
    Endless,
    None,
}

/// A run of display text; `mono` marks the numbers and dates the UI sets in
/// the mono face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TextPart {
    pub text: String,
    pub mono: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct EstimateSentence {
    pub kind: EstimateKind,
    /// The hero's sentence, ready to render.
    pub parts: Vec<TextPart>,
    pub left_hours: Option<f64>,
    /// Hours a week for this game (the goal split across games at once).
    pub weekly_hours: f64,
    pub credits_date: Option<String>,
    pub credits_label: Option<String>,
    /// True when the date is the plan's own end date for this game.
    pub in_plan: bool,
    pub step: Option<String>,
    pub basis: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct NowGame {
    pub appid: String,
    pub name: String,
    pub store: String,
    pub glow: Glow,
    /// "12.4h played over 6 sessions"
    pub played_label: String,
    pub endless: bool,
    /// 0..100 for the bar, `None` without an estimate.
    pub percent: Option<u32>,
    /// "62% to credits", "No ending" or empty.
    pub percent_label: String,
    pub estimate: EstimateSentence,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct NowView {
    pub state: NowState,
    pub game: Option<NowGame>,
    /// "20:14", while live.
    pub since: Option<String>,
    /// "Steam" or "Manual", while live.
    pub source_label: Option<String>,
    pub played_secs: Option<f64>,
    /// "1h 26m", the session so far, while live.
    pub played_label: Option<String>,
    /// "3 days ago", while idle.
    pub last_played_ago: Option<String>,
    /// The game a paired device is recording, when this device is not recording that game.
    pub elsewhere: Option<NowGame>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PickView {
    pub appid: String,
    pub name: String,
    /// The pick's rule in English ("Finish today"), for the icon; `tag` is the shown, translated label.
    pub tag_key: String,
    pub tag: String,
    pub why: String,
    pub score: f64,
    pub glow: Glow,
    /// Known not installed: the card says so and has no Play button.
    pub not_installed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SlotPicks {
    pub label: String,
    pub hours: f64,
    pub picks: Vec<PickView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PickKind {
    /// About 8h left or less, not being played now; least left first.
    Short,
    /// Played before, nothing for 6 weeks or more, not finished or set aside; most hours in first.
    Stopped,
    /// In the library a while and never played, not in the queue; owned longest first.
    Gems,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct KindPicks {
    pub kind: PickKind,
    /// The tab's name: "Short games".
    pub label: String,
    /// The panel line under the tabs.
    pub line: String,
    /// Said instead of the cards when no game fits.
    pub empty_note: String,
    /// At most three, in the order named on `PickKind`.
    pub picks: Vec<PickView>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PicksView {
    /// "1.4h"
    pub usual_label: String,
    pub slots: Vec<SlotPicks>,
    /// The other kinds of suggestion besides "For you" (`slots`): short, stopped, gems, in that order.
    pub kinds: Vec<KindPicks>,
    /// Index of the chip picked this evening, so the screen opens on it; none when nothing was picked.
    pub chosen: Option<u32>,
    /// Said instead of the pick cards when no game can be picked.
    pub empty_note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UpNextItem {
    pub position: u32,
    pub appid: String,
    pub name: String,
    pub glow: Glow,
    pub progress: f64,
    pub live: bool,
    pub elsewhere: bool,
    pub wishlist: bool,
    pub played_hours: f64,
    pub left_hours: Option<f64>,
    pub days_quiet: Option<u32>,
    /// "~11h left", "nearly done" or "no estimate"
    pub meta: String,
    pub line: String,
    /// "done ~5 Oct"
    pub done_label: Option<String>,
    /// "Not installed": a quiet chip on the card. `None` when installed, unknown or on the wishlist.
    pub install_note: Option<String>,
    /// "Goal · 12 days": a flag on a game with a goal and a date. Up next stays in the person's order.
    pub goal_flag: Option<String>,
    /// The hours, length and source behind `meta`'s time left; `None` without one.
    pub basis: Option<crate::time_basis::TimeBasis>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UpNextView {
    pub summary: String,
    pub items: Vec<UpNextItem>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TickView {
    pub at: f64,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct BarView {
    pub appid: String,
    pub name: String,
    /// Position among planned games, for the lane colour.
    pub order: u32,
    pub start_at: f64,
    pub end_at: f64,
    pub left_hours: f64,
    pub live: bool,
    pub late: bool,
    pub start_label: String,
    pub end_label: String,
    /// "Now · ~11h · 5 Oct", the date alone, or empty, by bar width.
    pub sub: String,
    pub due_label: Option<String>,
    pub slack_days: Option<i32>,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DeadlineFlag {
    pub appid: String,
    pub at: f64,
    pub late: bool,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LaneView {
    pub label: String,
    pub bars: Vec<BarView>,
    pub deadlines: Vec<DeadlineFlag>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RealityCheck {
    /// "Your plan uses 14h a week. The last 4 weeks averaged 6h."
    pub text: String,
    /// "Use 6h"
    pub action: String,
    pub hours: u32,
}

/// A queued game with no length: its name and "No length yet · Steam".
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct NoLengthGame {
    pub appid: String,
    pub name: String,
    pub sub: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlanView {
    pub lanes: u32,
    pub weekly_hours: f64,
    pub per_lane_hours: f64,
    /// The pace slider's ends, in hours a week.
    pub min_hours: f64,
    pub max_hours: f64,
    /// Whole hours a week over the last four full weeks; `None` until Moth has seen four weeks.
    pub recent_hours: Option<f64>,
    /// The lowest whole pace at which no planned game misses its date; `None` when nothing has a date or no pace in range works.
    pub on_time_hours: Option<f64>,
    pub today_at: f64,
    pub ticks: Vec<TickView>,
    /// "5 months"
    pub duration_label: String,
    /// When everything is done, "12 Mar 2027".
    pub done_label: String,
    pub late_count: u32,
    pub late_label: Option<String>,
    pub note: String,
    /// When the last four weeks differ a lot from the weekly hours the plan uses (Phase 12g).
    pub reality: Option<RealityCheck>,
    pub games_planned: u32,
    /// Up next's bar line: "Everything done by 12 Mar 2027 at 6h a week, one game at a time".
    pub done_line: String,
    pub footer: String,
    /// How many queued games have no length, so the timeline leaves them out; `None` when every game has one.
    pub no_length: Option<String>,
    /// Those games, in queue order, for the "Type game lengths" dialog. No length is ever guessed for them.
    pub no_length_games: Vec<NoLengthGame>,
    pub lane_rows: Vec<LaneView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum TileState {
    Played,
    Empty,
    Planned,
    Free,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TileGame {
    pub appid: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WeekTile {
    pub date: String,
    pub weekday: String,
    pub day_of_month: u32,
    /// Under the cover: "2.1h" played, the planned game, "free" or "–".
    pub hours_label: String,
    pub state: TileState,
    pub today: bool,
    pub game: Option<TileGame>,
    pub can_remind: bool,
    pub reminder: bool,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GoalView {
    pub hours: f64,
    /// "14h"
    pub label: String,
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WeekView {
    pub range_label: String,
    /// "9.5h"
    pub total_label: String,
    /// "of 14h played", or "played · 2 nights left" with goals off.
    pub of_label: String,
    pub note: String,
    pub goal: Option<GoalView>,
    pub vs_last_hours: f64,
    /// "+1.2h vs last week"
    pub vs_last_label: String,
    pub tiles: Vec<WeekTile>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RadarItem {
    pub appid: String,
    pub name: String,
    pub glow: Glow,
    pub date: String,
    pub day_of_month: u32,
    /// "Oct"
    pub month: String,
    pub out: bool,
    pub days_until: i32,
    /// "Out yesterday", "In 3 days"
    pub when: String,
    /// "~12h", from HowLongToBeat's main time.
    pub line: String,
    pub in_up_next: bool,
    pub alert: bool,
    /// For a DLC: the owned game it belongs to. Its card is what opens, and there is no alert or queue action.
    pub dlc_of: Option<DlcOf>,
    /// The stores it is wishlisted on; empty for DLC.
    pub stores: Vec<String>,
    /// "2025" when the release is not this year, else empty.
    pub year: String,
    /// "Added 2 Nov 2025"; empty when the day is unknown.
    pub added_text: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DlcOf {
    pub appid: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RadarView {
    pub subtitle: String,
    pub items: Vec<RadarItem>,
    pub total: u32,
    /// Always empty now: every wishlisted game is in `items`.
    pub more: Vec<RadarMoreItem>,
    pub orders: RadarOrders,
}

/// The three sorts of the Wishlist, each as appids in order: the panel only picks one.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RadarOrders {
    /// Out newest first, then upcoming soonest first, then undated.
    pub release: Vec<String>,
    pub name: Vec<String>,
    /// Newest first; games with no known day last.
    pub added: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RadarMoreItem {
    pub appid: String,
    pub name: String,
    /// "TBA", "Out today", "Out now" or a date like "12 Nov".
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LatelyItem {
    pub appid: String,
    pub name: String,
    /// "4.5h in 2 weeks"
    pub hours_label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    JustOut,
    NearEnd,
    GoingDark,
    GoneQuiet,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct NoteItem {
    pub appid: String,
    pub name: String,
    pub kind: NoteKind,
    /// "Newly released", "Near the end", "Going inactive" or "Not played lately".
    pub kind_label: String,
    /// "Hades is out", "Hades is 1.5h from the end"
    pub title: String,
    pub line: Vec<TextPart>,
}
