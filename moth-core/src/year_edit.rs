//! The rules for editing sessions from Year: parsing the times the dialog
//! sends, checking a span, and working out what a split or merge leaves.
//! Plain data in and out; storage applies the plans.

use chrono::{DateTime, Datelike, Duration, NaiveDateTime, Utc};

use crate::i18n::{tr, tr_with, Lang};
use crate::numeric::round;

pub const MAX_SESSION_HOURS: f64 = 24.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub id: i64,
    pub appid: String,
    pub start: NaiveDateTime,
    pub end: Option<NaiveDateTime>,
    /// The same instants as epoch seconds, so ordering and spans survive a clock change.
    pub start_epoch: i64,
    pub end_epoch: Option<i64>,
    pub minutes: f64,
}

pub fn parse_local(lang: Lang, text: &str) -> Result<NaiveDateTime, String> {
    ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(text.trim(), f).ok())
        .ok_or_else(|| tr_with(lang, "{} is not a date and time", &[&format!("{text:?}")]))
}

/// Minutes between the times (`elapsed_secs` is the gap between the resolved instants, so a clock change inside the span is not counted), once the span makes sense: it ends after it
/// starts, isn't longer than a day and isn't in the future.
pub fn span_minutes(lang: Lang, start: NaiveDateTime, end: NaiveDateTime, now: NaiveDateTime, elapsed_secs: i64) -> Result<f64, String> {
    if end <= start || elapsed_secs <= 0 {
        return Err(tr(lang, "A session has to end after it starts."));
    }
    if end > now {
        return Err(tr(lang, "A session can't end in the future."));
    }
    if start.year() < crate::dateutil::FIRST_YEAR {
        return Err(tr(lang, "A session can't start before 1970."));
    }
    let minutes = round(elapsed_secs as f64 / 60.0, 1);
    if minutes > MAX_SESSION_HOURS * 60.0 {
        return Err(tr(lang, "A session can't be longer than 24 hours."));
    }
    Ok(minutes)
}

