//! "Was all of that play?" (Phase 12g): automatically recorded sessions long enough to be a game left
//! open, a missed idle stop (controller play) or a sleep the watcher couldn't see. The Needs-you inbox
//! asks once per session; Keep answers it, and Year → Sessions edits or splits it.

use std::collections::HashSet;

use chrono::{Datelike, NaiveDate};

use crate::i18n::{day_phrase_dow, tr, tr_with, Lang};
use serde::Serialize;

/// Never ask about anything shorter than this.
pub const MIN_MINUTES: f64 = 5.0 * 60.0;
/// Or shorter than this many times the usual session.
pub const USUAL_TIMES: f64 = 3.0;
/// Only recent sessions are worth a question.
pub const RECENT_DAYS: i64 = 14;
const USUAL_FROM: usize = 60;

/// One stored session, as the caller read it.
#[derive(Debug, Clone)]
pub struct SessionFact {
    /// The stored row id, which identifies the session (two rows can share a start).
    pub id: i64,
    pub start: String,
    pub day: NaiveDate,
    pub name: String,
    pub minutes: f64,
    /// Recorded by the watcher (not logged, imported or edited by hand).
    pub automatic: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LongSession {
    #[cfg_attr(any(test, feature = "ts"), ts(type = "number"))]
    pub id: i64,
    pub start: String,
    pub title: String,
    /// "Hades II · 9h 12m on Tue 14 Oct"
    pub sub: String,
    pub keep: String,
    pub review: String,
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

fn length(lang: Lang, minutes: f64) -> String {
    let m = minutes.round() as i64;
    tr_with(lang, "{}h {}m", &[&(m / 60).to_string(), &format!("{:02}", m % 60)])
}

/// The sessions to ask about, newest first. `answered` holds the row ids already kept.
pub fn long_sessions(lang: Lang, sessions: &[SessionFact], today: NaiveDate, answered: &HashSet<i64>) -> Vec<LongSession> {
    let mut auto: Vec<&SessionFact> = sessions.iter().filter(|s| s.automatic && s.minutes > 0.0).collect();
    auto.sort_by(|a, b| b.start.cmp(&a.start));
    let usual = median(auto.iter().take(USUAL_FROM).map(|s| s.minutes).collect()).unwrap_or(90.0);
    let limit = MIN_MINUTES.max(USUAL_TIMES * usual);
    auto.into_iter()
        .filter(|s| s.minutes >= limit && (today - s.day).num_days() <= RECENT_DAYS && s.day <= today && !answered.contains(&s.id))
        .map(|s| LongSession {
            id: s.id,
            start: s.start.clone(),
            title: tr(lang, "Was all of that play?"),
            sub: tr_with(lang, "{} · {} on {}", &[&s.name, &length(lang, s.minutes), &day_phrase_dow(lang, s.day, s.day.year())]),
            keep: tr(lang, "Keep it"),
            review: tr(lang, "Fix in Stats"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(start: &str, day: (i32, u32, u32), minutes: f64, automatic: bool) -> SessionFact {
        SessionFact { id: start.bytes().map(i64::from).sum(), start: start.into(), day: NaiveDate::from_ymd_opt(day.0, day.1, day.2).unwrap(), name: "Hades II".into(), minutes, automatic }
    }

    #[test]
    fn asks_about_recent_automatic_sessions_far_longer_than_usual_once() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
        let mut list: Vec<SessionFact> = (1..=20).map(|i| s(&format!("2026-09-{i:02}T20:00"), (2026, 9, i), 80.0, true)).collect();
        list.push(s("2026-10-14T20:00", (2026, 10, 14), 552.0, true));
        list.push(s("2026-10-13T20:00", (2026, 10, 13), 600.0, false));
        list.push(s("2026-09-20T20:00", (2026, 9, 20), 700.0, true));
        list.push(s("2026-10-12T20:00", (2026, 10, 12), 250.0, true));
        let asked = long_sessions(Lang::English, &list, today, &HashSet::new());
        assert_eq!(asked.len(), 1, "logged by hand, too old and under 5h are left alone: {asked:?}");
        assert_eq!(asked[0].sub, "Hades II · 9h 12m on Wed 14 Oct");
        let kept: HashSet<i64> = [asked[0].id].into();
        assert!(long_sessions(Lang::English, &list, today, &kept).is_empty());
    }

    #[test]
    fn the_day_of_a_long_session_reads_as_a_date_in_its_sentence() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
        let mut list: Vec<SessionFact> = (1..=20).map(|i| s(&format!("2026-09-{i:02}T20:00"), (2026, 9, i), 80.0, true)).collect();
        list.push(s("2026-10-14T20:00", (2026, 10, 14), 552.0, true));
        let sub = |lang| long_sessions(lang, &list, today, &HashSet::new())[0].sub.clone();
        assert!(sub(Lang::German).ends_with(" am Mi 14. Okt"), "{}", sub(Lang::German));
        assert!(sub(Lang::Italian).ends_with(" mer 14 ott") && !sub(Lang::Italian).contains(" il "), "{}", sub(Lang::Italian));
        assert!(sub(Lang::Latvian).ends_with(" 14. oktobr\u{12b}"), "{}", sub(Lang::Latvian));
    }

    #[test]
    fn keeping_one_of_two_sessions_with_the_same_start_leaves_the_other_asked() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
        let mut a = s("2026-10-14T20:00", (2026, 10, 14), 600.0, true);
        let mut b = a.clone();
        (a.id, b.id) = (1, 2);
        let kept: HashSet<i64> = [1].into();
        let mut list: Vec<SessionFact> = (1..=10).map(|i| SessionFact { id: 100 + i, ..s(&format!("2026-09-{i:02}T20:00"), (2026, 9, i as u32), 80.0, true) }).collect();
        list.extend([a, b]);
        let asked = long_sessions(Lang::English, &list, today, &kept);
        assert_eq!(asked.iter().map(|l| l.id).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn a_player_of_long_sessions_has_a_higher_bar() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
        let mut list: Vec<SessionFact> = (1..=10).map(|i| s(&format!("2026-10-0{}T20:00", i % 9 + 1), (2026, 10, i % 9 + 1), 240.0, true)).collect();
        list.push(s("2026-10-14T20:00", (2026, 10, 14), 600.0, true));
        assert!(long_sessions(Lang::English, &list, today, &HashSet::new()).is_empty(), "10h is under 3 × 4h");
    }
}
