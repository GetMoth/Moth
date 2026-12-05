//! Time the computer slept or the person sat idle while a game stayed open. Moth ends the session where the play stopped; whether the gap counts is the person's to say, so Moth asks once per game or for every game and until then counts none of it.

use anyhow::Result;
use chrono::{DateTime, Utc};
use moth_core::choice_words::{self, Decided};
use moth_core::choices::{game_scope, ChoiceKind, ChoiceQuestion};
use moth_core::i18n::{tr, Lang};
use moth_core::live::{EndReason, Ended};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;

use crate::choice_questions::{self, Answered};

pub const COUNT: &str = "count";
pub const SKIP: &str = "skip";
const SHORTEST_SECS: i64 = 60;

fn name(conn: &Connection, appid: &str) -> String {
    crate::repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string())
}

/// Deals with the gap after a session that ended by sleep or idleness has been saved.
pub fn after_end(conn: &Connection, ended: &Ended, now: DateTime<Utc>) -> Result<()> {
    if !ended.kept || !matches!(ended.reason, EndReason::Idle | EndReason::Slept) || (now - ended.end).num_seconds() < SHORTEST_SECS {
        return Ok(());
    }
    let slept = ended.reason == EndReason::Slept;
    match crate::choice_rules::resolve(conn, ChoiceKind::GapCounts, &[game_scope(&ended.appid)])?.map(|r| r.choice) {
        Some(c) if c == SKIP => Ok(()),
        Some(c) if c == COUNT => {
            if extend(conn, &ended.appid, &ended.start.to_rfc3339(), &ended.end.to_rfc3339(), &now.to_rfc3339())? {
                let record = Decided::GapCounted { name: name(conn, &ended.appid), minutes: (now - ended.end).num_seconds() as f64 / 60.0, slept };
                choice_questions::journal(conn, ChoiceKind::GapCounts, &record.stored(), None, now)?;
            }
            Ok(())
        }
        _ => ask(conn, ended, slept, now),
    }
}

fn ask(conn: &Connection, ended: &Ended, slept: bool, now: DateTime<Utc>) -> Result<()> {
    let id = format!("{}:{}#{}", ChoiceKind::GapCounts.key(), ended.appid, ended.end.to_rfc3339());
    let context = json!({"appid": ended.appid, "start": ended.start.to_rfc3339(), "end": ended.end.to_rfc3339(), "to": now.to_rfc3339(), "slept": slept});
    let question = choice_words::gap(crate::repo::language(conn), &id, &ended.appid, &name(conn, &ended.appid), (now - ended.end).num_seconds() as f64 / 60.0, slept);
    choice_questions::raise(conn, &question, &context, now)
}

/// The stored question worded again in `lang`; `None` for a row raised before the context said why the gap was.
pub fn reworded(conn: &Connection, lang: Lang, id: &str, context: &serde_json::Value) -> Option<ChoiceQuestion> {
    let appid = context["appid"].as_str()?;
    let gap = DateTime::parse_from_rfc3339(context["to"].as_str()?).ok()? - DateTime::parse_from_rfc3339(context["end"].as_str()?).ok()?;
    Some(choice_words::gap(lang, id, appid, &name(conn, appid), gap.num_seconds() as f64 / 60.0, context["slept"].as_bool()?))
}

fn extend(conn: &Connection, appid: &str, start: &str, end: &str, to: &str) -> Result<bool> {
    let row: Option<(i64, Option<f64>)> = conn.query_row("SELECT id, minutes FROM sessions WHERE appid = ?1 AND start = ?2 AND end = ?3", params![appid, start, end], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let (Some((id, minutes)), Ok(end), Ok(to)) = (row, DateTime::parse_from_rfc3339(end), DateTime::parse_from_rfc3339(to)) else { return Ok(false) };
    let added = (to - end).num_seconds() as f64 / 60.0;
    crate::session_events::amend(conn, id, |a| {
        a.end = Some(to.to_rfc3339());
        a.minutes = Some(crate::numeric::round(minutes.unwrap_or(0.0) + added, 1));
    })?;
    Ok(true)
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let lang = crate::repo::language(conn);
    if answered.option == SKIP {
        return Ok(tr(lang, "Left the gap uncounted."));
    }
    let field = |k: &str| answered.context[k].as_str().unwrap_or_default();
    Ok(if extend(conn, field("appid"), field("start"), field("end"), field("to"))? { tr(lang, "Counted the gap as play.") } else { tr(lang, "That session is no longer there.") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::choices::ANY;
    use crate::repo;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn ended(conn: &Connection, reason: EndReason) -> Ended {
        let start: DateTime<Utc> = "2026-10-30T10:00:00Z".parse().unwrap();
        let end = start + chrono::Duration::minutes(30);
        repo::append_session(conn, &repo::NewSession { appid: "1", start: &start.to_rfc3339(), end: &end.to_rfc3339(), minutes: 30.0, source: None, edited: false, kind: repo::KIND_AUTO, device: Some("PC") }).unwrap();
        Ended { appid: "1".into(), session_id: "s".into(), source: moth_core::live::LiveSource::Detected, start, end, played_secs: 1800.0, reason, kept: true }
    }

    fn minutes(conn: &Connection) -> f64 {
        conn.query_row("SELECT minutes FROM sessions", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn with_no_answer_the_gap_is_asked_about_and_counted_only_when_the_person_says() {
        let c = conn();
        let e = ended(&c, EndReason::Idle);
        let now = e.end + chrono::Duration::minutes(45);
        after_end(&c, &e, now).unwrap();
        after_end(&c, &e, now).unwrap();
        assert_eq!((minutes(&c), choice_questions::pending(&c).unwrap().items.len()), (30.0, 1));
        let q = choice_questions::pending(&c).unwrap().items.remove(0);
        let answered = choice_questions::answer(&c, &q.id, COUNT, None).unwrap();
        apply(&c, &answered).unwrap();
        assert_eq!(minutes(&c), 75.0);
    }

    #[test]
    fn a_saved_answer_counts_or_skips_without_a_question() {
        let c = conn();
        let e = ended(&c, EndReason::Slept);
        let now = e.end + chrono::Duration::hours(8);
        crate::choice_rules::remember(&c, ChoiceKind::GapCounts, ANY, SKIP).unwrap();
        after_end(&c, &e, now).unwrap();
        assert_eq!((minutes(&c), choice_questions::pending(&c).unwrap().items.len()), (30.0, 0));
        crate::choice_rules::remember(&c, ChoiceKind::GapCounts, &game_scope("1"), COUNT).unwrap();
        after_end(&c, &e, now).unwrap();
        assert_eq!(minutes(&c), 510.0);
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
    }

    #[test]
    fn other_endings_and_tiny_gaps_ask_nothing() {
        let c = conn();
        let e = ended(&c, EndReason::Stopped);
        after_end(&c, &e, e.end + chrono::Duration::hours(1)).unwrap();
        let idle = Ended { reason: EndReason::Idle, ..e };
        after_end(&c, &idle, idle.end + chrono::Duration::seconds(20)).unwrap();
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
    }
}
