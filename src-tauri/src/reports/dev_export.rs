//! Gathers the developer export (A78 R6) and saves it. What goes in, the titles switch and the size cap
//! are `moth_core::dev_export`; this module reads the install and the log files and hands over the
//! finished zip: a save dialog on a computer, the share sheet on a phone. The export is saved locally and
//! never posted. See src-tauri/README.md "Test this device and the developer export".

use std::collections::BTreeMap;
use std::path::Path;

use moth_core::dev_export::{self as de, DevArchive, DevInput, LibraryRow, SessionRow};
use moth_core::report_bundle::{BundleInput, Trigger};
use rusqlite::Connection;
use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::ipc::IpcResult;

const SESSION_ROWS: usize = 5000;

fn sessions(conn: &Connection, names: &BTreeMap<String, String>) -> Vec<SessionRow> {
    let since = (chrono::Local::now() - chrono::Duration::days(de::SESSION_DAYS)).format("%Y-%m-%dT%H:%M:%S").to_string();
    let mut stmt = match conn.prepare("SELECT event_id, appid, start, end, minutes, source, device FROM sessions WHERE start >= ?1 ORDER BY start LIMIT ?2") {
        Ok(s) => s,
        Err(_) => return vec![],
    };
    let rows = stmt.query_map(rusqlite::params![since, SESSION_ROWS as i64], |r| {
        let appid: String = r.get::<_, Option<String>>(1)?.unwrap_or_default();
        let source: Option<String> = r.get(5)?;
        let (_, precision) = moth_core::events::sessions::classify(source.as_deref());
        Ok(SessionRow {
            title: names.get(&appid).cloned().unwrap_or_default(),
            appid,
            event_id: r.get::<_, Option<String>>(0)?.unwrap_or_default(),
            start: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            end: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
            minutes: r.get::<_, Option<f64>>(4)?.unwrap_or(0.0),
            source: source.unwrap_or_else(|| "watcher".into()),
            precision: format!("{precision:?}").to_lowercase(),
            device: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
        })
    });
    rows.map(|r| r.flatten().collect()).unwrap_or_default()
}

fn library(conn: &Connection) -> (Vec<LibraryRow>, BTreeMap<String, String>) {
    let mut names = BTreeMap::new();
    let mut rows = vec![];
    let sql = "SELECT g.appid, g.name, coalesce(i.canonical_id, g.appid), coalesce(k.kind, '') FROM (SELECT appid, name FROM owned_games UNION SELECT appid, name FROM local_games UNION SELECT appid, name FROM shared_games) g LEFT JOIN game_identity i ON i.appid = g.appid LEFT JOIN game_kinds k ON k.appid = g.appid ORDER BY g.appid";
    if let Ok(mut stmt) = conn.prepare(sql) {
        let found = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default(), r.get::<_, String>(2)?, r.get::<_, String>(3)?)));
        for (appid, name, canonical_id, kind) in found.into_iter().flatten().flatten() {
            rows.push(LibraryRow { store: moth_core::stores::Store::of(&appid).id().to_string(), appid: appid.clone(), canonical_id, kind });
            names.insert(appid, name);
        }
    }
    (rows, names)
}

fn platform_state(state: &AppState) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut put = |k: &str, v: String| {
        out.insert(k.to_string(), v);
    };
    put("os", std::env::consts::OS.into());
    put("arch", std::env::consts::ARCH.into());
    put("secrets_backend", crate::secrets::backend().into());
    put("tz_offset_min", (chrono::Local::now().offset().local_minus_utc() / 60).to_string());
    put("schema_version", crate::schema::VERSION.to_string());
    put("sync_port", crate::lan_sync::PORT.to_string());
    put("lan_listener", crate::lan_sync::bound_address().unwrap_or_else(|| "off".into()));
    let health = crate::watch_health::current();
    put("watcher", format!("{:?} restarts={}", health.state, health.restarts).to_lowercase());
    if let Some((focus, idle)) = crate::problems::detection() {
        put("focus_detection", focus);
        put("idle_detection", idle);
    }
    put("free_disk_mb", crate::proton_run::free_bytes(&state.data_dir).map_or_else(|| "unknown".into(), |b| (b / (1024 * 1024)).to_string()));
    for (transport, name) in [("folder", "folder"), ("drive", "drive"), ("lan", "lan")] {
        if let Some(p) = crate::device_sync::last_pass(name) {
            put(&format!("last_pass_{transport}"), format!("{} ok={} {}", p.at, p.ok, p.detail));
        }
    }
    #[cfg(target_os = "android")]
    if let Some(r) = crate::android_bridge::device_state() {
        put("android_usage_access", format!("{:?}", r.usage_access));
        put("android_battery_exempt", format!("{:?}", r.battery_exempt));
        put("android_notifications", format!("{:?}", r.notifications));
        put("android_keystore", format!("{:?}", r.keystore));
        put("android_last_background_ms", format!("{:?}", r.last_background_ms));
        put("android_last_import_ms", format!("{:?}", crate::phone_usage::last_import_ms()));
    }
    out
}

fn log_files(dir: &Path) -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    let mut files: Vec<(std::time::SystemTime, String, std::path::PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.file_name().to_string_lossy().into_owned(), e.path())))
        .collect();
    files.sort();
    files.into_iter().filter_map(|(_, name, path)| Some((name, String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned()))).collect()
}

