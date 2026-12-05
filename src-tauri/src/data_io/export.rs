use crate::ipc::IpcResult;
use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use moth_core::data_copy::export_toast;
use moth_core::data_export::{library_csv, sessions_csv, ExportKind, LibraryCsvRow, SessionCsvRow};
use rusqlite::Connection;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

use super::{picked_label_for, write_picked, ExportOutcome, MAX_EXPORT_BYTES, MAX_IMPORT_BYTES};
use crate::commands::AppState;
use crate::{backup, repo, views};

fn store_status_label(c: &views::GameCard) -> String {
    use moth_core::status::{derive, StatusFlags};
    derive(StatusFlags { wishlist: c.ownership == "wishlist", dropped: c.dropped, finished: c.completed_at.is_some(), endless: c.endless, set_aside: c.set_aside, started: c.started }).label().to_string()
}

fn sessions_text<Tz: chrono::TimeZone>(conn: &Connection, tz: &Tz) -> Result<(String, usize)> {
    let names: std::collections::HashMap<String, String> = backup::all_games(conn)?.into_iter().map(|g| (g.appid, g.name)).collect();
    let rows: Vec<SessionCsvRow> = repo::load_sessions(conn)?
        .into_iter()
        .map(|s| {
            let store = moth_core::stores::store_of(&s.appid);
            SessionCsvRow {
                game: names.get(&s.appid).cloned().unwrap_or_else(|| s.appid.clone()),
                store: store.to_string(),
                device: s.device.unwrap_or_else(|| moth_core::devices::store_default_device(store).to_string()),
                minutes: s.minutes.unwrap_or(0.0),
                start: s.start,
            }
        })
        .collect();
    Ok((sessions_csv(&rows, tz), rows.len()))
}

fn library_text(conn: &Connection, data_dir: &Path) -> Result<(String, usize)> {
    let user = repo::current_user(conn)?;
    let prefs = repo::load_prefs(conn, &user)?;
    let sessions = repo::load_sessions(conn)?;
    let steam_id = repo::linked_steam_id(conn)?;
    let cards = views::compute_games(conn, data_dir, steam_id.as_deref(), &sessions, &prefs)?;
    let mut recorded: HashMap<&str, f64> = HashMap::new();
    for s in &sessions {
        *recorded.entry(s.appid.as_str()).or_default() += s.minutes.unwrap_or(0.0) / 60.0;
    }
    let rows: Vec<LibraryCsvRow> = cards
        .iter()
        .map(|c| LibraryCsvRow {
            name: c.name.clone(),
            status: store_status_label(c),
            hours: c.played_hours,
            recorded_hours: recorded.get(c.appid.as_str()).copied().unwrap_or(0.0),
            adjusted_hours: c.hour_fix,
            store: moth_core::stores::store_of(&c.appid).to_string(),
            estimate_hours: c.target_hours,
        })
        .collect();
    Ok((library_csv(&rows), rows.len()))
}

/// The text of an export and how many rows it holds.
pub fn build_export(conn: &Connection, data_dir: &Path, kind: ExportKind, now: &str) -> Result<(String, usize)> {
    match kind {
        ExportKind::Backup => {
            let doc = backup::build(conn, now)?;
            let rows = doc.sessions.len();
            Ok((backup::to_json(&doc)?, rows))
        }
        ExportKind::Sessions => sessions_text(conn, &views::local_tz()),
        ExportKind::Library => library_text(conn, data_dir),
    }
}

