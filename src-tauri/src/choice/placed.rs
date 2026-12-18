//! Store hours the person placed on a day that Moth later recorded play on. Taking the hours off the placed time loses nothing the person typed, but which of the two is right is theirs to say, so Moth asks once per game or for every game and otherwise leaves both.

use anyhow::Result;
use chrono::Utc;
use moth_core::choice_words::{self, Decided};
use moth_core::choices::{game_scope, ChoiceKind, ChoiceQuestion};
use moth_core::i18n::{tr, Lang};
use rusqlite::Connection;
use serde_json::json;

use crate::choice::questions::{self as choice_questions, Answered};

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
    Ok(match crate::choice::rules::resolve(conn, ChoiceKind::PlacedVsRecorded, &[game_scope(appid)])?.map(|r| r.choice) {
        Some(c) if c == REDUCE => Verdict::Reduce,
        Some(c) if c == KEEP => Verdict::Keep,
        _ if moth_core::stores::reports_lifetime_playtime(appid) => Verdict::Reduce,
        _ => Verdict::Ask,
    })
}

pub fn ask(conn: &Connection, appid: &str, key: &str, minutes: u32) -> Result<()> {
    let id = format!("{}:{key}", ChoiceKind::PlacedVsRecorded.key());
    let question = choice_words::placed(crate::repo::language(conn), &id, appid, &name(conn, appid), f64::from(minutes));
    choice_questions::raise(conn, &question, &json!({"key": key, "appid": appid, "minutes": minutes}), Utc::now())
}

fn name(conn: &Connection, appid: &str) -> String {
    crate::repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string())
}

/// The stored question worded again in `lang`; `None` for a row raised before the context carried the game and minutes.
pub fn reworded(conn: &Connection, lang: Lang, id: &str, context: &serde_json::Value) -> Option<ChoiceQuestion> {
    let appid = context["appid"].as_str()?;
    Some(choice_words::placed(lang, id, appid, &name(conn, appid), context["minutes"].as_f64()?))
}

pub fn settle(conn: &Connection, asked: &[String]) -> Result<()> {
    let ids: Vec<String> = asked.iter().map(|k| format!("{}:{k}", ChoiceKind::PlacedVsRecorded.key())).collect();
    choice_questions::withdraw_kind_not_in(conn, ChoiceKind::PlacedVsRecorded, &ids)
}

pub fn journal_reduced(conn: &Connection, appid: &str, minutes: u32) -> Result<()> {
    let record = Decided::PlacedReduced { name: name(conn, appid), minutes: f64::from(minutes) };
    choice_questions::journal(conn, ChoiceKind::PlacedVsRecorded, &record.stored(), None, Utc::now())
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let lang = crate::repo::language(conn);
    let key = answered.context["key"].as_str().unwrap_or_default();
    if answered.option == KEEP {
        conn.execute("INSERT OR IGNORE INTO placement_kept (key) VALUES (?1)", [key])?;
        return Ok(tr(lang, "Kept both."));
    }
    let n = crate::placement::reduce_forced(conn, key)?;
    Ok(if n > 0 { tr(lang, "Took it off the placed store time.") } else { tr(lang, "Nothing left to take off.") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::choices::ANY;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    #[test]
    fn with_no_answer_it_asks_then_a_game_rule_beats_the_general_one() {
        let c = conn();
        assert_eq!(verdict(&c, "ps:1", "a#30").unwrap(), Verdict::Ask);
        crate::choice::rules::remember(&c, ChoiceKind::PlacedVsRecorded, ANY, KEEP).unwrap();
        assert_eq!(verdict(&c, "ps:1", "a#30").unwrap(), Verdict::Keep);
        crate::choice::rules::remember(&c, ChoiceKind::PlacedVsRecorded, &game_scope("ps:1"), REDUCE).unwrap();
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
        crate::choice::rules::remember(&c, ChoiceKind::PlacedVsRecorded, &game_scope("1"), KEEP).unwrap();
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
