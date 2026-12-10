use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use moth_core::stores::{external_id, Store};
use moth_core::sync::{SyncPhase, SyncProgress};
use serde_json::{json, Value};

use moth_core::art_image::{accept_download, sniff_extension, MAX_ART_BYTES, MIN_ART_BYTES};
use moth_core::covers::{sanitize_art_key, ArtKind, RETRY_MISS_AFTER_DAYS};

use crate::art_net::{Fetcher, HttpFetcher, Reply, Want};
use crate::bounded;
use crate::commands::ART_EXTENSIONS;
use crate::cover_files::{clear_miss, days_since, mark_miss, path_for, store_kind, ArtIndex, MissKind};
use crate::sync_control::{Gate, Stop};

// Same unofficial client credentials community tools (Heroic, legendary)
// use -- GOG and Epic don't publish a supported way to do any of this.
const GOG_CLIENT_ID: &str = "46899977096215655";
const GOG_CLIENT_SECRET: &str = "9d85c43b1482497dbbce61f6e4aa173a433796eeae2ca8c5f6129f2dc4de46d9";
const EPIC_CLIENT_ID: &str = "34a02cf8f4414e29b15921876da36f9a";
const EPIC_CLIENT_SECRET: &str = "daafbccc737745039dffe53d94fc76cf";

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

/// Runs one connector call under its own operation id and leaves one line: store, call template (host and
/// path, never the query), time, items counted. No items counted is a warning.
pub(crate) fn traced<T>(store: &str, call: &str, count: fn(&T) -> usize, run: impl FnOnce() -> Result<T>) -> Result<T> {
    let _op = crate::diag::op("fetch");
    let started = std::time::Instant::now();
    let result = run();
    let ms = started.elapsed().as_millis();
    match &result {
        Ok(found) if count(found) == 0 => log::warn!("request store={store} call={call} ms={ms} items=0"),
        Ok(found) => log::info!("request store={store} call={call} ms={ms} items={}", count(found)),
        Err(e) => log::warn!("request failed store={store} call={call} ms={ms} reason={}", moth_core::diag_log::value(&format!("{e:#}"))),
    }
    result
}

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

pub(crate) const USER_AGENT: &str = concat!("Moth/", env!("CARGO_PKG_VERSION"), " (+https://github.com/", moth_core::public_repo!(), ")");

pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

static TOKEN_CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
static HTTP_CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
static PLAIN_CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();

/// The sign-in client: never follows a redirect. Built once and shared, so connections are pooled.
pub(crate) fn token_client() -> Result<reqwest::blocking::Client> {
    if let Some(c) = TOKEN_CLIENT.get() {
        return Ok(c.clone());
    }
    let built = reqwest::blocking::Client::builder().user_agent(USER_AGENT).connect_timeout(CONNECT_TIMEOUT).redirect(reqwest::redirect::Policy::none()).build().context("could not set up a safe connection for the sign-in")?;
    Ok(TOKEN_CLIENT.get_or_init(|| built).clone())
}

/// The client for GOG and Epic calls: it names itself, as GOG's bot filter expects of a client.
pub(crate) fn http_client() -> reqwest::blocking::Client {
    HTTP_CLIENT.get_or_init(|| reqwest::blocking::Client::builder().user_agent(USER_AGENT).connect_timeout(CONNECT_TIMEOUT).build().unwrap_or_else(|_| reqwest::blocking::Client::new())).clone()
}

/// The client for Steam's Web API and store calls (no user agent of ours, as before).
fn plain_client() -> reqwest::blocking::Client {
    PLAIN_CLIENT.get_or_init(|| reqwest::blocking::Client::builder().connect_timeout(CONNECT_TIMEOUT).build().unwrap_or_else(|_| reqwest::blocking::Client::new())).clone()
}

/// A network error without its URL: reqwest puts the whole request URL, query string included,
/// in its text, and ours carry the Steam key and GOG codes. Everything that can reach the
/// webview goes through this.
pub(crate) fn scrub(e: reqwest::Error) -> anyhow::Error {
    anyhow!("{}", e.without_url())
}

/// The text of a library answer, for `moth_core::store_answer` to judge. An answer that ended at another
/// address (the store sent its sign-in page instead) is a sign-in problem, never a changed format.
fn library_body(resp: reqwest::blocking::Response, asked: &str, store: Store) -> Result<String> {
    let moved = reqwest::Url::parse(asked).is_ok_and(|a| a.host_str() != resp.url().host_str() || a.path() != resp.url().path());
    if moved {
        bail!("{} sent another page instead of the library. Sign in again if it keeps happening.", store.name());
    }
    Ok(bounded::text(resp, bounded::LIBRARY)?)
}

#[cfg(test)]
fn read_saved_auth(path: &Path) -> Result<Value> {
    let bytes = crate::secrets::load(path)?.with_context(|| format!("no saved sign-in at {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("reading {}", path.display()))
}

fn save_auth(path: &Path, payload: &Value) -> Result<()> {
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

fn access_token<'a>(auth: &'a Value, store: &str) -> Result<&'a str> {
    auth.get("access_token").and_then(Value::as_str).ok_or_else(|| anyhow!("{store} auth missing access_token"))
}

fn epic_basic() -> String {
    base64::engine::general_purpose::STANDARD.encode(format!("{EPIC_CLIENT_ID}:{EPIC_CLIENT_SECRET}"))
}

pub(crate) fn read_map(path: &Path) -> Result<serde_json::Map<String, Value>> {
    Ok(crate::json_io::read_json(path)?.as_object().cloned().unwrap_or_default())
}

fn gog_refresh_at(data_dir: &Path, wiping: &crate::wiping::Wiping, url: &str) -> Result<Option<Value>> {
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

fn gog_refresh_gen_at(data_dir: &Path, wiping: &crate::wiping::Wiping, url: &str) -> Result<Refresh> {
    refresh_token(data_dir, wiping, "GOG", "gog_auth.json", |refresh_token| {
        Ok(token_client()?.get(url).query(&[("client_id", GOG_CLIENT_ID), ("client_secret", GOG_CLIENT_SECRET), ("grant_type", "refresh_token"), ("refresh_token", refresh_token)]))
    }, Value::clone)
}

/// Same idea as gog_refresh. Epic's refresh tokens rotate on use, so the
/// caller must reuse the returned auth rather than refreshing twice.
pub fn epic_refresh(data_dir: &Path, wiping: &crate::wiping::Wiping) -> Result<Option<Value>> {
    epic_refresh_at(data_dir, wiping, EPIC_TOKEN_URL)
}

fn epic_refresh_at(data_dir: &Path, wiping: &crate::wiping::Wiping, url: &str) -> Result<Option<Value>> {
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

pub struct GogOwnedGame {
    pub name: String,
    pub meta: moth_core::game_kind::StoreMeta,
}

/// Owned GOG games; play time comes from `store_playtime`.
pub fn fetch_gog_library(auth: &Value, gate: &Gate) -> Result<HashMap<String, GogOwnedGame>> {
    traced("gog", "embed.gog.com/account/getFilteredProducts", HashMap::len, || gog_library_request("https://embed.gog.com", auth, gate))
}

const GOG_MAX_PAGES: i64 = 100;

fn gog_library_request(base: &str, auth: &Value, gate: &Gate) -> Result<HashMap<String, GogOwnedGame>> {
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

/// Where a Windows path (`D:\Games\X`, any drive letter in either case) sits in a Wine prefix:
/// `C:` is `drive_c`, any other letter is whatever the prefix's `dosdevices/<letter>:` link points
/// at. `None` when the path has no drive or the letter is not mapped.
fn wine_install_dir(prefix: &Path, windows_path: &str) -> Option<PathBuf> {
    let mut chars = windows_path.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?.to_ascii_lowercase();
    let rest = chars.as_str().strip_prefix(':')?.trim_start_matches(['\\', '/']).replace('\\', "/");
    if rest.split('/').any(|part| part == "..") {
        return None;
    }
    let root = if letter == 'c' { prefix.join("drive_c") } else { std::fs::read_link(prefix.join("dosdevices").join(format!("{letter}:"))).ok().map(|t| if t.is_absolute() { t } else { prefix.join("dosdevices").join(t) })? };
    Some(root.join(rest))
}

fn manifest_path(prefix: &str) -> PathBuf {
    Path::new(prefix).join("drive_c").join("ProgramData").join("Epic").join("UnrealEngineLauncher").join("LauncherInstalled.dat")
}

/// {ItemId: install_dir} straight from LauncherInstalled.dat in the given
/// Wine prefix -- every entry the manifest lists, real purchase or not (some
/// third-party launchers register a fake entry to satisfy a game's Epic Online
/// Services SDK). No network, nothing to break -- just doesn't know about
/// anything not installed here.
pub fn epic_installed_dirs(wine_prefix: Option<&str>) -> HashMap<String, PathBuf> {
    epic_installed_dirs_read(wine_prefix).unwrap_or_default()
}

/// `epic_installed_dirs`, or `None` when the manifest is there but larger than `bounded::LAUNCHER_FILE`,
/// unreadable or not JSON (Epic rewriting it): what it holds is unknown, so nothing may be taken as
/// uninstalled from it.
pub(crate) fn epic_installed_dirs_read(wine_prefix: Option<&str>) -> Option<HashMap<String, PathBuf>> {
    let Some(prefix) = wine_prefix else { return Some(HashMap::new()) };
    let manifest = manifest_path(prefix);
    let text = match bounded::read_file_text(&manifest, bounded::LAUNCHER_FILE) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(HashMap::new()),
        Err(e) => {
            log::warn!("Epic install manifest could not be read, installs are treated as unknown: {}", moth_core::diag_log::value(&e.to_string()));
            return None;
        }
    };
    let Ok(doc) = serde_json::from_str::<Value>(&text) else {
        log::warn!("Epic install manifest is not valid JSON, installs are treated as unknown");
        return None;
    };
    let Some(list) = doc.get("InstallationList").and_then(Value::as_array) else { return Some(HashMap::new()) };

    let mut out = HashMap::new();
    for entry in list {
        let Some(item_id) = entry.get("ItemId").and_then(Value::as_str) else { continue };
        let install_location = entry.get("InstallLocation").and_then(Value::as_str).unwrap_or("");
        let Some(install_dir) = wine_install_dir(Path::new(prefix), install_location) else { continue };
        if install_dir.is_dir() {
            out.insert(item_id.to_string(), install_dir);
        }
    }
    Some(out)
}

/// ItemIds Epic's local manifest says are installed. `None` means there's
/// no prefix configured or no manifest found, which the caller should treat
/// as "unknown", not "nothing installed".
pub fn epic_installed_ids(wine_prefix: Option<&str>) -> Option<HashSet<String>> {
    let prefix = wine_prefix?;
    if !manifest_path(prefix).exists() {
        return None;
    }
    Some(epic_installed_dirs_read(wine_prefix)?.into_keys().collect())
}

pub struct EpicOwnedGame {
    pub name: String,
    pub installed: Option<bool>,
    pub meta: moth_core::game_kind::StoreMeta,
}

/// The two Epic hosts the library fetch talks to; tests point them at `stub_http`.
pub struct EpicEndpoints {
    pub library: String,
    pub catalog: String,
}

impl EpicEndpoints {
    pub fn production() -> Self {
        Self { library: "https://library-service.live.use1a.on.epicgames.com".to_string(), catalog: "https://catalog-public-service-prod06.ol.epicgames.com".to_string() }
    }
}

const EPIC_PAGE_SIZE: &str = "100";
const EPIC_MAX_PAGES: usize = 50;

pub(crate) fn epic_url(base: &str, segments: &[&str]) -> Result<reqwest::Url> {
    let mut url = reqwest::Url::parse(base).map_err(|_| anyhow!("Epic endpoint is not a valid address"))?;
    url.path_segments_mut().map_err(|_| anyhow!("Epic endpoint is not a valid address"))?.pop_if_empty().extend(segments);
    Ok(url)
}

/// An Epic catalog item as far as Moth reads it: the title and what the store says it is.
struct CatalogItem {
    title: String,
    meta: moth_core::game_kind::StoreMeta,
}

fn catalog_items(client: &reqwest::blocking::Client, catalog: &str, access_token: &str, batch: &[String]) -> Result<reqwest::blocking::Response> {
    let mut query: Vec<(&str, &str)> = batch.iter().map(|id| ("id", id.as_str())).collect();
    query.extend([("includeDLCDetails", "false"), ("includeMainGameDetails", "true"), ("country", "US"), ("locale", "en")]);
    client.get(epic_url(catalog, &["catalog", "api", "shared", "bulk", "items"])?).bearer_auth(access_token).query(&query).timeout(Duration::from_secs(30)).send().map_err(scrub)
}

fn fetch_catalog_titles(client: &reqwest::blocking::Client, ep: &EpicEndpoints, access_token: &str, batch: &[String]) -> Result<HashMap<String, CatalogItem>> {
    let resp = catalog_items(client, &ep.catalog, access_token, batch)?;
    if !resp.status().is_success() {
        bail!("Epic's catalog title lookup failed ({}), so the reload was stopped.", resp.status());
    }
    let catalog: HashMap<String, Value> = bounded::json(resp, bounded::PAGE)?;
    Ok(catalog.into_iter().filter_map(|(id, v)| Some((id, CatalogItem { title: v.get("title").and_then(Value::as_str)?.to_string(), meta: moth_core::game_kind::epic_meta(&v) }))).collect())
}

pub struct EpicFetch {
    pub games: HashMap<String, EpicOwnedGame>,
    /// appName to catalogItemId: the play time answer names games by appName.
    pub app_names: HashMap<String, String>,
    /// The library's state token, when the first page carried one.
    pub state_token: Option<String>,
    /// Games (`epic:<id>`) whose catalog batch failed: their names are the stored ones or a placeholder,
    /// and the next sync must read them again.
    pub unconfirmed: HashSet<String>,
}

struct LibraryScan {
    ids: Vec<String>,
    app_names: HashMap<String, String>,
    state_token: Option<String>,
}

/// Every library page, or an error: a partial set must never come back, because the caller replaces
/// the stored games with it. Neither the cursor nor the token appears in any error text.
fn fetch_library_page(client: &reqwest::blocking::Client, url: &reqwest::Url, access_token: &str, cursor: Option<&str>) -> Result<moth_core::store_answer::EpicPage> {
    let mut query: Vec<(&str, &str)> = vec![("includeMetadata", "true"), ("count", EPIC_PAGE_SIZE)];
    if let Some(c) = cursor {
        query.push(("cursor", c));
    }
    let resp = client
        .get(url.clone())
        .bearer_auth(access_token)
        .query(&query)
        .timeout(Duration::from_secs(30))
        .send().map_err(scrub)?
        .error_for_status().map_err(scrub)?;
    let body = library_body(resp, url.as_str(), Store::Epic)?;
    moth_core::store_answer::epic_library_page(&body).map_err(crate::store_unreadable::from_answer)
}

fn fetch_library_ids(client: &reqwest::blocking::Client, ep: &EpicEndpoints, access_token: &str, gate: &Gate) -> Result<LibraryScan> {
    let url = epic_url(&ep.library, &["library", "api", "public", "items"])?;
    let mut ids: Vec<String> = vec![];
    let mut seen: HashSet<String> = HashSet::new();
    let mut app_names: HashMap<String, String> = HashMap::new();
    let (mut cursor, mut state_token): (Option<String>, Option<String>) = (None, None);
    for page in 0..EPIC_MAX_PAGES {
        gate.check().map_err(|_| anyhow!("Epic library read stopped"))?;
        let library = fetch_library_page(client, &url, access_token, cursor.as_deref())?;
        for r in library.records {
            let Some(item) = r.catalog_item_id else { continue };
            if let Some(app) = r.app_name.filter(|a| !a.is_empty()) {
                app_names.insert(app, item.clone());
            }
            ids.push(item);
        }
        if page == 0 {
            state_token = library.state_token;
        }
        let Some(next) = library.next_cursor else {
            ids.sort();
            ids.dedup();
            return Ok(LibraryScan { ids, app_names, state_token });
        };
        if !seen.insert(next.clone()) {
            return Err(crate::store_unreadable::from_answer(moth_core::store_answer::epic_repeated_cursor()));
        }
        cursor = Some(next);
    }
    bail!("Epic's library has more than {EPIC_MAX_PAGES} pages, so the reload was stopped.")
}

/// Reads the state-token status answer. Only a clear "valid / unchanged" counts; see
/// src-tauri/README.md "Epic library paging and the state token".
pub fn epic_state_answer_is_valid(answer: &Value) -> bool {
    let flag = |k: &str| answer.get(k).and_then(Value::as_bool);
    if let Some(v) = flag("valid").or_else(|| flag("isValid")).or_else(|| flag("stateValid")) {
        return v;
    }
    ["status", "state"].iter().filter_map(|k| answer.get(*k).and_then(Value::as_str)).any(|s| matches!(s.to_ascii_lowercase().as_str(), "valid" | "unchanged"))
}

/// appName to catalogItemId from the library pages alone (no catalog lookups), for the play time answer when the full reload was skipped.
pub fn fetch_epic_app_names(ep: &EpicEndpoints, auth: &Value, gate: &Gate) -> Result<HashMap<String, String>> {
    Ok(fetch_library_ids(&http_client(), ep, access_token(auth, "epic")?, gate)?.app_names)
}

/// Asks Epic whether the library changed since `token`. Any failure is "don't know", which callers treat as changed.
pub fn epic_state_token_valid(ep: &EpicEndpoints, auth: &Value, token: &str) -> bool {
    let Some(access_token) = auth.get("access_token").and_then(Value::as_str) else { return false };
    let Ok(url) = epic_url(&ep.library, &["library", "api", "public", "stateToken", token, "status"]) else { return false };
    let Ok(resp) = http_client().get(url).bearer_auth(access_token).timeout(Duration::from_secs(15)).send() else { return false };
    if !resp.status().is_success() {
        return false;
    }
    bounded::json::<Value>(resp, bounded::ANSWER).map(|v| epic_state_answer_is_valid(&v)).unwrap_or(false)
}

/// Owned Epic games (+ install status, if wine_prefix is configured).
pub fn fetch_epic_library(auth: &Value, wine_prefix: Option<&str>) -> Result<HashMap<String, EpicOwnedGame>> {
    Ok(fetch_epic_library_from(&EpicEndpoints::production(), auth, wine_prefix)?.games)
}

pub fn fetch_epic_library_from(ep: &EpicEndpoints, auth: &Value, wine_prefix: Option<&str>) -> Result<EpicFetch> {
    fetch_epic_library_keeping(ep, auth, wine_prefix, &HashMap::new(), &Gate::default())
}

/// `fetch_epic_library_from`, where an id the catalog did not name keeps the name in `known`
/// (keyed `epic:<id>`) and only a never-seen id gets the `Epic <id>` placeholder.
pub fn fetch_epic_library_keeping(ep: &EpicEndpoints, auth: &Value, wine_prefix: Option<&str>, known: &HashMap<String, String>, gate: &Gate) -> Result<EpicFetch> {
    traced("epic", "epic library and catalog", |f: &EpicFetch| f.games.len(), || epic_library_request(ep, auth, wine_prefix, known, gate))
}

fn epic_library_request(ep: &EpicEndpoints, auth: &Value, wine_prefix: Option<&str>, known: &HashMap<String, String>, gate: &Gate) -> Result<EpicFetch> {
    let access_token = access_token(auth, "epic")?;
    let client = http_client();
    let LibraryScan { ids, app_names, state_token } = fetch_library_ids(&client, ep, access_token, gate)?;
    if ids.is_empty() {
        return Ok(EpicFetch { games: HashMap::new(), app_names, state_token, unconfirmed: HashSet::new() });
    }

    let mut titles: HashMap<String, CatalogItem> = HashMap::new();
    let mut unconfirmed: HashSet<String> = HashSet::new();
    let mut failed_batches = 0usize;
    for batch in ids.chunks(40) {
        gate.check().map_err(|_| anyhow!("Epic catalog read stopped"))?;
        match fetch_catalog_titles(&client, ep, access_token, batch) {
            Ok(found) => titles.extend(found),
            Err(e) => {
                failed_batches += 1;
                log::warn!("Epic catalog lookup failed for a batch of {}: {}", batch.len(), moth_core::diag_log::value(&format!("{e:#}")));
                unconfirmed.extend(batch.iter().map(|id| format!("epic:{id}")));
            }
        }
    }
    if failed_batches > 0 {
        log::warn!("Epic's catalog lookup failed for {failed_batches} batch(es); stored names are kept and those games are read again next sync");
    }

    let installed = epic_installed_ids(wine_prefix);
    let games = ids
        .into_iter()
        .map(|item_id| {
            let item = titles.remove(&item_id);
            let key = format!("epic:{item_id}");
            let name = item.as_ref().map(|i| i.title.clone()).or_else(|| known.get(&key).filter(|n| !n.is_empty()).cloned()).unwrap_or_else(|| format!("Epic {item_id}"));
            let is_installed = installed.as_ref().map(|set| set.contains(&item_id));
            (key, EpicOwnedGame { name, installed: is_installed, meta: item.map(|i| i.meta).unwrap_or_default() })
        })
        .collect();
    Ok(EpicFetch { games, app_names, state_token, unconfirmed })
}

fn parse_genres(data: &Value) -> Vec<String> {
    data.get("genres")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.get("description").and_then(Value::as_str).map(String::from)).collect())
        .unwrap_or_default()
}

/// Steam's category numbers (2 Single-player, 38 Online Co-op...): the Library's Features filter.
fn parse_categories(data: &Value) -> Vec<u64> {
    data.get("categories").and_then(Value::as_array).map(|a| a.iter().filter_map(|c| c.get("id").and_then(Value::as_u64)).collect()).unwrap_or_default()
}

/// The appids Steam lists as this game's DLC, for the release radar.
fn parse_dlc(data: &Value) -> Vec<String> {
    data.get("dlc").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).map(|id| id.to_string()).take(MAX_DLC_PER_GAME).collect()).unwrap_or_default()
}

