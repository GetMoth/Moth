use std::collections::HashMap;

use anyhow::{Context, Result};
use rusqlite::{params, Connection};

/// Every on/off Settings switch with its out-of-the-box value (v20 `SDEF`;
/// see src-tauri/README.md "Settings").
pub const SETTINGS_TOGGLES: &[(&str, bool)] = &[
    ("detect_games", true),
    ("track_other_accounts", false),
    ("auto_reports", false),
    ("start_at_login", false),
    ("auto_sync", true),
    ("allow_manual_sessions", true),
    ("sync_achievements", true),
    ("check_store_hours", true),
    ("card_housekeeping", true),
    ("backup_saves", false),
    ("check_for_updates", true),
    ("experimental_connectors", false),
    ("connector_off_gog", false),
    ("connector_off_epic", false),
    ("connector_off_playstation", false),
    ("connector_off_nintendo", false),
    ("connector_off_xboxlive", false),
    ("connector_off_ea", false),
    ("high_contrast", false),
    ("goals_and_streaks", false),
    ("notify_release_alerts", true),
    ("notify_free_nights", true),
    ("notify_store_mismatches", true),
    ("notify_times_up", false),
    ("notify_recording", true),
    ("notify_other_devices", true),
    ("offer_crash_reports", true),
    ("public_rewind_link", true),
    ("lit_by_play", true),
    ("show_covers", true),
    ("art_lookup", true),
    ("reduce_motion", false),
    ("share_hours", true),
    ("share_top", true),
    ("share_type", true),
    ("share_genres", true),
    ("share_achievements", true),
    ("share_dropped", false),
    ("device_android", true),
    ("device_ios", false),
];

/// Multi-choice Settings: key, allowed values, default.
pub const SETTINGS_VALUES: &[(&str, &[&str], &str)] = &[
    ("idle_minutes", &["15", "30", "45", "60"], "45"),
    ("screen", &["auto", "desktop", "tv"], "auto"),
    ("theme", moth_core::settings_view::THEME_IDS, "night"),
    ("text_scale", &["1", "1.12", "1.25"], "1"),
    ("effects", &["auto", "full", "balanced", "lite"], "auto"),
    ("button_prompts", &["auto", "xbox", "playstation", "deck", "switch"], "auto"),
    ("notif_permission", &["unasked", "granted", "denied"], "unasked"),
    ("prices_country", &["auto", "DE", "AT", "CH", "FR", "ES", "PT", "IT", "NL", "BE", "LU", "IE", "GB", "US", "CA", "AU", "NZ", "PL", "CZ", "SK", "HU", "RO", "BG", "HR", "SI", "RS", "GR", "TR", "SE", "NO", "DK", "FI", "EE", "LV", "LT", "UA", "JP", "KR", "BR", "MX", "AR", "CL", "IN"], "auto"),
    ("language", &["auto", "en", "de", "fr", "es", "pt", "it", "nl", "pl", "cs", "sv", "nb", "da", "fi", "tr", "ru", "uk", "sr", "ja", "ko", "zh", "ar", "he", "id", "vi", "hu", "lv", "et"], "en"),
    (moth_core::star_nudge::STATE_KEY, moth_core::star_nudge::STATES, moth_core::star_nudge::NOT_SHOWN),
];

pub fn is_settings_toggle(key: &str) -> bool {
    SETTINGS_TOGGLES.iter().any(|(k, _)| *k == key)
}

/// The out-of-the-box value of a switch; `None` for a key that is not one.
pub fn toggle_default(key: &str) -> Option<bool> {
    SETTINGS_TOGGLES.iter().find(|(k, _)| *k == key).map(|(_, d)| *d)
}

/// The out-of-the-box value of a multi-choice setting; `None` for a key that is not one.
pub fn value_default(key: &str) -> Option<&'static str> {
    SETTINGS_VALUES.iter().find(|(k, _, _)| *k == key).map(|(_, _, d)| *d)
}

