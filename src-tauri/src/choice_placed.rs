//! Store hours the person placed on a day that Moth later recorded play on. Taking the hours off the placed time loses nothing the person typed, but which of the two is right is theirs to say, so Moth asks once per game or for every game and otherwise leaves both.

use anyhow::Result;
use chrono::Utc;
use moth_core::choices::{game_scope, ChoiceKind, ChoiceOption, ChoiceQuestion, RememberOffer, ANY};
use moth_core::format::fhm;
use rusqlite::Connection;
use serde_json::json;

use crate::choice_questions::{self, Answered};

pub const REDUCE: &str = "reduce";
pub const KEEP: &str = "keep";

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Reduce,
    Keep,
    Ask,
}

pub fn verdict(conn: &Connection, appid: &str, key: &str) -> Result<Verdict> {
    if conn.query_row("SELECT EXISTS (SELECT 1 FROM placement_kept WHERE key = ?1)", [key], |r| r.get::<_, bool>(0))? {
        return Ok(Verdict::Keep);
    }
    Ok(match crate::choice_rules::resolve(conn, ChoiceKind::PlacedVsRecorded, &[game_scope(appid)])?.map(|r| r.choice) {
        Some(c) if c == REDUCE => Verdict::Reduce,
        Some(c) if c == KEEP => Verdict::Keep,
        _ if moth_core::stores::reports_lifetime_playtime(appid) => Verdict::Reduce,
        _ => Verdict::Ask,
    })
}

pub fn ask(conn: &Connection, appid: &str, key: &str, minutes: u32) -> Result<()> {
    let name = crate::repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string());
    let question = ChoiceQuestion {
        id: format!("{}:{key}", ChoiceKind::PlacedVsRecorded.key()),
        kind: ChoiceKind::PlacedVsRecorded.key().to_string(),
        title: format!("{name}: take {} off the store time you placed?", fhm(f64::from(minutes) / 60.0)),
        sub: "Moth recorded play on days where you placed this game's store hours, so the same time may be counted twice. Keeping both leaves your totals as they are.".to_string(),
        options: vec![ChoiceOption { id: REDUCE.into(), label: "Take it off the placed store time".into() }, ChoiceOption { id: KEEP.into(), label: "Keep both".into() }],
        offers: vec![RememberOffer { scope: game_scope(appid), label: format!("Every time for {name}") }, RememberOffer { scope: ANY.to_string(), label: "Every time, for every game".to_string() }],
    };
    choice_questions::raise(conn, &question, &json!({"key": key}), Utc::now())
}

pub fn settle(conn: &Connection, asked: &[String]) -> Result<()> {
    let ids: Vec<String> = asked.iter().map(|k| format!("{}:{k}", ChoiceKind::PlacedVsRecorded.key())).collect();
    choice_questions::withdraw_kind_not_in(conn, ChoiceKind::PlacedVsRecorded, &ids)
}

pub fn journal_reduced(conn: &Connection, appid: &str, minutes: u32) -> Result<()> {
    let name = crate::repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string());
    choice_questions::journal(conn, ChoiceKind::PlacedVsRecorded, &format!("Took {} off the store time placed for {name}, as you chose.", fhm(f64::from(minutes) / 60.0)), None, Utc::now())
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let key = answered.context["key"].as_str().unwrap_or_default();
    if answered.option == KEEP {
        conn.execute("INSERT OR IGNORE INTO placement_kept (key) VALUES (?1)", [key])?;
        return Ok("Kept both.".to_string());
    }
    let n = crate::placement::reduce_forced(conn, key)?;
    Ok(if n > 0 { "Took it off the placed store time.".to_string() } else { "Nothing left to take off.".to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    #[test]
    fn with_no_answer_it_asks_then_a_game_rule_beats_the_general_one() {
        let c = conn();
        assert_eq!(verdict(&c, "ps:1", "a#30").unwrap(), Verdict::Ask);
        crate::choice_rules::remember(&c, ChoiceKind::PlacedVsRecorded, ANY, KEEP).unwrap();
        assert_eq!(verdict(&c, "ps:1", "a#30").unwrap(), Verdict::Keep);
        crate::choice_rules::remember(&c, ChoiceKind::PlacedVsRecorded, &game_scope("ps:1"), REDUCE).unwrap();
        assert_eq!(verdict(&c, "ps:1", "a#30").unwrap(), Verdict::Reduce);
        assert_eq!(verdict(&c, "ps:2", "b#30").unwrap(), Verdict::Keep);
    }

    #[test]
    fn a_store_game_that_reports_lifetime_hours_is_reduced_without_asking_unless_the_person_said_keep() {
        let c = conn();
        for appid in ["1", "gog:2", "epic:3"] {
            assert_eq!(verdict(&c, appid, "a#30").unwrap(), Verdict::Reduce);
        }
        assert_eq!(verdict(&c, "local:x", "a#30").unwrap(), Verdict::Ask);
        crate::choice_rules::remember(&c, ChoiceKind::PlacedVsRecorded, &game_scope("1"), KEEP).unwrap();
        assert_eq!(verdict(&c, "1", "a#30").unwrap(), Verdict::Keep);
    }

    #[test]
    fn keeping_both_is_not_asked_again_until_the_cuts_change_and_stale_questions_go() {
        let c = conn();
        ask(&c, "ps:1", "a#30", 30).unwrap();
        ask(&c, "ps:1", "a#30", 30).unwrap();
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
        let answered = choice_questions::answer(&c, &format!("placed_vs_recorded:{}", "a#30"), KEEP, None).unwrap();
        apply(&c, &answered).unwrap();
        assert_eq!(verdict(&c, "ps:1", "a#30").unwrap(), Verdict::Keep);
        assert_eq!(verdict(&c, "ps:1", "a#45").unwrap(), Verdict::Ask);
        ask(&c, "ps:1", "a#45", 45).unwrap();
        settle(&c, &[]).unwrap();
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
    }
}
