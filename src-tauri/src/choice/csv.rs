//! A spreadsheet row whose name fits more than one game you own, such as the same title on two stores. Putting its hours on one copy is a guess, so the row is held back and Moth asks once per name or for every such name. The answer is used the next time the file is imported.

use std::collections::HashMap;

use anyhow::Result;
use chrono::Utc;
use moth_core::choice_words;
use moth_core::choices::{process_scope, ChoiceKind, ChoiceQuestion};
use moth_core::i18n::{tr, Lang};
use moth_core::data_io::{HeldRow, SKIP_ROW};
use rusqlite::{Connection, OptionalExtension};
use serde_json::json;

use crate::choice::questions::{self as choice_questions, Answered};

fn scope(key: &str) -> String {
    process_scope(&format!("csv:{key}"))
}

fn chosen(conn: &Connection, held: &HeldRow) -> Result<Option<String>> {
    let one_off: Option<String> = conn.query_row("SELECT choice FROM csv_settled WHERE key = ?1", [&held.key], |r| r.get(0)).optional()?;
    Ok(match one_off {
        Some(c) => Some(c),
        None => crate::choice::rules::resolve(conn, ChoiceKind::CsvMatch, &[scope(&held.key)])?.map(|r| r.choice),
    })
}

/// The saved answers for the held names, by name key.
pub fn settled(conn: &Connection, held: &[HeldRow]) -> Result<HashMap<String, String>> {
    let mut out = HashMap::new();
    for h in held {
        if let Some(c) = chosen(conn, h)?.filter(|c| c == SKIP_ROW || h.candidates.contains(c)) {
            out.insert(h.key.clone(), c);
        }
    }
    Ok(out)
}

/// Raises a question for each name still unsettled and withdraws the ones that no longer apply.
pub fn ask(conn: &Connection, unsettled: &[HeldRow]) -> Result<()> {
    let mut ids = Vec::new();
    for h in unsettled {
        let id = format!("{}:{}", ChoiceKind::CsvMatch.key(), h.key);
        let context = json!({"key": h.key, "name": h.row.name, "candidates": h.candidates});
        let question = reworded(conn, crate::repo::language(conn), &id, &context).ok_or_else(|| anyhow::anyhow!("the question context could not be read"))?;
        choice_questions::raise(conn, &question, &context, Utc::now())?;
        ids.push(id);
    }
    choice_questions::withdraw_kind_not_in(conn, ChoiceKind::CsvMatch, &ids)
}

/// The stored question worded again in `lang`; `None` for a row raised before the context carried the name and the games.
pub fn reworded(conn: &Connection, lang: Lang, id: &str, context: &serde_json::Value) -> Option<ChoiceQuestion> {
    let candidates: Vec<(String, String)> = context["candidates"]
        .as_array()?
        .iter()
        .filter_map(|c| c.as_str())
        .map(|c| (c.to_string(), crate::repo::game_name(conn, c).map(|n| format!("{n} ({c})")).unwrap_or_else(|_| c.to_string())))
        .collect();
    Some(choice_words::csv_match(lang, id, &scope(context["key"].as_str()?), context["name"].as_str()?, &candidates, SKIP_ROW))
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let key = answered.context["key"].as_str().unwrap_or_default();
    conn.execute("INSERT OR REPLACE INTO csv_settled (key, choice) VALUES (?1, ?2)", [key, answered.option.as_str()])?;
    Ok(tr(crate::repo::language(conn), "Saved. Import the file again to add it."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::choices::ANY;
    use moth_core::data_io::{PlannedRow, Target};

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn held() -> HeldRow {
        HeldRow { key: "hades".into(), line: 2, row: PlannedRow { name: "Hades".into(), hours: Some(5.0), status: None, target: Target::New }, candidates: vec!["5".into(), "gog:1".into()] }
    }

    #[test]
    fn a_name_is_asked_once_then_settled_by_the_answer_and_a_rule_covers_the_rest() {
        let c = conn();
        assert!(settled(&c, &[held()]).unwrap().is_empty());
        ask(&c, &[held()]).unwrap();
        ask(&c, &[held()]).unwrap();
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
        let answered = choice_questions::answer(&c, "csv_match:hades", "gog:1", None).unwrap();
        apply(&c, &answered).unwrap();
        assert_eq!(settled(&c, &[held()]).unwrap()["hades"], "gog:1");
        ask(&c, &[]).unwrap();
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
        crate::choice::rules::remember(&c, ChoiceKind::CsvMatch, ANY, SKIP_ROW).unwrap();
        let other = HeldRow { key: "celeste".into(), ..held() };
        assert_eq!(settled(&c, &[other]).unwrap()["celeste"], SKIP_ROW);
    }

    #[test]
    fn an_answer_for_a_game_no_longer_a_candidate_is_ignored() {
        let c = conn();
        c.execute("INSERT INTO csv_settled (key, choice) VALUES ('hades', '99')", []).unwrap();
        assert!(settled(&c, &[held()]).unwrap().is_empty());
    }
}
