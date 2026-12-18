//! A restored backup holds a session that is already here with another length. Moth keeps its own and asks which one is right; a saved answer settles it the same way the next time.

use anyhow::Result;
use chrono::{DateTime, Utc};
use moth_core::choice_words::{self, Decided};
use moth_core::choices::ChoiceKind;
use moth_core::i18n::{tr, tr_plural_with};
use moth_core::data_io::{differing_duplicates, BackupSession};
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::choice::questions::{self as choice_questions, Answered};
use crate::repo::{self, SessionRow};

pub const KEEP: &str = "keep";
pub const BACKUP: &str = "backup";

fn row_json(r: &SessionRow) -> Value {
    json!({"id": r.id, "appid": r.appid, "start": r.start, "end": r.end, "minutes": r.minutes, "source": r.source, "flagged": r.flagged, "note": r.note, "edited": r.edited, "kind": r.kind, "device": r.device, "recovered": r.recovered, "clock_off": r.clock_off})
}

fn row_from(v: &Value) -> Option<SessionRow> {
    let text = |k: &str| v[k].as_str().map(str::to_string);
    Some(SessionRow {
        id: v["id"].as_i64()?,
        appid: text("appid")?,
        start: text("start")?,
        end: text("end"),
        minutes: v["minutes"].as_f64(),
        source: text("source"),
        flagged: v["flagged"].as_bool()?,
        note: text("note"),
        edited: v["edited"].as_bool()?,
        kind: text("kind")?,
        device: text("device"),
        recovered: v["recovered"].as_bool().unwrap_or(false),
        clock_off: serde_json::from_value(v["clock_off"].clone()).ok().flatten(),
    })
}

/// Compares the backup with the sessions here; with a saved answer it settles them, otherwise it raises a question. Returns the line for the restore summary, if there was anything to say.
pub fn settle(conn: &Connection, here: &[SessionRow], incoming: &[BackupSession], now: DateTime<Utc>) -> Result<Option<String>> {
    let table: Vec<(i64, String, String, Option<f64>)> = here.iter().map(|r| (r.id, r.start.clone(), r.appid.clone(), r.minutes)).collect();
    let diffs = differing_duplicates(&table, incoming);
    if diffs.is_empty() {
        return Ok(None);
    }
    let changes: Vec<Value> = diffs
        .iter()
        .map(|&(i, id)| {
            let row = here.iter().find(|r| r.id == id);
            json!({"id": id, "end": incoming[i].end, "minutes": incoming[i].minutes, "here_end": row.and_then(|r| r.end.clone()), "here_minutes": row.and_then(|r| r.minutes), "here_start": row.map(|r| r.start.clone())})
        })
        .collect();
    let (n, lang) = (changes.len(), crate::repo::language(conn));
    match crate::choice::rules::resolve(conn, ChoiceKind::RestoreConflict, &[])?.map(|r| r.choice) {
        Some(c) if c == BACKUP => {
            let used = use_backup(conn, &changes, now)?;
            Ok(Some(tr_plural_with(lang, used as i64, "Used the backup's length for 1 session, as you asked.", "Used the backup's lengths for {} sessions, as you asked.", &[])))
        }
        Some(c) if c == KEEP => {
            choice_questions::journal(conn, ChoiceKind::RestoreConflict, &Decided::RestoreKept { sessions: n }.stored(), None, now)?;
            Ok(Some(tr_plural_with(lang, n as i64, "1 session in the backup had another length than here; kept as it was, as you asked.", "{} sessions in the backup had another length than here; kept as they were, as you asked.", &[])))
        }
        _ => {
            let question = choice_words::restore(lang, &format!("{}{}", ChoiceKind::RestoreConflict.key(), uuid::Uuid::new_v4()), n);
            choice_questions::raise(conn, &question, &json!({"changes": changes}), now)?;
            Ok(Some(tr_plural_with(lang, n as i64, "1 session in the backup had another length than here; kept as it was. Moth is asking which to use.", "{} sessions in the backup had another length than here; kept as they were. Moth is asking which to use.", &[])))
        }
    }
}

/// The stored question worded again in `lang`.
pub fn reworded(lang: moth_core::i18n::Lang, id: &str, context: &Value) -> Option<moth_core::choices::ChoiceQuestion> {
    Some(choice_words::restore(lang, id, context["changes"].as_array()?.len()))
}

