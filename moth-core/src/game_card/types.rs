
use chrono::NaiveDate;
use serde::Serialize;

use crate::achievements::Achievement;
use crate::same_game::SameGameAction;
use crate::estimate::Estimate;
use crate::glow::Glow;
use crate::i18n::Lang;
use crate::plan::Plan;
use crate::recon::Mismatch;
use crate::stats::WeekStart;
use crate::status::Status;
use crate::tonight_view::TextPart;
use crate::week_picks::{DateChip, WeekPick};



#[derive(Debug, Clone, Default)]
pub struct CardCopy {
    pub appid: String,
    pub store: String,
    pub hours: f64,
    /// One of the `OWNERSHIP` keys; empty means Digital.
    pub ownership: String,
}

/// How a session came to be: seen by the watcher or a store (Recorded), added by hand (Logged), or
/// run from Moth's own timer (Timer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SessionKind {
    #[default]
    Recorded,
    Logged,
    Timer,
}

impl SessionKind {
    pub fn label(self) -> &'static str {
        match self {
            SessionKind::Recorded => "Recorded",
            SessionKind::Logged => "Logged",
            SessionKind::Timer => "Timer",
        }
    }
}

/// Why a game is out of the Library grid: "Not a game" also leaves it out of the statistics,
/// "Hide game" only hides it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum HideReason {
    NotAGame,
    DontWant,
}

