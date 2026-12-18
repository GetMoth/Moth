//! Turning Detect games on while a game the person stopped or removed is still blocked: whether to record that game again is theirs to say. Without an answer the block stays, and it lifts by itself when the game exits.

use anyhow::Result;
use chrono::Utc;
use moth_core::choice_words::{self, Decided};
use moth_core::choices::{game_scope, ChoiceKind, ChoiceQuestion};
use moth_core::i18n::{tr, Lang};
use rusqlite::Connection;
use serde_json::json;

use crate::choice::questions::{self as choice_questions, Answered};
use crate::{live, repo};

pub const RECORD: &str = "record";
pub const KEEP: &str = "keep";

fn id(appid: &str) -> String {
    format!("{}:{appid}", ChoiceKind::ExitBlock.key())
}

fn ask(conn: &Connection, appid: &str) -> Result<String> {
    let id = id(appid);
    let question = choice_words::exit_block(repo::language(conn), &id, appid, &name(conn, appid));
    choice_questions::raise(conn, &question, &json!({"appid": appid}), Utc::now())?;
    Ok(id)
}

fn name(conn: &Connection, appid: &str) -> String {
    repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string())
}

/// The stored question worded again in `lang`.
pub fn reworded(conn: &Connection, lang: Lang, id: &str, context: &serde_json::Value) -> Option<ChoiceQuestion> {
    let appid = context["appid"].as_str()?;
    Some(choice_words::exit_block(lang, id, appid, &name(conn, appid)))
}

/// Called when Detect games goes from off to on: games Moth started itself and that still run (`keep`) stay blocked, a remembered rule decides the rest, and what no rule covers is asked about.
pub fn detect_turned_on(conn: &Connection, keep: &[String]) -> Result<()> {
    live::locked(|| detect_turned_on_locked(conn, keep))
}

fn detect_turned_on_locked(conn: &Connection, keep: &[String]) -> Result<()> {
    let (blocked, _) = live::with_state(conn, |s| s.exit_blocked.iter().map(|(a, _)| a.clone()).collect::<Vec<_>>())?;
    let mut asked = Vec::new();
    let mut record = Vec::new();
    for appid in blocked.iter().filter(|a| !keep.contains(a)) {
        match crate::choice::rules::resolve(conn, ChoiceKind::ExitBlock, &[game_scope(appid)])?.map(|r| r.choice).as_deref() {
            Some(RECORD) => record.push(appid.clone()),
            Some(KEEP) => {}
            _ => asked.push(ask(conn, appid)?),
        }
    }
    choice_questions::withdraw_kind_not_in(conn, ChoiceKind::ExitBlock, &asked)?;
    if !record.is_empty() {
        live::with_state(conn, |s| record.iter().for_each(|a| s.unblock(a)))?;
        for appid in &record {
            choice_questions::journal(conn, ChoiceKind::ExitBlock, &Decided::ExitRecorded { name: name(conn, appid) }.stored(), None, Utc::now())?;
        }
    }
    Ok(())
}

pub fn withdraw_lifted(conn: &Connection, state: &moth_core::live::LiveState) -> Result<()> {
    let still: Vec<String> = state.exit_blocked.iter().map(|(a, _)| id(a)).collect();
    choice_questions::withdraw_kind_not_in(conn, ChoiceKind::ExitBlock, &still)
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let appid = answered.context["appid"].as_str().unwrap_or_default().to_string();
    let lang = repo::language(conn);
    if answered.option != RECORD {
        return Ok(tr(lang, "Keeping it stopped."));
    }
    let lifted = live::with_state(conn, |s| {
        let was = s.exit_blocked.iter().any(|(a, _)| *a == appid);
        s.unblock(&appid);
        !was
    })?
    .0;
    Ok(if lifted { tr(lang, "It had already exited.") } else { tr(lang, "Recording it again.") })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn blocked(c: &Connection) -> Vec<String> {
        live::read_state(c).unwrap().exit_blocked.into_iter().map(|(a, _)| a).collect()
    }

    #[test]
    fn with_no_rule_the_block_stays_and_one_question_is_asked_then_record_lifts_it() {
        let c = conn();
        live::with_state(&c, |s| s.exit_blocked.push(("a".into(), 0))).unwrap();
        detect_turned_on(&c, &[]).unwrap();
        detect_turned_on(&c, &[]).unwrap();
        assert_eq!(blocked(&c), vec!["a"]);
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
        let answered = choice_questions::answer(&c, &id("a"), RECORD, None).unwrap();
        apply(&c, &answered).unwrap();
        assert!(blocked(&c).is_empty());
    }

    #[test]
    fn keep_leaves_the_block_and_a_rule_decides_without_asking() {
        let c = conn();
        live::with_state(&c, |s| {
            s.exit_blocked.push(("a".into(), 0));
            s.exit_blocked.push(("b".into(), 0));
        })
        .unwrap();
        crate::choice::rules::remember(&c, ChoiceKind::ExitBlock, &game_scope("b"), RECORD).unwrap();
        detect_turned_on(&c, &[]).unwrap();
        assert_eq!(blocked(&c), vec!["a"]);
        assert_eq!(choice_questions::view(&c, Utc::now()).unwrap().decided.len(), 1);
        let answered = choice_questions::answer(&c, &id("a"), KEEP, None).unwrap();
        apply(&c, &answered).unwrap();
        assert_eq!(blocked(&c), vec!["a"]);
    }

    #[test]
    fn a_game_moth_started_and_still_runs_stays_blocked_without_a_question() {
        let c = conn();
        live::with_state(&c, |s| s.exit_blocked.push(("a".into(), 0))).unwrap();
        detect_turned_on(&c, &["a".to_string()]).unwrap();
        assert_eq!(blocked(&c), vec!["a"]);
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
    }

    #[test]
    fn a_question_goes_when_its_block_lifts_and_an_old_answer_does_not_unblock_a_newer_stop() {
        let c = conn();
        live::with_state(&c, |s| s.exit_blocked.push(("a".into(), 0))).unwrap();
        detect_turned_on(&c, &[]).unwrap();
        live::with_state_ending(&c, |s| {
            s.exit_blocked.clear();
            ((), vec![])
        })
        .unwrap();
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
        live::with_state(&c, |s| s.exit_blocked.push(("a".into(), 0))).unwrap();
        let answered = Answered { kind: ChoiceKind::ExitBlock, option: RECORD.into(), context: json!({"appid": "a"}) };
        assert_eq!(apply(&c, &answered).unwrap(), "Recording it again.");
    }
}
