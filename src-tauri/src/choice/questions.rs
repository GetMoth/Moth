//! The open "which side is right?" questions and the journal of what Moth decided from a saved
//! answer. Both are local to this computer. A producer raises a question with the context its
//! applier needs; the person's answer (optionally remembered) comes back through `answer`. See
//! src-tauri/README.md "Remembered choices".

use anyhow::{anyhow, Result};
use chrono::{DateTime, Duration, Utc};
use moth_core::choice_words::Decided;
use moth_core::choices::{self, ChoiceKind, ChoiceQuestion, ChoiceQuestions, DecidedRow, RememberedChoices};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

pub const JOURNAL_DAYS: i64 = 90;
const GONE: &str = "That question was already answered.";

pub fn raise(conn: &Connection, question: &ChoiceQuestion, context: &Value, now: DateTime<Utc>) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO choice_questions (id, kind, question, context, raised_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![question.id, question.kind, serde_json::to_string(question)?, context.to_string(), now.to_rfc3339()],
    )?;
    Ok(())
}

pub fn withdraw(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM choice_questions WHERE id = ?1", [id])?;
    Ok(())
}

pub fn withdraw_kind_except(conn: &Connection, kind: ChoiceKind, keep: Option<&str>) -> Result<()> {
    conn.execute("DELETE FROM choice_questions WHERE kind = ?1 AND id IS NOT ?2", params![kind.key(), keep])?;
    Ok(())
}

