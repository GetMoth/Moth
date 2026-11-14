//! Placing the hours a store reports but Moth never saw (Phase 8, Gate 2).
//! Pure: snapshots, sessions, "Moth ran" days and earlier answers in; the
//! questions to ask, the checks on an answer and the sessions to create out.

use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeZone, Timelike};
use serde::{Deserialize, Serialize};

use crate::domain::{Session, Snapshot};
use crate::format::fhm_l;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::planner::{find_gaps, MIN_GAP_MINUTES};

pub const FALLBACK_START_HOUR: u32 = 20;
const MIN_DAY_MINUTES: i64 = 30;
const DAY_MINUTES: i64 = 24 * 60;
/// The most Moth suggests on one day; a person can still choose more.
const SANE_DAY_MINUTES: i64 = 16 * 60;
const SUM_TOLERANCE_MINUTES: i64 = 1;
const SLOT_STEP_MINUTES: i64 = 15;

/// The person's time zone as the maths needs it, one answer per instant and per
/// wall-clock time, so a day with a clock change is not given a single offset.
/// Every chrono zone is one (`Local` in the app, a fixed or test zone in tests).
pub trait Zone {
    /// The offset in force at an instant.
    fn offset_at(&self, instant: DateTime<FixedOffset>) -> FixedOffset;
    /// A wall-clock time as a stamp; one that does not exist moves to the first moment that does.
    fn stamp(&self, local: NaiveDateTime) -> Result<DateTime<FixedOffset>, String>;
}

impl<Tz: TimeZone> Zone for Tz {
    fn offset_at(&self, instant: DateTime<FixedOffset>) -> FixedOffset {
        self.offset_from_utc_datetime(&instant.naive_utc()).fix()
    }

    fn stamp(&self, local: NaiveDateTime) -> Result<DateTime<FixedOffset>, String> {
        crate::dateutil::resolve_local(local, |t| self.from_local_datetime(t).map(|d| d.fixed_offset()))
    }
}

pub struct StoreHistory<'a> {
    /// The key snapshots are stored under.
    pub account: &'a str,
    /// What the store is called on screen.
    pub label: &'a str,
    pub snapshots: &'a [Snapshot],
}

/// Store hours between a game's two consecutive snapshot listings that Moth's sessions don't explain.
#[derive(Debug, Clone, PartialEq)]
pub struct Delta {
    pub account: String,
    pub store: String,
    pub appid: String,
    pub from_at: NaiveDate,
    pub to_at: NaiveDate,
    pub minutes: f64,
}

impl Delta {
    pub fn id(&self) -> String {
        delta_id(&self.account, &self.appid, self.from_at, self.to_at)
    }

    fn whole_minutes(&self) -> i64 {
        self.minutes.round() as i64
    }
}

pub fn delta_id(account: &str, appid: &str, from_at: NaiveDate, to_at: NaiveDate) -> String {
    format!("{account}|{appid}|{from_at}|{to_at}")
}

pub fn group_key(account: &str, from_at: NaiveDate, to_at: NaiveDate) -> String {
    format!("{account}|{from_at}|{to_at}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Placed,
    NotPlay,
}

impl Answer {
    pub fn key(self) -> &'static str {
        match self {
            Answer::Placed => "placed",
            Answer::NotPlay => "not_play",
        }
    }

    pub fn from_key(key: &str) -> Option<Answer> {
        match key {
            "placed" => Some(Answer::Placed),
            "not_play" => Some(Answer::NotPlay),
            _ => None,
        }
    }
}

/// One day the user put hours on: `start_time` is "20:00" local.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlacementDayInput {
    pub date: String,
    pub start_time: String,
    pub minutes: u32,
}

/// A stored answer to one delta.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub delta: Delta,
    pub answer: Answer,
    pub days: Vec<PlacementDayInput>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeltaStatus {
    Pending,
    Placed,
    NotPlay,
}

/// A delta with where it stands: what the Year view's untracked-play slot lists.
#[derive(Debug, Clone, PartialEq)]
pub struct DeltaEntry {
    pub delta: Delta,
    pub status: DeltaStatus,
    pub days: Vec<PlacementDayInput>,
}

/// Whether an answer still stands. A placed answer whose sessions are all gone
/// (deleted or merged away) is void: the hours come back as a question. Sessions
/// belong to an answer by game and by a day inside its interval.
pub fn is_live(decision: &Decision, placed: &[Session]) -> bool {
    decision.answer != Answer::Placed
        || placed.iter().any(|s| {
            let day = s.start.date_naive();
            s.appid == decision.delta.appid && day >= decision.delta.from_at && day <= decision.delta.to_at
        })
}

/// An answer for hours the store added after an interval was answered covers
/// only the sync day, so it needs no key of its own beside the interval's.
fn is_extra(delta: &Delta) -> bool {
    delta.from_at == delta.to_at
}

/// Folds a new answer into one of the same kind already stored under the same key (extra hours
/// answered a second time), so neither part is lost. A "Not play" extra and a placed extra are never combined: each keeps its own answer.
pub fn combine(existing: Option<&Decision>, new: Decision, placed: &[Session]) -> Decision {
    let Some(old) = existing.filter(|d| d.delta.id() == new.delta.id() && d.answer == new.answer && is_live(d, placed)) else { return new };
    let answer = new.answer;
    let days = old.days.iter().chain(&new.days).cloned().collect();
    Decision { delta: Delta { minutes: old.delta.minutes + new.delta.minutes, ..new.delta }, answer, days }
}

/// The hours the store reports for each game and interval that recorded play doesn't explain.
fn open_hours(histories: &[StoreHistory], recorded: &[Session]) -> Vec<Delta> {
    histories
        .iter()
        .flat_map(|h| {
            find_gaps(h.snapshots, recorded, &HashSet::new()).into_iter().map(|g| Delta {
                account: h.account.to_string(),
                store: h.label.to_string(),
                appid: g.appid,
                from_at: crate::dateutil::parse_date(&g.span_start),
                to_at: crate::dateutil::parse_date(&g.at),
                minutes: g.untracked_minutes,
            })
        })
        .collect()
}

fn answers_for<'a>(open: &Delta, standing: &[&'a Decision]) -> Vec<&'a Decision> {
    standing.iter().copied().filter(|d| d.delta.account == open.account && d.delta.appid == open.appid && d.delta.to_at == open.to_at).collect()
}

/// What is still unanswered for one interval: all of it, or only what the
/// store has added since the answer (a later sync the same day, say).
fn unanswered(open: Delta, standing: &[&Decision]) -> Option<Delta> {
    let answers = answers_for(&open, standing);
    let interval_answered = answers.iter().any(|d| !is_extra(&d.delta));
    let covered: f64 = answers.iter().filter(|d| interval_answered || is_extra(&d.delta)).map(|d| d.delta.minutes).sum();
    let left = crate::numeric::round(open.minutes - covered, 1);
    if left < MIN_GAP_MINUTES {
        return None;
    }
    Some(if interval_answered { Delta { from_at: open.to_at, minutes: left, ..open } } else { Delta { minutes: left, ..open } })
}

/// Deltas nobody has answered yet, newest interval first. `recorded` are the
/// sessions that explain store hours (not hours placed by earlier answers), and
/// `placed` the ones those answers made. A store's first snapshot is only a
/// baseline, so it never yields one (`find_gaps`).
pub fn pending_deltas(histories: &[StoreHistory], recorded: &[Session], placed: &[Session], decisions: &[Decision]) -> Vec<Delta> {
    let standing: Vec<&Decision> = decisions.iter().filter(|d| is_live(d, placed)).collect();
    let mut out: Vec<Delta> = open_hours(histories, recorded).into_iter().filter_map(|open| unanswered(open, &standing)).collect();
    out.sort_by(|a, b| b.to_at.cmp(&a.to_at).then(a.from_at.cmp(&b.from_at)).then_with(|| a.appid.cmp(&b.appid)));
    out
}

/// Every delta, pending and answered, for views that list them.
pub fn all_deltas(histories: &[StoreHistory], recorded: &[Session], placed: &[Session], decisions: &[Decision]) -> Vec<DeltaEntry> {
    let pending = pending_deltas(histories, recorded, placed, decisions).into_iter().map(|delta| DeltaEntry { delta, status: DeltaStatus::Pending, days: vec![] });
    let answered = decisions.iter().filter(|d| is_live(d, placed)).map(|d| DeltaEntry {
        delta: d.delta.clone(),
        status: if d.answer == Answer::Placed { DeltaStatus::Placed } else { DeltaStatus::NotPlay },
        days: d.days.clone(),
    });
    let mut out: Vec<DeltaEntry> = pending.chain(answered).collect();
    out.sort_by(|a, b| b.delta.to_at.cmp(&a.delta.to_at).then_with(|| a.delta.appid.cmp(&b.delta.appid)).then(a.delta.from_at.cmp(&b.delta.from_at)));
    out
}

/// One day's worth of a placed answer to take back.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    pub date: NaiveDate,
    pub start_time: String,
    pub minutes: u32,
}

/// A placed answer that recorded play has since explained in part: what it becomes (`None` = nothing
/// left, drop it) and which of its days give the minutes back.
#[derive(Debug, Clone, PartialEq)]
pub struct Reduction {
    pub id: String,
    pub after: Option<Decision>,
    pub cuts: Vec<Cut>,
}

fn shrink_days(days: &[PlacementDayInput], mut take: u32) -> Option<(Vec<PlacementDayInput>, Vec<Cut>)> {
    if days.iter().map(|d| d.minutes).sum::<u32>() < take {
        return None;
    }
    let mut latest_first: Vec<usize> = (0..days.len()).collect();
    latest_first.sort_by(|&a, &b| (&days[b].date, &days[b].start_time).cmp(&(&days[a].date, &days[a].start_time)));
    let mut kept = days.to_vec();
    let mut cuts = vec![];
    for i in latest_first {
        let by = take.min(kept[i].minutes);
        let Ok(date) = NaiveDate::parse_from_str(&days[i].date, "%Y-%m-%d") else { return None };
        if by > 0 {
            cuts.push(Cut { date, start_time: days[i].start_time.clone(), minutes: by });
            kept[i].minutes -= by;
            take -= by;
        }
    }
    kept.retain(|d| d.minutes > 0);
    Some((kept, cuts))
}