/// Opens the native Save dialog and writes the export there.
#[tauri::command]
pub async fn export_file(app: AppHandle, kind: ExportKind) -> IpcResult<ExportOutcome> {
    let now = chrono::Local::now();
    let (build_app, stamp) = (app.clone(), now.to_rfc3339());
    let (text, rows) = tauri::async_runtime::spawn_blocking(move || {
        let state = build_app.state::<AppState>();
        let conn = state.open()?;
        build_export(&conn, &state.data_dir, kind, &stamp).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    if text.len() > MAX_EXPORT_BYTES {
        let lang = crate::steam_login_window::app_lang(&app);
        return Err(moth_core::i18n::tr_with(lang, "That export is over {} MB, more than Moth can read back in, so it was not saved.", &[&(MAX_IMPORT_BYTES / (1024 * 1024)).to_string()]).into());
    }
    let name = kind.file_name(&now.format("%Y-%m-%d").to_string());
    let dialog_app = app.clone();
    let filter = moth_core::i18n::tr(crate::steam_login_window::app_lang(&app), kind.filter_name());
    let picked = tauri::async_runtime::spawn_blocking(move || dialog_app.dialog().file().set_file_name(name).add_filter(&filter, &[kind.extension()]).blocking_save_file()).await.map_err(|e| e.to_string())?;
    let Some(picked) = picked else {
        return Ok(ExportOutcome { saved: false, path: None, rows: 0, bytes: 0, toast: None });
    };
    let shown = picked_label_for(&app, &picked);
    let bytes = text.len() as u32;
    let write_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || write_picked(&write_app, picked, text.as_bytes())).await.map_err(|e| e.to_string())??;
    Ok(ExportOutcome { saved: true, toast: Some(export_toast(app.state::<AppState>().open_read().map(|c| crate::repo::language(&c)).unwrap_or_default(), kind, rows as u32, &shown)), path: Some(shown), rows: rows as u32, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_io::import_csv_text;
    use crate::data_io::test_support::*;

    #[test]
    fn exports_have_the_documented_shape_and_guard_formulas() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\n=EVIL(),4\n", today()).unwrap();
        repo::insert_local_game(&conn, "local:ok", "Ok, Game").unwrap();
        repo::append_session(&conn, &repo::NewSession { appid: "local:ok", start: "2026-08-01T20:00:00+02:00", end: "2026-08-01T21:30:00+02:00", minutes: 90.0, source: None, edited: false, kind: repo::KIND_MANUAL, device: None }).unwrap();
        let dir = std::env::temp_dir().join(format!("moth-dataio-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (sessions, n) = sessions_text(&conn, &chrono::FixedOffset::east_opt(2 * 3600).unwrap()).unwrap();
        assert_eq!(n, 1);
        assert_eq!(sessions, "date,start,utc_offset,game,store,device,hours\n2026-08-01,20:00:00,+02:00,\"Ok, Game\",Local,PC,1.50\n");
        assert_eq!(build_export(&conn, &dir, ExportKind::Sessions, "t").unwrap().1, 1);
        let (library, n) = build_export(&conn, &dir, ExportKind::Library, "t").unwrap();
        assert_eq!(n, 2);
        assert!(library.starts_with("name,status,hours,hours_recorded,hours_before_moth,store,estimate_hours\n"));
        assert!(library.contains("'=EVIL(),Playing,4.00,0.00,4.00,Local,"), "{library}");
        let (json, _) = build_export(&conn, &dir, ExportKind::Backup, "t").unwrap();
        assert!(backup::parse(&json).is_ok());
        std::fs::remove_dir_all(&dir).ok();
    }

    fn export_library(conn: &Connection) -> String {
        let dir = std::env::temp_dir().join(format!("moth-dataio-roundtrip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = build_export(conn, &dir, ExportKind::Library, "t").unwrap().0;
        std::fs::remove_dir_all(&dir).ok();
        text
    }

    #[test]
    fn a_gog_or_epic_only_library_is_in_the_export() {
        let conn = db();
        let games = [("gog:1".to_string(), repo::OwnedGame { name: "Witcher".into(), playtime_minutes: 60, installed: None })].into();
        repo::replace_owned_games(&conn, repo::CLOUD_BUCKET, &games).unwrap();
        assert!(export_library(&conn).contains("Witcher"));
    }

    #[test]
    fn exporting_a_library_and_importing_it_again_changes_no_total() {
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nCeleste,4\nHades,6\n", today()).unwrap();
        repo::append_session(&conn, &repo::NewSession { appid: "local:celeste", start: "2026-08-01T20:00:00+02:00", end: "2026-08-01T22:00:00+02:00", minutes: 120.0, source: None, edited: false, kind: repo::KIND_MANUAL, device: None }).unwrap();
        let before = played(&conn);
        assert_eq!((before["local:celeste"], before["local:hades"]), (6.0, 6.0));
        let file = export_library(&conn);
        assert!(file.contains("Celeste,Playing,6.00,2.00,4.00,Local,"), "{file}");
        import_csv_text(&mut conn, &file, today()).unwrap();
        assert_eq!(played(&conn), before);
        import_csv_text(&mut conn, &file, today()).unwrap();
        assert_eq!(played(&conn), before);
    }

    #[test]
    fn no_export_holds_a_store_secret() {
        let root = std::env::temp_dir().join(format!("moth-dataio-secrets-{}", std::process::id()));
        let data = root.join("files").join("data");
        std::fs::create_dir_all(&data).unwrap();
        let secrets = ["SECRETSTEAMKEY0123456789ABCDEF12", "gog-refresh-token-xyz", "epic-access-token-abc", "ITCHSECRETKEY0123456789abcdefgh", "xbl-secret-0123456789-abcdefghijkl"];
        std::fs::write(root.join("files").join("config.json"), format!(r#"{{"steam_api_key":"{}","steam_id":"76561198000000000"}}"#, secrets[0])).unwrap();
        crate::secrets::save(&crate::steam_setup::key_path(&data), secrets[0].as_bytes()).unwrap();
        std::fs::write(data.join("gog_auth.json"), format!(r#"{{"refresh_token":"{}"}}"#, secrets[1])).unwrap();
        std::fs::write(data.join("epic_auth.json"), format!(r#"{{"access_token":"{}"}}"#, secrets[2])).unwrap();
        for (store, secret, id) in [("itch", secrets[3], "4242"), ("xbox", secrets[4], "2533")] {
            std::fs::write(data.join(format!("{store}_auth.json")), format!(r#"{{"api_key":"{secret}","user_id":"{id}","username":"name"}}"#)).unwrap();
        }
        let mut conn = db();
        import_csv_text(&mut conn, "Name,Hours\nCeleste,4\n", today()).unwrap();
        for (store, id) in [(moth_core::stores::Store::Itch, "4242"), (moth_core::stores::Store::Xbox, "2533")] {
            crate::key_connector::link_account(&conn, store, id).unwrap();
            let games = [(store.appid("1"), repo::OwnedGame { name: format!("{} Game", store.name()), playtime_minutes: 60, installed: None })].into();
            repo::replace_owned_games(&conn, &moth_core::api_key::bucket(store, id), &games).unwrap();
        }
        for kind in [ExportKind::Backup, ExportKind::Sessions, ExportKind::Library] {
            let (text, _) = build_export(&conn, &data, kind, "t").unwrap();
            for secret in secrets {
                assert!(!text.contains(secret), "{kind:?} leaked a secret");
            }
        }
        let (backup_json, _) = build_export(&conn, &data, ExportKind::Backup, "t").unwrap();
        assert!(backup_json.contains("Xbox Game") && backup_json.contains("itch:1"), "the connector's games are in the backup, its key is not");
        std::fs::remove_dir_all(&root).ok();
    }
}
