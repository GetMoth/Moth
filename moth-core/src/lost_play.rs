//! Play Moth could not keep: a session the watcher lost (it began while the watcher was down, or was
//! seen for under a minute) and whose game closed before the watcher came back. Pure: the store's extra hours, once they arrive, pre-fill the
//! Needs-you question at the lost session's start. See src-tauri/README.md "Missed play".

use chrono::{DateTime, Duration, FixedOffset, Timelike};

use crate::domain::Session;
use crate::placement::{suggestion, Context, Delta, PlacementDayInput};

pub const EXPIRY_DAYS: i64 = 7;
pub const NOTE_KEEP_DAYS: i64 = 7;
const DAY_MINUTES: i64 = 24 * 60;

#[derive(Debug, Clone, PartialEq)]
pub struct LostPlay {
    pub id: i64,
    pub appid: String,
    pub start: DateTime<FixedOffset>,
    pub noticed: DateTime<FixedOffset>,
}

impl LostPlay {
    /// The longest the lost session can have been, in whole minutes.
    pub fn window_minutes(&self) -> i64 {
        (self.noticed - self.start).num_minutes().max(0)
    }

    pub fn expired(&self, now: DateTime<FixedOffset>) -> bool {
        now - self.noticed >= Duration::days(EXPIRY_DAYS)
    }
}

/// A lost session tied to the one store delta that will supply its hours.
#[derive(Debug, Clone, PartialEq)]
pub struct Bound {
    pub delta_id: String,
    pub start: DateTime<FixedOffset>,
    pub noticed: DateTime<FixedOffset>,
}

/// Whether `delta` can supply the hours of a session that began on `day` (the person's own day): hours
/// the store reported, for an interval that day falls in.
pub fn could_supply(delta: &Delta, day: chrono::NaiveDate) -> bool {
    delta.minutes.round() >= 1.0 && day >= delta.from_at && day <= delta.to_at
}

/// The suggested days with the first one at the lost session's start, as long as the store's extra
/// hours allow and as the session could have run (never past when Moth noticed, nor now). Hours beyond
/// that are spread by the usual rules on the other days. `None` when the delta has no lost session bound to it.
pub fn prefill(delta: &Delta, ctx: &Context) -> Option<Vec<PlacementDayInput>> {
    let bound = ctx.lost.iter().find(|b| b.delta_id == delta.id())?;
    let total = delta.minutes.round() as i64;
    let local = bound.start.with_timezone(&ctx.zone.offset_at(bound.start));
    let (date, start_minute) = (local.date_naive(), i64::from(local.time().num_seconds_from_midnight()) / 60);
    if date < delta.from_at || date > delta.to_at {
        return None;
    }
    let ceiling = bound.noticed.min(ctx.now);
    let take = total.min((ceiling - bound.start).num_minutes()).min(DAY_MINUTES - start_minute);
    if take < 1 {
        return None;
    }
    let first = PlacementDayInput { date: date.to_string(), start_time: format!("{:02}:{:02}", start_minute / 60, start_minute % 60), minutes: take as u32 };
    if take == total {
        return Some(vec![first]);
    }
    let midnight = |d: chrono::NaiveDate| ctx.zone.stamp(d.and_time(chrono::NaiveTime::MIN)).ok();
    let day_span = midnight(date).zip(midnight(date + Duration::days(1)))?;
    let held = Session { appid: delta.appid.clone(), start: day_span.0, end: Some(day_span.1), minutes: (day_span.1 - day_span.0).num_minutes() as f64, flagged: false };
    let sessions: Vec<Session> = ctx.sessions.iter().cloned().chain([held]).collect();
    let around = Context { now: ctx.now, sessions: &sessions, recorded: ctx.recorded, ran_days: ctx.ran_days, start_hour: ctx.start_hour, zone: ctx.zone, lang: ctx.lang, lost: &[] };
    let (rest, left) = suggestion(&Delta { minutes: (total - take) as f64, ..delta.clone() }, &around);
    if left > 0 || rest.iter().any(|d| d.date == first.date) {
        return None;
    }
    let mut days: Vec<PlacementDayInput> = std::iter::once(first).chain(rest).collect();
    days.sort_by(|a, b| a.date.cmp(&b.date));
    Some(days)
}

/// Where a lost session stands, for the plain notice about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Waiting for a store that reports play time.
    Waiting,
    /// The store has no play time for this game.
    NoHours,
    /// Seven days passed and the store reported nothing for it.
    Expired,
}

impl Standing {
    pub fn key(self) -> &'static str {
        match self {
            Standing::Waiting => "waiting",
            Standing::NoHours => "no_hours",
            Standing::Expired => "expired",
        }
    }

    pub fn from_key(key: &str) -> Option<Standing> {
        [Standing::Waiting, Standing::NoHours, Standing::Expired].into_iter().find(|s| s.key() == key)
    }
}

