use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use crate::sync_control::Gate;

use super::{plain_client, read_map, scrub};

pub(super) fn parse_genres(data: &Value) -> Vec<String> {
    data.get("genres")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.get("description").and_then(Value::as_str).map(String::from)).collect())
        .unwrap_or_default()
}

/// Steam's category numbers (2 Single-player, 38 Online Co-op...): the Library's Features filter.
pub(super) fn parse_categories(data: &Value) -> Vec<u64> {
    data.get("categories").and_then(Value::as_array).map(|a| a.iter().filter_map(|c| c.get("id").and_then(Value::as_u64)).collect()).unwrap_or_default()
}

/// The appids Steam lists as this game's DLC, for the release radar.
pub(super) fn parse_dlc(data: &Value) -> Vec<String> {
    data.get("dlc").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).map(|id| id.to_string()).take(MAX_DLC_PER_GAME).collect()).unwrap_or_default()
}

const MAX_DLC_PER_GAME: usize = 400;

/// The platforms Steam marks true (`windows`, `mac`, `linux`): the Library's Platform filter.
pub(super) fn parse_platforms(data: &Value) -> Vec<String> {
    data.get("platforms").and_then(Value::as_object).map(|o| o.iter().filter(|(_, on)| on.as_bool() == Some(true)).map(|(k, _)| k.clone()).collect()).unwrap_or_default()
}

pub(crate) fn extract_release_date(data: &Value) -> Option<(String, bool)> {
    let rd = data.get("release_date")?;
    let coming_soon = rd.get("coming_soon").and_then(Value::as_bool).unwrap_or(false);
    let date = rd.get("date").and_then(Value::as_str).unwrap_or("").trim().to_string();
    Some((date, coming_soon))
}

pub(crate) fn resolve_appdetails_entry(payload: &Value, appid: &str) -> Option<Value> {
    let obj = payload.as_object()?;
    let wanted: i64 = appid.parse().ok()?;
    let matched = obj.values().find(|v| v.get("data").and_then(|d| d.get("steam_appid")).and_then(Value::as_i64) == Some(wanted));
    let entry = matched.or_else(|| if obj.len() == 1 { obj.values().next() } else { None })?;
    if entry.get("success").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    Some(entry.get("data").cloned().unwrap_or(json!({})))
}

pub(crate) const STEAM_STORE: &str = "https://store.steampowered.com";
pub(crate) const APPDETAILS_PACE: Duration = Duration::from_millis(400);
pub(super) const DEFAULT_PAUSE_SECS: u64 = 3600;
pub(super) const MAX_PAUSE_SECS: u64 = 86_400;

/// Steam answered 429; the batch stops and `pause_secs` is how long to leave the endpoint alone.
#[derive(Debug)]
pub(crate) struct RateLimited {
    pub(crate) pause_secs: u64,
}

impl std::fmt::Display for RateLimited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP 429 (rate limited)")
    }
}

impl std::error::Error for RateLimited {}

pub(crate) fn retry_after_secs(headers: &reqwest::header::HeaderMap) -> u64 {
    headers.get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(DEFAULT_PAUSE_SECS).clamp(1, MAX_PAUSE_SECS)
}

/// An appdetails answer larger than this is refused: the same endpoint and the same 2 MB cap as
/// `release_check` (a big game's answer is a few hundred kB). Read at most one byte past it, so an
/// answer sent without a `Content-Length` is never held whole.
pub(super) const APPDETAILS_MAX_BYTES: u64 = 2 << 20;

fn appdetails_too_large(appid: &str) -> String {
    format!("Steam's answer for {appid} is larger than {} MB", APPDETAILS_MAX_BYTES >> 20)
}

pub(super) fn appdetails_body(reader: impl std::io::Read, appid: &str) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut body = Vec::new();
    reader.take(APPDETAILS_MAX_BYTES + 1).read_to_end(&mut body).map_err(|_| anyhow!("Steam's answer for {appid} could not be read"))?;
    if body.len() as u64 > APPDETAILS_MAX_BYTES {
        return Err(anyhow!("{}", appdetails_too_large(appid)));
    }
    Ok(body)
}

pub(crate) fn fetch_appdetails(client: &reqwest::blocking::Client, base: &str, appid: &str) -> Result<Value> {
    let resp = client.get(format!("{base}/api/appdetails")).query(&[("appids", appid), ("cc", "us"), ("l", "en")]).timeout(Duration::from_secs(15)).send().map_err(scrub)?;
    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(RateLimited { pause_secs: retry_after_secs(resp.headers()) }.into());
    }
    if !resp.status().is_success() {
        return Err(anyhow!("HTTP {}", resp.status()));
    }
    if resp.content_length().is_some_and(|n| n > APPDETAILS_MAX_BYTES) {
        return Err(anyhow!("{}", appdetails_too_large(appid)));
    }
    let body = appdetails_body(resp, appid)?;
    let payload: Value = serde_json::from_slice(&body).map_err(|e| anyhow!("Steam's answer for {appid} is not JSON: {e}"))?;
    resolve_appdetails_entry(&payload, appid).ok_or_else(|| anyhow!("appdetails lookup for {appid} did not resolve to a successful entry"))
}

