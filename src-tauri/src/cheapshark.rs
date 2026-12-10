//! Key-free prices from CheapShark for the Deals panel and the Wishlist, next to IsThereAnyDeal. Runs only for wishlist games
//! and released DLC, in every price refresh (sync, Deals Refresh), with or without an ITAD key, and stops for as long as CheapShark's `Retry-After` says. Rationale in
//! README.md, "Key-free prices (CheapShark)".

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use moth_core::cheapshark as parse;
use moth_core::prices::{self, PriceSummary};
use reqwest::Url;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::itad::{NetError, Wish};
use crate::sync_control::Gate;

pub const PAUSE: &str = "cheapshark";
const BASE: &str = "https://www.cheapshark.com/api/1.0";
const RATES: &str = "https://open.er-api.com/v6/latest/USD";
const TIMEOUT: Duration = Duration::from_secs(30);
const BATCH: usize = 25;
const PACE: Duration = Duration::from_millis(600);
const FRESH_SECONDS: i64 = 6 * 3600;
const MISS_RETRY_SECONDS: i64 = 7 * 86_400;
const RATES_SECONDS: i64 = 24 * 3600;
const RATES_MAX_SECONDS: i64 = 7 * 86_400;
const NEW_LOOKUPS: usize = 40;
const MAX_BLOCK_SECONDS: i64 = 6 * 3600;
const DEFAULT_BLOCK_SECONDS: i64 = 900;
pub(crate) const STATE_FILE: &str = "cheapshark_state.json";
/// Marks a stored row as CheapShark's: ITAD rows never carry it, so a refresh of either source leaves the other's rows alone.
pub use moth_core::cheapshark::LINK_PREFIX;

pub struct Endpoints {
    pub base: String,
    pub rates: String,
    pub pace: Duration,
}

impl Endpoints {
    pub fn production() -> Self {
        Self { base: BASE.to_string(), rates: RATES.to_string(), pace: PACE }
    }
}

/// What is kept between runs, in one file: CheapShark's id for a game, games it does not know (with the day), the daily dollar
/// rates and when a `429` lets calls start again.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct State {
    #[serde(default)]
    ids: HashMap<String, String>,
    #[serde(default)]
    misses: HashMap<String, String>,
    #[serde(default)]
    rates: HashMap<String, f64>,
    #[serde(default)]
    rates_at: Option<String>,
    #[serde(default)]
    blocked_until: Option<i64>,
    #[serde(default)]
    unpriced: HashMap<String, String>,
}

impl State {
    pub(crate) fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join(STATE_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(&self, dir: &Path) {
        let Ok(text) = serde_json::to_string(self) else { return };
        let tmp = dir.join(format!("{STATE_FILE}.tmp"));
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join(STATE_FILE));
        }
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Summary {
    pub priced: usize,
    pub unmatched: usize,
    pub stopped: Option<NetError>,
}

fn allowed(url: &str) -> bool {
    url.starts_with("https://") || (cfg!(test) && url.starts_with("http://127.0.0.1:"))
}

struct Net<'a> {
    http: reqwest::blocking::Client,
    gate: &'a Gate,
    state: &'a mut State,
}

impl Net<'_> {
    fn get(&mut self, url: &str) -> Result<String, NetError> {
        if !allowed(url) {
            return Err(NetError::NotHttps);
        }
        if crate::updates::remote_off(PAUSE) {
            return Err(NetError::Paused);
        }
        if self.state.blocked_until.is_some_and(|t| chrono::Utc::now().timestamp() < t) {
            return Err(NetError::RateLimited);
        }
        self.gate.check().map_err(|_| NetError::Stopped)?;
        let response = self.http.get(url).header("Accept", "application/json").send().map_err(|_| NetError::Unreachable)?;
        if response.status().as_u16() == 429 {
            let wait = crate::itad::retry_after(&response).map_or(DEFAULT_BLOCK_SECONDS, |d| d.as_secs() as i64).clamp(1, MAX_BLOCK_SECONDS);
            self.state.blocked_until = Some(chrono::Utc::now().timestamp() + wait);
            return Err(NetError::RateLimited);
        }
        crate::itad::read(response)
    }
}

