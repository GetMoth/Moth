use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::Result;
use regex::Regex;
use rusqlite::Connection;
use serde_json::{json, Value};
use moth_core::hltb_problem::Problem;

use crate::sync_control::Gate;

const BASE_URL: &str = "https://howlongtobeat.com/";
const GOG_API: &str = "https://api.gog.com/";
const GOG_STORE: &str = "https://www.gog.com/";
const PCGAMINGWIKI: &str = "https://www.pcgamingwiki.com/";
const STATIC_SEARCH_PATH: &str = "api/s/";
const CONFIDENCE_FLOOR: f64 = 0.85;
const MINIMUM_SIMILARITY: f64 = 0.4;

const USER_AGENT: &str = concat!("Moth/", env!("CARGO_PKG_VERSION"), " (+https://getmoth.app)");

/// Ratcliff/Obershelp ratio at Unicode-codepoint granularity, matching
/// Python's `difflib.SequenceMatcher(None, a, b).ratio()` (verified against
/// real Python output for several game-name pairs, not just assumed).
fn sequence_ratio(a: &str, b: &str) -> f64 {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let mut matcher = difflib::sequencematcher::SequenceMatcher::new(&a_chars, &b_chars);
    matcher.ratio() as f64
}

fn extract_numbers(name: &str) -> Vec<String> {
    name.split(' ').filter(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit())).map(String::from).collect()
}

/// Port of JSONResultParser.similar: SequenceMatcher ratio, minus a 0.1
/// penalty if the candidate name has none of the query's standalone
/// numbers in it (so "Hades" doesn't confidently match "Hades 2" over
/// "Hades", but a query with no numbers isn't penalized at all).
fn similar(a: &str, b: Option<&str>, numbers: &[String], case_sensitive: bool) -> f64 {
    let Some(b) = b else { return 0.0 };
    let (a_cmp, b_cmp) = if case_sensitive { (a.to_string(), b.to_string()) } else { (a.to_lowercase(), b.to_lowercase()) };
    let mut similarity = sequence_ratio(&a_cmp, &b_cmp);
    if !numbers.is_empty() {
        let cleaned: String = b.chars().filter(|c| c.is_whitespace() || c.is_alphanumeric()).collect();
        let number_found = cleaned.split(' ').any(|word| !word.is_empty() && word.chars().all(|c| c.is_ascii_digit()) && numbers.iter().any(|n| n == word));
        if !number_found {
            similarity -= 0.1;
        }
    }
    similarity
}

pub struct HltbEntry {
    pub game_id: Option<i64>,
    pub game_name: String,
    pub main_story: Option<f64>,
    pub main_extra: Option<f64>,
    pub completionist: Option<f64>,
    pub similarity: f64,
}

fn hours(elem: &Value, field: &str) -> Option<f64> {
    elem.get(field).and_then(Value::as_f64).filter(|s| *s > 0.0).map(|s| crate::numeric::round(s / 3600.0, 2))
}

fn parse_entry(elem: &Value, query: &str, numbers: &[String]) -> Option<HltbEntry> {
    let game_id = elem.get("game_id").and_then(Value::as_i64).filter(|id| *id > 0);
    let game_name = elem.get("game_name").and_then(Value::as_str)?.to_string();
    let game_alias = elem.get("game_alias").and_then(Value::as_str);
    let similarity = similar(query, Some(&game_name), numbers, true).max(similar(query, game_alias, numbers, true));
    Some(HltbEntry { game_id, game_name, main_story: hours(elem, "comp_main"), main_extra: hours(elem, "comp_plus"), completionist: hours(elem, "comp_100"), similarity })
}

fn extract_next_data(html: &str) -> Option<Value> {
    let marker = html.find("id=\"__NEXT_DATA__\"").or_else(|| html.find("id='__NEXT_DATA__'"))?;
    let open_end = html[marker..].find('>')? + marker + 1;
    let close = html[open_end..].find("</script>")? + open_end;
    serde_json::from_str(&html[open_end..close]).ok()
}

fn parse_game_page(html: &str, hltb_id: i64) -> Option<HltbEntry> {
    let data = extract_next_data(html)?;
    let node = data.pointer("/props/pageProps/game/data/game")?;
    let elem = match node {
        Value::Array(items) => items.first()?,
        Value::Object(_) => node,
        _ => return None,
    };
    let game_id = elem.get("game_id").and_then(Value::as_i64).filter(|id| *id > 0).or(Some(hltb_id));
    let game_name = elem.get("game_name").and_then(Value::as_str).unwrap_or_default().to_string();
    Some(HltbEntry { game_id, game_name, main_story: hours(elem, "comp_main"), main_extra: hours(elem, "comp_plus"), completionist: hours(elem, "comp_100"), similarity: 1.0 })
}

fn cached(cell: &'static OnceLock<Option<Regex>>, pattern: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(pattern).ok()).as_ref()
}

fn extract_search_url(script_content: &str) -> Option<String> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    let re = cached(&RE, r#"(?is)fetch\s*\(\s*["']/api/([a-zA-Z0-9_/]+)[^"']*["']\s*,\s*\{[^}]*method:\s*["']POST["'][^}]*\}"#)?;
    let path = re.captures_iter(script_content).filter_map(|c| c.get(1)).map(|m| m.as_str().trim_end_matches('/')).find(|path| *path != "error")?;
    Some(format!("api/{path}"))
}

fn find_app_scripts(html: &str, only_app_bundle: bool) -> Vec<String> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(re) = cached(&RE, r#"<script[^>]+src="([^"]*)""#) else { return vec![] };
    re.captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .filter(|s| !only_app_bundle || s.contains("_app-"))
        .collect()
}

/// What one session's endpoint discovery may still fetch: Cancel and a wipe stop it between requests,
/// and the scripts it reads are capped in number and in bytes over both passes, so a changed or hostile
/// page listing thousands of scripts cannot hold the sync before the first lookup.
struct Discovery<'a> {
    gate: &'a Gate,
    scripts_left: usize,
    bytes_left: u64,
    bot_check: bool,
    rate_limited: Option<u64>,
}

/// Scripts tried per session: howlongtobeat.com's page lists about a dozen.
const MAX_SCRIPTS: usize = 40;
/// Script bytes read per session, each script still at most `bounded::PAGE`.
const MAX_SCRIPT_BYTES: u64 = crate::bounded::LIBRARY;

impl<'a> Discovery<'a> {
    fn new(gate: &'a Gate) -> Self {
        Discovery { gate, scripts_left: MAX_SCRIPTS, bytes_left: MAX_SCRIPT_BYTES, bot_check: false, rate_limited: None }
    }

    /// Cancel, a wipe or a spent cap: nothing more is fetched.
    fn ended(&self) -> bool {
        self.gate.check().is_err() || self.scripts_left == 0 || self.bytes_left == 0
    }

    /// The next script's text, `None` when it failed; `Err` once a cap, rate limit, bot check or Cancel ends the discovery.
    fn script(&mut self, client: &reqwest::blocking::Client, url: &str, base: &str) -> Result<Option<String>, ()> {
        if self.ended() {
            return Err(());
        }
        self.scripts_left -= 1;
        let Ok(resp) = client.get(url).header("User-Agent", USER_AGENT).header("Referer", base).timeout(Duration::from_secs(60)).send() else { return Ok(None) };
        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            self.rate_limited = Some(crate::fetch::retry_after_secs(resp.headers()).max(MIN_PAUSE_SECS));
            return Err(());
        }
        if !resp.status().is_success() {
            if let Ok(html) = crate::bounded::text(resp, crate::bounded::PAGE) {
                if is_bot_check(&html) {
                    self.bot_check = true;
                    return Err(());
                }
            }
            return Ok(None);
        }
        let cap = self.bytes_left.min(crate::bounded::PAGE);
        match crate::bounded::body(resp, cap) {
            Ok(bytes) => {
                self.bytes_left -= bytes.len() as u64;
                Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
            }
            Err(crate::bounded::Refused::TooLarge(_)) if cap < crate::bounded::PAGE => {
                self.bytes_left = 0;
                Err(())
            }
            Err(_) => Ok(None),
        }
    }
}

/// A script's `src` as a whole URL: relative to the page, or absolute (a CDN) as it is.
fn script_url(base: &str, src: &str) -> Option<String> {
    reqwest::Url::parse(base).ok()?.join(src).ok().map(String::from)
}

/// The page is read once; its `_app-` bundles are tried first, then every other script, and no script
/// is fetched twice.
fn discover_search_endpoint(client: &reqwest::blocking::Client, base: &str, discovery: &mut Discovery) -> Option<String> {
    if discovery.ended() {
        return None;
    }
    let resp = client.get(base).header("User-Agent", USER_AGENT).header("Referer", base).timeout(Duration::from_secs(60)).send().ok()?;
    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        discovery.rate_limited = Some(crate::fetch::retry_after_secs(resp.headers()).max(MIN_PAUSE_SECS));
        return None;
    }
    if !resp.status().is_success() {
        if let Ok(html) = crate::bounded::text(resp, crate::bounded::PAGE) {
            if is_bot_check(&html) {
                discovery.bot_check = true;
            }
        }
        return None;
    }
    let html = crate::bounded::text(resp, crate::bounded::PAGE).ok()?;
    if is_bot_check(&html) {
        discovery.bot_check = true;
        return None;
    }
    let mut checked: HashSet<String> = HashSet::new();
    for only_app_bundle in [true, false] {
        for script_src in find_app_scripts(&html, only_app_bundle) {
            let Some(url) = script_url(base, &script_src) else { continue };
            if !checked.insert(url.clone()) {
                continue;
            }
            let Some(script_text) = discovery.script(client, &url, base).ok()? else { continue };
            if let Some(search_url) = extract_search_url(&script_text) {
                return Some(search_url);
            }
        }
    }
    None
}

/// The site's bot check (its "Client Challenge" page) in place of the home page. Moth never tries to get past it.
fn is_bot_check(html: &str) -> bool {
    html.contains("<title>Client Challenge</title>")
}

struct AuthToken {
    token: Option<String>,
    key: Option<String>,
    value: Option<String>,
}

fn extract_auth_fields(payload: &Value) -> (Option<String>, Option<String>) {
    let mut key = None;
    let mut value = None;
    if let Some(obj) = payload.as_object() {
        for (field_name, field_value) in obj {
            let lower = field_name.to_lowercase();
            if lower.contains("key") {
                key = field_value.as_str().map(String::from);
            } else if lower.contains("val") {
                value = field_value.as_str().map(String::from);
            }
        }
    }
    (key, value)
}

