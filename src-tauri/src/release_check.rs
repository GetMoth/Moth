//! Release dates for wishlist games and DLC from GOG, Epic and hand-added (`local:`) ids, which Steam's
//! appdetails pass (`fetch::fetch_appdetails_cache`) never asks about. Once a day per item while its
//! release is ahead or has no date: GOG's public product API for a `gog:` id, then, when that gives
//! no calendar day, the Steam game with exactly the same name (store search, then appdetails). Epic's
//! own store API is not used. Results go into `release_dates.json` beside Steam's, in Steam's date text,
//! so every reader of that file understands them. The reading of the answers and what is kept are
//! `moth_core::release_check`.
//!
//! https only, a timeout and a size cap on every call, redirects never followed, requests paced, a
//! failed item waits as in `appdetails_failures.json`, a 429 ends the run and leaves that store alone,
//! and nothing at all while Moth's manifest pauses `release_dates` (`updates::remote_off`).
//! See src-tauri/README.md "Release dates".

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use moth_core::release_check::{self as rules, GogProduct, Step, SteamFound};
use moth_core::stores::Store;
use serde_json::Value;

use crate::sync_control::Gate;

/// The name Moth's update manifest uses to pause these lookups.
pub const PAUSE: &str = "release_dates";
const TIMEOUT: Duration = Duration::from_secs(15);
/// An answer larger than this is refused (appdetails of a big game is a few hundred kB).
const MAX_BYTES: u64 = 2 << 20;
/// `appdetails_failures.json` key for a GOG 429; Steam's is the shared `paused_until`.
const GOG_PAUSED: &str = "gog_paused_until";

/// Where the calls go and how fast. Tests point both at a local stub server.
pub struct Endpoints {
    pub gog: String,
    pub steam: String,
    pub pace: Duration,
}

impl Endpoints {
    pub fn production() -> Self {
        Self { gog: moth_core::art_sources::GOG_API.to_string(), steam: crate::fetch::STEAM_STORE.to_string(), pace: crate::fetch::APPDETAILS_PACE }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub checked: usize,
    pub failed: usize,
}

#[derive(Debug)]
enum NetError {
    /// A 429: the store is left alone for this many seconds.
    RateLimited(u64),
    Other,
}

pub fn paused() -> bool {
    crate::updates::remote_off(PAUSE)
}

fn allowed(url: &str) -> bool {
    url.starts_with("https://") || (cfg!(test) && url.starts_with("http://127.0.0.1:"))
}

fn client() -> Option<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder().redirect(reqwest::redirect::Policy::none()).https_only(!cfg!(test)).timeout(TIMEOUT).user_agent(crate::fetch::USER_AGENT).build().ok()
}

fn get_json(http: &reqwest::blocking::Client, url: &str, query: &[(&str, &str)]) -> Result<Value, NetError> {
    if !allowed(url) {
        return Err(NetError::Other);
    }
    let response = http.get(url).query(query).send().map_err(|_| NetError::Other)?;
    if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(NetError::RateLimited(crate::fetch::retry_after_secs(response.headers())));
    }
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > MAX_BYTES) {
        return Err(NetError::Other);
    }
    let mut body = Vec::new();
    response.take(MAX_BYTES + 1).read_to_end(&mut body).map_err(|_| NetError::Other)?;
    if body.len() as u64 > MAX_BYTES {
        return Err(NetError::Other);
    }
    serde_json::from_slice(&body).map_err(|_| NetError::Other)
}

/// Which store a 429 came from, so only that one is left alone.
enum Limited {
    Gog(u64),
    Steam(u64),
}

fn gog_step(http: &reqwest::blocking::Client, ep: &Endpoints, appid: &str) -> Result<Step<GogProduct>, Limited> {
    if Store::of(appid) != Store::Gog {
        return Ok(Step::Skipped);
    }
    let Some(id) = moth_core::art_sources::gog_product_id(moth_core::stores::external_id(appid)) else { return Ok(Step::Skipped) };
    match get_json(http, &moth_core::art_sources::gog_product_url(&ep.gog, id), &[]) {
        Ok(body) => Ok(rules::gog_product(&body).map_or(Step::Failed, Step::Answered)),
        Err(NetError::RateLimited(secs)) => Err(Limited::Gog(secs)),
        Err(NetError::Other) => Ok(Step::Failed),
    }
}

