//! A game folder whose name fits more than one game, such as the same title owned on two stores. Linking it to every copy credits play to games the person may not have installed, so Moth links it to none until asked, and asks once per folder or for every such folder.

use std::collections::HashMap;

use anyhow::Result;
use chrono::Utc;
use moth_core::choice_words;
use moth_core::choices::{process_scope, ChoiceKind, ChoiceQuestion};
use moth_core::i18n::{tr, Lang};
use moth_core::installed::matcher::{ambiguity_key, Ambiguous};
use rusqlite::{Connection, OptionalExtension};
use serde_json::json;

use crate::choice::questions::{self as choice_questions, Answered};

pub const ALL: &str = "all";

fn one_off(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT choice FROM folder_settled WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

fn chosen(conn: &Connection, a: &Ambiguous) -> Result<Option<Vec<String>>> {
    let key = ambiguity_key(&a.found);
    let choice = match one_off(conn, &key)? {
        Some(c) => Some(c),
        None => crate::choice::rules::resolve(conn, ChoiceKind::FolderName, &[process_scope(&key)])?.map(|r| r.choice),
    };
    Ok(choice.and_then(|c| if c == ALL { Some(a.candidates.clone()) } else { a.candidates.contains(&c).then(|| vec![c]) }))
}

/// The saved answers for the folders that fit several games, by folder key.
pub fn settled(conn: &Connection, ambiguous: &[Ambiguous]) -> Result<HashMap<String, Vec<String>>> {
    let mut out = HashMap::new();
    for a in ambiguous {
        if let Some(games) = chosen(conn, a)? {
            out.insert(ambiguity_key(&a.found), games);
        }
    }
    Ok(out)
}

/// Raises a question for each folder still unsettled and withdraws the ones that no longer apply.
pub fn ask(conn: &Connection, unsettled: &[Ambiguous]) -> Result<()> {
    let mut ids = Vec::new();
    for a in unsettled {
        let key = ambiguity_key(&a.found);
        let id = format!("{}:{key}", ChoiceKind::FolderName.key());
        let context = json!({"key": key, "name": a.found.name, "candidates": a.candidates});
        let question = reworded(conn, crate::repo::language(conn), &id, &context).ok_or_else(|| anyhow::anyhow!("the question context could not be read"))?;
        choice_questions::raise(conn, &question, &context, Utc::now())?;
        ids.push(id);
    }
    choice_questions::withdraw_kind_not_in(conn, ChoiceKind::FolderName, &ids)
}

/// The stored question worded again in `lang`; `None` for a row raised before the context carried the name and the games.
pub fn reworded(conn: &Connection, lang: Lang, id: &str, context: &serde_json::Value) -> Option<ChoiceQuestion> {
    let candidates: Vec<(String, String)> = context["candidates"].as_array()?.iter().filter_map(|c| c.as_str()).map(|c| (c.to_string(), crate::repo::game_name(conn, c).unwrap_or_else(|_| c.to_string()))).collect();
    Some(choice_words::folder(lang, id, &process_scope(context["key"].as_str()?), context["name"].as_str()?, &candidates, ALL))
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let key = answered.context["key"].as_str().unwrap_or_default();
    conn.execute("INSERT OR REPLACE INTO folder_settled (key, choice) VALUES (?1, ?2)", [key, answered.option.as_str()])?;
    Ok(tr(crate::repo::language(conn), "Saved. The next scan links the folder."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::choices::ANY;
    use moth_core::installed::{Found, Source};

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn folder() -> Ambiguous {
        Ambiguous { found: Found::named(Source::Folder, "Celeste", Some("/g/celeste".into())), candidates: vec!["1".into(), "gog:2".into()] }
    }

    #[test]
    fn an_unanswered_folder_asks_once_and_an_answer_settles_it_for_that_folder_only() {
        let c = conn();
        assert!(settled(&c, &[folder()]).unwrap().is_empty());
        ask(&c, &[folder()]).unwrap();
        ask(&c, &[folder()]).unwrap();
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
        let q = choice_questions::pending(&c).unwrap().items.remove(0);
        let answered = choice_questions::answer(&c, &q.id, "gog:2", None).unwrap();
        apply(&c, &answered).unwrap();
        assert_eq!(settled(&c, &[folder()]).unwrap()["/g/celeste"], vec!["gog:2".to_string()]);
        let other = Ambiguous { found: Found::named(Source::Folder, "Celeste", Some("/h/celeste".into())), ..folder() };
        assert!(settled(&c, &[other]).unwrap().is_empty());
        ask(&c, &[]).unwrap();
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
    }

    #[test]
    fn a_saved_rule_settles_without_a_question_and_a_folder_answer_beats_a_general_rule() {
        let c = conn();
        crate::choice::rules::remember(&c, ChoiceKind::FolderName, ANY, ALL).unwrap();
        assert_eq!(settled(&c, &[folder()]).unwrap()["/g/celeste"], vec!["1".to_string(), "gog:2".to_string()]);
        c.execute("INSERT INTO folder_settled (key, choice) VALUES ('/g/celeste', '1')", []).unwrap();
        assert_eq!(settled(&c, &[folder()]).unwrap()["/g/celeste"], vec!["1".to_string()]);
    }
}
