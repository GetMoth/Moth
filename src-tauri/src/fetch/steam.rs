use std::time::Duration;

use anyhow::{anyhow, Result};
use moth_core::stores::Store;
use serde_json::Value;

use crate::bounded;

use super::{library_body, plain_client, scrub, traced};

pub use moth_core::store_answer::SteamOwnedGame;
use moth_core::store_answer::SteamOwned;

/// Owned games with playtime -- the one integration that is officially
/// supported. `None` games in the response usually means the account's
/// game details are set to private, which Steam honours even for its own
/// API key.
pub fn fetch_owned_games(api_key: &str, steam_id: &str) -> Result<Vec<SteamOwnedGame>> {
    fetch_owned_games_from(OWNED_GAMES_URL, api_key, steam_id)
}

const OWNED_GAMES_URL: &str = "https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/";

pub(crate) fn fetch_owned_games_from(url: &str, api_key: &str, steam_id: &str) -> Result<Vec<SteamOwnedGame>> {
    traced("steam", "api.steampowered.com/IPlayerService/GetOwnedGames/v1", Vec::len, || owned_games_request(url, api_key, steam_id))
}

fn owned_games_request(url: &str, api_key: &str, steam_id: &str) -> Result<Vec<SteamOwnedGame>> {
    let client = plain_client();
    let resp = client
        .get(url)
        .query(&[
            (moth_core::steam_qr::credential_param(api_key), api_key),
            ("steamid", steam_id),
            ("include_appinfo", "1"),
            ("include_played_free_games", "1"),
            ("format", "json"),
        ])
        .timeout(std::time::Duration::from_secs(30))
        .send().map_err(scrub)?
        .error_for_status().map_err(scrub)?;
    let body = library_body(resp, url, Store::Steam)?;
    match moth_core::store_answer::steam_owned_games(&body).map_err(crate::store_unreadable::from_answer)? {
        SteamOwned::Games(games) => Ok(games),
        SteamOwned::Private => Err(anyhow!(moth_core::steam_public::PRIVATE_ERROR)),
    }
}

/// Fills display_name/avatar on the SQLite profiles row (fetch-once, like
/// genres/art) via Steam's official GetPlayerSummaries. Identity on the
/// card, not a profile system.
pub fn fetch_profile(conn: &rusqlite::Connection, base: &str, api_key: &str, steam_id: &str) -> Result<Option<String>> {
    let profile = crate::repo::load_profile(conn)?;
    if profile.display_name.is_some() {
        return Ok(None);
    }
    let client = plain_client();
    let resp = client
        .get(format!("{base}/ISteamUser/GetPlayerSummaries/v2/"))
        .query(&[(moth_core::steam_qr::credential_param(api_key), api_key), ("steamids", steam_id)])
        .timeout(Duration::from_secs(30))
        .send().map_err(scrub)?
        .error_for_status().map_err(scrub)?;
    let payload: Value = bounded::json(resp, bounded::ANSWER)?;
    let players = payload.get("response").and_then(|r| r.get("players")).and_then(Value::as_array).cloned().unwrap_or_default();
    let Some(player) = players.first() else { return Ok(None) };
    let display_name = player.get("personaname").and_then(Value::as_str).map(String::from);
    let avatar = player.get("avatarfull").and_then(Value::as_str).map(String::from);
    crate::repo::update_profile_identity(conn, &profile.uuid, display_name.as_deref(), avatar.as_deref())?;
    Ok(display_name)
}