fn steam_get(http: &reqwest::blocking::Client, url: &str, query: &[(&str, &str)]) -> Result<Option<Value>, Limited> {
    match get_json(http, url, query) {
        Ok(v) => Ok(Some(v)),
        Err(NetError::RateLimited(secs)) => Err(Limited::Steam(secs)),
        Err(NetError::Other) => Ok(None),
    }
}

/// The same-named Steam game: the appid kept from an earlier match, else the store search.
fn steam_step(http: &reqwest::blocking::Client, ep: &Endpoints, name: &str, known: Option<&str>, pace: &dyn Fn()) -> Result<Step<SteamFound>, Limited> {
    let appid = match known {
        Some(id) => id.to_string(),
        None => {
            let Some(body) = steam_get(http, &format!("{}/api/storesearch/", ep.steam), &[("term", name), ("l", "english"), ("cc", "US")])? else { return Ok(Step::Failed) };
            match rules::steam_search_match(&body, name) {
                None => return Ok(Step::Failed),
                Some(None) => return Ok(Step::Answered(SteamFound::default())),
                Some(Some(id)) => id,
            }
        }
    };
    pace();
    let Some(payload) = steam_get(http, &format!("{}/api/appdetails", ep.steam), &[("appids", appid.as_str()), ("cc", "us"), ("l", "en")])? else { return Ok(Step::Failed) };
    let Some(data) = crate::fetch::resolve_appdetails_entry(&payload, &appid) else { return Ok(Step::Failed) };
    Ok(Step::Answered(SteamFound {
        release: crate::fetch::extract_release_date(&data),
        base: rules::steam_fullgame(&data),
        dlc: data.get("type").and_then(Value::as_str).is_some_and(|t| t.eq_ignore_ascii_case("dlc")),
        appid: Some(appid),
    }))
}

/// Checks the release of every wishlist item in `items` (appid, name) that is not a Steam appid.
pub fn check_others(data_dir: &Path, items: &[(String, String)], limit: Option<usize>, gate: &Gate) -> Result<Summary> {
    check_at(&Endpoints::production(), chrono::Local::now(), data_dir, items, limit, gate)
}

fn check_at(ep: &Endpoints, now: chrono::DateTime<chrono::Local>, data_dir: &Path, items: &[(String, String)], limit: Option<usize>, gate: &Gate) -> Result<Summary> {
    if paused() {
        return Ok(Summary::default());
    }
    let (dates_path, failures_path) = (data_dir.join("release_dates.json"), data_dir.join("appdetails_failures.json"));
    let (mut dates, mut failures) = (crate::fetch::read_map(&dates_path)?, crate::fetch::read_map(&failures_path)?);
    let today_date = now.date_naive();
    let today = today_date.to_string();
    if crate::fetch::paused(&failures, crate::fetch::STEAM_PAUSED, now) || crate::fetch::paused(&failures, GOG_PAUSED, now) {
        return Ok(Summary::default());
    }
    failures.remove(GOG_PAUSED);
    let mut pending: Vec<&(String, String)> = items
        .iter()
        .filter(|(appid, _)| Store::of(appid) != Store::Steam)
        .filter(|(appid, _)| rules::due(dates.get(appid.as_str()), today_date))
        .filter(|(appid, _)| crate::fetch::waiting_until(&failures, appid).is_none_or(|day| day <= today))
        .collect();
    pending.sort_by(|a, b| a.0.cmp(&b.0));
    pending.dedup_by(|a, b| a.0 == b.0);
    pending.truncate(limit.unwrap_or(usize::MAX));
    let Some(http) = client() else { return Ok(Summary::default()) };
    let pace = || {
        if !ep.pace.is_zero() {
            std::thread::sleep(ep.pace);
        }
    };
    let mut summary = Summary::default();
    for (i, (appid, name)) in pending.into_iter().enumerate() {
        if gate.check().is_err() {
            break;
        }
        if i > 0 {
            pace();
        }
        let old = dates.get(appid.as_str()).cloned();
        let checked = gog_step(&http, ep, appid).and_then(|own| {
            if matches!(own, Step::Answered(GogProduct { day: Some(_), .. })) {
                return Ok((own, Step::Skipped));
            }
            if !matches!(own, Step::Skipped) {
                pace();
            }
            let known = old.as_ref().and_then(|o| o.get("steam_appid")).and_then(Value::as_str);
            Ok((own, steam_step(&http, ep, name, known, &pace)?))
        });
        let (own, steam) = match checked {
            Ok(steps) => steps,
            Err(limited) => {
                let (key, secs, store) = match limited {
                    Limited::Gog(s) => (GOG_PAUSED, s, "GOG"),
                    Limited::Steam(s) => (crate::fetch::STEAM_PAUSED, s, "Steam"),
                };
                log::warn!("release date lookups paused: {store} answered 429");
                crate::fetch::pause(&mut failures, key, now, secs);
                break;
            }
        };
        match rules::entry_after(old.as_ref(), &own, &steam, today_date) {
            Some(entry) => {
                dates.insert(appid.clone(), entry);
                crate::fetch::clear_failure(&mut failures, appid);
                summary.checked += 1;
            }
            None => {
                crate::fetch::note_failure(&mut failures, appid, today_date);
                summary.failed += 1;
            }
        }
    }
    if !gate.wiping() {
        crate::json_io::write_json(&dates_path, &Value::Object(dates))?;
        crate::json_io::write_json(&failures_path, &Value::Object(failures))?;
    }
    Ok(summary)
}