const MAX_DLC_PER_GAME: usize = 400;

/// The platforms Steam marks true (`windows`, `mac`, `linux`): the Library's Platform filter.
fn parse_platforms(data: &Value) -> Vec<String> {
    data.get("platforms").and_then(Value::as_object).map(|o| o.iter().filter(|(_, on)| on.as_bool() == Some(true)).map(|(k, _)| k.clone()).collect()).unwrap_or_default()
}

// MOTH_V2_SPEC.md Phase 8 review: Steam's own coming_soon flag alongside the raw date text -- callers decide what counts as "real" (item 3's gate), this just extracts what Steam sent.
pub(crate) fn extract_release_date(data: &Value) -> Option<(String, bool)> {
    let rd = data.get("release_date")?;
    let coming_soon = rd.get("coming_soon").and_then(Value::as_bool).unwrap_or(false);
    let date = rd.get("date").and_then(Value::as_str).unwrap_or("").trim().to_string();
    Some((date, coming_soon))
}

// MOTH_V2_SPEC.md Phase 8 review: Steam's envelope key can be a *different* appid than the one requested while the body is correct (reproduced live: 570 -> envelope key 2120612, data.steam_appid still 570) -- resolve by content, never by the envelope key.
pub(crate) fn resolve_appdetails_entry(payload: &Value, appid: &str) -> Option<Value> {
    let obj = payload.as_object()?;
    let wanted: i64 = appid.parse().ok()?;
    let matched = obj.values().find(|v| v.get("data").and_then(|d| d.get("steam_appid")).and_then(Value::as_i64) == Some(wanted));
    // A single-entry payload with no steam_appid to check against (e.g. a minimal test fixture) still resolves; a multi-entry payload with no match is genuinely ambiguous and is left unresolved rather than guessed at.
    let entry = matched.or_else(|| if obj.len() == 1 { obj.values().next() } else { None })?;
    if entry.get("success").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    Some(entry.get("data").cloned().unwrap_or(json!({})))
}

pub(crate) const STEAM_STORE: &str = "https://store.steampowered.com";
pub(crate) const APPDETAILS_PACE: Duration = Duration::from_millis(400);
const DEFAULT_PAUSE_SECS: u64 = 3600;
const MAX_PAUSE_SECS: u64 = 86_400;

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
const APPDETAILS_MAX_BYTES: u64 = 2 << 20;

fn appdetails_too_large(appid: &str) -> String {
    format!("Steam's answer for {appid} is larger than {} MB", APPDETAILS_MAX_BYTES >> 20)
}