fn reduce_group(untracked: f64, answers: &[&Decision]) -> Vec<Reduction> {
    let interval_answered = answers.iter().any(|d| !is_extra(&d.delta));
    let counted: Vec<&Decision> = answers.iter().copied().filter(|d| interval_answered || is_extra(&d.delta)).collect();
    let (covered, left_out) = counted_totals(answers);
    let mut owed = (covered - untracked.max(0.0) - left_out).round() as i64;
    let mut placed: Vec<&Decision> = counted.into_iter().filter(|d| d.answer == Answer::Placed).collect();
    placed.sort_by_key(|d| std::cmp::Reverse((d.delta.from_at, d.delta.id())));
    let mut out = vec![];
    for d in placed {
        if owed <= 0 {
            break;
        }
        let whole = d.delta.whole_minutes();
        let take = owed.min(whole).min(d.days.iter().map(|day| i64::from(day.minutes)).sum());
        if take <= 0 {
            continue;
        }
        let Some((days, cuts)) = shrink_days(&d.days, take as u32) else { continue };
        owed -= take;
        let after = (take < whole).then(|| Decision { delta: Delta { minutes: d.delta.minutes - take as f64, ..d.delta.clone() }, answer: Answer::Placed, days });
        out.push(Reduction { id: d.delta.id(), after, cuts });
    }
    out
}

/// The answered hours of each store interval that has exactly one opening, with what recorded play leaves untracked there.
fn answered_groups<'a>(histories: &[StoreHistory], recorded: &[Session], placed: &[Session], decisions: &'a [Decision]) -> Vec<(String, f64, Vec<&'a Decision>)> {
    let standing: Vec<&Decision> = decisions.iter().filter(|d| is_live(d, placed)).collect();
    let mut out = vec![];
    for h in histories {
        let openings = crate::planner::span_openings(h.snapshots, recorded);
        for open in &openings {
            let to_at = crate::dateutil::parse_date(&open.at);
            let answers: Vec<&Decision> = standing.iter().copied().filter(|d| d.delta.account == h.account && d.delta.appid == open.appid && d.delta.to_at == to_at).collect();
            if answers.is_empty() || openings.iter().filter(|o| o.appid == open.appid && o.at == open.at).count() != 1 {
                continue;
            }
            out.push((open.appid.clone(), open.untracked_minutes, answers));
        }
    }
    out
}

/// Per game, the minutes answered "Not play" that recorded play has not explained yet: recorded play takes the left-out hours first, so the store-hours check counts only what is left of them. An answer whose store interval cannot be found among the snapshots counts in full.
pub fn left_out_remaining(histories: &[StoreHistory], recorded: &[Session], placed: &[Session], decisions: &[Decision]) -> std::collections::HashMap<String, f64> {
    let mut out = std::collections::HashMap::new();
    let groups = answered_groups(histories, recorded, placed, decisions);
    for (appid, untracked, answers) in &groups {
        *out.entry(appid.clone()).or_insert(0.0) += left_out_left(*untracked, answers);
    }
    for d in decisions.iter().filter(|d| d.answer == Answer::NotPlay && is_live(d, placed)) {
        if !groups.iter().any(|(_, _, answers)| answers.iter().any(|a| std::ptr::eq(*a, d))) {
            *out.entry(d.delta.appid.clone()).or_insert(0.0) += d.delta.minutes;
        }
    }
    out
}

fn left_out_left(untracked: f64, answers: &[&Decision]) -> f64 {
    let (covered, left_out) = counted_totals(answers);
    let explained = (covered - untracked.max(0.0)).max(0.0).min(left_out);
    left_out - explained
}

fn counted_totals(answers: &[&Decision]) -> (f64, f64) {
    let interval_answered = answers.iter().any(|d| !is_extra(&d.delta));
    let counted = answers.iter().filter(|d| interval_answered || is_extra(&d.delta));
    let covered = counted.clone().map(|d| d.delta.minutes).sum();
    let left_out = counted.filter(|d| d.answer == Answer::NotPlay).map(|d| d.delta.minutes).sum();
    (covered, left_out)
}

/// Placed answers that recorded play now explains too, so the hours count once: each is cut by the
/// excess, latest day first, to nothing when the recorded play covers all of it. A function of the
/// data alone, so running it again, or in another order, changes nothing more. Answers whose store
/// interval can't be found among the snapshots, or whose days can't give the minutes back, are left.
pub fn reductions(histories: &[StoreHistory], recorded: &[Session], placed: &[Session], decisions: &[Decision]) -> Vec<Reduction> {
    let mut out: Vec<Reduction> = answered_groups(histories, recorded, placed, decisions).iter().flat_map(|(_, untracked, answers)| reduce_group(*untracked, answers)).collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The hour of day recorded sessions most often start in (ties go earlier).
pub fn habitual_start_hour(sessions: &[Session]) -> u32 {
    let mut counts: HashMap<u32, usize> = HashMap::new();
    for s in sessions {
        *counts.entry(s.start.hour()).or_default() += 1;
    }
    counts.into_iter().max_by_key(|&(hour, n)| (n, std::cmp::Reverse(hour))).map_or(FALLBACK_START_HOUR, |(hour, _)| hour)
}

pub struct Context<'a> {
    pub now: DateTime<FixedOffset>,
    /// Every session, whatever its kind: placed play may not overlap any of it.
    pub sessions: &'a [Session],
    /// The sessions that show Moth saw play that day: `sessions` without hours placed by earlier answers.
    pub recorded: &'a [Session],
    /// Local days the watcher ran, from the day marks began.
    pub ran_days: &'a BTreeSet<NaiveDate>,
    pub start_hour: u32,
    pub zone: &'a dyn Zone,
    pub lang: Lang,
    /// Sessions Moth lost track of, each tied to the delta that will supply its hours.
    pub lost: &'a [crate::lost_play::Bound],
}

impl Context<'_> {
    fn local(&self, instant: DateTime<FixedOffset>) -> DateTime<FixedOffset> {
        instant.with_timezone(&self.zone.offset_at(instant))
    }

    fn today(&self) -> NaiveDate {
        self.local(self.now).date_naive()
    }

    fn year(&self) -> i32 {
        self.today().year()
    }
}

fn interval_days(delta: &Delta, today: NaiveDate) -> Vec<NaiveDate> {
    let last = delta.to_at.min(today);
    (0..).map(|n| delta.from_at + Duration::days(n)).take_while(|d| *d <= last).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// Days the watcher didn't run.
    MothWasOff,
    /// Days with no recorded play (before "Moth ran" marks existed).
    NoRecordedPlay,
}

fn played_days(sessions: &[Session]) -> HashSet<NaiveDate> {
    sessions.iter().map(|s| s.start.date_naive()).collect()
}

fn quiet_days(days: &[NaiveDate], ctx: &Context) -> (Vec<NaiveDate>, Basis) {
    let first_mark = ctx.ran_days.iter().next().copied();
    let played = played_days(ctx.recorded);
    let quiet = |d: &NaiveDate| match first_mark {
        Some(mark) if *d >= mark => !ctx.ran_days.contains(d),
        _ => !played.contains(d),
    };
    let basis = if first_mark.is_some_and(|m| days.iter().any(|d| *d >= m)) { Basis::MothWasOff } else { Basis::NoRecordedPlay };
    let quiet_days: Vec<NaiveDate> = days.iter().copied().filter(quiet).collect();
    if quiet_days.is_empty() { (days.to_vec(), basis) } else { (quiet_days, basis) }
}

/// What `spread` could put on days, and the minutes no day had room for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spread {
    pub days: Vec<(NaiveDate, i64)>,
    pub left: i64,
}

/// Splits `total` minutes evenly over as few of `days` (each with the minutes
/// it can hold) as keep each day at least half an hour (days with less room
/// are not used), spaced across the list. A day never gets more than its room; what does not fit moves to days
/// that still have room, and what no day can take is `left`.
pub fn spread(total: i64, days: &[(NaiveDate, i64)]) -> Spread {
    let smallest = total.clamp(1, MIN_DAY_MINUTES);
    let usable: Vec<(NaiveDate, i64)> = days.iter().copied().filter(|d| d.1 >= smallest).collect();
    let Some(biggest) = usable.iter().map(|d| d.1).max().filter(|_| total > 0) else {
        return Spread { days: vec![], left: total.max(0) };
    };
    let wanted = (total / MIN_DAY_MINUTES).max((total + biggest - 1) / biggest).max(1);
    let n = (wanted as usize).min(usable.len());
    let (base, extra) = (total / n as i64, (total % n as i64) as usize);
    let mut put = vec![0_i64; usable.len()];
    let mut left = 0;
    for i in 0..n {
        let at = i * usable.len() / n;
        let want = base + i64::from(i < extra);
        put[at] = want.min(usable[at].1);
        left += want - put[at];
    }
    for pass in [true, false] {
        for (i, day) in usable.iter().enumerate() {
            let holds = put[i] > 0;
            let more = left.min(day.1 - put[i]);
            if holds == pass && (holds || more >= MIN_DAY_MINUTES) {
                put[i] += more;
                left -= more;
            }
        }
    }
    Spread { days: usable.iter().zip(put).filter(|(_, m)| *m > 0).map(|(d, m)| (d.0, m)).collect(), left }
}

#[cfg(test)]
type Busy = Vec<(i64, i64)>;

fn minute_of_day(t: DateTime<FixedOffset>) -> i64 {
    i64::from(t.time().num_seconds_from_midnight()) / 60
}