/// Puts the backup's lengths in; how many sessions it changed.
fn use_backup(conn: &Connection, changes: &[Value], now: DateTime<Utc>) -> Result<usize> {
    let mut before = Vec::new();
    for c in changes {
        let (Some(id), Some(end), Some(minutes)) = (c["id"].as_i64(), c["end"].as_str(), c["minutes"].as_f64()) else { continue };
        let Some(row) = repo::session_by_id(conn, id)? else { continue };
        if c.get("here_minutes").is_some() && (row.end.as_deref() != c["here_end"].as_str() || row.minutes != c["here_minutes"].as_f64() || row.start != c["here_start"].as_str().unwrap_or(&row.start)) {
            continue;
        }
        if repo::update_session_by_id(conn, id, &row.start, end, minutes)? {
            before.push(row_json(&row));
        }
    }
    if !before.is_empty() {
        choice_questions::journal(conn, ChoiceKind::RestoreConflict, &Decided::RestoreUsed { sessions: before.len() }.stored(), Some(&json!({"before": before})), now)?;
    }
    Ok(before.len())
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    let lang = crate::repo::language(conn);
    if answered.option != BACKUP {
        return Ok(tr(lang, "Kept what is here."));
    }
    let changes = answered.context["changes"].as_array().cloned().unwrap_or_default();
    let used = use_backup(conn, &changes, Utc::now())?;
    Ok(tr_plural_with(lang, used as i64, "Used the backup's length for 1 session.", "Used the backup's lengths for {} sessions.", &[]))
}

pub fn undo(conn: &Connection, payload: &Value) -> Result<()> {
    let before: Vec<SessionRow> = payload["before"].as_array().map(|a| a.iter().filter_map(row_from).collect()).unwrap_or_default();
    let ids: Vec<i64> = before.iter().map(|r| r.id).collect();
    repo::restore_sessions_by_id(conn, &ids, &before)
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::choices::ANY;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn now() -> DateTime<Utc> {
        "2026-10-30T10:00:00Z".parse().unwrap()
    }

    fn backup_session(minutes: f64) -> BackupSession {
        BackupSession { appid: "local:a".into(), start: "2026-08-02T20:00:00+00:00".into(), end: Some("2026-08-02T21:30:00+00:00".into()), minutes: Some(minutes), ..Default::default() }
    }

    fn setup(conn: &Connection) -> i64 {
        repo::insert_local_game(conn, "local:a", "A").unwrap();
        let row = SessionRow { id: 0, appid: "local:a".into(), start: "2026-08-02T20:00:00+00:00".into(), end: Some("2026-08-02T21:00:00+00:00".into()), minutes: Some(60.0), source: None, flagged: false, note: None, edited: false, kind: "auto".into(), device: None, recovered: false, clock_off: None };
        repo::insert_sessions(conn, &[row]).unwrap()[0]
    }

    #[test]
    fn a_differing_length_is_asked_about_and_the_backups_answer_is_applied_and_undone() {
        let conn = conn();
        let id = setup(&conn);
        let here = repo::load_sessions(&conn).unwrap();
        assert!(settle(&conn, &here, &[backup_session(60.0)], now()).unwrap().is_none());
        let line = settle(&conn, &here, &[backup_session(90.0)], now()).unwrap().unwrap();
        assert!(line.contains("1 session"), "{line}");
        let q = choice_questions::pending(&conn).unwrap().items.remove(0);
        let done = choice_questions::answer(&conn, &q.id, BACKUP, None).unwrap();
        apply(&conn, &done).unwrap();
        assert_eq!(repo::session_by_id(&conn, id).unwrap().unwrap().minutes, Some(90.0));
        let entry = choice_questions::view(&conn, now()).unwrap().decided.remove(0);
        let (kind, payload) = choice_questions::take_undo(&conn, entry.id.parse().unwrap()).unwrap();
        assert_eq!(kind, ChoiceKind::RestoreConflict);
        undo(&conn, &payload).unwrap();
        let back = repo::session_by_id(&conn, id).unwrap().unwrap();
        assert_eq!((back.minutes, back.edited), (Some(60.0), false));
    }

    #[test]
    fn a_session_edited_after_the_question_was_asked_is_not_overwritten_by_the_backup() {
        let conn = conn();
        let id = setup(&conn);
        let here = repo::load_sessions(&conn).unwrap();
        settle(&conn, &here, &[backup_session(90.0)], now()).unwrap();
        repo::update_session_by_id(&conn, id, "2026-08-02T20:00:00+00:00", "2026-08-02T20:30:00+00:00", 30.0).unwrap();
        let q = choice_questions::pending(&conn).unwrap().items.remove(0);
        let done = choice_questions::answer(&conn, &q.id, BACKUP, None).unwrap();
        apply(&conn, &done).unwrap();
        assert_eq!(repo::session_by_id(&conn, id).unwrap().unwrap().minutes, Some(30.0));
    }

    #[test]
    fn a_saved_answer_settles_it_without_a_question() {
        let conn = conn();
        let id = setup(&conn);
        let here = repo::load_sessions(&conn).unwrap();
        crate::choice::rules::remember(&conn, ChoiceKind::RestoreConflict, ANY, KEEP).unwrap();
        settle(&conn, &here, &[backup_session(90.0)], now()).unwrap();
        assert!(choice_questions::pending(&conn).unwrap().items.is_empty());
        assert_eq!(repo::session_by_id(&conn, id).unwrap().unwrap().minutes, Some(60.0));
        crate::choice::rules::remember(&conn, ChoiceKind::RestoreConflict, ANY, BACKUP).unwrap();
        settle(&conn, &here, &[backup_session(90.0)], now()).unwrap();
        assert_eq!(repo::session_by_id(&conn, id).unwrap().unwrap().minutes, Some(90.0));
    }
}