fn appdetails_body(reader: impl std::io::Read, appid: &str) -> Result<Vec<u8>> {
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
    // MOTH_V2_SPEC.md Phase 8 review: an unresolved/unsuccessful lookup is a failure, never an empty success -- record_appdetails must not cache it as "checked, no genres".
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

// MOTH_V2_SPEC.md Phase 8 review: split out from record_appdetails so the "a failed lookup writes nothing" contract is unit-testable without a live HTTP call.
fn apply_appdetails_result(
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
    // A refresh (a release date still ahead, an entry missing a field) whose answer leaves a field out
    // keeps what Moth already had for it, so a thinner answer never wipes genres or features.
    if let Some(old) = store.get(appid) {
        for key in ["genres", "categories", "platforms", "dlc"] {
            let had = old.get(key).filter(|v| v.as_array().is_some_and(|a| !a.is_empty()));
            if let (None, Some(had)) = (data.get(key), had) {
                entry[key] = had.clone();
            }
        }
    }
    store.insert(appid.to_string(), entry);
    // MOTH_V2_SPEC.md Phase 8 review: caches whatever Steam actually said, including coming_soon -- needs_release_date_fetch decides retryability from that, not from mere presence.
    if let Some((date, coming_soon)) = extract_release_date(&data) {
        let mut release = json!({"date": date, "coming_soon": coming_soon, "fetched_at": today});
        // A DLC keeps the game it belongs to, for the goal picker's "finish the base game first".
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

fn needs_genre_fetch(appid: &str, store: &serde_json::Map<String, Value>) -> bool {
    !appid.contains(':') && !store.contains_key(appid)
}

/// An entry cached before Steam's `type`, categories or platforms were kept: asked for again, but once
/// a day at most, so an app the storefront no longer answers for does not cost a call on every sync.
fn needs_type_fetch(appid: &str, store: &serde_json::Map<String, Value>, today: &str) -> bool {
    let incomplete = |e: &Value| ["type", "categories", "platforms", "dlc"].iter().any(|k| e.get(k).is_none());
    !appid.contains(':') && store.get(appid).is_some_and(|e| incomplete(e) && e.get("type_tried").and_then(Value::as_str) != Some(today))
}

// MOTH_V2_SPEC.md Phase 8 review: gates on "coming_soon == false AND the cached string parses as a real calendar date", not on mere cache presence -- "Q1 2026"/"TBD"/coming_soon still true must keep retrying every sync, forever if need be (no backoff), instead of being null-cached like the two bugs this phase's own note already paid for.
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

fn fetch_appdetails_cache_at(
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
fn fetch_gog_achievements_at(base: &str, pace: Duration, data_dir: &Path, auth: &Value, gog_appids: &[String], limit: Option<usize>, gate: &Gate, progress: &dyn Fn(SyncProgress)) -> Result<(usize, Option<Stop>)> {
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

/// Tall store art is saved under the store kind (`cover`), never `portrait`, which the cover cache
/// treats as a picture the person's account or the person chose.
const STORE_ART: ArtKind = ArtKind::Cover;

enum ArtOutcome {
    Saved,
    /// The server answered and had nothing usable; asked again after `RETRY_MISS_AFTER_DAYS`.
    Nothing,
    Retry,
}

fn art_file_is_usable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    if meta.len() == 0 {
        return true;
    }
    let mut head = [0u8; 12];
    let readable = std::fs::File::open(path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)).is_ok();
    readable && sniff_extension(&head).is_some() && (MIN_ART_BYTES as u64..=MAX_ART_BYTES as u64).contains(&meta.len())
}

/// Whether this store art is settled: a usable file of the cover or portrait kind (an empty one is
/// an older "nothing there" marker), or a miss newer than `RETRY_MISS_AFTER_DAYS`. A file that is
/// not a picture (an error page saved as art) is removed so it can be fetched again.
fn store_art_settled(art_dir: &Path, key: &str, index: &ArtIndex) -> bool {
    let mut settled = false;
    for kind in [ArtKind::Cover, ArtKind::Portrait] {
        for ext in ART_EXTENSIONS {
            let path = path_for(art_dir, key, kind, ext);
            if path.exists() {
                if art_file_is_usable(&path) {
                    settled = true;
                } else {
                    if let Err(e) = std::fs::remove_file(&path) {
                        log::warn!("could not remove the unusable art file {}: {e}", path.display());
                    }
                }
            }
        }
    }
    settled || index.miss(key, MissKind::Store).is_some_and(|t| days_since(t, std::time::SystemTime::now()) < RETRY_MISS_AFTER_DAYS)
}

/// One validated download: allow-listed address, image content type, size cap, magic bytes and a
/// plausible shape, then a temp file renamed into place.
fn download_store_art(fetcher: &dyn Fetcher, url: &str, art_dir: &Path, key: &str) -> ArtOutcome {
    match fetcher.get(url, Want::Image) {
        Reply::Transient => ArtOutcome::Retry,
        Reply::NotFound | Reply::Declined | Reply::Unusable => ArtOutcome::Nothing,
        Reply::Body(bytes) => match accept_download(&bytes) {
            Some(found) if store_kind(art_dir, key, STORE_ART, found.ext, &bytes) => {
                clear_miss(art_dir, key, MissKind::Store);
                ArtOutcome::Saved
            }
            Some(_) => ArtOutcome::Retry,
            None => ArtOutcome::Nothing,
        },
    }
}

fn settle_store_art(fetcher: &dyn Fetcher, url: &str, art_dir: &Path, key: &str) -> bool {
    match download_store_art(fetcher, url, art_dir, key) {
        ArtOutcome::Saved => true,
        ArtOutcome::Nothing => {
            mark_miss(art_dir, key, MissKind::Store);
            true
        }
        ArtOutcome::Retry => false,
    }
}

pub struct ArtSummary {
    pub checked: usize,
    pub fully_cached: usize,
    pub left: usize,
    pub stop: Option<Stop>,
}

/// Library thumbnail (saved as the store `cover`) for owned Steam games (no hero art: nothing reads it), cached
/// to data_dir/art/ so the UI never hot-links Steam's CDN. Undocumented
/// but long-stable asset paths -- every third-party Steam tool relies on
/// them the same way. Fetch-once, like genres, since art doesn't change.
pub fn fetch_art(data_dir: &Path, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>, gate: &Gate, progress: &dyn Fn(SyncProgress)) -> Result<ArtSummary> {
    fetch_art_from(&HttpFetcher::new(), "https://cdn.cloudflare.steamstatic.com", data_dir, games, limit, gate, progress)
}

fn fetch_art_from(fetcher: &dyn Fetcher, cdn: &str, data_dir: &Path, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>, gate: &Gate, progress: &dyn Fn(SyncProgress)) -> Result<ArtSummary> {
    let art_dir = data_dir.join("art");
    std::fs::create_dir_all(&art_dir)?;

    let index = ArtIndex::scan(&art_dir);
    let mut pending: Vec<(&String, &crate::repo::OwnedGame)> = games
        .iter()
        .filter(|(appid, _)| Store::of(appid) == Store::Steam && sanitize_art_key(appid).is_some_and(|key| !store_art_settled(&art_dir, &key, &index)))
        .collect();
    pending.sort_by_key(|a| std::cmp::Reverse(a.1.playtime_minutes));
    let pending_count = pending.len();
    pending.truncate(limit.unwrap_or(usize::MAX));

    let mut checked = 0;
    let mut incomplete = 0;
    let mut stop = None;
    for (appid, _) in &pending {
        if let Err(s) = gate.check() {
            stop = Some(s);
            break;
        }
        if !download_game_art(fetcher, cdn, &art_dir, appid) {
            incomplete += 1;
        }
        checked += 1;
        progress(moth_core::sync::progress("steam", SyncPhase::Art, checked as u32, pending.len() as u32));
    }

    Ok(ArtSummary { checked, fully_cached: checked - incomplete, left: pending_count - checked, stop })
}

fn download_game_art(fetcher: &dyn Fetcher, cdn: &str, art_dir: &Path, appid: &str) -> bool {
    let Some(key) = sanitize_art_key(appid) else { return false };
    settle_store_art(fetcher, &format!("{cdn}/steam/apps/{appid}/library_600x900.jpg"), art_dir, &key)
}

// Confirmed against the real catalog API (every sample game returned
// exactly these two, never the three this list used to have): the tall
// cover is "DieselGameBoxTall", with "DieselGameBox" (a wider box/landscape
// shot) as the only other image most entries carry. "Thumbnail" kept last
// as a fallback for whatever entry might only have that. The previous list
// -- StoreFrontTall/OfferImageTall/Thumbnail -- matched nothing in the
// current catalog schema at all, so Epic art extraction silently found zero
// images for every game, always.
const EPIC_IMAGE_TYPES: [&str; 3] = ["DieselGameBoxTall", "DieselGameBox", "Thumbnail"];

fn needs_epic_image_lookup(item_id: &str, cache: &serde_json::Map<String, Value>) -> bool {
    !cache.get(item_id).is_some_and(Value::is_string)
}

fn fetch_catalog_images(client: &reqwest::blocking::Client, catalog: &str, access_token: &str, batch: &[String]) -> Result<HashMap<String, Option<String>>> {
    let resp = catalog_items(client, catalog, access_token, batch)?;
    if !resp.status().is_success() {
        log::warn!("Epic art: catalog image lookup answered {}, left for next run", resp.status());
        return Ok(HashMap::new());
    }
    let catalog: HashMap<String, Value> = bounded::json(resp, bounded::PAGE)?;
    Ok(catalog
        .into_iter()
        .map(|(item_id, entry)| {
            let images: HashMap<String, String> = entry
                .get("keyImages")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(|img| Some((img.get("type")?.as_str()?.to_string(), img.get("url")?.as_str()?.to_string()))).collect())
                .unwrap_or_default();
            let url = EPIC_IMAGE_TYPES.iter().find_map(|t| images.get(*t).cloned());
            (item_id, url)
        })
        .collect())
}

/// Cover art for owned Epic games. Epic has no simple CDN-by-id convention
/// the way Steam does, so this goes through the same catalog API
/// fetch_epic_library uses for titles, reading each item's keyImages --
/// cached forever to data_dir/epic_images.json (a URL, or null for
/// "checked, nothing usable"), same fetch-once spirit as Steam's art.
pub fn fetch_epic_art(data_dir: &Path, endpoints: &EpicEndpoints, auth: Option<&Value>, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>, gate: &Gate, progress: &dyn Fn(SyncProgress)) -> Result<usize> {
    fetch_epic_art_with((&HttpFetcher::new(), endpoints), data_dir, auth, games, limit, gate, progress)
}

fn fetch_epic_art_with((fetcher, endpoints): (&dyn Fetcher, &EpicEndpoints), data_dir: &Path, auth: Option<&Value>, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>, gate: &Gate, progress: &dyn Fn(SyncProgress)) -> Result<usize> {
    let Some(auth) = auth else { return Ok(0) };
    let access_token = access_token(auth, "epic")?;

    let mut ids: Vec<String> = games.keys().filter(|appid| Store::of(appid) == Store::Epic).map(|appid| external_id(appid).to_string()).collect();
    ids.sort();
    if ids.is_empty() {
        return Ok(0);
    }

    let art_dir = data_dir.join("art");
    std::fs::create_dir_all(&art_dir)?;
    let pending = unsettled_epic_ids(ids, &art_dir, limit);
    if pending.is_empty() {
        return Ok(0);
    }

    let images_path = data_dir.join("epic_images.json");
    let mut cache = read_map(&images_path)?;
    // A null-cached entry means "looked up, no usable image that run" -- not
    // "confirmed there is none, ever". Same class of bug the price cache
    // had: gating on key-presence alone means a null from before this
    // matching bug was fixed (or from any other transient miss) can never
    // be retried. Only a resolved URL counts as done.
    let to_look_up: Vec<String> = pending.iter().filter(|i| needs_epic_image_lookup(i, &cache)).cloned().collect();

    let client = http_client();
    refresh_epic_image_cache(&client, &endpoints.catalog, access_token, &to_look_up, &mut cache, gate);
    if gate.check() != Err(Stop::Wiping) {
        crate::json_io::write_json(&images_path, &Value::Object(cache.clone()))?;
    }

    let mut checked = 0;
    for (n, item_id) in pending.iter().enumerate() {
        if gate.check().is_err() {
            break;
        }
        if let Some(key) = epic_art_key(item_id) {
            if download_epic_art_item(fetcher, &art_dir, &key, item_id, &cache) {
                checked += 1;
            }
        }
        progress(moth_core::sync::progress("epic", SyncPhase::Art, (n + 1) as u32, pending.len() as u32));
    }
    Ok(checked)
}

fn epic_art_key(item_id: &str) -> Option<String> {
    sanitize_art_key(&format!("epic:{item_id}"))
}

fn unsettled_epic_ids(ids: Vec<String>, art_dir: &Path, limit: Option<usize>) -> Vec<String> {
    let index = ArtIndex::scan(art_dir);
    let mut pending: Vec<String> = ids.into_iter().filter(|i| epic_art_key(i).is_some_and(|key| !store_art_settled(art_dir, &key, &index))).collect();
    pending.truncate(limit.unwrap_or(usize::MAX));
    pending
}

fn merge_images_into_cache(images: HashMap<String, Option<String>>, cache: &mut serde_json::Map<String, Value>) {
    for (item_id, url) in images {
        cache.insert(item_id, url.map(Value::String).unwrap_or(Value::Null));
    }
}

fn refresh_epic_image_cache(client: &reqwest::blocking::Client, catalog: &str, access_token: &str, to_look_up: &[String], cache: &mut serde_json::Map<String, Value>, gate: &Gate) {
    for batch in to_look_up.chunks(40) {
        if gate.check().is_err() {
            break;
        }
        match fetch_catalog_images(client, catalog, access_token, batch) {
            Ok(images) => merge_images_into_cache(images, cache),
            Err(e) => log::warn!("Epic art: catalog lookup failed for a batch ({e}), left for next run"),
        }
    }
}

fn download_epic_art_item(fetcher: &dyn Fetcher, art_dir: &Path, key: &str, item_id: &str, cache: &serde_json::Map<String, Value>) -> bool {
    match cache.get(item_id) {
        Some(Value::String(url)) => settle_store_art(fetcher, url, art_dir, key),
        Some(Value::Null) => {
            mark_miss(art_dir, key, MissKind::Store);
            true
        }
        _ => false,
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

#[cfg(test)]
#[path = "fetch_answer_tests.rs"]
mod answer_tests;

#[cfg(test)]
#[path = "fetch_cap_tests.rs"]
mod cap_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn epic_cursor(target: &str) -> Option<String> {
        reqwest::Url::parse(&format!("http://stub{target}")).ok()?.query_pairs().find(|(k, _)| k == "cursor").map(|(_, v)| v.into_owned())
    }

    fn epic_page(ids: std::ops::Range<usize>, next: Option<&str>, token: Option<&str>) -> String {
        let records: Vec<Value> = ids.map(|i| json!({"catalogItemId": format!("item{i}")})).collect();
        let mut meta = serde_json::Map::new();
        if let Some(n) = next {
            meta.insert("nextCursor".into(), json!(n));
        }
        if let Some(t) = token {
            meta.insert("stateToken".into(), json!(t));
        }
        json!({"records": records, "responseMetadata": meta}).to_string()
    }

    fn epic_catalog_answer(target: &str) -> String {
        let url = reqwest::Url::parse(&format!("http://stub{target}")).unwrap();
        let map: serde_json::Map<String, Value> = url.query_pairs().filter(|(k, _)| k == "id").map(|(_, v)| (v.to_string(), json!({"title": format!("Title {v}")}))).collect();
        Value::Object(map).to_string()
    }

    fn epic_stub(pages: impl Fn(Option<String>) -> (u16, String) + Send + Sync + 'static) -> crate::stub_http::Stub {
        crate::stub_http::serve(move |target| {
            if target.starts_with("/catalog/") {
                (200, epic_catalog_answer(target))
            } else {
                pages(epic_cursor(target))
            }
        })
    }

    fn epic_ep(stub: &crate::stub_http::Stub) -> EpicEndpoints {
        EpicEndpoints { library: stub.base.clone(), catalog: stub.base.clone() }
    }

    fn epic_auth() -> Value {
        json!({"access_token": "tok"})
    }

    #[test]
    fn epic_library_follows_every_page_and_looks_titles_up_in_batches_of_forty() {
        let stub = epic_stub(|cursor| match cursor.as_deref() {
            None => (200, epic_page(0..50, Some("c2"), Some("state1"))),
            Some("c2") => (200, epic_page(50..100, Some("c3"), None)),
            Some("c3") => (200, epic_page(95..130, None, None)),
            Some(_) => (404, String::new()),
        });
        let got = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).unwrap();
        assert_eq!(got.games.len(), 130);
        assert_eq!(got.games["epic:item129"].name, "Title item129");
        assert_eq!(got.state_token.as_deref(), Some("state1"));
        assert_eq!(stub.count("/library/api/public/items"), 3);
        assert_eq!(stub.count("/catalog/api/shared/bulk/items"), 4);
    }

    #[test]
    fn epic_library_records_keep_their_app_names_for_the_play_time_answer() {
        let stub = epic_stub(|_| (200, json!({"records": [{"catalogItemId": "item1", "appName": "Sugar"}, {"catalogItemId": "item2", "appName": ""}, {"catalogItemId": "item3"}, {"appName": "Orphan"}], "responseMetadata": {}}).to_string()));
        let names = fetch_epic_app_names(&epic_ep(&stub), &epic_auth(), &Gate::default()).unwrap();
        assert_eq!(names, HashMap::from([("Sugar".to_string(), "item1".to_string())]));
        assert_eq!(stub.count("/catalog/"), 0, "no title lookups for the names alone");
        let got = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).unwrap();
        assert_eq!(got.app_names.len(), 1);
    }

    #[test]
    fn epic_library_with_a_failing_second_page_is_an_error_without_a_partial_set() {
        let stub = epic_stub(|cursor| match cursor.as_deref() {
            None => (200, epic_page(0..10, Some("SECRETCURSOR"), None)),
            Some(_) => (500, String::new()),
        });
        let err = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).err().unwrap();
        assert!(!format!("{err:#}").contains("SECRETCURSOR"));
        assert_eq!(stub.count("/catalog/"), 0);
    }

    #[test]
    fn a_failed_catalog_batch_keeps_stored_names_and_the_rest_of_the_reload_still_applies() {
        let stub = crate::stub_http::serve(|target| if target.starts_with("/catalog/") { (500, String::new()) } else { (200, epic_page(0..3, None, Some("tok"))) });
        let known = HashMap::from([("epic:item0".to_string(), "Real Zero".to_string()), ("epic:item1".to_string(), "Real One".to_string())]);
        let got = fetch_epic_library_keeping(&epic_ep(&stub), &epic_auth(), None, &known, &Gate::default()).unwrap();
        assert_eq!(got.games.len(), 3, "ownership is applied");
        assert_eq!((got.games["epic:item0"].name.as_str(), got.games["epic:item1"].name.as_str()), ("Real Zero", "Real One"), "a failed batch never replaces a stored name");
        assert_eq!(got.games["epic:item2"].name, "Epic item2", "only a never-seen id is a placeholder");
        assert_eq!(got.unconfirmed.len(), 3, "so the next sync asks again");
    }

    #[test]
    fn only_the_batch_that_failed_loses_its_titles() {
        let stub = crate::stub_http::serve(|target| {
            if target.starts_with("/catalog/") {
                if target.contains("id=item45") { (500, String::new()) } else { (200, epic_catalog_answer(target)) }
            } else {
                (200, epic_page(0..50, None, None))
            }
        });
        let got = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).unwrap();
        assert_eq!((got.games["epic:item0"].name.as_str(), got.games["epic:item45"].name.as_str()), ("Title item0", "Epic item45"));
        assert!(!got.unconfirmed.contains("epic:item0") && got.unconfirmed.contains("epic:item45"));
    }

    #[test]
    fn an_id_the_catalog_does_not_name_keeps_its_stored_name() {
        let stub = crate::stub_http::serve(|target| if target.starts_with("/catalog/") { (200, "{}".to_string()) } else { (200, epic_page(0..2, None, None)) });
        let known = HashMap::from([("epic:item0".to_string(), "Real Name".to_string())]);
        let got = fetch_epic_library_keeping(&epic_ep(&stub), &epic_auth(), None, &known, &Gate::default()).unwrap();
        assert_eq!(got.games["epic:item0"].name, "Real Name");
        assert_eq!(got.games["epic:item1"].name, "Epic item1");
    }

    #[test]
    fn epic_install_paths_accept_any_drive_letter_case_and_follow_dosdevices() {
        let dir = std::env::temp_dir().join(format!("moth-epic-drive-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let prefix = dir.join("pfx");
        let games = dir.join("games");
        for p in [prefix.join("drive_c/Program Files/Epic Games/A"), prefix.join("dosdevices"), games.join("X")] {
            std::fs::create_dir_all(p).unwrap();
        }
        let manifest = prefix.join("drive_c/ProgramData/Epic/UnrealEngineLauncher");
        std::fs::create_dir_all(&manifest).unwrap();
        let list = json!({"InstallationList": [
            {"ItemId": "lower", "InstallLocation": "c:\\Program Files\\Epic Games\\A"},
            {"ItemId": "upper", "InstallLocation": "C:\\Program Files\\Epic Games\\A"},
            {"ItemId": "other", "InstallLocation": "D:\\X"},
            {"ItemId": "unmapped", "InstallLocation": "E:\\X"},
            {"ItemId": "nodrive", "InstallLocation": "Games\\X"}
        ]});
        std::fs::write(manifest.join("LauncherInstalled.dat"), list.to_string()).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&games, prefix.join("dosdevices/d:")).unwrap();
        let got = epic_installed_dirs(prefix.to_str());
        let mut ids: Vec<_> = got.keys().cloned().collect();
        ids.sort();
        #[cfg(unix)]
        assert_eq!(ids, ["lower", "other", "upper"]);
        #[cfg(unix)]
        assert_eq!(got["other"], games.join("X"));
        assert_eq!(wine_install_dir(&prefix, "c:\\A\\..\\..\\etc"), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn epic_library_stops_on_a_repeated_cursor() {
        let stub = epic_stub(|_| (200, epic_page(0..5, Some("same"), None)));
        assert!(fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).is_err());
        assert_eq!(stub.count("/library/api/public/items"), 2);
    }

    #[test]
    fn epic_library_stops_at_the_page_cap() {
        let stub = epic_stub(|cursor| {
            let n = cursor.map_or(0, |c| c.trim_start_matches('n').parse::<usize>().unwrap());
            (200, epic_page(n..n + 1, Some(&format!("n{}", n + 1)), None))
        });
        assert!(fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).is_err());
        assert_eq!(stub.count("/library/api/public/items"), EPIC_MAX_PAGES);
        assert_eq!(stub.count("/catalog/"), 0);
    }

    fn gog_page(ids: std::ops::Range<usize>, total_pages: i64) -> String {
        let products: Vec<Value> = ids.map(|i| json!({"id": i, "title": format!("G{i}")})).collect();
        json!({"products": products, "totalPages": total_pages}).to_string()
    }

    #[test]
    fn gog_library_follows_its_pages() {
        let stub = crate::stub_http::serve(|t| if t.contains("page=2") { (200, gog_page(3..5, 2)) } else { (200, gog_page(0..3, 2)) });
        let got = gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).unwrap();
        assert_eq!(got.len(), 5);
    }

    #[test]
    fn gog_library_with_an_inflated_page_count_stops_without_paging() {
        let stub = crate::stub_http::serve(|_| (200, gog_page(0..3, 1_000_000)));
        assert!(gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).is_err());
        assert_eq!(stub.count("getFilteredProducts"), 1);
    }

    #[test]
    fn gog_library_stops_on_a_repeated_page() {
        let stub = crate::stub_http::serve(|_| (200, gog_page(0..3, 90)));
        assert!(gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).is_err());
        assert_eq!(stub.count("getFilteredProducts"), 2);
    }

    #[test]
    fn a_gog_page_without_a_readable_page_count_is_an_error_not_a_single_page() {
        for body in [r#"{"products": []}"#, r#"{"products": [], "totalPages": "3"}"#, r#"{"products": [], "totalPages": null}"#] {
            let stub = crate::stub_http::serve(move |_| (200, body.to_string()));
            assert!(gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).is_err(), "{body}");
        }
    }

    #[test]
    fn an_empty_gog_page_before_the_last_is_an_error() {
        let stub = crate::stub_http::serve(|t| if t.contains("page=2") { (200, gog_page(3..5, 3)) } else { (200, gog_page(0..0, 3)) });
        assert!(gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).is_err());
    }

    #[test]
    fn gog_achievements_without_a_user_id_skip_quietly_and_ask_nothing() {
        let dir = appdetails_dir("gognouser");
        let stub = crate::stub_http::serve(|_| (200, "{}".to_string()));
        let ids = vec!["gog:1".to_string()];
        for auth in [json!({"access_token": "t"}), json!({"access_token": "t", "user_id": ""}), json!({"access_token": "t", "user_id": null})] {
            assert_eq!(fetch_gog_achievements_at(&stub.base, Duration::ZERO, &dir, &auth, &ids, None, &Gate::default(), &|_| {}).unwrap(), (0, None));
        }
        assert_eq!(stub.requests().len(), 0);
        fetch_gog_achievements_at(&stub.base, Duration::ZERO, &dir, &json!({"access_token": "t", "user_id": 9}), &ids, None, &Gate::default(), &|_| {}).unwrap();
        assert!(stub.requests().iter().any(|r| r.contains("/users/9/")), "a numeric user id is used as text");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_token_client_does_not_follow_a_redirect() {
        let stub = crate::stub_http::serve_raw(|target| if target.starts_with("/token") { crate::stub_http::Answer::redirect("/elsewhere") } else { crate::stub_http::Answer::json("{}") });
        let resp = token_client().unwrap().get(format!("{}/token", stub.base)).send().unwrap();
        assert_eq!(resp.status().as_u16(), 302);
        assert_eq!(stub.count("/elsewhere"), 0, "the redirect target is never requested");
    }

    #[test]
    fn a_gog_page_without_products_is_an_error_not_an_empty_library() {
        let stub = crate::stub_http::serve(|_| (200, "{}".to_string()));
        assert!(gog_library_request(&stub.base, &json!({"access_token": "t"}), &Gate::default()).is_err());
        let empty = crate::stub_http::serve(|_| (200, gog_page(0..0, 1)));
        assert!(gog_library_request(&empty.base, &json!({"access_token": "t"}), &Gate::default()).unwrap().is_empty());
    }

    #[test]
    fn an_epic_answer_without_records_or_metadata_is_an_error() {
        for body in ["{}", r#"{"records": []}"#, r#"{"responseMetadata": {}}"#] {
            let stub = epic_stub(move |_| (200, body.to_string()));
            assert!(fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).is_err(), "{body}");
        }
    }

    #[test]
    fn a_library_answer_of_another_shape_is_typed_unreadable_and_nothing_else_is() {
        use crate::store_unreadable::is_unreadable;
        let auth = json!({"access_token": "t"});
        let gog = |answer: fn(&str) -> crate::stub_http::Answer| {
            let stub = crate::stub_http::serve_raw(answer);
            gog_library_request(&stub.base, &auth, &Gate::default()).err().expect("an error")
        };
        assert!(is_unreadable(&gog(|_| crate::stub_http::Answer::json("<html>not a library</html>"))), "a page that is not JSON");
        assert!(is_unreadable(&gog(|_| crate::stub_http::Answer::json(r#"{"items": [], "totalPages": 1}"#))), "a renamed list");
        let moved = gog(|t| if t.starts_with("/account/") { crate::stub_http::Answer::redirect("/login") } else { crate::stub_http::Answer::json("<html>sign in</html>") });
        assert!(!is_unreadable(&moved), "the sign-in page after a redirect is a sign-in problem");
        assert_eq!(moth_core::error_catalog::classify(&moved.to_string(), moth_core::error_catalog::Source::Store), Some(moth_core::error_catalog::CatalogKind::StoreLoginExpired), "{moved}");
        assert!(!is_unreadable(&gog(|_| crate::stub_http::Answer::status(401))), "a refused token");
        assert!(!is_unreadable(&gog(|_| crate::stub_http::Answer::status(429))), "a rate limit");
        assert!(!is_unreadable(&gog(|_| crate::stub_http::Answer::json(r#"{"error": "invalid_token"}"#))), "GOG's own error object");

        let epic = |body: &'static str| {
            let stub = epic_stub(move |_| (200, body.to_string()));
            fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).err().unwrap()
        };
        assert!(is_unreadable(&epic("<html></html>")) && is_unreadable(&epic(r#"{"records": {}, "responseMetadata": {}}"#)));
        let refused = epic(r#"{"errorCode": "errors.com.epicgames.common.authentication.token_verification_failed"}"#);
        assert!(!is_unreadable(&refused), "{refused:#}");
        let dead = fetch_owned_games_from("http://127.0.0.1:1/IPlayerService/GetOwnedGames/v1/", "KEY", "1").unwrap_err();
        assert!(!is_unreadable(&dead), "a network error");
    }

    #[test]
    fn gog_achievements_stop_after_a_run_of_failures() {
        let dir = appdetails_dir("gogrun");
        let stub = crate::stub_http::serve(|_| (500, String::new()));
        let ids: Vec<String> = (0..20).map(|i| format!("gog:{i}")).collect();
        let got = fetch_gog_achievements_at(&stub.base, Duration::ZERO, &dir, &json!({"access_token": "t", "user_id": "9"}), &ids, None, &Gate::default(), &|_| {}).unwrap();
        assert_eq!(got.0, 0);
        assert_eq!(stub.requests().len(), crate::steam_stats::MAX_FAILURES_IN_A_ROW as usize);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn gog_achievements_stop_at_the_first_429() {
        let dir = appdetails_dir("gogstop429");
        let stub = crate::stub_http::serve(|_| (429, String::new()));
        let ids: Vec<String> = (0..20).map(|i| format!("gog:{i}")).collect();
        fetch_gog_achievements_at(&stub.base, Duration::ZERO, &dir, &json!({"access_token": "t", "user_id": "9"}), &ids, None, &Gate::default(), &|_| {}).unwrap();
        assert_eq!(stub.requests().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_empty_epic_library_is_an_empty_set() {
        let stub = epic_stub(|_| (200, epic_page(0..0, None, None)));
        let got = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).unwrap();
        assert!(got.games.is_empty() && got.state_token.is_none());
        assert_eq!(stub.count("/catalog/"), 0);
    }

    #[test]
    fn an_epic_cursor_travels_as_an_encoded_query_value() {
        let odd = "a+b/c=d&e f%";
        let stub = epic_stub(move |cursor| match cursor.as_deref() {
            None => (200, epic_page(0..1, Some(odd), None)),
            Some(c) if c == odd => (200, epic_page(1..2, None, None)),
            Some(_) => (400, String::new()),
        });
        let got = fetch_epic_library_from(&epic_ep(&stub), &epic_auth(), None).unwrap();
        assert_eq!(got.games.len(), 2);
        let second = stub.requests().into_iter().find(|r| r.contains("cursor=")).unwrap();
        assert!(second.contains("cursor=a%2Bb%2Fc%3Dd%26e") && !second.contains("&e f"));
    }

    #[test]
    fn epic_state_answers_count_only_when_clearly_valid() {
        for (answer, valid) in [
            (json!({"valid": true}), true),
            (json!({"valid": false}), false),
            (json!({"status": "VALID"}), true),
            (json!({"state": "unchanged"}), true),
            (json!({"status": "expired"}), false),
            (json!({"valid": "yes"}), false),
            (json!("valid"), false),
            (json!({}), false),
        ] {
            assert_eq!(epic_state_answer_is_valid(&answer), valid, "{answer}");
        }
    }

    const KEY: &str = "SECRETKEY0123456789ABCDEF01234567";

    /// Answers one request with `reply` (raw HTTP) on a local port; `None` closes the connection unanswered.
    fn one_shot_server(reply: Option<&'static str>) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/games", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            if let Ok((mut conn, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = conn.read(&mut buf);
                if let Some(reply) = reply {
                    let _ = conn.write_all(reply.as_bytes());
                }
            }
        });
        url
    }

    #[test]
    fn a_failed_steam_request_never_puts_the_key_in_its_error() {
        let refused = "http://127.0.0.1:1/games".to_string();
        let dropped = one_shot_server(None);
        let server_error = one_shot_server(Some("HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"));
        let garbage = one_shot_server(Some("HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope"));
        for url in [refused, dropped, server_error, garbage] {
            let err = fetch_owned_games_from(&url, KEY, "76561198000000000").unwrap_err();
            let text = format!("{err:#} {err:?}");
            assert!(!text.contains(KEY) && !text.contains("key="), "{text}");
        }
    }

    #[test]
    fn a_public_library_of_no_games_is_empty_and_an_answer_without_a_count_reads_as_private() {
        let body = |json: &str| format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}", json.len());
        let empty: &'static str = Box::leak(body("{\"response\":{\"game_count\":0}}").into_boxed_str());
        let hidden: &'static str = Box::leak(body("{\"response\":{}}").into_boxed_str());
        assert!(fetch_owned_games_from(&one_shot_server(Some(empty)), KEY, "76561198000000000").unwrap().is_empty());
        assert_eq!(fetch_owned_games_from(&one_shot_server(Some(hidden)), KEY, "76561198000000000").unwrap_err().to_string(), moth_core::steam_public::PRIVATE_ERROR);
    }

    #[test]
    fn the_gog_login_url_is_the_documented_client_flow() {
        let url = reqwest::Url::parse(&gog_login_url()).unwrap();
        assert_eq!(url.as_str().split('?').next(), Some("https://auth.gog.com/auth"));
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], "46899977096215655");
        assert_eq!(q["redirect_uri"], "https://embed.gog.com/on_login_success?origin=client");
        assert_eq!((q["response_type"].as_str(), q["layout"].as_str()), ("code", "galaxy"));
    }

    fn login_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-login-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn json_refusal(status: u16, body: &'static str) -> crate::stub_http::Stub {
        crate::stub_http::serve(move |_| (status, body.to_string()))
    }

    fn saved_login(name: &str, file: &str) -> std::path::PathBuf {
        let dir = login_dir(name);
        std::fs::write(dir.join(file), r#"{"refresh_token":"r1","access_token":"a1"}"#).unwrap();
        dir
    }

    fn refresh_both(dir: &std::path::Path, base: &str) -> [Result<Option<Value>>; 2] {
        let wiping = crate::wiping::Wiping::default();
        [gog_refresh_at(dir, &wiping, &format!("{base}/token")), epic_refresh_at(dir, &wiping, &format!("{base}/token"))]
    }

    #[test]
    fn a_token_rotated_while_a_delete_is_still_cancellable_is_saved() {
        let wiping = crate::wiping::Wiping::default();
        let started = wiping.clone();
        let stub = crate::stub_http::serve(move |_| {
            started.begin();
            (200, r#"{"access_token":"a2","refresh_token":"r2","expires_in":3600}"#.to_string())
        });
        let dir = saved_login("rotated-during-delete", "gog_auth.json");
        let fresh = gog_refresh_at(&dir, &wiping, &format!("{}/token", stub.base)).unwrap();
        assert!(fresh.is_some(), "the delete had not passed its point of no return");
        let saved = crate::secrets::load(&dir.join("gog_auth.json")).unwrap().unwrap();
        assert!(String::from_utf8_lossy(&saved).contains("r2"), "the rotated refresh token is kept, so a cancelled delete costs no sign-in");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_a_rejected_refresh_token_reads_as_an_expired_login() {
        for status in [400u16, 401] {
            let stub = json_refusal(status, r#"{"error":"invalid_grant"}"#);
            let dir = saved_login("rejected", "gog_auth.json");
            std::fs::copy(dir.join("gog_auth.json"), dir.join("epic_auth.json")).unwrap();
            for answer in refresh_both(&dir, &stub.base) {
                assert!(answer.unwrap().is_none(), "{status} means sign in again");
            }
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_server_error_or_a_rate_limit_is_an_error_that_does_not_say_expired() {
        for status in [429u16, 500, 503, 403] {
            let stub = json_refusal(status, "");
            let dir = saved_login("transient", "gog_auth.json");
            std::fs::copy(dir.join("gog_auth.json"), dir.join("epic_auth.json")).unwrap();
            for answer in refresh_both(&dir, &stub.base) {
                let message = format!("{:#}", answer.unwrap_err());
                assert!(message.contains(&status.to_string()), "{message}");
                assert_eq!(moth_core::error_catalog::classify(&message, moth_core::error_catalog::Source::Store), None, "{message}");
            }
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn an_unreachable_store_is_an_error_not_an_expired_login() {
        let dir = saved_login("offline", "gog_auth.json");
        std::fs::copy(dir.join("gog_auth.json"), dir.join("epic_auth.json")).unwrap();
        for answer in refresh_both(&dir, "http://127.0.0.1:1") {
            let message = format!("{:#}", answer.unwrap_err());
            assert!(message.contains("couldn't reach"), "{message}");
            assert_eq!(moth_core::error_catalog::classify(&message, moth_core::error_catalog::Source::Store), None);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_good_refresh_saves_the_new_login_and_epic_keeps_only_what_it_needs() {
        let stub = json_refusal(200, r#"{"refresh_token":"r2","access_token":"a2","account_id":"acct","big":"x"}"#);
        let dir = saved_login("good", "gog_auth.json");
        std::fs::copy(dir.join("gog_auth.json"), dir.join("epic_auth.json")).unwrap();
        let [gog, epic] = refresh_both(&dir, &stub.base);
        assert_eq!(gog.unwrap().unwrap()["access_token"], "a2");
        assert_eq!(epic.unwrap().unwrap()["access_token"], "a2", "the caller gets the whole answer");
        let gog_saved: Value = serde_json::from_slice(&crate::secrets::load(&dir.join("gog_auth.json")).unwrap().unwrap()).unwrap();
        let epic_saved: Value = serde_json::from_slice(&crate::secrets::load(&dir.join("epic_auth.json")).unwrap().unwrap()).unwrap();
        assert_eq!(gog_saved["access_token"], "a2");
        assert_eq!((epic_saved["refresh_token"].as_str(), epic_saved.get("access_token"), epic_saved.get("big")), (Some("r2"), None, None));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_refresh_that_finishes_after_a_disconnect_does_not_bring_the_login_back() {
        let dir = saved_login("race", "gog_auth.json");
        let (root, data) = (dir.clone(), dir.clone());
        let stub = crate::stub_http::serve(move |_| {
            let conn = rusqlite::Connection::open_in_memory().unwrap();
            crate::disconnect::disconnect(crate::disconnect::DisconnectStore::Gog, &crate::wiping::Wiping::default(), &root, &data, &conn).unwrap();
            (200, r#"{"refresh_token":"r2","access_token":"a2"}"#.to_string())
        });
        let error = gog_refresh_at(&dir, &crate::wiping::Wiping::default(), &format!("{}/token", stub.base)).unwrap_err();
        assert!(format!("{error:#}").contains("disconnected"));
        assert!(!crate::secrets::exists(&dir.join("gog_auth.json")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_refresh_refused_after_a_disconnect_reports_moved_and_without_one_reports_expired() {
        let wiping = crate::wiping::Wiping::default();
        let dir = saved_login("refused-moved", "gog_auth.json");
        let (root, data) = (dir.clone(), dir.clone());
        let stub = crate::stub_http::serve(move |_| {
            let conn = rusqlite::Connection::open_in_memory().unwrap();
            crate::disconnect::disconnect(crate::disconnect::DisconnectStore::Gog, &crate::wiping::Wiping::default(), &root, &data, &conn).unwrap();
            (400, r#"{"error":"invalid_grant"}"#.to_string())
        });
        assert!(matches!(gog_refresh_gen_at(&dir, &wiping, &format!("{}/token", stub.base)).unwrap(), Refresh::Moved));
        assert!(matches!(gog_refresh_gen_at(&dir, &wiping, &format!("{}/token", stub.base)).unwrap(), Refresh::Moved), "a missing sign-in is a move, not a failure");
        let _ = std::fs::remove_dir_all(dir);

        let dir = saved_login("refused-still", "gog_auth.json");
        let stub = crate::stub_http::serve(|_| (400, r#"{"error":"invalid_grant"}"#.to_string()));
        assert!(matches!(gog_refresh_gen_at(&dir, &wiping, &format!("{}/token", stub.base)).unwrap(), Refresh::Expired));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_refresh_that_started_before_a_new_sign_in_does_not_overwrite_it() {
        let dir = saved_login("relogin", "gog_auth.json");
        let (login_dir, token) = (dir.clone(), crate::stub_http::serve(|_| (200, r#"{"access_token":"B","refresh_token":"RB"}"#.to_string())));
        let base = token.base.clone();
        let stub = crate::stub_http::serve(move |_| {
            gog_login_at(&base, &login_dir, "abc", &crate::wiping::Wiping::default()).unwrap();
            (200, r#"{"refresh_token":"RA2","access_token":"A2"}"#.to_string())
        });
        let error = gog_refresh_at(&dir, &crate::wiping::Wiping::default(), &format!("{}/token", stub.base)).unwrap_err();
        assert!(format!("{error:#}").contains("disconnected"));
        let saved = read_saved_auth(&dir.join("gog_auth.json")).unwrap();
        assert_eq!(saved["refresh_token"], "RB");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_epic_sign_in_takes_the_code_out_of_the_page_it_was_pasted_from() {
        let dir = login_dir("epic-paste");
        let stub = json_refusal(200, r#"{"access_token":"AT","refresh_token":"RT"}"#);
        epic_login_at(&stub.base, &dir, r#"{"redirectUrl":"https://localhost/launcher/authorized?code=abc123","authorizationCode":"abc123","sid":null}"#, &crate::wiping::Wiping::default()).unwrap();
        assert!(stub.heads().iter().any(|h| h.ends_with("code=abc123&token_type=eg1")), "{:?}", stub.heads());
        assert!(epic_login_at(&stub.base, &dir, "not a code!", &crate::wiping::Wiping::default()).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_epic_sign_in_clears_the_saved_state_of_the_old_account() {
        let dir = login_dir("epic-state");
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        conn.execute("INSERT INTO epic_state VALUES ('a', 'tok', '2026-01-01T00:00:00+00:00')", []).unwrap();
        let stub = json_refusal(200, r#"{"access_token":"AT","refresh_token":"RT"}"#);
        epic_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM epic_state", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_epic_sign_in_is_saved_even_when_the_old_state_cannot_be_cleared() {
        let dir = login_dir("epic-state-fails");
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        conn.execute("INSERT INTO epic_state VALUES ('a', 'tok', '2026-01-01T00:00:00+00:00')", []).unwrap();
        conn.execute_batch("CREATE TRIGGER keep_epic_state BEFORE DELETE ON epic_state BEGIN SELECT RAISE(ABORT, 'locked'); END;").unwrap();
        let stub = json_refusal(200, r#"{"access_token":"AT","refresh_token":"RT"}"#);
        epic_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
        assert_eq!(read_saved_auth(&dir.join("epic_auth.json")).unwrap()["refresh_token"], "RT");
        assert_eq!(conn.query_row("SELECT count(*) FROM epic_state", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_refresh_overtaken_by_a_sign_in_reports_moved_and_a_fresh_one_carries_its_generation() {
        let dir = saved_login("moved", "gog_auth.json");
        let stub = json_refusal(200, r#"{"refresh_token":"r2","access_token":"a2"}"#);
        let wiping = crate::wiping::Wiping::default();
        let before = crate::disconnect::generation(&dir, "gog");
        match gog_refresh_gen_at(&dir, &wiping, &format!("{}/token", stub.base)).unwrap() {
            Refresh::Fresh { generation, .. } => assert_eq!(generation, before),
            _ => panic!("expected a fresh sign-in"),
        }
        let (login_dir, token) = (dir.clone(), crate::stub_http::serve(|_| (200, r#"{"access_token":"B","refresh_token":"RB"}"#.to_string())));
        let base = token.base.clone();
        let racing = crate::stub_http::serve(move |_| {
            gog_login_at(&base, &login_dir, "abc", &crate::wiping::Wiping::default()).unwrap();
            (200, r#"{"refresh_token":"RA2","access_token":"A2"}"#.to_string())
        });
        assert!(matches!(gog_refresh_gen_at(&dir, &wiping, &format!("{}/token", racing.base)).unwrap(), Refresh::Moved));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_gog_refusal_shows_its_error_and_description() {
        let stub = json_refusal(400, r#"{"error":"invalid_grant","error_description":"Authorization code has expired"}"#);
        let dir = login_dir("gog-400");
        let err = gog_login_at(&stub.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err();
        assert_eq!(format!("{err:#}"), "HTTP 400 Bad Request (invalid_grant: Authorization code has expired)");
        assert!(!dir.join("gog_auth.json").exists());
        assert_eq!(stub.count("code=abc123"), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_gog_refusal_with_an_html_body_or_a_500_gives_only_the_status() {
        let html = crate::stub_http::serve_raw(|_| crate::stub_http::Answer { status: 400, body: b"<html>Bad request abc123</html>".to_vec(), content_type: "text/html", location: None });
        let dir = login_dir("gog-html");
        assert_eq!(format!("{:#}", gog_login_at(&html.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err()), "HTTP 400 Bad Request");
        let boom = json_refusal(500, "");
        assert_eq!(format!("{:#}", gog_login_at(&boom.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err()), "HTTP 500 Internal Server Error");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_gog_refusal_that_echoes_the_code_or_the_secret_has_it_removed() {
        let echo = crate::stub_http::serve(|target| {
            let code = target.split("code=").nth(1).and_then(|s| s.split('&').next()).unwrap_or_default();
            (400, format!(r#"{{"error":"invalid_grant","error_description":"no such code {code} for {GOG_CLIENT_SECRET}"}}"#))
        });
        let dir = login_dir("gog-echo");
        let text = format!("{:#}", gog_login_at(&echo.base, &dir, "https://embed.gog.com/on_login_success?origin=client&code=SECRETCODE42", &crate::wiping::Wiping::default()).unwrap_err());
        assert_eq!(text, "HTTP 400 Bad Request (invalid_grant: [removed])");
        let text = format!("{:#}", gog_login_at(&echo.base, &dir, "SECRETCODE42", &crate::wiping::Wiping::default()).unwrap_err());
        assert!(!text.contains("SECRETCODE42") && !text.contains(GOG_CLIENT_SECRET) && !text.contains("127.0.0.1"), "{text}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_login_that_finishes_during_a_wipe_saves_nothing() {
        let dir = login_dir("wipe");
        let stub = json_refusal(200, r#"{"access_token":"AT","refresh_token":"RT"}"#);
        let wiping = crate::wiping::Wiping::default();
        wiping.begin();
        assert!(gog_login_at(&stub.base, &dir, "abc", &wiping).is_err());
        assert!(epic_login_at(&stub.base, &dir, "abc", &wiping).is_err());
        assert!(!dir.join("gog_auth.json").exists() && !dir.join("epic_auth.json").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn gog_and_epic_exchanges_send_the_moth_user_agent() {
        let dir = login_dir("ua");
        let stub = json_refusal(200, r#"{"access_token":"AT"}"#);
        gog_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
        epic_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
        let heads = stub.heads();
        assert_eq!(heads.len(), 2);
        let expected = format!("moth/{} (+https://github.com/getmoth/moth)", env!("CARGO_PKG_VERSION"));
        for head in heads {
            assert!(head.to_ascii_lowercase().contains(&format!("user-agent: {expected}")), "{head}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn auth_files_are_owner_only_even_over_a_stale_world_readable_temp() {
        use std::os::unix::fs::PermissionsExt;
        let dir = login_dir("auth-mode");
        let tmp = dir.join("epic_auth.json.tmp");
        std::fs::write(&tmp, "old").unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644)).unwrap();
        save_auth(&dir.join("epic_auth.json"), &json!({"refresh_token": "RT"})).unwrap();
        assert_eq!(std::fs::metadata(dir.join("epic_auth.json")).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(!tmp.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_epic_sign_in_keeps_only_what_fits_windows_credential_manager() {
        let big = "A".repeat(5000);
        let body = format!(r#"{{"access_token":"{big}","refresh_token":"RT","refresh_expires_at":"later","account_id":"acct","id_token":"{big}"}}"#);
        let stub = json_refusal(200, Box::leak(body.into_boxed_str()));
        let dir = login_dir("epic-slim");
        epic_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
        let saved = std::fs::read_to_string(dir.join("epic_auth.json")).unwrap();
        assert!(saved.len() < 2560 && saved.contains("RT") && !saved.contains("access_token"), "{saved}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_gog_success_is_saved() {
        let stub = json_refusal(200, r#"{"access_token":"AT","refresh_token":"RT"}"#);
        let dir = login_dir("gog-ok");
        gog_login_at(&stub.base, &dir, "abc", &crate::wiping::Wiping::default()).unwrap();
        assert!(std::fs::read_to_string(dir.join("gog_auth.json")).unwrap().contains("RT"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unreachable_gog_host_is_a_network_error_without_the_address() {
        let dir = login_dir("gog-down");
        let text = format!("{:#}", gog_login_at("http://127.0.0.1:1", &dir, "SECRETCODE42", &crate::wiping::Wiping::default()).unwrap_err());
        assert!(!text.contains("SECRETCODE42") && !text.contains("127.0.0.1"), "{text}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_epic_refusal_shows_its_reason_and_never_the_code() {
        let stub = crate::stub_http::serve(|_| (400, r#"{"errorCode":"x","error":"invalid_grant","errorMessage":"Sorry the authorization code abc123 was not found"}"#.to_string()));
        let dir = login_dir("epic-400");
        let text = format!("{:#}", epic_login_at(&stub.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err());
        assert_eq!(text, "HTTP 400 Bad Request (invalid_grant: [removed])");
        let html = crate::stub_http::serve_raw(|_| crate::stub_http::Answer { status: 403, body: b"<html></html>".to_vec(), content_type: "text/html", location: None });
        assert_eq!(format!("{:#}", epic_login_at(&html.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err()), "HTTP 403 Forbidden");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_epic_refusal_with_a_plain_reason_is_shown() {
        let stub = json_refusal(400, r#"{"error":"invalid_grant","error_description":"Authorization code has expired"}"#);
        let dir = login_dir("epic-plain");
        assert_eq!(format!("{:#}", epic_login_at(&stub.base, &dir, "abc123", &crate::wiping::Wiping::default()).unwrap_err()), "HTTP 400 Bad Request (invalid_grant: Authorization code has expired)");
        assert!(stub.heads()[0].starts_with("POST /account/api/oauth/token"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_gog_client_credentials_have_the_shape_gog_issues() {
        assert_eq!(GOG_CLIENT_ID.len(), 17);
        assert!(GOG_CLIENT_ID.bytes().all(|b| b.is_ascii_digit()));
        assert_eq!(GOG_CLIENT_SECRET.len(), 64);
        assert!(GOG_CLIENT_SECRET.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn scrub_drops_the_url_with_its_secrets() {
        let err = reqwest::blocking::Client::new().get("http://127.0.0.1:1/token").query(&[("refresh_token", "RT-SECRET-123")]).send().unwrap_err();
        assert!(err.to_string().contains("RT-SECRET-123"), "premise: reqwest shows the URL");
        assert!(!format!("{:#}", scrub(err)).contains("RT-SECRET-123"));
    }

    fn make_epic_prefix(dir: &Path, install_location: &str, item_id: &str) -> PathBuf {
        let manifest_dir = dir.join("drive_c").join("ProgramData").join("Epic").join("UnrealEngineLauncher");
        std::fs::create_dir_all(&manifest_dir).unwrap();
        let manifest = serde_json::json!({"InstallationList": [{"InstallLocation": install_location, "ItemId": item_id}]});
        std::fs::write(manifest_dir.join("LauncherInstalled.dat"), manifest.to_string()).unwrap();
        dir.to_path_buf()
    }

    #[test]
    fn epic_installed_dirs_matches_real_manifest_shape() {
        let dir = std::env::temp_dir().join(format!("moth-fetch-epic-{}", std::process::id()));
        let install_location = r"C:\Program Files\Epic Games\ZenlessZoneZero";
        make_epic_prefix(&dir, install_location, "825cd0b5286c404289d456d47561cc1a");
        // The install folder itself has to actually exist for the entry to count.
        std::fs::create_dir_all(dir.join("drive_c").join("Program Files").join("Epic Games").join("ZenlessZoneZero")).unwrap();

        let dirs = epic_installed_dirs(Some(dir.to_str().unwrap()));
        std::fs::remove_dir_all(&dir).ok();

        let install_dir = dirs.get("825cd0b5286c404289d456d47561cc1a").expect("item id present");
        assert_eq!(install_dir, &dir.join("drive_c").join("Program Files").join("Epic Games").join("ZenlessZoneZero"));
    }

    #[test]
    fn epic_installed_dirs_skips_entries_whose_folder_is_gone() {
        let dir = std::env::temp_dir().join(format!("moth-fetch-epic-missing-{}", std::process::id()));
        make_epic_prefix(&dir, r"C:\Program Files\Epic Games\Ghost", "ghost-id");
        // Deliberately not creating the install folder.

        let dirs = epic_installed_dirs(Some(dir.to_str().unwrap()));
        std::fs::remove_dir_all(&dir).ok();
        assert!(dirs.is_empty());
    }

    #[test]
    fn epic_installed_dirs_no_prefix_returns_empty() {
        assert!(epic_installed_dirs(None).is_empty());
    }

    #[test]
    fn epic_installed_ids_none_means_unknown_not_nothing_installed() {
        assert_eq!(epic_installed_ids(None), None);
        assert_eq!(epic_installed_ids(Some("/nonexistent/prefix")), None);
    }





    #[test]
    fn parse_genres_reads_descriptions_and_defaults_to_empty() {
        let data = serde_json::json!({"genres": [{"id": "1", "description": "Action"}, {"id": "23", "description": "Indie"}]});
        assert_eq!(parse_genres(&data), vec!["Action".to_string(), "Indie".to_string()]);
        assert!(parse_genres(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn needs_genre_fetch_skips_non_steam_appids_and_stops_once_cached() {
        let mut store = serde_json::Map::new();
        assert!(!needs_genre_fetch("gog:123", &store));
        assert!(needs_genre_fetch("782330", &store));
        store.insert("782330".to_string(), serde_json::json!({"genres": [], "fetched_at": "2026-10-14"}));
        assert!(!needs_genre_fetch("782330", &store));
    }

    #[test]
    fn extract_release_date_reads_date_and_coming_soon() {
        let data = serde_json::json!({"release_date": {"coming_soon": false, "date": "Sep 25, 2026"}});
        assert_eq!(extract_release_date(&data), Some(("Sep 25, 2026".to_string(), false)));
    }

    #[test]
    fn extract_release_date_none_when_field_missing() {
        assert_eq!(extract_release_date(&serde_json::json!({})), None);
    }

    #[test]
    fn extract_release_date_keeps_placeholder_text_and_coming_soon_true() {
        // Caching the raw text (even unparseable) is needed for needs_release_date_fetch's gate and honest display -- only the gate decides retryability.
        assert_eq!(extract_release_date(&serde_json::json!({"release_date": {"coming_soon": true, "date": "Coming soon"}})), Some(("Coming soon".to_string(), true)));
        assert_eq!(extract_release_date(&serde_json::json!({"release_date": {"coming_soon": true, "date": ""}})), Some(("".to_string(), true)));
    }

    #[test]
    fn resolve_appdetails_entry_matches_by_data_steam_appid_not_envelope_key() {
        // Reproduced live against the real Steam API: requesting 570 returns an envelope keyed 2120612, body's data.steam_appid is still 570.
        let payload = serde_json::json!({"2120612": {"success": true, "data": {"steam_appid": 570, "genres": [{"description": "Action"}]}}});
        let entry = resolve_appdetails_entry(&payload, "570").expect("should resolve despite the mismatched envelope key");
        assert_eq!(entry["steam_appid"], 570);
    }

    #[test]
    fn resolve_appdetails_entry_none_when_unsuccessful() {
        let payload = serde_json::json!({"570": {"success": false}});
        assert_eq!(resolve_appdetails_entry(&payload, "570"), None);
    }

    #[test]
    fn resolve_appdetails_entry_none_when_success_absent() {
        assert_eq!(resolve_appdetails_entry(&serde_json::json!({"570": {}}), "570"), None);
    }

    #[test]
    fn resolve_appdetails_entry_none_for_ambiguous_multi_entry_payload() {
        let payload = serde_json::json!({
            "1": {"success": true, "data": {"steam_appid": 111}},
            "2": {"success": true, "data": {"steam_appid": 222}},
        });
        assert_eq!(resolve_appdetails_entry(&payload, "570"), None);
    }

    #[test]
    fn apply_appdetails_result_err_writes_nothing_and_does_not_count_as_checked() {
        // The critical bug: an unresolved/unsuccessful lookup used to be silently treated as "success, no genres" and cached as such.
        let mut store = serde_json::Map::new();
        let mut release_dates = serde_json::Map::new();
        let ok = apply_appdetails_result(Err(anyhow!("no matching entry")), "2026-09-25", "570", "Dota 2", &mut store, &mut release_dates);
        assert!(!ok, "an unresolved lookup must not count as checked");
        assert!(!store.contains_key("570"), "must not write an empty genre list for an appid that was never actually looked up successfully");
        assert!(!release_dates.contains_key("570"));
    }

    #[test]
    fn a_wishlisted_steam_dlc_keeps_its_base_game_with_its_release() {
        let (mut store, mut release_dates) = (serde_json::Map::new(), serde_json::Map::new());
        let data = serde_json::json!({"type": "dlc", "release_date": {"coming_soon": true, "date": "Coming soon"}, "fullgame": {"appid": "292030", "name": "The Witcher 3: Wild Hunt"}});
        assert!(apply_appdetails_result(Ok(data), "2026-11-19", "5006530", "Songs of the Past", &mut store, &mut release_dates));
        assert_eq!(release_dates["5006530"]["base"], serde_json::json!({"appid": "292030", "name": "The Witcher 3: Wild Hunt"}));
        assert_eq!(release_dates["5006530"]["dlc"], true);
    }

    #[test]
    fn apply_appdetails_result_ok_with_no_genres_field_still_caches_the_real_success() {
        // Distinguish "Steam says this app genuinely has no genres" (cache it) from "we failed to read the response" (never cache it).
        let mut store = serde_json::Map::new();
        let mut release_dates = serde_json::Map::new();
        let ok = apply_appdetails_result(Ok(serde_json::json!({})), "2026-09-25", "570", "Dota 2", &mut store, &mut release_dates);
        assert!(ok);
        assert_eq!(store["570"]["genres"], serde_json::json!([]));
    }

    #[test]
    fn appdetails_keeps_steams_type_and_old_entries_without_one_are_asked_again_once_a_day() {
        let (mut store, mut dates) = (serde_json::Map::new(), serde_json::Map::new());
        assert!(apply_appdetails_result(Ok(serde_json::json!({"type": "DLC", "genres": [{"description": "Action"}]})), "2026-10-14", "7", "X", &mut store, &mut dates));
        assert_eq!(store["7"]["type"], "dlc");
        assert!(apply_appdetails_result(Ok(serde_json::json!({})), "2026-10-14", "8", "Y", &mut store, &mut dates));
        assert_eq!(store["8"]["type"], "unknown", "a success with no type is settled, not asked for again");
        store.insert("9".into(), serde_json::json!({"genres": ["RPG"], "fetched_at": "2026-09-01"}));
        assert!(needs_type_fetch("9", &store, "2026-10-14"));
        assert!(!needs_type_fetch("7", &store, "2026-10-14") && !needs_type_fetch("gog:1", &store, "2026-10-14") && !needs_type_fetch("404", &store, "2026-10-14"));
        assert!(!apply_appdetails_result(Err(anyhow!("HTTP 502")), "2026-10-14", "9", "Z", &mut store, &mut dates));
        assert!(!needs_type_fetch("9", &store, "2026-10-14"), "a failed ask waits until tomorrow");
        assert!(needs_type_fetch("9", &store, "2026-10-15"));
        assert_eq!(store["9"]["genres"], serde_json::json!(["RPG"]), "the old genres are untouched");
    }

    #[test]
    fn a_refresh_whose_answer_leaves_a_field_out_keeps_what_was_there() {
        let (mut store, mut dates) = (serde_json::Map::new(), serde_json::Map::new());
        let full = serde_json::json!({"type": "game", "genres": [{"description": "Action"}], "categories": [{"id": 2}], "platforms": {"windows": true}});
        assert!(apply_appdetails_result(Ok(full), "2026-10-15", "7", "X", &mut store, &mut dates));
        assert!(apply_appdetails_result(Ok(serde_json::json!({"type": "game"})), "2026-10-16", "7", "X", &mut store, &mut dates));
        assert_eq!((&store["7"]["genres"], &store["7"]["categories"], &store["7"]["platforms"]), (&serde_json::json!(["Action"]), &serde_json::json!([2]), &serde_json::json!(["windows"])));
        assert_eq!(store["7"]["fetched_at"], "2026-10-16");
        assert!(apply_appdetails_result(Ok(serde_json::json!({"type": "game", "genres": []})), "2026-10-17", "7", "X", &mut store, &mut dates));
        assert_eq!(store["7"]["genres"], serde_json::json!([]), "an answer that says no genres is believed");
    }

    #[test]
    fn appdetails_keeps_categories_and_platforms_and_entries_without_them_are_asked_again() {
        let (mut store, mut dates) = (serde_json::Map::new(), serde_json::Map::new());
        let data = serde_json::json!({"type": "game", "categories": [{"id": 2, "description": "Single-player"}, {"id": 38, "description": "Online Co-op"}, {"description": "no id"}], "platforms": {"windows": true, "mac": false, "linux": true}});
        assert!(apply_appdetails_result(Ok(data), "2026-10-15", "7", "X", &mut store, &mut dates));
        assert_eq!((&store["7"]["categories"], &store["7"]["platforms"]), (&serde_json::json!([2, 38]), &serde_json::json!(["linux", "windows"])), "keys in JSON order; the Library orders them");
        assert!(!needs_type_fetch("7", &store, "2026-10-15"));
        store.insert("8".into(), serde_json::json!({"genres": [], "type": "game", "fetched_at": "2026-10-01"}));
        assert!(needs_type_fetch("8", &store, "2026-10-15"), "cached before categories were kept");
    }

    fn appdetails_games(ids: &[(&str, i64)]) -> HashMap<String, crate::repo::OwnedGame> {
        ids.iter().map(|(id, minutes)| (id.to_string(), crate::repo::OwnedGame { name: format!("Game {id}"), playtime_minutes: *minutes, installed: None })).collect()
    }

    fn appdetails_ok(id: &str) -> (u16, String) {
        (200, json!({ id: {"success": true, "data": {"steam_appid": id.parse::<u64>().unwrap(), "type": "game", "release_date": {"coming_soon": false, "date": "Sep 25, 2020"}}}}).to_string())
    }

    fn at(day: &str, hour: u32) -> chrono::DateTime<chrono::Local> {
        use chrono::TimeZone;
        let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap();
        chrono::Local.from_local_datetime(&d.and_hms_opt(hour, 0, 0).unwrap()).unwrap()
    }

    fn appdetails_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-appdetails-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn run_appdetails(stub: &crate::stub_http::Stub, dir: &Path, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>, now: chrono::DateTime<chrono::Local>) -> AppdetailsSummary {
        fetch_appdetails_cache_at(&stub.base, Duration::ZERO, now, dir, games, limit, &Gate::default()).unwrap()
    }

    fn appid_of(target: &str) -> String {
        target.split("appids=").nth(1).unwrap().split('&').next().unwrap().to_string()
    }

    #[test]
    fn a_failed_appdetails_lookup_waits_one_two_four_then_seven_days_and_success_clears_it() {
        let dir = appdetails_dir("backoff");
        let games = appdetails_games(&[("10", 5)]);
        let healthy = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = healthy.clone();
        let stub = crate::stub_http::serve(move |t| if flag.load(std::sync::atomic::Ordering::SeqCst) { appdetails_ok(&appid_of(t)) } else { (500, String::new()) });
        assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 9)).failed, 1);
        assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 18)).failed, 0, "same day: not asked again");
        assert_eq!(stub.count("appids=10"), 1);
        assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-02", 9)).failed, 1);
        assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-03", 9)).failed, 0, "second failure waits two days");
        assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-04", 9)).failed, 1);
        assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-07", 9)).failed, 0, "third failure waits four days");
        assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-08", 9)).failed, 1);
        let failures: Value = crate::json_io::read_json(&dir.join("appdetails_failures.json")).unwrap();
        assert_eq!(failures["apps"]["10"]["retry_on"], "2026-10-15", "capped at seven days");
        healthy.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-15", 9)).checked, 1);
        let failures: Value = crate::json_io::read_json(&dir.join("appdetails_failures.json")).unwrap();
        assert!(failures["apps"].get("10").is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_permanently_failing_app_does_not_starve_the_others_under_a_limit() {
        let dir = appdetails_dir("rotate");
        let games = appdetails_games(&[("10", 900), ("20", 5)]);
        let stub = crate::stub_http::serve(|t| if appid_of(t) == "10" { (404, String::new()) } else { appdetails_ok(&appid_of(t)) });
        assert_eq!(run_appdetails(&stub, &dir, &games, Some(1), at("2026-10-01", 9)).failed, 1);
        assert_eq!(run_appdetails(&stub, &dir, &games, Some(1), at("2026-10-01", 10)).checked, 1);
        assert_eq!((stub.count("appids=10"), stub.count("appids=20")), (1, 1));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_appdetails_answer_is_read_at_most_one_byte_past_its_cap() {
        use std::io::Read;
        let cap = APPDETAILS_MAX_BYTES;
        assert_eq!(appdetails_body(std::io::repeat(b'a').take(cap), "10").unwrap().len() as u64, cap);
        let over = appdetails_body(std::io::repeat(b'a').take(cap + 1), "10").unwrap_err().to_string();
        assert_eq!(over, "Steam's answer for 10 is larger than 2 MB");
        assert!(appdetails_body(std::io::repeat(b'a'), "10").is_err(), "no length given: still stops one byte past the cap");
    }

    #[test]
    fn an_oversize_appdetails_answer_is_an_error_and_stores_nothing() {
        let dir = appdetails_dir("oversize");
        let games = appdetails_games(&[("10", 5)]);
        let padding = "x".repeat(APPDETAILS_MAX_BYTES as usize);
        let body = json!({"10": {"success": true, "data": {"steam_appid": 10, "type": "game", "genres": [{"description": "Action"}], "release_date": {"coming_soon": false, "date": "Sep 25, 2020"}, "about_the_game": padding}}}).to_string();
        let stub = crate::stub_http::serve(move |_| (200, body.clone()));
        let err = fetch_appdetails(&reqwest::blocking::Client::new(), &stub.base, "10").unwrap_err().to_string();
        assert_eq!(err, "Steam's answer for 10 is larger than 2 MB");
        let got = run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 9));
        assert_eq!((got.checked, got.failed), (0, 1));
        for file in ["genres.json", "release_dates.json"] {
            let map: Value = crate::json_io::read_json(&dir.join(file)).unwrap();
            assert!(map.get("10").is_none(), "{file} untouched");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_429_ends_the_batch_and_pauses_later_runs_until_retry_after_passes() {
        let dir = appdetails_dir("limited");
        let games = appdetails_games(&[("10", 9), ("20", 8), ("30", 7)]);
        let limited = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let flag = limited.clone();
        let stub = crate::stub_http::serve(move |t| if flag.load(std::sync::atomic::Ordering::SeqCst) { (429, String::new()) } else { appdetails_ok(&appid_of(t)) });
        let got = run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 9));
        assert_eq!((got.checked, got.failed), (0, 0), "a 429 is not the app's failure");
        assert_eq!(stub.requests().len(), 1, "the loop stopped after the first 429");
        limited.store(false, std::sync::atomic::Ordering::SeqCst);
        run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 9));
        assert_eq!(stub.requests().len(), 1, "inside the pause nothing is asked");
        assert_eq!(run_appdetails(&stub, &dir, &games, None, at("2026-10-01", 11)).checked, 3);
        let failures: Value = crate::json_io::read_json(&dir.join("appdetails_failures.json")).unwrap();
        assert!(failures.get("paused_until").is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn retry_after_is_read_in_seconds_and_bounded() {
        let mut h = reqwest::header::HeaderMap::new();
        assert_eq!(retry_after_secs(&h), DEFAULT_PAUSE_SECS);
        h.insert(reqwest::header::RETRY_AFTER, "120".parse().unwrap());
        assert_eq!(retry_after_secs(&h), 120);
        h.insert(reqwest::header::RETRY_AFTER, "999999999".parse().unwrap());
        assert_eq!(retry_after_secs(&h), MAX_PAUSE_SECS);
        h.insert(reqwest::header::RETRY_AFTER, "soon".parse().unwrap());
        assert_eq!(retry_after_secs(&h), DEFAULT_PAUSE_SECS);
    }

    fn gog_run(stub: &crate::stub_http::Stub, dir: &Path) -> usize {
        fetch_gog_achievements_at(&stub.base, Duration::ZERO, dir, &json!({"access_token": "t", "user_id": "9"}), &["gog:1".to_string()], None, &Gate::default(), &|_| {}).unwrap().0
    }

    fn gog_seed(dir: &Path) {
        let history = json!([{"at": "2026-09-01", "unlocked": 3}]);
        crate::json_io::write_json(&dir.join("achievements.json"), &json!({"gog:1": {"unlocked": 3, "total": 10, "fetched_at": "2026-09-01", "history": history}})).unwrap();
    }

    #[test]
    fn a_failed_gog_achievements_answer_keeps_the_cached_entry_and_its_history() {
        for status in [429, 500, 401] {
            let dir = appdetails_dir(&format!("gog{status}"));
            gog_seed(&dir);
            let stub = crate::stub_http::serve(move |_| (status, String::new()));
            assert_eq!(gog_run(&stub, &dir), 0);
            let doc: Value = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
            assert_eq!(doc["gog:1"]["total"], 10, "{status}");
            assert_eq!(doc["gog:1"]["fetched_at"], "2026-09-01", "{status}: not marked fetched today");
            assert_eq!(doc["gog:1"]["history"].as_array().unwrap().len(), 1);
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn an_empty_gog_list_keeps_old_counts_once_and_a_second_agreeing_answer_clears_them() {
        let dir = appdetails_dir("gogempty");
        gog_seed(&dir);
        let stub = crate::stub_http::serve(|_| (200, r#"{"items": []}"#.to_string()));
        gog_run(&stub, &dir);
        let doc: Value = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
        assert_eq!((doc["gog:1"]["total"].clone(), doc["gog:1"]["none_seen"].clone()), (json!(10), json!(1)));
        gog_run(&stub, &dir);
        let doc: Value = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
        assert!(doc["gog:1"]["total"].is_null());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_valid_gog_list_replaces_the_entry_and_extends_the_history() {
        let dir = appdetails_dir("gogok");
        gog_seed(&dir);
        let stub = crate::stub_http::serve(|_| (200, r#"{"items": [{"date_unlocked": "x"}, {"date_unlocked": null}]}"#.to_string()));
        assert_eq!(gog_run(&stub, &dir), 1);
        let doc: Value = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
        assert_eq!((doc["gog:1"]["unlocked"].clone(), doc["gog:1"]["total"].clone(), doc["gog:1"]["history"].as_array().unwrap().len()), (json!(1), json!(2), 2));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_gog_404_for_a_game_never_seen_with_achievements_settles_it_for_the_day() {
        let dir = appdetails_dir("gog404");
        let stub = crate::stub_http::serve(|_| (404, String::new()));
        assert_eq!(gog_run(&stub, &dir), 1);
        let doc: Value = crate::json_io::read_json(&dir.join("achievements.json")).unwrap();
        assert!(doc["gog:1"]["total"].is_null() && doc["gog:1"]["fetched_at"].is_string());
        std::fs::remove_dir_all(&dir).ok();
    }

    const TODAY: &str = "2026-11-07";

    #[test]
    fn an_upcoming_date_is_asked_again_once_a_day_and_not_twice_on_the_same_day() {
        let mut dates = serde_json::Map::new();
        dates.insert("1".to_string(), serde_json::json!({"date": "Jan 1, 2027", "coming_soon": true, "fetched_at": "2026-11-06"}));
        assert!(needs_release_date_fetch("1", &dates, TODAY));
        dates.insert("1".to_string(), serde_json::json!({"date": "Jan 1, 2027", "coming_soon": true, "fetched_at": TODAY}));
        assert!(!needs_release_date_fetch("1", &dates, TODAY));
        dates.insert("2".to_string(), serde_json::json!({"date": "Q1 2027", "coming_soon": true, "fetched_at": TODAY}));
        assert!(!needs_release_date_fetch("2", &dates, TODAY), "an unparseable date is also asked once a day");
    }

    #[test]
    fn needs_release_date_fetch_ignores_non_steam_appids() {
        assert!(!needs_release_date_fetch("gog:123", &serde_json::Map::new(), TODAY));
        assert!(!needs_release_date_fetch("local:foo", &serde_json::Map::new(), TODAY));
    }

    #[test]
    fn needs_release_date_fetch_true_when_nothing_cached_yet() {
        assert!(needs_release_date_fetch("1145350", &serde_json::Map::new(), TODAY));
    }

    #[test]
    fn needs_release_date_fetch_false_once_a_real_date_is_cached() {
        let mut dates = serde_json::Map::new();
        dates.insert("1145350".to_string(), serde_json::json!({"date": "Sep 25, 2026", "coming_soon": false, "fetched_at": "2026-09-25"}));
        assert!(!needs_release_date_fetch("1145350", &dates, TODAY));
    }

    #[test]
    fn needs_release_date_fetch_true_when_still_coming_soon_with_placeholder_text() {
        // The bug this fix targets: "Q1 2026"/"TBD" used to be cached as if resolved and never retried again.
        let mut dates = serde_json::Map::new();
        dates.insert("1145350".to_string(), serde_json::json!({"date": "Q1 2026", "coming_soon": true, "fetched_at": "2026-09-25"}));
        assert!(needs_release_date_fetch("1145350", &dates, TODAY));
    }

    #[test]
    fn needs_release_date_fetch_true_when_date_parses_but_coming_soon_is_still_true() {
        let mut dates = serde_json::Map::new();
        dates.insert("1145350".to_string(), serde_json::json!({"date": "Jan 1, 2027", "coming_soon": true, "fetched_at": "2026-09-25"}));
        assert!(needs_release_date_fetch("1145350", &dates, TODAY));
    }





    #[test]
    fn needs_epic_image_lookup_true_when_not_cached() {
        assert!(needs_epic_image_lookup("abc", &serde_json::Map::new()));
    }

    #[test]
    fn needs_epic_image_lookup_true_when_cached_null() {
        // The exact regression this exists for: EPIC_IMAGE_TYPES used to
        // match nothing real, so every lookup cached null -- and a
        // key-presence-only check would treat that as done forever.
        let mut cache = serde_json::Map::new();
        cache.insert("abc".to_string(), Value::Null);
        assert!(needs_epic_image_lookup("abc", &cache));
    }

    #[test]
    fn needs_epic_image_lookup_false_once_a_url_is_cached() {
        let mut cache = serde_json::Map::new();
        cache.insert("abc".to_string(), serde_json::json!("https://cdn1.epicgames.com/x.jpg"));
        assert!(!needs_epic_image_lookup("abc", &cache));
    }

    #[test]
    fn fetch_catalog_images_prefers_tall_box_over_wide_box() {
        // Real catalog shape, from a live probe against the actual API: two
        // entries, each carrying DieselGameBox (wide) and DieselGameBoxTall
        // (portrait, the one we want as a cover).
        let images: HashMap<String, String> = HashMap::from([
            ("DieselGameBox".to_string(), "https://example.com/wide.jpg".to_string()),
            ("DieselGameBoxTall".to_string(), "https://example.com/tall.jpg".to_string()),
        ]);
        let url = EPIC_IMAGE_TYPES.iter().find_map(|t| images.get(*t).cloned());
        assert_eq!(url, Some("https://example.com/tall.jpg".to_string()));
    }

    #[test]
    fn achieved_treats_integer_one_and_bool_true_as_achieved() {
        assert!(achieved(&serde_json::json!({"achieved": 1})));
        assert!(achieved(&serde_json::json!({"achieved": true})));
        assert!(!achieved(&serde_json::json!({"achieved": 0})));
        assert!(!achieved(&serde_json::json!({"achieved": false})));
        assert!(!achieved(&serde_json::json!({})));
    }

    #[test]
    fn push_history_entry_replaces_same_day_entry_not_duplicates() {
        let existing = vec![serde_json::json!({"at": "2026-08-23", "unlocked": 5}), serde_json::json!({"at": "2026-08-24", "unlocked": 6})];
        let history = push_history_entry(&existing, "2026-08-24", 7);
        assert_eq!(history, vec![serde_json::json!({"at": "2026-08-23", "unlocked": 5}), serde_json::json!({"at": "2026-08-24", "unlocked": 7})]);
    }

    #[test]
    fn push_history_entry_appends_new_day() {
        let existing = vec![serde_json::json!({"at": "2026-08-23", "unlocked": 5})];
        let history = push_history_entry(&existing, "2026-08-24", 6);
        assert_eq!(history, vec![serde_json::json!({"at": "2026-08-23", "unlocked": 5}), serde_json::json!({"at": "2026-08-24", "unlocked": 6})]);
    }

    fn epic_owned(n: usize) -> HashMap<String, crate::repo::OwnedGame> {
        (0..n).map(|i| (format!("epic:item{i:03}"), crate::repo::OwnedGame { name: format!("Game {i}"), playtime_minutes: 0, installed: None })).collect()
    }

    fn epic_art_stub() -> crate::stub_http::Stub {
        let base = std::sync::Arc::new(std::sync::OnceLock::<String>::new());
        let seen = base.clone();
        let stub = crate::stub_http::serve_raw(move |target| {
            if let Some(name) = target.strip_prefix("/img/") {
                return if name.contains("broken") { crate::stub_http::Answer::status(500) } else { crate::stub_http::Answer::image(moth_core::art_image::samples::jpeg(600, 900)) };
            }
            let url = reqwest::Url::parse(&format!("http://stub{target}")).unwrap();
            let host = seen.get().cloned().unwrap_or_default();
            let map: serde_json::Map<String, Value> = url
                .query_pairs()
                .filter(|(k, _)| k == "id")
                .map(|(_, v)| {
                    let images = if v.contains("noimage") { json!([]) } else { json!([{"type": "DieselGameBoxTall", "url": format!("{host}/img/{v}")}]) };
                    (v.to_string(), json!({"keyImages": images}))
                })
                .collect();
            crate::stub_http::Answer::json(&Value::Object(map).to_string())
        });
        base.set(stub.base.clone()).unwrap();
        stub
    }

    fn art_files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir.join("art")).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        names.sort();
        names
    }

    fn steam_game(id: &str) -> HashMap<String, crate::repo::OwnedGame> {
        HashMap::from([(id.to_string(), crate::repo::OwnedGame { name: "S".into(), playtime_minutes: 1, installed: None })])
    }

    fn run_steam_art(stub: &crate::stub_http::Stub, dir: &Path, games: &HashMap<String, crate::repo::OwnedGame>) -> ArtSummary {
        fetch_art_from(&HttpFetcher::for_stub(&stub.base), &stub.base, dir, games, None, &Gate::default(), &|_| {}).unwrap()
    }

    #[test]
    fn an_html_page_served_as_steam_art_is_refused_and_never_becomes_a_portrait() {
        let dir = epic_art_dir("html");
        let stub = crate::stub_http::serve_raw(|_| crate::stub_http::Answer { content_type: "text/html", ..crate::stub_http::Answer::image(b"<html>Sign in to the wifi</html>".to_vec()) });
        run_steam_art(&stub, &dir, &steam_game("10"));
        assert!(art_files(&dir).iter().all(|n| !n.ends_with("_portrait.jpg") && !n.ends_with("_cover.jpg")), "{:?}", art_files(&dir));
        let sniffed = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::image(b"<html>Not a picture at all, served as an image type, long enough to pass any size gate".repeat(20)));
        run_steam_art(&sniffed, &dir, &steam_game("10"));
        assert!(art_files(&dir).iter().all(|n| !n.ends_with("_cover.jpg") && !n.ends_with("_portrait.jpg")), "magic bytes are checked");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn valid_steam_art_is_saved_atomically_as_the_store_cover() {
        let dir = epic_art_dir("valid");
        let stub = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::image(moth_core::art_image::samples::jpeg(600, 900)));
        let got = run_steam_art(&stub, &dir, &steam_game("10"));
        assert_eq!((got.checked, got.fully_cached), (1, 1));
        assert!(art_files(&dir).contains(&"10_cover.jpg".to_string()) && !art_files(&dir).iter().any(|n| n.ends_with(".part") || n.ends_with("_portrait.jpg")), "{:?}", art_files(&dir));
        let again = run_steam_art(&stub, &dir, &steam_game("10"));
        assert_eq!(again.checked, 0, "settled art is not asked for again");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_corrupt_existing_file_is_replaced_and_a_wrong_origin_is_never_requested() {
        let dir = epic_art_dir("corrupt");
        std::fs::create_dir_all(dir.join("art")).unwrap();
        std::fs::write(dir.join("art/10_portrait.jpg"), b"<html>error page</html>").unwrap();
        let stub = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::image(moth_core::art_image::samples::jpeg(600, 900)));
        run_steam_art(&stub, &dir, &steam_game("10"));
        assert!(art_files(&dir).contains(&"10_cover.jpg".to_string()) && !art_files(&dir).contains(&"10_portrait.jpg".to_string()), "{:?}", art_files(&dir));
        let off_list = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::image(moth_core::art_image::samples::jpeg(600, 900)));
        let elsewhere = epic_art_dir("offlist");
        fetch_art_from(&HttpFetcher::new(), &off_list.base, &elsewhere, &steam_game("11"), None, &Gate::default(), &|_| {}).unwrap();
        assert!(off_list.requests().is_empty(), "an address off the allow-list is never requested");
        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&elsewhere).ok();
    }

    #[test]
    fn a_failed_write_leaves_no_picture_behind() {
        let dir = epic_art_dir("truncated");
        std::fs::create_dir_all(dir.join("art")).unwrap();
        std::fs::create_dir(dir.join("art/10_cover.jpg.part")).unwrap();
        let stub = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::image(moth_core::art_image::samples::jpeg(600, 900)));
        let got = run_steam_art(&stub, &dir, &steam_game("10"));
        assert_eq!(got.fully_cached, 0);
        assert!(!dir.join("art/10_cover.jpg").exists(), "the target is only ever renamed into place");
        std::fs::remove_dir_all(&dir).ok();
    }

    fn epic_art_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-fetch-epic-art-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn run_epic_art(dir: &Path, stub: &crate::stub_http::Stub, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>) -> usize {
        let endpoints = EpicEndpoints { library: stub.base.clone(), catalog: stub.base.clone() };
        fetch_epic_art_with((&HttpFetcher::for_stub(&stub.base), &endpoints), dir, Some(&epic_auth()), games, limit, &Gate::default(), &|_| {}).unwrap()
    }

    fn portrait_count(dir: &Path) -> usize {
        std::fs::read_dir(dir.join("art")).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with("_cover.jpg")).count()
    }

    #[test]
    fn epic_art_without_a_limit_handles_every_pending_item_in_one_run() {
        let dir = epic_art_dir("all");
        let stub = epic_art_stub();
        assert_eq!(run_epic_art(&dir, &stub, &epic_owned(130), None), 130);
        assert_eq!(portrait_count(&dir), 130);
        assert_eq!(stub.count("/catalog/"), 4);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_explicit_epic_art_limit_still_limits_the_run() {
        let dir = epic_art_dir("limit");
        let stub = epic_art_stub();
        assert_eq!(run_epic_art(&dir, &stub, &epic_owned(110), Some(20)), 20);
        assert_eq!(portrait_count(&dir), 20);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn one_failed_epic_download_does_not_stop_the_rest() {
        let dir = epic_art_dir("failed");
        let stub = epic_art_stub();
        let mut games = epic_owned(5);
        games.insert("epic:broken1".into(), crate::repo::OwnedGame { name: "B".into(), playtime_minutes: 0, installed: None });
        assert_eq!(run_epic_art(&dir, &stub, &games, None), 5);
        assert_eq!(portrait_count(&dir), 5);
        assert!(!dir.join("art/epic_broken1_cover.jpg").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_epic_item_without_an_image_gets_a_miss_marker_and_a_failed_lookup_gets_nothing() {
        let dir = epic_art_dir("noimage");
        let stub = epic_art_stub();
        let mut games = epic_owned(1);
        games.insert("epic:noimage1".into(), crate::repo::OwnedGame { name: "N".into(), playtime_minutes: 0, installed: None });
        run_epic_art(&dir, &stub, &games, None);
        assert!(dir.join("art/epic_noimage1_cover.miss").exists() && !dir.join("art/epic_noimage1_cover.jpg").exists());
        let down = crate::stub_http::serve(|_| (500, String::new()));
        let dir2 = epic_art_dir("catalog-down");
        run_epic_art(&dir2, &down, &epic_owned(3), None);
        assert_eq!(portrait_count(&dir2), 0);
        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&dir2).ok();
    }

    #[test]
    fn a_catalog_image_lookup_that_is_refused_finds_nothing_and_raises_no_error() {
        let stub = crate::stub_http::serve(|_| (503, String::new()));
        let found = fetch_catalog_images(&http_client(), &stub.base, "token", &["a".to_string()]).unwrap();
        assert!(found.is_empty());
    }

    #[test]
    fn steam_art_the_server_does_not_have_is_marked_and_a_server_error_is_asked_again() {
        let dir = epic_art_dir("steam-miss");
        let missing = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::status(404));
        let got = run_steam_art(&missing, &dir, &steam_game("10"));
        assert_eq!((got.checked, got.fully_cached), (1, 1));
        assert!(dir.join("art/10_cover.miss").exists(), "{:?}", art_files(&dir));
        assert_eq!(run_steam_art(&missing, &dir, &steam_game("10")).checked, 0, "a fresh miss is not asked again");

        let retry = epic_art_dir("steam-retry");
        let down = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::status(500));
        let got = run_steam_art(&down, &retry, &steam_game("10"));
        assert_eq!((got.checked, got.fully_cached), (1, 0));
        assert!(!retry.join("art/10_cover.miss").exists(), "a server error leaves no marker");
        assert_eq!(run_steam_art(&down, &retry, &steam_game("10")).checked, 1, "asked again next run");
        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&retry).ok();
    }

    #[test]
    fn unsettled_epic_ids_skips_settled_ones_and_honours_the_limit() {
        let dir = epic_art_dir("unsettled");
        let art = dir.join("art");
        std::fs::create_dir_all(&art).unwrap();
        std::fs::write(art.join("epic_a_cover.jpg"), moth_core::art_image::samples::jpeg(600, 900)).unwrap();
        let ids = || vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(unsettled_epic_ids(ids(), &art, None), vec!["b".to_string(), "c".to_string()]);
        assert_eq!(unsettled_epic_ids(ids(), &art, Some(1)), vec!["b".to_string()]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_epic_manifest_that_is_not_json_means_installs_are_unknown() {
        let dir = epic_art_dir("badmanifest");
        let manifest = dir.join("drive_c/ProgramData/Epic/UnrealEngineLauncher");
        std::fs::create_dir_all(&manifest).unwrap();
        std::fs::write(manifest.join("LauncherInstalled.dat"), b"{ not json").unwrap();
        let prefix = dir.to_str().unwrap();
        assert!(epic_installed_dirs_read(Some(prefix)).is_none());
        assert!(epic_installed_ids(Some(prefix)).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }
}
