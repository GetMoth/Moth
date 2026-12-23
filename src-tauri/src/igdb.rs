//! IGDB as the second source of game lengths, after HowLongToBeat (`hltb.rs`): with the person's own
//! Twitch developer Client ID and Secret (`igdb_key.rs`), else through Moth's relay
//! (`moth_core::igdb::RELAY_URL`). Without a key and with an empty relay address no request is made at
//! all. The request bodies and the reading of the answers are `moth_core::igdb`.
//! https only, a timeout and a size cap on every call, redirects never followed, and nothing at all
//! while Moth's manifest pauses `igdb` (`updates::remote_off`). See src-tauri/README.md "HLTB".

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use moth_core::estimate::TimeSource;
use moth_core::igdb::{self, Lengths, Token};
use reqwest::header::{HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use rusqlite::Connection;
use serde_json::Value;

use crate::sync_control::Gate;

/// The name Moth's update manifest uses to pause every call to IGDB and Twitch.
pub const PAUSE: &str = "igdb";
const TIMEOUT: Duration = Duration::from_secs(30);
/// An answer larger than this is refused.
const MAX_BYTES: u64 = 1 << 20;
/// Time between two games; one game takes two or three requests, well under IGDB's four a second.
const LOOKUP_PACE: Duration = Duration::from_millis(1200);
/// A token is renewed this long before Twitch says it ends.
const TOKEN_MARGIN: Duration = Duration::from_secs(300);
const MAX_CONSECUTIVE_ERRORS: usize = 5;
/// How long a game IGDB answered without a main time waits before it is asked again.
const NO_MAIN_WAIT_DAYS: i64 = 7;

/// The person's Twitch developer application.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub client_id: String,
    pub client_secret: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Credentials { .. }")
    }
}

/// Where the calls go, how fast, and where their tokens and the relay's wait are kept. Tests point the
/// addresses at a local stub server and give each run its own token cache and wait.
pub struct IgdbEndpoints {
    pub token: String,
    pub api: String,
    /// Moth's relay, asked when the person has no key; empty means never.
    pub relay: String,
    pub pace: Duration,
    pub tokens: &'static TokenCache,
    pub relay_wait: &'static RelayWait,
}

impl IgdbEndpoints {
    pub fn production() -> Self {
        Self { token: igdb::TOKEN_URL.to_string(), api: igdb::API_BASE.to_string(), relay: igdb::RELAY_URL.to_string(), pace: LOOKUP_PACE, tokens: &TOKENS, relay_wait: &RELAY_WAIT }
    }
}

/// Why a call gave no answer. Never holds a URL, a header or a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetError {
    Paused,
    NotHttps,
    /// Twitch or IGDB refused the key (400 from the token call, 401 or 403).
    Refused,
    Status(u16),
    Unreachable,
    TooLarge,
    Unreadable,
    /// The relay answered 429: no lookup until this many seconds have passed.
    Busy(u64),
}

pub fn paused() -> bool {
    crate::updates::remote_off(PAUSE)
}

struct CachedToken {
    client_id: String,
    token_url: String,
    access_token: String,
    until: Instant,
}

/// Tokens by Client ID and token address, kept in memory only: one is cheap to ask for again.
#[derive(Default)]
pub struct TokenCache(Mutex<Vec<CachedToken>>);

impl TokenCache {
    pub const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Vec<CachedToken>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn forget(&self, client_id: &str, token_url: &str) {
        self.held().retain(|t| !(t.client_id == client_id && t.token_url == token_url));
    }

    /// Every cached token goes, for when the key is removed or replaced.
    pub fn clear(&self) {
        self.held().clear();
    }
}

/// The tokens of this run of Moth.
static TOKENS: TokenCache = TokenCache::new();

/// Until when the relay asked Moth to wait (its 429's `Retry-After`), in memory only.
#[derive(Default)]
pub struct RelayWait(Mutex<Option<Instant>>);