/// Minutes-of-day ranges on `day` that recorded sessions already fill (wall clock; the maths uses `busy_spans`).
#[cfg(test)]
fn busy_on(ctx: &Context, day: NaiveDate) -> Busy {
    ctx.sessions
        .iter()
        .filter_map(|s| {
            let (start, end) = (ctx.local(s.start), ctx.local(s.end?));
            if start.date_naive() > day || end.date_naive() < day {
                return None;
            }
            let from = if start.date_naive() < day { 0 } else { minute_of_day(start) };
            let to = if end.date_naive() > day { DAY_MINUTES } else { minute_of_day(end) };
            Some((from, to))
        })
        .collect()
}

fn latest_end(ctx: &Context, day: NaiveDate) -> i64 {
    if day == ctx.today() { minute_of_day(ctx.local(ctx.now)) } else { DAY_MINUTES }
}

type Instant = DateTime<FixedOffset>;

/// The first moment of `day` and of the day after, as instants: a day with a clock change is 23 or
/// 25 hours long, so everything below measures play in elapsed minutes between instants, never in
/// wall-clock minutes.
fn day_bounds(ctx: &Context, day: NaiveDate) -> Option<(Instant, Instant)> {
    Some((ctx.zone.stamp(day.and_time(NaiveTime::MIN)).ok()?, ctx.zone.stamp((day + Duration::days(1)).and_time(NaiveTime::MIN)).ok()?))
}

/// The recorded play that touches `day`, clipped to it.
fn busy_spans(ctx: &Context, day: NaiveDate) -> Vec<(Instant, Instant)> {
    let Some((from, to)) = day_bounds(ctx, day) else { return Vec::new() };
    ctx.sessions.iter().filter_map(|s| Some((s.start.max(from), s.end?.min(to)))).filter(|(a, b)| a < b).collect()
}

fn wall_minute(ctx: &Context, at: Instant, day_start: Instant, day_end: Instant) -> i64 {
    if at <= day_start {
        0
    } else if at >= day_end {
        DAY_MINUTES
    } else {
        minute_of_day(ctx.local(at))
    }
}

/// Whether `len` minutes of play starting at the wall-clock `start` of `day` end before the day does
/// and before now, and touch no recorded play.
fn is_free(ctx: &Context, day: NaiveDate, start: i64, len: i64) -> bool {
    let (Some((_, day_end)), true) = (day_bounds(ctx, day), start >= 0) else { return false };
    let Ok(at) = ctx.zone.stamp(day.and_time(NaiveTime::MIN) + Duration::minutes(start)) else { return false };
    let Some(end) = at.checked_add_signed(Duration::minutes(len)) else { return false };
    end <= day_end && end <= ctx.now && busy_spans(ctx, day).iter().all(|&(a, b)| end <= a || at >= b)
}

/// The free start nearest `preferred` (minutes after midnight on the wall clock) for `len` minutes.
fn fit_start(ctx: &Context, day: NaiveDate, preferred: i64, len: i64) -> i64 {
    let mut candidates: Vec<i64> = vec![preferred];
    if let Some((from, to)) = day_bounds(ctx, day) {
        candidates.extend(busy_spans(ctx, day).iter().flat_map(|&(a, b)| [wall_minute(ctx, b, from, to), wall_minute(ctx, a, from, to) - len]));
    }
    candidates.extend((0..=DAY_MINUTES / SLOT_STEP_MINUTES).map(|n| n * SLOT_STEP_MINUTES));
    candidates.sort_by_key(|c| ((c - preferred).abs(), *c));
    candidates.into_iter().find(|&c| is_free(ctx, day, c, len)).unwrap_or_else(|| preferred.min((latest_end(ctx, day) - len).max(0)))
}

/// The longest stretch of `day` free of recorded play, up to now and no more
/// than a sane day of play, in elapsed minutes; what one suggested session can be.
fn room_on(ctx: &Context, day: NaiveDate) -> i64 {
    let Some((from, to)) = day_bounds(ctx, day) else { return 0 };
    let end = to.min(ctx.now);
    if end <= from {
        return 0;
    }
    let mut busy = busy_spans(ctx, day);
    busy.sort_unstable();
    let (mut best, mut free_from) = (0, from);
    for (a, b) in busy {
        best = best.max((a.min(end) - free_from).num_minutes());
        free_from = free_from.max(b);
    }
    best.max((end - free_from).num_minutes()).clamp(0, SANE_DAY_MINUTES)
}

fn clock(minutes: i64) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

fn suggested_start(ctx: &Context, day: NaiveDate, len: i64) -> String {
    clock(fit_start(ctx, day, i64::from(ctx.start_hour) * 60, len))
}

/// The even spread over the quiet days, with a free start time on each, and
/// the minutes no day had room for. Whatever the quiet days cannot hold goes on
/// the rest of the interval.
pub fn suggestion(delta: &Delta, ctx: &Context) -> (Vec<PlacementDayInput>, i64) {
    let interval = interval_days(delta, ctx.today());
    let (quiet, _) = quiet_days(&interval, ctx);
    let rooms = |days: &[NaiveDate]| days.iter().map(|d| (*d, room_on(ctx, *d))).collect::<Vec<_>>();
    let first = spread(delta.whole_minutes(), &rooms(&quiet));
    let rest: Vec<NaiveDate> = interval.iter().copied().filter(|d| !quiet.contains(d)).collect();
    let second = spread(first.left, &rooms(&rest));
    let mut placed: Vec<(NaiveDate, i64)> = first.days.into_iter().chain(second.days).collect();
    placed.sort_by_key(|p| p.0);
    let days = placed.into_iter().map(|(date, minutes)| PlacementDayInput { date: date.to_string(), start_time: suggested_start(ctx, date, minutes), minutes: minutes as u32 }).collect();
    (days, second.left)
}

pub fn suggested_days(delta: &Delta, ctx: &Context) -> Vec<PlacementDayInput> {
    crate::lost_play::prefill(delta, ctx).unwrap_or_else(|| suggestion(delta, ctx).0)
}

/// A session to create for an answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub date: NaiveDate,
    pub start: DateTime<FixedOffset>,
    pub end: DateTime<FixedOffset>,
    pub minutes: f64,
}

struct Parsed {
    date: NaiveDate,
    start: i64,
    minutes: i64,
}

fn parse_day(lang: Lang, input: &PlacementDayInput) -> Result<Parsed, String> {
    let date = NaiveDate::parse_from_str(&input.date, "%Y-%m-%d").map_err(|_| tr_with(lang, "{} isn't a day", &[&input.date]))?;
    let time = NaiveTime::parse_from_str(&input.start_time, "%H:%M").map_err(|_| tr_with(lang, "{} isn't a time", &[&input.start_time]))?;
    Ok(Parsed { date, start: i64::from(time.num_seconds_from_midnight()) / 60, minutes: i64::from(input.minutes) })
}

fn parse_days(lang: Lang, days: &[PlacementDayInput]) -> Result<Vec<Parsed>, String> {
    let parsed: Vec<Parsed> = days.iter().filter(|d| d.minutes > 0).map(|d| parse_day(lang, d)).collect::<Result<_, _>>()?;
    if parsed.is_empty() {
        return Err(tr(lang, "Put some of the hours on at least one day."));
    }
    Ok(parsed)
}

fn check_sum(lang: Lang, delta: &Delta, parsed: &[Parsed]) -> Result<(), String> {
    let (total, wanted) = (parsed.iter().map(|p| p.minutes).sum::<i64>(), delta.whole_minutes());
    if (total - wanted).abs() <= SUM_TOLERANCE_MINUTES {
        return Ok(());
    }
    let (have, want) = (fhm_l(lang, total as f64 / 60.0), fhm_l(lang, wanted as f64 / 60.0));
    Err(tr_with(lang, "These days add up to {}; {} said {}.", &[&have, &delta.store, &want]))
}

fn check_dates(delta: &Delta, parsed: &[Parsed], ctx: &Context) -> Result<(), String> {
    let mut seen = HashSet::new();
    for p in parsed {
        let label = day_label_tr(ctx.lang, p.date, ctx.year());
        if p.date < delta.from_at || p.date > delta.to_at {
            return Err(tr_with(ctx.lang, "{} is outside the days between the two syncs.", &[&label]));
        }
        if p.date > ctx.today() {
            return Err(tr_with(ctx.lang, "{} hasn't happened yet.", &[&label]));
        }
        if !seen.insert(p.date) {
            return Err(tr_with(ctx.lang, "{} is listed twice.", &[&label]));
        }
    }
    Ok(())
}

fn check_fit(p: &Parsed, ctx: &Context) -> Result<(), String> {
    let label = day_label_tr(ctx.lang, p.date, ctx.year());
    let past_midnight = || tr_with(ctx.lang, "Play on {} would run past midnight; start it earlier.", &[&label]);
    let Some((day_start, day_end)) = day_bounds(ctx, p.date) else { return Err(tr_with(ctx.lang, "The start of {} doesn't exist on this computer's clock (the clocks change); choose another day.", &[&label])) };
    let Ok(at) = ctx.zone.stamp(p.date.and_time(NaiveTime::MIN) + Duration::minutes(p.start)) else { return Err(tr_with(ctx.lang, "{} doesn't exist on {} (the clocks change then); choose another time.", &[&clock(p.start), &label])) };
    let Some(end) = at.checked_add_signed(Duration::minutes(p.minutes)) else { return Err(past_midnight()) };
    if p.minutes > DAY_MINUTES || end > day_end {
        return Err(past_midnight());
    }
    if end > ctx.now {
        return Err(tr_with(ctx.lang, "Play on {} would end after now; start it earlier.", &[&label]));
    }
    if let Some(&(a, b)) = busy_spans(ctx, p.date).iter().find(|&&(a, b)| at < b && end > a) {
        let (from, to) = (clock(wall_minute(ctx, at, day_start, day_end)), clock(wall_minute(ctx, end, day_start, day_end)));
        return Err(tr_with(ctx.lang, "{} to {} on {} overlaps play Moth already has ({} to {}).", &[&from, &to, &label, &clock(wall_minute(ctx, a, day_start, day_end)), &clock(wall_minute(ctx, b, day_start, day_end))]));
    }
    Ok(())
}