pub fn withdraw_kind_not_in(conn: &Connection, kind: ChoiceKind, keep: &[String]) -> Result<()> {
    let mut stmt = conn.prepare("SELECT id FROM choice_questions WHERE kind = ?1")?;
    let stale: Vec<String> = stmt.query_map([kind.key()], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().filter(|id| !keep.contains(id)).collect();
    stale.iter().try_for_each(|id| withdraw(conn, id))
}

/// A stored question worded again in `lang` from its context; `None` when the row was raised before its context
/// carried what the wording needs.
fn reworded(conn: &Connection, lang: moth_core::i18n::Lang, kind: ChoiceKind, id: &str, context: &Value) -> Option<ChoiceQuestion> {
    match kind {
        ChoiceKind::SeveralRunning => crate::choice::several::reworded(conn, lang, id),
        ChoiceKind::RestoreConflict => crate::choice::restore::reworded(lang, id, context),
        ChoiceKind::PsnAccount => Some(moth_core::choice_words::psn_account(lang, id)),
        ChoiceKind::PlacedVsRecorded => crate::choice::placed::reworded(conn, lang, id, context),
        ChoiceKind::StreamVsPsn => crate::choice::stream::reworded(conn, lang, id, context),
        ChoiceKind::GapCounts => crate::choice::gap::reworded(conn, lang, id, context),
        ChoiceKind::FolderName => crate::choice::folder::reworded(conn, lang, id, context),
        ChoiceKind::PsnCap => crate::choice::cap::reworded(conn, lang, id, context),
        ChoiceKind::CsvMatch => crate::choice::csv::reworded(conn, lang, id, context),
        ChoiceKind::LogOverlap => crate::choice::overlap::reworded(conn, lang, id, context),
        ChoiceKind::LauncherOverwrite => crate::choice::launcher::reworded(conn, lang, id, context),
        ChoiceKind::ExitBlock => crate::choice::exit::reworded(conn, lang, id, context),
        ChoiceKind::ProtonKeep => crate::choice::proton::reworded(conn, lang, id, context),
        ChoiceKind::LostPlayCopy => crate::lost_play::reworded(conn, lang, id, context),
        ChoiceKind::SyncConflict => None,
    }
}

/// The open questions, each worded again in the reader's language from the facts its context keeps. A row raised
/// before its context carried those facts is shown as it was stored (in the language of that time).
pub fn pending(conn: &Connection) -> Result<ChoiceQuestions> {
    let lang = crate::repo::language(conn);
    let mut stmt = conn.prepare("SELECT question, kind, context FROM choice_questions ORDER BY raised_at, id")?;
    let rows: Vec<(String, String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut items = Vec::new();
    for (question, kind, context) in rows {
        let Ok(stored) = serde_json::from_str::<ChoiceQuestion>(&question) else { continue };
        let fresh = ChoiceKind::from_key(&kind).zip(serde_json::from_str::<Value>(&context).ok()).and_then(|(k, c)| reworded(conn, lang, k, &stored.id, &c));
        items.push(fresh.unwrap_or(stored));
    }
    Ok(ChoiceQuestions { items })
}

pub struct Answered {
    pub kind: ChoiceKind,
    pub option: String,
    pub context: Value,
}

/// Takes the question off the list, saves the answer when the person chose to keep it (only for a reach the question offered), and hands back what the producer needs to act on it.
pub fn answer(conn: &Connection, id: &str, option: &str, remember: Option<&str>) -> Result<Answered> {
    let (question, context): (String, String) = conn.query_row("SELECT question, context FROM choice_questions WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or_else(|| anyhow!(GONE))?;
    let question: ChoiceQuestion = serde_json::from_str(&question)?;
    let kind = ChoiceKind::from_key(&question.kind).ok_or_else(|| anyhow!(GONE))?;
    if !question.options.iter().any(|o| o.id == option) {
        return Err(anyhow!(moth_core::i18n::i18n_key("That is not one of the answers.")));
    }
    if let Some(scope) = remember {
        if !question.offers.iter().any(|o| o.scope == scope) {
            return Err(anyhow!(moth_core::i18n::i18n_key("That is not a way to keep this answer.")));
        }
        crate::choice::rules::remember(conn, kind, scope, option)?;
    }
    withdraw(conn, id)?;
    Ok(Answered { kind, option: option.to_string(), context: serde_json::from_str(&context).unwrap_or(Value::Null) })
}

/// Writes down something done because of a saved answer; `undo` is what its Undo button needs, if it can be undone.
pub fn journal(conn: &Connection, kind: ChoiceKind, text: &str, undo: Option<&Value>, now: DateTime<Utc>) -> Result<()> {
    conn.execute("INSERT INTO auto_choices (kind, text, undo, decided_at) VALUES (?1, ?2, ?3, ?4)", params![kind.key(), text, undo.map(Value::to_string), now.to_rfc3339()])?;
    Ok(())
}

pub fn take_undo(conn: &Connection, id: i64) -> Result<(ChoiceKind, Value)> {
    let (kind, undo): (String, Option<String>) = conn.query_row("SELECT kind, undo FROM auto_choices WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let kind = ChoiceKind::from_key(&kind).ok_or_else(|| anyhow!(moth_core::i18n::i18n_key("That decision cannot be undone.")))?;
    let undo = undo.ok_or_else(|| anyhow!(moth_core::i18n::i18n_key("That decision cannot be undone.")))?;
    conn.execute("UPDATE auto_choices SET undo = NULL WHERE id = ?1", [id])?;
    Ok((kind, serde_json::from_str(&undo)?))
}

pub fn view(conn: &Connection, now: DateTime<Utc>) -> Result<RememberedChoices> {
    conn.execute("DELETE FROM auto_choices WHERE decided_at < ?1", [(now - Duration::days(JOURNAL_DAYS)).to_rfc3339()])?;
    let own = crate::session_events::device_id(conn)?;
    let rules = crate::choice::rules::visible(conn)?;
    let names = if rules.iter().any(|r| choices::scope_device(&r.scope).is_some_and(|d| d != own.as_str())) { crate::sync_peers::peer_names(conn)? } else { Default::default() };
    let lang = crate::repo::language(conn);
    let game = |appid: &str| crate::repo::game_name(conn, appid).ok();
    let rules = rules.iter().map(|r| choices::rule_row(lang, r, own.as_str(), |d| names.get(d).cloned(), game)).collect();
    let mut stmt = conn.prepare("SELECT id, text, decided_at, undo IS NOT NULL FROM auto_choices ORDER BY decided_at DESC, id DESC LIMIT 200")?;
    let decided = stmt
        .query_map([], |r| Ok(DecidedRow { id: r.get::<_, i64>(0)?.to_string(), text: Decided::text_of(lang, &r.get::<_, String>(1)?), when: r.get(2)?, undoable: r.get(3)? }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(RememberedChoices { rules, decided })
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::choices::{ChoiceOption, RememberOffer, ANY};

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn question() -> ChoiceQuestion {
        ChoiceQuestion {
            id: "several:7".into(),
            kind: "several_running".into(),
            title: "Two games are running".into(),
            sub: String::new(),
            options: vec![ChoiceOption { id: "a".into(), label: "A".into() }, ChoiceOption { id: "b".into(), label: "B".into() }],
            offers: vec![RememberOffer { scope: ANY.into(), label: "Always".into() }],
        }
    }

    fn now() -> DateTime<Utc> {
        "2026-10-30T10:00:00Z".parse().unwrap()
    }

    #[test]
    fn an_answer_takes_the_question_off_and_is_kept_only_for_an_offered_reach() {
        let conn = conn();
        raise(&conn, &question(), &serde_json::json!({"game": "7"}), now()).unwrap();
        raise(&conn, &question(), &Value::Null, now()).unwrap();
        assert_eq!(pending(&conn).unwrap().items.len(), 1);
        assert!(answer(&conn, "several:7", "c", None).is_err());
        assert!(answer(&conn, "several:7", "a", Some("game:9")).is_err());
        assert!(crate::choice::rules::list(&conn).unwrap().is_empty());
        let done = answer(&conn, "several:7", "a", Some(ANY)).unwrap();
        assert_eq!((done.kind, done.option.as_str(), done.context["game"].as_str()), (ChoiceKind::SeveralRunning, "a", Some("7")));
        assert_eq!(crate::choice::rules::list(&conn).unwrap().len(), 1);
        assert!(pending(&conn).unwrap().items.is_empty());
        assert!(answer(&conn, "several:7", "a", None).is_err());
    }

    #[test]
    fn the_journal_lists_newest_first_forgets_after_ninety_days_and_undoes_once() {
        let conn = conn();
        journal(&conn, ChoiceKind::SeveralRunning, "Counted the time for A", Some(&serde_json::json!({"x": 1})), now() - Duration::days(91)).unwrap();
        journal(&conn, ChoiceKind::SeveralRunning, "Counted the time for B", Some(&serde_json::json!({"x": 2})), now() - Duration::days(1)).unwrap();
        journal(&conn, ChoiceKind::PsnAccount, "Kept both sign-ins", None, now()).unwrap();
        let v = view(&conn, now()).unwrap();
        assert_eq!(v.decided.iter().map(|d| (d.text.as_str(), d.undoable)).collect::<Vec<_>>(), vec![("Kept both sign-ins", false), ("Counted the time for B", true)]);
        let id: i64 = v.decided[1].id.parse().unwrap();
        assert!(take_undo(&conn, v.decided[0].id.parse().unwrap()).is_err());
        assert_eq!(take_undo(&conn, id).unwrap().1["x"], 2);
        assert!(take_undo(&conn, id).is_err());
    }

    fn set_language(conn: &Connection, code: &str) {
        crate::repo::set_settings_value(conn, &crate::repo::current_user(conn).unwrap(), "language", code).unwrap();
    }

    #[test]
    fn a_question_and_a_journal_record_are_worded_in_the_language_chosen_when_read() {
        let conn = conn();
        let english = moth_core::choice_words::gap(moth_core::i18n::Lang::English, "gap_counts:7#e", "7", "7", 90.0, true);
        raise(&conn, &english, &serde_json::json!({"appid": "7", "start": "2026-10-30T08:00:00Z", "end": "2026-10-30T08:30:00Z", "to": "2026-10-30T10:00:00Z", "slept": true}), now()).unwrap();
        journal(&conn, ChoiceKind::PlacedVsRecorded, &Decided::PlacedReduced { name: "Hades".into(), minutes: 45.0 }.stored(), None, now()).unwrap();
        assert_eq!(pending(&conn).unwrap().items, vec![english.clone()]);
        assert_eq!(view(&conn, now()).unwrap().decided[0].text, "Took 45m off the store time placed for Hades, as you chose.");
        set_language(&conn, "de");
        let de = pending(&conn).unwrap().items.remove(0);
        assert_eq!((de.id.as_str(), de.options.len()), (english.id.as_str(), 2));
        assert!(de.title.starts_with("7") && de.title != english.title && !de.title.contains("asleep"), "{}", de.title);
        assert_ne!(de.options[0].label, english.options[0].label);
        let line = view(&conn, now()).unwrap().decided.remove(0).text;
        assert!(line.contains("Hades") && !line.contains("as you chose"), "{line}");
    }

    #[test]
    fn rows_stored_as_english_text_by_an_older_version_still_show_as_they_were() {
        let conn = conn();
        let old = ChoiceQuestion { id: "gap_counts:7#old".into(), kind: "gap_counts".into(), title: "Hades: count the 1h the computer was asleep?".into(), sub: "Old words.".into(), options: vec![], offers: vec![] };
        raise(&conn, &old, &serde_json::json!({"appid": "7", "start": "s", "end": "2026-10-30T08:30:00Z", "to": "2026-10-30T09:30:00Z"}), now()).unwrap();
        journal(&conn, ChoiceKind::GapCounts, "Counted the 1h asleep after Hades as play, as you chose.", None, now()).unwrap();
        set_language(&conn, "de");
        assert_eq!(pending(&conn).unwrap().items, vec![old]);
        assert_eq!(view(&conn, now()).unwrap().decided[0].text, "Counted the 1h asleep after Hades as play, as you chose.");
    }
}