fn fetch_auth_token(client: &reqwest::blocking::Client, base: &str, search_url: Option<&str>, discovery: &mut Discovery) -> Option<AuthToken> {
    let path = search_url.unwrap_or("api/s");
    let url = format!("{base}{path}/init");
    let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis().to_string();
    let resp = client.get(&url).query(&[("t", timestamp.as_str())]).header("User-Agent", USER_AGENT).header("Referer", base).timeout(Duration::from_secs(60)).send().ok()?;
    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        discovery.rate_limited = Some(crate::fetch::retry_after_secs(resp.headers()).max(MIN_PAUSE_SECS));
        return None;
    }
    if !resp.status().is_success() {
        if let Ok(bytes) = crate::bounded::body(resp, crate::bounded::LOOKUP) {
            if bytes.trim_ascii_start().starts_with(b"<") && is_bot_check(&String::from_utf8_lossy(&bytes)) {
                discovery.bot_check = true;
            }
        }
        return None;
    }
    let bytes = crate::bounded::body(resp, crate::bounded::LOOKUP).ok()?;
    let payload: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(_) => {
            if bytes.trim_ascii_start().starts_with(b"<") && is_bot_check(&String::from_utf8_lossy(&bytes)) {
                discovery.bot_check = true;
            }
            return None;
        }
    };
    let token = payload.get("token").and_then(Value::as_str).map(String::from);
    let (key, value) = extract_auth_fields(&payload);
    Some(AuthToken { token, key, value })
}

fn build_search_payload(game_name: &str, auth: Option<&AuthToken>) -> Value {
    let mut payload = json!({
        "searchType": "games",
        "searchTerms": game_name.split_whitespace().collect::<Vec<_>>(),
        "searchPage": 1,
        "size": 20,
        "searchOptions": {
            "games": {
                "userId": 0, "platform": "", "sortCategory": "popular", "rangeCategory": "main",
                "rangeTime": {"min": 0, "max": 0},
                "gameplay": {"perspective": "", "flow": "", "genre": "", "difficulty": ""},
                "rangeYear": {"max": "", "min": ""},
                "modifier": "",
            },
            "users": {"sortCategory": "postcount"},
            "lists": {"sortCategory": "follows"},
            "filter": "", "sort": 0, "randomizer": 0,
        },
        "useCache": true,
    });
    if let Some(auth) = auth {
        if let (Some(key), Some(value)) = (&auth.key, &auth.value) {
            payload[key] = json!(value);
        }
    }
    payload
}

/// The discovery + auth-token dance resolved once and reused for every
/// search in a batch. Doing this per-search (as an earlier version of this
/// module did) means 3 setup requests to howlongtobeat.com before every
/// single game's actual search -- for a 60-game library that's 180+ rapid
/// requests just to *start* searching, which reliably gets the account/IP
/// rate-limited partway through (surfacing as a wall of spurious "no
/// match" results, not an error) and is simply rude to a real site that
/// already tries hard to make this difficult. One session per fill_times
/// run, like a browser tab would do it.
pub struct HltbSession {
    base: String,
    search_url: String,
    auth: Option<AuthToken>,
    bot_check: bool,
    rate_limited: Option<u64>,
}

pub fn establish_session(client: &reqwest::blocking::Client) -> HltbSession {
    establish_session_at(client, BASE_URL, &Gate::default())
}

/// `base` ends in a slash. Cancel or a wipe (`gate`) stops the setup between its requests; the session
/// then falls back to the static search path, and `fill_times` looks nothing up.
pub fn establish_session_at(client: &reqwest::blocking::Client, base: &str, gate: &Gate) -> HltbSession {
    establish(client, base, Discovery::new(gate))
}

fn establish(client: &reqwest::blocking::Client, base: &str, mut discovery: Discovery) -> HltbSession {
    let gate = discovery.gate;
    let search_path = discover_search_endpoint(client, base, &mut discovery);
    let auth = if gate.check().is_ok() && !discovery.bot_check && discovery.rate_limited.is_none() { fetch_auth_token(client, base, search_path.as_deref(), &mut discovery) } else { None };
    let search_url = format!("{base}{}", search_path.as_deref().unwrap_or(STATIC_SEARCH_PATH));
    HltbSession { base: base.to_string(), search_url, auth, bot_check: discovery.bot_check, rate_limited: discovery.rate_limited }
}

/// Searches HowLongToBeat for a game by name using an already-established
/// session (see `establish_session`) -- just the one POST request per game
/// from here, matching howlongtobeatpy's actual per-search cost once the
/// session dance is out of the way.
pub fn search(client: &reqwest::blocking::Client, session: &HltbSession, game_name: &str) -> Result<Vec<HltbEntry>> {
    let payload = build_search_payload(game_name, session.auth.as_ref());
    let mut req = client
        .post(&session.search_url)
        .timeout(Duration::from_secs(60))
        .header("content-type", "application/json")
        .header("accept", "*/*")
        .header("User-Agent", USER_AGENT)
        .header("Referer", &session.base)
        .header("Origin", &session.base);
    if let Some(auth) = &session.auth {
        req = req
            .header("x-auth-token", auth.token.clone().unwrap_or_default())
            .header("x-hp-key", auth.key.clone().unwrap_or_default())
            .header("x-hp-val", auth.value.clone().unwrap_or_default());
    }
    let resp = req.body(payload.to_string()).send()?;
    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(Refused(Problem::RateLimited, Some(crate::fetch::retry_after_secs(resp.headers()).max(MIN_PAUSE_SECS))).into());
    }
    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        if let Ok(bytes) = crate::bounded::body(resp, crate::bounded::LOOKUP) {
            if bytes.trim_ascii_start().starts_with(b"<") && is_bot_check(&String::from_utf8_lossy(&bytes)) {
                return Err(BotCheck.into());
            }
        }
        return Err(Refused(Problem::from_http(status), None).into());
    }
    let bytes = crate::bounded::body(resp, crate::bounded::LOOKUP)?;
    let body: Value = match serde_json::from_slice(&bytes) {
        Ok(body) => body,
        Err(_) if bytes.trim_ascii_start().starts_with(b"<") => return Err(BotCheck.into()),
        Err(_) => return Err(crate::bounded::Refused::NotJson.into()),
    };
    let numbers = extract_numbers(game_name);
    let entries = body
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|elem| parse_entry(elem, game_name, &numbers))
        .filter(|e| e.similarity >= MINIMUM_SIMILARITY)
        .collect();
    Ok(entries)
}

fn fetch_game_page(client: &reqwest::blocking::Client, base: &str, hltb_id: i64) -> Result<Option<HltbEntry>> {
    let url = format!("{base}game/{hltb_id}");
    let resp = client.get(&url).header("User-Agent", USER_AGENT).header("Referer", base).timeout(Duration::from_secs(60)).send()?;
    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(Refused(Problem::RateLimited, Some(crate::fetch::retry_after_secs(resp.headers()).max(MIN_PAUSE_SECS))).into());
    }
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        if let Ok(html) = crate::bounded::text(resp, crate::bounded::PAGE) {
            if is_bot_check(&html) {
                return Err(BotCheck.into());
            }
        }
        return Err(Refused(Problem::from_http(status), None).into());
    }
    let html = crate::bounded::text(resp, crate::bounded::PAGE)?;
    if is_bot_check(&html) {
        return Err(BotCheck.into());
    }
    parse_game_page(&html, hltb_id).map(Some).ok_or_else(|| anyhow::anyhow!("HowLongToBeat game page had no game data"))
}

/// A search answered with a failure status; carries what that means, and for a 429 how long to wait.
#[derive(Debug)]
struct Refused(Problem, Option<u64>);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HowLongToBeat refused a search ({:?})", self.0)
    }
}

impl std::error::Error for Refused {}

/// A search answered with a web page (a bot check or firewall page) instead of results.
#[derive(Debug)]
struct BotCheck;

impl std::fmt::Display for BotCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HowLongToBeat answered a search with a web page")
    }
}

impl std::error::Error for BotCheck {}

/// Why a search failed: the answer's status, a timeout, or anything else (no connection, a body that isn't JSON).
fn problem_of(error: &anyhow::Error) -> Problem {
    if let Some(Refused(p, _)) = error.downcast_ref::<Refused>() {
        return *p;
    }
    if error.is::<BotCheck>() {
        return Problem::Blocked;
    }
    match error.downcast_ref::<reqwest::Error>() {
        Some(e) if e.is_timeout() => Problem::TimedOut,
        _ => Problem::Unreachable,
    }
}

pub struct FillTimesSummary {
    pub looked_up: usize,
    pub found: usize,
    pub flagged: usize,
    pub unmatched: usize,
    pub failed: usize,
    pub stopped_after_errors: bool,
    /// HowLongToBeat answered 429: the run stopped at once and lookups wait this many seconds.
    pub pause_secs: Option<u64>,
    /// The site showed its bot check instead of the home page or a search answer: the run stopped at once.
    pub bot_check: bool,
    /// Set when this run could not read HowLongToBeat: it stopped after repeated errors, every lookup failed, or the
    /// site answered nothing for many games in a row. A game that isn't listed never sets it.
    pub problem: Option<Problem>,
}

impl FillTimesSummary {
    /// Counts only: no game names.
    pub fn log_line(&self) -> String {
        let mut line = format!("hltb: {} looked up, {} found, {} flagged", self.looked_up, self.found - self.flagged, self.flagged);
        if self.unmatched > 0 {
            line.push_str(&format!(", {} without a match", self.unmatched));
        }
        if self.failed > 0 && !self.stopped_after_errors {
            line.push_str(&format!(", {} failed", self.failed));
        }
        if self.bot_check {
            line.push_str(", bot check");
        } else if let Some(secs) = self.pause_secs {
            line.push_str(&format!(", rate limited, paused {secs}s"));
        } else if self.stopped_after_errors {
            line.push_str(&format!(", stopped after {MAX_CONSECUTIVE_ERRORS} errors"));
        }
        if let Some(problem) = self.problem {
            line.push_str(&format!(", problem {problem:?}"));
        }
        line
    }
}

/// Where the lookups go and how fast.
pub struct HltbEndpoints {
    pub base: String,
    pub gog_api: String,
    pub gog_store: String,
    pub wiki: String,
    pub pace: Duration,
}

impl HltbEndpoints {
    pub fn production() -> Self {
        Self { base: BASE_URL.to_string(), gog_api: GOG_API.to_string(), gog_store: GOG_STORE.to_string(), wiki: PCGAMINGWIKI.to_string(), pace: LOOKUP_PACE }
    }
}

const LOOKUP_PACE: Duration = Duration::from_millis(1200);
const MAX_CONSECUTIVE_ERRORS: usize = 5;
/// A run that found nothing in this many lookups is a search that answers nothing, not a library of unlisted games.
const MIN_EMPTY_ANSWERS: usize = 25;
const CACHE_DAYS: i64 = 14;
const NO_MATCH_WAIT_DAYS: i64 = 7;
const MIN_PAUSE_SECS: u64 = 60;