pub(crate) fn input(state: &AppState, include_titles: bool) -> Result<DevInput, String> {
    let conn = state.open_read()?;
    let dir = crate::problems::logs_dir_for(&state.repo_root);
    let tail = crate::reports::gather::log_lines(&dir);
    let (library, names) = library(&conn);
    let heads = crate::reports::gather::event_log_heads(&conn);
    let mut drift = vec![];
    for (area, diffs) in crate::set_events::drift(&conn).unwrap_or_default() {
        drift.extend(diffs.into_iter().map(|d| format!("{area}: {d}")));
    }
    Ok(DevInput {
        report: BundleInput { trigger: Trigger::Manual, app_version: env!("CARGO_PKG_VERSION").to_string(), os: std::env::consts::OS.to_string(), sync_trace: moth_core::diag_log::sync_trace(&tail), log_lines: tail, state: crate::reports::gather::state_input(state, &conn), note: None },
        include_titles,
        device: crate::diag::device_short().unwrap_or_else(|| "device".into()),
        platform: std::env::consts::OS.to_string(),
        stamp: chrono::Local::now().format("%Y%m%d-%H%M").to_string(),
        logs: log_files(&dir),
        last_check: crate::reports::check_device::last(&dir),
        sessions: sessions(&conn, &names),
        library,
        platform_state: platform_state(state),
        verify: crate::session_events::verify(&conn).unwrap_or_else(|e| vec![format!("verify could not run: {e:#}")]),
        set_drift: drift,
        device_heads: heads,
    })
}

pub(crate) fn archive(state: &AppState, include_titles: bool) -> Result<DevArchive, String> {
    let input = input(state, include_titles)?;
    let ctx = crate::problems::scrub_context(state);
    let built = de::archive(&input, &ctx);
    log::info!("developer export built titles={include_titles} bytes={} logs={} dropped_logs={}", built.bytes.len(), input.logs.len(), built.dropped_logs.len());
    Ok(built)
}

/// Builds the export off the main thread and hands it over. A computer asks where to save it; a phone opens
/// the share sheet. Answers the sentence to show, or nothing when the person closed the dialog.
#[tauri::command]
pub async fn export_developer_bundle(app: AppHandle, include_titles: bool) -> IpcResult<Option<String>> {
    let state = app.state::<AppState>();
    let wiping = app.state::<crate::wiping::Wiping>().inner().clone();
    let work = match crate::tasks::Tasks::of(&app).map(|t| t.enter("dev_export")).transpose() {
        Ok(work) => work,
        Err(moth_core::background::Refusal::Wiping) => return Err(wiping.check().err().unwrap_or_default().into()),
        Err(_) => return Err("Moth is busy with something else. Try again in a moment.".into()),
    };
    let owned = AppState { data_dir: state.data_dir.clone(), repo_root: state.repo_root.clone() };
    let built = tauri::async_runtime::spawn_blocking(move || {
        let _work = work;
        archive(&owned, include_titles)
    })
    .await
    .map_err(|e| e.to_string())??;
    deliver(&app, built)
}

#[cfg(target_os = "android")]
fn deliver(app: &AppHandle, built: DevArchive) -> IpcResult<Option<String>> {
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("share");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(&built.file_name);
    std::fs::write(&file, &built.bytes).map_err(|e| format!("could not prepare the export: {e}"))?;
    crate::android_bridge::share_file(&file, "application/zip").map_err(|e| e.to_string())?;
    Ok(Some(moth_core::i18n::tr_with(crate::steam_login_window::app_lang(app), "Developer export {} is ready to send.", &[&built.file_name])))
}

#[cfg(not(target_os = "android"))]
fn deliver(app: &AppHandle, built: DevArchive) -> IpcResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let Some(picked) = app.dialog().file().set_file_name(&built.file_name).add_filter("Zip", &["zip"]).blocking_save_file() else { return Ok(None) };
    let shown = picked.to_string();
    crate::data_io::write_picked(app, picked, &built.bytes)?;
    Ok(Some(moth_core::i18n::tr_with(crate::steam_login_window::app_lang(app), "Developer export saved to {}.", &[&shown])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_export_holds_recent_sessions_with_titles_unless_they_are_switched_off() {
        let dir = std::env::temp_dir().join(format!("moth-devx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let conn = state.open().unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:zq', 'Zanzibar Quest')", []).unwrap();
        let start = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
        crate::repo::append_session(&conn, &crate::repo::NewSession { appid: "local:zq", start: &start, end: &start, minutes: 5.0, source: Some("manual"), edited: false, kind: crate::repo::KIND_MANUAL, device: Some("PC") }).unwrap();
        drop(conn);
        let text = |titles: bool| {
            let built = archive(&state, titles).unwrap();
            assert!(built.file_name.starts_with("moth-dev-") && built.file_name.ends_with(".zip"));
            let files = moth_core::zip_store::unzip(&built.bytes).unwrap();
            String::from_utf8_lossy(&files.iter().find(|(n, _)| n == "report.json").unwrap().1).into_owned()
        };
        let with = text(true);
        assert!(with.contains("Zanzibar Quest") && with.contains("sessions_recent"));
        assert!(!text(false).contains("Zanzibar Quest"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
