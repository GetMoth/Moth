use std::collections::HashMap;
use std::io::Read;
use std::time::Duration;

use anyhow::Result;
use moth_core::prices;
use reqwest::header::HeaderValue;
use rusqlite::Connection;

use crate::sync_control::Gate;

pub const PAUSE: &str = "itad";
pub const MAX_AGE_SECONDS: i64 = 86_400;
const BASE: &str = "https://api.isthereanydeal.com";
const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BYTES: u64 = 4 << 20;
const BATCH: usize = 100;
const PACE: Duration = Duration::from_millis(400);
const MAX_RETRY_WAIT: Duration = Duration::from_secs(60);
const MISS_RETRY_SECONDS: i64 = 7 * 86_400;
const MAX_CONSECUTIVE_ERRORS: usize = 5;

pub struct ItadEndpoints {
    pub base: String,
    pub pace: Duration,
    pub max_retry_wait: Duration,
}

impl ItadEndpoints {
    pub fn production() -> Self {
        Self { base: BASE.to_string(), pace: PACE, max_retry_wait: MAX_RETRY_WAIT }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetError {
    Paused,
    Stopped,
    NotHttps,
    Refused,
    RateLimited,
    Status(u16),
    Unreachable,
    TooLarge,
    Unreadable,
}

/// Epoch second before which no call is made: set when IsThereAnyDeal answers 429 and will not say how long to wait.
static COOLDOWN_UNTIL: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
const COOLDOWN_SECONDS: i64 = 900;

fn cooling_down() -> bool {
    !cfg!(test) && chrono::Utc::now().timestamp() < COOLDOWN_UNTIL.load(std::sync::atomic::Ordering::Acquire)
}

fn start_cooldown() {
    if !cfg!(test) {
        COOLDOWN_UNTIL.store(chrono::Utc::now().timestamp() + COOLDOWN_SECONDS, std::sync::atomic::Ordering::Release);
    }
}

pub fn paused() -> bool {
    crate::updates::remote_off(PAUSE)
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

struct Net<'a> {
    http: reqwest::blocking::Client,
    ep: &'a ItadEndpoints,
    key: &'a str,
    gate: &'a Gate,
}

pub(crate) fn read(response: reqwest::blocking::Response) -> Result<String, NetError> {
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

pub(crate) fn retry_after(response: &reqwest::blocking::Response) -> Option<Duration> {
    response.headers().get("retry-after")?.to_str().ok()?.trim().parse::<u64>().ok().map(Duration::from_secs)
}

impl<'a> Net<'a> {
    fn new(ep: &'a ItadEndpoints, key: &'a str, gate: &'a Gate) -> Result<Self, NetError> {
        Ok(Self { http: client()?, ep, key, gate })
    }

    fn send(&self, path: &str, body: Option<String>) -> Result<String, NetError> {
        let url = format!("{}{path}", self.ep.base);
        if !allowed(&url) {
            return Err(NetError::NotHttps);
        }
        for attempt in 0..2 {
            if paused() {
                return Err(NetError::Paused);
            }
            if cooling_down() {
                return Err(NetError::RateLimited);
            }
            self.gate.check().map_err(|_| NetError::Stopped)?;
            let mut key = HeaderValue::from_str(self.key).map_err(|_| NetError::Refused)?;
            key.set_sensitive(true);
            let request = match &body {
                Some(b) => self.http.post(&url).header("Content-Type", "application/json").body(b.clone()),
                None => self.http.get(&url),
            };
            let response = request.header("ITAD-API-Key", key).header("Accept", "application/json").send().map_err(|_| NetError::Unreachable)?;
            if response.status().as_u16() == 429 {
                match retry_after(&response) {
                    Some(wait) if attempt == 0 && wait <= self.ep.max_retry_wait => {
                        std::thread::sleep(wait);
                        continue;
                    }
                    _ => {
                        start_cooldown();
                        return Err(NetError::RateLimited);
                    }
                }
            }
            return read(response);
        }
        start_cooldown();
        Err(NetError::RateLimited)
    }
}

pub fn verify_key(ep: &ItadEndpoints, key: &str, gate: &Gate) -> Result<(), NetError> {
    let net = Net::new(ep, key, gate)?;
    // The shop list answers without a key, so only a keyed route can tell a wrong key from a right one.
    net.send("/games/prices/v3?country=US", Some(ids_body(&["018d937f-21e1-728e-86d7-9acb3c59f2bb".to_string()]))).map(|_| ())
}

/// English errors; `set_itad_key` gives them their code and the reader's language (`ipc_error::classify_named`).
pub fn check_key(ep: &ItadEndpoints, key: &str, gate: &Gate) -> Result<(), String> {
    match verify_key(ep, key, gate) {
        Ok(()) => Ok(()),
        Err(NetError::Refused) => Err(moth_core::ipc_error::english(moth_core::ipc_error::KEY_REFUSED, "IsThereAnyDeal")),
        Err(_) => Err(moth_core::i18n::i18n_key("Moth couldn't test the key right now, so it wasn't saved. Try again in a moment.").into()),
    }
}

fn valid_country(country: &str) -> Option<String> {
    (country.len() == 2 && country.bytes().all(|b| b.is_ascii_alphabetic())).then(|| country.to_ascii_uppercase())
}

fn ids_body(ids: &[String]) -> String {
    serde_json::Value::from(ids.to_vec()).to_string()
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ItadSummary {
    pub matched: usize,
    pub unmatched: usize,
    pub priced: usize,
    pub failed: usize,
    pub stopped: bool,
    /// IsThereAnyDeal refused the key during this run.
    pub refused: bool,
}

impl ItadSummary {
    /// What the Deals note keeps about this run.
    pub fn outcome(&self, looked_at: usize, paused: bool) -> moth_core::deals_note::Outcome {
        let n = |v: usize| u32::try_from(v).unwrap_or(u32::MAX);
        moth_core::deals_note::Outcome::Done { looked_at: n(looked_at), matched: n(self.matched), unmatched: n(self.unmatched), priced: n(self.priced), failed: n(self.failed), stopped: self.stopped, refused: self.refused, paused }
    }

    pub fn log_line(&self) -> String {
        let mut line = format!("itad: {} matched, {} unmatched, {} priced", self.matched, self.unmatched, self.priced);
        if self.failed > 0 {
            line.push_str(&format!(", {} failed", self.failed));
        }
        if self.stopped {
            line.push_str(", stopped");
        }
        line
    }
}

fn fatal(e: NetError) -> bool {
    matches!(e, NetError::Refused | NetError::Paused | NetError::Stopped | NetError::NotHttps | NetError::RateLimited)
}

pub struct Wish {
    pub appid: String,
    pub name: String,
}

pub struct PricesRun<'a> {
    pub endpoints: &'a ItadEndpoints,
    pub gate: &'a Gate,
    pub key: &'a str,
    pub country: &'a str,
    pub now: &'a str,
}

fn steam_ids(net: &Net) -> Result<Option<i64>, NetError> {
    Ok(prices::parse_shop_id(&net.send("/service/shops/map/v1", None)?, "Steam"))
}

fn miss(conn: &Connection, appid: &str, now: &str, summary: &mut ItadSummary) -> Result<(), NetError> {
    crate::repo::save_itad_miss(conn, appid, now).map_err(|_| NetError::Unreadable)?;
    summary.unmatched += 1;
    Ok(())
}

fn needs_match(known: Option<&crate::repo::ItadMatch>, now: &str) -> bool {
    match known {
        None => true,
        Some(m) => m.itad_id.is_none() && prices::is_stale(m.checked_at.as_deref(), now, MISS_RETRY_SECONDS),
    }
}

fn match_wishes(net: &Net, conn: &Connection, wishes: &[Wish], now: &str, summary: &mut ItadSummary) -> Result<(), NetError> {
    let known = crate::repo::load_itad_matches(conn).map_err(|_| NetError::Unreadable)?;
    let unknown: Vec<&Wish> = wishes.iter().filter(|w| needs_match(known.get(&w.appid), now) && !w.appid.starts_with("local:")).collect();
    let (steam, other): (Vec<&Wish>, Vec<&Wish>) = unknown.into_iter().partition(|w| w.appid.bytes().all(|b| b.is_ascii_digit()));
    let mut found: Vec<(&Wish, String, &str)> = Vec::new();
    if !steam.is_empty() {
        if let Some(shop) = steam_ids(net)? {
            for chunk in steam.chunks(BATCH) {
                std::thread::sleep(net.ep.pace);
                let keys: Vec<String> = chunk.iter().map(|w| format!("app/{}", w.appid)).collect();
                let map = prices::parse_lookup(&net.send(&format!("/lookup/id/shop/{shop}/v1"), Some(ids_body(&keys)))?);
                for (w, k) in chunk.iter().zip(&keys) {
                    match map.get(k) {
                        Some(id) => found.push((w, id.clone(), "shop-id")),
                        None => miss(conn, &w.appid, now, summary)?,
                    }
                }
            }
        } else {
            summary.unmatched += steam.len();
        }
    }
    for chunk in other.chunks(BATCH) {
        std::thread::sleep(net.ep.pace);
        let titles: Vec<String> = chunk.iter().map(|w| w.name.clone()).collect();
        let map = prices::parse_lookup(&net.send("/lookup/id/title/v1", Some(ids_body(&titles)))?);
        for w in chunk {
            match map.get(&w.name) {
                Some(id) => found.push((w, id.clone(), "title")),
                None => miss(conn, &w.appid, now, summary)?,
            }
        }
    }
    let mut in_a_row = 0;
    for (w, id, source) in found {
        std::thread::sleep(net.ep.pace);
        match net.send(&format!("/games/info/v2?id={id}"), None) {
            Ok(text) => {
                in_a_row = 0;
                crate::repo::save_itad_match(conn, &w.appid, &id, prices::parse_title(&text).as_deref(), source, now).map_err(|_| NetError::Unreadable)?;
                summary.matched += 1;
            }
            Err(e) if fatal(e) => return Err(e),
            Err(_) => {
                summary.failed += 1;
                in_a_row += 1;
                if in_a_row >= MAX_CONSECUTIVE_ERRORS {
                    return Err(NetError::Unreachable);
                }
            }
        }
    }
    Ok(())
}

fn price_batches(net: &Net, conn: &mut Connection, country: &str, now: &str, summary: &mut ItadSummary) -> Result<(), NetError> {
    let known = crate::repo::load_itad_matches(conn).map_err(|_| NetError::Unreadable)?;
    let mut due: Vec<(&String, &String)> = known.iter().filter_map(|(a, m)| m.itad_id.as_ref().filter(|_| prices::is_stale(m.checked_at.as_deref(), now, MAX_AGE_SECONDS)).map(|id| (a, id))).collect();
    due.sort();
    let mut in_a_row = 0;
    for chunk in due.chunks(BATCH) {
        std::thread::sleep(net.ep.pace);
        let ids: Vec<String> = chunk.iter().map(|(_, id)| (*id).clone()).collect();
        let answer = net.send(&format!("/games/prices/v3?country={country}"), Some(ids_body(&ids)));
        let text = match answer {
            Ok(t) => t,
            Err(e) if fatal(e) => return Err(e),
            Err(_) => {
                summary.failed += chunk.len();
                in_a_row += 1;
                if in_a_row >= MAX_CONSECUTIVE_ERRORS {
                    return Err(NetError::Unreachable);
                }
                continue;
            }
        };
        let parsed: HashMap<String, prices::PriceSummary> = prices::parse_prices(&text).into_iter().collect();
        if parsed.is_empty() {
            summary.failed += chunk.len();
            continue;
        }
        in_a_row = 0;
        for (appid, id) in chunk {
            let one = parsed.get(*id).cloned().unwrap_or_default();
            crate::repo::save_prices(conn, appid, &one, now).map_err(|_| NetError::Unreadable)?;
            summary.priced += 1;
        }
    }
    Ok(())
}

pub fn refresh_prices(conn: &mut Connection, wishes: &[Wish], run: &PricesRun) -> Result<ItadSummary> {
    let mut summary = ItadSummary::default();
    let Some(country) = valid_country(run.country) else { return Ok(summary) };
    if paused() || wishes.is_empty() {
        return Ok(summary);
    }
    let Ok(net) = Net::new(run.endpoints, run.key, run.gate) else { return Ok(summary) };
    let outcome = match_wishes(&net, conn, wishes, run.now, &mut summary).and_then(|()| price_batches(&net, conn, &country, run.now, &mut summary));
    if let Err(e) = outcome {
        summary.stopped = true;
        summary.refused = e == NetError::Refused;
    }
    let keep: Vec<String> = wishes.iter().map(|w| w.appid.clone()).collect();
    crate::repo::prune_unwanted(conn, &keep)?;
    Ok(summary)
}

#[derive(Debug, PartialEq, Eq)]
pub enum HistoryOutcome {
    Fetched(usize),
    Fresh,
    NoMatch,
}

pub fn refresh_history(conn: &mut Connection, appid: &str, run: &PricesRun, since: &str) -> Result<HistoryOutcome, NetError> {
    let Some(country) = valid_country(run.country) else { return Err(NetError::Unreadable) };
    let known = crate::repo::load_itad_matches(conn).map_err(|_| NetError::Unreadable)?;
    let Some(itad_id) = known.get(appid).and_then(|m| m.itad_id.as_ref()) else { return Ok(HistoryOutcome::NoMatch) };
    let (_, checked) = crate::repo::load_history(conn, appid).map_err(|_| NetError::Unreadable)?;
    if !prices::is_stale(checked.as_deref(), run.now, MAX_AGE_SECONDS) {
        return Ok(HistoryOutcome::Fresh);
    }
    let net = Net::new(run.endpoints, run.key, run.gate)?;
    let text = net.send(&format!("/games/history/v2?id={itad_id}&country={country}&since={since}"), None)?;
    if !serde_json::from_str::<serde_json::Value>(&text).is_ok_and(|v| v.is_array()) {
        return Err(NetError::Unreadable);
    }
    let events = prices::parse_history(&text);
    if events.is_empty() {
        crate::repo::mark_history_checked(conn, appid, run.now).map_err(|_| NetError::Unreadable)?;
    } else {
        crate::repo::save_history(conn, appid, &events, run.now).map_err(|_| NetError::Unreadable)?;
    }
    Ok(HistoryOutcome::Fetched(events.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::{Answer, Stub};

    const NOW: &str = "2026-11-27T12:00:00Z";
    const UUID: &str = "018d937f-012f-73b8-ab2c-898516969e6a";
    const KEY: &str = "secretkey123";

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn ep(stub: &Stub) -> ItadEndpoints {
        ItadEndpoints { base: stub.base.clone(), pace: Duration::ZERO, max_retry_wait: Duration::from_secs(2) }
    }

    fn run<'a>(e: &'a ItadEndpoints, gate: &'a Gate, now: &'a str) -> PricesRun<'a> {
        PricesRun { endpoints: e, gate, key: KEY, country: "DE", now }
    }

    fn wish(appid: &str, name: &str) -> Wish {
        Wish { appid: appid.into(), name: name.into() }
    }

    fn itad(target: &str, body: &str) -> (u16, String) {
        let path = target.split('?').next().unwrap_or(target);
        match path {
            "/service/shops/map/v1" => (200, r#"[{"id":61,"title":"Steam"}]"#.into()),
            "/lookup/id/shop/61/v1" => (200, format!(r#"{{"app/220":"{UUID}","app/999":null}}"#)),
            "/lookup/id/title/v1" => (200, format!(r#"{{"Celeste":"{UUID}-c","Nope":null}}"#)),
            "/games/info/v2" if target.contains("-c") => (200, r#"{"title":"Celeste ITAD"}"#.into()),
            "/games/info/v2" => (200, r#"{"id":"x","title":"Half-Life 2 (ITAD)"}"#.into()),
            "/games/prices/v3" => {
                let mut items = Vec::new();
                if body.contains(&format!("\"{UUID}\"")) {
                    items.push(format!(r#"{{"id":"{UUID}","historyLow":{{"all":{{"amount":4.99,"amountInt":499,"currency":"EUR"}},"y1":null,"m3":null}},"deals":[{{"shop":{{"id":61,"name":"Steam"}},"price":{{"amountInt":999,"currency":"EUR"}},"regular":{{"amountInt":1999,"currency":"EUR"}},"cut":50,"url":"https://itad.link/a/?x=1&y=2"}}]}}"#));
                }
                if body.contains("-c\"") {
                    items.push(format!(r#"{{"id":"{UUID}-c","historyLow":{{"all":null}},"deals":[]}}"#));
                }
                (200, format!("[{}]", items.join(",")))
            }
            _ => (404, "{}".into()),
        }
    }

    fn server() -> Stub {
        crate::stub_http::serve_posted(|target, head| {
            let body = head.split("\r\n\r\n").nth(1).unwrap_or("");
            itad(target, body)
        })
    }

    #[test]
    fn matching_caches_the_itad_title_and_prices_keep_urls_and_a_game_without_deals_is_still_checked() {
        let stub = server();
        let mut c = conn();
        let e = ep(&stub);
        let wishes = [wish("220", "Half-Life 2"), wish("999", "Unknown"), wish("gog:5", "Celeste"), wish("gog:6", "Nope"), wish("local:1", "Hand made")];
        let s = refresh_prices(&mut c, &wishes, &run(&e, &Gate::default(), NOW)).unwrap();
        assert_eq!((s.matched, s.unmatched, s.priced, s.failed, s.stopped), (2, 2, 2, 0, false));
        assert_eq!(s.log_line(), "itad: 2 matched, 2 unmatched, 2 priced");
        let m = crate::repo::load_itad_matches(&c).unwrap();
        assert_eq!(m["220"].matched_title.as_deref(), Some("Half-Life 2 (ITAD)"));
        assert_eq!(m["gog:5"].source, "title");
        assert_eq!(m["gog:5"].checked_at.as_deref(), Some(NOW), "no price still advances checked_at");
        let (got, at) = crate::repo::load_prices(&c, "220").unwrap();
        assert_eq!(at.as_deref(), Some(NOW));
        assert_eq!(got.prices[0].url.as_deref(), Some("https://itad.link/a/?x=1&y=2"));
        assert_eq!(got.prices[0].matched_title.as_deref(), Some("Half-Life 2 (ITAD)"));
        assert_eq!((got.prices[0].amount_cents, got.history_low.map(|l| l.amount_cents)), (999, Some(499)));
        assert!(crate::repo::load_prices(&c, "gog:5").unwrap().0.prices.is_empty());
        assert_eq!(stub.count("/games/info/v2"), 2, "one info call per matched game");
        assert!(stub.requests().iter().any(|r| r == "/games/prices/v3?country=DE"));
    }

    #[test]
    fn a_fresh_game_is_not_asked_again_and_a_stale_one_is() {
        let stub = server();
        let mut c = conn();
        let e = ep(&stub);
        let wishes = [wish("220", "Half-Life 2")];
        refresh_prices(&mut c, &wishes, &run(&e, &Gate::default(), NOW)).unwrap();
        let before = stub.count("/games/prices/v3");
        refresh_prices(&mut c, &wishes, &run(&e, &Gate::default(), "2026-11-27T20:00:00Z")).unwrap();
        assert_eq!(stub.count("/games/prices/v3"), before);
        assert_eq!(stub.count("/lookup/"), 1, "a matched game is not looked up again");
        refresh_prices(&mut c, &wishes, &run(&e, &Gate::default(), "2026-11-28T12:00:01Z")).unwrap();
        assert_eq!(stub.count("/games/prices/v3"), before + 1);
    }

    #[test]
    fn a_game_itad_does_not_know_is_asked_again_only_after_seven_days() {
        let stub = server();
        let mut c = conn();
        let e = ep(&stub);
        let wishes = [wish("999", "Unknown"), wish("gog:6", "Nope")];
        let s = refresh_prices(&mut c, &wishes, &run(&e, &Gate::default(), NOW)).unwrap();
        assert_eq!((s.matched, s.unmatched, s.stopped), (0, 2, false));
        let m = crate::repo::load_itad_matches(&c).unwrap();
        assert_eq!((m["999"].itad_id.clone(), m["999"].checked_at.as_deref()), (None, Some(NOW)));
        let asked = stub.count("/lookup/");
        let s = refresh_prices(&mut c, &wishes, &run(&e, &Gate::default(), "2026-12-03T11:00:00Z")).unwrap();
        assert_eq!((stub.count("/lookup/"), s.unmatched), (asked, 0), "six days later nothing is asked");
        refresh_prices(&mut c, &wishes, &run(&e, &Gate::default(), "2026-12-04T12:00:01Z")).unwrap();
        assert_eq!(stub.count("/lookup/"), asked + 2, "after seven days both are asked again");
        assert_eq!(stub.count("/games/prices/v3"), 0, "a miss has nothing to price");
        assert_eq!(refresh_history(&mut c, "999", &run(&e, &Gate::default(), NOW), "2024-01-01T00:00:00Z"), Ok(HistoryOutcome::NoMatch));
    }

    #[test]
    fn a_refresh_ends_by_pruning_games_that_left_the_wishlist() {
        let stub = server();
        let mut c = conn();
        let e = ep(&stub);
        let gate = Gate::default();
        refresh_prices(&mut c, &[wish("220", "Half-Life 2"), wish("gog:5", "Celeste"), wish("999", "Unknown")], &run(&e, &gate, NOW)).unwrap();
        assert_eq!(crate::repo::load_itad_matches(&c).unwrap().len(), 3);
        refresh_prices(&mut c, &[wish("220", "Half-Life 2")], &run(&e, &gate, "2026-11-27T13:00:00Z")).unwrap();
        let m = crate::repo::load_itad_matches(&c).unwrap();
        assert_eq!(m.keys().collect::<Vec<_>>(), ["220"]);
        assert!(crate::repo::load_prices(&c, "gog:5").unwrap().1.is_none());
        assert_eq!(crate::repo::load_prices(&c, "220").unwrap().0.prices.len(), 1);
        let broken = crate::stub_http::serve(|_| (500, "{}".into()));
        refresh_prices(&mut c, &[wish("220", "Half-Life 2"), wish("gog:9", "X")], &run(&ep(&broken), &gate, "2026-12-30T00:00:00Z")).unwrap();
        assert!(crate::repo::load_itad_matches(&c).unwrap().contains_key("220"));
    }

    #[test]
    fn the_key_travels_only_in_the_header() {
        let stub = server();
        let mut c = conn();
        let e = ep(&stub);
        refresh_prices(&mut c, &[wish("220", "Half-Life 2")], &run(&e, &Gate::default(), NOW)).unwrap();
        assert!(!stub.heads().is_empty());
        for head in stub.heads() {
            let first = head.lines().next().unwrap_or_default();
            assert!(!first.contains(KEY), "{first}");
            assert!(head.to_lowercase().contains("itad-api-key: secretkey123"), "{head}");
        }
        assert!(stub.heads().iter().any(|h| h.starts_with("POST /games/prices/v3")));
    }

    #[test]
    fn an_empty_or_failed_answer_changes_nothing_but_a_refused_key_stops_the_run() {
        let mut c = conn();
        let good = server();
        let e = ep(&good);
        refresh_prices(&mut c, &[wish("220", "Half-Life 2")], &run(&e, &Gate::default(), NOW)).unwrap();
        let empty = crate::stub_http::serve_posted(|t, h| if t.starts_with("/games/prices/v3") { (200, "[]".into()) } else { itad(t, h.split("\r\n\r\n").nth(1).unwrap_or("")) });
        let e2 = ep(&empty);
        let s = refresh_prices(&mut c, &[wish("220", "Half-Life 2")], &run(&e2, &Gate::default(), "2026-12-05T12:00:00Z")).unwrap();
        assert_eq!((s.priced, s.failed), (0, 1));
        let (got, at) = crate::repo::load_prices(&c, "220").unwrap();
        assert_eq!((got.prices.len(), at.as_deref()), (1, Some(NOW)));
        let broken = crate::stub_http::serve(|_| (500, "{}".into()));
        let s = refresh_prices(&mut c, &[wish("220", "Half-Life 2")], &run(&ep(&broken), &Gate::default(), "2026-12-06T12:00:00Z")).unwrap();
        assert_eq!(crate::repo::load_prices(&c, "220").unwrap().1.as_deref(), Some(NOW));
        assert_eq!(s.priced, 0);
        let refused = crate::stub_http::serve(|_| (403, "{}".into()));
        let mut fresh = conn();
        let s = refresh_prices(&mut fresh, &[wish("gog:1", "A"), wish("gog:2", "B")], &run(&ep(&refused), &Gate::default(), NOW)).unwrap();
        assert!(s.stopped);
        assert_eq!(refused.count("/lookup/"), 1, "a refused key is not tried again");
    }

    #[test]
    fn a_429_waits_for_retry_after_once_and_then_gives_up() {
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = hits.clone();
        let stub = crate::stub_http::serve_posted_raw(move |_, _| {
            if seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                (Answer::status(429), vec![("Retry-After", "0".to_string())])
            } else {
                (Answer::json(r#"{"x":null}"#), Vec::new())
            }
        });
        let e = ep(&stub);
        let gate = Gate::default();
        assert!(verify_key(&e, KEY, &gate).is_ok());
        assert_eq!(stub.requests().len(), 2);
        let always = crate::stub_http::serve_posted_raw(|_, _| (Answer::status(429), vec![("Retry-After", "0".to_string())]));
        assert_eq!(verify_key(&ep(&always), KEY, &gate), Err(NetError::RateLimited));
        assert_eq!(always.requests().len(), 2);
        let long = crate::stub_http::serve_posted_raw(|_, _| (Answer::status(429), vec![("Retry-After", "3600".to_string())]));
        assert_eq!(verify_key(&ep(&long), KEY, &gate), Err(NetError::RateLimited));
        assert_eq!(long.requests().len(), 1, "a long wait is not slept through");
    }

    #[test]
    fn a_key_is_saved_only_after_the_service_accepts_it_and_a_failed_check_says_so() {
        let dir = std::env::temp_dir().join(format!("moth-itadcheck-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let wiping = crate::wiping::Wiping::default();
        let gate = Gate::default();
        let refused = crate::stub_http::serve(|_| (403, "{}".into()));
        let err = crate::itad_key::save_checked(&dir, KEY, &wiping, |k| check_key(&ep(&refused), k, &gate)).unwrap_err();
        assert_eq!(err, "IsThereAnyDeal didn't accept this key. Copy the whole key and paste it again.");
        assert_eq!(crate::itad_key::saved(&dir), Ok(false));
        let down = crate::stub_http::serve(|_| (503, "{}".into()));
        let err = crate::itad_key::save_checked(&dir, KEY, &wiping, |k| check_key(&ep(&down), k, &gate)).unwrap_err();
        assert!(err.contains("couldn't test the key"), "{err}");
        let de = crate::ipc::IpcError::from(moth_core::ipc_error::classify_named(moth_core::i18n::Lang::German, &err, &["IsThereAnyDeal"]));
        assert!(!de.message.contains("couldn't"), "{}", de.message);
        assert_eq!(crate::itad_key::saved(&dir), Ok(false));
        let good = crate::stub_http::serve(|_| (200, "[]".into()));
        assert_eq!(crate::itad_key::save_checked(&dir, KEY, &wiping, |k| check_key(&ep(&good), k, &gate)), Ok(()));
        assert_eq!(crate::itad_key::load(&dir).as_deref(), Some(KEY));
        assert_eq!(good.requests(), vec!["/games/prices/v3?country=US".to_string()]);
        for head in good.heads() {
            assert!(!head.lines().next().unwrap_or_default().contains(KEY));
            assert!(head.to_lowercase().contains("itad-api-key: secretkey123"));
        }
        crate::itad_key::clear(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cancel_stops_before_any_call_and_a_plain_http_address_is_never_used() {
        let stub = server();
        let gate = Gate::default();
        gate.cancel();
        let mut c = conn();
        let e = ep(&stub);
        let s = refresh_prices(&mut c, &[wish("220", "Half-Life 2")], &run(&e, &gate, NOW)).unwrap();
        assert!(s.stopped);
        assert!(stub.requests().is_empty());
        let plain = ItadEndpoints { base: "http://api.isthereanydeal.com".into(), pace: Duration::ZERO, max_retry_wait: Duration::ZERO };
        assert_eq!(verify_key(&plain, KEY, &Gate::default()), Err(NetError::NotHttps));
        assert!(ItadEndpoints::production().base.starts_with("https://"));
        let src = include_str!("itad.rs");
        assert!(crate::test_support::body_of(src, "fn send(").contains("if paused()"));
        assert_eq!(PAUSE, "itad");
    }

    #[test]
    fn history_is_fetched_once_for_the_picked_game_cached_and_kept_when_the_answer_is_empty() {
        let stub = crate::stub_http::serve_posted(|t, h| {
            if t.starts_with("/games/history/v2") {
                (200, r#"[{"timestamp":"2026-11-01T10:00:00+01:00","shop":{"id":61,"name":"Steam"},"deal":{"price":{"amountInt":999,"currency":"EUR"},"regular":{"amountInt":1999,"currency":"EUR"},"cut":50}},{"timestamp":"2026-11-10T10:00:00Z","shop":{"id":61,"name":"Steam"},"deal":null}]"#.into())
            } else {
                itad(t, h.split("\r\n\r\n").nth(1).unwrap_or(""))
            }
        });
        let mut c = conn();
        let e = ep(&stub);
        let gate = Gate::default();
        let since = "2024-11-27T00:00:00Z";
        assert_eq!(refresh_history(&mut c, "220", &run(&e, &gate, NOW), since), Ok(HistoryOutcome::NoMatch));
        refresh_prices(&mut c, &[wish("220", "Half-Life 2")], &run(&e, &gate, NOW)).unwrap();
        assert_eq!(refresh_history(&mut c, "220", &run(&e, &gate, NOW), since), Ok(HistoryOutcome::Fetched(2)));
        assert!(stub.requests().iter().any(|r| r == &format!("/games/history/v2?id={UUID}&country=DE&since={since}")));
        assert_eq!(refresh_history(&mut c, "220", &run(&e, &gate, "2026-11-27T18:00:00Z"), since), Ok(HistoryOutcome::Fresh));
        assert_eq!(stub.count("/games/history/v2"), 1);
        let (events, at) = crate::repo::load_history(&c, "220").unwrap();
        assert_eq!((events.len(), at.as_deref()), (2, Some(NOW)));
        assert_eq!(events[0].ts, "2026-11-01T09:00:00Z");

        let empty = crate::stub_http::serve_posted(|t, h| if t.starts_with("/games/history/v2") { (200, "[]".into()) } else { itad(t, h.split("\r\n\r\n").nth(1).unwrap_or("")) });
        assert_eq!(refresh_history(&mut c, "220", &run(&ep(&empty), &gate, "2026-11-29T12:00:00Z"), since), Ok(HistoryOutcome::Fetched(0)));
        let (events, at) = crate::repo::load_history(&c, "220").unwrap();
        assert_eq!((events.len(), at.as_deref()), (2, Some("2026-11-29T12:00:00Z")));
        let junk = crate::stub_http::serve_posted(|t, h| if t.starts_with("/games/history/v2") { (200, "{}".into()) } else { itad(t, h.split("\r\n\r\n").nth(1).unwrap_or("")) });
        assert_eq!(refresh_history(&mut c, "220", &run(&ep(&junk), &gate, "2026-12-05T12:00:00Z"), since), Err(NetError::Unreadable));
        assert_eq!(crate::repo::load_history(&c, "220").unwrap().1.as_deref(), Some("2026-11-29T12:00:00Z"));
    }
}
