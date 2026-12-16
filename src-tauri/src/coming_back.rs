//! The "Welcome back" question after a game (frame 1s). The question and its focus come from `moth_core::coming_back`; this
//! finds the session that just ended and the figures around it.

use std::path::Path;

use anyhow::Result;
use chrono::{DateTime, Datelike, Duration, TimeZone, Utc};
use rusqlite::Connection;

use moth_core::coming_back::{coming_back_view, ComingBackInput, ComingBackView};

use crate::repo::{self, SessionRow};
use crate::views;

/// A session counts as "just ended" for this long after its end.
const FRESH: Duration = Duration::hours(2);

fn clock<Tz: TimeZone>(at: &DateTime<chrono::FixedOffset>, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    at.with_timezone(tz).format("%H:%M").to_string()
}

fn hours_since<Tz: TimeZone>(sessions: &[SessionRow], from: chrono::NaiveDate, tz: &Tz) -> f64 {
    sessions
        .iter()
        .filter_map(|s| Some((crate::dateutil::try_parse_dt(&s.start)?, s)))
        .filter(|(start, _)| start.with_timezone(tz).date_naive() >= from)
        .map(|(_, s)| s)
        .map(|s| s.minutes.unwrap_or(0.0) / 60.0)
        .sum()
}

pub fn build<Tz: TimeZone>(conn: &Connection, data_dir: &Path, appid: &str, now: DateTime<Utc>, tz: Tz) -> Result<Option<ComingBackView>>
where
    Tz::Offset: std::fmt::Display,
{
    let sessions = repo::load_sessions(conn)?;
    let Some((start, last)) = sessions
        .iter()
        .filter(|s| s.appid == appid && s.kind != repo::KIND_MANUAL && s.kind != repo::KIND_UNTRACKED && s.source.as_deref() != Some("manual"))
        .filter_map(|s| Some((crate::dateutil::try_parse_dt(&s.start)?, s)))
        .max_by_key(|(start, _)| *start)
    else {
        return Ok(None);
    };
    let Some(end) = last.end.as_deref().and_then(crate::dateutil::try_parse_dt) else { return Ok(None) };
    if now.signed_duration_since(end) > FRESH {
        return Ok(None);
    }
    let user = repo::current_user(conn)?;
    let prefs = repo::load_prefs(conn, &user)?;
    let steam_id = repo::linked_steam_id(conn)?;
    let cards = views::compute_games(conn, data_dir, steam_id.as_deref(), &sessions, &prefs)?;
    let Some(card) = cards.iter().find(|c| c.appid == appid) else { return Ok(None) };

    let members = crate::tonight::members_of(&crate::library::build_groups(&cards, &repo::load_identities(conn)?), appid);
    let copies: Vec<&moth_core::game_rows::GameCard> = members.iter().filter_map(|m| cards.iter().find(|c| &c.appid == m)).collect();
    let (played_hours, estimate) = moth_core::world::merged_progress(&copies);

    let today = now.with_timezone(&tz).date_naive();
    let back = if prefs.week_start == "sunday" { today.weekday().num_days_from_sunday() } else { today.weekday().num_days_from_monday() };
    let week_from = today - Duration::days(i64::from(back));
    Ok(coming_back_view(&ComingBackInput {
        lang: repo::language(conn),
        appid: appid.to_string(),
        name: card.name.clone(),
        session_id: last.id,
        store_label: moth_core::i18n::tr(repo::language(conn), moth_core::stores::store_of(appid)),
        start_clock: clock(&start, &tz),
        end_clock: clock(&end, &tz),
        minutes: last.minutes.unwrap_or(0.0),
        played_hours,
        left_hours: estimate.map(|e| e.left),
        tonight_hours: hours_since(&sessions, today, &tz),
        week_hours: hours_since(&sessions, week_from, &tz),
        in_queue: prefs.selected.iter().any(|a| members.contains(a)),
        finished: copies.iter().any(|c| c.completed_at.is_some()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn setup() -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("moth-coming-back-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        repo::insert_local_game(&conn, "local:hades", "Hades: Complete").unwrap();
        (dir, conn)
    }

    fn add(conn: &Connection, start: &str, end: &str, minutes: f64) {
        repo::append_tracked_session(conn, &repo::TrackedSession { appid: "local:hades", start, end, minutes, flagged: false, note: None, device: None, recovered: false }).unwrap();
    }

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    #[test]
    fn the_session_that_just_ended_is_asked_about_in_local_clock_time() {
        let (dir, conn) = setup();
        add(&conn, "2026-10-17T19:02:00+00:00", "2026-10-17T20:14:00+00:00", 72.0);
        let tz = FixedOffset::east_opt(3600).unwrap();
        let v = build(&conn, &dir, "local:hades", at("2026-10-17T20:15:00Z"), tz).unwrap().unwrap();
        assert_eq!(v.title, "1h 12m of Hades.");
        assert!(v.sentence.starts_with("Saved from"));
        assert!(v.sentence.contains("20:02 to 21:14"), "{}", v.sentence);
        assert_eq!(v.footer, "Today 1h 12m · this week 1.2h");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_latest_session_is_by_instant_not_by_text_across_a_clock_change() {
        let (dir, conn) = setup();
        add(&conn, "2026-10-25T02:50:00+02:00", "2026-10-25T03:20:00+02:00", 30.0);
        add(&conn, "2026-10-25T02:20:00+01:00", "2026-10-25T03:20:00+01:00", 60.0);
        let tz = FixedOffset::east_opt(3600).unwrap();
        let v = build(&conn, &dir, "local:hades", at("2026-10-25T02:30:00Z"), tz).unwrap().unwrap();
        assert_eq!(v.title, "1h of Hades.");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn placed_store_hours_and_bad_rows_are_not_the_session_just_played() {
        let (dir, conn) = setup();
        add(&conn, "2026-10-17T19:00:00+00:00", "2026-10-17T20:00:00+00:00", 60.0);
        repo::append_session(&conn, &repo::NewSession { appid: "local:hades", start: "2026-10-17T19:30:00+00:00", end: "2026-10-17T20:10:00+00:00", minutes: 40.0, source: Some("placed"), edited: false, kind: repo::KIND_UNTRACKED, device: None }).unwrap();
        conn.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('local:hades', 'garbage', '2026-10-17T20:11:00+00:00', 5.0)", []).unwrap();
        conn.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('local:hades', '', '', 5.0)", []).unwrap();
        let tz = FixedOffset::east_opt(0).unwrap();
        let v = build(&conn, &dir, "local:hades", at("2026-10-17T20:15:00Z"), tz).unwrap().unwrap();
        assert_eq!(v.title, "1h of Hades.");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn nothing_is_asked_for_a_short_or_old_session() {
        let (dir, conn) = setup();
        let tz = FixedOffset::east_opt(0).unwrap();
        add(&conn, "2026-10-17T20:00:00+00:00", "2026-10-17T20:08:00+00:00", 8.0);
        assert!(build(&conn, &dir, "local:hades", at("2026-10-17T20:09:00Z"), tz).unwrap().is_none());
        add(&conn, "2026-10-17T10:00:00+00:00", "2026-10-17T11:00:00+00:00", 60.0);
        assert!(build(&conn, &dir, "local:hades", at("2026-10-17T20:09:00Z"), tz).unwrap().is_none());
        assert!(build(&conn, &dir, "local:nobody", at("2026-10-17T11:01:00Z"), tz).unwrap().is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_game_queued_on_one_store_is_queued_on_every_copy_with_the_hours_of_both() {
        let (dir, conn) = setup();
        crate::game_kinds::tests::mixed_group(&conn, ["game", "game"]);
        let user = repo::current_user(&conn).unwrap();
        let mut prefs = repo::load_prefs(&conn, &user).unwrap();
        prefs.selected = vec!["gog:9".into()];
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        for (appid, start, end) in [("gog:9", "2026-10-16T10:00:00+00:00", "2026-10-16T13:00:00+00:00"), ("1145360", "2026-10-17T19:00:00+00:00", "2026-10-17T20:00:00+00:00")] {
            let minutes = if appid == "gog:9" { 180.0 } else { 60.0 };
            repo::append_tracked_session(&conn, &repo::TrackedSession { appid, start, end, minutes, flagged: false, note: None, device: None, recovered: false }).unwrap();
        }
        let tz = FixedOffset::east_opt(0).unwrap();
        let now = at("2026-10-17T20:05:00Z");
        let steam = build(&conn, &dir, "1145360", now, tz).unwrap().unwrap();
        prefs.selected = vec!["1145360".into()];
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        let own = build(&conn, &dir, "1145360", now, tz).unwrap().unwrap();
        assert_eq!(serde_json::to_value(&steam).unwrap(), serde_json::to_value(&own).unwrap());
        assert!(serde_json::to_string(&steam).unwrap().contains("4h"), "{}", serde_json::to_string(&steam).unwrap());
        std::fs::remove_dir_all(&dir).ok();
    }
}