fn draft(p: &Parsed, ctx: &Context) -> Result<Draft, String> {
    let wall = p.date.and_time(NaiveTime::MIN) + Duration::minutes(p.start);
    let start = ctx.zone.stamp(wall)?;
    let end = start.checked_add_signed(Duration::minutes(p.minutes)).ok_or_else(|| tr_with(ctx.lang, "{} is too far off", &[&p.date.to_string()]))?;
    Ok(Draft { date: p.date, start, end, minutes: p.minutes as f64 })
}

/// The sessions an answer creates, or the reason it can't be used.
pub fn drafts_for(delta: &Delta, days: &[PlacementDayInput], ctx: &Context) -> Result<Vec<Draft>, String> {
    let mut parsed = parse_days(ctx.lang, days)?;
    parsed.sort_by_key(|p| p.date);
    check_dates(delta, &parsed, ctx)?;
    check_sum(ctx.lang, delta, &parsed)?;
    parsed.iter().try_for_each(|p| check_fit(p, ctx))?;
    parsed.iter().map(|p| draft(p, ctx)).collect()
}

/// What the dialog shows while the user edits: whether the answer works yet.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlacementCheck {
    pub ok: bool,
    /// Why not, when not.
    pub message: Option<String>,
    /// "5h 30m of 6h"
    pub total_label: String,
}

