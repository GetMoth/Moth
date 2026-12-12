use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use moth_core::stores::Store;
use moth_core::sync::{SyncPhase, SyncProgress};
use serde_json::{json, Value};

use crate::bounded;
use crate::sync_control::{Gate, Stop};

use super::{access_token, http_client, library_body, read_map, scrub, traced};

pub struct GogOwnedGame {
    pub name: String,
    pub meta: moth_core::game_kind::StoreMeta,
}

/// Owned GOG games; play time comes from `store_playtime`.
pub fn fetch_gog_library(auth: &Value, gate: &Gate) -> Result<HashMap<String, GogOwnedGame>> {
    traced("gog", "embed.gog.com/account/getFilteredProducts", HashMap::len, || gog_library_request("https://embed.gog.com", auth, gate))
}

const GOG_MAX_PAGES: i64 = 100;

pub(super) fn gog_library_request(base: &str, auth: &Value, gate: &Gate) -> Result<HashMap<String, GogOwnedGame>> {
    let access_token = access_token(auth, "gog")?;
    let client = http_client();
    let mut games: HashMap<String, GogOwnedGame> = HashMap::new();
    let mut page = 1i64;
    loop {
        gate.check().map_err(|_| anyhow!("GOG library read stopped"))?;
        let page_str = page.to_string();
        let asked = format!("{base}/account/getFilteredProducts");
        let resp = client
            .get(&asked)
            .bearer_auth(access_token)
            .query(&[("mediaType", "1"), ("page", page_str.as_str())])
            .timeout(Duration::from_secs(30))
            .send().map_err(scrub)?
            .error_for_status().map_err(scrub)?;
        let body = library_body(resp, &asked, Store::Gog)?;
        let read = moth_core::store_answer::gog_library_page(&body, page).map_err(crate::store_unreadable::from_answer)?;
        let before = games.len();
        let mut on_page = 0usize;
        for p in &read.products {
            let Some(id) = p.get("id") else { continue };
            let id_str = match id {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.clone(),
                _ => continue,
            };
            on_page += 1;
            let name = p.get("title").and_then(Value::as_str).map(String::from).unwrap_or_else(|| format!("GOG {id_str}"));
            games.insert(format!("gog:{id_str}"), GogOwnedGame { name, meta: moth_core::game_kind::gog_meta(p) });
        }
        if let Some(repeated) = moth_core::store_answer::gog_repeated_page(on_page, games.len() - before) {
            return Err(crate::store_unreadable::from_answer(repeated));
        }
        let total_pages = read.total_pages;
        if total_pages > GOG_MAX_PAGES {
            bail!("GOG's library has more than {GOG_MAX_PAGES} pages, so the reload was stopped.");
        }
        if page >= total_pages {
            break;
        }
        page += 1;
    }
    Ok(games)
}

pub(crate) fn achieved(entry: &Value) -> bool {
    entry.get("achieved").map(|v| v.as_i64() == Some(1) || v.as_bool() == Some(true)).unwrap_or(false)
}

pub(crate) fn push_history_entry(existing: &[Value], today: &str, unlocked: usize) -> Vec<Value> {
    let mut history: Vec<Value> = existing.iter().filter(|h| h.get("at").and_then(Value::as_str) != Some(today)).cloned().collect();
    history.push(json!({"at": today, "unlocked": unlocked}));
    history
}

#[derive(Debug, PartialEq, Eq)]
enum GogAchievementCall {
    Recorded,
    Failed,
    RateLimited,
}

fn record_gog_achievement(client: &reqwest::blocking::Client, base: &str, access_token: &str, user_id: &str, appid: &str, today: &str, store: &mut serde_json::Map<String, Value>) -> GogAchievementCall {
    use GogAchievementCall::{Failed, RateLimited, Recorded};
    let gid = appid.split(':').nth(1).unwrap_or_default();
    let resp = match client.get(format!("{base}/clients/{gid}/users/{user_id}/achievements")).bearer_auth(access_token).timeout(Duration::from_secs(15)).send() {
        Ok(resp) => resp,
        Err(e) => {
            log::warn!("GOG achievements request failed for {appid}: {}", moth_core::diag_log::value(&e.without_url().to_string()));
            return Failed;
        }
    };
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        note_gog_none(store, appid, today);
        return Recorded;
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return RateLimited;
    }
    if !status.is_success() {
        log::warn!("GOG achievements for {appid} answered {status}");
        return Failed;
    }
    let payload = match bounded::json::<Value>(resp, bounded::ANSWER) {
        Ok(payload) => payload,
        Err(e) => {
            log::warn!("GOG achievements answer for {appid} could not be read: {}", moth_core::diag_log::value(&format!("{e:#}")));
            return Failed;
        }
    };
    let Some(items) = payload.get("items").and_then(Value::as_array) else {
        log::warn!("GOG achievements answer for {appid} has no item list");
        return Failed;
    };
    if items.is_empty() {
        note_gog_none(store, appid, today);
        return Recorded;
    }
    let unlocked = items.iter().filter(|a| a.get("date_unlocked").map(|v| !v.is_null()).unwrap_or(false)).count();
    let existing_history = store.get(appid).and_then(|s| s.get("history")).and_then(Value::as_array).cloned().unwrap_or_default();
    let history = push_history_entry(&existing_history, today, unlocked);
    store.insert(appid.to_string(), json!({"unlocked": unlocked, "total": items.len(), "fetched_at": today, "history": history}));
    Recorded
}

