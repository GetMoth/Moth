//! Notification permission in context. Moth records whether it has asked and
//! what the system answered in `settings_values.notif_permission`; the real
//! permission call goes through the notification plugin's Rust API. On desktop
//! the plugin always reports "granted" (there is nothing to ask), so a denial
//! can only come from a platform that says no; Moth's own question still
//! comes first so the first reminder explains itself.

use crate::ipc::IpcResult;
use anyhow::Result;
use rusqlite::Connection;
use tauri::State;
use tauri_plugin_notification::{NotificationExt, PermissionState as Plugin};

use moth_core::i18n::tr;
use moth_core::permission::{self, AskReason, PermissionAnswer, PermissionState, PermissionView};

use crate::commands::AppState;
use crate::repo;

const KEY: &str = "notif_permission";

pub fn stored(conn: &Connection) -> Result<PermissionState> {
    let user = repo::current_user(conn)?;
    Ok(repo::load_settings_values(conn, &user)?.get(KEY).map_or(PermissionState::Unasked, |v| PermissionState::parse(v)))
}

pub fn save(conn: &Connection, state: PermissionState) -> Result<()> {
    repo::set_settings_value(conn, &repo::current_user(conn)?, KEY, state.as_str())
}

/// A system "denied" always wins; otherwise what Moth recorded.
pub fn merge(stored: PermissionState, system: &Plugin) -> PermissionState {
    if matches!(system, Plugin::Denied) {
        PermissionState::Denied
    } else if stored == PermissionState::Denied || (stored == PermissionState::Granted && matches!(system, Plugin::Prompt | Plugin::PromptWithRationale)) {
        PermissionState::Unasked
    } else {
        stored
    }
}

pub fn current(app: &tauri::AppHandle, conn: &Connection) -> Result<PermissionState> {
    let system = app.notification().permission_state()?;
    Ok(merge(stored(conn)?, &system))
}

/// What a permission ask is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[cfg_attr(test, derive(serde::Serialize, ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AskKind {
    Release,
    Night,
    Settings,
}

fn reason(conn: &Connection, data_dir: &std::path::Path, kind: AskKind, appid: Option<&str>, day: Option<&str>) -> Result<AskReason, String> {
    let name_of = |appid: Option<&str>| -> Result<String, String> {
        let appid = appid.ok_or_else(|| tr(repo::language(conn), "This reminder needs a game."))?;
        let world = crate::library::World::shared(conn, data_dir).map_err(|e| e.to_string())?;
        world.card(appid).map(|c| c.name.clone()).ok_or_else(|| tr(repo::language(conn), "That game isn't in your Library."))
    };
    match kind {
        AskKind::Release => Ok(AskReason::Release { game: name_of(appid)? }),
        AskKind::Night => {
            let date = chrono::NaiveDate::parse_from_str(day.unwrap_or(""), "%Y-%m-%d").map_err(|_| tr(repo::language(conn), "That isn't a valid date."))?;
            let year = chrono::Datelike::year(&chrono::Local::now().date_naive());
            Ok(AskReason::Night { game: name_of(appid)?, day: moth_core::i18n::day_label_dow(repo::language(conn), date, year) })
        }
        AskKind::Settings => Ok(AskReason::Settings),
    }
}

pub fn ask_view(conn: &Connection, data_dir: &std::path::Path, state: PermissionState, kind: AskKind, appid: Option<&str>, day: Option<&str>) -> Result<PermissionView, String> {
    let lang = repo::language(conn);
    Ok(permission::view(lang, state, &reason(conn, data_dir, kind, appid, day)?))
}

/// `kind` is `release`, `night` or `settings`; `appid` and `day` (ISO) are the request's game and night.
#[tauri::command(async)]
pub fn get_permission_view(app: tauri::AppHandle, state: State<AppState>, kind: AskKind, appid: Option<String>, day: Option<String>) -> IpcResult<PermissionView> {
    let conn = state.open()?;
    let now = current(&app, &conn).map_err(|e| e.to_string())?;
    Ok(ask_view(&conn, &state.data_dir, now, kind, appid.as_deref(), day.as_deref())?)
}

/// "Allow": asks the system through the plugin and records the answer. Off the main thread: on a phone
/// the system dialog answers through that thread.
#[tauri::command(async)]
pub fn answer_notification_permission(app: tauri::AppHandle, state: State<AppState>) -> IpcResult<PermissionAnswer> {
    let conn = state.open()?;
    let granted = app.notification().request_permission().map_err(|e| e.to_string())?;
    let result = if matches!(granted, Plugin::Granted) { PermissionState::Granted } else { PermissionState::Denied };
    save(&conn, result).map_err(|e| e.to_string())?;
    Ok(permission::answer(repo::language(&conn), result))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    #[test]
    fn the_answer_is_remembered_and_unasked_is_the_default() {
        let c = conn();
        assert_eq!(stored(&c).unwrap(), PermissionState::Unasked);
        save(&c, PermissionState::Granted).unwrap();
        assert_eq!(stored(&c).unwrap(), PermissionState::Granted);
        save(&c, PermissionState::Denied).unwrap();
        assert_eq!(stored(&c).unwrap(), PermissionState::Denied);
    }

    #[test]
    fn a_system_denial_wins_and_a_lifted_one_asks_again() {
        assert_eq!(merge(PermissionState::Granted, &Plugin::Denied), PermissionState::Denied);
        assert_eq!(merge(PermissionState::Unasked, &Plugin::Granted), PermissionState::Unasked);
        assert_eq!(merge(PermissionState::Granted, &Plugin::Granted), PermissionState::Granted);
        assert_eq!(merge(PermissionState::Denied, &Plugin::Granted), PermissionState::Unasked);
    }

    #[test]
    fn the_ask_names_the_game_and_refuses_unknown_requests() {
        let c = conn();
        let dir = std::env::temp_dir();
        let v = ask_view(&c, &dir, PermissionState::Unasked, AskKind::Settings, None, None).unwrap();
        assert!(v.should_ask && v.note.starts_with("At most one a day."));
        assert!(ask_view(&c, &dir, PermissionState::Unasked, AskKind::Release, Some("nope"), None).is_err());
        assert!(ask_view(&c, &dir, PermissionState::Unasked, AskKind::Release, None, None).is_err());
        assert!(ask_view(&c, &dir, PermissionState::Unasked, AskKind::Night, Some("x"), Some("not-a-day")).is_err());
        assert!(serde_json::from_value::<AskKind>(serde_json::json!("weird")).is_err());
    }

    #[test]
    fn the_german_reminder_ask_says_am_once() {
        let c = conn();
        c.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'Tunic')", []).unwrap();
        repo::set_settings_value(&c, &repo::current_user(&c).unwrap(), "language", "de").unwrap();
        let v = ask_view(&c, &std::env::temp_dir(), PermissionState::Unasked, AskKind::Night, Some("local:a"), Some("2026-12-14")).unwrap();
        assert!(v.why.starts_with("Damit Moth dich an Tunic am ") && v.why.ends_with(" erinnern kann."), "{}", v.why);
        assert_eq!(v.why.split_whitespace().filter(|w| *w == "am").count(), 1, "{}", v.why);
    }
}
