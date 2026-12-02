//! Each connected store's wishlist, folded into Moth's wishlist on the sync after the library step.
//! The rules and the parsing are `moth_core::wishlist_import`; this is the HTTP and the database.
//! A failed or empty answer changes nothing, and no step here can fail the library sync.
//! See src-tauri/README.md "Store wishlists".

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use moth_core::stores::Store;
use moth_core::wishlist_import::{self as rules, Held};
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::fetch::{http_client, scrub};
use crate::steam_stats::STEAM_API;
use crate::sync_control::Gate;

const STEAM_STORE: &str = "https://store.steampowered.com";
const GOG_WISHLIST: &str = "https://embed.gog.com/user/wishlist.json";
const GOG_PRODUCTS: &str = "https://api.gog.com";
const EPIC_GRAPHQL: &str = "https://graphql.epicgames.com/graphql";
const EPIC_PAGE: usize = 100;
const EPIC_MAX_PAGES: usize = 20;
const NAME_LOOKUPS_PER_RUN: usize = 40;
const EPIC_QUERY: &str = "query getWishlist($start:Int,$count:Int,$sortBy:String,$locale:String){Wishlist{wishlistItems(start:$start,count:$count,sortBy:$sortBy){elements{id order created offerId updated namespace offer(locale:$locale){title keyImages{type url} items{id namespace}}}}}}";

pub struct Endpoints {
    pub steam_api: String,
    pub steam_store: String,
    pub gog_wishlist: String,
    pub gog_products: String,
    pub epic_graphql: String,
    /// Wait between the one-call-per-game name lookups.
    pub pace: Duration,
}

impl Endpoints {
    pub fn production() -> Self {
        Self {
            steam_api: STEAM_API.into(),
            steam_store: STEAM_STORE.into(),
            gog_wishlist: GOG_WISHLIST.into(),
            gog_products: GOG_PRODUCTS.into(),
            epic_graphql: EPIC_GRAPHQL.into(),
            pace: Duration::from_millis(300),
        }
    }

    /// The Steam hosts follow the sync's `SteamNet`, so a test that points it at a stub reaches no real address.
    pub fn following(net: &crate::steam_stats::SteamNet) -> Self {
        let mut ep = Self::production();
        if net.base != STEAM_API {
            ep.steam_api = net.base.clone();
            ep.steam_store = net.base.clone();
            ep.pace = net.delay;
        }
        ep
    }
}

/// A store's wishlist as fetched: Moth appids, in the store's order, and the titles already known.
#[derive(Debug, Default)]
pub struct Fetched {
    pub ids: Vec<String>,
    pub names: HashMap<String, String>,
    pub unmatched: usize,
    /// appid -> day the store says the game was added (Steam's `date_added`); empty when the store does not say.
    pub added: HashMap<String, String>,
}

fn status_reason(status: reqwest::StatusCode) -> String {
    format!("HTTP {}", status.as_u16())
}

fn json_body(resp: reqwest::blocking::Response) -> Result<Value, String> {
    crate::bounded::json::<Value>(resp, crate::bounded::LIBRARY).map_err(|e| match e {
        crate::bounded::Refused::TooLarge(_) => e.to_string(),
        _ => "the answer was not JSON".to_string(),
    })
}

pub fn steam(ep: &Endpoints, key: &str, steam_id: &str) -> Result<Fetched, String> {
    let resp = http_client()
        .get(format!("{}/IWishlistService/GetWishlist/v1/", ep.steam_api))
        .query(&[(moth_core::steam_qr::credential_param(key), key), ("steamid", steam_id)])
        .timeout(Duration::from_secs(30))
        .send()
        .map_err(|e| scrub(e).to_string())?;
    if !resp.status().is_success() {
        return Err(status_reason(resp.status()));
    }
    let body = json_body(resp)?;
    Ok(Fetched { ids: rules::parse_steam(&body), added: rules::parse_steam_added(&body), ..Fetched::default() })
}