/// Every wishlist game and DLC not out yet, plus the upcoming DLC Steam lists for owned games the person is into
/// (the card's rule, `moth_core::world::offered_dlc`), for the goal picker: soonest first, undated last (`moth_core::release_check::upcoming`). Reads only.
pub fn upcoming_releases(conn: &rusqlite::Connection, data_dir: &Path) -> Result<Vec<rules::UpcomingRelease>> {
    let w = crate::library::World::shared(conn, data_dir)?;
    let dates = crate::json_io::read_json(&data_dir.join("release_dates.json"))?;
    let steam_types = crate::bridge::read_steam_types(data_dir).unwrap_or_default();
    let name_of = |appid: &str| w.card(appid).map_or_else(|| appid.to_string(), |c| c.name.clone());
    let owned_card = |appid: &str| w.card(appid).filter(|c| c.ownership != "wishlist");
    let wished = w.prefs.wishlist.iter().map(|appid| {
        let e = dates.get(appid.as_str());
        let text = |k: &str| e.and_then(|e| e.get(k));
        rules::UpcomingIn {
            appid: appid.clone(),
            name: name_of(appid),
            raw_date: text("date").and_then(Value::as_str).map(String::from),
            coming_soon: text("coming_soon").and_then(Value::as_bool),
            dlc: text("dlc").and_then(Value::as_bool) == Some(true) || steam_types.get(appid).is_some_and(|t| t == "dlc"),
            base: text("base").and_then(rules::Base::from_json),
            on_wishlist: true,
        }
    });
    let listed = moth_core::world::offered_dlc(&w, &moth_core::world::dlc_parents(&w), &[]).into_iter().filter_map(|d| {
        let parent = owned_card(&d.parent_appid)?;
        Some(rules::UpcomingIn {
            raw_date: d.day.map(rules::steam_text),
            coming_soon: Some(true),
            dlc: true,
            base: Some(rules::Base { appid: d.parent_appid.clone(), name: parent.name.clone() }),
            on_wishlist: false,
            name: d.name,
            appid: d.appid,
        })
    });
    let items = wished.chain(listed).collect();
    let owned: Vec<(String, String)> = w.cards.iter().filter(|c| c.ownership != "wishlist").map(|c| (c.appid.clone(), c.name.clone())).collect();
    Ok(rules::upcoming(items, &owned, chrono::Local::now().date_naive()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-release-check-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn at(day: &str) -> chrono::DateTime<chrono::Local> {
        use chrono::TimeZone;
        let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap();
        chrono::Local.from_local_datetime(&d.and_hms_opt(9, 0, 0).unwrap()).unwrap()
    }

    fn ep(stub: &crate::stub_http::Stub) -> Endpoints {
        Endpoints { gog: stub.base.clone(), steam: stub.base.clone(), pace: Duration::ZERO }
    }

    const WITCHER_DLC: &str = "The Witcher 3: Wild Hunt — Songs of the Past";

    /// GOG says coming soon with no date; Steam has the same DLC as 5006530 ("Coming soon"); a GOG game
    /// with a date; an Epic game Steam sells with a date; a local game Steam has never heard of.
    fn stores(target: &str) -> (u16, String) {
        if target.starts_with("/products/1179418179") {
            return (200, json!({"id": 1179418179, "title": WITCHER_DLC, "release_date": null, "game_type": "dlc"}).to_string());
        }
        if target.starts_with("/products/42") {
            return (200, json!({"id": 42, "title": "Dated", "release_date": "2027-03-12T00:00:00+0200", "game_type": "game"}).to_string());
        }
        if target.starts_with("/api/storesearch/") {
            if target.contains("Songs") {
                return (200, json!({"total": 1, "items": [{"type": "app", "name": "The Witcher 3: Wild Hunt - Songs of the Past", "id": 5006530}]}).to_string());
            }
            if target.contains("Epic%20Thing") || target.contains("Epic+Thing") {
                return (200, json!({"total": 1, "items": [{"type": "app", "name": "Epic Thing", "id": 777}]}).to_string());
            }
            return (200, json!({"total": 0, "items": []}).to_string());
        }
        if target.contains("appids=5006530") {
            return (200, json!({"5006530": {"success": true, "data": {"steam_appid": 5006530, "type": "dlc", "name": "Songs of the Past", "release_date": {"coming_soon": true, "date": "Coming soon"}, "fullgame": {"appid": "292030", "name": "The Witcher 3: Wild Hunt — Remastered"}}}}).to_string());
        }
        if target.contains("appids=777") {
            return (200, json!({"777": {"success": true, "data": {"steam_appid": 777, "type": "game", "release_date": {"coming_soon": true, "date": "Jun 1, 2027"}}}}).to_string());
        }
        (404, String::new())
    }

    fn items() -> Vec<(String, String)> {
        [("gog:1179418179", WITCHER_DLC), ("gog:42", "Dated"), ("epic:abc", "Epic Thing"), ("local:x", "Nobody Knows"), ("570", "A Steam game is not asked here")].iter().map(|(a, n)| (a.to_string(), n.to_string())).collect()
    }

    fn read(d: &Path) -> Value {
        crate::json_io::read_json(&d.join("release_dates.json")).unwrap()
    }

    #[test]
    fn every_store_gets_a_date_or_an_honest_no_date_and_is_asked_once_a_day() {
        let d = dir("run");
        let stub = crate::stub_http::serve(stores);
        let run = |day: &str| check_at(&ep(&stub), at(day), &d, &items(), None, &Gate::default()).unwrap();
        assert_eq!(run("2026-11-19"), Summary { checked: 4, failed: 0 });
        let doc = read(&d);
        assert_eq!((doc["gog:1179418179"]["date"].as_str(), doc["gog:1179418179"]["coming_soon"].as_bool()), (Some("Coming soon"), Some(true)));
        assert_eq!(doc["gog:1179418179"]["steam_appid"], "5006530");
        assert_eq!(doc["gog:1179418179"]["base"]["name"], "The Witcher 3: Wild Hunt — Remastered");
        assert_eq!((doc["gog:42"]["date"].as_str(), doc["gog:42"]["source"].as_str()), (Some("Mar 12, 2027"), Some("gog")));
        assert_eq!((doc["epic:abc"]["date"].as_str(), doc["epic:abc"]["source"].as_str()), (Some("Jun 1, 2027"), Some("steam")));
        assert_eq!(doc["local:x"]["date"], "");
        assert!(doc.get("570").is_none());
        assert_eq!(stub.count("/products/42"), 1);
        assert_eq!(stub.count("storesearch"), 3, "a GOG date needs no Steam search");
        assert_eq!(run("2026-11-19"), Summary::default(), "same day: nothing is asked again");
        assert_eq!(run("2026-11-20").checked, 4, "every one is still ahead or undated");
        assert_eq!(stub.count("storesearch"), 4, "a matched Steam appid is kept, so only the unmatched local game is searched again");
        assert_eq!(stub.count("appids=5006530"), 2);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_failed_lookup_writes_nothing_waits_and_never_wipes_a_known_date() {
        let d = dir("fail");
        std::fs::write(d.join("release_dates.json"), json!({"gog:1179418179": {"date": "Mar 12, 2027", "coming_soon": true, "fetched_at": "2026-11-18", "steam_appid": "5006530"}}).to_string()).unwrap();
        let stub = crate::stub_http::serve(|t| if t.contains("appids=") { (500, String::new()) } else { stores(t) });
        let items = vec![("gog:1179418179".to_string(), WITCHER_DLC.to_string())];
        let run = |day: &str| check_at(&ep(&stub), at(day), &d, &items, None, &Gate::default()).unwrap();
        assert_eq!(run("2026-11-19"), Summary { checked: 0, failed: 1 });
        assert_eq!(read(&d)["gog:1179418179"]["date"], "Mar 12, 2027");
        assert_eq!(run("2026-11-19"), Summary::default(), "a failure waits until tomorrow");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_429_ends_the_run_and_leaves_that_store_alone() {
        let d = dir("limited");
        let stub = crate::stub_http::serve(|t| if t.starts_with("/products/") { (429, String::new()) } else { stores(t) });
        let gog: Vec<(String, String)> = items().into_iter().filter(|(a, _)| a.starts_with("gog:")).collect();
        let run = |day: &str| check_at(&ep(&stub), at(day), &d, &gog, None, &Gate::default()).unwrap();
        assert_eq!(run("2026-11-19"), Summary::default());
        assert_eq!(stub.requests().len(), 1, "the first 429 stops the run");
        let failures: Value = crate::json_io::read_json(&d.join("appdetails_failures.json")).unwrap();
        assert!(failures[GOG_PAUSED].is_string());
        run("2026-11-19");
        assert_eq!(stub.requests().len(), 1, "nothing is asked while GOG is paused");
        std::fs::remove_dir_all(&d).ok();
    }

    /// Two owned games (Steam "1", the Witcher 3 on GOG), a GOG wishlist DLC with no date yet whose base
    /// Steam names, a dated wishlist game, and three DLC Steam lists for "1": dated, undated and out.
    fn library(d: &Path) -> rusqlite::Connection {
        let conn = crate::db::open(&d.join("moth.sqlite3")).unwrap();
        for (appid, name) in [("1", "Parent"), ("gog:1207664663", "The Witcher 3: Wild Hunt"), ("gog:1179418179", WITCHER_DLC), ("900", "Dated")] {
            crate::repo::insert_local_game(&conn, appid, name).unwrap();
        }
        let user = crate::repo::current_user(&conn).unwrap();
        let mut prefs = crate::repo::load_prefs(&conn, &user).unwrap();
        prefs.wishlist = vec!["gog:1179418179".into(), "900".into()];
        prefs.selected = vec!["1".into(), "gog:1207664663".into()];
        prefs.manual_times.extend([("1".to_string(), 10.0), ("gog:1207664663".to_string(), 40.0)]);
        crate::repo::save_prefs(&conn, &user, &prefs).unwrap();
        std::fs::write(
            d.join("release_dates.json"),
            json!({
                "gog:1179418179": {"date": "Coming soon", "coming_soon": true, "steam_appid": "5006530", "dlc": true, "base": {"appid": "292030", "name": "The Witcher 3: Wild Hunt"}},
                "900": {"date": "Mar 12, 2099", "coming_soon": true}
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            d.join("dlc_releases.json"),
            json!({
                "d1": {"parent": "1", "name": "Expansion", "date": "Jan 5, 2099", "coming_soon": true},
                "d2": {"parent": "1", "name": "Another pack", "date": "Coming soon", "coming_soon": true, "settled": false},
                "d3": {"parent": "1", "name": "Old pack", "date": "Jan 5, 2020", "coming_soon": false}
            })
            .to_string(),
        )
        .unwrap();
        conn
    }

    #[test]
    fn upcoming_releases_list_wishlist_and_dlc_soonest_first_with_the_base_game() {
        let d = dir("upcoming");
        let conn = library(&d);
        let rows = upcoming_releases(&conn, &d).unwrap();
        assert_eq!(rows.iter().map(|r| r.appid.as_str()).collect::<Vec<_>>(), ["d1", "900", "d2", "gog:1179418179"]);
        let w = rows.iter().find(|r| r.appid == "gog:1179418179").unwrap();
        assert_eq!((w.store.as_str(), w.release_date.as_deref(), w.dlc, w.on_wishlist), ("GOG", None, true, true));
        assert_eq!((w.base_appid.as_deref(), w.base_library_appid.as_deref()), (Some("292030"), Some("gog:1207664663")));
        let d1 = &rows[0];
        assert_eq!((d1.release_date.as_deref(), d1.base_appid.as_deref(), d1.base_name.as_deref(), d1.on_wishlist), (Some("2099-01-05"), Some("1"), Some("Parent"), false));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn before_a_release_offers_every_upcoming_dlc_of_owned_games_once_with_the_undated_last() {
        let d = dir("options");
        let conn = library(&d);
        let w = crate::library::World::load(&conn, &d).unwrap();
        for game in ["1", "gog:1207664663"] {
            let card = crate::library::card_view(&w, game).unwrap();
            let options = card.overview.plan.unwrap().release.unwrap().options;
            let names: Vec<(&str, bool)> = options.iter().map(|o| (o.appid.as_str(), o.pickable)).collect();
            assert_eq!(names, [("d1", true), ("900", true), ("d2", true), ("gog:1179418179", true)], "{game}");
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn dlc_are_offered_for_games_the_person_is_into_up_to_twenty_and_the_cards_own_always() {
        let d = dir("into");
        let conn = library(&d);
        crate::repo::insert_local_game(&conn, "3", "Resting game").unwrap();
        let user = crate::repo::current_user(&conn).unwrap();
        let mut prefs = crate::repo::load_prefs(&conn, &user).unwrap();
        prefs.set_aside.insert("3".into(), "2026-01-01".into());
        crate::repo::save_prefs(&conn, &user, &prefs).unwrap();
        let mut dlc: Value = crate::json_io::read_json(&d.join("dlc_releases.json")).unwrap();
        dlc["d4"] = json!({"parent": "3", "name": "Resting pack", "date": "Feb 1, 2098", "coming_soon": true});
        for i in 0..20 {
            dlc[format!("s{i:02}")] = json!({"parent": "gog:1207664663", "name": format!("Witcher pack {i:02}"), "date": format!("Jan {}, 2098", i + 1), "coming_soon": true});
        }
        std::fs::write(d.join("dlc_releases.json"), dlc.to_string()).unwrap();
        let soon: Vec<String> = (0..20).map(|i| format!("s{i:02}")).collect();
        let has = |ids: &[String], id: &str| ids.iter().any(|x| x == id);

        let listed: Vec<String> = upcoming_releases(&conn, &d).unwrap().into_iter().map(|r| r.appid).collect();
        assert_eq!(listed, [&soon[..], &["900".to_string(), "gog:1179418179".to_string()]].concat(), "the 20 soonest DLC and every wishlist item");
        assert!(!has(&listed, "d4"), "a set-aside game with no play time");

        let w = crate::library::World::load(&conn, &d).unwrap();
        let options = |game: &str| crate::library::card_view(&w, game).unwrap().overview.plan.unwrap().release.unwrap().options.into_iter().map(|o| o.appid).collect::<Vec<String>>();
        let parent = options("1");
        assert_eq!(parent.len(), 22);
        assert!(has(&parent, "d1") && has(&parent, "d2") && has(&parent, "s17") && !has(&parent, "s18"), "its own DLC stay, the rest fill up to 20");
        assert!(!has(&parent, "d4"));
        let witcher = options("gog:1207664663");
        assert_eq!(witcher, [&soon[..], &["900".to_string(), "gog:1179418179".to_string()]].concat());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_limit_caps_the_run_and_production_is_https() {
        let d = dir("limit");
        let stub = crate::stub_http::serve(stores);
        assert_eq!(check_at(&ep(&stub), at("2026-11-19"), &d, &items(), Some(1), &Gate::default()).unwrap().checked, 1);
        let prod = Endpoints::production();
        assert!(prod.gog.starts_with("https://") && prod.steam.starts_with("https://"));
        assert!(!allowed("http://api.gog.com/products/1"));
        std::fs::remove_dir_all(&d).ok();
    }
}
