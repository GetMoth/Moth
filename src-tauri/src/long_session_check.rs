//! "Was all of that play?" in the Needs-you inbox (Phase 12g). The rule is
//! `moth_core::long_sessions`; this reads the sessions and keeps the answers in `session_checks`.

use crate::ipc::IpcResult;
use std::collections::HashSet;

use chrono::Local;
use moth_core::long_sessions::{self, LongSession, SessionFact};
use rusqlite::Connection;
use tauri::State;

use crate::commands::AppState;

fn answered(conn: &Connection, uuid: &str) -> rusqlite::Result<HashSet<i64>> {
    let mut stmt = conn.prepare(
        "SELECT s.id FROM session_checks t JOIN sessions s ON s.event_id = t.event_id WHERE t.uuid = ?1 \
         UNION SELECT s.id FROM session_checks t JOIN sessions s ON s.start = t.start WHERE t.uuid = ?1 AND t.event_id IS NULL",
    )?;
    let rows = stmt.query_map([uuid], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn find(conn: &Connection, data_dir: &std::path::Path) -> anyhow::Result<Vec<LongSession>> {
    let uuid = crate::repo::current_user(conn)?;
    let world = crate::library::World::shared(conn, data_dir)?;
    let names: std::collections::HashMap<&str, &str> = world.cards.iter().map(|c| (c.appid.as_str(), c.name.as_str())).collect();
    let facts: Vec<SessionFact> = world
        .sessions
        .iter()
        .filter_map(|row| {
            let d = row.try_domain()?;
            Some(SessionFact {
                id: row.id,
                start: row.start.clone(),
                day: d.start.with_timezone(&Local).date_naive(),
                name: names.get(row.appid.as_str()).map_or_else(|| row.appid.clone(), |n| n.to_string()),
                minutes: row.minutes.unwrap_or(0.0),
                automatic: row.kind == "auto" && row.source.is_none() && !row.edited,
            })
        })
        .collect();
    Ok(long_sessions::long_sessions(crate::repo::language(conn), &facts, Local::now().date_naive(), &answered(conn, &uuid)?))
}

#[tauri::command(async)]
pub fn get_long_sessions(state: State<AppState>) -> IpcResult<Vec<LongSession>> {
    let conn = state.open_read()?;
    Ok(find(&conn, &state.data_dir).map_err(|e| e.to_string())?)
}

/// "Keep it": the session stays as recorded and is not asked about again.
#[tauri::command]
pub async fn keep_long_session(app: tauri::AppHandle, id: i64) -> IpcResult<()> {
    crate::writer::run(&app, "keep_long_session", move |app| keep_long_session_now(tauri::Manager::state(app), id)).await
}

pub fn keep_long_session_now(state: State<AppState>, id: i64) -> Result<(), String> {
    let conn = state.open()?;
    crate::db::write_msg(&conn, |conn| {
        let uuid = crate::repo::current_user(conn).map_err(|e| e.to_string())?;
        let event_id = crate::session_events::event_id_of_row(conn, id).map_err(|e| e.to_string())?.ok_or("That session is gone.")?;
        let key = crate::session_events::id_text(&event_id);
        crate::set_events::put(conn, &uuid, "session_checks", &[&key], Some(serde_json::Value::from("keep"))).map_err(|e| e.to_string())?;
        Ok(())
    })
}