impl RelayWait {
    pub const fn new() -> Self {
        Self(Mutex::new(None))
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Option<Instant>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn waiting(&self) -> bool {
        self.held().is_some_and(|until| Instant::now() < until)
    }

    fn wait(&self, secs: u64) {
        *self.held() = Instant::now().checked_add(Duration::from_secs(secs));
    }
}

/// The relay's wait in this run of Moth.
static RELAY_WAIT: RelayWait = RelayWait::new();

/// Every token of this run of Moth goes, for when the key is removed or replaced.
pub fn forget_tokens() {
    TOKENS.clear();
}

fn allowed(url: &str) -> bool {
    url.starts_with("https://") || (cfg!(test) && url.starts_with("http://127.0.0.1:"))
}

fn client() -> Result<reqwest::blocking::Client, NetError> {
    reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(!cfg!(test))
        .timeout(TIMEOUT)
        .user_agent(format!("Moth/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| NetError::Unreachable)
}

/// The body as text, at most `MAX_BYTES`; a 401 or 403 is the key refused.
fn read(response: reqwest::blocking::Response) -> Result<String, NetError> {
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return Err(NetError::Refused);
    }
    if !response.status().is_success() {
        return Err(NetError::Status(status));
    }
    if response.content_length().is_some_and(|n| n > MAX_BYTES) {
        return Err(NetError::TooLarge);
    }
    let mut body = Vec::new();
    response.take(MAX_BYTES + 1).read_to_end(&mut body).map_err(|_| NetError::Unreachable)?;
    if body.len() as u64 > MAX_BYTES {
        return Err(NetError::TooLarge);
    }
    String::from_utf8(body).map_err(|_| NetError::Unreadable)
}

/// A new client-credentials token. The Client ID and Secret travel in the form body, never the URL.
pub fn fetch_token(http: &reqwest::blocking::Client, ep: &IgdbEndpoints, creds: &Credentials) -> Result<Token, NetError> {
    if paused() {
        return Err(NetError::Paused);
    }
    if !allowed(&ep.token) {
        return Err(NetError::NotHttps);
    }
    let form = [("client_id", creds.client_id.as_str()), ("client_secret", creds.client_secret.as_str()), ("grant_type", "client_credentials")];
    let response = http.post(&ep.token).form(&form).send().map_err(|_| NetError::Unreachable)?;
    let text = match read(response) {
        Err(NetError::Status(400)) => return Err(NetError::Refused),
        other => other?,
    };
    igdb::parse_token(&text).ok_or(NetError::Unreadable)
}

/// The cached token while it has time left, else a new one.
fn token(http: &reqwest::blocking::Client, ep: &IgdbEndpoints, creds: &Credentials) -> Result<String, NetError> {
    if let Some(t) = ep.tokens.held().iter().find(|t| t.client_id == creds.client_id && t.token_url == ep.token && Instant::now() < t.until) {
        return Ok(t.access_token.clone());
    }
    let fresh = fetch_token(http, ep, creds)?;
    let lasts = Duration::from_secs(fresh.expires_in).saturating_sub(TOKEN_MARGIN);
    ep.tokens.forget(&creds.client_id, &ep.token);
    let Some(until) = Instant::now().checked_add(lasts) else { return Ok(fresh.access_token) };
    ep.tokens.held().push(CachedToken { client_id: creds.client_id.clone(), token_url: ep.token.clone(), access_token: fresh.access_token.clone(), until });
    Ok(fresh.access_token)
}

/// One `POST /v4/<endpoint>` with the key in sensitive headers. A refused token is forgotten, so the
/// next call asks for a new one.
fn api(http: &reqwest::blocking::Client, ep: &IgdbEndpoints, creds: &Credentials, endpoint: &str, body: String) -> Result<String, NetError> {
    let url = format!("{}/{endpoint}", ep.api);
    if !allowed(&url) {
        return Err(NetError::NotHttps);
    }
    let bearer = token(http, ep, creds)?;
    let mut auth = HeaderValue::from_str(&format!("Bearer {bearer}")).map_err(|_| NetError::Unreadable)?;
    auth.set_sensitive(true);
    let mut id = HeaderValue::from_str(&creds.client_id).map_err(|_| NetError::Refused)?;
    id.set_sensitive(true);
    let response = http.post(&url).header("Client-ID", id).header(AUTHORIZATION, auth).header("Accept", "application/json").body(body).send().map_err(|_| NetError::Unreachable)?;
    let out = read(response);
    if out == Err(NetError::Refused) {
        ep.tokens.forget(&creds.client_id, &ep.token);
    }
    out
}

/// IGDB's lengths for one game: by its Steam appid when it is a Steam game IGDB knows, else by name.
/// `Ok(None)` when IGDB has no clear match or no times for it.
pub fn lookup(http: &reqwest::blocking::Client, ep: &IgdbEndpoints, creds: &Credentials, appid: &str, name: &str) -> Result<Option<Lengths>, NetError> {
    let ask = |endpoint: &str, body: String| api(http, ep, creds, endpoint, body);
    let by_steam = match igdb::steam_body(appid) {
        Some(body) => igdb::parse_steam(&ask("external_games", body)?),
        None => None,
    };
    let game = match by_steam {
        Some(id) => Some(id),
        None => match igdb::search_body(name) {
            Some(body) => igdb::parse_search(&ask("games", body)?, name),
            None => None,
        },
    };
    let Some(game) = game else { return Ok(None) };
    Ok(igdb::parse_times(&ask("game_time_to_beats", igdb::times_body(game))?, game))
}

/// How many games one bulk request to Moth's relay carries (matches `BULK_MAX_GAMES` in `worker/`).
const BULK_BATCH_SIZE: usize = 25;
/// Games without a Steam appid need a name search each; the relay does at most this many per request (`BULK_MAX_SEARCHES` in `worker/`).
const BULK_NAME_BATCH_SIZE: usize = 8;

fn parse_lengths_entry(entry: &Value) -> Result<Option<Lengths>, NetError> {
    let lengths = entry.get("lengths").filter(|l| l.is_null() || l.is_object()).ok_or(NetError::Unreadable)?;
    let hours = |field: &str| lengths.get(field).and_then(Value::as_f64).filter(|h| h.is_finite() && *h > 0.0);
    let found = Lengths { main: hours("main"), extra: hours("extra"), full: hours("full") };
    Ok((found.main.is_some() || found.extra.is_some() || found.full.is_some()).then_some(found))
}

fn relay_bulk_url(relay: &str) -> String {
    format!("{}/bulk", relay.trim_end_matches('/'))
}

fn relay_item(appid: &str, name: &str) -> Value {
    let mut request = serde_json::json!({ "name": name.chars().take(igdb::MAX_QUERY_CHARS).collect::<String>() });
    if igdb::steam_body(appid).is_some() {
        request["steam"] = appid.into();
    }
    request
}

/// The relay's lengths for one game. One request sends the name and, for a Steam game only, its appid;
/// the relay matches the game itself and answers only its three lengths in hours,
/// `{"lengths": {"main": .., "extra": .., "full": ..}}`, or `{"lengths": null}`.
fn relay_lookup(http: &reqwest::blocking::Client, ep: &IgdbEndpoints, appid: &str, name: &str) -> Result<Option<Lengths>, NetError> {
    if !allowed(&ep.relay) {
        return Err(NetError::NotHttps);
    }
    let request = relay_item(appid, name);
    let response = http.post(&ep.relay).header(CONTENT_TYPE, "application/json").body(request.to_string()).send().map_err(|_| NetError::Unreachable)?;
    if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(NetError::Busy(crate::fetch::retry_after_secs(response.headers())));
    }
    let answer: Value = serde_json::from_str(&read(response)?).map_err(|_| NetError::Unreadable)?;
    parse_lengths_entry(&answer)
}

#[derive(Debug, PartialEq)]
struct BulkAnswer {
    /// One slot per sent game: `Some(lengths)` when resolved, `None` when the relay did not get to it.
    results: Vec<Option<Option<Lengths>>>,
    retry_after: Option<u64>,
}

/// The relay's bulk lengths endpoint (`POST <relay>/bulk`): up to `BULK_BATCH_SIZE` games in one
/// request, sending only each game's name and, for Steam games, its Steam appid.
fn relay_lookup_bulk(http: &reqwest::blocking::Client, ep: &IgdbEndpoints, batch: &[(&str, &str)]) -> Result<BulkAnswer, NetError> {
    let url = relay_bulk_url(&ep.relay);
    if !allowed(&url) {
        return Err(NetError::NotHttps);
    }
    let games: Vec<Value> = batch.iter().map(|(appid, name)| relay_item(appid, name)).collect();
    let request = serde_json::json!({ "games": games });
    let response = http.post(&url).header(CONTENT_TYPE, "application/json").body(request.to_string()).send().map_err(|_| NetError::Unreachable)?;
    if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(NetError::Busy(crate::fetch::retry_after_secs(response.headers())));
    }
    let answer: Value = serde_json::from_str(&read(response)?).map_err(|_| NetError::Unreadable)?;
    let arr = answer.get("results").and_then(Value::as_array).ok_or(NetError::Unreadable)?;
    if arr.len() != batch.len() {
        return Err(NetError::Unreadable);
    }
    let mut results = Vec::with_capacity(arr.len());
    for item in arr {
        if item.is_null() {
            results.push(None);
        } else if item.is_object() {
            results.push(Some(parse_lengths_entry(item)?));
        } else {
            return Err(NetError::Unreadable);
        }
    }
    let retry_after = answer
        .get("retry_after")
        .and_then(Value::as_u64)
        .filter(|&s| s > 0)
        .map(|s| s.min(86_400));
    Ok(BulkAnswer { results, retry_after })
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct IgdbSummary {
    pub looked_up: usize,
    pub found: usize,
    pub failed: usize,
    /// The run stopped early: the key was refused, or `MAX_CONSECUTIVE_ERRORS` calls failed in a row.
    pub stopped: bool,
}

impl IgdbSummary {
    /// Counts only: no game names.
    pub fn log_line(&self) -> String {
        let mut line = format!("igdb: {} looked up, {} found", self.looked_up, self.found);
        if self.failed > 0 {
            line.push_str(&format!(", {} failed", self.failed));
        }
        if self.stopped {
            line.push_str(", stopped");
        }
        line
    }
}

pub struct FillRun<'a> {
    pub endpoints: &'a IgdbEndpoints,
    pub gate: &'a Gate,
    pub finished: &'a HashSet<String>,
    pub limit: Option<usize>,
    /// Games whose main-story time the person typed: theirs wins, so IGDB is not asked.
    pub typed: &'a HashSet<String>,
}

