//! Session edits from Year, keyed by `sessions.id` so two rows can never be
//! confused and undo puts each row back under its own id. The start-keyed
//! `commands::edit_session` stays for the legacy page until Phase 11.

use crate::ipc::IpcResult;
use chrono::{Duration, Local, NaiveDateTime};
use rusqlite::{Connection, ErrorCode};
use serde::{Deserialize, Serialize};
use tauri::State;

use moth_core::stores::store_of;
use moth_core::devices::store_default_device;
use moth_core::format::fhm;
use moth_core::i18n::{tr, Lang};
use moth_core::toasts;
use moth_core::year_edit::{edited_minutes, merge_plan, parse_local, span_minutes, split_plan, Piece};
use moth_core::year_view::{YearQuery, YearView};

use crate::commands::AppState;
use crate::repo::{self, NewSession, SessionRow};
use crate::undo::{UndoEntry, UndoStore};

/// Times are local `YYYY-MM-DDTHH:MM`, as the dialog sends them.
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum YearSessionEdit {
    Edit { #[cfg_attr(test, ts(type = "number"))] id: i64, start: String, end: String },
    Delete { #[cfg_attr(test, ts(type = "number"))] id: i64 },
    Split { #[cfg_attr(test, ts(type = "number"))] id: i64, at_minutes: f64 },
    Merge { #[cfg_attr(test, ts(type = "Array<number>"))] ids: Vec<i64> },
    Move { #[cfg_attr(test, ts(type = "number"))] id: i64, appid: String },
    KeepTimes { #[cfg_attr(test, ts(type = "number"))] id: i64 },
    Add { appid: String, start: String, end: String, device: Option<String> },
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct YearChange {
    pub view: YearView,
    /// What the toast says.
    pub toast: String,
    pub undo: String,
}

fn stored(local: NaiveDateTime) -> Result<String, String> {
    crate::views::local_stamp(local).map(|t| t.to_rfc3339())
}

fn elapsed_secs(start: &str, end: &str) -> i64 {
    match (crate::dateutil::try_parse_dt(start), crate::dateutil::try_parse_dt(end)) {
        (Some(s), Some(e)) => (e - s).num_seconds(),
        _ => 0,
    }
}

fn friendly(lang: Lang, e: anyhow::Error) -> String {
    match e.downcast_ref::<rusqlite::Error>() {
        Some(rusqlite::Error::SqliteFailure(f, _)) if f.code == ErrorCode::ConstraintViolation => tr(lang, "There's already a session starting at that time."),
        _ => e.to_string(),
    }
}

fn row(lang: Lang, conn: &Connection, id: i64) -> Result<SessionRow, String> {
    repo::session_by_id(conn, id).map_err(|e| friendly(lang, e))?.ok_or_else(|| gone(lang))
}

fn gone(lang: Lang) -> String {
    tr(lang, "That session is gone.")
}

fn unreadable_start(lang: Lang) -> String {
    tr(lang, "This session's start time can't be read, so it can only be deleted.")
}

fn local(stamp: &str) -> Option<NaiveDateTime> {
    crate::dateutil::try_parse_dt(stamp).map(|t| t.with_timezone(&Local).naive_local())
}

fn epoch(stamp: &str) -> Option<i64> {
    crate::dateutil::try_parse_dt(stamp).map(|t| t.timestamp())
}

/// An end that can't be read counts as missing, so the piece ends at its start plus its minutes.
fn piece(lang: Lang, r: &SessionRow) -> Result<Piece, String> {
    let start = local(&r.start).ok_or_else(|| unreadable_start(lang))?;
    let start_epoch = epoch(&r.start).ok_or_else(|| unreadable_start(lang))?;
    Ok(Piece { id: r.id, appid: r.appid.clone(), start, end: r.end.as_deref().and_then(local), start_epoch, end_epoch: r.end.as_deref().and_then(epoch), minutes: r.minutes.unwrap_or(0.0) })
}

fn edit_times(lang: Lang, conn: &Connection, id: i64, start: &str, end: &str, now: NaiveDateTime) -> Result<Vec<i64>, String> {
    let old = row(lang, conn, id)?;
    let (s, e) = (parse_local(lang, start)?, parse_local(lang, end)?);
    let (si, ei) = (stored(s)?, stored(e)?);
    let span = span_minutes(lang, s, e, now, elapsed_secs(&si, &ei))?;
    let minutes = match old.end.as_deref() {
        Some(old_end) if old.minutes.is_some() => edited_minutes(span, elapsed_secs(&old.start, old_end), old.minutes.unwrap_or(0.0)),
        _ => span,
    };
    repo::update_session_by_id(conn, id, &si, &ei, minutes).map_err(|e| friendly(lang, e))?;
    Ok(vec![id])
}

fn split(lang: Lang, conn: &Connection, id: i64, at_minutes: f64) -> Result<Vec<i64>, String> {
    let r = row(lang, conn, id)?;
    let plan = split_plan(lang, &piece(lang, &r)?, at_minutes)?;
    let start = crate::dateutil::try_parse_dt(&r.start).ok_or_else(|| unreadable_start(lang))?;
    let total = r.minutes.unwrap_or(0.0);
    let mid = start + Duration::seconds((at_minutes * 60.0).round() as i64);
    let end = r.end.clone().filter(|e| crate::dateutil::try_parse_dt(e).is_some()).unwrap_or_else(|| (start + Duration::seconds((total * 60.0).round() as i64)).to_rfc3339());
    repo::update_session_by_id(conn, id, &r.start, &mid.to_rfc3339(), plan.first_minutes).map_err(|e| friendly(lang, e))?;
    let second = NewSession { appid: &r.appid, start: &mid.to_rfc3339(), end: &end, minutes: plan.second_minutes, source: r.source.as_deref(), edited: true, kind: &r.kind, device: r.device.as_deref() };
    repo::append_session(conn, &second).map_err(|e| friendly(lang, e))?;
    Ok(vec![id, conn.last_insert_rowid()])
}

fn merge(lang: Lang, conn: &Connection, ids: &[i64]) -> Result<Vec<i64>, String> {
    let distinct: std::collections::HashSet<i64> = ids.iter().copied().collect();
    if distinct.len() != ids.len() {
        return Err(tr(lang, "Pick each session once."));
    }
    let rows: Vec<SessionRow> = ids.iter().map(|i| row(lang, conn, *i)).collect::<Result<_, _>>()?;
    let plan = merge_plan(lang, &rows.iter().map(|r| piece(lang, r)).collect::<Result<Vec<_>, _>>()?)?;
    let keep = rows.iter().find(|r| r.id == plan.keep_id).ok_or_else(|| gone(lang))?;
    let end_row = rows.iter().find(|r| r.id == plan.end_id);
    let end = match end_row.and_then(|r| r.end.clone()) {
        Some(end) => end,
        None => {
            let r = end_row.ok_or_else(|| gone(lang))?;
            let start = crate::dateutil::try_parse_dt(&r.start).ok_or_else(|| unreadable_start(lang))?;
            (start + Duration::seconds((r.minutes.unwrap_or(0.0) * 60.0).round() as i64)).to_rfc3339()
        }
    };
    for id in &plan.drop_ids {
        if !repo::delete_session_by_id(conn, *id).map_err(|e| friendly(lang, e))? {
            return Err(gone(lang));
        }
    }
    if !repo::update_session_by_id(conn, keep.id, &keep.start, &end, plan.minutes).map_err(|e| friendly(lang, e))? {
        return Err(gone(lang));
    }
    Ok(ids.to_vec())
}

fn add(conn: &Connection, appid: &str, start: &str, end: &str, device: Option<&str>, now: NaiveDateTime, forced: Option<&str>) -> Result<Vec<i64>, String> {
    let lang = repo::language(conn);
    if appid.trim().is_empty() {
        return Err(tr(lang, "Pick a game."));
    }
    let (s, e) = (parse_local(lang, start)?, parse_local(lang, end)?);
    let (si, ei) = (stored(s)?, stored(e)?);
    let minutes = span_minutes(lang, s, e, now, elapsed_secs(&si, &ei))?;
    let device = device.map(str::to_string).unwrap_or_else(|| store_default_device(store_of(appid)).to_string());
    let span = crate::dateutil::try_parse_dt(&si).zip(crate::dateutil::try_parse_dt(&ei)).map(|(a, b)| (a.with_timezone(&chrono::Utc), b.with_timezone(&chrono::Utc)));
    let covered = match span {
        Some((a, b)) => crate::choice::overlap::overlaps(conn, appid, a, b).map_err(|e| friendly(lang, e))?,
        None => vec![],
    };
    let (Some((a, b)), false) = (span, covered.is_empty()) else { return add_one(lang, conn, appid, &si, &ei, minutes, &device) };
    let choice = match forced {
        Some(c) => Some(c.to_string()),
        None => crate::choice::overlap::rule(conn, appid).map_err(|e| friendly(lang, e))?,
    };
    match choice.as_deref() {
        Some(crate::choice::overlap::WHOLE) => add_one(lang, conn, appid, &si, &ei, minutes, &device),
        Some(crate::choice::overlap::GAPS) => {
            let mut ids = Vec::new();
            for (from, to) in moth_core::year_edit::uncovered(a, b, &covered).into_iter().filter(|(from, to)| (*to - *from).num_seconds() >= 60) {
                let gap = moth_core::numeric::round((to - from).num_seconds() as f64 / 60.0, 2);
                ids.extend(add_one(lang, conn, appid, &from.to_rfc3339(), &to.to_rfc3339(), gap, &device)?);
            }
            Ok(ids)
        }
        Some(_) => Ok(vec![]),
        None => Err(crate::choice::overlap::MESSAGE.to_string()),
    }
}

fn add_one(lang: Lang, conn: &Connection, appid: &str, start: &str, end: &str, minutes: f64, device: &str) -> Result<Vec<i64>, String> {
    let new = NewSession { appid, start, end, minutes, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: Some(device) };
    repo::append_session(conn, &new).map_err(|e| friendly(lang, e))?;
    Ok(vec![conn.last_insert_rowid()])
}

fn touched(edit: &YearSessionEdit) -> Vec<i64> {
    match edit {
        YearSessionEdit::Edit { id, .. } | YearSessionEdit::Delete { id } | YearSessionEdit::Split { id, .. } | YearSessionEdit::Move { id, .. } | YearSessionEdit::KeepTimes { id } => vec![*id],
        YearSessionEdit::Merge { ids } => ids.clone(),
        YearSessionEdit::Add { .. } => vec![],
    }
}

/// Applies one edit in one transaction; answers with every id the change
/// touched or created, so undo can remove or restore exactly those.
pub fn apply(conn: &Connection, edit: &YearSessionEdit, now: NaiveDateTime) -> Result<(Vec<SessionRow>, Vec<i64>), String> {
    apply_with(conn, edit, now, None)
}

/// As `apply`, with the way to treat an Add over recorded play already chosen (see `choice_overlap`).
pub fn apply_with(conn: &Connection, edit: &YearSessionEdit, now: NaiveDateTime, forced: Option<&str>) -> Result<(Vec<SessionRow>, Vec<i64>), String> {
    let lang = repo::language(conn);
    crate::db::write_msg(conn, |tx| {
    let before: Vec<SessionRow> = touched(edit).into_iter().filter_map(|id| repo::session_by_id(tx, id).ok().flatten()).collect();
    let after_ids = match edit {
        YearSessionEdit::Edit { id, start, end } => edit_times(lang, tx, *id, start, end, now)?,
        YearSessionEdit::Delete { id } => {
            row(lang, tx, *id)?;
            repo::delete_session_by_id(tx, *id).map_err(|e| friendly(lang, e))?;
            vec![*id]
        }
        YearSessionEdit::Split { id, at_minutes } => split(lang, tx, *id, *at_minutes)?,
        YearSessionEdit::Merge { ids } => merge(lang, tx, ids)?,
        YearSessionEdit::Move { id, appid } => {
            row(lang, tx, *id)?;
            if appid.trim().is_empty() {
                return Err(tr(lang, "Pick a game."));
            }
            if !game_known(tx, appid).map_err(|e| friendly(lang, e))? {
                return Err(tr(lang, "That game isn't in your Library."));
            }
            if !repo::move_session_by_id(tx, *id, appid).map_err(|e| friendly(lang, e))? {
                return Err(gone(lang));
            }
            vec![*id]
        }
        YearSessionEdit::KeepTimes { id } => {
            row(lang, tx, *id)?;
            if !crate::session_events::keep_clock(tx, *id).map_err(|e| friendly(lang, e))? {
                return Err(gone(lang));
            }
            vec![*id]
        }
        YearSessionEdit::Add { appid, start, end, device } => add(tx, appid, start, end, device.as_deref(), now, forced)?,
    };
    crate::placement::reduce_placed_or_warn(tx);
    Ok((before, after_ids))
    })
}

/// A game Moth knows: owned, hand-registered, or one that already has sessions.
fn game_known(conn: &Connection, appid: &str) -> anyhow::Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM owned_games WHERE appid = ?1) OR EXISTS (SELECT 1 FROM local_games WHERE appid = ?1) OR EXISTS (SELECT 1 FROM shared_games WHERE appid = ?1) OR EXISTS (SELECT 1 FROM sessions WHERE appid = ?1)",
        [appid],
        |r| r.get::<_, bool>(0),
    )?)
}

fn name_of(conn: &Connection, appid: &str) -> String {
    repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string())
}

fn length_of(row: &SessionRow) -> String {
    fhm(row.minutes.unwrap_or(0.0) / 60.0)
}

/// The toast for an applied edit, from the rows it touched (`before`) and created or changed (`after_ids`).
fn toast_for(conn: &Connection, edit: &YearSessionEdit, before: &[SessionRow], after_ids: &[i64]) -> String {
    let lang = crate::repo::language(conn);
    let first = before.first();
    let name = first.map_or_else(String::new, |r| name_of(conn, &r.appid));
    match edit {
        YearSessionEdit::Edit { .. } | YearSessionEdit::KeepTimes { .. } => toasts::session_edited(lang, &name),
        YearSessionEdit::Delete { .. } => toasts::session_deleted(lang, &name, &first.map_or_else(String::new, length_of)),
        YearSessionEdit::Split { .. } => toasts::session_split(lang, &name),
        YearSessionEdit::Merge { ids } => toasts::sessions_merged(lang, ids.len()),
        YearSessionEdit::Move { appid, .. } => toasts::session_moved(lang, &name_of(conn, appid)),
        YearSessionEdit::Add { appid, .. } => {
            let added: Vec<SessionRow> = after_ids.iter().filter_map(|id| repo::session_by_id(conn, *id).ok().flatten()).collect();
            if added.is_empty() {
                return tr(lang, "Nothing was added.");
            }
            let hours = added.iter().map(|r| r.minutes.unwrap_or(0.0)).sum::<f64>() / 60.0;
            toasts::session_added(lang, &name_of(conn, appid), &fhm(hours))
        }
    }
}

fn covered_minutes(conn: &Connection, edit: &YearSessionEdit) -> f64 {
    let YearSessionEdit::Add { appid, start, end, .. } = edit else { return 0.0 };
    let (Ok(s), Ok(e)) = (parse_local(repo::language(conn), start).and_then(stored), parse_local(repo::language(conn), end).and_then(stored)) else { return 0.0 };
    let (Some(s), Some(e)) = (crate::dateutil::try_parse_dt(&s), crate::dateutil::try_parse_dt(&e)) else { return 0.0 };
    let (s, e) = (s.with_timezone(&chrono::Utc), e.with_timezone(&chrono::Utc));
    let covered = crate::choice::overlap::overlaps(conn, appid, s, e).unwrap_or_default();
    let free: i64 = moth_core::year_edit::uncovered(s, e, &covered).iter().map(|(a, b)| (*b - *a).num_seconds()).sum();
    ((e - s).num_seconds() - free) as f64 / 60.0
}

#[tauri::command]
pub async fn year_session_edit(app: tauri::AppHandle, edit: YearSessionEdit, query: Option<YearQuery>) -> IpcResult<YearChange> {
    crate::writer::run(&app, "year_session_edit", move |app| year_session_edit_now(tauri::Manager::state(app), tauri::Manager::state(app), edit, query)).await
}

pub fn year_session_edit_now(state: State<AppState>, undo: State<UndoStore>, edit: YearSessionEdit, query: Option<YearQuery>) -> Result<YearChange, String> {
    let mut conn = state.open()?;
    let now = Local::now().naive_local();
    let (before, after_ids) = match apply(&conn, &edit, now) {
        Err(e) if e == crate::choice::overlap::MESSAGE => {
            if let Err(raised) = crate::choice::overlap::ask(&conn, &edit, covered_minutes(&conn, &edit)) {
                log::warn!("the overlap question was not raised: {raised:#}");
            }
            return Err(tr(repo::language(&conn), &e));
        }
        done => done?,
    };
    let toast = toast_for(&conn, &edit, &before, &after_ids);
    let query = query.unwrap_or_default();
    let (view, token) = crate::undo::push_then_build(&mut conn, &undo, UndoEntry::SessionsById { before, after_ids }, |c| {
        crate::year::build_view(c, &state.data_dir, query).or_else(|_| crate::year::build_view(c, &state.data_dir, YearQuery::default())).map_err(|e| e.to_string())
    })?;
    Ok(YearChange { view, toast, undo: token })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("moth-year-edit-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        (dir, conn)
    }

    fn now() -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-09-26T22:00", "%Y-%m-%dT%H:%M").unwrap()
    }

    fn add_one(conn: &mut Connection, appid: &str, start: &str, end: &str) -> i64 {
        let edit = YearSessionEdit::Add { appid: appid.into(), start: start.into(), end: end.into(), device: None };
        apply(conn, &edit, now()).unwrap().1[0]
    }

    fn ids(conn: &Connection) -> Vec<(i64, String, Option<f64>)> {
        repo::load_sessions(conn).unwrap().into_iter().map(|r| (r.id, r.appid, r.minutes)).collect()
    }

    fn damage(conn: &Connection, id: i64, column: &str, stamp: &str) {
        conn.execute(&format!("UPDATE sessions SET {column} = ?1 WHERE id = ?2"), rusqlite::params![stamp, id]).unwrap();
    }

    const BAD_STAMPS: [&str; 3] = ["", "garbage", "2026-09-26T19:30:00"];

    #[test]
    fn a_session_whose_end_does_not_parse_can_still_be_edited_moved_deleted_split_and_merged() {
        for bad in BAD_STAMPS {
            let (dir, mut conn) = scratch();
            let edit = |conn: &mut Connection, e: YearSessionEdit| apply(conn, &e, now());
            let a = add_one(&mut conn, "1", "2026-09-26T19:00", "2026-09-26T20:00");
            damage(&conn, a, "end", bad);
            let (before, _) = edit(&mut conn, YearSessionEdit::Split { id: a, at_minutes: 20.0 }).unwrap_or_else(|e| panic!("split with end {bad:?}: {e}"));
            assert_eq!(before[0].end, None, "{bad:?} reads as no end");
            let rows = repo::load_sessions(&conn).unwrap();
            assert_eq!(rows.iter().map(|r| r.minutes.unwrap()).collect::<Vec<_>>(), [20.0, 40.0]);
            assert!(rows.iter().all(|r| r.end.as_deref().is_some_and(|e| crate::dateutil::try_parse_dt(e).is_some())), "the pieces get an end of start plus minutes");

            let b = add_one(&mut conn, "1", "2026-09-26T21:00", "2026-09-26T21:30");
            damage(&conn, b, "end", bad);
            let merged = edit(&mut conn, YearSessionEdit::Merge { ids: vec![rows[0].id, b] }).unwrap_or_else(|e| panic!("merge with end {bad:?}: {e}"));
            assert_eq!(merged.1.len(), 2);

            let c = add_one(&mut conn, "2", "2026-09-26T08:00", "2026-09-26T08:30");
            damage(&conn, c, "end", bad);
            edit(&mut conn, YearSessionEdit::Move { id: c, appid: "1".into() }).unwrap_or_else(|e| panic!("move with end {bad:?}: {e}"));
            edit(&mut conn, YearSessionEdit::Edit { id: c, start: "2026-09-26T08:00".into(), end: "2026-09-26T08:45".into() }).unwrap_or_else(|e| panic!("edit with end {bad:?}: {e}"));
            damage(&conn, c, "end", bad);
            edit(&mut conn, YearSessionEdit::Delete { id: c }).unwrap_or_else(|e| panic!("delete with end {bad:?}: {e}"));
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn a_session_whose_start_does_not_parse_is_refused_with_words_not_a_crash() {
        let (dir, mut conn) = scratch();
        let a = add_one(&mut conn, "1", "2026-09-26T19:00", "2026-09-26T20:00");
        let b = add_one(&mut conn, "1", "2026-09-26T21:00", "2026-09-26T21:30");
        damage(&conn, a, "start", "garbage");
        let split = apply(&conn, &YearSessionEdit::Split { id: a, at_minutes: 20.0 }, now()).unwrap_err();
        assert!(split.contains("can't be read"), "{split}");
        assert!(apply(&conn, &YearSessionEdit::Merge { ids: vec![a, b] }, now()).unwrap_err().contains("can't be read"));
        apply(&conn, &YearSessionEdit::Delete { id: a }, now()).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_edit_changes_one_row_by_id_and_undo_puts_it_back_under_the_same_id() {
        let (dir, mut conn) = scratch();
        let a = add_one(&mut conn, "1", "2026-09-26T19:00", "2026-09-26T19:30");
        let b = add_one(&mut conn, "1", "2026-09-26T20:00", "2026-09-26T20:30");
        let (before, after) = apply(&conn, &YearSessionEdit::Edit { id: b, start: "2026-09-26T20:00".into(), end: "2026-09-26T21:00".into() }, now()).unwrap();
        assert_eq!(ids(&conn), [(a, "1".into(), Some(30.0)), (b, "1".into(), Some(60.0))]);
        assert!(repo::session_by_id(&conn, b).unwrap().unwrap().edited);
        repo::restore_sessions_by_id(&conn, &after, &before).unwrap();
        assert_eq!(ids(&conn), [(a, "1".into(), Some(30.0)), (b, "1".into(), Some(30.0))]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bad_spans_are_refused_with_a_reason() {
        let (dir, mut conn) = scratch();
        let id = add_one(&mut conn, "1", "2026-09-26T19:00", "2026-09-26T19:30");
        let backwards = YearSessionEdit::Edit { id, start: "2026-09-26T20:00".into(), end: "2026-09-26T19:00".into() };
        assert_eq!(apply(&conn, &backwards, now()).unwrap_err(), "A session has to end after it starts.");
        let future = YearSessionEdit::Add { appid: "1".into(), start: "2026-09-26T21:00".into(), end: "2026-09-26T23:00".into(), device: None };
        assert!(apply(&conn, &future, now()).unwrap_err().contains("future"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn delete_split_and_merge_undo_by_id() {
        let (dir, mut conn) = scratch();
        let a = add_one(&mut conn, "1", "2026-09-26T19:00", "2026-09-26T20:00");
        let (before, after) = apply(&conn, &YearSessionEdit::Split { id: a, at_minutes: 20.0 }, now()).unwrap();
        let rows = repo::load_sessions(&conn).unwrap();
        assert_eq!(rows.iter().map(|r| r.minutes.unwrap()).collect::<Vec<_>>(), [20.0, 40.0]);
        assert!(rows.iter().all(|r| r.edited && r.kind == "manual"));
        repo::restore_sessions_by_id(&conn, &after, &before).unwrap();
        assert_eq!(ids(&conn), [(a, "1".into(), Some(60.0))]);

        let b = add_one(&mut conn, "1", "2026-09-26T21:00", "2026-09-26T21:30");
        let (before, after) = apply(&conn, &YearSessionEdit::Merge { ids: vec![b, a] }, now()).unwrap();
        let merged = repo::load_sessions(&conn).unwrap();
        assert_eq!((merged.len(), merged[0].id, merged[0].minutes), (1, a, Some(90.0)));
        repo::restore_sessions_by_id(&conn, &after, &before).unwrap();
        assert_eq!(ids(&conn).len(), 2);

        let (before, after) = apply(&conn, &YearSessionEdit::Delete { id: b }, now()).unwrap();
        assert_eq!(ids(&conn).len(), 1);
        repo::restore_sessions_by_id(&conn, &after, &before).unwrap();
        assert_eq!(ids(&conn).len(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn moving_a_session_changes_its_game_and_merging_across_games_is_refused() {
        let (dir, mut conn) = scratch();
        let a = add_one(&mut conn, "1", "2026-09-26T19:00", "2026-09-26T19:30");
        let b = add_one(&mut conn, "2", "2026-09-26T20:00", "2026-09-26T20:30");
        assert!(apply(&conn, &YearSessionEdit::Merge { ids: vec![a, b] }, now()).is_err());
        apply(&conn, &YearSessionEdit::Move { id: b, appid: "1".into() }, now()).unwrap();
        assert!(apply(&conn, &YearSessionEdit::Merge { ids: vec![a, b] }, now()).is_ok());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn each_edit_comes_back_with_its_toast_text() {
        let (dir, mut conn) = scratch();
        repo::insert_local_game(&conn, "local:1", "Hades").unwrap();
        repo::insert_local_game(&conn, "local:2", "Celeste").unwrap();
        let toast = |conn: &mut Connection, edit: &YearSessionEdit| {
            let (before, after) = apply(conn, edit, now()).unwrap();
            toast_for(conn, edit, &before, &after)
        };
        let add = YearSessionEdit::Add { appid: "local:1".into(), start: "2026-09-26T19:00".into(), end: "2026-09-26T20:30".into(), device: None };
        assert_eq!(toast(&mut conn, &add), "Added 1h 30m of Hades.");
        let id = repo::load_sessions(&conn).unwrap()[0].id;
        assert_eq!(toast(&mut conn, &YearSessionEdit::Edit { id, start: "2026-09-26T19:00".into(), end: "2026-09-26T20:00".into() }), "Saved Hades.");
        assert_eq!(toast(&mut conn, &YearSessionEdit::Split { id, at_minutes: 20.0 }), "Split Hades in two.");
        assert_eq!(toast(&mut conn, &YearSessionEdit::Move { id, appid: "local:2".into() }), "Moved the session to Celeste.");
        assert_eq!(toast(&mut conn, &YearSessionEdit::Delete { id }), "Deleted Celeste (20m).");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_merge_ends_where_the_last_piece_ends_even_without_a_stored_end() {
        let (dir, mut conn) = scratch();
        let a = add_one(&mut conn, "1", "2026-09-26T10:00", "2026-09-26T10:30");
        let b = add_one(&mut conn, "1", "2026-09-26T12:00", "2026-09-26T12:30");
        damage(&conn, b, "end", "garbage");
        apply(&conn, &YearSessionEdit::Merge { ids: vec![b, a] }, now()).unwrap();
        let rows = repo::load_sessions(&conn).unwrap();
        assert_eq!(rows.len(), 1);
        let end = crate::dateutil::parse_dt(rows[0].end.as_deref().unwrap()).with_timezone(&Local).naive_local();
        assert_eq!(end, parse_local(Lang::English, "2026-09-26T12:30").unwrap(), "start of the second piece plus its minutes, not the first piece's end");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn editing_a_paused_session_keeps_its_pause_out_of_play() {
        let (dir, mut conn) = scratch();
        let a = add_one(&mut conn, "1", "2026-09-26T10:00", "2026-09-26T11:00");
        conn.execute("UPDATE sessions SET minutes = 40 WHERE id = ?1", [a]).unwrap();
        let edit = YearSessionEdit::Edit { id: a, start: "2026-09-26T10:00".into(), end: "2026-09-26T12:00".into() };
        apply(&conn, &edit, now()).unwrap();
        assert_eq!(ids(&conn)[0].2, Some(100.0), "two hours less the twenty paused minutes");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn trimming_a_long_session_stores_no_more_than_it_had() {
        let (dir, mut conn) = scratch();
        let a = add_one(&mut conn, "1", "2026-09-26T10:00", "2026-09-26T13:00");
        conn.execute("UPDATE sessions SET minutes = 60 WHERE id = ?1", [a]).unwrap();
        let edit = YearSessionEdit::Edit { id: a, start: "2026-09-26T10:00".into(), end: "2026-09-26T11:00".into() };
        apply(&conn, &edit, now()).unwrap();
        assert_eq!(ids(&conn)[0].2, Some(60.0));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_merge_across_distant_days_is_refused() {
        let (dir, mut conn) = scratch();
        let a = add_one(&mut conn, "1", "2026-09-22T10:00", "2026-09-22T10:30");
        let b = add_one(&mut conn, "1", "2026-09-26T12:00", "2026-09-26T12:30");
        assert!(apply(&conn, &YearSessionEdit::Merge { ids: vec![a, b] }, now()).is_err());
        assert_eq!(ids(&conn).len(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_merge_with_the_same_id_twice_is_refused_and_loses_nothing() {
        let (dir, mut conn) = scratch();
        let a = add_one(&mut conn, "1", "2026-09-26T10:00", "2026-09-26T10:30");
        assert_eq!(apply(&conn, &YearSessionEdit::Merge { ids: vec![a, a] }, now()).unwrap_err(), "Pick each session once.");
        assert_eq!(ids(&conn).len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_move_needs_a_game_that_exists() {
        let (dir, mut conn) = scratch();
        let a = add_one(&mut conn, "1", "2026-09-26T10:00", "2026-09-26T10:30");
        assert_eq!(apply(&conn, &YearSessionEdit::Move { id: a, appid: " ".into() }, now()).unwrap_err(), "Pick a game.");
        assert_eq!(apply(&conn, &YearSessionEdit::Move { id: a, appid: "local:nope".into() }, now()).unwrap_err(), "That game isn't in your Library.");
        assert_eq!(ids(&conn)[0].1, "1");
        std::fs::remove_dir_all(&dir).ok();
    }
}