/// Played minutes after a session's times are edited: the old minutes plus whatever time the span gained, never
/// more than the new span. Trimming never invents play, and growing a paused session adds only the added time,
/// so the pause stays out of play.
pub fn edited_minutes(new_span_minutes: f64, old_elapsed_secs: i64, old_minutes: f64) -> f64 {
    let gained = (new_span_minutes - old_elapsed_secs as f64 / 60.0).max(0.0);
    round(new_span_minutes.min(old_minutes + gained), 1)
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplitPlan {
    pub first_end: NaiveDateTime,
    pub first_minutes: f64,
    pub second_start: NaiveDateTime,
    pub second_end: NaiveDateTime,
    pub second_minutes: f64,
}

/// Cuts a session `at_minutes` after its start; both halves keep what played.
pub fn split_plan(lang: Lang, p: &Piece, at_minutes: f64) -> Result<SplitPlan, String> {
    if !(at_minutes > 0.0 && at_minutes < p.minutes) {
        return Err(tr(lang, "Split somewhere inside the session."));
    }
    let mid = p.start + Duration::seconds((at_minutes * 60.0).round() as i64);
    let end = p.end.unwrap_or_else(|| p.start + Duration::seconds((p.minutes * 60.0).round() as i64));
    Ok(SplitPlan { first_end: mid, first_minutes: round(at_minutes, 1), second_start: mid, second_end: end, second_minutes: round(p.minutes - at_minutes, 1) })
}

#[derive(Debug, Clone, PartialEq)]
pub struct MergePlan {
    pub keep_id: i64,
    pub drop_ids: Vec<i64>,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub end_id: i64,
    /// What was played, not the wall-clock span: a gap between two sittings isn't play.
    pub minutes: f64,
}

pub fn merge_plan(lang: Lang, pieces: &[Piece]) -> Result<MergePlan, String> {
    if pieces.len() < 2 {
        return Err(tr(lang, "Pick at least two sessions to merge."));
    }
    if pieces.iter().any(|p| p.appid != pieces[0].appid) {
        return Err(tr(lang, "Only sessions of the same game can be merged."));
    }
    let mut sorted: Vec<&Piece> = pieces.iter().collect();
    sorted.sort_by_key(|p| (p.start_epoch, p.id));
    if (sorted[sorted.len() - 1].start.date() - sorted[0].start.date()).num_days() > 1 {
        return Err(tr(lang, "Only sessions on the same day or on neighbouring days can be merged."));
    }
    let end_epoch_of = |p: &Piece| p.end_epoch.unwrap_or(p.start_epoch + (p.minutes * 60.0).round() as i64);
    let end_of = |p: &Piece| p.end.unwrap_or_else(|| p.start + Duration::seconds((p.minutes * 60.0).round() as i64));
    let last = sorted.iter().copied().max_by_key(|p| end_epoch_of(p)).unwrap();
    let end = end_of(last);
    let span_minutes = (end_epoch_of(last) - sorted[0].start_epoch).max(0) as f64 / 60.0;
    if span_minutes > MAX_SESSION_HOURS * 60.0 {
        return Err(tr(lang, "Those sessions span more than 24 hours, so they can't be merged into one."));
    }
    Ok(MergePlan {
        keep_id: sorted[0].id,
        drop_ids: sorted[1..].iter().map(|p| p.id).collect(),
        start: sorted[0].start,
        end,
        end_id: last.id,
        minutes: round(sorted.iter().map(|p| p.minutes).sum::<f64>().min(span_minutes), 1),
    })
}

/// The parts of `[start, end]` that no span in `covered` already holds, in order. Spans may overlap each other and need not be sorted.
pub fn uncovered(start: DateTime<Utc>, end: DateTime<Utc>, covered: &[(DateTime<Utc>, DateTime<Utc>)]) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let mut spans: Vec<_> = covered.iter().filter(|(s, e)| e > s).copied().collect();
    spans.sort();
    let mut gaps = Vec::new();
    let mut at = start;
    for (s, e) in spans {
        if s > at {
            gaps.push((at, s.min(end)));
        }
        at = at.max(e);
        if at >= end {
            return gaps.into_iter().filter(|(a, b)| b > a).collect();
        }
    }
    if at < end {
        gaps.push((at, end));
    }
    gaps.into_iter().filter(|(a, b)| b > a).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        parse_local(Lang::English, s).unwrap()
    }

    fn piece(id: i64, appid: &str, start: &str, minutes: f64) -> Piece {
        let start = at(start);
        let end = start + Duration::minutes(minutes as i64);
        Piece { id, appid: appid.into(), start, end: Some(end), start_epoch: start.and_utc().timestamp(), end_epoch: Some(end.and_utc().timestamp()), minutes }
    }

    #[test]
    fn times_parse_with_or_without_seconds() {
        assert_eq!(at("2026-09-26T20:30"), at("2026-09-26T20:30:00"));
        assert!(parse_local(Lang::English, "tomorrow").is_err());
    }

    #[test]
    fn a_span_must_run_forward_inside_the_past_and_a_day() {
        let now = at("2026-09-26T22:00");
        assert_eq!(span_minutes(Lang::English, at("2026-09-26T20:00"), at("2026-09-26T20:42"), now, 42 * 60), Ok(42.0));
        assert!(span_minutes(Lang::English, at("2026-09-26T20:00"), at("2026-09-26T20:00"), now, 0).is_err());
        assert!(span_minutes(Lang::English, at("2026-09-26T21:00"), at("2026-09-26T23:00"), now, 7200).is_err());
        assert!(span_minutes(Lang::English, at("2026-09-24T08:00"), at("2026-09-26T08:00"), now, 48 * 3600).is_err());
        assert!(span_minutes(Lang::English, at("0026-09-26T20:00"), at("0026-09-26T20:42"), now, 42 * 60).is_err(), "a mistyped year is refused");
        assert_eq!(span_minutes(Lang::English, at("2026-03-29T01:00"), at("2026-03-29T04:00"), at("2026-03-30T00:00"), 2 * 3600), Ok(120.0), "a spring-forward hour is not play");
    }

    #[test]
    fn a_merge_never_counts_more_than_the_span_it_covers() {
        let plan = merge_plan(Lang::English, &[piece(1, "a", "2026-09-26T20:00", 60.0), piece(2, "a", "2026-09-26T20:30", 60.0)]).unwrap();
        assert_eq!(plan.minutes, 90.0);
        let apart = merge_plan(Lang::English, &[piece(1, "a", "2026-09-26T20:00", 30.0), piece(2, "a", "2026-09-26T22:00", 30.0)]).unwrap();
        assert_eq!(apart.minutes, 60.0);
    }

    #[test]
    fn an_edit_keeps_the_pause_out_of_play() {
        assert_eq!(edited_minutes(90.0, 3600, 50.0), 80.0, "the span grew by 30, the 10 paused stay out");
        assert_eq!(edited_minutes(30.0, 3600, 60.0), 30.0, "no pause: the whole span");
        assert_eq!(edited_minutes(5.0, 3600, 30.0), 5.0, "never errors, capped by the span");
    }

    #[test]
    fn trimming_a_long_auto_session_keeps_no_more_than_it_stored() {
        assert_eq!(edited_minutes(60.0, 3 * 3600, 60.0), 60.0);
        assert_eq!(edited_minutes(120.0, 3 * 3600, 60.0), 60.0);
        assert_eq!(edited_minutes(240.0, 3 * 3600, 60.0), 120.0);
    }

    #[test]
    fn a_merge_spanning_more_than_a_day_is_refused() {
        let err = merge_plan(Lang::English, &[piece(1, "a", "2026-09-26T01:00", 30.0), piece(2, "a", "2026-09-27T02:00", 30.0)]).unwrap_err();
        assert!(err.contains("24 hours"), "{err}");
        assert!(merge_plan(Lang::English, &[piece(1, "a", "2026-09-26T01:00", 30.0), piece(2, "a", "2026-09-27T00:00", 30.0)]).is_ok());
    }

    #[test]
    fn a_merge_needs_the_same_or_neighbouring_days() {
        let a = piece(1, "a", "2026-09-26T23:00", 30.0);
        assert!(merge_plan(Lang::English, &[a.clone(), piece(2, "a", "2026-09-27T01:00", 30.0)]).is_ok());
        assert!(merge_plan(Lang::English, &[a, piece(2, "a", "2026-09-28T01:00", 30.0)]).is_err());
    }

    #[test]
    fn a_split_keeps_every_played_minute() {
        let plan = split_plan(Lang::English, &piece(1, "a", "2026-09-26T20:00", 60.0), 25.0).unwrap();
        assert_eq!((plan.first_minutes, plan.second_minutes), (25.0, 35.0));
        assert_eq!(plan.second_start, at("2026-09-26T20:25"));
        assert_eq!(plan.second_end, at("2026-09-26T21:00"));
        assert!(split_plan(Lang::English, &piece(1, "a", "2026-09-26T20:00", 60.0), 60.0).is_err());
        assert!(split_plan(Lang::English, &piece(1, "a", "2026-09-26T20:00", 60.0), 0.0).is_err());
    }

    #[test]
    fn a_merge_adds_played_minutes_not_the_gap() {
        let plan = merge_plan(Lang::English, &[piece(7, "a", "2026-09-26T21:00", 30.0), piece(3, "a", "2026-09-26T19:00", 45.0)]).unwrap();
        assert_eq!((plan.keep_id, plan.drop_ids.clone()), (3, vec![7]));
        assert_eq!((plan.start, plan.end, plan.minutes), (at("2026-09-26T19:00"), at("2026-09-26T21:30"), 75.0));
    }

    #[test]
    fn a_merge_across_a_fall_back_caps_by_real_time() {
        let a = Piece { id: 1, appid: "a".into(), start: at("2026-10-25T01:00"), end: Some(at("2026-10-25T02:50")), start_epoch: 0, end_epoch: Some(110 * 60), minutes: 110.0 };
        let b = Piece { id: 2, appid: "a".into(), start: at("2026-10-25T02:05"), end: Some(at("2026-10-25T02:55")), start_epoch: 125 * 60, end_epoch: Some(175 * 60), minutes: 50.0 };
        let plan = merge_plan(Lang::English, &[b, a]).unwrap();
        assert_eq!((plan.keep_id, plan.end, plan.minutes), (1, at("2026-10-25T02:55"), 160.0));
    }

    #[test]
    fn a_merge_names_the_row_that_ends_last_even_when_local_ends_match() {
        let a = Piece { id: 1, appid: "a".into(), start: at("2026-11-01T01:00"), end: Some(at("2026-11-01T01:30")), start_epoch: 0, end_epoch: Some(30 * 60), minutes: 30.0 };
        let b = Piece { id: 2, appid: "a".into(), start: at("2026-11-01T01:10"), end: Some(at("2026-11-01T01:30")), start_epoch: 70 * 60, end_epoch: Some(90 * 60), minutes: 20.0 };
        let plan = merge_plan(Lang::English, &[a, b]).unwrap();
        assert_eq!((plan.keep_id, plan.end_id, plan.end), (1, 2, at("2026-11-01T01:30")));
    }

    #[test]
    fn a_merge_needs_two_sessions_of_one_game() {
        assert!(merge_plan(Lang::English, &[piece(1, "a", "2026-09-26T19:00", 10.0)]).is_err());
        assert!(merge_plan(Lang::English, &[piece(1, "a", "2026-09-26T19:00", 10.0), piece(2, "b", "2026-09-26T20:00", 10.0)]).is_err());
    }

    #[test]
    fn the_uncovered_parts_of_a_span_are_what_no_other_span_holds() {
        let at = |h: i64| DateTime::<Utc>::from_timestamp(h * 3600, 0).unwrap();
        assert_eq!(uncovered(at(10), at(14), &[]), [(at(10), at(14))]);
        assert_eq!(uncovered(at(10), at(14), &[(at(8), at(11)), (at(12), at(13))]), [(at(11), at(12)), (at(13), at(14))]);
        assert_eq!(uncovered(at(10), at(14), &[(at(13), at(20)), (at(9), at(12)), (at(11), at(12))]), [(at(12), at(13))]);
        assert!(uncovered(at(10), at(14), &[(at(9), at(15))]).is_empty());
        assert_eq!(uncovered(at(10), at(14), &[(at(20), at(21))]), [(at(10), at(14))]);
    }
}
