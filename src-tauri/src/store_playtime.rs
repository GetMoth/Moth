//! GOG's and Epic's lifetime play time per game, fetched on the library step and stored in
//! `owned_games.playtime_minutes` like Steam's `playtime_forever`. Parsing is `moth_core::store_playtime`.
//! A failed call never fails the library: the games keep the minutes the last good sync saw.
//! See src-tauri/README.md "GOG and Epic play time".

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use moth_core::store_playtime::{epic_playtime, gog_from_games, gog_game_minutes, gog_playtime, Playtime};
use moth_core::stores::Store;
use serde_json::Value;

use crate::fetch::{http_client, scrub, EpicEndpoints};
use crate::repo::OwnedGame;
use crate::sync_control::Gate;

pub const LOG_NAME: &str = "sync.log";
const LOG_CAP: u64 = 128 * 1024;
const GOG_FALLBACK_CAP: usize = 300;

pub struct GogEndpoints {
    pub gameplay: String,
    /// Wait between the per-game calls of the fallback.
    pub pace: Duration,
}

impl GogEndpoints {
    pub fn production() -> Self {
        Self { gameplay: "https://gameplay.gog.com".to_string(), pace: Duration::from_millis(250) }
    }
}

fn url(base: &str, segments: &[&str]) -> Result<reqwest::Url, String> {
    let mut url = reqwest::Url::parse(base).map_err(|_| "the play time address is not valid".to_string())?;
    url.path_segments_mut().map_err(|_| "the play time address is not valid".to_string())?.pop_if_empty().extend(segments);
    Ok(url)
}

/// The status and, for a 2xx answer, its JSON body. Errors carry no address.
fn get(client: &reqwest::blocking::Client, url: reqwest::Url, token: &str) -> Result<(u16, Option<Value>), String> {
    let resp = client.get(url).bearer_auth(token).timeout(Duration::from_secs(30)).send().map_err(|e| scrub(e).to_string())?;
    let status = resp.status();
    if !status.is_success() {
        return Ok((status.as_u16(), None));
    }
    let body = crate::bounded::json::<Value>(resp, crate::bounded::LIBRARY).map_err(|e| match e {
        crate::bounded::Refused::TooLarge(_) => e.to_string(),
        _ => "the answer was not JSON".to_string(),
    })?;
    Ok((status.as_u16(), Some(body)))
}

fn text(auth: &Value, key: &str) -> Option<String> {
    match auth.get(key)? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Epic: `appNames` is appName to catalogItemId from the library records.
pub fn epic(ep: &EpicEndpoints, auth: &Value, app_names: &HashMap<String, String>) -> Result<Playtime, String> {
    let token = auth.get("access_token").and_then(Value::as_str).ok_or("no access token")?;
    let account = text(auth, "account_id").ok_or("the sign-in has no account id")?;
    let address = url(&ep.library, &["library", "api", "public", "playtime", "account", &account, "all"])?;
    match get(&http_client(), address, token)? {
        (_, Some(body)) => epic_playtime(&body, &account, app_names),
        (status, None) => Err(format!("HTTP {status}")),
    }
}

/// GOG: the bulk list, or on a 404 one call per game. A 401/403 anywhere is a failure of the lot.
pub fn gog(ep: &GogEndpoints, auth: &Value, owned: &HashSet<String>, gate: &Gate) -> Result<Playtime, String> {
    let token = auth.get("access_token").and_then(Value::as_str).ok_or("no access token")?;
    let user = text(auth, "user_id").ok_or("the sign-in has no user id")?;
    let client = http_client();
    match get(&client, url(&ep.gameplay, &["users", &user, "sessions"])?, token)? {
        (_, Some(body)) => gog_playtime(&body, owned),
        (404, None) => gog_per_game(&client, ep, token, &user, owned, gate),
        (status, None) => Err(format!("HTTP {status}")),
    }
}

fn gog_per_game(client: &reqwest::blocking::Client, ep: &GogEndpoints, token: &str, user: &str, owned: &HashSet<String>, gate: &Gate) -> Result<Playtime, String> {
    if owned.len() > GOG_FALLBACK_CAP {
        return Err(format!("no bulk answer and more than {GOG_FALLBACK_CAP} games for one call each"));
    }
    let mut ids: Vec<&String> = owned.iter().collect();
    ids.sort();
    let mut answers = Vec::new();
    for (i, appid) in ids.into_iter().enumerate() {
        gate.check().map_err(|_| "stopped".to_string())?;
        if i > 0 {
            std::thread::sleep(ep.pace);
        }
        let game = moth_core::stores::external_id(appid);
        match get(client, url(&ep.gameplay, &["games", game, "users", user, "sessions"])?, token)? {
            (_, Some(body)) => answers.extend(gog_game_minutes(&body).map(|m| (appid.clone(), m))),
            (404, None) => {}
            (status, None) => return Err(format!("HTTP {status}")),
        }
    }
    Ok(gog_from_games(&answers))
}

fn log(logs_dir: &Path, store: Store, line: &str) {
    append_line(logs_dir, &format!("{} {line}", store.id()));
}

pub fn append_line(logs_dir: &Path, line: &str) {
    crate::watch_log::append_capped(logs_dir, LOG_NAME, LOG_CAP, line);
}

/// Writes the fetched minutes into `games`. A game the answer reports takes the reported minutes,
/// even when lower (the store corrected them); a game the answer lacks (an empty or partial answer, a
/// skipped 404) keeps the minutes `previous` held, and after a failed call every game does. A game
/// new to Moth that the answer lacks has none. Logs counts only. Returns the games the answer reported, the
/// only ones whose minutes are a reading (the rest are carried, and a snapshot lists them as unmeasured).
pub fn settle(store: Store, result: Result<Playtime, String>, games: &mut HashMap<String, OwnedGame>, previous: &HashMap<String, OwnedGame>, logs_dir: &Path) -> std::collections::HashSet<String> {
    let mut answered = false;
    let minutes = match result {
        Ok(p) => {
            answered = true;
            log(logs_dir, store, &p.report.log_line(store));
            p.minutes
        }
        Err(why) => {
            log(logs_dir, store, &format!("playtime: no baseline ({}); kept last known minutes", moth_core::sync::short_reason(&why)));
            HashMap::new()
        }
    };
    let (mut kept, mut lowered) = (0, 0);
    let mut reported_ids = std::collections::HashSet::new();
    for (appid, game) in games.iter_mut().filter(|(a, _)| Store::of(a) == store) {
        let last = previous.get(appid).map_or(0, |g| g.playtime_minutes);
        match minutes.get(appid) {
            Some(&reported) => {
                if reported < last {
                    lowered += 1;
                }
                game.playtime_minutes = reported;
                reported_ids.insert(appid.clone());
            }
            None => {
                if last > 0 {
                    kept += 1;
                }
                game.playtime_minutes = last;
            }
        }
    }
    if answered && (kept > 0 || lowered > 0) {
        log(logs_dir, store, &format!("playtime: {kept} games kept their last known minutes (missing from the answer), {lowered} lowered"));
    }
    reported_ids
}

#[cfg(test)]
mod tests;
