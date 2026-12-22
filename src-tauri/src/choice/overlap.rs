//! Time added in Year over play Moth already recorded for the same game. Adding all of it counts those hours twice, adding only the part nobody recorded may be less than was played, so Moth asks once per game or for every game before the session is written, and writes nothing until it knows.

use anyhow::Result;
use chrono::{DateTime, Local, Utc};
use moth_core::choice_words;
use moth_core::choices::{game_scope, ChoiceKind, ChoiceQuestion};
use moth_core::i18n::{tr, tr_plural_with, Lang};
use rusqlite::Connection;
use serde_json::json;

use crate::choice::questions::{self as choice_questions, Answered};
use crate::year_edit::YearSessionEdit;

pub const WHOLE: &str = "whole";
pub const GAPS: &str = "gaps";
pub const NONE: &str = "none";
pub const MESSAGE: &str = "That time overlaps recorded play. Answer the question to add it.";

pub fn overlaps(conn: &Connection, appid: &str, start: DateTime<Utc>, end: DateTime<Utc>) -> Result<Vec<(DateTime<Utc>, DateTime<Utc>)>> {
    let mut stmt = conn.prepare("SELECT start, end FROM sessions WHERE appid = ?1 AND end IS NOT NULL")?;
    let rows = stmt.query_map([appid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (s, e) = row?;
        if let (Some(s), Some(e)) = (crate::dateutil::try_parse_dt(&s), crate::dateutil::try_parse_dt(&e)) {
            let (s, e) = (s.with_timezone(&Utc), e.with_timezone(&Utc));
            if s < end && e > start {
                out.push((s, e));
            }
        }
    }
    Ok(out)
}

pub fn overlaps_any(conn: &Connection, appids: &[String], start: DateTime<Utc>, end: DateTime<Utc>) -> Result<Vec<(DateTime<Utc>, DateTime<Utc>)>> {
    let mut out = Vec::new();
    for appid in appids {
        out.extend(overlaps(conn, appid, start, end)?);
    }
    Ok(out)
}

pub fn rule(conn: &Connection, appid: &str) -> Result<Option<String>> {
    Ok(crate::choice::rules::resolve(conn, ChoiceKind::LogOverlap, &[game_scope(appid)])?.map(|r| r.choice).filter(|c| [WHOLE, GAPS, NONE].contains(&c.as_str())))
}

fn name(conn: &Connection, appid: &str) -> String {
    crate::repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string())
}

pub fn ask(conn: &Connection, edit: &YearSessionEdit, covered_minutes: f64) -> Result<()> {
    let YearSessionEdit::Add { appid, start, end, device } = edit else { return Ok(()) };
    let id = format!("{}:{appid}#{start}#{end}", ChoiceKind::LogOverlap.key());
    let question = choice_words::overlap(crate::repo::language(conn), &id, appid, &name(conn, appid), covered_minutes);
    choice_questions::raise(conn, &question, &json!({"appid": appid, "start": start, "end": end, "device": device, "covered": covered_minutes}), chrono::Utc::now())
}

/// The stored question worded again in `lang`; `None` for a row raised before the context carried the minutes.
pub fn reworded(conn: &Connection, lang: Lang, id: &str, context: &serde_json::Value) -> Option<ChoiceQuestion> {
    let appid = context["appid"].as_str()?;
    Some(choice_words::overlap(lang, id, appid, &name(conn, appid), context["covered"].as_f64()?))
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let text = |k: &str| answered.context[k].as_str().unwrap_or_default().to_string();
    let edit = YearSessionEdit::Add { appid: text("appid"), start: text("start"), end: text("end"), device: answered.context["device"].as_str().map(str::to_string) };
    let ids = crate::year_edit::apply_with(conn, &edit, Local::now().naive_local(), Some(answered.option.as_str())).map_err(anyhow::Error::msg)?.1;
    let lang = crate::repo::language(conn);
    Ok(match (answered.option.as_str(), ids.len()) {
        (NONE, _) | (_, 0) => tr(lang, "Nothing was added."),
        (_, 1) => tr(lang, "Added the session."),
        (_, n) => tr_plural_with(lang, n as i64, "Added 1 session around what was recorded.", "Added {} sessions around what was recorded.", &[]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::choices::ANY;
    use chrono::NaiveDateTime;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn now() -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-09-26T23:00", "%Y-%m-%dT%H:%M").unwrap()
    }

    fn add(start: &str, end: &str) -> YearSessionEdit {
        YearSessionEdit::Add { appid: "local:1".into(), start: start.into(), end: end.into(), device: None }
    }

    fn minutes(c: &Connection) -> Vec<f64> {
        let mut m: Vec<f64> = crate::repo::load_sessions(c).unwrap().into_iter().filter_map(|s| s.minutes).collect();
        m.sort_by(f64::total_cmp);
        m
    }

    #[test]
    fn an_add_over_recorded_play_is_refused_until_chosen_and_then_written_the_chosen_way() {
        let c = conn();
        crate::year_edit::apply(&c, &add("2026-09-26T19:00", "2026-09-26T20:00"), now()).unwrap();
        let err = crate::year_edit::apply(&c, &add("2026-09-26T19:30", "2026-09-26T21:00"), now()).unwrap_err();
        assert_eq!(err, MESSAGE);
        assert_eq!(minutes(&c), [60.0]);
        ask(&c, &add("2026-09-26T19:30", "2026-09-26T21:00"), 30.0).unwrap();
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
        let answered = choice_questions::answer(&c, "log_overlap:local:1#2026-09-26T19:30#2026-09-26T21:00", GAPS, None).unwrap();
        apply(&c, &answered).unwrap();
        assert_eq!(minutes(&c), [60.0, 60.0]);
    }

    #[test]
    fn a_rule_decides_without_asking_and_none_adds_nothing() {
        let c = conn();
        crate::year_edit::apply(&c, &add("2026-09-26T19:00", "2026-09-26T20:00"), now()).unwrap();
        crate::choice::rules::remember(&c, ChoiceKind::LogOverlap, ANY, WHOLE).unwrap();
        crate::year_edit::apply(&c, &add("2026-09-26T19:30", "2026-09-26T20:30"), now()).unwrap();
        assert_eq!(minutes(&c), [60.0, 60.0]);
        crate::choice::rules::remember(&c, ChoiceKind::LogOverlap, &game_scope("local:1"), NONE).unwrap();
        crate::year_edit::apply(&c, &add("2026-09-26T19:10", "2026-09-26T19:50"), now()).unwrap();
        assert_eq!(minutes(&c), [60.0, 60.0]);
    }

    #[test]
    fn time_nothing_covers_is_added_without_a_question() {
        let c = conn();
        crate::year_edit::apply(&c, &add("2026-09-26T19:00", "2026-09-26T20:00"), now()).unwrap();
        crate::year_edit::apply(&c, &add("2026-09-26T20:00", "2026-09-26T21:00"), now()).unwrap();
        assert_eq!(minutes(&c), [60.0, 60.0]);
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
    }
}
