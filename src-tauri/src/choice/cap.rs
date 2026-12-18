//! PlayStation time that the cap on a gain (or on a title seen for the first time) leaves out. The log's figure stays as the cap makes it, so every device agrees; Moth asks whether to add the rest as play, once per game or for every game, and otherwise adds nothing.

use anyhow::Result;
use chrono::{Duration, Utc};
use moth_core::choices::{game_scope, psn_cap_question, ChoiceKind, ChoiceQuestion};
use moth_core::events::console::PsnState;
use moth_core::psn::Cut;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;
use std::collections::HashSet;

use crate::choice::questions::{self as choice_questions, Answered};
use crate::repo;
use crate::session_events::basis_pairs;

pub const COUNT: &str = moth_core::choices::PSN_CAP_COUNT;
pub const SKIP: &str = moth_core::choices::PSN_CAP_SKIP;

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Count,
    Skip,
    Ask,
}

pub fn basis(account: &str, appid: &str, at: i64) -> String {
    format!("psn-extra:{account}:{appid}:{at}")
}

pub fn verdict(conn: &Connection, appid: &str, basis: &str) -> Result<Verdict> {
    let answered: Option<String> = conn.query_row("SELECT choice FROM psn_cap_answers WHERE basis = ?1", [basis], |r| r.get(0)).optional()?;
    let choice = match answered {
        Some(c) => Some(c),
        None => crate::choice::rules::resolve(conn, ChoiceKind::PsnCap, &[game_scope(appid)])?.map(|r| r.choice),
    };
    Ok(match choice.as_deref() {
        Some(COUNT) => Verdict::Count,
        Some(SKIP) => Verdict::Skip,
        _ => Verdict::Ask,
    })
}

fn name(conn: &Connection, appid: &str) -> String {
    repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string())
}

fn recorded(conn: &Connection, basis: &str) -> Result<bool> {
    Ok(basis_pairs(conn)?.iter().any(|(b, _)| b == basis))
}

fn add(conn: &Connection, cut: &Cut, basis: &str) -> Result<()> {
    let end = cut.end;
    let start = end - Duration::try_minutes(cut.extra).unwrap_or_else(Duration::zero);
    repo::append_session_based(
        conn,
        &repo::NewSession { appid: &cut.appid, start: &start.to_rfc3339(), end: &end.to_rfc3339(), minutes: cut.extra as f64, source: Some("playstation"), edited: false, kind: repo::KIND_AUTO, device: Some(cut.device) },
        Some(basis),
    )?;
    Ok(())
}

/// Raises the question. The context keeps what `reworded` needs to word it again in the reader's language.
fn ask(conn: &Connection, cut: &Cut, basis: &str) -> Result<()> {
    let id = format!("{}:{basis}", ChoiceKind::PsnCap.key());
    let question = psn_cap_question(repo::language(conn), &id, &cut.appid, &name(conn, &cut.appid), cut.extra, cut.first_seen);
    choice_questions::raise(conn, &question, &json!({"basis": basis, "appid": cut.appid, "extra_minutes": cut.extra, "first_seen": cut.first_seen}), Utc::now())
}

/// The stored question worded again in `lang`; `None` for a row raised before the context carried the minutes.
pub fn reworded(conn: &Connection, lang: moth_core::i18n::Lang, id: &str, context: &serde_json::Value) -> Option<ChoiceQuestion> {
    let appid = context["appid"].as_str()?;
    let extra = context["extra_minutes"].as_i64()?;
    let first_seen = context["first_seen"].as_bool()?;
    Some(psn_cap_question(lang, id, appid, &name(conn, appid), extra, first_seen))
}

