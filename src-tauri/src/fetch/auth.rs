use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use serde_json::Value;

use crate::bounded;

use super::{scrub, token_client};

pub(super) const GOG_CLIENT_ID: &str = "46899977096215655";
pub(super) const GOG_CLIENT_SECRET: &str = "9d85c43b1482497dbbce61f6e4aa173a433796eeae2ca8c5f6129f2dc4de46d9";
const EPIC_CLIENT_ID: &str = "34a02cf8f4414e29b15921876da36f9a";
const EPIC_CLIENT_SECRET: &str = "daafbccc737745039dffe53d94fc76cf";

#[cfg(test)]
pub(super) fn read_saved_auth(path: &Path) -> Result<Value> {
    let bytes = crate::secrets::load(path)?.with_context(|| format!("no saved sign-in at {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("reading {}", path.display()))
}

pub(super) fn save_auth(path: &Path, payload: &Value) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::secrets::save(path, &serde_json::to_vec_pretty(payload)?)
}

/// Exchanges the stored GOG refresh token for a fresh access token. `Ok(None)` means "never
/// logged in", a wipe is running, or GOG rejected the token (400/401): the sign-in has to be
/// redone. A transport failure or any other status is an `Err` that says the store could not
/// be reached, so it is never reported as an expired login.
pub fn gog_refresh(data_dir: &Path, wiping: &crate::wiping::Wiping) -> Result<Option<Value>> {
    gog_refresh_at(data_dir, wiping, GOG_TOKEN_URL)
}

const GOG_TOKEN_URL: &str = "https://auth.gog.com/token";
const EPIC_TOKEN_URL: &str = "https://account-public-service-prod.ol.epicgames.com/account/api/oauth/token";


fn epic_basic() -> String {
    base64::engine::general_purpose::STANDARD.encode(format!("{EPIC_CLIENT_ID}:{EPIC_CLIENT_SECRET}"))
}

pub(super) fn gog_refresh_at(data_dir: &Path, wiping: &crate::wiping::Wiping, url: &str) -> Result<Option<Value>> {
    gog_refresh_gen_at(data_dir, wiping, url)?.into_option("GOG")
}

/// The outcome of a token refresh. `Fresh` carries the disconnect generation the sign-in was read under, so a
/// caller can later tell whether that sign-in was removed or replaced.
pub(crate) enum Refresh {
    Fresh { auth: Value, generation: u64 },
    Expired,
    Moved,
}

impl Refresh {
    fn into_option(self, store: &str) -> Result<Option<Value>> {
        match self {
            Refresh::Fresh { auth, .. } => Ok(Some(auth)),
            Refresh::Expired => Ok(None),
            Refresh::Moved => Err(anyhow!("{store} was disconnected while the sign-in was refreshing")),
        }
    }
}

pub(crate) fn gog_refresh_gen(data_dir: &Path, wiping: &crate::wiping::Wiping) -> Result<Refresh> {
    gog_refresh_gen_at(data_dir, wiping, GOG_TOKEN_URL)
}

pub(super) fn gog_refresh_gen_at(data_dir: &Path, wiping: &crate::wiping::Wiping, url: &str) -> Result<Refresh> {
    refresh_token(data_dir, wiping, "GOG", "gog_auth.json", |refresh_token| {
        Ok(token_client()?.get(url).query(&[("client_id", GOG_CLIENT_ID), ("client_secret", GOG_CLIENT_SECRET), ("grant_type", "refresh_token"), ("refresh_token", refresh_token)]))
    }, Value::clone)
}

/// Same idea as gog_refresh. Epic's refresh tokens rotate on use, so the
/// caller must reuse the returned auth rather than refreshing twice.
pub fn epic_refresh(data_dir: &Path, wiping: &crate::wiping::Wiping) -> Result<Option<Value>> {
    epic_refresh_at(data_dir, wiping, EPIC_TOKEN_URL)
}

pub(super) fn epic_refresh_at(data_dir: &Path, wiping: &crate::wiping::Wiping, url: &str) -> Result<Option<Value>> {
    epic_refresh_gen_at(data_dir, wiping, url)?.into_option("Epic")
}

pub(crate) fn epic_refresh_gen(data_dir: &Path, wiping: &crate::wiping::Wiping) -> Result<Refresh> {
    epic_refresh_gen_at(data_dir, wiping, EPIC_TOKEN_URL)
}

fn epic_refresh_gen_at(data_dir: &Path, wiping: &crate::wiping::Wiping, url: &str) -> Result<Refresh> {
    let basic = epic_basic();
    refresh_token(data_dir, wiping, "Epic", "epic_auth.json", |refresh_token| {
        Ok(token_client()?.post(url).header("Authorization", format!("Basic {basic}")).form(&[("grant_type", "refresh_token"), ("refresh_token", refresh_token), ("token_type", "eg1")]))
    }, moth_core::secrets::slim_epic_auth)
}

static GOG_REFRESH: std::sync::Mutex<()> = std::sync::Mutex::new(());
static EPIC_REFRESH: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn refresh_token(
    data_dir: &Path,
    wiping: &crate::wiping::Wiping,
    store: &str,
    file: &str,
    request: impl Fn(&str) -> Result<reqwest::blocking::RequestBuilder>,
    to_saved: fn(&Value) -> Value,
) -> Result<Refresh> {
    if wiping.active() {
        return Ok(Refresh::Expired);
    }
    let store_id = store.to_ascii_lowercase();
    let lock = if store_id == "epic" { &EPIC_REFRESH } else { &GOG_REFRESH };
    let _refreshing = lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let auth_path = data_dir.join(file);
    let (generation, auth) = {
        let _held = crate::disconnect::guard();
        let generation = crate::disconnect::generation(data_dir, &store_id);
        let Some(bytes) = crate::secrets::load(&auth_path)? else { return Ok(Refresh::Moved) };
        (generation, serde_json::from_slice::<Value>(&bytes).with_context(|| format!("reading {}", auth_path.display()))?)
    };
    let moved = || {
        let _held = crate::disconnect::guard();
        crate::disconnect::generation(data_dir, &store_id) != generation
    };
    let Some(refresh_token) = auth.get("refresh_token").and_then(Value::as_str) else { return Ok(Refresh::Expired) };
    let resp = request(refresh_token)?.timeout(Duration::from_secs(30)).send();
    let resp = match resp {
        Ok(resp) => resp,
        Err(_) if moved() => return Ok(Refresh::Moved),
        Err(e) => return Err(anyhow!("couldn't reach {store} to refresh the sign-in: {}", e.without_url())),
    };
    let status = resp.status();
    if matches!(status.as_u16(), 400 | 401) {
        return Ok(if moved() { Refresh::Moved } else { Refresh::Expired });
    }
    if !status.is_success() {
        if moved() {
            return Ok(Refresh::Moved);
        }
        return Err(anyhow!("{store} answered {status} when refreshing the sign-in; try again later"));
    }
    let new_auth: Value = bounded::json(resp, bounded::SIGN_IN)?;
    let _disconnecting = crate::disconnect::guard();
    if crate::wiping::destructive() {
        return Ok(Refresh::Expired);
    }
    if crate::disconnect::generation(data_dir, &store_id) != generation {
        return Ok(Refresh::Moved);
    }
    save_auth(&auth_path, &to_saved(&new_auth))?;
    Ok(Refresh::Fresh { auth: new_auth, generation })
}

const GOG_REDIRECT: &str = "https://embed.gog.com/on_login_success?origin=client";

/// GOG's own auth URL for the Connect flow: the authorization-code sign-in.
pub fn gog_login_url() -> String {
    reqwest::Url::parse_with_params(
        "https://auth.gog.com/auth",
        &[("client_id", GOG_CLIENT_ID), ("redirect_uri", GOG_REDIRECT), ("response_type", "code"), ("layout", "galaxy")],
    )
    .unwrap()
    .to_string()
}

pub fn epic_login_url() -> String {
    let redirect = reqwest::Url::parse_with_params(
        "https://www.epicgames.com/id/api/redirect",
        &[("clientId", EPIC_CLIENT_ID), ("responseType", "code")],
    )
    .unwrap()
    .to_string();
    reqwest::Url::parse_with_params("https://www.epicgames.com/id/login", &[("redirectUrl", redirect.as_str())]).unwrap().to_string()
}

const GOG_AUTH_BASE: &str = "https://auth.gog.com";
const EPIC_OAUTH_BASE: &str = "https://account-public-service-prod.ol.epicgames.com";

/// Sends a token request and returns its JSON answer. A refusal becomes `HTTP <status> (<error>:
/// <description>)` from `token_error_reason`, built from the body with `secrets` removed; network
/// errors go through `scrub`.
fn token_answer(request: reqwest::blocking::RequestBuilder, secrets: &[&str]) -> Result<Value> {
    use std::io::Read;
    let resp = request.timeout(Duration::from_secs(30)).send().map_err(scrub)?;
    let status = resp.status();
    if !status.is_success() {
        let mut body = Vec::new();
        let _ = resp.take(moth_core::token_error::MAX_BODY_BYTES as u64).read_to_end(&mut body);
        bail!("{}", moth_core::token_error::token_error_reason(&status.to_string(), &body, secrets));
    }
    Ok(bounded::json(resp, bounded::SIGN_IN)?)
}

/// Exchanges a pasted GOG authorization code (or the full redirect URL
/// containing one) for tokens and saves gog_auth.json.
pub fn gog_login(data_dir: &Path, pasted: &str, wiping: &crate::wiping::Wiping) -> Result<()> {
    gog_login_at(GOG_AUTH_BASE, data_dir, pasted, wiping)
}

pub(crate) fn gog_login_at(auth_base: &str, data_dir: &Path, pasted: &str, wiping: &crate::wiping::Wiping) -> Result<()> {
    let code = pasted.split("code=").last().and_then(|s| s.split('&').next()).unwrap_or(pasted).trim();
    if code.is_empty() {
        return Err(anyhow!("no authorization code found in that"));
    }
    let client = token_client()?;
    let request = client
        .get(format!("{auth_base}/token"))
        .query(&[("client_id", GOG_CLIENT_ID), ("client_secret", GOG_CLIENT_SECRET), ("grant_type", "authorization_code"), ("code", code), ("redirect_uri", GOG_REDIRECT)]);
    let payload = token_answer(request, &[code, GOG_CLIENT_SECRET, pasted.trim()])?;
    let _signing_in = crate::disconnect::guard();
    wiping.check().map_err(|e| anyhow!(e))?;
    save_auth(&data_dir.join("gog_auth.json"), &payload)?;
    crate::disconnect::bump_generation(data_dir, "gog");
    Ok(())
}

/// Exchanges a pasted Epic authorizationCode for tokens and saves epic_auth.json.
pub fn epic_login(data_dir: &Path, pasted: &str, wiping: &crate::wiping::Wiping) -> Result<()> {
    epic_login_at(EPIC_OAUTH_BASE, data_dir, pasted, wiping)
}

pub(crate) fn epic_login_at(oauth_base: &str, data_dir: &Path, pasted: &str, wiping: &crate::wiping::Wiping) -> Result<()> {
    let code = moth_core::login_window::clean_epic_code(moth_core::i18n::Lang::English, pasted).map_err(|e| anyhow!(e))?;
    let code = code.as_str();
    let basic = epic_basic();
    let client = token_client()?;
    let request = client
        .post(format!("{oauth_base}/account/api/oauth/token"))
        .header("Authorization", format!("Basic {basic}"))
        .form(&[("grant_type", "authorization_code"), ("code", code), ("token_type", "eg1")]);
    let payload = token_answer(request, &[code, EPIC_CLIENT_SECRET, &basic])?;
    let db = data_dir.join("moth.sqlite3");
    let conn = if db.exists() {
        crate::db::open(&db).map_err(|e| log::warn!("Epic sign-in: could not open the database to clear the old account's state: {e:#}")).ok()
    } else {
        None
    };
    let _signing_in = crate::disconnect::guard();
    wiping.check().map_err(|e| anyhow!(e))?;
    if let Some(conn) = &conn {
        if let Err(e) = crate::epic_sync::clear_all(conn) {
            log::warn!("Epic sign-in: could not clear the old account's saved state: {e:#}");
        }
    }
    save_auth(&data_dir.join("epic_auth.json"), &moth_core::secrets::slim_epic_auth(&payload))?;
    crate::disconnect::bump_generation(data_dir, "epic");
    Ok(())
}
