use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use serde_json::Value;

use crate::json_io::{read_derived, read_json, write_json};

pub fn read_achievements(data_dir: &Path) -> Result<HashMap<String, Value>> {
    read_derived(&data_dir.join("achievements.json"), "achievements", |doc| doc.as_object().map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default())
}

pub fn read_genres(data_dir: &Path) -> Result<HashMap<String, Vec<String>>> {
    read_derived(&data_dir.join("genres.json"), "genres", |doc| {
    let Some(obj) = doc.as_object() else { return HashMap::new() };
    obj
        .iter()
        .map(|(appid, entry)| {
            let genres = entry
                .get("genres")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|g| g.as_str().map(String::from)).collect())
                .unwrap_or_default();
            (appid.clone(), genres)
        })
        .collect()
    })
}

/// Steam's `appdetails.type` per appid, for entries cached since it was kept.
pub fn read_steam_types(data_dir: &Path) -> Result<HashMap<String, String>> {
    read_derived(&data_dir.join("genres.json"), "steam_types", |doc| {
        let Some(obj) = doc.as_object() else { return HashMap::new() };
        obj.iter().filter_map(|(appid, entry)| Some((appid.clone(), entry.get("type")?.as_str()?.to_string()))).collect()
    })
}

pub use moth_core::game_rows::StoreDetails;

pub fn read_store_details(data_dir: &Path) -> Result<HashMap<String, StoreDetails>> {
    read_derived(&data_dir.join("genres.json"), "store_details", |doc| {
    let Some(obj) = doc.as_object() else { return HashMap::new() };
    obj
        .iter()
        .map(|(appid, entry)| {
            let categories = entry.get("categories").and_then(Value::as_array).map(|a| a.iter().filter_map(|c| c.as_u64().and_then(|n| u32::try_from(n).ok())).collect()).unwrap_or_default();
            let platforms = entry.get("platforms").and_then(Value::as_array).map(|a| a.iter().filter_map(|p| p.as_str().map(String::from)).collect()).unwrap_or_default();
            (appid.clone(), StoreDetails { categories, platforms })
        })
        .collect()
    })
}

pub use moth_core::game_rows::ReleaseDateEntry;

pub fn read_release_dates(data_dir: &Path) -> Result<HashMap<String, ReleaseDateEntry>> {
    read_derived(&data_dir.join("release_dates.json"), "release_dates", |doc| {
        let Some(obj) = doc.as_object() else { return HashMap::new() };
        obj.iter()
            .filter_map(|(appid, entry)| {
                let date = entry.get("date").and_then(Value::as_str)?.to_string();
                let coming_soon = entry.get("coming_soon").and_then(Value::as_bool).unwrap_or(false);
                Some((appid.clone(), ReleaseDateEntry { date, coming_soon }))
            })
            .collect()
    })
}

#[derive(Debug)]
pub struct WatchStatus {
    pub updated_at: String,
    pub pid: i64,
    pub open_sessions: Vec<(String, String)>,
    /// The last time a running watcher actually looked; a failure note carries it forward, so it never moves during an outage.
    pub observed_at: Option<String>,
}

pub fn read_watch_status(data_dir: &Path) -> Result<Option<WatchStatus>> {
    let doc = read_json(&data_dir.join("watch_status.json"))?;
    let Some(obj) = doc.as_object() else { return Ok(None) };
    let Some(updated_at) = obj.get("updated_at").and_then(Value::as_str) else { return Ok(None) };
    let pid = obj.get("pid").and_then(Value::as_i64).unwrap_or(0);
    let open_sessions = obj
        .get("open_sessions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    let appid = s.get("appid")?.as_str()?.to_string();
                    let start = s.get("start")?.as_str()?.to_string();
                    Some((appid, start))
                })
                .collect()
        })
        .unwrap_or_default();
    let observed_at = match obj.get("last_ok_heartbeat") {
        Some(v) => v.as_str().map(String::from),
        None if obj.contains_key("error") => None,
        None => Some(updated_at.to_string()),
    };
    Ok(Some(WatchStatus { updated_at: updated_at.to_string(), pid, open_sessions, observed_at }))
}

pub fn read_game_roots(repo_root: &Path) -> Result<Vec<String>> {
    let doc = read_json(&crate::paths::config_path(repo_root))?;
    Ok(doc
        .get("game_roots")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default())
}

pub fn read_epic_wine_prefix(repo_root: &Path) -> Result<Option<String>> {
    let doc = read_json(&crate::paths::config_path(repo_root))?;
    Ok(doc.get("epic_wine_prefix").and_then(Value::as_str).map(String::from))
}

pub fn write_watch_status(data_dir: &Path, updated_at: &str, pid: u32, open_sessions: &[(String, String)]) -> Result<()> {
    let doc = serde_json::json!({
        "updated_at": updated_at,
        "pid": pid,
        "open_sessions": open_sessions.iter().map(|(appid, start)| serde_json::json!({"appid": appid, "start": start})).collect::<Vec<_>>(),
    });
    write_json(&data_dir.join("watch_status.json"), &doc)
}

/// The status file when the watcher has stopped on an error: no open sessions, and why.
pub fn write_watch_failure(data_dir: &Path, updated_at: &str, pid: u32, error: &str) -> Result<()> {
    let observed = read_watch_status(data_dir).ok().flatten().and_then(|w| w.observed_at);
    let doc = serde_json::json!({"updated_at": updated_at, "pid": pid, "open_sessions": [], "error": error, "last_ok_heartbeat": observed});
    write_json(&data_dir.join("watch_status.json"), &doc)
}

/// The error the watcher recorded when it last stopped, if the file says so.
pub fn read_watch_error(data_dir: &Path) -> Result<Option<String>> {
    let doc = read_json(&data_dir.join("watch_status.json"))?;
    Ok(doc.get("error").and_then(Value::as_str).map(String::from))
}
