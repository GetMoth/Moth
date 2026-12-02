//! A PlayStation sign-in that carries no account id and shows few of the titles Moth knows. Deleting the old totals on a guess loses history, so Moth keeps the fetched list, asks, and finishes the connection with the answer.

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use moth_core::choices::{ChoiceKind, ChoiceOption, ChoiceQuestion, RememberOffer, ANY};
use moth_core::psn::Title;
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::choice_questions::{self, Answered};
use crate::unofficial_connectors::{finish_psn_connect_as, PsnList};

pub const SAME: &str = "same";
pub const OTHER: &str = "other";
pub const ASKED: &str = "Moth can't tell whether this PlayStation account is the one it already knows, so it has not added its games yet. Answer the question in Needs you to finish connecting.";

pub fn saved_answer(conn: &Connection) -> Result<Option<bool>> {
    Ok(crate::choice_rules::resolve(conn, ChoiceKind::PsnAccount, &[])?.and_then(|r| match r.choice.as_str() {
        SAME => Some(false),
        OTHER => Some(true),
        _ => None,
    }))
}

fn list_json(list: &PsnList) -> Value {
    let titles: Vec<Value> = list.titles.iter().map(|t| json!([t.title_id, t.name, t.category, t.minutes, t.last_played.map(|d| d.to_rfc3339())])).collect();
    json!({"titles": titles, "unreadable": list.unreadable, "skipped": list.skipped, "complete": list.complete})
}

fn list_from(v: &Value) -> Option<PsnList> {
    let titles = v["titles"]
        .as_array()?
        .iter()
        .map(|t| {
            Some(Title {
                title_id: t[0].as_str()?.to_string(),
                name: t[1].as_str()?.to_string(),
                category: t[2].as_str()?.to_string(),
                minutes: t[3].as_i64()?,
                last_played: t[4].as_str().and_then(|d| DateTime::parse_from_rfc3339(d).ok()).map(|d| d.with_timezone(&Utc)),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(PsnList {
        titles,
        unreadable: v["unreadable"].as_array()?.iter().filter_map(|u| u.as_str().map(str::to_string)).collect(),
        skipped: v["skipped"].as_u64()? as usize,
        complete: v["complete"].as_bool()?,
        images: vec![],
    })
}

pub fn ask(conn: &Connection, list: &PsnList, identity: Option<&str>, now: DateTime<Utc>) -> Result<()> {
    let question = ChoiceQuestion {
        id: pending_id(),
        kind: ChoiceKind::PsnAccount.key().to_string(),
        title: "Is this the same PlayStation account as before?".to_string(),
        sub: "Few of the games Moth already knows are on this sign-in. Another account starts over and removes the PlayStation games and totals kept here.".to_string(),
        options: vec![ChoiceOption { id: SAME.into(), label: "Same account, keep my history".into() }, ChoiceOption { id: OTHER.into(), label: "A different account, start over".into() }],
        offers: vec![RememberOffer { scope: ANY.to_string(), label: "Every time Moth cannot tell".to_string() }],
    };
    choice_questions::withdraw(conn, &question.id)?;
    choice_questions::raise(conn, &question, &json!({"list": list_json(list), "identity": identity, "readAt": now.to_rfc3339()}), now)
}

fn pending_id() -> String {
    format!("{}:pending", ChoiceKind::PsnAccount.key())
}

pub fn withdraw(conn: &Connection) -> Result<()> {
    choice_questions::withdraw(conn, &pending_id())
}

pub fn is_pending(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM choice_questions WHERE id = ?1)", [pending_id()], |r| r.get(0))?)
}

pub fn journal_rule(conn: &Connection, other: bool) -> Result<()> {
    let text = if other { "Started over as a different PlayStation account, as you chose." } else { "Kept your PlayStation history for the new sign-in, as you chose." };
    choice_questions::journal(conn, ChoiceKind::PsnAccount, text, None, Utc::now())
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let list = list_from(&answered.context["list"]).ok_or_else(|| anyhow!("The PlayStation list was lost; connect again."))?;
    let identity = answered.context["identity"].as_str().map(str::to_string);
    let other = answered.option == OTHER;
    let read_at = answered.context["readAt"].as_str().and_then(|d| DateTime::parse_from_rfc3339(d).ok()).map_or_else(Utc::now, |d| d.with_timezone(&Utc));
    finish_psn_connect_as(conn, &list, identity, other, read_at).map_err(|e| anyhow!(e))?;
    Ok(if other { "Connected as a different account.".to_string() } else { "Connected; your history is kept.".to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> PsnList {
        let t = |id: &str, m| Title { title_id: id.into(), name: id.into(), category: "ps5_native_game".into(), minutes: m, last_played: Some("2026-10-29T10:00:00Z".parse().unwrap()) };
        PsnList { titles: vec![t("PPSA1", 60), t("PPSA2", 5)], unreadable: vec!["ps:x".into()], skipped: 1, complete: true, images: vec![] }
    }

    #[test]
    fn the_fetched_list_survives_the_question() {
        let back = list_from(&list_json(&list())).unwrap();
        assert_eq!((back.titles, back.unreadable, back.skipped, back.complete), (list().titles, list().unreadable, 1, true));
    }

    #[test]
    fn asking_twice_keeps_one_question_with_the_latest_list_and_a_saved_answer_is_read() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let now: DateTime<Utc> = "2026-10-30T10:00:00Z".parse().unwrap();
        ask(&conn, &list(), None, now).unwrap();
        ask(&conn, &list(), Some("a"), now).unwrap();
        assert_eq!(choice_questions::pending(&conn).unwrap().items.len(), 1);
        assert_eq!(saved_answer(&conn).unwrap(), None);
        crate::choice_rules::remember(&conn, ChoiceKind::PsnAccount, ANY, OTHER).unwrap();
        assert_eq!(saved_answer(&conn).unwrap(), Some(true));
    }

    #[test]
    fn the_question_is_pending_until_it_is_withdrawn() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        assert!(!is_pending(&conn).unwrap());
        ask(&conn, &list(), None, Utc::now()).unwrap();
        assert!(is_pending(&conn).unwrap());
        withdraw(&conn).unwrap();
        assert!(!is_pending(&conn).unwrap());
    }

    #[test]
    fn a_late_answer_applies_the_list_at_the_time_it_was_read() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let read: DateTime<Utc> = "2026-10-30T10:00:00Z".parse().unwrap();
        ask(&conn, &list(), None, read).unwrap();
        let context: Value = serde_json::from_str(&conn.query_row("SELECT context FROM choice_questions", [], |r| r.get::<_, String>(0)).unwrap()).unwrap();
        apply(&conn, &Answered { kind: ChoiceKind::PsnAccount, option: SAME.into(), context }).unwrap();
        let row = crate::unofficial_connectors::load_row(&conn, moth_core::unofficial::Connector::PlayStation).unwrap();
        assert_eq!(row.last_sync.as_deref().and_then(|d| DateTime::parse_from_rfc3339(d).ok()).map(|d| d.with_timezone(&Utc)), Some(read));
    }

    #[test]
    fn a_connect_made_meanwhile_withdraws_the_question_so_an_old_answer_cannot_wipe_history() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        ask(&conn, &list(), None, Utc::now()).unwrap();
        finish_psn_connect_as(&conn, &list(), None, false, Utc::now()).unwrap();
        assert!(choice_questions::pending(&conn).unwrap().items.is_empty());
    }
}