/// `appdetails_failures.json`: per appid how many lookups failed in a row and the first day it is
/// asked again (1, 2, 4, then 7 days), plus `paused_until` after a 429.
fn retry_day(failures: u64, today: chrono::NaiveDate) -> String {
    (today + chrono::Duration::days(1_i64 << failures.saturating_sub(1).min(3)).min(chrono::Duration::days(7))).to_string()
}

pub(crate) fn note_failure(failures: &mut serde_json::Map<String, Value>, appid: &str, today: chrono::NaiveDate) {
    let apps = failures.entry("apps").or_insert_with(|| json!({}));
    let Some(apps) = apps.as_object_mut() else { return };
    let n = apps.get(appid).and_then(|e| e.get("failures")).and_then(Value::as_u64).unwrap_or(0) + 1;
    apps.insert(appid.to_string(), json!({"failures": n, "retry_on": retry_day(n, today)}));
}

pub(crate) fn waiting_until(failures: &serde_json::Map<String, Value>, appid: &str) -> Option<String> {
    failures.get("apps")?.get(appid)?.get("retry_on")?.as_str().map(String::from)
}

pub(crate) fn clear_failure(failures: &mut serde_json::Map<String, Value>, appid: &str) {
    if let Some(apps) = failures.get_mut("apps").and_then(Value::as_object_mut) {
        apps.remove(appid);
    }
}

pub(crate) const STEAM_PAUSED: &str = "paused_until";

pub(crate) fn paused(failures: &serde_json::Map<String, Value>, key: &str, now: chrono::DateTime<chrono::Local>) -> bool {
    failures.get(key).and_then(Value::as_str).and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).is_some_and(|t| t > now)
}

pub(crate) fn pause(failures: &mut serde_json::Map<String, Value>, key: &str, now: chrono::DateTime<chrono::Local>, secs: u64) {
    let until = now.with_timezone(&chrono::Utc) + chrono::Duration::seconds(secs as i64);
    failures.insert(key.to_string(), json!(until.to_rfc3339()));
}

pub struct AppdetailsSummary {
    pub checked: usize,
    pub failed: usize,
    pub left: usize,
}

pub(super) fn apply_appdetails_result(
    result: Result<Value>,
    today: &str,
    appid: &str,
    name: &str,
    store: &mut serde_json::Map<String, Value>,
    release_dates: &mut serde_json::Map<String, Value>,
) -> bool {
    let data = match result {
        Ok(data) => data,
        Err(e) => {
            log::warn!("genre lookup failed for {name}: {e}");
            if let Some(entry) = store.get_mut(appid).and_then(Value::as_object_mut) {
                entry.insert("type_tried".to_string(), json!(today));
            }
            return false;
        }
    };
    let game_type = data.get("type").and_then(Value::as_str).map(str::to_lowercase).unwrap_or_else(|| "unknown".to_string());
    let mut entry = json!({"genres": parse_genres(&data), "fetched_at": today, "type": game_type, "categories": parse_categories(&data), "platforms": parse_platforms(&data), "dlc": parse_dlc(&data)});
    if let Some(old) = store.get(appid) {
        for key in ["genres", "categories", "platforms", "dlc"] {
            let had = old.get(key).filter(|v| v.as_array().is_some_and(|a| !a.is_empty()));
            if let (None, Some(had)) = (data.get(key), had) {
                entry[key] = had.clone();
            }
        }
    }
    store.insert(appid.to_string(), entry);
    if let Some((date, coming_soon)) = extract_release_date(&data) {
        let mut release = json!({"date": date, "coming_soon": coming_soon, "fetched_at": today});
        if let Some(base) = moth_core::release_check::steam_fullgame(&data) {
            release["base"] = base.to_json();
        }
        if game_type == "dlc" {
            release["dlc"] = json!(true);
        }
        release_dates.insert(appid.to_string(), release);
    }
    true
}

pub(super) fn needs_genre_fetch(appid: &str, store: &serde_json::Map<String, Value>) -> bool {
    !appid.contains(':') && !store.contains_key(appid)
}

/// An entry cached before Steam's `type`, categories or platforms were kept: asked for again, but once
/// a day at most, so an app the storefront no longer answers for does not cost a call on every sync.
pub(super) fn needs_type_fetch(appid: &str, store: &serde_json::Map<String, Value>, today: &str) -> bool {
    let incomplete = |e: &Value| ["type", "categories", "platforms", "dlc"].iter().any(|k| e.get(k).is_none());
    !appid.contains(':') && store.get(appid).is_some_and(|e| incomplete(e) && e.get("type_tried").and_then(Value::as_str) != Some(today))
}