/// Whether this device's off switch for an unofficial connector (`gog`, `epic`, `playstation`, `nintendo`) is on. Read straight
/// from the table, so a missing row or a store without a switch is "not off".
pub fn connector_off(conn: &Connection, store: &str) -> bool {
    crate::updates::remote_off(store) || connector_off_by_user(conn, store)
}

/// Only the person's own switch, without Moth's remote pause.
pub fn connector_off_by_user(conn: &Connection, store: &str) -> bool {
    let Some(key) = moth_core::device_settings::connector_off_key(store) else { return false };
    let Ok(user) = super::current_user(conn) else { return false };
    conn.query_row("SELECT enabled FROM settings_toggles WHERE uuid = ?1 AND key = ?2", params![user, key], |r| r.get::<_, bool>(0)).unwrap_or(false)
}

pub fn read_pairs<V: rusqlite::types::FromSql>(conn: &Connection, sql: &str, uuid: &str, table: &str) -> Result<Vec<(String, V)>> {
    let mut stmt = conn.prepare(sql)?;
    let mut out = Vec::new();
    for row in stmt.query_map(params![uuid], |r| Ok(r.get::<_, String>(0).ok().zip(r.get::<_, V>(1).ok())))? {
        match row? {
            Some(pair) => out.push(pair),
            None => log::warn!("skipping an unreadable row in {table}"),
        }
    }
    Ok(out)
}

pub fn load_settings_toggles(conn: &Connection, uuid: &str) -> Result<HashMap<String, bool>> {
    let rows: HashMap<String, bool> = read_pairs(conn, "SELECT key, enabled FROM settings_toggles WHERE uuid = ?1", uuid, "settings_toggles")?.into_iter().collect();
    Ok(SETTINGS_TOGGLES.iter().map(|(k, default)| (k.to_string(), rows.get(*k).copied().unwrap_or(*default))).collect())
}

pub fn detect_games_on(conn: &Connection) -> bool {
    super::current_user(conn).and_then(|uuid| load_settings_toggles(conn, &uuid)).ok().and_then(|t| t.get("detect_games").copied()).unwrap_or(true)
}

/// Counts switch writes made in this process, so a long-running task can tell "read the switches again"
/// without asking the database every few seconds. A hint only: the stored value is what counts.
pub static TOGGLES_WRITTEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn set_settings_toggle(conn: &Connection, uuid: &str, key: &str, enabled: bool) -> Result<()> {
    crate::db::write(conn, |conn| {
        crate::set_events::put(conn, uuid, "settings_toggles", &[key], Some(serde_json::Value::from(i64::from(enabled))))?;
        Ok::<(), anyhow::Error>(())
    })?;
    TOGGLES_WRITTEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

fn value_allowed(key: &str, allowed: &[&str], value: &str) -> bool {
    allowed.contains(&value) || (key == moth_core::star_nudge::STATE_KEY && moth_core::star_nudge::state_allowed(value))
}

pub fn setting_value_allowed(key: &str, value: &str) -> bool {
    SETTINGS_VALUES.iter().any(|(k, allowed, _)| *k == key && value_allowed(k, allowed, value))
}

pub fn load_settings_values(conn: &Connection, uuid: &str) -> Result<HashMap<String, String>> {
    let rows: HashMap<String, String> = read_pairs(conn, "SELECT key, value FROM settings_values WHERE uuid = ?1", uuid, "settings_values")?.into_iter().collect();
    Ok(SETTINGS_VALUES
        .iter()
        .map(|(k, allowed, default)| {
            let v = rows.get(*k).filter(|v| value_allowed(k, allowed, v)).cloned().unwrap_or_else(|| default.to_string());
            (k.to_string(), v)
        })
        .collect())
}

pub fn language(conn: &Connection) -> moth_core::i18n::Lang {
    let Ok(user) = super::current_user(conn) else { return Default::default() };
    load_settings_values(conn, &user).ok().and_then(|v| v.get("language").map(|c| resolve_language(c))).unwrap_or_default()
}

static DEVICE_LOCALE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The system locale as the page reports it, or the environment's on a desktop that has not reported one.
pub fn device_locale() -> Option<String> {
    DEVICE_LOCALE.lock().ok().and_then(|h| h.clone()).or_else(|| ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())))
}