/// `embed.gog.com` answers a bearer it does not take with a redirect to its login page, so redirects are not followed.
pub fn gog(ep: &Endpoints, auth: &Value) -> Result<Fetched, String> {
    let token = auth.get("access_token").and_then(Value::as_str).ok_or("no access token")?;
    let client = reqwest::blocking::Client::builder().user_agent(crate::fetch::USER_AGENT).redirect(reqwest::redirect::Policy::none()).build().map_err(|_| "no HTTP client".to_string())?;
    let resp = client.get(&ep.gog_wishlist).bearer_auth(token).timeout(Duration::from_secs(30)).send().map_err(|e| scrub(e).to_string())?;
    let status = resp.status();
    if status.is_redirection() {
        return Err("bearer not accepted (redirected to login)".to_string());
    }
    if !status.is_success() {
        return Err(status_reason(status));
    }
    let body = crate::bounded::json::<Value>(resp, crate::bounded::LIBRARY).map_err(|e| match e {
        crate::bounded::Refused::TooLarge(_) => e.to_string(),
        _ => "bearer not accepted (not JSON)".to_string(),
    })?;
    let ids = rules::parse_gog(&body).ok_or("the answer had no wishlist")?;
    Ok(Fetched { ids, ..Fetched::default() })
}

pub fn epic(ep: &Endpoints, auth: &Value) -> Result<Fetched, String> {
    let token = auth.get("access_token").and_then(Value::as_str).ok_or("no access token")?;
    let client = http_client();
    let mut out = Fetched::default();
    for page in 0..EPIC_MAX_PAGES {
        let body = json!({
            "operationName": "getWishlist",
            "variables": {"start": page * EPIC_PAGE, "count": EPIC_PAGE, "sortBy": "DATE_ADDED", "locale": "en-US"},
            "query": EPIC_QUERY,
        });
        let resp = client.post(&ep.epic_graphql).bearer_auth(token).json(&body).timeout(Duration::from_secs(30)).send().map_err(|e| scrub(e).to_string())?;
        if !resp.status().is_success() {
            return Err(status_reason(resp.status()));
        }
        let answer = json_body(resp)?;
        let (wishes, unmatched) = rules::parse_epic(&answer)?;
        out.unmatched += unmatched;
        for w in wishes {
            if !out.ids.contains(&w.appid) {
                out.names.extend(w.title.map(|t| (w.appid.clone(), t)));
                out.ids.push(w.appid);
            }
        }
        if rules::epic_elements_in(&answer) < EPIC_PAGE {
            return Ok(out);
        }
    }
    Err("more pages than Moth reads".to_string())
}

fn lookup(request: reqwest::blocking::RequestBuilder) -> Option<Value> {
    let resp = request.timeout(Duration::from_secs(15)).send().ok()?;
    resp.status().is_success().then(|| crate::bounded::json::<Value>(resp, crate::bounded::ANSWER).ok()).flatten()
}

/// Titles for ids the store did not name: Steam's `appdetails` and GOG's product API, one call each,
/// paced, at most `NAME_LOOKUPS_PER_RUN` per sync. What is not found keeps its placeholder and is tried again next time.
pub fn titles(ep: &Endpoints, store: Store, ids: &[String], gate: &Gate) -> HashMap<String, String> {
    let client = http_client();
    let mut out = HashMap::new();
    for (i, appid) in ids.iter().take(NAME_LOOKUPS_PER_RUN).enumerate() {
        if gate.check().is_err() {
            break;
        }
        if i > 0 {
            std::thread::sleep(ep.pace);
        }
        let found = match store {
            Store::Steam => lookup(client.get(format!("{}/api/appdetails", ep.steam_store)).query(&[("appids", appid.as_str()), ("filters", "basic"), ("cc", "us"), ("l", "en")]))
                .and_then(|b| rules::parse_steam_name(&b, appid)),
            Store::Gog => moth_core::art_sources::gog_product_id(moth_core::stores::external_id(appid))
                .and_then(|id| lookup(client.get(moth_core::art_sources::gog_product_url(&ep.gog_products, id))))
                .and_then(|b| rules::parse_gog_title(&b)),
            _ => None,
        };
        out.extend(found.map(|n| (appid.clone(), n)));
    }
    out
}

