//! A synced setting (weekly hours, the switches that travel) that another device changed here. The newest change wins everywhere, so Moth applies it and writes it down with an Undo that records the old value as a newer change.

use anyhow::Result;
use chrono::Utc;
use moth_core::choices::ChoiceKind;
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::choice_questions;
use crate::{repo, set_events};

const HOURS: &str = "hours_per_week";

fn shown(table: &str, value: &Value) -> String {
    if table == "settings_toggles" {
        return if value.as_i64().unwrap_or(0) == 0 && value.as_bool() != Some(true) { "off" } else { "on" }.to_string();
    }
    value.as_f64().map_or_else(|| value.to_string(), |h| format!("{h} h"))
}

fn label(table: &str, parts: &[String]) -> Option<String> {
    match (table, parts) {
        ("prefs_scalar", [column]) if column == HOURS => Some("weekly hours".to_string()),
        ("settings_toggles", [name]) => Some(name.replace('_', " ")),
        _ => None,
    }
}

fn default_of(table: &str, parts: &[String]) -> Option<Value> {
    match (table, parts) {
        ("prefs_scalar", [column]) if column == HOURS => Some(Value::from(crate::prefs::Prefs::default().hours_per_week)),
        ("settings_toggles", [name]) => repo::toggle_default(name).map(|d| Value::from(i64::from(d))),
        _ => None,
    }
}

pub fn note(conn: &Connection, table: &str, parts: &[String], before: Option<&Value>, after: &Value) -> Result<()> {
    let (Some(before), Some(label)) = (before, label(table, parts)) else { return Ok(()) };
    if before == after || default_of(table, parts).as_ref() == Some(before) {
        return Ok(());
    }
    let text = format!("Another device changed {label} from {} to {}.", shown(table, before), shown(table, after));
    let undo = json!({"table": table, "parts": parts, "before": before});
    choice_questions::journal(conn, ChoiceKind::SyncConflict, &text, Some(&undo), Utc::now())
}

fn undo_local_row(conn: &Connection, table: &str, payload: &Value) -> Result<()> {
    if !["exe_paths", "launch_configs", "game_dirs"].contains(&table) {
        return Ok(());
    }
    let (Some(appid), Some(row)) = (payload["appid"].as_str(), payload["row"].as_object()) else { return Ok(()) };
    if table == "launch_configs" {
        crate::choice_questions::withdraw(conn, &format!("{}:{appid}", moth_core::choices::ChoiceKind::ProtonKeep.key()))?;
    }
    let mut info = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns: Vec<String> = info.query_map([], |r| r.get(1))?.collect::<rusqlite::Result<_>>()?;
    let mut names = vec!["appid".to_string()];
    let mut values: Vec<rusqlite::types::Value> = vec![appid.to_string().into()];
    for (name, value) in row.iter().filter(|(n, _)| columns.contains(n) && n.as_str() != "appid") {
        names.push(name.clone());
        values.push(match value {
            Value::String(s) => s.clone().into(),
            Value::Number(n) if n.is_i64() => n.as_i64().unwrap_or_default().into(),
            Value::Number(n) => n.as_f64().unwrap_or_default().into(),
            _ => rusqlite::types::Value::Null,
        });
    }
    let marks = (1..=names.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
    conn.execute(&format!("INSERT OR REPLACE INTO {table} ({}) VALUES ({marks})", names.join(", ")), rusqlite::params_from_iter(values))?;
    Ok(())
}

pub fn undo(conn: &Connection, payload: &Value) -> Result<()> {
    if let (Some(appid), Some(canonical)) = (payload["identity"]["appid"].as_str(), payload["identity"]["canonical"].as_str()) {
        if repo::load_identities(conn)?.get(canonical).is_some_and(|c| c == appid) {
            set_events::put_identity(conn, canonical, None)?;
        }
        set_events::put_identity(conn, appid, None)?;
        let merged = payload["identity"]["merged"].as_bool();
        set_events::put_identity_as(conn, appid, Some(canonical), merged)?;
        if merged == Some(true) {
            crate::merge::fold_restored(conn, appid, canonical)?;
        }
        return Ok(());
    }
    if let Some(table) = payload["local_table"].as_str() {
        return undo_local_row(conn, table, payload);
    }
    let table = payload["table"].as_str().unwrap_or_default();
    let Some(synced) = set_events::synced_table_name(table) else { return Ok(()) };
    let parts: Vec<String> = payload["parts"].as_array().map(|a| a.iter().filter_map(|p| p.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    set_events::put(conn, &repo::current_user(conn)?, synced, &refs, Some(payload["before"].clone()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn hours(c: &Connection) -> f64 {
        c.query_row("SELECT hours_per_week FROM prefs LIMIT 1", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_remote_change_to_the_weekly_hours_is_journalled_and_undo_writes_the_old_value_back() {
        let c = conn();
        let uuid = repo::current_user(&c).unwrap();
        set_events::put(&c, &uuid, "prefs_scalar", &["hours_per_week"], Some(json!(9))).unwrap();
        note(&c, "prefs_scalar", &["hours_per_week".to_string()], Some(&json!(9)), &json!(14)).unwrap();
        let view = choice_questions::view(&c, Utc::now()).unwrap();
        assert_eq!(view.decided.len(), 1);
        assert_eq!(view.decided[0].text, "Another device changed weekly hours from 9 h to 14 h.");
        set_events::put(&c, &uuid, "prefs_scalar", &["hours_per_week"], Some(json!(14))).unwrap();
        let (kind, payload) = choice_questions::take_undo(&c, view.decided[0].id.parse().unwrap()).unwrap();
        assert_eq!(kind, ChoiceKind::SyncConflict);
        undo(&c, &payload).unwrap();
        assert_eq!(hours(&c), 9.0);
    }

    #[test]
    fn a_default_or_unchanged_value_and_an_unlisted_setting_write_nothing() {
        let c = conn();
        let d = Value::from(crate::prefs::Prefs::default().hours_per_week);
        note(&c, "prefs_scalar", &["hours_per_week".to_string()], Some(&d), &json!(14)).unwrap();
        note(&c, "prefs_scalar", &["hours_per_week".to_string()], Some(&json!(9)), &json!(9)).unwrap();
        note(&c, "prefs_scalar", &["goal".to_string()], Some(&json!("a")), &json!("b")).unwrap();
        note(&c, "prefs_scalar", &["hours_per_week".to_string()], None, &json!(14)).unwrap();
        assert!(choice_questions::view(&c, Utc::now()).unwrap().decided.is_empty());
    }
}
