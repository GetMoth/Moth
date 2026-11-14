//! A PlayStation gain that overlaps Remote Play minutes Moth recorded from the same game. The same hours may be counted twice, but PlayStation's figure is its own, so Moth asks before taking the stream off it, once per game or for every game, and otherwise leaves both.

use anyhow::Result;
use chrono::Utc;
use moth_core::choices::{game_scope, ChoiceKind, ChoiceOption, ChoiceQuestion, RememberOffer, ANY};
use moth_core::format::fhm;
use rusqlite::Connection;
use serde_json::json;

use crate::choice_questions::{self, Answered};

pub const DEDUCT: &str = "deduct";
pub const KEEP: &str = "keep";

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Deduct,
    Keep,
    Ask,
}

pub fn key(basis: &str, streamed: f64) -> String {
    format!("{basis}#{streamed:.1}")
}

pub fn verdict(conn: &Connection, appid: &str, key: &str) -> Result<Verdict> {
    if conn.query_row("SELECT EXISTS (SELECT 1 FROM stream_kept WHERE key = ?1)", [key], |r| r.get::<_, bool>(0))? {
        return Ok(Verdict::Keep);
    }
    Ok(match crate::choice_rules::resolve(conn, ChoiceKind::StreamVsPsn, &[game_scope(appid)])?.map(|r| r.choice) {
        Some(c) if c == DEDUCT => Verdict::Deduct,
        Some(c) if c == KEEP => Verdict::Keep,
        _ => Verdict::Ask,
    })
}

fn name(conn: &Connection, appid: &str) -> String {
    crate::repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string())
}

pub fn ask(conn: &Connection, appid: &str, key: &str, streamed: f64) -> Result<()> {
    let name = name(conn, appid);
    let question = ChoiceQuestion {
        id: format!("{}:{key}", ChoiceKind::StreamVsPsn.key()),
        kind: ChoiceKind::StreamVsPsn.key().to_string(),
        title: format!("{name}: take {} of Remote Play off the PlayStation hours?", fhm(streamed / 60.0)),
        sub: "PlayStation also counted this time, so it may be in your totals twice. Keeping both leaves PlayStation's figure as it reported it.".to_string(),
        options: vec![ChoiceOption { id: DEDUCT.into(), label: "Take it off the PlayStation hours".into() }, ChoiceOption { id: KEEP.into(), label: "Keep both".into() }],
        offers: vec![RememberOffer { scope: game_scope(appid), label: format!("Every time for {name}") }, RememberOffer { scope: ANY.to_string(), label: "Every time, for every game".to_string() }],
    };
    choice_questions::raise(conn, &question, &json!({"key": key}), Utc::now())
}

pub fn settle(conn: &Connection, asked: &[String]) -> Result<()> {
    let ids: Vec<String> = asked.iter().map(|k| format!("{}:{k}", ChoiceKind::StreamVsPsn.key())).collect();
    choice_questions::withdraw_kind_not_in(conn, ChoiceKind::StreamVsPsn, &ids)
}

pub fn journal_deducted(conn: &Connection, appid: &str, streamed: f64) -> Result<()> {
    choice_questions::journal(conn, ChoiceKind::StreamVsPsn, &format!("Took {} of Remote Play off the PlayStation hours for {}, as you chose.", fhm(streamed / 60.0), name(conn, appid)), None, Utc::now())
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let key = answered.context["key"].as_str().unwrap_or_default();
    if answered.option == KEEP {
        conn.execute("INSERT OR IGNORE INTO stream_kept (key) VALUES (?1)", [key])?;
        return Ok("Kept both.".to_string());
    }
    let n = crate::console_events::merge_remote_play_forced(conn, key)?;
    Ok(if n > 0 { "Took it off the PlayStation hours; nothing was left of that session.".to_string() } else { "Took it off the PlayStation hours.".to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    #[test]
    fn a_game_rule_beats_the_general_one_and_no_rule_asks() {
        let c = conn();
        assert_eq!(verdict(&c, "ps:a", "k#1.0").unwrap(), Verdict::Ask);
        crate::choice_rules::remember(&c, ChoiceKind::StreamVsPsn, ANY, KEEP).unwrap();
        crate::choice_rules::remember(&c, ChoiceKind::StreamVsPsn, &game_scope("ps:a"), DEDUCT).unwrap();
        assert_eq!(verdict(&c, "ps:a", "k#1.0").unwrap(), Verdict::Deduct);
        assert_eq!(verdict(&c, "ps:b", "k#1.0").unwrap(), Verdict::Keep);
    }

    #[test]
    fn keeping_both_is_remembered_for_that_stream_only() {
        let c = conn();
        ask(&c, "ps:a", "k#60.0", 60.0).unwrap();
        ask(&c, "ps:a", "k#60.0", 60.0).unwrap();
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
        let answered = choice_questions::answer(&c, "stream_vs_psn:k#60.0", KEEP, None).unwrap();
        apply(&c, &answered).unwrap();
        assert_eq!(verdict(&c, "ps:a", "k#60.0").unwrap(), Verdict::Keep);
        assert_eq!(verdict(&c, "ps:a", "k#70.0").unwrap(), Verdict::Ask);
        settle(&c, &[]).unwrap();
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
    }
}