/// After HowLongToBeat's run: every game still without a main time (HowLongToBeat had no match, was
/// unreachable, or only knew the longer lengths) is looked up on IGDB, in `hltb::lookup_order`, with the
/// same limit and pace: with `key` when the person has one, else through the relay (in bulk batches of
/// up to `BULK_BATCH_SIZE`, falling back automatically to the single-game endpoint if the relay does
/// not expose `/bulk`). A found game's row becomes IGDB's; a game IGDB does not know, or a failed call,
/// leaves the row as it was. Stops at once when the key is refused or the relay answers 429 (no relay
/// lookup then until its `Retry-After` has passed), after `MAX_CONSECUTIVE_ERRORS` failures in a row,
/// or on Cancel. A game answered without a main time waits `NO_MAIN_WAIT_DAYS`, so a limited run moves
/// on to the games not asked yet.
pub fn fill_times(conn: &Connection, games: &HashMap<String, crate::repo::OwnedGame>, key: Option<&Credentials>, run: &FillRun) -> Result<IgdbSummary> {
    if paused() {
        return Ok(IgdbSummary::default());
    }
    fill_times_at(conn, games, key, run, chrono::Utc::now())
}

fn answered_since(conn: &Connection, since: chrono::DateTime<chrono::Utc>) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT appid FROM hltb_times WHERE igdb_checked_at > ?1")?;
    let rows = stmt.query_map([since.to_rfc3339()], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn fill_times_at(conn: &Connection, games: &HashMap<String, crate::repo::OwnedGame>, key: Option<&Credentials>, run: &FillRun, now: chrono::DateTime<chrono::Utc>) -> Result<IgdbSummary> {
    let mut summary = IgdbSummary::default();
    if key.is_none() && (run.endpoints.relay.is_empty() || run.endpoints.relay_wait.waiting()) {
        return Ok(summary);
    }
    let existing = crate::repo::load_hltb_times(conn)?;
    let answered = answered_since(conn, now - chrono::Duration::days(NO_MAIN_WAIT_DAYS))?;
    let missing: Vec<_> = games.iter().filter(|(appid, _)| !run.typed.contains(appid.as_str()) && !answered.contains(appid.as_str()) && existing.get(appid.as_str()).is_none_or(|e| e.main.is_none())).collect();
    let mut queue = crate::hltb::lookup_order(missing, run.finished);
    if key.is_none() {
        // Keyless relay path: drop names whose truncated prefix has nothing searchable before
        // applying `limit`, so unsearchable titles neither consume limit budget nor fail a batch with 422.
        queue.retain(|(_, g)| {
            let sent: String = g.name.chars().take(igdb::MAX_QUERY_CHARS).collect();
            igdb::search_body(&sent).is_some()
        });
    }
    queue.truncate(run.limit.unwrap_or(usize::MAX));
    if queue.is_empty() {
        return Ok(summary);
    }
    let Ok(http) = client() else { return Ok(summary) };

    let mut save_answer = |appid: &str, answer: Option<Lengths>| -> Result<()> {
        conn.prepare_cached("UPDATE hltb_times SET igdb_checked_at = ?2 WHERE appid = ?1")?.execute(rusqlite::params![appid, now.to_rfc3339()])?;
        let Some(found) = answer else { return Ok(()) };
        if found.main.is_some() || existing.get(appid).is_none_or(|e| e.extra.is_none() && e.full.is_none()) {
            summary.found += 1;
            crate::repo::upsert_time(conn, appid, [found.main, found.extra, found.full], false, TimeSource::Igdb)?;
        }
        Ok(())
    };

    let mut in_a_row = 0usize;
    let mut requests = 0usize;

    if let Some(creds) = key {
        for (appid, g) in queue {
            if run.gate.check().is_err() {
                break;
            }
            if requests > 0 {
                std::thread::sleep(run.endpoints.pace);
            }
            requests += 1;
            summary.looked_up += 1;
            match lookup(&http, run.endpoints, creds, appid, &g.name) {
                Ok(answer) => {
                    in_a_row = 0;
                    save_answer(appid, answer)?;
                }
                Err(NetError::Refused | NetError::Paused) => {
                    summary.failed += 1;
                    summary.stopped = true;
                    break;
                }
                Err(_) => {
                    in_a_row += 1;
                    summary.failed += 1;
                    if in_a_row >= MAX_CONSECUTIVE_ERRORS {
                        summary.stopped = true;
                        break;
                    }
                }
            }
        }
        return Ok(summary);
    }

    let mut use_bulk = true;
    let (steam, named): (Vec<_>, Vec<_>) = queue.into_iter().partition(|(appid, _)| igdb::steam_body(appid).is_some());
    for chunk in steam.chunks(BULK_BATCH_SIZE).chain(named.chunks(BULK_NAME_BATCH_SIZE)) {
        if run.gate.check().is_err() {
            break;
        }
        if use_bulk {
            if requests > 0 {
                std::thread::sleep(run.endpoints.pace);
            }
            requests += 1;
            let batch: Vec<(&str, &str)> = chunk.iter().map(|(a, g)| (a.as_str(), g.name.as_str())).collect();
            match relay_lookup_bulk(&http, run.endpoints, &batch) {
                Ok(answer) => {
                    in_a_row = 0;
                    for ((appid, _), item) in chunk.iter().zip(answer.results) {
                        if let Some(answer) = item {
                            summary.looked_up += 1;
                            save_answer(appid, answer)?;
                        }
                    }
                    if let Some(secs) = answer.retry_after {
                        run.endpoints.relay_wait.wait(secs);
                        summary.stopped = true;
                        break;
                    }
                    continue;
                }
                Err(NetError::Status(404 | 405 | 501)) => {
                    // Older relay deployment without `/bulk`: fall through to 1-by-1 for this chunk
                    // and the rest of the run.
                    use_bulk = false;
                }
                Err(e @ (NetError::Refused | NetError::Paused | NetError::Busy(_))) => {
                    if let NetError::Busy(secs) = e {
                        run.endpoints.relay_wait.wait(secs);
                    }
                    summary.looked_up += 1;
                    summary.failed += 1;
                    summary.stopped = true;
                    break;
                }
                Err(_) => {
                    in_a_row += 1;
                    summary.looked_up += chunk.len();
                    summary.failed += chunk.len();
                    if in_a_row >= MAX_CONSECUTIVE_ERRORS {
                        summary.stopped = true;
                        break;
                    }
                    continue;
                }
            }
        }

        for (i, (appid, g)) in chunk.iter().enumerate() {
            if run.gate.check().is_err() {
                return Ok(summary);
            }
            if requests > 0 && !(i == 0 && !use_bulk && requests == 1) {
                std::thread::sleep(run.endpoints.pace);
            }
            requests += 1;
            summary.looked_up += 1;
            match relay_lookup(&http, run.endpoints, appid, &g.name) {
                Ok(answer) => {
                    in_a_row = 0;
                    save_answer(appid, answer)?;
                }
                Err(e @ (NetError::Refused | NetError::Paused | NetError::Busy(_))) => {
                    if let NetError::Busy(secs) = e {
                        run.endpoints.relay_wait.wait(secs);
                    }
                    summary.failed += 1;
                    summary.stopped = true;
                    return Ok(summary);
                }
                Err(_) => {
                    in_a_row += 1;
                    summary.failed += 1;
                    if in_a_row >= MAX_CONSECUTIVE_ERRORS {
                        summary.stopped = true;
                        return Ok(summary);
                    }
                }
            }
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::{Answer, Stub};

    fn creds() -> Credentials {
        Credentials { client_id: "cid123".into(), client_secret: "secret456".into() }
    }

    fn own_tokens() -> &'static TokenCache {
        Box::leak(Box::new(TokenCache::new()))
    }

    fn endpoints(stub: &Stub) -> IgdbEndpoints {
        IgdbEndpoints { token: format!("{}/oauth2/token", stub.base), api: format!("{}/v4", stub.base), relay: format!("{}/v1/lengths", stub.base), pace: Duration::ZERO, tokens: own_tokens(), relay_wait: Box::leak(Box::new(RelayWait::new())) }
    }

    /// Twitch and IGDB in one: a token, Hades by Steam appid, Celeste and Alpha by name, no times for Alpha.
    fn igdb_like(target: &str) -> (u16, String) {
        match target {
            "/oauth2/token" => (200, r#"{"access_token":"tok789","expires_in":5000000,"token_type":"bearer"}"#.into()),
            "/v4/external_games" => (200, r#"[{"id":1,"game":113112}]"#.into()),
            "/v4/games" => (200, r#"[{"id":26226,"name":"Celeste"},{"id":5,"name":"Alpha"}]"#.into()),
            "/v4/game_time_to_beats" => (200, r#"[{"game_id":113112,"hastily":79200,"normally":108000,"completely":216000},{"game_id":26226,"hastily":36000}]"#.into()),
            _ => (404, "{}".into()),
        }
    }

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn library(list: &[(&str, &str)]) -> HashMap<String, crate::repo::OwnedGame> {
        list.iter().map(|(a, n)| (a.to_string(), crate::repo::OwnedGame { name: n.to_string(), playtime_minutes: 0, installed: None })).collect()
    }

    fn fill(c: &Connection, stub: &Stub, games: &HashMap<String, crate::repo::OwnedGame>, typed: &HashSet<String>) -> IgdbSummary {
        fill_with(c, &endpoints(stub), Some(&creds()), games, typed)
    }

    fn fill_with(c: &Connection, ep: &IgdbEndpoints, key: Option<&Credentials>, games: &HashMap<String, crate::repo::OwnedGame>, typed: &HashSet<String>) -> IgdbSummary {
        fill_times(c, games, key, &FillRun { endpoints: ep, gate: &Gate::default(), finished: &HashSet::new(), limit: None, typed }).unwrap()
    }

    /// Moth's relay: the matched game's lengths, Hades by Steam appid and Celeste by name.
    fn relay_like(target: &str, head: &str) -> (Answer, crate::stub_http::Headers) {
        let body = if target != "/v1/lengths" {
            return (Answer::status(404), vec![]);
        } else if head.contains(r#""steam":"620""#) {
            r#"{"lengths":{"main":22.0,"extra":30.0,"full":60.0}}"#
        } else if head.contains(r#""name":"Celeste""#) {
            r#"{"lengths":{"main":10.0,"extra":null,"full":null}}"#
        } else {
            r#"{"lengths":null}"#
        };
        (Answer::json(body), vec![])
    }

    #[test]
    fn games_without_a_main_time_get_igdbs_and_the_key_travels_only_in_headers_and_the_form() {
        let stub = crate::stub_http::serve(igdb_like);
        let c = conn();
        crate::repo::upsert_hltb_time(&c, "620", None, None, None, true).unwrap();
        crate::repo::upsert_hltb_time(&c, "gog:2", None, None, None, true).unwrap();
        crate::repo::upsert_hltb_time(&c, "local:hltb", Some(5.0), None, None, false).unwrap();
        let games = library(&[("620", "Hades"), ("gog:2", "Celeste"), ("local:hltb", "Known"), ("local:typed", "Typed")]);
        let typed: HashSet<String> = ["local:typed".to_string()].into();
        let summary = fill(&c, &stub, &games, &typed);
        assert_eq!(summary, IgdbSummary { looked_up: 2, found: 2, failed: 0, stopped: false });
        let times = crate::repo::load_hltb_times(&c).unwrap();
        let hades = &times["620"];
        assert_eq!((hades.main, hades.extra, hades.full, hades.source, hades.needs_review), (Some(22.0), Some(30.0), Some(60.0), TimeSource::Igdb, false));
        assert_eq!((times["gog:2"].main, times["gog:2"].source), (Some(10.0), TimeSource::Igdb));
        assert_eq!((times["local:hltb"].main, times["local:hltb"].source), (Some(5.0), TimeSource::Hltb), "HowLongToBeat's time is never asked about");
        assert!(!times.contains_key("local:typed"), "a typed time is never looked up");
        assert_eq!(stub.count("/oauth2/token"), 1, "one token for the whole run");
        assert_eq!(stub.count("/v4/games"), 1, "the Steam game was found by its appid, not its name");
        assert_eq!(stub.count("/v1/lengths"), 0, "a key of their own bypasses the relay");
        for head in stub.heads() {
            let first = head.lines().next().unwrap_or_default().to_string();
            assert!(!first.contains("secret456") && !first.contains("cid123") && !first.contains("tok789"), "{first}");
            if first.starts_with("POST /v4/") {
                let lower = head.to_lowercase();
                assert!(lower.contains("client-id: cid123") && lower.contains("authorization: bearer tok789"), "{head}");
            }
        }
        assert!(stub.heads().iter().any(|h| h.starts_with("POST /oauth2/token") && h.contains("client_secret=secret456") && h.contains("grant_type=client_credentials")));
    }

    #[test]
    fn without_a_key_the_relay_fills_lengths_and_sends_only_the_name_and_a_steam_appid() {
        let stub = crate::stub_http::serve_posted_raw(relay_like);
        let c = conn();
        crate::repo::upsert_hltb_time(&c, "620", None, None, None, true).unwrap();
        let games = library(&[("620", "Hades"), ("gog:2", "Celeste"), ("local:x", "Unknown"), ("local:typed", "Typed")]);
        let typed: HashSet<String> = ["local:typed".to_string()].into();
        let summary = fill_with(&c, &endpoints(&stub), None, &games, &typed);
        assert_eq!(summary, IgdbSummary { looked_up: 3, found: 2, failed: 0, stopped: false });
        let times = crate::repo::load_hltb_times(&c).unwrap();
        assert_eq!((times["620"].main, times["620"].full, times["620"].source), (Some(22.0), Some(60.0), TimeSource::Igdb));
        assert_eq!((times["gog:2"].main, times["gog:2"].source), (Some(10.0), TimeSource::Igdb));
        assert!(!times.contains_key("local:x") && !times.contains_key("local:typed"));
        let reqs = stub.requests();
        assert_eq!(reqs.iter().filter(|r| r.as_str() == "/v1/lengths/bulk").count(), 1, "probes bulk once then falls back on 404");
        assert_eq!(reqs.iter().filter(|r| r.as_str() == "/v1/lengths").count(), 3);
        assert_eq!((stub.count("/oauth2/token"), stub.count("/v4/")), (0, 0));
        let heads = stub.heads();
        assert!(heads.iter().any(|h| h.ends_with(r#"{"name":"Hades","steam":"620"}"#)), "{heads:?}");
        assert!(heads.iter().all(|h| !h.contains("gog:2") && !h.contains("local:")), "a store id that is not Steam's stays home");
    }

    #[test]
    fn without_a_key_the_bulk_relay_batches_lengths_and_handles_partial_busy() {
        let stub = crate::stub_http::serve_posted_raw(|target, head| {
            if target != "/v1/lengths/bulk" {
                return (Answer::status(404), vec![]);
            }
            let body = head.split("\r\n\r\n").nth(1).unwrap_or("");
            let req: Value = serde_json::from_str(body).unwrap();
            let games = req["games"].as_array().unwrap();
            let results: Vec<Value> = games
                .iter()
                .map(|g| {
                    if g.get("steam").and_then(Value::as_str) == Some("620") {
                        serde_json::json!({"lengths": {"main": 22.0, "extra": 30.0, "full": 60.0}})
                    } else if g.get("name").and_then(Value::as_str) == Some("Celeste") {
                        serde_json::json!({"lengths": {"main": 10.0, "extra": null, "full": null}})
                    } else {
                        serde_json::json!({"lengths": null})
                    }
                })
                .collect();
            (Answer::json(&serde_json::json!({ "results": results }).to_string()), vec![])
        });
        let c = conn();
        let games = library(&[("620", "Hades"), ("gog:2", "Celeste"), ("local:x", "Unknown"), ("local:empty", "\"\"\"")]);
        let summary = fill_with(&c, &endpoints(&stub), None, &games, &HashSet::new());
        assert_eq!(summary, IgdbSummary { looked_up: 3, found: 2, failed: 0, stopped: false });
        assert_eq!(stub.requests(), vec!["/v1/lengths/bulk"; 2], "Steam games and names go in separate requests");
        assert!(stub.heads().iter().all(|h| !h.contains("gog:2") && !h.contains("local:")));
        let times = crate::repo::load_hltb_times(&c).unwrap();
        assert_eq!((times["620"].main, times["620"].full, times["620"].source), (Some(22.0), Some(60.0), TimeSource::Igdb));
        assert_eq!((times["gog:2"].main, times["gog:2"].source), (Some(10.0), TimeSource::Igdb));
        assert!(!times.contains_key("local:x") && !times.contains_key("local:empty"));

        // Mid-batch partial 429: resolved games are saved, relay_wait is armed, and follow-up skips.
        let partial_stub = crate::stub_http::serve_posted_raw(|target, head| {
            if target != "/v1/lengths/bulk" {
                return (Answer::status(404), vec![]);
            }
            let body = head.split("\r\n\r\n").nth(1).unwrap_or("");
            let req: Value = serde_json::from_str(body).unwrap();
            let games = req["games"].as_array().unwrap();
            let results: Vec<Value> = games
                .iter()
                .map(|g| {
                    if g.get("steam").and_then(Value::as_str) == Some("620") {
                        serde_json::json!({"lengths": {"main": 8.0, "extra": null, "full": null}})
                    } else {
                        Value::Null
                    }
                })
                .collect();
            (Answer::json(&serde_json::json!({ "results": results, "retry_after": 90 }).to_string()), vec![])
        });
        let c2 = conn();
        let ep = endpoints(&partial_stub);
        let games2 = library(&[("620", "Hades"), ("gog:2", "Celeste")]);
        let first = fill_with(&c2, &ep, None, &games2, &HashSet::new());
        assert_eq!(first, IgdbSummary { looked_up: 1, found: 1, failed: 0, stopped: true });
        assert_eq!(crate::repo::load_hltb_times(&c2).unwrap()["620"].main, Some(8.0));
        assert!(ep.relay_wait.held().is_some_and(|until| until > Instant::now() + Duration::from_secs(70)));
        let second = fill_with(&c2, &ep, None, &games2, &HashSet::new());
        assert_eq!((second.looked_up, partial_stub.requests().len()), (0, 1));
    }

    #[test]
    fn a_limited_run_moves_past_the_games_igdb_has_no_main_time_for_and_asks_them_again_after_the_wait() {
        let stub = crate::stub_http::serve_posted_raw(relay_like);
        let c = conn();
        let games = library(&[("local:a", "Alpha"), ("local:b", "Beta"), ("local:c", "Celeste")]);
        for appid in games.keys() {
            crate::repo::upsert_hltb_time(&c, appid, None, None, None, true).unwrap();
        }
        let ep = endpoints(&stub);
        let now = chrono::Utc::now();
        let run = |at| fill_times_at(&c, &games, None, &FillRun { endpoints: &ep, gate: &Gate::default(), finished: &HashSet::new(), limit: Some(2), typed: &HashSet::new() }, at).unwrap();
        assert_eq!((run(now).looked_up, crate::repo::load_hltb_times(&c).unwrap()["local:c"].main), (2, None));
        let second = run(now + chrono::Duration::hours(6));
        assert_eq!((second.looked_up, second.found), (1, 1), "Alpha and Beta wait, Celeste gets its turn");
        assert_eq!(crate::repo::load_hltb_times(&c).unwrap()["local:c"].main, Some(10.0));
        assert_eq!(run(now + chrono::Duration::days(8)).looked_up, 2);
    }

    #[test]
    fn with_an_empty_relay_address_a_keyless_run_asks_nothing() {
        let stub = crate::stub_http::serve_posted_raw(relay_like);
        let ep = IgdbEndpoints { relay: String::new(), ..endpoints(&stub) };
        let summary = fill_with(&conn(), &ep, None, &library(&[("620", "Hades"), ("local:a", "Celeste")]), &HashSet::new());
        assert_eq!(summary, IgdbSummary::default());
        assert!(stub.requests().is_empty());
    }

    #[test]
    fn a_relay_429_stops_the_run_and_nothing_is_asked_until_its_retry_after_passes() {
        let stub = crate::stub_http::serve_posted_raw(|_, _| (Answer::status(429), vec![("Retry-After", "120".to_string())]));
        let ep = endpoints(&stub);
        let games = library(&[("local:1", "One"), ("local:2", "Two"), ("local:3", "Three")]);
        let first = fill_with(&conn(), &ep, None, &games, &HashSet::new());
        assert_eq!((first.looked_up, first.failed, first.stopped), (1, 1, true));
        let again = fill_with(&conn(), &ep, None, &games, &HashSet::new());
        assert_eq!((again.looked_up, stub.count("/v1/lengths")), (0, 1), "the next sync waits out Retry-After");
        assert!(ep.relay_wait.held().is_some_and(|until| until > Instant::now() + Duration::from_secs(100)));
    }

    #[test]
    fn a_relay_answer_without_lengths_is_unreadable() {
        let stub = crate::stub_http::serve_posted_raw(|_, _| (Answer::json(r#"{"games":[{"id":1,"name":"Hades"}],"game_time_to_beats":[]}"#), vec![]));
        assert_eq!(relay_lookup(&client().unwrap(), &endpoints(&stub), "620", "Hades"), Err(NetError::Unreadable));
    }

    #[test]
    fn a_game_igdb_does_not_know_keeps_its_row_and_a_refused_key_stops_the_run() {
        let stub = crate::stub_http::serve(igdb_like);
        let c = conn();
        crate::repo::upsert_hltb_time(&c, "local:a", None, Some(12.0), None, true).unwrap();
        let summary = fill(&c, &stub, &library(&[("local:a", "Alpha")]), &HashSet::new());
        assert_eq!((summary.looked_up, summary.found), (1, 0));
        let row = &crate::repo::load_hltb_times(&c).unwrap()["local:a"];
        assert_eq!((row.extra, row.source), (Some(12.0), TimeSource::Hltb), "no times on IGDB: what was there stays");

        let refused = crate::stub_http::serve(|t| if t == "/oauth2/token" { (403, r#"{"status":403,"message":"invalid client secret"}"#.into()) } else { igdb_like(t) });
        let games = library(&[("local:1", "One"), ("local:2", "Two"), ("local:3", "Three")]);
        let summary = fill(&c, &refused, &games, &HashSet::new());
        assert!(summary.stopped);
        assert_eq!((summary.looked_up, refused.count("/oauth2/token")), (1, 1), "a refused key is not tried for every game");
    }

    #[test]
    fn failures_in_a_row_stop_the_run_and_leave_every_row_alone() {
        let stub = crate::stub_http::serve(|t| if t == "/oauth2/token" { igdb_like(t) } else { (500, "{}".into()) });
        let c = conn();
        let list: Vec<(String, String)> = (0..9).map(|n| (format!("local:{n}"), format!("Game {n}"))).collect();
        let games: HashMap<_, _> = list.iter().map(|(a, n)| (a.clone(), crate::repo::OwnedGame { name: n.clone(), playtime_minutes: 0, installed: None })).collect();
        let summary = fill(&c, &stub, &games, &HashSet::new());
        assert_eq!((summary.looked_up, summary.failed, summary.stopped), (5, 5, true));
        assert!(crate::repo::load_hltb_times(&c).unwrap().is_empty());
        assert_eq!(summary.log_line(), "igdb: 5 looked up, 0 found, 5 failed, stopped");
    }

    /// The manifest's pause is global, so it is checked by reading the code rather than flipped under
    /// other tests.
    #[test]
    fn a_paused_service_or_a_plain_http_address_is_never_called() {
        let src = include_str!("igdb.rs");
        for f in ["pub fn fill_times(", "pub fn fetch_token("] {
            let head: String = crate::test_support::body_of(src, f).lines().take(4).collect();
            assert!(head.contains("if paused()"), "{f} must check the pause first");
        }
        assert_eq!(PAUSE, "igdb");
        let ep = IgdbEndpoints { token: "http://id.twitch.tv/oauth2/token".into(), api: "http://api.igdb.com/v4".into(), relay: "http://reports.getmoth.app/v1/lengths".into(), pace: Duration::ZERO, tokens: own_tokens(), relay_wait: Box::leak(Box::new(RelayWait::new())) };
        assert_eq!(fetch_token(&client().unwrap(), &ep, &creds()), Err(NetError::NotHttps));
        assert_eq!(api(&client().unwrap(), &ep, &creds(), "games", String::new()), Err(NetError::NotHttps));
        assert_eq!(relay_lookup(&client().unwrap(), &ep, "620", "Hades"), Err(NetError::NotHttps));
        assert_eq!(relay_lookup_bulk(&client().unwrap(), &ep, &[("620", "Hades")]), Err(NetError::NotHttps));
        let prod = IgdbEndpoints::production();
        assert!(prod.token.starts_with("https://id.twitch.tv/") && prod.api.starts_with("https://api.igdb.com/"));
    }

    #[test]
    fn a_token_lifetime_past_what_the_clock_holds_is_used_without_being_kept() {
        let stub = crate::stub_http::serve(|t| if t == "/oauth2/token" { (200, format!(r#"{{"access_token":"tok789","expires_in":{}}}"#, u64::MAX)) } else { igdb_like(t) });
        let got = lookup(&client().unwrap(), &endpoints(&stub), &creds(), "620", "Hades").unwrap();
        assert_eq!(got.and_then(|l| l.main), Some(22.0), "no panic adding the lifetime to now");
        assert_eq!(stub.count("/oauth2/token"), 2, "not cached: each call asks for a token");
    }

    #[test]
    fn a_large_answer_is_refused() {
        let stub = crate::stub_http::serve(|t| if t == "/oauth2/token" { igdb_like(t) } else { (200, format!("[{}]", "1,".repeat(600_000) + "1")) });
        let got = lookup(&client().unwrap(), &endpoints(&stub), &creds(), "local:x", "Celeste");
        assert_eq!(got, Err(NetError::TooLarge));
    }
}