/// `when` is the start in the reader's words ("Thu 14 Aug, 20:15"); the note is worded in `lang`.
pub fn note(lang: crate::i18n::Lang, standing: Standing, game: &str, when: &str, window: i64) -> String {
    use crate::i18n::{tr_plural_with, tr_with};
    let up_to = crate::format::fhm_l(lang, window as f64 / 60.0);
    match standing {
        Standing::Waiting => tr_with(lang, "Moth lost track of a {} session that began {}: the game closed while Moth was off. When the store counts the extra hours, Moth will offer to place them from that start (up to {}).", &[game, when, &up_to]),
        Standing::NoHours => tr_with(lang, "Moth lost track of a {} session that began {}: the game closed while Moth was off. Its store does not report play time, so Moth cannot fill it in. You can add the time by hand.", &[game, when]),
        Standing::Expired => tr_plural_with(lang, EXPIRY_DAYS, "Moth lost track of a {2} session that began {3}, and the store reported no extra hours for it in 1 day. Moth stopped waiting. You can add the time by hand.", "Moth lost track of a {2} session that began {3}, and the store reported no extra hours for it in {1} days. Moth stopped waiting. You can add the time by hand.", &[game, when]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dateutil::{parse_date, parse_dt};
    use crate::placement::Context;
    use std::collections::BTreeSet;

    fn delta(minutes: f64) -> Delta {
        Delta { account: "acct".into(), store: "Steam".into(), appid: "100".into(), from_at: parse_date("2026-08-14"), to_at: parse_date("2026-08-24"), minutes }
    }

    fn bound(delta: &Delta, start: &str, noticed: &str) -> Bound {
        Bound { delta_id: delta.id(), start: parse_dt(start), noticed: parse_dt(noticed) }
    }

    fn days(d: &Delta, lost: &[Bound], now: &str) -> Option<Vec<PlacementDayInput>> {
        static UTC: FixedOffset = FixedOffset::east_opt(0).unwrap();
        let (sessions, ran): (Vec<Session>, BTreeSet<_>) = (vec![], BTreeSet::new());
        prefill(d, &Context { now: parse_dt(now), sessions: &sessions, recorded: &sessions, ran_days: &ran, start_hour: 20, zone: &UTC, lang: crate::i18n::Lang::English, lost })
    }

    #[test]
    fn the_first_day_starts_where_the_lost_session_started_and_is_never_longer_than_the_store_allows() {
        let d = delta(45.0);
        let lost = [bound(&d, "2026-08-20T18:10:00+00:00", "2026-08-20T21:00:00+00:00")];
        let got = days(&d, &lost, "2026-08-26T12:00:00+00:00").unwrap();
        assert_eq!(got, vec![PlacementDayInput { date: "2026-08-20".into(), start_time: "18:10".into(), minutes: 45 }]);
    }

    #[test]
    fn it_is_never_longer_than_the_window_and_the_extra_is_spread_by_the_usual_rules_around_it() {
        let d = delta(300.0);
        let lost = [bound(&d, "2026-08-20T18:00:00+00:00", "2026-08-20T19:30:00+00:00")];
        let got = days(&d, &lost, "2026-08-26T12:00:00+00:00").unwrap();
        let first: Vec<_> = got.iter().filter(|g| g.date == "2026-08-20").collect();
        assert_eq!((first.len(), first[0].start_time.as_str(), first[0].minutes), (1, "18:00", 90));
        assert_eq!(got.iter().map(|g| g.minutes).sum::<u32>(), 300);
    }

    #[test]
    fn it_stays_out_of_the_future_and_off_a_session_with_no_window_or_the_wrong_interval() {
        let d = delta(120.0);
        let lost = [bound(&d, "2026-08-24T11:30:00+00:00", "2026-08-24T14:00:00+00:00")];
        let got = days(&d, &lost, "2026-08-24T12:00:00+00:00").unwrap();
        assert_eq!(got[0].minutes, 30);
        let none = [bound(&d, "2026-08-20T18:00:00+00:00", "2026-08-20T18:00:00+00:00")];
        assert_eq!(days(&d, &none, "2026-08-26T12:00:00+00:00"), None);
        let outside = [bound(&d, "2026-08-10T18:00:00+00:00", "2026-08-10T20:00:00+00:00")];
        assert_eq!(days(&d, &outside, "2026-08-26T12:00:00+00:00"), None);
        assert_eq!(days(&d, &[], "2026-08-26T12:00:00+00:00"), None);
    }

    #[test]
    fn a_mark_expires_after_seven_days_and_its_window_is_whole_minutes() {
        let mark = LostPlay { id: 1, appid: "100".into(), start: parse_dt("2026-08-20T18:00:00+00:00"), noticed: parse_dt("2026-08-20T18:59:59+00:00") };
        assert_eq!(mark.window_minutes(), 59);
        assert!(!mark.expired(parse_dt("2026-08-27T18:59:58+00:00")));
        assert!(mark.expired(parse_dt("2026-08-27T18:59:59+00:00")));
    }
}
