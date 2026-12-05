//! Cloud gaming (Phase 14f): links from a game to Xbox Cloud Gaming or GeForce NOW, kept in
//! `cloud_links`; starting one opens the service's link in the browser and records with a timer on
//! the service's own device (`live_devices` carries it to the saved session). Moth can't see a
//! browser tab, so the timer ends when the person presses Stop, at the idle and sleep rules, or after
//! the time chosen on Tonight. See src-tauri/README.md "Cloud gaming".

use crate::ipc::IpcResult;
use moth_core::cloud::{self, CloudView, Service};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::commands::AppState;


pub fn links(conn: &Connection, appid: &str) -> rusqlite::Result<Vec<(Service, String)>> {
    let mut stmt = conn.prepare("SELECT service, url FROM cloud_links WHERE appid = ?1 ORDER BY service")?;
    let rows = stmt.query_map([appid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().filter_map(|(s, u)| Service::from_id(&s).map(|s| (s, u))).collect())
}

fn view(conn: &Connection, appid: &str) -> Result<CloudView, String> {
    Ok(cloud::view(crate::repo::language(conn), &links(conn, appid).map_err(|e| e.to_string())?.into_iter().map(|(s, _)| s).collect::<Vec<_>>()))
}

/// The device a running session counts on, when it isn't this PC.
pub fn set_live_device(conn: &Connection, session_id: &str, device: &str) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO live_devices (session_id, device) VALUES (?1, ?2) ON CONFLICT(session_id) DO UPDATE SET device = excluded.device", params![session_id, device])?;
    Ok(())
}

/// Takes the device recorded for a session that just ended.
pub fn take_live_device(conn: &Connection, session_id: &str) -> rusqlite::Result<Option<String>> {
    let device: Option<String> = conn.query_row("SELECT device FROM live_devices WHERE session_id = ?1", [session_id], |r| r.get(0)).optional()?;
    conn.execute("DELETE FROM live_devices WHERE session_id = ?1", [session_id])?;
    Ok(device)
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CloudChange {
    pub view: CloudView,
    pub toast: String,
}

#[tauri::command(async)]
pub fn get_cloud_links(state: State<AppState>, appid: String) -> IpcResult<CloudView> {
    let conn = state.open_read()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    Ok(view(&conn, &appid)?)
}

pub fn add(conn: &Connection, appid: &str, link: &str) -> Result<Service, String> {
    let parsed = cloud::parse_link(link)?;
    conn.execute(
        "INSERT INTO cloud_links (appid, service, service_id, url) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(appid, service) DO UPDATE SET service_id = excluded.service_id, url = excluded.url",
        params![appid, parsed.service.id(), parsed.service_id, parsed.url],
    )
    .map_err(|e| e.to_string())?;
    Ok(parsed.service)
}

#[tauri::command]
pub async fn add_cloud_link(app: tauri::AppHandle, appid: String, link: String) -> IpcResult<CloudChange> {
    let lang = crate::change_cover::lang_of(&tauri::Manager::state(&app));
    crate::writer::run(&app, "add_cloud_link", move |app| add_cloud_link_now(tauri::Manager::state(app), appid, link)).await.map_err(|e| e.translated(lang))
}

pub fn add_cloud_link_now(state: State<AppState>, appid: String, link: String) -> Result<CloudChange, String> {
    let conn = state.open()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    let service = add(&conn, &appid, &link)?;
    Ok(CloudChange { view: view(&conn, &appid)?, toast: moth_core::i18n::tr_with(crate::repo::language(&conn), "Linked to {}. Its play counts towards this game.", &[service.name()]) })
}

#[tauri::command]
pub async fn remove_cloud_link(app: tauri::AppHandle, appid: String, service: Service) -> IpcResult<CloudChange> {
    crate::writer::run(&app, "remove_cloud_link", move |app| remove_cloud_link_now(tauri::Manager::state(app), appid, service)).await
}

pub fn remove_cloud_link_now(state: State<AppState>, appid: String, service: Service) -> Result<CloudChange, String> {
    let conn = state.open()?;
    conn.execute("DELETE FROM cloud_links WHERE appid = ?1 AND service = ?2", params![appid, service.id()]).map_err(|e| e.to_string())?;
    Ok(CloudChange { view: view(&conn, &appid)?, toast: moth_core::i18n::tr_with(crate::repo::language(&conn), "{} link removed. Its sessions stay.", &[service.name()]) })
}

/// Opens the service's link and records with a timer on its device.
pub fn start(app: Option<&AppHandle>, state: &AppState, conn: &Connection, appid: &str, service: Service) -> Result<(), String> {
    let url = links(conn, appid).map_err(|e| e.to_string())?.into_iter().find(|(s, _)| *s == service).map(|(_, u)| u).ok_or_else(|| moth_core::i18n::tr(crate::repo::language(conn), "This game has no link to that service."))?;
    crate::outer_env::open_url(&url)?;
    let live = crate::live::apply(conn, &state.data_dir, app, crate::live::Action::StartCloudTimer(appid.to_string())).map_err(|e| e.to_string())?;
    if let Some(l) = live.live.as_ref().filter(|l| l.appid == appid) {
        set_live_device(conn, &l.session_id, service.device()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn play_cloud(app: AppHandle, state: State<AppState>, appid: String, service: Service) -> IpcResult<crate::tonight::PlayResult> {
    let conn = state.open()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    start(Some(&app), &state, &conn, &appid, service)?;
    Ok(crate::commands::cloud_play_result(&conn, &state, &appid)?)
}

/// What the end-of-session note carries.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CloudEnded {
    pub appid: String,
    pub note: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_link_is_kept_per_service_and_a_sessions_device_is_taken_once() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        assert_eq!(add(&conn, "1551360", "https://www.xbox.com/en-US/play/launch/forza-horizon-5/9NKX70BBCDRN").unwrap(), Service::XboxCloud);
        add(&conn, "1551360", "https://www.xbox.com/en-GB/play/launch/forza-horizon-5/9NKX70BBCDRN").unwrap();
        assert_eq!(links(&conn, "1551360").unwrap().len(), 1, "one link per service");
        assert!(add(&conn, "1551360", "https://example.com").is_err());
        set_live_device(&conn, "s1", "Cloud · Xbox").unwrap();
        assert_eq!(take_live_device(&conn, "s1").unwrap().as_deref(), Some("Cloud · Xbox"));
        assert_eq!(take_live_device(&conn, "s1").unwrap(), None);
    }

    #[test]
    fn a_cloud_session_is_saved_on_the_services_device() {
        use chrono::{TimeZone, Utc};
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = std::env::temp_dir().join(format!("moth-cloud-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        set_live_device(&conn, "s9", Service::XboxCloud.device()).unwrap();
        let start = Utc.with_ymd_and_hms(2026, 10, 16, 20, 0, 0).unwrap();
        let ended = moth_core::live::Ended {
            appid: "1551360".into(),
            session_id: "s9".into(),
            source: moth_core::live::LiveSource::Timer,
            start,
            end: start + chrono::Duration::minutes(72),
            played_secs: 72.0 * 60.0,
            reason: moth_core::live::EndReason::Stopped,
            kept: true,
        };
        assert_eq!(crate::live::persist_ended(&conn, &ended).unwrap().as_deref(), Some("Cloud · Xbox"));
        let saved = crate::repo::load_sessions(&conn).unwrap();
        assert_eq!((saved[0].appid.as_str(), saved[0].device.as_deref()), ("1551360", Some("Cloud · Xbox")));
        std::fs::remove_dir_all(dir).ok();
    }
}