fn client() -> Result<reqwest::blocking::Client, NetError> {
    reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(!cfg!(test))
        .timeout(TIMEOUT)
        .user_agent(format!("Moth/{} (mothtracker@gmail.com)", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| NetError::Unreachable)
}

fn url_with(base: &str, path: &str, params: &[(&str, &str)]) -> Result<String, NetError> {
    Url::parse_with_params(&format!("{base}{path}"), params).map(String::from).map_err(|_| NetError::Unreadable)
}

fn fresh_rates(net: &mut Net, ep: &Endpoints, currency: &str, now: &str) {
    if currency == parse::CURRENCY {
        return;
    }
    let held = net.state.rates.contains_key(currency) && !prices::is_stale(net.state.rates_at.as_deref(), now, RATES_SECONDS);
    if held {
        return;
    }
    if let Ok(body) = net.http.get(&ep.rates).send().map_err(|_| NetError::Unreachable).and_then(crate::itad::read) {
        let rates = parse::parse_rates(&body);
        if !rates.is_empty() {
            net.state.rates = rates;
            net.state.rates_at = Some(now.to_string());
        }
    }
    if prices::is_stale(net.state.rates_at.as_deref(), now, RATES_MAX_SECONDS) {
        net.state.rates.clear();
    }
}

fn ends_the_pass(e: &NetError) -> bool {
    matches!(e, NetError::RateLimited | NetError::Paused | NetError::Stopped | NetError::Unreachable)
}

fn game_id(net: &mut Net, ep: &Endpoints, w: &Wish) -> Result<Option<String>, NetError> {
    let steam = w.appid.bytes().all(|b| b.is_ascii_digit());
    let url = if steam { url_with(&ep.base, "/games", &[("steamAppID", &w.appid)])? } else { url_with(&ep.base, "/games", &[("title", &w.name), ("exact", "1")])? };
    std::thread::sleep(ep.pace);
    Ok(parse::parse_game_id(&net.get(&url)?))
}

/// One pass over the wishlist: new games are looked up, the ones whose stored prices are older than six hours are asked again.
pub fn refresh(conn: &mut Connection, data_dir: &Path, wishes: &[Wish], country: &str, gate: &Gate, ep: &Endpoints, now: &str) -> Result<Summary> {
    let mut state = State::load(data_dir);
    let mut summary = Summary::default();
    let outcome = run(conn, wishes, country, gate, ep, now, &mut state, &mut summary);
    if !gate.wiping() {
        state.save(data_dir);
        if !wishes.is_empty() {
            let keep: Vec<String> = wishes.iter().map(|w| w.appid.clone()).collect();
            crate::repo::prune_unwanted(conn, &keep)?;
        }
    }
    if let Err(e) = outcome {
        summary.stopped = Some(e);
    }
    Ok(summary)
}

#[allow(clippy::too_many_arguments)]
fn run(conn: &mut Connection, wishes: &[Wish], country: &str, gate: &Gate, ep: &Endpoints, now: &str, state: &mut State, summary: &mut Summary) -> Result<(), NetError> {
    let wanted: Vec<&Wish> = wishes
        .iter()
        .filter(|w| !w.appid.starts_with("local:"))
        .filter(|w| !state.misses.get(&w.appid).is_some_and(|at| !prices::is_stale(Some(at), now, MISS_RETRY_SECONDS)))
        .filter(|w| !state.unpriced.get(&w.appid).is_some_and(|at| !prices::is_stale(Some(at), now, FRESH_SECONDS)))
        .filter(|w| crate::repo::load_prices(conn, &w.appid).map(|(_, at)| prices::is_stale(at.as_deref(), now, FRESH_SECONDS)).unwrap_or(true))
        .collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let currency = moth_core::prices_view::currency_of(country);
    let mut net = Net { http: client()?, gate, state };
    let stores = parse::parse_stores(&net.get(&url_with(&ep.base, "/stores", &[])?)?);
    fresh_rates(&mut net, ep, currency, now);
    let mut by_id: Vec<(&Wish, String)> = Vec::new();
    let mut lookups = 0;
    for w in wanted {
        let known = net.state.ids.get(&w.appid).cloned();
        match known {
            Some(id) => by_id.push((w, id)),
            None if lookups < NEW_LOOKUPS => {
                lookups += 1;
                match game_id(&mut net, ep, w) {
                    Ok(Some(id)) => {
                        net.state.ids.insert(w.appid.clone(), id.clone());
                        by_id.push((w, id));
                    }
                    Ok(None) => {
                        net.state.misses.insert(w.appid.clone(), now.to_string());
                        summary.unmatched += 1;
                    }
                    Err(e) if ends_the_pass(&e) => return Err(e),
                    Err(e) => log::warn!("cheapshark lookup skipped: {e:?}"),
                }
            }
            None => {}
        }
    }
    for chunk in by_id.chunks(BATCH) {
        std::thread::sleep(ep.pace);
        let ids: Vec<&str> = chunk.iter().map(|(_, id)| id.as_str()).collect();
        let body = match net.get(&url_with(&ep.base, "/games", &[("ids", &ids.join(","))])?) {
            Ok(body) => body,
            Err(e) if ends_the_pass(&e) => return Err(e),
            Err(e) => {
                log::warn!("cheapshark prices skipped: {e:?}");
                continue;
            }
        };
        let readable = serde_json::from_str::<serde_json::Value>(&body).is_ok();
        let mut answers: HashMap<String, PriceSummary> = parse::parse_games(&body, &stores).into_iter().collect();
        for (w, id) in chunk {
            let Some(mut got) = answers.remove(id) else {
                summary.unmatched += 1;
                if readable {
                    net.state.unpriced.insert(w.appid.clone(), now.to_string());
                }
                continue;
            };
            parse::convert_summary(&mut got, currency, &net.state.rates);
            crate::repo::save_cheapshark_prices(conn, &w.appid, &got, now).map_err(|_| NetError::Unreadable)?;
            summary.priced += 1;
            if crate::repo::load_prices(conn, &w.appid).is_ok_and(|(_, at)| prices::is_stale(at.as_deref(), now, FRESH_SECONDS)) {
                net.state.unpriced.insert(w.appid.clone(), now.to_string());
            } else {
                net.state.unpriced.remove(&w.appid);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::{serve, serve_posted_raw, Answer, Stub};

    const NOW: &str = "2026-12-07T12:00:00Z";
    const STORES: &str = r#"[{"storeID":"1","storeName":"Steam","isActive":1},{"storeID":"7","storeName":"GOG","isActive":1}]"#;
    const GAMES: &str = r#"{"612":{"info":{"title":"Portal 2"},"cheapestPriceEver":{"price":"1.99"},"deals":[{"storeID":"1","dealID":"abc","price":"4.99","retailPrice":"9.99","savings":"50.0"}]}}"#;

    fn conn() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-cheapshark-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn ep(stub: &Stub) -> Endpoints {
        Endpoints { base: stub.base.clone(), rates: format!("{}/rates", stub.base), pace: Duration::ZERO }
    }

    fn wish(appid: &str, name: &str) -> Wish {
        Wish { appid: appid.into(), name: name.into() }
    }

    fn answer(target: &str) -> (u16, String) {
        let path = target.split('?').next().unwrap_or(target);
        match path {
            "/stores" => (200, STORES.into()),
            "/rates" => (200, r#"{"result":"success","rates":{"EUR":0.9}}"#.into()),
            "/games" if target.contains("steamAppID=620") => (200, r#"[{"gameID":"612"}]"#.into()),
            "/games" if target.contains("ids=612") => (200, GAMES.into()),
            "/games" => (200, "[]".into()),
            _ => (404, "{}".into()),
        }
    }

    #[test]
    fn a_wishlist_game_is_found_priced_in_the_country_currency_and_linked_through_cheapshark() {
        let stub = serve(answer);
        let (mut c, d) = (conn(), dir("run"));
        let s = refresh(&mut c, &d, &[wish("620", "Portal 2"), wish("999", "Unknown")], "DE", &Gate::default(), &ep(&stub), NOW).unwrap();
        assert_eq!((s.priced, s.unmatched, s.stopped), (1, 1, None));
        let (got, at) = crate::repo::load_prices(&c, "620").unwrap();
        assert_eq!(at.as_deref(), Some(NOW));
        let p = &got.prices[0];
        assert_eq!((p.shop.as_str(), p.amount_cents, p.currency.as_str(), p.regular_cents, p.cut), ("Steam", 449, "EUR", Some(899), Some(50)));
        assert_eq!(p.url.as_deref(), Some("https://www.cheapshark.com/redirect?dealID=abc"));
        assert_eq!(got.history_low.map(|l| (l.amount_cents, l.currency)), Some((179, "EUR".into())));
        assert!(stub.heads().iter().all(|h| h.contains("mothtracker@gmail.com")), "every call names the project mail");
        let again = refresh(&mut c, &d, &[wish("620", "Portal 2"), wish("999", "Unknown")], "DE", &Gate::default(), &ep(&stub), "2026-12-07T13:00:00Z").unwrap();
        assert_eq!((again.priced, again.unmatched), (0, 0), "fresh prices and a remembered miss ask nothing");
        assert_eq!(stub.count("steamAppID=620"), 1);
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn an_itad_row_for_the_same_shop_is_never_overwritten() {
        let stub = serve(answer);
        let (mut c, d) = (conn(), dir("itad"));
        let itad = PriceSummary { prices: vec![prices::StorePrice { shop: "Steam".into(), amount_cents: 399, currency: "EUR".into(), regular_cents: None, cut: None, url: Some("https://itad.link/x".into()), matched_title: None }], history_low: None };
        c.execute("INSERT INTO itad_matches (appid, itad_id, source, matched_at) VALUES ('620', 'u', 'shop-id', ?1)", [NOW]).unwrap();
        crate::repo::save_prices(&c, "620", &itad, "2026-12-01T00:00:00Z").unwrap();
        refresh(&mut c, &d, &[wish("620", "Portal 2")], "DE", &Gate::default(), &ep(&stub), NOW).unwrap();
        let (got, _) = crate::repo::load_prices(&c, "620").unwrap();
        assert_eq!((got.prices.len(), got.prices[0].amount_cents, got.prices[0].url.as_deref()), (1, 399, Some("https://itad.link/x")));
        assert!(got.history_low.is_none(), "ITAD knows the game, so CheapShark's cheapest-ever is not stored");
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_429_with_retry_after_stops_every_later_call_until_it_passes() {
        let stub = serve_posted_raw(|_, _| (Answer::status(429), vec![("Retry-After", "120".to_string())]));
        let (mut c, d) = (conn(), dir("429"));
        let s = refresh(&mut c, &d, &[wish("620", "Portal 2")], "US", &Gate::default(), &ep(&stub), NOW).unwrap();
        assert_eq!(s.stopped, Some(NetError::RateLimited));
        assert!(State::load(&d).blocked_until.is_some_and(|t| t > chrono::Utc::now().timestamp() + 100));
        let calls = stub.requests().len();
        let again = refresh(&mut c, &d, &[wish("620", "Portal 2")], "US", &Gate::default(), &ep(&stub), NOW).unwrap();
        assert_eq!(again.stopped, Some(NetError::RateLimited));
        assert_eq!(stub.requests().len(), calls, "nothing was sent while blocked");
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_game_with_no_deals_is_not_asked_again_for_six_hours() {
        let stub = serve(|t| if t.contains("ids=612") { (200, r#"{"612":{"info":{"title":"Portal 2"},"deals":[]}}"#.into()) } else { answer(t) });
        let (mut c, d) = (conn(), dir("quiet"));
        let wishes = [wish("620", "Portal 2")];
        refresh(&mut c, &d, &wishes, "US", &Gate::default(), &ep(&stub), NOW).unwrap();
        let calls = stub.requests().len();
        refresh(&mut c, &d, &wishes, "US", &Gate::default(), &ep(&stub), "2026-12-07T12:30:00Z").unwrap();
        assert_eq!(stub.requests().len(), calls);
        refresh(&mut c, &d, &wishes, "US", &Gate::default(), &ep(&stub), "2026-12-07T19:00:00Z").unwrap();
        assert!(stub.requests().len() > calls);
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn nothing_is_sent_without_wishlist_games() {
        let stub = serve(answer);
        let (mut c, d) = (conn(), dir("none"));
        let s = refresh(&mut c, &d, &[wish("local:1", "Hand made")], "DE", &Gate::default(), &ep(&stub), NOW).unwrap();
        assert_eq!(s, Summary::default());
        assert!(stub.requests().is_empty());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn broken_json_prices_nothing_and_a_dollar_country_needs_no_rates() {
        let stub = serve(|t| if t.starts_with("/stores") { (200, STORES.into()) } else if t.contains("steamAppID") { (200, r#"[{"gameID":"612"}]"#.into()) } else { (200, "not json".into()) });
        let (mut c, d) = (conn(), dir("bad"));
        let s = refresh(&mut c, &d, &[wish("620", "Portal 2")], "US", &Gate::default(), &ep(&stub), NOW).unwrap();
        assert_eq!((s.priced, s.unmatched), (0, 1));
        assert_eq!(stub.count("/rates"), 0);
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn one_failed_lookup_or_batch_does_not_end_the_pass() {
        let stub = serve(|t| if t.contains("steamAppID=1") { (500, "{}".into()) } else { answer(t) });
        let (mut c, d) = (conn(), dir("skip"));
        let s = refresh(&mut c, &d, &[wish("1", "Broken"), wish("620", "Portal 2")], "US", &Gate::default(), &ep(&stub), NOW).unwrap();
        assert_eq!((s.priced, s.unmatched, s.stopped), (1, 0, None));
        assert!(!State::load(&d).misses.contains_key("1"), "a failed lookup is not a miss");
        let down = serve(|t| if t.contains("ids=") { (500, "{}".into()) } else { answer(t) });
        let s = refresh(&mut c, &d, &[wish("620", "Portal 2")], "US", &Gate::default(), &ep(&down), "2026-12-08T12:00:00Z").unwrap();
        assert_eq!((s.priced, s.stopped), (0, None));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn one_run_looks_up_no_more_than_forty_new_games() {
        let stub = serve(answer);
        let (mut c, d) = (conn(), dir("cap"));
        let wishes: Vec<Wish> = (0..45).map(|i| wish(&format!("{}", 1000 + i), "Game")).collect();
        let s = refresh(&mut c, &d, &wishes, "US", &Gate::default(), &ep(&stub), NOW).unwrap();
        assert_eq!((s.unmatched, stub.count("steamAppID=")), (40, 40));
        let s = refresh(&mut c, &d, &wishes, "US", &Gate::default(), &ep(&stub), NOW).unwrap();
        assert_eq!((s.unmatched, stub.count("steamAppID=")), (5, 45));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_wipe_leaves_no_state_file_behind() {
        let stub = serve(answer);
        let (mut c, d) = (conn(), dir("wipe"));
        let wiping = crate::wiping::Wiping::default();
        wiping.begin();
        let gate = crate::sync_control::SyncControl::default().gate(&wiping);
        let s = refresh(&mut c, &d, &[wish("620", "Portal 2")], "DE", &gate, &ep(&stub), NOW).unwrap();
        assert_eq!(s.stopped, Some(NetError::Stopped));
        assert!(!d.join(STATE_FILE).exists());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_run_drops_the_prices_of_games_no_longer_wanted() {
        let stub = serve(answer);
        let (mut c, d) = (conn(), dir("prune"));
        refresh(&mut c, &d, &[wish("620", "Portal 2")], "DE", &Gate::default(), &ep(&stub), NOW).unwrap();
        refresh(&mut c, &d, &[wish("999", "Unknown")], "DE", &Gate::default(), &ep(&stub), NOW).unwrap();
        assert!(crate::repo::load_prices(&c, "620").unwrap().0.prices.is_empty());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn exchange_rates_older_than_a_week_are_not_used() {
        let stub = serve(|t| if t.starts_with("/rates") { (500, "{}".into()) } else { answer(t) });
        for (days_old, expected) in [("2026-12-05T12:00:00Z", "EUR"), ("2026-11-20T12:00:00Z", "USD")] {
            let (mut c, d) = (conn(), dir(expected));
            State { rates: HashMap::from([("EUR".to_string(), 0.9)]), rates_at: Some(days_old.to_string()), ..State::default() }.save(&d);
            refresh(&mut c, &d, &[wish("620", "Portal 2")], "DE", &Gate::default(), &ep(&stub), NOW).unwrap();
            assert_eq!(crate::repo::load_prices(&c, "620").unwrap().0.prices[0].currency, expected);
            std::fs::remove_dir_all(d).ok();
        }
    }
}