fn local_name(conn: &Connection, appid: &str) -> rusqlite::Result<Option<String>> {
    match conn.query_row("SELECT name FROM local_games WHERE appid = ?1", [appid], |r| r.get::<_, String>(0)) {
        Ok(n) => Ok(Some(n)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

fn has_sessions(conn: &Connection, appid: &str) -> rusqlite::Result<bool> {
    Ok(conn.query_row("SELECT count(*) FROM sessions WHERE appid = ?1", [appid], |r| r.get::<_, i64>(0))? > 0)
}

/// The wishlist rows this store's import owns that still carry a placeholder (or no) name.
fn unnamed(conn: &Connection, prefs: &crate::prefs::Prefs, store: Store, owned: &HashSet<String>) -> rusqlite::Result<Vec<String>> {
    let key = rules::origin_key(store);
    let mut ids: Vec<String> = prefs.wishlist_origin.iter().filter(|(a, o)| Some(o.as_str()) == key && prefs.wishlist.contains(a) && !owned.contains(*a)).map(|(a, _)| a.clone()).collect();
    ids.sort();
    let mut out = vec![];
    for appid in ids {
        if local_name(conn, &appid)?.is_none_or(|n| n == rules::placeholder_name(&appid)) {
            out.push(appid);
        }
    }
    Ok(out)
}

fn write_names(conn: &Connection, ids: &[String], names: &HashMap<String, String>) -> anyhow::Result<()> {
    for appid in ids {
        let placeholder = rules::placeholder_name(appid);
        match (local_name(conn, appid)?, names.get(appid)) {
            (None, found) => {
                crate::repo::insert_local_game(conn, appid, found.unwrap_or(&placeholder))?;
            }
            (Some(old), Some(found)) if old == placeholder => {
                crate::repo::rename_local_game(conn, appid, found)?;
            }
            _ => {}
        }
    }
    Ok(())
}

pub struct Counts {
    pub listed: usize,
    pub added: usize,
}

/// Folds the plan into `prefs` and returns the ids whose local row may now go.
fn apply_plan(prefs: &mut crate::prefs::Prefs, plan: &rules::Plan, origin: &str, added: &HashMap<String, String>, today: &str) {
    for appid in &plan.newly_dismissed {
        prefs.wishlist_origin.remove(appid);
    }
    prefs.dismissed_wishlist_import.retain(|a| !plan.forgotten.contains(a));
    for appid in &plan.newly_dismissed {
        if !prefs.dismissed_wishlist_import.contains(appid) {
            prefs.dismissed_wishlist_import.push(appid.clone());
        }
    }
    for appid in &plan.remove {
        prefs.wishlist.retain(|a| a != appid);
        prefs.wishlist_origin.remove(appid);
    }
    for appid in &plan.add {
        if !prefs.wishlist.contains(appid) {
            prefs.wishlist.push(appid.clone());
        }
        prefs.wishlist_origin.insert(appid.clone(), origin.to_string());
    }
    rules::stamp_added(prefs, added, today);
}

fn plan_for(prefs: &crate::prefs::Prefs, store: Store, remote: Option<&[String]>, owned: &HashSet<String>) -> rules::Plan {
    rules::plan(store, remote, &Held { wishlist: &prefs.wishlist, origin: &prefs.wishlist_origin, dismissed: &prefs.dismissed_wishlist_import, owned })
}

/// Applies one store's answer (or its failure) to the stored wishlist and writes the sync.log line.
/// `owned` is every appid the person already has; `lookup_names` finds titles for ids the answer left unnamed.
/// The slow title lookups run first with nothing held; the write then reads the preferences fresh inside
/// its own transaction, applies only the wishlist delta and saves only when that changed something.
pub fn settle(conn: &mut Connection, store: Store, fetched: Result<Fetched, String>, owned: &HashSet<String>, lookup_names: &dyn Fn(&[String]) -> HashMap<String, String>, logs_dir: &Path, today: &str) -> anyhow::Result<Counts> {
    let (remote, mut names, unmatched, added, failure) = match fetched {
        Ok(f) => (Some(f.ids), f.names, f.unmatched, f.added, None),
        Err(why) => (None, HashMap::new(), 0, HashMap::new(), Some(moth_core::sync::short_reason(&why))),
    };
    let origin = rules::origin_key(store).unwrap_or_default().to_string();

    let uuid = crate::repo::current_user(conn)?;
    let mut preview = crate::repo::load_prefs(conn, &uuid)?;
    let first = plan_for(&preview, store, remote.as_deref(), owned);
    apply_plan(&mut preview, &first, &origin, &added, today);
    let ask: Vec<String> = unnamed(conn, &preview, store, owned)?.into_iter().filter(|a| !names.contains_key(a)).collect();
    if !ask.is_empty() {
        names.extend(lookup_names(&ask));
    }

    let plan = crate::db::write(conn, |conn| write_delta(conn, store, &uuid, remote.as_deref(), owned, &Found { origin: &origin, names: &names, added: &added, today }))?;

    let line = match (&failure, remote.as_deref()) {
        (Some(why), _) => rules::skipped_line(store, why),
        (None, Some([])) => rules::skipped_line(store, "empty answer"),
        (None, Some(ids)) => rules::log_line(store, ids.len(), &plan, unmatched),
        (None, None) => rules::skipped_line(store, "no answer"),
    };
    crate::store_playtime::append_line(logs_dir, &line);
    Ok(Counts { listed: remote.as_ref().map_or(0, Vec::len), added: plan.add.len() })
}

/// What one store answer carries into the write: its origin key, the titles and added days it gave, and today.
struct Found<'a> {
    origin: &'a str,
    names: &'a HashMap<String, String>,
    added: &'a HashMap<String, String>,
    today: &'a str,
}

fn write_delta(conn: &Connection, store: Store, uuid: &str, remote: Option<&[String]>, owned: &HashSet<String>, found: &Found) -> anyhow::Result<rules::Plan> {
    let mut prefs = crate::repo::load_prefs(conn, uuid)?;
    let before = prefs.clone();
    let plan = plan_for(&prefs, store, remote, owned);
    apply_plan(&mut prefs, &plan, found.origin, found.added, found.today);
    for appid in &plan.remove {
        if !has_sessions(conn, appid)? {
            crate::repo::drop_local_game(conn, appid)?;
        }
    }
    let want = unnamed(conn, &prefs, store, owned)?;
    write_names(conn, &want, found.names)?;
    if prefs_differ(&before, &prefs) {
        crate::repo::save_prefs(conn, uuid, &prefs)?;
    }
    Ok(plan)
}

fn prefs_differ(a: &crate::prefs::Prefs, b: &crate::prefs::Prefs) -> bool {
    a.wishlist != b.wishlist || a.wishlist_origin != b.wishlist_origin || a.wishlist_added != b.wishlist_added || a.dismissed_wishlist_import != b.dismissed_wishlist_import
}

fn owned_appids(conn: &Connection, steam_id: Option<&str>) -> anyhow::Result<HashSet<String>> {
    let mut out = HashSet::new();
    for bucket in crate::repo::shown_buckets(conn, steam_id)? {
        out.extend(crate::repo::load_owned_games(conn, &bucket)?.into_keys());
    }
    Ok(out)
}

/// What the sync has for the stores it just read: Steam's key and id (`None` while Steam is paused or keyless), the
/// linked SteamID whose bucket holds the owned games whether or not Steam is read, and GOG's and Epic's refreshed sign-ins.
pub struct Connected<'a> {
    pub steam: Option<(&'a str, &'a str)>,
    pub steam_id: Option<&'a str>,
    pub auths: &'a HashMap<Store, Value>,
}

/// The wishlist step of a sync: every connected store in `stores`, one after the other. A store that
/// cannot be read is logged and skipped, and so is any database error: the library sync never fails over this.
pub fn import_all(conn: &mut Connection, ep: &Endpoints, stores: &[Store], connected: &Connected, gate: &Gate, logs_dir: &Path, today: &str) {
    let owned = match owned_appids(conn, connected.steam_id) {
        Ok(o) => o,
        Err(e) => return log::warn!("wishlist import: {e:#}"),
    };
    for &store in stores {
        if gate.check().is_err() {
            return;
        }
        let fetched = match store {
            Store::Steam => match connected.steam {
                Some((key, id)) => steam(ep, key, id),
                None => continue,
            },
            Store::Gog => match connected.auths.get(&store) {
                Some(auth) => gog(ep, auth),
                None => continue,
            },
            Store::Epic => match connected.auths.get(&store) {
                Some(auth) => epic(ep, auth),
                None => continue,
            },
            _ => continue,
        };
        if let Err(e) = settle(conn, store, fetched, &owned, &|ids| titles(ep, store, ids, gate), logs_dir, today) {
            log::warn!("wishlist import: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests;