static DEVICE_LANGUAGE: std::sync::Mutex<Option<moth_core::i18n::Lang>> = std::sync::Mutex::new(None);

pub fn set_device_language(locale: &str) {
    if let Ok(mut held) = DEVICE_LOCALE.lock() {
        *held = Some(locale.to_string()).filter(|l| !l.is_empty());
    }
    if let Ok(mut held) = DEVICE_LANGUAGE.lock() {
        *held = moth_core::i18n::Lang::from_code(locale);
    }
}

fn device_language() -> Option<moth_core::i18n::Lang> {
    if let Some(held) = DEVICE_LANGUAGE.lock().ok().and_then(|h| *h) {
        return Some(held);
    }
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find_map(|v| moth_core::i18n::Lang::from_code(v.split('.').next().unwrap_or("")))
}

pub fn resolve_language(setting: &str) -> moth_core::i18n::Lang {
    moth_core::i18n::resolve(setting, device_language())
}

pub fn set_settings_value(conn: &Connection, uuid: &str, key: &str, value: &str) -> Result<()> {
    let (_, allowed, _) = SETTINGS_VALUES.iter().find(|(k, _, _)| *k == key).with_context(|| format!("unknown setting: {key}"))?;
    anyhow::ensure!(value_allowed(key, allowed, value), "{key} must be one of {allowed:?}");
    crate::db::write(conn, |conn| {
        crate::set_events::put(conn, uuid, "settings_values", &[key], Some(serde_json::Value::from(value)))?;
        Ok(())
    })
}

/// The country prices are asked for: this device's pick, else the system locale's.
pub fn prices_country(conn: &Connection) -> String {
    let setting = super::current_user(conn).ok().and_then(|u| load_settings_values(conn, &u).ok()).and_then(|v| v.get("prices_country").cloned()).unwrap_or_else(|| "auto".into());
    moth_core::prices_view::resolve_country(&setting, device_locale().as_deref()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::test_support::*;
    use crate::repo::*;

    #[test]
    fn settings_toggle_round_trip() {
        let conn = mem_conn();
        let uuid = current_user(&conn).unwrap();
        set_settings_toggle(&conn, &uuid, "goals_and_streaks", true).unwrap();
        assert_eq!(load_settings_toggles(&conn, &uuid).unwrap().get("goals_and_streaks"), Some(&true));
    }

    #[test]
    fn settings_defaults_match_the_v20_prototype() {
        let conn = mem_conn();
        let uuid = current_user(&conn).unwrap();
        let toggles = load_settings_toggles(&conn, &uuid).unwrap();
        assert_eq!(toggles.len(), SETTINGS_TOGGLES.len());
        assert_eq!(toggles.get("detect_games"), Some(&true));
        assert_eq!(toggles.get("goals_and_streaks"), Some(&false));
        assert_eq!(toggles.get("share_dropped"), Some(&false));
        let values = load_settings_values(&conn, &uuid).unwrap();
        assert_eq!(values.get("idle_minutes").map(String::as_str), Some("45"));
        assert_eq!(values.get("screen").map(String::as_str), Some("auto"));
    }

    #[test]
    fn settings_values_validate_and_round_trip() {
        let conn = mem_conn();
        let uuid = current_user(&conn).unwrap();
        set_settings_value(&conn, &uuid, "text_scale", "1.25").unwrap();
        assert_eq!(load_settings_values(&conn, &uuid).unwrap().get("text_scale").map(String::as_str), Some("1.25"));
        assert!(set_settings_value(&conn, &uuid, "text_scale", "3").is_err());
        assert!(set_settings_value(&conn, &uuid, "no_such_key", "1").is_err());
    }
}