struct CacheMeta {
    hltb_id: Option<i64>,
    checked_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// The answer's text, `None` for a page that does not exist.
fn read_page(client: &reqwest::blocking::Client, url: &str) -> Result<Option<String>> {
    let resp = client.get(url).header("User-Agent", USER_AGENT).timeout(Duration::from_secs(20)).send()?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    Ok(Some(crate::bounded::text(resp.error_for_status()?, crate::bounded::PAGE)?))
}

/// The HowLongToBeat box on a GOG store page: main, main + extras, completionist.
fn parse_gog_box(html: &str) -> [Option<f64>; 3] {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    let mut times = [None; 3];
    let Some(re) = cached(&RE, r##"(?s)howlongtobeat-box__time">\s*([0-9.]+)\s*h\s*</span>.{0,200}?#hltb-(main-plus|main|completionist)""##) else { return times };
    for c in re.captures_iter(html) {
        let slot = match &c[2] {
            "main" => 0,
            "main-plus" => 1,
            _ => 2,
        };
        times[slot] = c[1].parse::<f64>().ok().filter(|h| *h > 0.0);
    }
    times
}

fn gog_times(client: &reqwest::blocking::Client, ep: &HltbEndpoints, product: &str) -> Result<[Option<f64>; 3]> {
    let Some(answer) = read_page(client, &format!("{}products/{product}", ep.gog_api))? else { return Ok([None; 3]) };
    let doc: Value = serde_json::from_str(&answer)?;
    let Some(page) = doc.pointer("/links/product_card").and_then(Value::as_str).and_then(|card| card.strip_prefix(GOG_STORE)) else { return Ok([None; 3]) };
    Ok(read_page(client, &format!("{}{page}", ep.gog_store))?.map_or([None; 3], |html| parse_gog_box(&html)))
}

/// Before the HowLongToBeat run, and also while its lookups are held: GOG games without a HowLongToBeat main time
/// get the times GOG's own store page shows from HowLongToBeat, found by product id. A game whose page has none
/// waits `NO_MATCH_WAIT_DAYS`. Answers how many games got a time.
pub fn fill_from_gog(conn: &Connection, games: &HashMap<String, crate::repo::OwnedGame>, run: &FillRun, now: chrono::DateTime<chrono::Utc>) -> Result<usize> {
    let existing = crate::repo::load_hltb_times(conn)?;
    let since = (now - chrono::Duration::days(NO_MATCH_WAIT_DAYS)).to_rfc3339();
    let asked: HashSet<String> = conn.prepare("SELECT appid FROM hltb_times WHERE gog_checked_at > ?1")?.query_map([since], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let missing = games
        .iter()
        .filter(|(appid, _)| appid.starts_with("gog:") && !asked.contains(appid.as_str()))
        .filter(|(appid, _)| existing.get(appid.as_str()).is_none_or(|e| e.main.is_none() || e.source == crate::repo::TimeSource::Igdb))
        .collect();
    let client = client();
    let mut found = 0;
    let mut in_a_row = 0;
    for (n, (appid, _)) in lookup_order(missing, run.finished).into_iter().take(run.limit.unwrap_or(usize::MAX)).enumerate() {
        if run.gate.check().is_err() || in_a_row >= MAX_CONSECUTIVE_ERRORS {
            break;
        }
        if n > 0 {
            std::thread::sleep(run.endpoints.pace);
        }
        let Ok(times) = gog_times(&client, run.endpoints, appid.trim_start_matches("gog:")) else {
            in_a_row += 1;
            continue;
        };
        in_a_row = 0;
        crate::db::write(conn, |tx| {
            if times[0].is_some() {
                crate::repo::upsert_hltb_time(tx, appid, times[0], times[1], times[2], false)?;
            }
            tx.execute(
                "INSERT INTO hltb_times (appid, needs_review, gog_checked_at) VALUES (?1, 1, ?2) ON CONFLICT(appid) DO UPDATE SET gog_checked_at = excluded.gog_checked_at",
                rusqlite::params![appid, now.to_rfc3339()],
            )?;
            anyhow::Ok(())
        })?;
        found += usize::from(times[0].is_some());
    }
    Ok(found)
}

/// The HowLongToBeat id PCGamingWiki lists for a Steam game.
fn wiki_hltb_id(client: &reqwest::blocking::Client, wiki: &str, appid: &str) -> Result<Option<i64>> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    let page = read_page(client, &format!("{wiki}api/appid.php?appid={appid}"))?;
    Ok(page.and_then(|html| cached(&RE, r"howlongtobeat\.com/game(?:\.php)?(?:\?id=|/)([0-9]+)")?.captures(&html)?.get(1)?.as_str().parse().ok()))
}

fn load_cache(conn: &Connection) -> Result<HashMap<String, CacheMeta>> {
    let mut stmt = conn.prepare("SELECT appid, hltb_id, checked_at FROM hltb_times")?;
    let mut out = HashMap::new();
    for row in stmt.query_map([], |r| {
        let appid: String = r.get(0)?;
        let hltb_id: Option<i64> = r.get(1)?;
        let checked_at: Option<String> = r.get(2)?;
        let parsed = checked_at.and_then(|s| chrono::DateTime::parse_from_rfc3339(&s).ok()).map(|d| d.with_timezone(&chrono::Utc));
        Ok((appid, CacheMeta { hltb_id, checked_at: parsed }))
    })? {
        let (appid, meta) = row?;
        out.insert(appid, meta);
    }
    Ok(out)
}

fn save_cache_meta(conn: &Connection, appid: &str, hltb_id: Option<i64>, checked_at: Option<chrono::DateTime<chrono::Utc>>) -> Result<()> {
    let stamped = checked_at.map(|t| t.to_rfc3339());
    conn.prepare_cached("UPDATE hltb_times SET hltb_id = COALESCE(?2, hltb_id), checked_at = ?3 WHERE appid = ?1")?
        .execute(rusqlite::params![appid, hltb_id, stamped])?;
    Ok(())
}

fn clear_hltb_id(conn: &Connection, appid: &str) -> Result<()> {
    conn.prepare_cached("UPDATE hltb_times SET hltb_id = NULL WHERE appid = ?1")?
        .execute(rusqlite::params![appid])?;
    Ok(())
}

fn needs_lookup(est: Option<&crate::repo::HltbEstimate>, meta: Option<&CacheMeta>, now: chrono::DateTime<chrono::Utc>) -> bool {
    let Some(est) = est else { return true };
    let checked_at = meta.and_then(|m| m.checked_at);
    if est.source == crate::repo::TimeSource::Hltb && est.main.is_some() {
        if meta.and_then(|m| m.hltb_id).is_none() {
            return false;
        }
        return checked_at.is_none_or(|at| now - at >= chrono::Duration::days(CACHE_DAYS));
    }
    checked_at.is_none_or(|at| now - at >= chrono::Duration::days(NO_MATCH_WAIT_DAYS))
}

enum Outcome {
    Found { flagged: bool },
    NoMatch,
    Failed(Problem),
    Limited(u64),
    BotCheck,
}

/// `from_igdb`: the row holds IGDB's times, which only a confident HowLongToBeat main time replaces.
/// `preserve_flagged`: when refreshing by a stored `hltb_id`, preserves the row's existing `needs_review` flag.
/// `clear_id_on_miss`: when a stored `hltb_id` returned 404 and fell back to search, clears the dead id once
/// the fallback search answers with no usable match (or a match without a game id), leaving the id intact if
/// the fallback search itself failed so the next run can retry.
fn record_lookup(
    conn: &Connection,
    appid: &str,
    results: Result<Vec<HltbEntry>>,
    from_igdb: bool,
    preserve_flagged: Option<bool>,
    clear_id_on_miss: bool,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<Outcome> {
    let results = match results {
        Ok(r) => r,
        Err(e) => {
            if let Some(Refused(_, Some(secs))) = e.downcast_ref::<Refused>() {
                return Ok(Outcome::Limited((*secs).max(MIN_PAUSE_SECS)));
            }
            if e.is::<BotCheck>() {
                return Ok(Outcome::BotCheck);
            }
            return Ok(Outcome::Failed(problem_of(&e)));
        }
    };
    let Some(best) = results.iter().max_by(|a, b| a.similarity.partial_cmp(&b.similarity).unwrap_or(std::cmp::Ordering::Equal)) else {
        if clear_id_on_miss {
            clear_hltb_id(conn, appid)?;
        }
        save_cache_meta(conn, appid, None, Some(now))?;
        return Ok(Outcome::NoMatch);
    };
    if from_igdb && (best.main_story.is_none() || best.similarity < CONFIDENCE_FLOOR) {
        if clear_id_on_miss {
            clear_hltb_id(conn, appid)?;
        }
        save_cache_meta(conn, appid, None, Some(now))?;
        return Ok(Outcome::NoMatch);
    }
    if best.main_story.is_none() && best.main_extra.is_none() && best.completionist.is_none() {
        if clear_id_on_miss {
            clear_hltb_id(conn, appid)?;
        }
        save_cache_meta(conn, appid, None, Some(now))?;
        return Ok(Outcome::NoMatch);
    }
    let flagged = preserve_flagged.unwrap_or(best.similarity < CONFIDENCE_FLOOR);
    crate::repo::upsert_hltb_time(conn, appid, best.main_story, best.main_extra, best.completionist, flagged)?;
    if clear_id_on_miss && best.game_id.is_none() {
        clear_hltb_id(conn, appid)?;
    }
    save_cache_meta(conn, appid, best.game_id, Some(now))?;
    Ok(Outcome::Found { flagged })
}

/// Games with play time or a finish first, then by name, so a run that is cut short has done the
/// games that matter most.
pub(crate) fn lookup_order<'a>(missing: Vec<(&'a String, &'a crate::repo::OwnedGame)>, finished: &HashSet<String>) -> Vec<(&'a String, &'a crate::repo::OwnedGame)> {
    let mut missing = missing;
    missing.sort_by_cached_key(|(appid, g)| (!(g.playtime_minutes > 0 || finished.contains(appid.as_str())), g.name.to_lowercase(), (*appid).clone()));
    missing
}

/// One pooled client for every run (the lookups send Moth's named user agent).
fn client() -> reqwest::blocking::Client {
    static CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    CLIENT.get_or_init(|| reqwest::blocking::Client::builder().connect_timeout(crate::fetch::CONNECT_TIMEOUT).build().unwrap_or_else(|_| reqwest::blocking::Client::new())).clone()
}

pub struct FillRun<'a> {
    pub endpoints: &'a HltbEndpoints,
    pub gate: &'a Gate,
    pub finished: &'a HashSet<String>,
    pub limit: Option<usize>,
}

/// Looks up every game with no main_hours yet (waiting `NO_MATCH_WAIT_DAYS` after an unmatched search),
/// every game whose times came from IGDB (HowLongToBeat comes first), and cached HowLongToBeat rows with
/// a stored `hltb_id` older than `CACHE_DAYS`, one request at a time with `endpoints.pace` between them.
/// Missing-length and IGDB games run ahead of 14-day refreshes, ordered by `lookup_order`. Manual
/// corrections (rows with no `hltb_id`) are left alone, an IGDB row is replaced only by a confident
/// HowLongToBeat main time, and every missing appid gets a needs_review placeholder up front so the app
/// always has something to show. A configured `limit` is honoured; with none the run goes to the end,
/// unless the site refuses `MAX_CONSECUTIVE_ERRORS` requests in a row or Cancel arrives.
pub fn fill_times(conn: &Connection, games: &HashMap<String, crate::repo::OwnedGame>, run: &FillRun) -> Result<FillTimesSummary> {
    fill_times_at(conn, games, run, chrono::Utc::now())
}

fn fill_times_at(conn: &Connection, games: &HashMap<String, crate::repo::OwnedGame>, run: &FillRun, now: chrono::DateTime<chrono::Utc>) -> Result<FillTimesSummary> {
    let existing = crate::repo::load_hltb_times(conn)?;
    let cache = load_cache(conn)?;
    let from_igdb = |appid: &str| existing.get(appid).is_some_and(|e| e.source == crate::repo::TimeSource::Igdb);
    let missing: Vec<_> = games.iter().filter(|(appid, _)| needs_lookup(existing.get(appid.as_str()), cache.get(appid.as_str()), now)).collect();

    let fresh: Vec<&String> = missing.iter().map(|(appid, _)| *appid).filter(|appid| !existing.contains_key(appid.as_str())).collect();
    if !fresh.is_empty() {
        crate::db::write(conn, |tx| {
            for appid in &fresh {
                crate::repo::upsert_hltb_time(tx, appid, None, None, None, true)?;
            }
            anyhow::Ok(())
        })?;
    }

    let mut queue = lookup_order(missing, run.finished);
    queue.sort_by_key(|(appid, _)| existing.get(appid.as_str()).is_some_and(|e| e.source == crate::repo::TimeSource::Hltb && e.main.is_some()));
    queue.truncate(run.limit.unwrap_or(usize::MAX));
    let mut summary = FillTimesSummary { looked_up: 0, found: 0, flagged: 0, unmatched: 0, failed: 0, stopped_after_errors: false, pause_secs: None, bot_check: false, problem: None };
    if queue.is_empty() {
        return Ok(summary);
    }

    let client = client();
    let mut session: Option<HltbSession> = None;
    let mut wiki_answers = true;
    let mut unmatched_appids: Vec<String> = Vec::new();
    let mut in_a_row = 0;
    for (n, (appid, g)) in queue.into_iter().enumerate() {
        if run.gate.check().is_err() {
            break;
        }
        if n > 0 {
            std::thread::sleep(run.endpoints.pace);
        }
        let mut stored_id = cache.get(appid.as_str()).and_then(|m| m.hltb_id);
        let from_wiki = stored_id.is_none() && wiki_answers && moth_core::igdb::steam_body(appid).is_some();
        if from_wiki {
            match wiki_hltb_id(&client, &run.endpoints.wiki, appid) {
                Ok(id) => stored_id = id,
                Err(_) => wiki_answers = false,
            }
        }
        let mut preserve_flagged = None;
        let mut fell_back_from_404 = false;
        let results = if let Some(hltb_id) = stored_id {
            match fetch_game_page(&client, &run.endpoints.base, hltb_id) {
                Ok(Some(mut entry)) => {
                    if from_wiki {
                        entry.similarity = similar(&g.name, Some(&entry.game_name), &extract_numbers(&g.name), false);
                    } else {
                        preserve_flagged = existing.get(appid.as_str()).map(|e| e.needs_review);
                    }
                    Ok(vec![entry])
                }
                Ok(None) => {
                    fell_back_from_404 = true;
                    if run.gate.check().is_err() {
                        break;
                    }
                    let s = session.get_or_insert_with(|| establish_session_at(&client, &run.endpoints.base, run.gate));
                    if run.gate.check().is_err() {
                        break;
                    }
                    if s.bot_check {
                        summary.bot_check = true;
                        summary.problem = Some(Problem::Blocked);
                        summary.pause_secs = Some(MIN_PAUSE_SECS);
                        break;
                    }
                    if let Some(secs) = s.rate_limited {
                        summary.problem = Some(Problem::RateLimited);
                        summary.pause_secs = Some(secs);
                        summary.stopped_after_errors = true;
                        break;
                    }
                    search(&client, s, &g.name)
                }
                Err(e) => Err(e),
            }
        } else {
            let s = session.get_or_insert_with(|| establish_session_at(&client, &run.endpoints.base, run.gate));
            if run.gate.check().is_err() {
                break;
            }
            if s.bot_check {
                summary.bot_check = true;
                summary.problem = Some(Problem::Blocked);
                summary.pause_secs = Some(MIN_PAUSE_SECS);
                break;
            }
            if let Some(secs) = s.rate_limited {
                summary.problem = Some(Problem::RateLimited);
                summary.pause_secs = Some(secs);
                summary.stopped_after_errors = true;
                break;
            }
            search(&client, s, &g.name)
        };
        summary.looked_up += 1;
        match record_lookup(conn, appid, results, from_igdb(appid), preserve_flagged, fell_back_from_404, now)? {
            Outcome::Found { flagged } => {
                in_a_row = 0;
                summary.found += 1;
                summary.flagged += usize::from(flagged);
            }
            Outcome::NoMatch => {
                in_a_row = 0;
                summary.unmatched += 1;
                unmatched_appids.push(appid.clone());
            }
            Outcome::Limited(secs) => {
                in_a_row += 1;
                summary.failed += 1;
                summary.problem = Some(Problem::RateLimited);
                summary.pause_secs = Some(secs);
                summary.stopped_after_errors = true;
                break;
            }
            Outcome::BotCheck => {
                in_a_row += 1;
                summary.failed += 1;
                summary.problem = Some(Problem::Blocked);
                summary.pause_secs = Some(MIN_PAUSE_SECS);
                summary.stopped_after_errors = true;
                summary.bot_check = true;
                break;
            }
            Outcome::Failed(problem) => {
                in_a_row += 1;
                summary.failed += 1;
                summary.problem = Some(problem);
                if in_a_row >= MAX_CONSECUTIVE_ERRORS {
                    summary.stopped_after_errors = true;
                    break;
                }
            }
        }
    }
    if summary.found == 0 && summary.unmatched >= MIN_EMPTY_ANSWERS {
        summary.problem = Some(Problem::NoSearch);
        if !unmatched_appids.is_empty() {
            crate::db::write(conn, |tx| {
                for appid in &unmatched_appids {
                    save_cache_meta(tx, appid, None, None)?;
                }
                anyhow::Ok(())
            })?;
        }
    }
    if !summary.stopped_after_errors && !summary.bot_check && summary.problem != Some(Problem::NoSearch) && (summary.found > 0 || summary.unmatched > 0 || in_a_row == 0) {
        summary.problem = None;
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_ratio_matches_python_difflib_reference_values() {
        assert!((sequence_ratio("Hades", "Hades") - 1.0).abs() < 1e-6);
        assert!((sequence_ratio("Hades", "Hades II") - 0.7692307692307693).abs() < 1e-4);
        assert!((sequence_ratio("Split Fiction", "A Way Out") - 0.09090909090909091).abs() < 1e-4);
        assert!((sequence_ratio("The Witcher 3", "The Witcher 3: Wild Hunt") - 0.7027027027027027).abs() < 1e-4);
        assert!((sequence_ratio("", "") - 1.0).abs() < 1e-6);
        assert!((sequence_ratio("abc", "") - 0.0).abs() < 1e-6);
    }

    #[test]
    fn extract_numbers_keeps_only_all_digit_tokens() {
        assert_eq!(extract_numbers("Hades 2"), vec!["2".to_string()]);
        assert_eq!(extract_numbers("The Witcher 3: Wild Hunt"), Vec::<String>::new());
        assert_eq!(extract_numbers("Persona 5 Royal"), vec!["5".to_string()]);
    }

    #[test]
    fn similar_penalizes_missing_query_number_in_candidate() {
        let numbers = extract_numbers("Hades 2");
        let with_number = similar("Hades 2", Some("Hades 2"), &numbers, true);
        let without_number = similar("Hades 2", Some("Hades"), &numbers, true);
        assert!(with_number > without_number);
        assert!((with_number - without_number - 0.0).abs() > 0.05, "penalty should meaningfully separate the two");
    }

    #[test]
    fn similar_no_query_numbers_means_no_penalty_possible() {
        let numbers = extract_numbers("Hades");
        assert!(numbers.is_empty());
        let sim = similar("Hades", Some("Hades: Reckoning"), &numbers, true);
        assert!((sim - sequence_ratio("Hades", "Hades: Reckoning")).abs() < 1e-9);
    }

    #[test]
    fn similar_none_candidate_is_zero() {
        assert_eq!(similar("Hades", None, &[], true), 0.0);
    }

    #[test]
    fn extract_search_url_keeps_the_whole_path_and_skips_the_error_report() {
        let script = r#"fetch("/api/error",{method:"POST",body:e}); fetch("/api/search/site?x=1", {method: "POST", headers: {}}); other();"#;
        assert_eq!(extract_search_url(script), Some("api/search/site".to_string()));
    }

    #[test]
    fn extract_search_url_ignores_get_fetch_calls() {
        let script = r#"fetch("/api/other", {method: "GET"});"#;
        assert_eq!(extract_search_url(script), None);
    }

    #[test]
    fn extract_search_url_no_match_returns_none() {
        assert_eq!(extract_search_url("no fetch calls here at all"), None);
    }

    #[test]
    fn find_app_scripts_filters_to_app_bundle_when_requested() {
        let html = r#"<script src="/_next/static/chunks/_app-abc123.js"></script><script src="/_next/static/chunks/other.js"></script>"#;
        assert_eq!(find_app_scripts(html, true), vec!["/_next/static/chunks/_app-abc123.js".to_string()]);
        assert_eq!(find_app_scripts(html, false).len(), 2);
    }

    #[test]
    fn parse_entry_converts_seconds_to_hours() {
        let elem = json!({"game_name": "Hades", "comp_main": 5400, "comp_plus": 10800, "comp_100": 36000});
        let entry = parse_entry(&elem, "Hades", &[]).unwrap();
        assert_eq!(entry.main_story, Some(1.5));
        assert_eq!(entry.main_extra, Some(3.0));
        assert_eq!(entry.completionist, Some(10.0));
        assert!((entry.similarity - 1.0).abs() < 1e-6);
    }

    #[test]
    fn parse_entry_missing_game_name_is_none() {
        let elem = json!({"comp_main": 5400});
        assert!(parse_entry(&elem, "Hades", &[]).is_none());
    }

    #[test]
    fn parse_entry_a_zero_time_is_no_time() {
        let elem = json!({"game_name": "Rocket League", "comp_main": 0, "comp_plus": 0, "comp_100": 7200});
        let entry = parse_entry(&elem, "Rocket League", &[]).unwrap();
        assert_eq!((entry.main_story, entry.main_extra, entry.completionist), (None, None, Some(2.0)));
    }

    #[test]
    fn parse_entry_missing_time_fields_are_none_not_zero() {
        let elem = json!({"game_name": "Hades"});
        let entry = parse_entry(&elem, "Hades", &[]).unwrap();
        assert_eq!(entry.main_story, None);
        assert_eq!(entry.main_extra, None);
        assert_eq!(entry.completionist, None);
    }

    fn game(name: &str, minutes: i64) -> crate::repo::OwnedGame {
        crate::repo::OwnedGame { name: name.to_string(), playtime_minutes: minutes, installed: None }
    }

    fn library(list: &[(&str, &str, i64)]) -> HashMap<String, crate::repo::OwnedGame> {
        list.iter().map(|(a, n, m)| (a.to_string(), game(n, *m))).collect()
    }

    fn answering(status: u16) -> crate::stub_http::Stub {
        crate::stub_http::serve(move |target| if target.starts_with("/api/s") && status == 200 { (200, r#"{"data":[{"game_name":"Alpha","comp_main":36000}]}"#.to_string()) } else if target.starts_with("/api/s") { (status, "{}".to_string()) } else { (404, "{}".to_string()) })
    }

    fn run<'a>(_stub: &crate::stub_http::Stub, gate: &'a Gate, finished: &'a HashSet<String>, limit: Option<usize>, endpoints: &'a HltbEndpoints) -> FillRun<'a> {
        FillRun { endpoints, gate, finished, limit }
    }

    fn endpoints(stub: &crate::stub_http::Stub) -> HltbEndpoints {
        HltbEndpoints { base: format!("{}/", stub.base), gog_api: format!("{}/gogapi/", stub.base), gog_store: format!("{}/gogstore/", stub.base), wiki: format!("{}/wiki/", stub.base), pace: Duration::ZERO }
    }

    fn searched(stub: &crate::stub_http::Stub) -> Vec<String> {
        stub.heads()
            .iter()
            .filter(|h| h.starts_with("POST"))
            .map(|h| {
                let body = h.split("\r\n\r\n").nth(1).unwrap_or_default();
                serde_json::from_str::<Value>(body).unwrap()["searchTerms"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")
            })
            .collect()
    }

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    #[test]
    fn a_search_answer_reads_whole_and_a_cut_or_mistyped_one_finds_nothing() {
        let valid = r#"{"data":[{"game_name":"Alpha","comp_main":36000}]}"#;
        let stub = crate::stub_http::serve(move |t| match t {
            t if t.starts_with("/api/s") && t.contains("cut") => (200, valid[..valid.len() / 2].to_string()),
            t if t.starts_with("/api/s") && t.contains("typed") => (200, r#"{"data":{"game_name":"Alpha","comp_main":36000}}"#.to_string()),
            t if t.starts_with("/api/s") => (200, valid.to_string()),
            _ => (404, "{}".to_string()),
        });
        let client = reqwest::blocking::Client::new();
        let at = |path: &str| HltbSession { base: format!("{}/", stub.base), search_url: format!("{}/api/s/{path}", stub.base), auth: None, bot_check: false, rate_limited: None };
        assert_eq!(search(&client, &at("ok"), "Alpha").unwrap().len(), 1);
        assert!(search(&client, &at("cut"), "Alpha").is_err(), "a cut-off answer is an error, not no match");
        assert!(search(&client, &at("typed"), "Alpha").unwrap().is_empty(), "a data field of another type has no entries");
    }

    #[test]
    fn a_page_over_8_mb_and_a_search_answer_over_1_mb_are_not_read() {
        use crate::stub_http::Answer;
        let stub = crate::stub_http::serve_raw(|t| {
            if t.starts_with("/api/s") {
                Answer::bytes(vec![b' '; crate::bounded::LOOKUP as usize + 1], "application/json")
            } else if t == "/" {
                Answer::bytes(format!(r#"<script src="/_app-1.js"></script>{}"#, " ".repeat(crate::bounded::PAGE as usize)).into_bytes(), "text/html")
            } else {
                Answer::status(404)
            }
        });
        let client = reqwest::blocking::Client::new();
        let session = establish_session_at(&client, &format!("{}/", stub.base), &Gate::default());
        assert!(!stub.requests().iter().any(|r| r.contains("_app-1.js")), "no script is looked for in a page over the cap");
        assert!(session.auth.is_none(), "an init answer over the cap gives no token");
        let Err(err) = search(&client, &session, "Alpha") else { panic!("an answer over the cap is not read") };
        assert!(err.to_string().contains("larger than 1 MB"), "{err}");
    }

    fn scripts_asked(stub: &crate::stub_http::Stub) -> usize {
        stub.requests().iter().filter(|r| r.contains(".js")).count()
    }

    #[test]
    fn script_discovery_stops_at_its_count_and_byte_caps() {
        use crate::stub_http::Answer;
        let page: String = (0..100).map(|n| format!(r#"<script src="/_app-{n}.js"></script>"#)).collect();
        let stub = crate::stub_http::serve_raw(move |t| match t {
            "/" => Answer::bytes(page.clone().into_bytes(), "text/html"),
            t if t.ends_with(".js") => Answer::bytes(vec![b'x'; 100], "text/javascript"),
            _ => Answer::status(404),
        });
        let client = reqwest::blocking::Client::new();
        let base = format!("{}/", stub.base);
        let gate = Gate::default();
        let session = establish(&client, &base, Discovery { gate: &gate, scripts_left: 3, bytes_left: 1 << 20, bot_check: false, rate_limited: None });
        assert_eq!(scripts_asked(&stub), 3, "three scripts over both passes, not two hundred");
        assert_eq!(stub.requests().iter().filter(|r| *r == "/").count(), 1, "the second pass does not fetch the page once the cap is spent");
        assert!(session.search_url.ends_with(STATIC_SEARCH_PATH));
        let stub_bytes = crate::stub_http::serve_raw(|t| match t {
            "/" => Answer::bytes((0..10).map(|n| format!(r#"<script src="/_app-{n}.js"></script>"#)).collect::<String>().into_bytes(), "text/html"),
            t if t.ends_with(".js") => Answer::bytes(vec![b'x'; 100], "text/javascript"),
            _ => Answer::status(404),
        });
        establish(&client, &format!("{}/", stub_bytes.base), Discovery { gate: &gate, scripts_left: MAX_SCRIPTS, bytes_left: 250, bot_check: false, rate_limited: None });
        assert_eq!(scripts_asked(&stub_bytes), 3, "two whole scripts, then a third refused past the 250 bytes left");
        assert_eq!(MAX_SCRIPT_BYTES, crate::bounded::LIBRARY);
    }

    #[test]
    fn cancel_during_script_discovery_stops_it_before_the_next_request() {
        use crate::stub_http::Answer;
        let gate = Gate::default();
        let cancel = gate.clone();
        let stub = crate::stub_http::serve_raw(move |t| match t {
            "/" => Answer::bytes((0..10).map(|n| format!(r#"<script src="/_app-{n}.js"></script>"#)).collect::<String>().into_bytes(), "text/html"),
            t if t.ends_with(".js") => {
                cancel.cancel();
                Answer::bytes(b"no endpoint here".to_vec(), "text/javascript")
            }
            _ => Answer::status(404),
        });
        let client = reqwest::blocking::Client::new();
        let session = establish_session_at(&client, &format!("{}/", stub.base), &gate);
        assert_eq!(scripts_asked(&stub), 1);
        assert_eq!(stub.requests().len(), 2, "the page and one script: no second pass, no token request");
        assert!(session.auth.is_none());
        let games = library(&[("1", "Alpha", 0)]);
        let ep = endpoints(&stub);
        assert_eq!(fill_times(&conn(), &games, &run(&stub, &gate, &HashSet::new(), None, &ep)).unwrap().looked_up, 0);
    }

    #[test]
    fn games_with_play_time_or_a_finish_go_first_then_by_name() {
        let stub = answering(200);
        let ep = endpoints(&stub);
        let games = library(&[("1", "bravo", 0), ("2", "Alpha", 0), ("3", "zulu", 90), ("4", "mike", 0), ("5", "Yankee", 0)]);
        let finished: HashSet<String> = ["4".to_string()].into();
        let gate = Gate::default();
        fill_times(&conn(), &games, &run(&stub, &gate, &finished, None, &ep)).unwrap();
        assert_eq!(searched(&stub), ["mike", "zulu", "Alpha", "bravo", "Yankee"]);
    }

    #[test]
    fn a_big_library_is_looked_up_in_full() {
        let stub = answering(200);
        let ep = endpoints(&stub);
        let list: Vec<(String, String)> = (0..45).map(|n| (n.to_string(), format!("Game {n:02}"))).collect();
        let games: HashMap<_, _> = list.iter().map(|(a, n)| (a.clone(), game(n, 0))).collect();
        let c = conn();
        let summary = fill_times(&c, &games, &run(&stub, &Gate::default(), &HashSet::new(), None, &ep)).unwrap();
        assert_eq!(summary.looked_up, 45);
        assert_eq!(searched(&stub).len(), 45);
    }

    #[test]
    fn a_configured_limit_is_still_honoured() {
        let stub = answering(200);
        let ep = endpoints(&stub);
        let games = library(&[("1", "a", 0), ("2", "b", 0), ("3", "c", 0)]);
        let c = conn();
        let summary = fill_times(&c, &games, &run(&stub, &Gate::default(), &HashSet::new(), Some(2), &ep)).unwrap();
        assert_eq!(summary.looked_up, 2);
        assert!(crate::repo::load_hltb_times(&c).unwrap()["3"].needs_review, "the game the run did not reach keeps its placeholder");
    }

    #[test]
    fn five_refused_requests_in_a_row_stop_the_run() {
        let stub = answering(403);
        let ep = endpoints(&stub);
        let list: Vec<(String, String)> = (0..12).map(|n| (n.to_string(), format!("Game {n:02}"))).collect();
        let games: HashMap<_, _> = list.iter().map(|(a, n)| (a.clone(), game(n, 0))).collect();
        let c = conn();
        let summary = fill_times(&c, &games, &run(&stub, &Gate::default(), &HashSet::new(), None, &ep)).unwrap();
        assert_eq!(searched(&stub).len(), 5);
        assert!(summary.stopped_after_errors);
        assert_eq!(summary.problem, Some(Problem::Blocked));
        assert_eq!(summary.log_line(), "hltb: 5 looked up, 0 found, 0 flagged, stopped after 5 errors, problem Blocked");
        assert_eq!(crate::repo::load_hltb_times(&c).unwrap().len(), 12, "every game still has a placeholder");
    }

    fn many(count: usize) -> HashMap<String, crate::repo::OwnedGame> {
        (0..count).map(|n| (n.to_string(), game(&format!("Game {n:02}"), 0))).collect()
    }

    #[test]
    fn a_refusal_a_missing_search_and_a_server_error_each_name_their_problem() {
        for (status, expected) in [(403, Problem::Blocked), (401, Problem::Blocked), (429, Problem::RateLimited), (404, Problem::NoSearch), (503, Problem::Unreachable)] {
            let stub = answering(status);
            let summary = fill_times(&conn(), &many(8), &run(&stub, &Gate::default(), &HashSet::new(), None, &endpoints(&stub))).unwrap();
            assert_eq!((summary.problem, summary.stopped_after_errors, summary.found), (Some(expected), true, 0), "status {status}");
        }
    }

    #[test]
    fn a_search_that_times_out_is_a_timeout_and_not_a_missing_game() {
        let stub = crate::stub_http::serve(|_| {
            std::thread::sleep(Duration::from_millis(400));
            (200, "{}".to_string())
        });
        let error = reqwest::blocking::Client::new().get(&stub.base).timeout(Duration::from_millis(50)).send().unwrap_err();
        assert_eq!(problem_of(&anyhow::Error::from(error)), Problem::TimedOut);
        assert_eq!(problem_of(&anyhow::anyhow!("not json")), Problem::Unreachable);
    }

    #[test]
    fn a_few_games_that_all_fail_still_name_the_problem_without_reaching_the_stop() {
        let stub = answering(403);
        let summary = fill_times(&conn(), &many(3), &run(&stub, &Gate::default(), &HashSet::new(), None, &endpoints(&stub))).unwrap();
        assert_eq!((summary.problem, summary.stopped_after_errors, summary.failed), (Some(Problem::Blocked), false, 3));
    }

    #[test]
    fn a_site_that_answers_nothing_for_every_game_is_a_changed_search_but_unlisted_games_are_not() {
        let empty = crate::stub_http::serve(|t| if t.starts_with("/api/s") { (200, r#"{"data":[]}"#.to_string()) } else { (404, "{}".to_string()) });
        let c = conn();
        let summary = fill_times(&c, &many(40), &run(&empty, &Gate::default(), &HashSet::new(), None, &endpoints(&empty))).unwrap();
        assert_eq!((summary.problem, summary.looked_up), (Some(Problem::NoSearch), 40));
        assert_eq!(crate::repo::load_hltb_times(&c).unwrap().len(), 40, "every game keeps its placeholder");

        let listed_first = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = listed_first.clone();
        let some_listed = crate::stub_http::serve(move |t| {
            if !t.starts_with("/api/s") || t.contains("init") {
                return (404, "{}".to_string());
            }
            if seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 { (200, r#"{"data":[{"game_name":"Game 00","comp_main":36000}]}"#.to_string()) } else { (200, r#"{"data":[]}"#.to_string()) }
        });
        let summary = fill_times(&conn(), &many(40), &run(&some_listed, &Gate::default(), &HashSet::new(), None, &endpoints(&some_listed))).unwrap();
        assert_eq!((summary.problem, summary.looked_up), (None, 40), "a real no-match is a normal answer");
    }

    #[test]
    fn a_later_good_run_fills_the_placeholders_and_clears_the_stored_problem() {
        let dir = std::env::temp_dir().join(format!("moth-hltb-repair-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let c = conn();
        let games = library(&[("1", "Alpha", 0)]);
        let blocked = answering(403);
        let first = fill_times(&c, &games, &run(&blocked, &Gate::default(), &HashSet::new(), None, &endpoints(&blocked))).unwrap();
        crate::hltb_status::record(&dir, first.problem, chrono::Utc::now());
        assert_eq!(crate::hltb_status::current_problem(&dir), Some(Problem::Blocked));
        assert!(crate::repo::load_hltb_times(&c).unwrap()["1"].main.is_none());

        let working = answering(200);
        let second = fill_times(&c, &games, &run(&working, &Gate::default(), &HashSet::new(), None, &endpoints(&working))).unwrap();
        crate::hltb_status::record(&dir, second.problem, chrono::Utc::now());
        assert_eq!(second.problem, None);
        assert_eq!(crate::hltb_status::current_problem(&dir), None);
        assert_eq!(crate::repo::load_hltb_times(&c).unwrap()["1"].main, Some(10.0));
    }

    #[test]
    fn a_found_game_between_errors_resets_the_count() {
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = hits.clone();
        let stub = crate::stub_http::serve(move |target| {
            if !target.starts_with("/api/s") || target.contains("init") {
                return (404, "{}".to_string());
            }
            let n = seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n % 5 == 4 { (200, r#"{"data":[]}"#.to_string()) } else { (500, "{}".to_string()) }
        });
        let ep = endpoints(&stub);
        let list: Vec<(String, String)> = (0..14).map(|n| (n.to_string(), format!("Game {n:02}"))).collect();
        let games: HashMap<_, _> = list.iter().map(|(a, n)| (a.clone(), game(n, 0))).collect();
        let summary = fill_times(&conn(), &games, &run(&stub, &Gate::default(), &HashSet::new(), None, &ep)).unwrap();
        assert!(!summary.stopped_after_errors);
        assert_eq!((summary.looked_up, summary.unmatched, summary.failed), (14, 2, 12));
    }

    #[test]
    fn manual_corrections_are_never_looked_up_or_overwritten() {
        let stub = answering(200);
        let ep = endpoints(&stub);
        let c = conn();
        crate::repo::upsert_hltb_time(&c, "1", Some(7.5), None, None, false).unwrap();
        let games = library(&[("1", "Alpha", 0), ("2", "Alpha Two", 0)]);
        fill_times(&c, &games, &run(&stub, &Gate::default(), &HashSet::new(), None, &ep)).unwrap();
        assert_eq!(searched(&stub), ["Alpha Two"]);
        assert_eq!(crate::repo::load_hltb_times(&c).unwrap()["1"].main, Some(7.5));
    }

    #[test]
    fn an_igdb_time_is_asked_about_again_and_only_a_confident_main_time_replaces_it() {
        let c = conn();
        let igdb = |c: &Connection, appid: &str| crate::repo::upsert_time(c, appid, [Some(3.0), None, Some(9.0)], false, crate::repo::TimeSource::Igdb).unwrap();
        igdb(&c, "1");
        igdb(&c, "2");
        let stub = answering(200);
        let ep = endpoints(&stub);
        fill_times(&c, &library(&[("1", "Alpha", 0)]), &run(&stub, &Gate::default(), &HashSet::new(), None, &ep)).unwrap();
        let row = &crate::repo::load_hltb_times(&c).unwrap()["1"];
        assert_eq!((row.main, row.full, row.source), (Some(10.0), None, crate::repo::TimeSource::Hltb), "HowLongToBeat comes first");
        let unsure = crate::stub_http::serve(|t| if t.starts_with("/api/s") { (200, r#"{"data":[{"game_name":"Alphabet","comp_main":36000},{"game_name":"Bravo","comp_100":7200}]}"#.to_string()) } else { (404, "{}".to_string()) });
        let ep = endpoints(&unsure);
        fill_times(&c, &library(&[("2", "Alpha", 0)]), &run(&unsure, &Gate::default(), &HashSet::new(), None, &ep)).unwrap();
        let row = &crate::repo::load_hltb_times(&c).unwrap()["2"];
        assert_eq!((row.main, row.source), (Some(3.0), crate::repo::TimeSource::Igdb), "a doubtful match does not replace IGDB's");
    }

    #[test]
    fn a_match_with_no_times_never_blanks_the_lengths_a_row_already_had() {
        let c = conn();
        crate::repo::upsert_hltb_time(&c, "1", None, Some(14.0), Some(30.0), true).unwrap();
        let empty = crate::stub_http::serve(|t| if t.starts_with("/api/s") { (200, r#"{"data":[{"game_name":"Alpha"}]}"#.to_string()) } else { (404, "{}".to_string()) });
        let ep = endpoints(&empty);
        let summary = fill_times(&c, &library(&[("1", "Alpha", 0)]), &run(&empty, &Gate::default(), &HashSet::new(), None, &ep)).unwrap();
        assert_eq!((summary.found, summary.unmatched), (0, 1));
        let row = &crate::repo::load_hltb_times(&c).unwrap()["1"];
        assert_eq!((row.extra, row.full), (Some(14.0), Some(30.0)));
    }

    #[test]
    fn a_cancelled_run_looks_nothing_up() {
        let stub = answering(200);
        let ep = endpoints(&stub);
        let gate = Gate::default();
        gate.cancel();
        let games = library(&[("1", "Alpha", 0)]);
        let summary = fill_times(&conn(), &games, &run(&stub, &gate, &HashSet::new(), None, &ep)).unwrap();
        assert_eq!(summary.looked_up, 0);
        assert!(searched(&stub).is_empty());
    }

    #[test]
    fn the_log_line_has_counts_only() {
        let s = FillTimesSummary { looked_up: 143, found: 143, flagged: 23, unmatched: 0, failed: 0, stopped_after_errors: false, pause_secs: None, bot_check: false, problem: None };
        assert_eq!(s.log_line(), "hltb: 143 looked up, 120 found, 23 flagged");
    }

    #[test]
    fn a_script_src_is_resolved_against_the_page_and_a_cdn_url_is_kept() {
        let base = "https://howlongtobeat.com/";
        assert_eq!(script_url(base, "/_next/static/chunks/_app-1.js").as_deref(), Some("https://howlongtobeat.com/_next/static/chunks/_app-1.js"));
        assert_eq!(script_url(base, "_next/a.js").as_deref(), Some("https://howlongtobeat.com/_next/a.js"));
        assert_eq!(script_url(base, "https://cdn.example.com/_app-2.js").as_deref(), Some("https://cdn.example.com/_app-2.js"));
        assert_eq!(script_url(base, "//cdn.example.com/x.js").as_deref(), Some("https://cdn.example.com/x.js"));
    }

    #[test]
    fn discovery_reads_the_page_once_and_never_fetches_a_script_twice() {
        use crate::stub_http::Answer;
        let stub = crate::stub_http::serve_raw(|t| match t {
            "/" => Answer::bytes(br#"<script src="/_app-1.js"></script><script src="/other.js"></script><script src="/_app-1.js"></script>"#.to_vec(), "text/html"),
            "/other.js" => Answer::bytes(br#"fetch("/api/find/abc", {method: "POST", body: x})"#.to_vec(), "text/javascript"),
            t if t.ends_with(".js") => Answer::bytes(b"nothing here".to_vec(), "text/javascript"),
            _ => Answer::status(404),
        });
        let session = establish_session_at(&reqwest::blocking::Client::new(), &format!("{}/", stub.base), &Gate::default());
        assert!(session.search_url.ends_with("api/find/abc"), "{}", session.search_url);
        let asked = stub.requests();
        assert_eq!(asked.iter().filter(|r| *r == "/").count(), 1, "{asked:?}");
        assert_eq!(asked.iter().filter(|r| *r == "/_app-1.js").count(), 1, "{asked:?}");
        assert_eq!(asked.iter().filter(|r| *r == "/other.js").count(), 1, "{asked:?}");
    }

    #[test]
    fn a_429_stops_the_run_at_once_and_keeps_its_retry_after() {
        use crate::stub_http::Answer;
        let stub = crate::stub_http::serve_posted_raw(|t, _| if t.starts_with("/api/s") && !t.contains("init") { (Answer::status(429), vec![("Retry-After", "900".to_string())]) } else { (Answer::status(404), vec![]) });
        let ep = endpoints(&stub);
        let summary = fill_times(&conn(), &many(8), &run(&stub, &Gate::default(), &HashSet::new(), None, &ep)).unwrap();
        assert_eq!(searched(&stub).len(), 1, "one refused search, not five");
        assert_eq!((summary.problem, summary.pause_secs, summary.stopped_after_errors, summary.failed), (Some(Problem::RateLimited), Some(900), true, 1));
        assert!(summary.log_line().contains("rate limited, paused 900s"), "{}", summary.log_line());

        let init_limited = crate::stub_http::serve_posted_raw(|t, _| if t.contains("init") { (Answer::status(429), vec![("Retry-After", "900".to_string())]) } else { (Answer::status(404), vec![]) });
        let summary = fill_times(&conn(), &many(8), &run(&init_limited, &Gate::default(), &HashSet::new(), None, &endpoints(&init_limited))).unwrap();
        assert_eq!(searched(&init_limited).len(), 0, "429 during init stops before searching");
        assert_eq!((summary.problem, summary.pause_secs, summary.stopped_after_errors), (Some(Problem::RateLimited), Some(900), true));
    }

    const BOT_CHECK: &[u8] = b"\n<!DOCTYPE html><html><head><title>Client Challenge</title></head><body><script src=\"/_app-challenge.js\"></script></body></html>";

    #[test]
    fn a_bot_check_in_place_of_search_results_stops_at_once_keeps_placeholders_and_clears_when_the_site_answers() {
        use crate::stub_http::Answer;
        let dir = std::env::temp_dir().join(format!("moth-hltb-botcheck-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let challenged = crate::stub_http::serve_raw(|t| if t.starts_with("/api/s") && !t.contains("init") { Answer::bytes(BOT_CHECK.to_vec(), "text/html") } else { Answer::status(404) });
        let c = conn();
        let summary = fill_times(&c, &many(8), &run(&challenged, &Gate::default(), &HashSet::new(), None, &endpoints(&challenged))).unwrap();
        assert_eq!(searched(&challenged).len(), 1, "one search answered with a bot check, not five");
        assert_eq!((summary.problem, summary.bot_check, summary.unmatched, summary.found), (Some(Problem::Blocked), true, 0, 0));
        assert_eq!(summary.log_line(), "hltb: 1 looked up, 0 found, 0 flagged, bot check, problem Blocked");
        let rows = crate::repo::load_hltb_times(&c).unwrap();
        assert!(rows.len() == 8 && rows.values().all(|r| r.main.is_none() && r.needs_review), "never stored as not listed");
        crate::hltb_status::record(&dir, summary.problem, chrono::Utc::now());
        assert_eq!(crate::hltb_status::current_problem(&dir), Some(Problem::Blocked));

        let working = answering(200);
        let again = fill_times(&c, &library(&[("0", "Alpha", 0)]), &run(&working, &Gate::default(), &HashSet::new(), None, &endpoints(&working))).unwrap();
        crate::hltb_status::record(&dir, again.problem, chrono::Utc::now());
        assert_eq!((again.problem, crate::hltb_status::current_problem(&dir)), (None, None));
        assert_eq!(crate::repo::load_hltb_times(&c).unwrap()["0"].main, Some(10.0));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_bot_check_home_page_sends_no_script_token_or_search_request() {
        use crate::stub_http::Answer;
        let stub = crate::stub_http::serve_raw(|t| if t == "/" { Answer::bytes(BOT_CHECK.to_vec(), "text/html") } else { Answer::json(r#"{"data":[{"game_name":"Game 00","comp_main":36000}]}"#) });
        let c = conn();
        let summary = fill_times(&c, &many(3), &run(&stub, &Gate::default(), &HashSet::new(), None, &endpoints(&stub))).unwrap();
        assert_eq!(stub.requests(), ["/wiki/api/appid.php?appid=0", "/"]);
        assert_eq!((summary.problem, summary.bot_check, summary.looked_up, summary.pause_secs), (Some(Problem::Blocked), true, 0, Some(MIN_PAUSE_SECS)));
        assert_eq!(summary.log_line(), "hltb: 0 looked up, 0 found, 0 flagged, bot check, problem Blocked");
        assert_eq!(crate::repo::load_hltb_times(&c).unwrap().len(), 3, "every game keeps its placeholder");
    }

    fn user_agents(stub: &crate::stub_http::Stub) -> Vec<String> {
        stub.heads()
            .iter()
            .filter_map(|h| {
                h.split("\r\n\r\n").next().unwrap_or_default().lines().find_map(|line| {
                    let (k, v) = line.split_once(':')?;
                    k.eq_ignore_ascii_case("user-agent").then(|| v.trim().to_string())
                })
            })
            .collect()
    }

    fn game_page_html(id: i64, name: &str, comp_main: i64, comp_plus: i64, comp_100: i64) -> Vec<u8> {
        format!(
            r#"<!DOCTYPE html><html><body><script id="__NEXT_DATA__" type="application/json">{{"props":{{"pageProps":{{"game":{{"data":{{"game":[{{"game_id":{id},"game_name":"{name}","comp_main":{comp_main},"comp_plus":{comp_plus},"comp_100":{comp_100}}}]}}}}}}}}}}</script></body></html>"#
        )
        .into_bytes()
    }

    fn at_day(day: u32) -> chrono::DateTime<chrono::Utc> {
        use chrono::TimeZone;
        chrono::Utc.with_ymd_and_hms(2026, 12, day, 12, 0, 0).unwrap()
    }

    #[test]
    fn gog_games_take_the_times_on_their_store_page_and_a_page_without_them_waits() {
        use crate::stub_http::Answer;
        let boxed = |icon: &str, time: &str| format!(r##"<div class="howlongtobeat-box"><span class="howlongtobeat-box__time"> {time} </span><span class="howlongtobeat-box__name">x</span><svg class="howlongtobeat-box__icon"><use xlink:href="#hltb-{icon}"></use></svg></div>"##);
        let page = [boxed("main", "11.5 h"), boxed("main-plus", "21.5 h"), boxed("completionist", "36 h"), boxed("combined", "15 h")].concat();
        let stub = crate::stub_http::serve_raw(move |t| match t {
            "/gogapi/products/1" => Answer::json(r#"{"links":{"product_card":"https://www.gog.com/game/suzerain"}}"#),
            "/gogapi/products/2" => Answer::json(r#"{"links":{"product_card":"https://www.gog.com/game/plain"}}"#),
            "/gogstore/game/suzerain" => Answer::bytes(page.clone().into_bytes(), "text/html"),
            "/gogstore/game/plain" => Answer::bytes(b"<p>no box</p>".to_vec(), "text/html"),
            _ => Answer::status(404),
        });
        let c = conn();
        let games = library(&[("gog:1", "Suzerain", 5), ("gog:2", "Plain", 0), ("620", "Portal 2", 0)]);
        crate::repo::upsert_time(&c, "gog:1", [Some(3.0), None, None], false, crate::repo::TimeSource::Igdb).unwrap();
        let (ep, gate, none) = (endpoints(&stub), Gate::default(), HashSet::new());
        let fill = |day| fill_from_gog(&c, &games, &run(&stub, &gate, &none, None, &ep), at_day(day)).unwrap();
        assert_eq!(fill(1), 1);
        let row = &crate::repo::load_hltb_times(&c).unwrap()["gog:1"];
        assert_eq!((row.main, row.extra, row.full, row.source, row.needs_review), (Some(11.5), Some(21.5), Some(36.0), crate::repo::TimeSource::Hltb, false));
        let asked = stub.requests().len();
        assert_eq!((fill(2), stub.requests().len()), (0, asked), "neither game is asked again the next day");
        fill(9);
        assert_eq!(stub.requests().len(), asked + 2, "only the page without times is read again after the wait");
    }

    #[test]
    fn a_steam_game_goes_straight_to_the_page_pcgamingwiki_names_and_a_different_game_is_flagged() {
        use crate::stub_http::Answer;
        let stub = crate::stub_http::serve_raw(|t| match t {
            "/wiki/api/appid.php?appid=1145360" => Answer::bytes(br#"<a href="https://howlongtobeat.com/game?id=62941">HLTB</a>"#.to_vec(), "text/html"),
            "/wiki/api/appid.php?appid=77" => Answer::bytes(br#"<a href="https://howlongtobeat.com/game/62941">HLTB</a>"#.to_vec(), "text/html"),
            "/game/62941" => Answer::bytes(game_page_html(62941, "Hades", 75600, 144000, 324000), "text/html"),
            _ => Answer::status(404),
        });
        let c = conn();
        let games = library(&[("1145360", "Hades", 0), ("77", "Hades Technical Test", 0)]);
        let (ep, gate, none) = (endpoints(&stub), Gate::default(), HashSet::new());
        fill_times_at(&c, &games, &run(&stub, &gate, &none, None, &ep), at_day(1)).unwrap();
        let rows = crate::repo::load_hltb_times(&c).unwrap();
        assert_eq!((rows["1145360"].main, rows["1145360"].needs_review), (Some(21.0), false));
        assert!(rows["77"].needs_review);
        assert!(stub.requests().iter().all(|r| !r.contains("/api/s")), "no search was needed: {:?}", stub.requests());
    }

    #[test]
    fn every_request_sends_the_named_moth_user_agent_and_production_pace_is_at_least_one_second() {
        use crate::stub_http::Answer;
        let expected = format!("Moth/{} (+https://getmoth.app)", env!("CARGO_PKG_VERSION"));
        assert_eq!(USER_AGENT, expected);
        assert!(HltbEndpoints::production().pace >= Duration::from_secs(1));

        let stub = crate::stub_http::serve_raw(|t| match t {
            "/" => Answer::bytes(br#"<script src="/_app-1.js"></script>"#.to_vec(), "text/html"),
            "/_app-1.js" => Answer::bytes(br#"fetch("/api/find/x", {method: "POST"})"#.to_vec(), "text/javascript"),
            t if t.starts_with("/api/find/x/init") => Answer::json(r#"{"token":"tok","hpKey":"k","hpVal":"v"}"#),
            "/api/find/x" => Answer::json(r#"{"data":[{"game_id":68151,"game_name":"Hades","comp_main":72000}]}"#),
            "/game/68151" => Answer::bytes(game_page_html(68151, "Hades", 75600, 144000, 324000), "text/html"),
            _ => Answer::status(404),
        });
        let c = conn();
        let games = library(&[("1", "Hades", 0)]);
        let ep = endpoints(&stub);
        let gate = Gate::default();
        let empty = HashSet::new();
        fill_times_at(&c, &games, &run(&stub, &gate, &empty, None, &ep), at_day(1)).unwrap();
        fill_times_at(&c, &games, &run(&stub, &gate, &empty, None, &ep), at_day(16)).unwrap();

        let agents = user_agents(&stub);
        assert!(agents.len() >= 5, "{agents:?}");
        assert!(agents.iter().all(|ua| ua == &expected), "{agents:?}");
    }

    #[test]
    fn stored_hltb_id_reuses_game_page_without_searching_and_caches_for_14_days() {
        use crate::stub_http::Answer;
        let stub = crate::stub_http::serve_raw(|t| match t {
            t if t.starts_with("/api/s") && !t.contains("init") => Answer::json(r#"{"data":[{"game_id":68151,"game_name":"Hades","comp_main":72000}]}"#),
            "/game/68151" => Answer::bytes(game_page_html(68151, "Hades", 79200, 144000, 324000), "text/html"),
            _ => Answer::status(404),
        });
        let c = conn();
        let games = library(&[("1", "Hades", 0)]);
        let ep = endpoints(&stub);
        let gate = Gate::default();
        let empty = HashSet::new();

        let first = fill_times_at(&c, &games, &run(&stub, &gate, &empty, None, &ep), at_day(1)).unwrap();
        assert_eq!((first.looked_up, first.found), (1, 1));
        assert_eq!(searched(&stub), ["Hades"]);
        assert_eq!(crate::repo::load_hltb_times(&c).unwrap()["1"].main, Some(20.0));
        assert_eq!(load_cache(&c).unwrap()["1"].hltb_id, Some(68151));

        let within_cache = fill_times_at(&c, &games, &run(&stub, &gate, &empty, None, &ep), at_day(14)).unwrap();
        assert_eq!(within_cache.looked_up, 0, "13 days is inside the 14-day cache");
        assert_eq!(searched(&stub).len(), 1);

        let after_cache = fill_times_at(&c, &games, &run(&stub, &gate, &empty, None, &ep), at_day(15)).unwrap();
        assert_eq!((after_cache.looked_up, after_cache.found), (1, 1));
        assert_eq!(searched(&stub).len(), 1, "no new search once hltb_id is stored");
        assert!(stub.requests().iter().any(|r| r == "/game/68151"), "{:?}", stub.requests());
        let row = &crate::repo::load_hltb_times(&c).unwrap()["1"];
        assert_eq!((row.main, row.extra, row.full, row.needs_review), (Some(22.0), Some(40.0), Some(90.0), false));
    }

    #[test]
    fn no_match_waits_seven_days_before_retrying() {
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = hits.clone();
        let stub = crate::stub_http::serve(move |t| {
            if !t.starts_with("/api/s") || t.contains("init") {
                return (404, "{}".to_string());
            }
            if seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                (200, r#"{"data":[]}"#.to_string())
            } else {
                (200, r#"{"data":[{"game_id":99,"game_name":"Obscure Indie","comp_main":18000}]}"#.to_string())
            }
        });
        let c = conn();
        let games = library(&[("1", "Obscure Indie", 0)]);
        let ep = endpoints(&stub);
        let gate = Gate::default();
        let empty = HashSet::new();

        let first = fill_times_at(&c, &games, &run(&stub, &gate, &empty, None, &ep), at_day(1)).unwrap();
        assert_eq!((first.looked_up, first.unmatched), (1, 1));

        let too_soon = fill_times_at(&c, &games, &run(&stub, &gate, &empty, None, &ep), at_day(7)).unwrap();
        assert_eq!(too_soon.looked_up, 0, "6 days is still inside the 7-day wait");
        assert_eq!(searched(&stub).len(), 1);

        let after_wait = fill_times_at(&c, &games, &run(&stub, &gate, &empty, None, &ep), at_day(8)).unwrap();
        assert_eq!((after_wait.looked_up, after_wait.found), (1, 1));
        assert_eq!(searched(&stub).len(), 2);
        assert_eq!(crate::repo::load_hltb_times(&c).unwrap()["1"].main, Some(5.0));
    }

    #[test]
    fn a_short_429_or_challenge_stops_the_run_and_waits_at_least_60_seconds() {
        use crate::stub_http::Answer;
        let dir = std::env::temp_dir().join(format!("moth-hltb-pause-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let short_429 = crate::stub_http::serve_posted_raw(|t, _| if t.starts_with("/api/s") && !t.contains("init") { (Answer::status(429), vec![("Retry-After", "5".to_string())]) } else { (Answer::status(404), vec![]) });
        let summary = fill_times_at(&conn(), &many(5), &run(&short_429, &Gate::default(), &HashSet::new(), None, &endpoints(&short_429)), at_day(1)).unwrap();
        assert_eq!(searched(&short_429).len(), 1);
        assert_eq!((summary.problem, summary.stopped_after_errors), (Some(Problem::RateLimited), true));
        assert!(summary.pause_secs.unwrap_or(0) >= 60, "{:?}", summary.pause_secs);
        crate::hltb_status::record_paused(&dir, summary.problem, at_day(1), summary.pause_secs);
        assert!(crate::hltb_status::lookups_held(&dir, at_day(1) + chrono::Duration::seconds(59)));

        let challenged_game = crate::stub_http::serve_raw(|t| if t == "/game/42" { Answer::bytes(BOT_CHECK.to_vec(), "text/html") } else { Answer::status(404) });
        let c = conn();
        crate::repo::upsert_hltb_time(&c, "1", None, None, None, true).unwrap();
        save_cache_meta(&c, "1", Some(42), None).unwrap();
        let games = library(&[("1", "Alpha", 0), ("2", "Bravo", 0)]);
        let blocked = fill_times_at(&c, &games, &run(&challenged_game, &Gate::default(), &HashSet::new(), None, &endpoints(&challenged_game)), at_day(2)).unwrap();
        assert_eq!((blocked.problem, blocked.bot_check, blocked.looked_up), (Some(Problem::Blocked), true, 1));
        assert!(blocked.pause_secs.unwrap_or(0) >= 60, "{:?}", blocked.pause_secs);
        assert!(searched(&challenged_game).is_empty(), "stopped before searching the second game");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn igdb_still_fills_lengths_when_hltb_is_blocked_by_a_challenge() {
        use crate::stub_http::Answer;
        let challenged = crate::stub_http::serve_raw(|t| if t == "/" { Answer::bytes(BOT_CHECK.to_vec(), "text/html") } else { Answer::status(404) });
        let c = conn();
        let games = library(&[("620", "Portal 2", 0)]);
        let hltb_summary = fill_times_at(&c, &games, &run(&challenged, &Gate::default(), &HashSet::new(), None, &endpoints(&challenged)), at_day(1)).unwrap();
        assert_eq!((hltb_summary.problem, hltb_summary.bot_check), (Some(Problem::Blocked), true));

        let relay = crate::stub_http::serve(|t| if t == "/v1/lengths" { (200, r#"{"lengths":{"main":8.5,"extra":12.0,"full":20.0}}"#.to_string()) } else { (404, "{}".to_string()) });
        static TOKENS: crate::igdb::TokenCache = crate::igdb::TokenCache::new();
        static WAIT: crate::igdb::RelayWait = crate::igdb::RelayWait::new();
        let igdb_ep = crate::igdb::IgdbEndpoints { token: String::new(), api: String::new(), relay: format!("{}/v1/lengths", relay.base), pace: Duration::ZERO, tokens: &TOKENS, relay_wait: &WAIT };
        let empty = HashSet::new();
        let igdb_run = crate::igdb::FillRun { endpoints: &igdb_ep, gate: &Gate::default(), finished: &empty, limit: None, typed: &empty };
        let igdb_summary = crate::igdb::fill_times(&c, &games, None, &igdb_run).unwrap();
        assert_eq!((igdb_summary.looked_up, igdb_summary.found), (1, 1));
        let row = &crate::repo::load_hltb_times(&c).unwrap()["620"];
        assert_eq!((row.main, row.source), (Some(8.5), crate::repo::TimeSource::Igdb));
    }

    #[test]
    fn id_refresh_preserves_needs_review_and_404_clears_dead_id_to_search() {
        use crate::stub_http::Answer;
        let stub = crate::stub_http::serve_posted_raw(|t, _| match t {
            "/game/100" => (Answer::bytes(game_page_html(100, "Weird Match", 14 * 3600, 20 * 3600, 30 * 3600), "text/html"), vec![]),
            "/game/404" => (Answer::status(404), vec![]),
            t if t.starts_with("/api/s") && !t.contains("init") => (Answer::json(r#"{"data":[{"game_id":555,"game_name":"Dead ID Game","comp_main":36000,"comp_plus":0,"comp_100":0}]}"#), vec![]),
            _ => (Answer::status(404), vec![]),
        });
        let c = conn();
        crate::repo::upsert_hltb_time(&c, "1", Some(10.0), None, None, true).unwrap();
        save_cache_meta(&c, "1", Some(100), Some(at_day(1))).unwrap();
        crate::repo::upsert_hltb_time(&c, "2", Some(9.0), None, None, false).unwrap();
        save_cache_meta(&c, "2", Some(404), Some(at_day(1))).unwrap();

        let games = library(&[("1", "Flagged Game", 0), ("2", "Dead ID Game", 0)]);
        let summary = fill_times_at(&c, &games, &run(&stub, &Gate::default(), &HashSet::new(), None, &endpoints(&stub)), at_day(20)).unwrap();
        assert_eq!((summary.looked_up, summary.found), (2, 2));
        let times = crate::repo::load_hltb_times(&c).unwrap();
        assert_eq!((times["1"].main, times["1"].needs_review), (Some(14.0), true), "flagged refresh keeps needs_review");
        assert_eq!(times["2"].main, Some(10.0), "404 cleared dead hltb_id and fell back to search");
        assert_eq!(load_cache(&c).unwrap()["2"].hltb_id, Some(555));
    }

    #[test]
    fn unparseable_game_page_and_failed_404_fallback_preserve_hltb_id() {
        use crate::stub_http::Answer;
        let stub = crate::stub_http::serve_posted_raw(|t, _| match t {
            "/game/200" => (Answer::bytes(b"<!DOCTYPE html><html><body>Layout changed</body></html>".to_vec(), "text/html"), vec![]),
            "/game/404" => (Answer::status(404), vec![]),
            t if t.starts_with("/api/s") && !t.contains("init") => (Answer::status(503), vec![]),
            _ => (Answer::status(404), vec![]),
        });
        let c = conn();
        crate::repo::upsert_hltb_time(&c, "1", Some(10.0), None, None, false).unwrap();
        save_cache_meta(&c, "1", Some(200), Some(at_day(1))).unwrap();
        crate::repo::upsert_hltb_time(&c, "2", Some(9.0), None, None, false).unwrap();
        save_cache_meta(&c, "2", Some(404), Some(at_day(1))).unwrap();

        let games = library(&[("1", "Alpha", 0), ("2", "Bravo", 0)]);
        let summary = fill_times_at(&c, &games, &run(&stub, &Gate::default(), &HashSet::new(), None, &endpoints(&stub)), at_day(20)).unwrap();
        assert_eq!((summary.looked_up, summary.failed, summary.found), (2, 2, 0));
        let cache = load_cache(&c).unwrap();
        assert_eq!(cache["1"].hltb_id, Some(200), "unparseable 200 HTML must not clear hltb_id");
        assert_eq!(cache["2"].hltb_id, Some(404), "failed 404 fallback search must not clear hltb_id");
        assert_eq!(cache["1"].checked_at, Some(at_day(1)), "failed lookup must not advance checked_at");
        assert_eq!(cache["2"].checked_at, Some(at_day(1)), "failed fallback must not advance checked_at");
    }
}