/// Settles each cut the fold found: counted when the person (or a rule) said so, left out when they
/// said that, asked about otherwise. A cut counted once is never added again, even if its session was
/// removed. Questions about cuts that no longer exist are withdrawn.
pub fn settle(conn: &Connection, state: &PsnState, account: &str) -> Result<usize> {
    let mut counted = 0;
    let mut asked = HashSet::new();
    for (at, cut) in &state.cuts {
        let basis = basis(account, &cut.appid, *at);
        if recorded(conn, &basis)? {
            continue;
        }
        match verdict(conn, &cut.appid, &basis)? {
            Verdict::Count => {
                add(conn, cut, &basis)?;
                choice_questions::journal(conn, ChoiceKind::PsnCap, &moth_core::choice_words::Decided::PsnCapAdded { name: name(conn, &cut.appid), minutes: cut.extra as f64 }.stored(), None, Utc::now())?;
                counted += 1;
            }
            Verdict::Skip => {}
            Verdict::Ask => {
                ask(conn, cut, &basis)?;
                asked.insert(format!("{}:{basis}", ChoiceKind::PsnCap.key()));
            }
        }
    }
    let ids: Vec<String> = asked.into_iter().collect();
    choice_questions::withdraw_kind_not_in(conn, ChoiceKind::PsnCap, &ids)?;
    Ok(counted)
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let basis = answered.context["basis"].as_str().unwrap_or_default();
    conn.execute("INSERT OR REPLACE INTO psn_cap_answers (basis, choice) VALUES (?1, ?2)", params![basis, answered.option])?;
    let lang = repo::language(conn);
    Ok(if answered.option == COUNT { moth_core::i18n::tr(lang, "It will be added.") } else { moth_core::i18n::tr(lang, "Left out.") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn cut() -> Cut {
        Cut { appid: "ps:CUSA1".into(), extra: 90, end: Utc.with_ymd_and_hms(2026, 10, 1, 12, 0, 0).unwrap(), device: "PS5", first_seen: false }
    }

    fn state() -> PsnState {
        PsnState { cuts: vec![(100, cut())], ..PsnState::default() }
    }

    fn sessions(c: &Connection) -> i64 {
        c.query_row("SELECT count(*) FROM sessions WHERE appid = 'ps:CUSA1'", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn with_no_rule_it_asks_and_adds_nothing_then_counts_once_when_told() {
        let c = conn();
        assert_eq!(settle(&c, &state(), "a").unwrap(), 0);
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
        assert_eq!(sessions(&c), 0);
        let answered = choice_questions::answer(&c, "psn_cap:psn-extra:a:ps:CUSA1:100", COUNT, None).unwrap();
        apply(&c, &answered).unwrap();
        assert_eq!(settle(&c, &state(), "a").unwrap(), 1);
        assert_eq!(settle(&c, &state(), "a").unwrap(), 0);
        assert_eq!(sessions(&c), 1);
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
    }

    #[test]
    fn leaving_it_out_adds_nothing_and_a_rule_decides_the_rest() {
        let c = conn();
        settle(&c, &state(), "a").unwrap();
        let answered = choice_questions::answer(&c, "psn_cap:psn-extra:a:ps:CUSA1:100", SKIP, None).unwrap();
        apply(&c, &answered).unwrap();
        settle(&c, &state(), "a").unwrap();
        assert_eq!(sessions(&c), 0);
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
        crate::choice::rules::remember(&c, ChoiceKind::PsnCap, moth_core::choices::ANY, COUNT).unwrap();
        let other = PsnState { cuts: vec![(200, cut())], ..PsnState::default() };
        assert_eq!(settle(&c, &other, "a").unwrap(), 1);
        assert_eq!(sessions(&c), 1);
    }

    #[test]
    fn the_question_is_worded_in_the_language_chosen_when_it_is_read() {
        let c = conn();
        settle(&c, &state(), "a").unwrap();
        let english = choice_questions::pending(&c).unwrap().items.remove(0);
        assert_eq!(english.title, "ps:CUSA1: add 1h 30m more of PlayStation play?");
        assert!(english.sub.starts_with("PlayStation reports more new play than has passed since the last refresh"), "{}", english.sub);
        repo::set_settings_value(&c, &repo::current_user(&c).unwrap(), "language", "ja").unwrap();
        let ja = choice_questions::pending(&c).unwrap().items.remove(0);
        assert_eq!(ja.id, english.id);
        assert!(ja.title.contains("PlayStation") && !ja.title.contains("more of") && !ja.sub.contains("refresh"), "{} / {}", ja.title, ja.sub);
        assert_eq!(ja.options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), [COUNT, SKIP]);
        assert_ne!(ja.options[0].label, "Add it");
    }

    #[test]
    fn a_question_raised_by_an_older_version_is_shown_as_it_was_stored() {
        let c = conn();
        let old = ChoiceQuestion { id: "psn_cap:old".into(), kind: "psn_cap".into(), title: "Old title".into(), sub: "Old words.".into(), options: vec![], offers: vec![] };
        choice_questions::raise(&c, &old, &json!({"basis": "old", "appid": "ps:CUSA1"}), Utc::now()).unwrap();
        repo::set_settings_value(&c, &repo::current_user(&c).unwrap(), "language", "de").unwrap();
        assert_eq!(choice_questions::pending(&c).unwrap().items, vec![old]);
    }

    #[test]
    fn a_question_about_a_cut_that_is_gone_is_withdrawn() {
        let c = conn();
        settle(&c, &state(), "a").unwrap();
        settle(&c, &PsnState::default(), "a").unwrap();
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
    }
}
