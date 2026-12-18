//! Several tracked games running with nothing in focus and no busiest one: Moth asks which is being played instead of picking the first by name, and a saved answer picks for it.

use anyhow::Result;
use chrono::{DateTime, Utc};
use moth_core::choice_words::Decided;
use moth_core::choices::{pair_scope, ChoiceKind, ChoiceOption, ChoiceQuestion, RememberOffer, ANY};
use moth_core::i18n::{tr, tr_with, Lang};
use rusqlite::Connection;
use serde_json::json;

use crate::choice::questions::{self as choice_questions, Answered};
use crate::repo::game_name;

const PREFIX: &str = "several_running:";

fn pairs(running: &[String]) -> Vec<String> {
    let mut scopes = Vec::new();
    for (i, a) in running.iter().enumerate() {
        for b in &running[i + 1..] {
            scopes.push(pair_scope(a, b));
        }
    }
    scopes.sort();
    scopes
}

/// The game a saved answer names, if it is one of those running.
pub fn preferred(conn: &Connection, running: &[String]) -> Option<String> {
    if running.len() < 2 {
        return None;
    }
    let rule = crate::choice::rules::resolve(conn, ChoiceKind::SeveralRunning, &pairs(running)).ok()??;
    running.contains(&rule.choice).then_some(rule.choice)
}

pub fn journal_pick(conn: &Connection, appid: &str, now: DateTime<Utc>) {
    let name = game_name(conn, appid).unwrap_or_else(|_| appid.to_string());
    if let Err(e) = choice_questions::journal(conn, ChoiceKind::SeveralRunning, &Decided::SeveralPicked { name }.stored(), None, now) {
        log::warn!("choices: could not write the journal reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

/// Asks about the games in `undecided` (and takes back a question that no longer applies); a failure is logged, never fatal to the poll.
pub fn settle(conn: &Connection, undecided: &[String], now: DateTime<Utc>) {
    if let Err(e) = settle_now(conn, undecided, now) {
        log::warn!("choices: could not update the open question reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

fn settle_now(conn: &Connection, undecided: &[String], now: DateTime<Utc>) -> Result<()> {
    let keep = (!undecided.is_empty()).then(|| format!("{PREFIX}{}", undecided.join("|")));
    choice_questions::withdraw_kind_except(conn, ChoiceKind::SeveralRunning, keep.as_deref())?;
    if let Some(id) = keep {
        choice_questions::raise(conn, &question(conn, crate::repo::language(conn), id, undecided)?, &json!({}), now)?;
    }
    Ok(())
}

/// The stored question worded again in `lang`: the games are in its id.
pub fn reworded(conn: &Connection, lang: Lang, id: &str) -> Option<ChoiceQuestion> {
    let undecided: Vec<String> = id.strip_prefix(PREFIX)?.split('|').map(str::to_string).collect();
    question(conn, lang, id.to_string(), &undecided).ok()
}

fn question(conn: &Connection, lang: Lang, id: String, undecided: &[String]) -> Result<ChoiceQuestion> {
    let names = undecided.iter().map(|a| Ok((a.clone(), game_name(conn, a)?))).collect::<Result<Vec<_>>>()?;
    let list = names.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ");
    let mut offers = Vec::new();
    if let [a, b] = undecided {
        let (na, nb) = (&names[0].1, &names[1].1);
        offers.push(RememberOffer { scope: pair_scope(a, b), label: tr_with(lang, "Whenever {} and {} are open together", &[na, nb]) });
    }
    offers.push(RememberOffer { scope: ANY.to_string(), label: tr(lang, "Whenever several games are open, if this one is") });
    Ok(ChoiceQuestion {
        id,
        kind: ChoiceKind::SeveralRunning.key().to_string(),
        title: tr_with(lang, "Several games are open: {}. Which are you playing?", &[&list]),
        sub: tr(lang, "Moth can't tell which game is open. Nothing is counted until you answer."),
        options: names.into_iter().map(|(id, label)| ChoiceOption { id, label }).collect(),
        offers,
    })
}

/// The answer starts counting the chosen game from now, when nothing else is recording.
pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let name = game_name(conn, &answered.option)?;
    let lang = crate::repo::language(conn);
    let state = crate::live::apply(conn, std::path::Path::new(""), None, crate::live::Action::StartChosen(answered.option.clone()))?;
    match state.live.as_ref().map(|l| l.followed().to_string()) {
        Some(followed) if followed != answered.option => Ok(tr_with(lang, "{} is being counted now, so nothing changed.", &[&game_name(conn, &followed)?])),
        _ => Ok(tr_with(lang, "Counting {}.", &[&name])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn now() -> DateTime<Utc> {
        "2026-10-30T10:00:00Z".parse().unwrap()
    }

    fn running(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_question_is_raised_once_taken_back_when_it_changes_and_a_pair_answer_can_be_kept() {
        let conn = conn();
        let both = running(&["local:a", "local:b"]);
        settle(&conn, &both, now());
        settle(&conn, &both, now());
        let pending = choice_questions::pending(&conn).unwrap().items;
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].offers.iter().map(|o| o.scope.as_str()).collect::<Vec<_>>(), vec!["pair:local:a|local:b", "*"]);
        settle(&conn, &running(&["local:a", "local:b", "local:c"]), now());
        let pending = choice_questions::pending(&conn).unwrap().items;
        assert_eq!((pending.len(), pending[0].offers.len()), (1, 1));
        settle(&conn, &[], now());
        assert!(choice_questions::pending(&conn).unwrap().items.is_empty());
    }

    #[test]
    fn a_kept_answer_picks_only_a_game_that_is_running_and_the_pair_beats_the_general_rule() {
        let conn = conn();
        let both = running(&["local:a", "local:b"]);
        assert_eq!(preferred(&conn, &both), None);
        crate::choice::rules::remember(&conn, ChoiceKind::SeveralRunning, ANY, "local:b").unwrap();
        assert_eq!(preferred(&conn, &both).as_deref(), Some("local:b"));
        assert_eq!(preferred(&conn, &running(&["local:a", "local:c"])), None);
        crate::choice::rules::remember(&conn, ChoiceKind::SeveralRunning, &pair_scope("local:a", "local:b"), "local:a").unwrap();
        assert_eq!(preferred(&conn, &both).as_deref(), Some("local:a"));
        assert_eq!(preferred(&conn, &both[..1]), None);
    }

    #[test]
    fn answering_starts_the_chosen_game_only_when_nothing_else_is_recording() {
        let conn = conn();
        let answered = |o: &str| Answered { kind: ChoiceKind::SeveralRunning, option: o.to_string(), context: json!({}) };
        apply(&conn, &answered("local:a")).unwrap();
        assert_eq!(crate::live::read_state(&conn).unwrap().live.unwrap().appid, "local:a");
        let said = apply(&conn, &answered("local:b")).unwrap();
        assert!(said.contains("nothing changed"), "{said}");
        assert_eq!(crate::live::read_state(&conn).unwrap().live.unwrap().appid, "local:a");
    }
}