pub fn check(delta: &Delta, days: &[PlacementDayInput], ctx: &Context) -> PlacementCheck {
    let total: i64 = days.iter().map(|d| i64::from(d.minutes)).sum();
    let total_label = tr_with(ctx.lang, "{} of {}", &[&fhm_l(ctx.lang, total as f64 / 60.0), &fhm_l(ctx.lang, delta.whole_minutes() as f64 / 60.0)]);
    match drafts_for(delta, days, ctx) {
        Ok(_) => PlacementCheck { ok: true, message: None, total_label },
        Err(message) => PlacementCheck { ok: false, message: Some(message), total_label },
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlacementDay {
    pub date: String,
    /// "Thu 14 Aug"
    pub label: String,
    pub minutes: u32,
    pub start_time: String,
}

/// A day of the interval the user can still add, with the time Moth would suggest.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlacementDayOption {
    pub date: String,
    pub label: String,
    pub start_time: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlacementQuestion {
    pub id: String,
    pub appid: String,
    pub game: String,
    pub store: String,
    /// "Steam says 6h of Hades between 14 and 24 Aug that Moth didn't see."
    pub title: String,
    pub interval_label: String,
    pub hours_label: String,
    pub minutes: u32,
    /// Why these days were suggested.
    pub basis_note: String,
    pub days: Vec<PlacementDay>,
    pub other_days: Vec<PlacementDayOption>,
    pub total_label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlacementGroup {
    pub key: String,
    pub store: String,
    /// Headline for the Needs-you item: one line for the whole sync.
    pub title: String,
    pub interval_label: String,
    pub questions: Vec<PlacementQuestion>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlacementView {
    pub groups: Vec<PlacementGroup>,
    pub pending: u32,
    /// Plain notices about play Moth lost track of; nothing to answer.
    pub notes: Vec<String>,
}

fn day_label_tr(lang: Lang, date: NaiveDate, this_year: i32) -> String {
    crate::i18n::day_label(lang, date, this_year)
}

fn day_label_dow_tr(lang: Lang, date: NaiveDate, this_year: i32) -> String {
    crate::i18n::day_label_dow(lang, date, this_year)
}

fn interval_ends(lang: Lang, from: NaiveDate, to: NaiveDate, this_year: i32) -> (String, Option<String>) {
    if from == to {
        return (day_label_tr(lang, to, this_year), None);
    }
    let (first, last) = (day_label_tr(lang, from, this_year), day_label_tr(lang, to, this_year));
    if from.year() == to.year() && from.month() == to.month() {
        if let Some(cut) = shared_tail(&first, &last) {
            return (first[..first.len() - cut].to_string(), Some(last));
        }
    }
    (first, Some(last))
}

/// Length of the longest common ending that starts at a space (" Sep", " Sep 2025"), so "14 Sep"/"24 Sep" give "14" and "14. Sep" gives "14.";
/// labels that don't end in a shared spaced month ("9月14日", "szept. 14.") stay whole.
fn shared_tail(a: &str, b: &str) -> Option<usize> {
    let common = a.chars().rev().zip(b.chars().rev()).take_while(|(x, y)| x == y).map(|(c, _)| c.len_utf8()).sum::<usize>();
    let tail = &a[a.len() - common..];
    let at = tail.char_indices().find(|(_, c)| c.is_whitespace())?.0;
    (at + 1 < tail.len() && a.len() - common + at > 0).then_some(tail.len() - at)
}

/// "14 and 24 Aug", "30 Jul and 4 Aug", "24 Aug" for a single day; the year only when it isn't this one.
pub fn interval_label(lang: Lang, from: NaiveDate, to: NaiveDate, this_year: i32) -> String {
    match interval_ends(lang, from, to, this_year) {
        (day, None) => day,
        (first, Some(last)) => tr_with(lang, "{} and {}", &[&first, &last]),
    }
}

/// The interval as a phrase for a sentence: "between 14 and 24 Aug", "on 24 Aug".
pub fn when_phrase(lang: Lang, from: NaiveDate, to: NaiveDate, this_year: i32) -> String {
    match interval_ends(lang, from, to, this_year) {
        (day, None) => tr_with(lang, "on {}", &[&day]),
        (first, Some(last)) => tr_with(lang, "between {} and {}", &[&first, &last]),
    }
}

/// "Steam says 6h of Hades between 14 and 24 Aug that Moth didn't see."
pub fn question_title(lang: Lang, store: &str, hours: &str, game: &str, from: NaiveDate, to: NaiveDate, this_year: i32) -> String {
    match interval_ends(lang, from, to, this_year) {
        (day, None) => tr_with(lang, "{} says {} of {} on {} that Moth didn't see.", &[store, hours, game, &day]),
        (first, Some(last)) => tr_with(lang, "{} says {} of {} between {} and {} that Moth didn't see.", &[store, hours, game, &first, &last]),
    }
}

fn basis_note(lang: Lang, basis: Basis) -> String {
    match basis {
        Basis::MothWasOff => tr(lang, "Pre-filled with the days Moth wasn't running."),
        Basis::NoRecordedPlay => tr(lang, "Pre-filled with days that have no recorded play."),
    }
}

fn day_rows(lang: Lang, days: &[PlacementDayInput], year: i32) -> Vec<PlacementDay> {
    days.iter()
        .map(|d| PlacementDay { date: d.date.clone(), label: day_label_dow_tr(lang, crate::dateutil::parse_date(&d.date), year), minutes: d.minutes, start_time: d.start_time.clone() })
        .collect()
}

fn other_days(delta: &Delta, used: &[PlacementDayInput], ctx: &Context) -> Vec<PlacementDayOption> {
    let taken: HashSet<&str> = used.iter().map(|d| d.date.as_str()).collect();
    interval_days(delta, ctx.today())
        .into_iter()
        .filter(|d| !taken.contains(d.to_string().as_str()))
        .map(|d| PlacementDayOption { date: d.to_string(), label: day_label_dow_tr(ctx.lang, d, ctx.year()), start_time: suggested_start(ctx, d, 60) })
        .collect()
}

pub fn question(delta: &Delta, game: &str, ctx: &Context) -> PlacementQuestion {
    let days = suggested_days(delta, ctx);
    let placed = fhm_l(ctx.lang, days.iter().map(|d| f64::from(d.minutes)).sum::<f64>() / 60.0);
    let (_, basis) = quiet_days(&interval_days(delta, ctx.today()), ctx);
    let interval = interval_label(ctx.lang, delta.from_at, delta.to_at, ctx.year());
    let hours = fhm_l(ctx.lang, delta.whole_minutes() as f64 / 60.0);
    PlacementQuestion {
        id: delta.id(),
        appid: delta.appid.clone(),
        game: game.to_string(),
        store: delta.store.clone(),
        title: question_title(ctx.lang, &delta.store, &hours, game, delta.from_at, delta.to_at, ctx.year()),
        interval_label: interval,
        hours_label: hours.clone(),
        minutes: delta.whole_minutes() as u32,
        basis_note: if crate::lost_play::prefill(delta, ctx).is_some() { tr(ctx.lang, "Starts when the session Moth lost track of began.") } else { basis_note(ctx.lang, basis) },
        other_days: other_days(delta, &days, ctx),
        total_label: tr_with(ctx.lang, "{} of {}", &[&placed, &hours]),
        days: day_rows(ctx.lang, &days, ctx.year()),
    }
}

fn group_title(lang: Lang, store: &str, span: (NaiveDate, NaiveDate), this_year: i32, questions: &[PlacementQuestion]) -> String {
    match questions {
        [only] => only.title.clone(),
        many => {
            let total: u32 = many.iter().map(|q| q.minutes).sum();
            let (hours, games) = (fhm_l(lang, f64::from(total) / 60.0), tr_plural(lang, many.len() as i64, "{} game", "{} games"));
            match interval_ends(lang, span.0, span.1, this_year) {
                (day, None) => tr_with(lang, "{} says {} across {} on {} that Moth didn't see.", &[store, &hours, &games, &day]),
                (first, Some(last)) => tr_with(lang, "{} says {} across {} between {} and {} that Moth didn't see.", &[store, &hours, &games, &first, &last]),
            }
        }
    }
}

/// Pending deltas as one Needs-you item per sync interval, each holding its games.
pub fn view(deltas: &[Delta], names: &HashMap<String, String>, ctx: &Context) -> PlacementView {
    let mut groups: Vec<(PlacementGroup, (NaiveDate, NaiveDate))> = vec![];
    for delta in deltas {
        let key = group_key(&delta.account, delta.from_at, delta.to_at);
        let name = names.get(&delta.appid).map_or(delta.appid.as_str(), String::as_str);
        let q = question(delta, name, ctx);
        match groups.iter_mut().find(|(g, _)| g.key == key) {
            Some((g, _)) => g.questions.push(q),
            None => groups.push((PlacementGroup { key, store: delta.store.clone(), title: String::new(), interval_label: q.interval_label.clone(), questions: vec![q] }, (delta.from_at, delta.to_at))),
        }
    }
    let groups = groups
        .into_iter()
        .map(|(mut g, span)| {
            g.title = group_title(ctx.lang, &g.store, span, ctx.year(), &g.questions);
            g
        })
        .collect();
    PlacementView { pending: deltas.len() as u32, groups, notes: vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(s: &str) -> NaiveDate {
        crate::dateutil::parse_date(s)
    }

    fn session(appid: &str, start: &str, end: &str) -> Session {
        let (s, e) = (crate::dateutil::parse_dt(start), crate::dateutil::parse_dt(end));
        Session { appid: appid.into(), start: s, end: Some(e), minutes: (e - s).num_minutes() as f64, flagged: false }
    }

    fn snap(at: &str, games: &[(&str, i64)]) -> Snapshot {
        Snapshot { at: date(at), total_minutes: games.iter().map(|g| g.1).sum(), games: games.iter().map(|(a, m)| (a.to_string(), *m)).collect(), reads: Default::default() }
    }

    fn delta(minutes: f64) -> Delta {
        Delta { account: "acct".into(), store: "Steam".into(), appid: "100".into(), from_at: date("2026-08-14"), to_at: date("2026-08-24"), minutes }
    }

    struct Fixture {
        sessions: Vec<Session>,
        ran: BTreeSet<NaiveDate>,
    }

    impl Fixture {
        fn new() -> Self {
            Fixture { sessions: vec![], ran: BTreeSet::new() }
        }

        fn ctx(&self) -> Context<'_> {
            static UTC: FixedOffset = FixedOffset::east_opt(0).unwrap();
            Context { now: crate::dateutil::parse_dt("2026-08-26T12:00:00+00:00"), sessions: &self.sessions, recorded: &self.sessions, ran_days: &self.ran, start_hour: 20, zone: &UTC, lang: Lang::English, lost: &[] }
        }
    }

    fn day(d: &str, start: &str, minutes: u32) -> PlacementDayInput {
        PlacementDayInput { date: d.into(), start_time: start.into(), minutes }
    }

    #[test]
    fn the_first_snapshot_is_a_baseline_and_only_later_ones_give_deltas() {
        let snaps = [snap("2026-08-12", &[("100", 600)]), snap("2026-08-14", &[("100", 600)]), snap("2026-08-24", &[("100", 960)])];
        let h = [StoreHistory { account: "a", label: "Steam", snapshots: &snaps }];
        let found = pending_deltas(&h, &[], &[], &[]);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].from_at, found[0].to_at, found[0].minutes), (date("2026-08-14"), date("2026-08-24"), 360.0));
    }

    #[test]
    fn recorded_play_is_taken_off_and_answered_intervals_are_skipped() {
        let snaps = [snap("2026-08-14", &[("100", 0)]), snap("2026-08-24", &[("100", 360)])];
        let h = [StoreHistory { account: "a", label: "Steam", snapshots: &snaps }];
        let seen = [session("100", "2026-08-20T20:00:00+00:00", "2026-08-20T22:00:00+00:00")];
        assert_eq!(pending_deltas(&h, &seen, &[], &[])[0].minutes, 240.0);
        let d = Decision { delta: pending_deltas(&h, &[], &[], &[]).remove(0), answer: Answer::NotPlay, days: vec![] };
        assert!(pending_deltas(&h, &[], &[], std::slice::from_ref(&d)).is_empty());
        let all = all_deltas(&h, &[], &[], &[d]);
        assert_eq!((all.len(), all[0].status), (1, DeltaStatus::NotPlay));
    }

    fn steam_history(snaps: &[Snapshot]) -> Vec<StoreHistory<'_>> {
        vec![StoreHistory { account: "acct", label: "Steam", snapshots: snaps }]
    }

    fn placed_decision(d: Delta, on: &str) -> Decision {
        let minutes = d.minutes as u32;
        Decision { delta: d, answer: Answer::Placed, days: vec![day(on, "20:00", minutes)] }
    }

    #[test]
    fn a_placed_answer_whose_sessions_are_all_gone_is_asked_again() {
        let snaps = [snap("2026-08-14", &[("100", 0)]), snap("2026-08-24", &[("100", 120)])];
        let h = steam_history(&snaps);
        let decision = placed_decision(Delta { minutes: 120.0, ..delta(120.0) }, "2026-08-20");
        let kept = [session("100", "2026-08-20T20:00:00+00:00", "2026-08-20T22:00:00+00:00")];
        assert!(pending_deltas(&h, &[], &kept, std::slice::from_ref(&decision)).is_empty());
        assert_eq!(all_deltas(&h, &[], &kept, std::slice::from_ref(&decision))[0].status, DeltaStatus::Placed);

        let back = pending_deltas(&h, &[], &[], std::slice::from_ref(&decision));
        assert_eq!((back.len(), back[0].minutes, back[0].id()), (1, 120.0, decision.delta.id()));
        let all = all_deltas(&h, &[], &[], std::slice::from_ref(&decision));
        assert_eq!((all.len(), all[0].status), (1, DeltaStatus::Pending));
    }

    #[test]
    fn another_games_sessions_or_days_outside_the_interval_do_not_keep_an_answer_alive() {
        let decision = placed_decision(delta(120.0), "2026-08-20");
        let other_game = [session("200", "2026-08-20T20:00:00+00:00", "2026-08-20T22:00:00+00:00")];
        let other_day = [session("100", "2026-09-20T20:00:00+00:00", "2026-09-20T22:00:00+00:00")];
        assert!(!is_live(&decision, &other_game) && !is_live(&decision, &other_day));
        let not_play = Decision { answer: Answer::NotPlay, days: vec![], ..decision };
        assert!(is_live(&not_play, &[]));
    }

    #[test]
    fn hours_the_store_adds_after_an_answer_open_a_new_question_for_the_extra_only() {
        let snaps = [snap("2026-08-14", &[("100", 0)]), snap("2026-08-24", &[("100", 180)])];
        let h = steam_history(&snaps);
        let decision = placed_decision(delta(120.0), "2026-08-20");
        let kept = [session("100", "2026-08-20T20:00:00+00:00", "2026-08-20T22:00:00+00:00")];
        let more = pending_deltas(&h, &[], &kept, std::slice::from_ref(&decision));
        assert_eq!(more.len(), 1);
        assert_eq!((more[0].from_at, more[0].to_at, more[0].minutes), (date("2026-08-24"), date("2026-08-24"), 60.0));
        assert_ne!(more[0].id(), decision.delta.id());

        let extra = placed_decision(more[0].clone(), "2026-08-24");
        let both = [decision, extra];
        let kept = [kept[0].clone(), session("100", "2026-08-24T20:00:00+00:00", "2026-08-24T21:00:00+00:00")];
        assert!(pending_deltas(&h, &[], &kept, &both).is_empty());

        let grown = [snap("2026-08-14", &[("100", 0)]), snap("2026-08-24", &[("100", 240)])];
        let again = pending_deltas(&steam_history(&grown), &[], &kept, &both);
        assert_eq!((again.len(), again[0].minutes, again[0].id()), (1, 60.0, both[1].delta.id()));
    }

    #[test]
    fn a_second_extra_answer_adds_to_the_first_instead_of_replacing_it() {
        let mut first = delta(60.0);
        first.from_at = first.to_at;
        let old = placed_decision(first.clone(), "2026-08-24");
        let kept = [session("100", "2026-08-24T20:00:00+00:00", "2026-08-24T21:00:00+00:00")];
        let new = Decision { delta: Delta { minutes: 30.0, ..first }, answer: Answer::NotPlay, days: vec![] };
        let merged = combine(Some(&old), new.clone(), &kept);
        assert_eq!((merged.delta.minutes, merged.answer, merged.days.len()), (30.0, Answer::NotPlay, 0), "a Not play extra is not folded into a placed one");
        let more = Decision { delta: Delta { minutes: 20.0, ..old.delta.clone() }, answer: Answer::Placed, days: old.days.clone() };
        assert_eq!((combine(Some(&old), more, &kept).delta.minutes, combine(Some(&old), new.clone(), &[]).delta.minutes), (80.0, 30.0));
        assert_eq!(combine(None, new, &kept).delta.minutes, 30.0);
    }

    #[test]
    fn an_extra_question_reads_as_one_day() {
        let f = Fixture::new();
        let mut d = delta(60.0);
        d.from_at = d.to_at;
        let q = question(&d, "Hades", &f.ctx());
        assert_eq!(q.title, "Steam says 1h of Hades on 24 Aug that Moth didn't see.");
        assert_eq!(q.days.len(), 1);
    }

    #[test]
    fn play_on_a_sync_day_is_taken_off_once() {
        let snaps = [snap("2026-08-01", &[("100", 0)]), snap("2026-08-08", &[("100", 120)]), snap("2026-08-15", &[("100", 240)])];
        let h = steam_history(&snaps);
        let seen = [session("100", "2026-08-08T20:00:00+00:00", "2026-08-08T22:00:00+00:00")];
        let found = pending_deltas(&h, &seen, &[], &[]);
        assert_eq!(found.iter().map(|d| (d.to_at, d.minutes)).collect::<Vec<_>>(), vec![(date("2026-08-15"), 120.0)]);
    }

    #[test]
    fn a_game_new_since_the_last_sync_has_no_baseline() {
        let snaps = [snap("2026-08-14", &[("1", 10)]), snap("2026-08-24", &[("1", 10), ("2", 500)])];
        let h = [StoreHistory { account: "a", label: "Steam", snapshots: &snaps }];
        assert!(pending_deltas(&h, &[], &[], &[]).is_empty());
    }

    #[test]
    fn the_habitual_start_hour_is_the_most_common_one_else_eight_pm() {
        assert_eq!(habitual_start_hour(&[]), 20);
        let s = [session("1", "2026-08-01T21:10:00+00:00", "2026-08-01T22:00:00+00:00"), session("1", "2026-08-02T21:40:00+00:00", "2026-08-02T22:00:00+00:00"), session("1", "2026-08-03T09:00:00+00:00", "2026-08-03T10:00:00+00:00")];
        assert_eq!(habitual_start_hour(&s), 21);
    }

    fn open_days(n: i64, room: i64) -> Vec<(NaiveDate, i64)> {
        (1..=n).map(|k| (date("2026-08-01") + Duration::days(k), room)).collect()
    }

    fn placed(s: &Spread) -> i64 {
        s.days.iter().map(|p| p.1).sum()
    }

    #[test]
    fn spread_is_even_sums_exactly_and_keeps_days_worth_having() {
        let days = open_days(5, SANE_DAY_MINUTES);
        let parts = spread(360, &days);
        assert_eq!((placed(&parts), parts.days.len(), parts.left), (360, 5, 0));
        let few = spread(70, &days);
        assert_eq!((few.days.len(), placed(&few)), (2, 70));
        assert_eq!(spread(40, &days).days.len(), 1);
        assert_eq!(placed(&spread(361, &days)), 361);
        assert_eq!(spread(100, &[]), Spread { days: vec![], left: 100 });
        assert_eq!(spread(0, &days), Spread { days: vec![], left: 0 });
    }

    #[test]
    fn one_day_never_holds_more_than_it_has_room_for() {
        let one = open_days(1, SANE_DAY_MINUTES);
        let s = spread(3000, &one);
        assert_eq!((s.days.clone(), s.left), (vec![(one[0].0, SANE_DAY_MINUTES)], 3000 - SANE_DAY_MINUTES));
    }

    #[test]
    fn what_a_full_day_cannot_take_moves_to_days_with_room() {
        let mut days = open_days(3, 600);
        days[0].1 = 100;
        let s = spread(1250, &days);
        assert_eq!((placed(&s), s.left), (1250, 0));
        assert!(s.days.iter().zip(&days).all(|(p, d)| p.1 <= d.1));
        let none = spread(500, &[(days[0].0, 0), (days[1].0, -5)]);
        assert_eq!((none.days.len(), none.left), (0, 500));
    }

    #[test]
    fn redistribution_never_leaves_a_day_under_half_an_hour() {
        let rooms = [30, 600, 600, 600, 20];
        let days: Vec<(NaiveDate, i64)> = rooms.iter().enumerate().map(|(k, r)| (date("2026-08-01") + Duration::days(k as i64), *r)).collect();
        for total in [30, 45, 1200, 1830, 1829, 1860, 1859, 1845] {
            let s = spread(total, &days);
            assert_eq!(placed(&s) + s.left, total);
            assert!(s.days.iter().all(|p| p.1 >= MIN_DAY_MINUTES && p.1 <= days.iter().find(|d| d.0 == p.0).unwrap().1), "{total} {s:?}");
        }
    }

    #[test]
    fn spread_conserves_minutes_and_respects_room_for_any_input() {
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let mut next = move |m: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % m) as i64
        };
        for _ in 0..2000 {
            let days: Vec<(NaiveDate, i64)> = (1..=(next(12) + 1)).map(|k| (date("2026-08-01") + Duration::days(k), next(1500) - 100)).collect();
            let total = next(40_000) - 10;
            let s = spread(total, &days);
            assert_eq!(placed(&s) + s.left, total.max(0), "{total} {days:?}");
            assert!(s.left >= 0 && s.days.iter().all(|p| p.1 >= total.clamp(1, MIN_DAY_MINUTES) && p.1 <= days.iter().find(|d| d.0 == p.0).unwrap().1));
        }
    }

    #[test]
    fn spread_uses_more_days_when_a_day_could_not_hold_it() {
        let parts = spread(3000, &open_days(4, SANE_DAY_MINUTES));
        assert!(parts.days.iter().all(|p| p.1 <= DAY_MINUTES));
        assert_eq!((placed(&parts), parts.left), (3000, 0));
    }

    #[test]
    fn a_suggestion_never_overfills_a_day_and_reports_what_has_no_room() {
        let mut f = Fixture::new();
        let one_day = Delta { from_at: date("2026-08-20"), to_at: date("2026-08-20"), ..delta(3000.0) };
        let (days, left) = suggestion(&one_day, &f.ctx());
        assert_eq!((days.len(), days[0].minutes as i64, left), (1, SANE_DAY_MINUTES, 3000 - SANE_DAY_MINUTES));
        assert!(drafts_for(&one_day, &days, &f.ctx()).is_err());
        assert_eq!(question(&one_day, "Hades", &f.ctx()).total_label, "16h of 50h");

        f.sessions = vec![session("9", "2026-08-20T00:00:00+00:00", "2026-08-20T20:00:00+00:00")];
        let (days, left) = suggestion(&one_day, &f.ctx());
        assert_eq!((days[0].minutes, left), (240, 3000 - 240));
        assert_eq!(days[0].start_time, "20:00");
    }

    #[test]
    fn a_suggestion_spills_onto_busy_days_when_quiet_ones_are_full() {
        let mut f = Fixture::new();
        f.sessions = vec![session("9", "2026-08-21T10:00:00+00:00", "2026-08-21T11:00:00+00:00")];
        let two = Delta { from_at: date("2026-08-20"), to_at: date("2026-08-21"), ..delta(2000.0) };
        let (days, left) = suggestion(&two, &f.ctx());
        assert_eq!(days.iter().map(|d| i64::from(d.minutes)).sum::<i64>() + left, 2000);
        assert_eq!(days.len(), 2);
        assert!(days.iter().all(|d| i64::from(d.minutes) <= SANE_DAY_MINUTES));
        let (full, _) = suggestion(&Delta { minutes: 1500.0, ..two }, &f.ctx());
        assert!(drafts_for(&Delta { from_at: date("2026-08-20"), to_at: date("2026-08-21"), ..delta(1500.0) }, &full, &f.ctx()).is_ok());
    }

    #[test]
    fn without_marks_the_suggestion_uses_days_with_no_recorded_play() {
        let mut f = Fixture::new();
        f.sessions = vec![session("9", "2026-08-15T20:00:00+00:00", "2026-08-15T21:00:00+00:00"), session("9", "2026-08-16T20:00:00+00:00", "2026-08-16T21:00:00+00:00")];
        let (days, basis) = quiet_days(&interval_days(&delta(60.0), date("2026-08-26")), &f.ctx());
        assert_eq!(basis, Basis::NoRecordedPlay);
        assert!(!days.contains(&date("2026-08-15")) && days.contains(&date("2026-08-17")));
    }

    #[test]
    fn hours_placed_earlier_do_not_make_a_day_look_played() {
        let mut f = Fixture::new();
        f.sessions = vec![session("9", "2026-08-15T20:00:00+00:00", "2026-08-15T21:00:00+00:00")];
        let ctx = Context { recorded: &[], ..f.ctx() };
        let (days, _) = quiet_days(&interval_days(&delta(60.0), date("2026-08-26")), &ctx);
        assert!(days.contains(&date("2026-08-15")));
    }

    #[test]
    fn with_marks_the_suggestion_uses_the_days_moth_was_off() {
        let mut f = Fixture::new();
        f.ran = ["2026-08-20", "2026-08-21"].iter().map(|d| date(d)).collect();
        f.sessions = vec![session("9", "2026-08-22T20:00:00+00:00", "2026-08-22T21:00:00+00:00")];
        let (days, basis) = quiet_days(&interval_days(&delta(60.0), date("2026-08-26")), &f.ctx());
        assert_eq!(basis, Basis::MothWasOff);
        assert!(!days.contains(&date("2026-08-20")) && days.contains(&date("2026-08-22")) && days.contains(&date("2026-08-16")));
    }

    #[test]
    fn when_every_day_has_play_the_whole_interval_is_offered() {
        let mut f = Fixture::new();
        f.sessions = (14..=24).map(|d| session("9", &format!("2026-08-{d}T20:00:00+00:00"), &format!("2026-08-{d}T21:00:00+00:00"))).collect();
        assert_eq!(quiet_days(&interval_days(&delta(60.0), date("2026-08-26")), &f.ctx()).0.len(), 11);
    }

    #[test]
    fn suggested_times_dodge_recorded_play() {
        let mut f = Fixture::new();
        f.sessions = vec![session("9", "2026-08-20T19:30:00+00:00", "2026-08-20T21:00:00+00:00")];
        let busy = busy_on(&f.ctx(), date("2026-08-20"));
        assert_eq!(busy, vec![(1170, 1260)]);
        let start = fit_start(&f.ctx(), date("2026-08-20"), 1200, 120);
        assert!(is_free(&f.ctx(), date("2026-08-20"), start, 120));
        assert!(fit_start(&f.ctx(), date("2026-08-19"), 1200, 60) == 1200);
    }

    #[test]
    fn suggestions_always_validate_and_sum_to_the_delta() {
        let mut f = Fixture::new();
        f.sessions = vec![session("9", "2026-08-15T20:00:00+00:00", "2026-08-15T23:00:00+00:00")];
        let d = delta(361.0);
        let days = suggested_days(&d, &f.ctx());
        assert_eq!(days.iter().map(|x| x.minutes).sum::<u32>(), 361);
        assert!(drafts_for(&d, &days, &f.ctx()).is_ok());
    }

    #[test]
    fn an_answer_must_add_up_to_the_delta_within_a_minute() {
        let f = Fixture::new();
        let d = delta(360.0);
        assert!(drafts_for(&d, &[day("2026-08-20", "20:00", 200), day("2026-08-21", "20:00", 160)], &f.ctx()).is_ok());
        assert!(drafts_for(&d, &[day("2026-08-20", "20:00", 200), day("2026-08-21", "20:00", 159)], &f.ctx()).is_ok());
        let err = drafts_for(&d, &[day("2026-08-20", "20:00", 200)], &f.ctx()).unwrap_err();
        assert_eq!(err, "These days add up to 3h 20m; Steam said 6h.");
        assert!(drafts_for(&d, &[day("2026-08-20", "20:00", 0)], &f.ctx()).is_err());
    }

    #[test]
    fn days_must_sit_inside_the_interval_not_in_the_future_and_not_twice() {
        let f = Fixture::new();
        let d = delta(60.0);
        assert!(drafts_for(&d, &[day("2026-08-13", "20:00", 60)], &f.ctx()).unwrap_err().contains("outside"));
        let mut late = delta(60.0);
        late.to_at = date("2026-08-30");
        assert!(drafts_for(&late, &[day("2026-08-27", "10:00", 60)], &f.ctx()).unwrap_err().contains("hasn't happened"));
        assert!(drafts_for(&d, &[day("2026-08-20", "20:00", 30), day("2026-08-20", "22:00", 30)], &f.ctx()).unwrap_err().contains("twice"));
        assert!(drafts_for(&d, &[day("nope", "20:00", 60)], &f.ctx()).is_err());
        assert!(drafts_for(&d, &[day("2026-08-20", "8pm", 60)], &f.ctx()).is_err());
    }

    #[test]
    fn times_must_stay_in_the_day_and_before_now() {
        let f = Fixture::new();
        let mut d = delta(120.0);
        d.to_at = date("2026-08-26");
        assert!(drafts_for(&d, &[day("2026-08-20", "23:00", 120)], &f.ctx()).unwrap_err().contains("midnight"));
        assert!(drafts_for(&d, &[day("2026-08-26", "11:00", 120)], &f.ctx()).unwrap_err().contains("after now"));
        assert!(drafts_for(&d, &[day("2026-08-26", "09:00", 120)], &f.ctx()).is_ok());
    }

    #[test]
    fn placed_play_may_not_overlap_recorded_play() {
        let mut f = Fixture::new();
        f.sessions = vec![session("9", "2026-08-20T20:30:00+00:00", "2026-08-20T21:30:00+00:00")];
        let d = delta(60.0);
        let err = drafts_for(&d, &[day("2026-08-20", "21:00", 60)], &f.ctx()).unwrap_err();
        assert!(err.contains("overlaps"), "{err}");
        assert!(drafts_for(&d, &[day("2026-08-20", "21:30", 60)], &f.ctx()).is_ok());
        assert!(drafts_for(&d, &[day("2026-08-20", "19:30", 60)], &f.ctx()).is_ok());
    }

    #[test]
    fn drafts_carry_real_start_and_end_in_the_local_offset() {
        let mut f = Fixture::new();
        f.ran.clear();
        let plus_two = FixedOffset::east_opt(7200).unwrap();
        let ctx = Context { zone: &plus_two, ..f.ctx() };
        let made = drafts_for(&delta(90.0), &[day("2026-08-20", "21:15", 90)], &ctx).unwrap();
        assert_eq!(made[0].start.to_rfc3339(), "2026-08-20T21:15:00+02:00");
        assert_eq!(made[0].end.to_rfc3339(), "2026-08-20T22:45:00+02:00");
        assert_eq!(made[0].minutes, 90.0);
    }

    struct NoSuchTime;

    impl Zone for NoSuchTime {
        fn offset_at(&self, _: DateTime<FixedOffset>) -> FixedOffset {
            FixedOffset::east_opt(0).unwrap()
        }

        fn stamp(&self, local: NaiveDateTime) -> Result<DateTime<FixedOffset>, String> {
            if local.time() == NaiveTime::MIN { Ok(FixedOffset::east_opt(0).unwrap().from_local_datetime(&local).unwrap()) } else { Err("gap".into()) }
        }
    }

    #[test]
    fn a_time_inside_a_clock_gap_says_it_does_not_exist_rather_than_past_midnight() {
        let f = Fixture::new();
        let ctx = Context { zone: &NoSuchTime, ..f.ctx() };
        let parsed = Parsed { date: date("2026-08-20"), start: 150, minutes: 30 };
        let err = check_fit(&parsed, &ctx).unwrap_err();
        assert!(err.contains("doesn't exist") && !err.contains("midnight"), "{err}");
    }

    fn europe_ctx<'a>(f: &'a Fixture, now: &str) -> Context<'a> {
        static EUROPE: crate::dateutil::test_zone::Europe = crate::dateutil::test_zone::Europe;
        Context { now: crate::dateutil::parse_dt(now), zone: &EUROPE, ..f.ctx() }
    }

    #[test]
    fn drafts_take_the_offset_in_force_at_each_moment_of_a_clock_change_day() {
        let f = Fixture::new();
        let ctx = europe_ctx(&f, "2026-11-02T12:00:00+00:00");
        let spring = Delta { from_at: date("2026-03-29"), to_at: date("2026-03-29"), ..delta(150.0) };
        let made = drafts_for(&spring, &[day("2026-03-29", "00:30", 30), day("2026-03-29", "03:30", 120)], &ctx);
        assert!(made.is_err(), "one day listed twice");
        let early = drafts_for(&Delta { minutes: 30.0, ..spring.clone() }, &[day("2026-03-29", "00:30", 30)], &ctx).unwrap();
        assert_eq!(early[0].start.to_rfc3339(), "2026-03-29T00:30:00+01:00");
        let late = drafts_for(&Delta { minutes: 120.0, ..spring.clone() }, &[day("2026-03-29", "20:00", 120)], &ctx).unwrap();
        assert_eq!((late[0].start.to_rfc3339(), late[0].end.to_rfc3339()), ("2026-03-29T20:00:00+02:00".to_string(), "2026-03-29T22:00:00+02:00".to_string()));
        let missing = drafts_for(&Delta { minutes: 30.0, ..spring }, &[day("2026-03-29", "02:15", 30)], &ctx).unwrap();
        assert_eq!(missing[0].start.to_rfc3339(), "2026-03-29T03:00:00+02:00");

        let autumn = Delta { from_at: date("2026-10-25"), to_at: date("2026-10-25"), ..delta(60.0) };
        let twice = drafts_for(&autumn, &[day("2026-10-25", "02:30", 60)], &ctx).unwrap();
        assert_eq!(twice[0].start.to_rfc3339(), "2026-10-25T02:30:00+02:00");
    }

    #[test]
    fn recorded_play_on_a_clock_change_day_is_placed_on_the_clock_the_person_saw() {
        let mut f = Fixture::new();
        f.sessions = vec![session("9", "2026-03-29T00:30:00+00:00", "2026-03-29T01:30:00+00:00")];
        let ctx = europe_ctx(&f, "2026-11-02T12:00:00+00:00");
        assert_eq!(busy_on(&ctx, date("2026-03-29")), vec![(90, 210)]);
        let blocked = drafts_for(&Delta { from_at: date("2026-03-29"), to_at: date("2026-03-29"), ..delta(30.0) }, &[day("2026-03-29", "02:00", 30)], &ctx);
        assert!(blocked.unwrap_err().contains("overlaps"));
    }

    #[test]
    fn play_is_checked_in_elapsed_minutes_on_a_day_with_a_clock_change() {
        let mut f = Fixture::new();
        f.sessions = vec![session("9", "2026-10-25T00:30:00+00:00", "2026-10-25T01:30:00+00:00")];
        let ctx = europe_ctx(&f, "2026-11-02T12:00:00+00:00");
        let autumn = Delta { from_at: date("2026-10-25"), to_at: date("2026-10-25"), ..delta(60.0) };
        let blocked = drafts_for(&autumn, &[day("2026-10-25", "02:30", 60)], &ctx);
        assert!(blocked.unwrap_err().contains("overlaps"), "02:30 happens twice; the first one is the recorded hour");
        let after = drafts_for(&autumn, &[day("2026-10-25", "03:00", 60)], &ctx).unwrap();
        assert_eq!(after[0].start.to_rfc3339(), "2026-10-25T03:00:00+01:00");
        let long_day = Delta { minutes: 90.0, ..autumn.clone() };
        assert!(drafts_for(&long_day, &[day("2026-10-25", "23:00", 90)], &ctx).unwrap_err().contains("past midnight"));
        assert_eq!(room_on(&ctx, date("2026-10-25")), SANE_DAY_MINUTES);
        let spring = Delta { from_at: date("2026-03-29"), to_at: date("2026-03-29"), ..delta(60.0) };
        assert!(drafts_for(&spring, &[day("2026-03-29", "23:30", 60)], &ctx).unwrap_err().contains("past midnight"));
        let suggested = suggested_days(&autumn, &ctx);
        assert!(drafts_for(&autumn, &suggested, &ctx).is_ok(), "what is suggested always validates: {suggested:?}");
    }

    #[test]
    fn today_is_the_persons_day_not_the_stamp_of_now() {
        let f = Fixture::new();
        let ctx = europe_ctx(&f, "2026-03-28T23:30:00+00:00");
        assert_eq!(ctx.today(), date("2026-03-29"));
    }

    #[test]
    fn the_question_reads_like_the_gate_example() {
        let f = Fixture::new();
        let q = question(&delta(360.0), "Hades", &f.ctx());
        assert_eq!(q.title, "Steam says 6h of Hades between 14 and 24 Aug that Moth didn't see.");
        assert_eq!(q.hours_label, "6h");
        assert_eq!(q.days.iter().map(|d| d.minutes).sum::<u32>(), 360);
        assert!(q.other_days.iter().all(|o| !q.days.iter().any(|d| d.date == o.date)));
        assert_eq!(q.days.len() + q.other_days.len(), 11);
    }

    #[test]
    fn a_shared_month_is_dropped_only_where_the_language_ends_dates_with_it() {
        let range = |l: Lang| interval_label(l, date("2026-09-14"), date("2026-09-24"), 2026);
        assert!(range(Lang::German).starts_with("14. "), "{}", range(Lang::German));
        assert!(!range(Lang::Japanese).starts_with("14"), "{}", range(Lang::Japanese));
    }

    #[test]
    fn interval_labels_share_a_month_and_show_other_years() {
        assert_eq!(interval_label(Lang::English, date("2026-08-14"), date("2026-08-24"), 2026), "14 and 24 Aug");
        assert_eq!(interval_label(Lang::English, date("2026-07-30"), date("2026-08-04"), 2026), "30 Jul and 4 Aug");
        assert_eq!(interval_label(Lang::English, date("2025-12-30"), date("2026-01-04"), 2026), "30 Dec 2025 and 4 Jan");
        assert_eq!(interval_label(Lang::English, date("2025-08-14"), date("2025-08-24"), 2026), "14 and 24 Aug 2025");
    }

    #[test]
    fn the_view_groups_games_of_one_sync_into_one_item() {
        let f = Fixture::new();
        let mut second = delta(120.0);
        second.appid = "200".into();
        let mut older = delta(60.0);
        older.from_at = date("2026-08-10");
        older.to_at = date("2026-08-14");
        let names: HashMap<String, String> = [("100".to_string(), "Hades".to_string()), ("200".to_string(), "Celeste".to_string())].into();
        let v = view(&[delta(360.0), second, older], &names, &f.ctx());
        assert_eq!((v.pending, v.groups.len()), (3, 2));
        assert_eq!(v.groups[0].questions.len(), 2);
        assert_eq!(v.groups[0].title, "Steam says 8h across 2 games between 14 and 24 Aug that Moth didn't see.");
        assert!(v.groups[1].title.contains("of Hades between 10 and 14 Aug"));
    }

    #[test]
    fn check_reports_the_running_total_and_the_first_problem() {
        let f = Fixture::new();
        let ok = check(&delta(360.0), &[day("2026-08-20", "10:00", 360)], &f.ctx());
        assert!(ok.ok && ok.total_label == "6h of 6h");
        let short = check(&delta(360.0), &[day("2026-08-20", "20:00", 100)], &f.ctx());
        assert!(!short.ok);
        assert_eq!(short.total_label, "1h 40m of 6h");
    }

    #[test]
    fn answers_round_trip_through_their_keys() {
        for a in [Answer::Placed, Answer::NotPlay] {
            assert_eq!(Answer::from_key(a.key()), Some(a));
        }
        assert_eq!(Answer::from_key("pending"), None);
    }

    #[test]
    fn write_placement_fixture() {
        let sessions = vec![session("1", "2026-09-19T20:30:00+00:00", "2026-09-19T22:00:00+00:00"), session("1", "2026-09-21T20:00:00+00:00", "2026-09-21T21:30:00+00:00")];
        let ran = BTreeSet::new();
        let offset = FixedOffset::east_opt(0).unwrap();
        let now = crate::dateutil::parse_dt("2026-09-26T21:14:00+00:00");
        let ctx = Context { now, sessions: &sessions, recorded: &sessions, ran_days: &ran, start_hour: 20, zone: &offset, lang: Lang::English, lost: &[] };
        let mk = |appid: &str, from: &str, to: &str, minutes: f64| Delta { account: "acct".into(), store: "Steam".into(), appid: appid.into(), from_at: date(from), to_at: date(to), minutes };
        let deltas = [mk("1030300", "2026-09-14", "2026-09-24", 360.0), mk("753640", "2026-09-14", "2026-09-24", 90.0), mk("1205520", "2026-09-02", "2026-09-14", 45.0)];
        let names: HashMap<String, String> = [("1030300", "Hollow Knight: Silksong"), ("753640", "Outer Wilds"), ("1205520", "Pentiment")].iter().map(|(a, n)| (a.to_string(), n.to_string())).collect();
        let json = serde_json::to_string_pretty(&view(&deltas, &names, &ctx)).unwrap() + "\n";
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/placement");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pending.json"), json).unwrap();
        for code in crate::fixture_library::scene_langs() {
            let lang = Lang::from_code(code).unwrap();
            let json = serde_json::to_string_pretty(&view(&deltas, &names, &Context { lang, ..ctx })).unwrap() + "\n";
            let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/i18n").join(code);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("placement.json"), json).unwrap();
        }
    }

    fn hour_on(d: &str) -> Session {
        session("100", &format!("{d}T20:00:00+00:00"), &format!("{d}T21:00:00+00:00"))
    }

    fn after_recorded(snaps: &[Snapshot], recorded: &[Session], decisions: &[Decision]) -> Vec<Reduction> {
        let placed = [session("100", "2026-08-20T20:00:00+00:00", "2026-08-20T22:00:00+00:00")];
        reductions(&steam_history(snaps), recorded, &placed, decisions)
    }

    #[test]
    fn recorded_play_that_explains_part_of_a_placed_answer_takes_that_part_back_from_the_latest_day() {
        let snaps = [snap("2026-08-14", &[("100", 0)]), snap("2026-08-24", &[("100", 180)])];
        let decision = Decision { delta: delta(180.0), answer: Answer::Placed, days: vec![day("2026-08-18", "20:00", 60), day("2026-08-20", "20:00", 120)] };
        let out = after_recorded(&snaps, &[hour_on("2026-08-21")], std::slice::from_ref(&decision));
        assert_eq!(out.len(), 1);
        let after = out[0].after.as_ref().unwrap();
        assert_eq!((after.delta.minutes, after.days.clone()), (120.0, vec![day("2026-08-18", "20:00", 60), day("2026-08-20", "20:00", 60)]));
        assert_eq!(out[0].cuts, vec![Cut { date: date("2026-08-20"), start_time: "20:00".into(), minutes: 60 }]);
    }

    #[test]
    fn recorded_play_that_explains_all_of_it_drops_the_answer() {
        let snaps = [snap("2026-08-14", &[("100", 0)]), snap("2026-08-24", &[("100", 60)])];
        let decision = placed_decision(delta(60.0), "2026-08-20");
        let out = after_recorded(&snaps, &[hour_on("2026-08-21")], std::slice::from_ref(&decision));
        assert_eq!((out.len(), out[0].after.is_none(), out[0].cuts.len()), (1, true, 1));
    }

    #[test]
    fn a_reduced_answer_is_not_reduced_again_and_the_hours_are_not_asked_about() {
        let snaps = [snap("2026-08-14", &[("100", 0)]), snap("2026-08-24", &[("100", 180)])];
        let recorded = [hour_on("2026-08-21")];
        let decision = placed_decision(delta(180.0), "2026-08-20");
        let first = after_recorded(&snaps, &recorded, std::slice::from_ref(&decision));
        let settled = first[0].after.clone().unwrap();
        assert!(after_recorded(&snaps, &recorded, std::slice::from_ref(&settled)).is_empty());
        let placed = [session("100", "2026-08-20T20:00:00+00:00", "2026-08-20T22:00:00+00:00")];
        assert!(pending_deltas(&steam_history(&snaps), &recorded, &placed, &[settled]).is_empty());
    }

    #[test]
    fn the_result_does_not_depend_on_the_order_recorded_play_or_answers_arrive_in() {
        let snaps = [snap("2026-08-14", &[("100", 0)]), snap("2026-08-24", &[("100", 240)])];
        let recorded = [hour_on("2026-08-21"), hour_on("2026-08-22")];
        let interval = Decision { delta: delta(240.0), answer: Answer::Placed, days: vec![day("2026-08-18", "20:00", 120), day("2026-08-20", "20:00", 120)] };
        let backwards: Vec<Session> = recorded.iter().rev().cloned().collect();
        assert_eq!(after_recorded(&snaps, &recorded, std::slice::from_ref(&interval)), after_recorded(&snaps, &backwards, std::slice::from_ref(&interval)));
        let one_at_a_time = after_recorded(&snaps, &recorded[..1], std::slice::from_ref(&interval));
        let then_both = after_recorded(&snaps, &recorded, &[one_at_a_time[0].after.clone().unwrap()]);
        let at_once = after_recorded(&snaps, &recorded, std::slice::from_ref(&interval));
        assert_eq!(then_both[0].after.as_ref().unwrap().delta.minutes, at_once[0].after.as_ref().unwrap().delta.minutes);
    }

    #[test]
    fn hours_left_out_as_not_play_are_cut_before_hours_that_were_placed() {
        let snaps = [snap("2026-08-14", &[("100", 0)]), snap("2026-08-24", &[("100", 180)])];
        let extra = Delta { from_at: date("2026-08-24"), ..delta(60.0) };
        let placed = placed_decision(delta(120.0), "2026-08-20");
        let left_out = Decision { delta: extra, answer: Answer::NotPlay, days: vec![] };
        assert!(after_recorded(&snaps, &[hour_on("2026-08-21")], &[placed, left_out]).is_empty());
    }

    #[test]
    fn a_placed_answer_a_minute_short_of_its_hours_still_gives_back_what_its_days_hold() {
        let snaps = [snap("2026-08-14", &[("100", 0)]), snap("2026-08-24", &[("100", 61)])];
        let short = Decision { delta: delta(61.0), answer: Answer::Placed, days: vec![day("2026-08-20", "20:00", 60)] };
        let out = after_recorded(&snaps, &[session("100", "2026-08-21T20:00:00+00:00", "2026-08-21T21:01:00+00:00")], &[short]);
        assert_eq!((out.len(), out[0].cuts.iter().map(|c| c.minutes).sum::<u32>()), (1, 60));
    }

    #[test]
    fn answers_with_no_matching_interval_or_no_days_to_give_back_are_left_alone() {
        let snaps = [snap("2026-08-14", &[("100", 0)]), snap("2026-08-24", &[("100", 60)])];
        let no_days = Decision { delta: delta(60.0), answer: Answer::Placed, days: vec![] };
        assert!(after_recorded(&snaps, &[hour_on("2026-08-21")], &[no_days]).is_empty());
        let hidden = placed_decision(delta(60.0), "2026-08-20");
        assert!(reductions(&[], &[hour_on("2026-08-21")], &[session("100", "2026-08-20T20:00:00+00:00", "2026-08-20T21:00:00+00:00")], &[hidden]).is_empty());
    }
}