/// GOG says the game has no achievements (404 or an empty list). A game with stored counts keeps
/// them, and their history, the first time and loses them only when the next fetch agrees, like
/// Steam's `none_seen`; a game never seen with any is settled for the day. A failed request
/// (429, 5xx, 401) never reaches here and changes nothing.
fn note_gog_none(store: &mut serde_json::Map<String, Value>, appid: &str, today: &str) {
    let has_data = |e: &Value| e.get("total").is_some_and(|t| !t.is_null());
    if let Some(entry) = store.get_mut(appid).filter(|e| has_data(e)).and_then(Value::as_object_mut) {
        if entry.get("none_seen").and_then(Value::as_u64).unwrap_or(0) == 0 {
            entry.insert("none_seen".to_string(), json!(1));
            return;
        }
    }
    store.insert(appid.to_string(), json!({"unlocked": null, "total": null, "fetched_at": today}));
}

/// Same cache/limit/history pattern as fetch_achievements, a different
/// endpoint. gog_appids: appids already namespaced "gog:<id>".
pub fn fetch_gog_achievements(data_dir: &Path, auth: &Value, gog_appids: &[String], limit: Option<usize>, gate: &Gate, progress: &dyn Fn(SyncProgress)) -> Result<(usize, Option<Stop>)> {
    fetch_gog_achievements_at("https://gameplay.gog.com", Duration::from_millis(250), data_dir, auth, gog_appids, limit, gate, progress)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn fetch_gog_achievements_at(base: &str, pace: Duration, data_dir: &Path, auth: &Value, gog_appids: &[String], limit: Option<usize>, gate: &Gate, progress: &dyn Fn(SyncProgress)) -> Result<(usize, Option<Stop>)> {
    let path = data_dir.join("achievements.json");
    let mut store = read_map(&path)?;
    let access_token = access_token(auth, "gog")?;
    let user_id = match auth.get("user_id") {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => {
            log::warn!("GOG achievements skipped: the sign-in has no user id");
            return Ok((0, None));
        }
    };
    let user_id = user_id.as_str();
    let today = chrono::Local::now().date_naive().to_string();

    let mut pending: Vec<&String> = gog_appids.iter().filter(|appid| store.get(appid.as_str()).and_then(|s| s.get("fetched_at")).and_then(Value::as_str) != Some(today.as_str())).collect();
    pending.truncate(limit.unwrap_or(usize::MAX));

    let client = http_client();
    let mut checked = 0;
    let mut stop = None;
    let mut failures_in_a_row = 0u32;
    for (i, appid) in pending.iter().enumerate() {
        if let Err(s) = gate.check() {
            stop = Some(s);
            break;
        }
        if i > 0 {
            std::thread::sleep(pace);
        }
        match record_gog_achievement(&client, base, access_token, user_id, appid, &today, &mut store) {
            GogAchievementCall::Recorded => {
                checked += 1;
                failures_in_a_row = 0;
            }
            GogAchievementCall::Failed => {
                failures_in_a_row += 1;
                if failures_in_a_row >= crate::steam_stats::MAX_FAILURES_IN_A_ROW {
                    log::warn!("GOG achievements stopped after {failures_in_a_row} failures in a row; the rest are read next sync");
                    break;
                }
            }
            GogAchievementCall::RateLimited => {
                log::warn!("GOG achievements stopped: GOG answered 429; the rest are read next sync");
                break;
            }
        }
        progress(moth_core::sync::progress("gog", SyncPhase::Achievements, i as u32 + 1, pending.len() as u32));
    }

    if stop != Some(Stop::Wiping) {
        crate::json_io::write_json(&path, &Value::Object(store))?;
    }
    Ok((checked, stop))
}