impl HideReason {
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "not_a_game" => Some(Self::NotAGame),
            "dont_want" => Some(Self::DontWant),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CardSession {
    pub id: i64,
    pub day: NaiveDate,
    /// "21:14"
    pub clock: String,
    pub minutes: f64,
    pub device: String,
    pub kind: SessionKind,
    pub edited: bool,
    pub recovered: bool,
    pub clock_off: Option<crate::events::ClockOff>,
}

#[derive(Debug, Clone, Copy)]
pub struct CardLive {
    pub paused: bool,
    pub elapsed_hours: f64,
    /// Index into the card's copies of the one being played; the first copy when unknown.
    pub copy: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct CardAchievements {
    pub total: usize,
    pub unlocked: usize,
    pub last_unlocked: Option<NaiveDate>,
    /// Per achievement, when the store gave global percentages; empty otherwise.
    pub list: Vec<Achievement>,
    pub source: String,
}

#[derive(Debug, Clone, Default)]
pub struct CardDetails {
    pub developer: Option<String>,
    pub release_date: Option<NaiveDate>,
    pub release_text: Option<String>,
    pub genres: Vec<String>,
    pub critics: Option<String>,
    pub latest_update: Option<String>,
    pub from_hltb: bool,
    /// Who the rows above came from ("Steam", "Epic"); `None` when no provider gave any.
    pub source: Option<String>,
}

/// Where a game is installed, from the installed-games scan.
#[derive(Debug, Clone, Default)]
pub struct CardInstall {
    /// The launcher that found it: "Steam", "Heroic"...
    pub source: String,
    /// The store of the installed copy.
    pub store: String,
    /// The install folder's own name ("Hades"), never the whole path.
    pub folder: Option<String>,
}

/// What was decided about the entry being a game: the label ("Game", "Soundtrack"), whether it is
/// kept out of the Library, whether the person made the call, and the add-ons that belong to it.
#[derive(Debug, Clone, Default)]
pub struct CardKind {
    pub label: String,
    pub hidden: bool,
    pub by_user: bool,
    pub includes: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CardGame {
    pub family_shared: bool,
    pub appid: String,
    pub name: String,
    pub status: Option<Status>,
    /// Hours across every copy with the user's fix applied, without the live session.
    pub played_hours: f64,
    /// What Moth holds before the fix.
    pub tracked_hours: f64,
    pub estimate: Option<Estimate>,
    pub hltb: [Option<f64>; 3],
    pub goal_hltb: [Option<f64>; 3],
    /// Where `hltb` came from; a typed main-story time is `Person` and is the only length.
    pub time_source: crate::estimate::TimeSource,
    /// Why HowLongToBeat lengths couldn't be fetched at the last run, while that holds.
    pub hltb_problem: Option<crate::hltb_problem::Problem>,
    /// The length the person chose for the estimate; counts only while `time_source` is HowLongToBeat.
    pub length_choice: crate::goal::Length,
    pub up_next: Option<usize>,
    pub days_quiet: Option<i64>,
    pub hours_last_14_days: f64,
    pub release_alert: bool,
    /// `steam`, `gog` or `epic` when a store's wishlist put this game on the wishlist.
    pub wishlist_origin: Option<String>,
    pub pinned_lane: Option<usize>,
    pub due: Option<NaiveDate>,
    pub ownership: String,
    pub leaves_on: Option<NaiveDate>,
    pub kind: Option<CardKind>,
    /// Finished before Moth began watching; only meaningful while the status is Finished.
    pub finished_before_moth: bool,
    pub hidden: bool,
    /// `None` when not installed on this computer.
    pub install: Option<CardInstall>,
}

#[derive(Debug, Clone)]
pub struct CardInput {
    pub lang: Lang,
    pub today: NaiveDate,
    pub week_start: WeekStart,
    pub game: CardGame,
    pub copies: Vec<CardCopy>,
    pub sessions: Vec<CardSession>,
    pub live: Option<CardLive>,
    pub other_live: bool,
    pub plan: Plan,
    pub store_check: Vec<Mismatch>,
    pub achievements: Option<CardAchievements>,
    pub achievements_on: bool,
    pub details: CardDetails,
    pub release: ReleaseInput,
    pub goal: Option<CardGoal>,
    /// This device's idle stop in minutes, for the Sessions tab's line; `None` on a phone.
    pub idle_minutes: Option<u32>,
}

/// The goal a game has, with what the maths needs beyond the card's own sessions.
#[derive(Debug, Clone)]
pub struct CardGoal {
    pub goal: crate::goal::GameGoal,
    pub target: Option<NaiveDate>,
    /// Hours a week over the last four weeks, all games.
    pub recent_per_week: f64,
    /// The goal waits for a release (wishlist game or DLC) that has no date yet: no day, nothing late.
    pub waits_for_release: bool,
}

/// A wishlist game a finish-by date could wait for.
#[derive(Debug, Clone, Default)]
pub struct ReleaseCandidate {
    pub appid: String,
    pub name: String,
    /// Steam's release date when it is a calendar date.
    pub day: Option<NaiveDate>,
}

/// The wishlist and the finish-by link, for the card's "Before a release" choice.
#[derive(Debug, Clone, Default)]
pub struct ReleaseInput {
    pub wishlist: Vec<ReleaseCandidate>,
    /// The wishlist game this game's finish-by date follows.
    pub linked: Option<String>,
    /// The release date moved since the card was last seen: (from, to, the store that gave the new day).
    pub moved: Option<(NaiveDate, NaiveDate, crate::stores::Store)>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CopiesLine {
    /// "2 copies · Steam, GOG"
    pub label: String,
    pub stores: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CardHeader {
    pub appid: String,
    pub name: String,
    pub glow: Glow,
    pub status: Status,
    /// "Recording now", "Paused" or the status.
    pub status_label: String,
    pub status_icon: String,
    pub live: bool,
    /// "Team Cherry · 2025"; "—" for what isn't known.
    pub meta: String,
    pub copies: Option<CopiesLine>,
    /// "Shared" and "From a family member's Steam library" for a game the key does not list as owned.
    pub shared_tag: Option<String>,
    pub shared_line: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PlayKind {
    Start,
    Pause,
    Resume,
    Switch,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlayAction {
    pub kind: PlayKind,
    pub label: String,
    pub icon: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StatusOption {
    pub status: Status,
    pub label: String,
    pub icon: String,
    pub current: bool,
    /// Never played only fits a game with no play, and Playing one with some.
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UpNextAction {
    pub on: bool,
    /// 1-based place in Up next while the game is in it.
    pub position: Option<u32>,
    /// "Queue", or "Up next · 2" while in the queue.
    pub label: String,
    pub short_label: String,
    pub long_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExtraAction {
    /// Release alert, for wishlist games.
    Bell { on: bool, label: String, icon: String },
    LogTime { label: String },
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CardActions {
    pub play: Option<PlayAction>,
    /// Empty for wishlist games.
    pub status_options: Vec<StatusOption>,
    pub up_next: Option<UpNextAction>,
    pub extra: ExtraAction,
    /// Whether the finish predates Moth; `None` unless the game is finished.
    pub finished_before_moth: Option<bool>,
    /// Kept out of the Library by the person's "Hide from library".
    pub hidden: bool,
    /// Why the game is out of the Library grid, when it is; "Show again" undoes either.
    pub hide_reason: Option<HideReason>,
    /// A wishlist game: the action row shows the bell instead of Log time.
    pub is_wishlist: bool,
    /// "Set a goal": a wishlist game not out yet can be raced with an owned game. `None` otherwise.
    pub goal_before: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum FixKind {
    AddMissed,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CardAlert {
    StoreHours {
        /// The copy whose store disagrees; pass it back with the action.
        appid: String,
        store: String,
        store_minutes: i64,
        diff_hours: f64,
        text: String,
        ignore_label: String,
        /// Absent when there is nothing to add: Moth counted more, or Needs-you already asks about the hours.
        fix_label: Option<String>,
        fix_kind: Option<FixKind>,
    },
    Subscription { text: String, urgent: bool },
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CardTab {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Plain,
    Good,
    Late,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct BigStat {
    pub label: String,
    pub value: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct BarSegment {
    pub label: String,
    /// Width as a share of the whole bar, 0..1.
    pub width: f64,
    /// `copy_0`.. for the colour.
    pub colour_key: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct BarMark {
    /// "Main story"
    pub name: String,
    /// "32h"
    pub hours_label: String,
    pub at: f64,
    /// `main`, `extras` or `full`.
    pub colour_key: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProgressBar {
    pub segments: Vec<BarSegment>,
    pub marks: Vec<BarMark>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SlotOption {
    pub label: String,
    /// 0-based lane; `None` is Auto.
    pub lane: Option<u32>,
    pub on: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LateCallout {
    pub text: String,
    /// Not already first in Up next.
    pub can_move_to_front: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlanSection {
    /// "Slot 1 · done 5 Oct", "On track · 12 days to spare" or "Late by 9 days".
    pub status_label: String,
    pub tone: Tone,
    pub slots: Vec<SlotOption>,
    pub finish_by: Option<String>,
    /// The Finish by chips, in date order.
    pub finish_by_chips: Vec<DateChip>,
    /// The weeks "Pick a week…" lists.
    pub week_choices: Vec<WeekPick>,
    pub late: Option<LateCallout>,
    pub goal: GoalSection,
    /// "Before a release": `None` when there is no wishlist game to offer and none chosen.
    pub release: Option<PlanRelease>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GoalChoice {
    pub key: String,
    pub label: String,
    pub on: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GoalActive {
    /// "Finish my run" or "A new run"
    pub mode_label: String,
    /// "3 Oct"; none while the goal has no date.
    pub by_label: Option<String>,
    /// 0.0 to 1.0 of the way through the length.
    pub fraction: f64,
    pub stats: Vec<BigStat>,
    pub verdict: String,
    pub tone: Tone,
    /// The link to the Tonight page's goals: "Open in Plan".
    pub open_label: String,
}

/// The card's Goal row: the running goal (if any) and the choices its setup offers.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GoalSection {
    pub active: Option<GoalActive>,
    pub modes: Vec<GoalChoice>,
    /// Empty when the game has no length to race.
    pub lengths: Vec<GoalChoice>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlanRelease {
    /// "A date"
    pub date_label: String,
    /// "Before a release"
    pub release_label: String,
    /// Upcoming wishlist games, soonest first, undated last.
    pub options: Vec<ReleaseOption>,
    pub chosen: Option<ChosenRelease>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ReleaseVerdict {
    /// "8 days to spare" or "Late by 3 days"
    pub label: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ReleaseOption {
    pub appid: String,
    pub name: String,
    /// "14 Oct" or "No date yet"
    pub date_label: String,
    /// "In 18 days" or "On your wishlist"
    pub when_label: String,
    pub verdict: Option<ReleaseVerdict>,
    pub pickable: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ReleaseMoved {
    /// "Slay the Spire 2 moved from 14 Oct to 2 Nov. Finish by moved with it."
    pub text: String,
    /// "From Steam"
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ReleaseTrack {
    /// Where the game is done and where the release falls, 0..1 along the longer of the two spans from today.
    pub done_fraction: f64,
    pub end_fraction: f64,
    pub today_label: String,
    pub done_label: String,
    pub end_label: String,
    pub late: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ChosenRelease {
    pub appid: String,
    pub name: String,
    /// "Before Slay the Spire 2", or the plain date once the release has lost its date.
    pub title: String,
    pub date_label: String,
    /// "in 18 days" or "Slay the Spire 2 has no date now"
    pub sub: String,
    pub has_date: bool,
    pub track: Option<ReleaseTrack>,
    pub moved: Option<ReleaseMoved>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum WherePartKind {
    Store,
    Device,
    HandLogged,
    BeforeMoth,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WherePart {
    pub kind: WherePartKind,
    /// The device's brand id (`pc`, `steam_deck`, `playstation`...) for a device part.
    pub logo: Option<String>,
    pub label: String,
    pub hours_label: String,
    pub share_label: String,
    pub flex: f64,
    pub colour_key: String,
    /// Copy role for stores; empty for devices.
    pub role: Option<String>,
    pub icon: Option<String>,
    /// "Unofficial · Experimental" next to hours that came from an unofficial connector (Phase 15).
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WhereRow {
    pub label: String,
    pub parts: Vec<WherePart>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WhereHours {
    /// One bar: before-Moth hours first, then each device's recorded hours, then hand-logged hours.
    pub bar: Vec<WherePart>,
    pub rows: Vec<WhereRow>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Overview {
    pub stats: Vec<BigStat>,
    pub bar: Option<ProgressBar>,
    pub sentence: Vec<TextPart>,
    pub plan: Option<PlanSection>,
    pub where_hours: Option<WhereHours>,
    /// `None` when the store has no achievements for this game, or they are switched off.
    pub achievements: Option<OverviewAchievements>,
    /// Typing a main-story time: offered when no source has one, and to change one typed earlier.
    pub main_time: Option<MainTimeEntry>,
    /// The time-to-beat lengths that exist (main story, main + extras, 100%) and where they came from.
    pub lengths: Option<CardLengths>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CardLengths {
    /// Only the lengths the source gave, in this order: `main`, `extras`, `full`. A typed time is `main` alone.
    pub parts: Vec<LengthPart>,
    /// "Times from HowLongToBeat." / "Times from IGDB." / "Main story time typed by you."
    pub source: String,
    /// Which of these lengths the estimate counts.
    pub choice: LengthChoice,
}

/// The "Length that counts" control: a per-game choice among the HowLongToBeat lengths.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LengthChoice {
    /// "Length that counts"
    pub label: String,
    /// What the person chose: `main`, `extras` or `complete`.
    pub selected: String,
    /// What the estimate really counts after a missing time falls back to a shorter one.
    pub used: String,
    pub options: Vec<LengthOption>,
    /// False when the lengths do not come from HowLongToBeat; `note` says why.
    pub enabled: bool,
    /// Why the control is off, or why the chosen length is not the one counted.
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LengthOption {
    /// `main`, `extras` or `complete`.
    pub key: String,
    /// "Main story", "Main + extras", "Completionist"
    pub label: String,
    /// "12h", or `None` when this game has no time for the length.
    pub hours_label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LengthPart {
    /// `main`, `extras` or `full`.
    pub key: String,
    /// "Main story", "main + extras", "100%"
    pub label: String,
    /// "12h"
    pub hours_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct MainTimeEntry {
    /// "Main story"
    pub label: String,
    /// The time typed earlier, in hours; `None` when there is none yet.
    pub hours: Option<f64>,
    /// Why there is no length and what to do; `None` once a time is typed.
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AchievementLine {
    pub id: String,
    pub name: Option<String>,
    pub unlocked: bool,
    pub percent: Option<f64>,
    pub percent_label: Option<String>,
    pub unlocked_on: Option<String>,
    /// The rarest one earned.
    pub rarest: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct OverviewAchievements {
    pub earned: u32,
    pub total: u32,
    /// "31 / 49"
    pub line: String,
    pub percent: u32,
    /// The most recently earned, newest first, when the store gave dates; empty otherwise.
    pub latest: Vec<AchievementLine>,
    pub rarest: Option<AchievementLine>,
    /// "See all 49": every achievement, earned first, rarest first within each.
    pub all: Vec<AchievementLine>,
    pub see_all_label: String,
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum MonthTier {
    Top,
    Other,
    Empty,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct MonthBar {
    pub letter: String,
    /// 0..100, the column's height.
    pub height: f64,
    pub tier: MonthTier,
    /// "Sep · 12.4h"
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SessionEntry {
    #[cfg_attr(any(test, feature = "ts"), ts(type = "number"))]
    pub id: i64,
    pub time: String,
    pub device: String,
    /// The device's brand id, as `moth_core::devices::device_logo` names it.
    pub logo: String,
    pub icon: String,
    pub kind: SessionKind,
    pub kind_label: String,
    pub length_label: String,
    pub minutes: f64,
    pub edited: bool,
    /// Its end was set when Moth recovered after a crash or restart.
    pub recovered: bool,
    /// The device that wrote it had a clock that looked wrong, and by about how many minutes; gone once the times are kept or edited.
    pub clock_off: Option<crate::events::ClockOff>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SessionDay {
    pub day: String,
    pub day_label: String,
    pub total_label: String,
    pub sessions: Vec<SessionEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SessionLine {
    pub day_label: String,
    pub time: String,
    pub device: String,
    pub icon: String,
    pub length_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FixHours {
    /// How time is added: hours from before Moth (the total moves, no month does) or a missed
    /// session (dated, counted in its month and year like a recorded one). Nenad, 2026-10-15.
    pub modes: Vec<FixMode>,
    /// The total as shown, one decimal.
    pub value: f64,
    pub step: f64,
    pub can_step_down: bool,
    pub has_adjustment: bool,
    pub tracked_hours: f64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FixMode {
    /// `before` or `session`.
    pub id: String,
    pub label: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SessionsTab {
    pub count: u32,
    /// "13 sessions"
    pub count_label: String,
    pub last_line: String,
    pub months: Vec<MonthBar>,
    pub recent: Vec<SessionLine>,
    /// The latest sessions grouped by day, newest first.
    pub days: Vec<SessionDay>,
    /// "Show 12 earlier sessions" when more than `days` shows.
    pub more_label: Option<String>,
    /// The month with the most hours, if any: index into `months`.
    pub busiest_month: Option<u32>,
    /// "8 earlier sessions"
    pub earlier_label: Option<String>,
    pub fix: FixHours,
    /// "A session ends after 45 min with no input.", where an idle stop applies.
    pub idle_line: Option<String>,
}

/// A page of grouped sessions for the game card's Sessions tab, newest first.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SessionsPage {
    pub days: Vec<SessionDay>,
    /// Remaining sessions beyond `shown`, if any.
    pub more_label: Option<String>,
    pub shown: u32,
    pub total: u32,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RarityBand {
    pub key: String,
    pub label: String,
    /// "over 50%"
    pub range: String,
    /// "3/12"
    pub count_label: String,
    pub fill: f64,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct AchievementsTab {
    /// "23 of 46"
    pub line: String,
    /// "50%"
    pub percent_label: String,
    pub percent: u32,
    /// Empty until the store gives global percentages.
    pub bands: Vec<RarityBand>,
    pub rarest: Option<String>,
    pub next_easiest: Option<String>,
    pub last: Option<String>,
    /// "Source: Steam"
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct OwnershipChip {
    pub key: String,
    pub label: String,
    pub icon: String,
    pub on: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct OwnershipNote {
    pub text: String,
    pub icon: String,
    pub urgent: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DetailRow {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct KindAction {
    pub label: String,
    /// `game`, `not_game`, or `None` to let Moth decide again.
    pub choice: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct KindBlock {
    /// "Game", "Soundtrack", "Demo"...
    pub label: String,
    pub note: String,
    /// "Includes: Content, Digital Soundtrack".
    pub includes: Option<String>,
    pub actions: Vec<KindAction>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ComputerSection {
    pub installed: bool,
    /// "Installed · Epic · ZenlessZoneZero" or "Not installed".
    pub summary: String,
    pub store: Option<String>,
    pub launcher: Option<String>,
    pub folder: Option<String>,
    /// No source for an install size yet.
    pub size_label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CopyRow {
    pub appid: String,
    pub store: String,
    pub hours: f64,
    pub hours_label: String,
    pub ownership: String,
    pub ownership_label: String,
    pub ownership_icon: String,
    /// "Main copy" on the most-played copy of a game owned more than once; empty otherwise.
    pub role_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct OwnershipOption {
    pub key: String,
    pub label: String,
    pub icon: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CopiesSection {
    pub count_label: String,
    pub rows: Vec<CopyRow>,
    pub options: Vec<OwnershipOption>,
    /// "Moth counts these as one game…", with 2+ copies.
    pub merged_line: Option<String>,
    pub can_split: bool,
    pub can_add_copy: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CardAbout {
    /// "Details from Epic", only when a provider gave something.
    pub source_label: Option<String>,
    /// Only the rows that have a value.
    pub rows: Vec<DetailRow>,
    /// One line instead of the rows when none is filled.
    pub empty_line: Option<String>,
    pub can_look_up: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct InMothSection {
    /// The copy whose cover the game shows; the cover itself comes from the covers API.
    pub cover_appid: String,
    pub can_change_cover: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DetailsSections {
    pub computer: ComputerSection,
    pub copies: CopiesSection,
    pub about: CardAbout,
    pub in_moth: InMothSection,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DetailsTab {
    pub sections: DetailsSections,
    /// Empty for wishlist games.
    pub ownership: Vec<OwnershipChip>,
    /// Whether Moth counts this as a game, and the way to change that. `None` for wishlist games.
    pub kind: Option<KindBlock>,
    pub ownership_note: Option<OwnershipNote>,
    /// "Installed · Steam · Hades" or "Not installed". `None` for wishlist games.
    pub install_line: Option<String>,
    /// "Steam wishlist" when a store's wishlist put this game here. `None` otherwise.
    pub wishlist_line: Option<String>,
    pub rows: Vec<DetailRow>,
    pub source_line: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GameCardView {
    pub appid: String,
    pub header: CardHeader,
    pub actions: CardActions,
    pub alerts: Vec<CardAlert>,
    /// `None` for wishlist games, which have no copies to link.
    pub same_game: Option<SameGameAction>,
    pub tabs: Vec<CardTab>,
    pub overview: Overview,
    pub sessions: Option<SessionsTab>,
    pub achievements: Option<AchievementsTab>,
    pub details: DetailsTab,
    /// A released wishlist game's price story: a Deals view holding just this game (its state says off, refused key, checking or ready); `None` for owned or unreleased games. Filled where the price data lives.
    pub price: Option<crate::deals_view::DealsView>,
}