/// A release date is looked up when nothing is cached, and then once a day for as long as it is still ahead
/// (or not a date yet), because publishers move dates. One that has come out is never asked again.
pub(crate) fn needs_release_date_fetch(appid: &str, release_dates: &serde_json::Map<String, Value>, today: &str) -> bool {
    if appid.contains(':') {
        return false;
    }
    match chrono::NaiveDate::parse_from_str(today, "%Y-%m-%d") {
        Ok(t) => moth_core::release_check::due(release_dates.get(appid), t),
        Err(_) => true,
    }
}

/// Per-game genres and release date from Steam's unofficial storefront
/// appdetails endpoint. Steam-only: GOG/Epic/local ids aren't Steam appids.
/// Re-fetches an appid until both are cached, so it only ever fills gaps. A failed lookup is
/// remembered with a growing wait (`appdetails_failures.json`), requests are spaced, and a 429
/// ends the batch and leaves the endpoint alone for `Retry-After` (an hour by default).
pub fn fetch_appdetails_cache(data_dir: &Path, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>, gate: &Gate) -> Result<AppdetailsSummary> {
    fetch_appdetails_cache_at(STEAM_STORE, APPDETAILS_PACE, chrono::Local::now(), data_dir, games, limit, gate)
}

pub(super) fn fetch_appdetails_cache_at(
    base: &str,
    pace: Duration,
    now: chrono::DateTime<chrono::Local>,
    data_dir: &Path,
    games: &HashMap<String, crate::repo::OwnedGame>,
    limit: Option<usize>,
    gate: &Gate,
) -> Result<AppdetailsSummary> {
    let mut cache = AppdetailsCache::read(data_dir)?;
    let today_date = now.date_naive();
    let today = today_date.to_string();
    let mut pending = cache.pending(games, &today);
    let pending_count = pending.len();
    pending.truncate(limit.unwrap_or(usize::MAX));
    if paused(&cache.failures, STEAM_PAUSED, now) {
        pending.clear();
    } else {
        cache.failures.remove(STEAM_PAUSED);
    }

    let client = plain_client();
    let mut checked = 0;
    let mut failed = 0;
    for (i, (appid, g)) in pending.iter().enumerate() {
        if gate.check().is_err() {
            break;
        }
        if i > 0 && !pace.is_zero() {
            std::thread::sleep(pace);
        }
        let result = fetch_appdetails(&client, base, appid);
        if let Some(limited) = result.as_ref().err().and_then(|e| e.downcast_ref::<RateLimited>()) {
            log::warn!("genre lookups paused: Steam answered 429");
            pause(&mut cache.failures, STEAM_PAUSED, now, limited.pause_secs);
            break;
        }
        if cache.record(result, today_date, appid, &g.name) {
            checked += 1;
        } else {
            failed += 1;
        }
    }
    if !gate.wiping() {
        cache.write(data_dir)?;
    }
    Ok(AppdetailsSummary { checked, failed, left: pending_count - checked })
}

struct AppdetailsCache {
    genres: serde_json::Map<String, Value>,
    release_dates: serde_json::Map<String, Value>,
    failures: serde_json::Map<String, Value>,
}

impl AppdetailsCache {
    const FILES: [&'static str; 3] = ["genres.json", "release_dates.json", "appdetails_failures.json"];

    fn read(data_dir: &Path) -> Result<Self> {
        let [genres, release_dates, failures] = Self::FILES.map(|f| data_dir.join(f));
        Ok(Self { genres: read_map(&genres)?, release_dates: read_map(&release_dates)?, failures: read_map(&failures)? })
    }

    fn write(self, data_dir: &Path) -> Result<()> {
        for (file, map) in Self::FILES.into_iter().zip([self.genres, self.release_dates, self.failures]) {
            crate::json_io::write_json(&data_dir.join(file), &Value::Object(map))?;
        }
        Ok(())
    }

    fn pending<'a>(&self, games: &'a HashMap<String, crate::repo::OwnedGame>, today: &str) -> Vec<(&'a String, &'a crate::repo::OwnedGame)> {
        let mut pending: Vec<_> = games
            .iter()
            .filter(|(appid, _)| needs_genre_fetch(appid, &self.genres) || needs_release_date_fetch(appid, &self.release_dates, today) || needs_type_fetch(appid, &self.genres, today))
            .filter(|(appid, _)| waiting_until(&self.failures, appid).is_none_or(|day| day.as_str() <= today))
            .collect();
        pending.sort_by_key(|a| std::cmp::Reverse(a.1.playtime_minutes));
        pending
    }

    fn record(&mut self, result: Result<Value>, today: chrono::NaiveDate, appid: &str, name: &str) -> bool {
        let saved = apply_appdetails_result(result, &today.to_string(), appid, name, &mut self.genres, &mut self.release_dates);
        if saved {
            clear_failure(&mut self.failures, appid);
        } else {
            note_failure(&mut self.failures, appid, today);
        }
        saved
    }
}
