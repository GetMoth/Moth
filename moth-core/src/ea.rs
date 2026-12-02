//! The EA app connector (G9): an experimental, unofficial connector for the games an EA account owns
//! and their play time. EA publishes none of this; every endpoint below is UNVERIFIED against a live
//! account (see src-tauri/README.md "EA app"). Pure: the pasted token, the request bodies, the answers
//! and which totals the lifetime-minutes rule may read.
//!
//! - Sign-in: the person signs in on ea.com in their browser and opens EA's own token page
//!   (`accounts.ea.com/connect/auth?client_id=ORIGIN_JS_SDK&response_type=token&redirect_uri=nucleus:rest&prompt=none`),
//!   which shows `{"access_token":"…","token_type":"Bearer","expires_in":"14399"}`, and pastes it. The
//!   same route Game Radar (Darvelize/game-radar, MIT, 2026-10) takes, and the page Lutris and Playnite's
//!   old Origin plugin read with the browser's cookie. The token lasts about four hours; EA gives
//!   outside apps no refresh token.
//! - Everything else is one GraphQL endpoint, `service-aggregation-layer.juno.ea.com/graphql`, with
//!   `Authorization: Bearer <token>`:
//!   - the account: `me { player { pd psd displayName } }` (Lutris); `pd` is the account id;
//!   - the library: `me { ownedGameProducts(…) { next items { originOfferId product { name gameSlug
//!     baseItem { gameType title } } } } }`, paged by `next` (Lutris `services/ea_app.py`, Maxima's
//!     `getPreloadedOwnedGames.gql`, Jeshibu's Playnite EA library);
//!   - play time: `me { recentGames(gameSlugs: […], paging: { limit: 100 }) { items { gameSlug
//!     lastSessionEndDate totalPlayTimeSeconds } } }` (Game Radar, Maxima's `GetGamePlayTimes.gql`).
//!     Game Radar measured (2026-10-14) a default page of 10 and a largest page of 100.
//! - Sessions: the lifetime seconds go through `psn::plan` as `psn::Title`s with `EA_CATEGORY` (appid
//!   `ea:<game slug>`, device "PC"): the first sighting is hours before Moth, later gains are one
//!   dated session, a lower total waits for a second reading.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Datelike, Utc};
use serde_json::{json, Value};

use crate::i18n::{tr, Lang};
use crate::json_read::{clean_text, scalar_text};
use crate::psn::{Title, EA_CATEGORY, MAX_LIFETIME_MINUTES};
use crate::unofficial::ParseError;

/// EA's own token page; the person opens it in the browser they are signed in to ea.com with.
pub const TOKEN_PAGE: &str = "https://accounts.ea.com/connect/auth?client_id=ORIGIN_JS_SDK&response_type=token&redirect_uri=nucleus:rest&prompt=none";
pub const GRAPHQL_URL: &str = "https://service-aggregation-layer.juno.ea.com/graphql";
/// Owned games asked per page.
pub const OWNED_PAGE: u32 = 100;
/// Most library pages one sync reads; a library that goes on past them is partial and removes nothing.
pub const MAX_PAGES: u32 = 50;
/// Game slugs asked per play-time request: half of EA's largest page, so a full page is never cut.
pub const PLAYTIME_BATCH: usize = 50;
/// The page asked for play time (EA's largest, as Game Radar measured).
pub const PLAYTIME_PAGE: usize = 100;
/// How long before its end a token is no longer used: a sync must not start on a token about to die.
pub const EXPIRY_MARGIN_SECS: i64 = 120;
/// The longest life believed for a pasted token (EA's are about four hours).
const MAX_TOKEN_LIFE_SECS: i64 = 7 * 24 * 3600;
const MAX_TOKEN_LEN: usize = 8192;
const MAX_SLUG_LEN: usize = 120;

/// What the person pasted: the access token and, when the whole line was pasted, how long it lasts.
#[derive(Clone, PartialEq, Eq)]
pub struct PastedToken {
    pub access: String,
    pub expires_in: Option<i64>,
}

impl std::fmt::Debug for PastedToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PastedToken").field("access", &"<hidden>").field("expires_in", &self.expires_in).finish()
    }
}

fn token_ok(t: &str) -> bool {
    let body = t.trim_end_matches('=');
    t.len() - body.len() <= 2 && (40..=MAX_TOKEN_LEN).contains(&t.len()) && body.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The token in what was pasted: the token page's whole line, or the token alone (with or without
/// quotes or `Bearer `). A page that says the browser is signed out, or anything else, is refused with
/// what to do.
pub fn clean_token(lang: Lang, pasted: &str) -> Result<PastedToken, String> {
    let text = pasted.trim();
    let not_a_token = || tr(lang, "That isn't EA's token. Copy the whole line EA's token page shows.");
    if text.starts_with('{') {
        let v: Value = serde_json::from_str(text).map_err(|_| not_a_token())?;
        if v.get("error").is_some_and(|e| !e.is_null()) {
            return Err(tr(lang, "EA says this browser is signed out. Sign in on ea.com in the same browser, then open the token page again."));
        }
        let access = v.get("access_token").and_then(Value::as_str).map(str::trim).filter(|t| token_ok(t)).ok_or_else(not_a_token)?;
        let expires_in = v.get("expires_in").and_then(|e| scalar_text(e)?.parse::<i64>().ok());
        return Ok(PastedToken { access: access.to_string(), expires_in });
    }
    let bare = text.trim_matches('"');
    let bare = bare.strip_prefix("Bearer ").unwrap_or(bare).trim();
    if token_ok(bare) {
        Ok(PastedToken { access: bare.to_string(), expires_in: None })
    } else {
        Err(not_a_token())
    }
}

/// When a token pasted at `now` (seconds) stops working, if the page said; an unbelievable life is
/// treated as unknown.
pub fn expires_at(now: i64, expires_in: Option<i64>) -> Option<i64> {
    expires_in.filter(|s| (0..=MAX_TOKEN_LIFE_SECS).contains(s)).map(|s| now.saturating_add(s))
}

/// Whether a token is still worth sending: its end unknown, or not within the margin of it.
pub fn token_usable(expires_at: Option<i64>, now: i64) -> bool {
    expires_at.is_none_or(|end| now.saturating_add(EXPIRY_MARGIN_SECS) < end)
}

pub const IDENTITY_QUERY: &str = "query MothPlayer { me { player { pd psd displayName } } }";

pub const OWNED_QUERY: &str = "query MothOwnedGames($limit: Int, $next: String) { me { ownedGameProducts(locale: \"DEFAULT\", entitlementEnabled: true, storefronts: [EA], type: [DIGITAL_FULL_GAME, PACKAGED_FULL_GAME], platforms: [PC], paging: { limit: $limit, next: $next }) { next items { originOfferId product { name gameSlug baseItem { gameType title } } } } } }";

pub const PLAYTIME_QUERY: &str = "query MothPlayTimes($gameSlugs: [String!]!) { me { recentGames(gameSlugs: $gameSlugs, paging: { limit: 100 }) { items { gameSlug lastSessionEndDate totalPlayTimeSeconds } } } }";

pub fn identity_body() -> Value {
    json!({ "operationName": "MothPlayer", "query": IDENTITY_QUERY, "variables": {} })
}

pub fn owned_body(next: Option<&str>) -> Value {
    json!({ "operationName": "MothOwnedGames", "query": OWNED_QUERY, "variables": { "limit": OWNED_PAGE, "next": next } })
}

pub fn playtime_body(slugs: &[String]) -> Value {
    json!({ "operationName": "MothPlayTimes", "query": PLAYTIME_QUERY, "variables": { "gameSlugs": slugs } })
}

/// Why a GraphQL answer carried no data: EA refused the token, or something else (counted: a bad day,
/// or after three in a row a changed service).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphQlError {
    SignIn,
    Other(String),
}

/// The answer's error when it has `errors` and no `data` to read. An answer with data and some errors
/// is read for what it has; the parsers then say whether that is enough.
pub fn graphql_error(body: &str) -> Option<GraphQlError> {
    let v: Value = serde_json::from_str(body).ok()?;
    let errors = v.get("errors")?.as_array().filter(|e| !e.is_empty())?;
    if v.get("data").is_some_and(|d| d.as_object().is_some_and(|o| o.values().any(|x| !x.is_null()))) {
        return None;
    }
    let refused = errors.iter().any(|e| {
        let code = e.pointer("/extensions/code").and_then(Value::as_str).unwrap_or_default().to_ascii_uppercase();
        let message = e.get("message").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
        matches!(code.as_str(), "UNAUTHENTICATED" | "UNAUTHORIZED" | "FORBIDDEN") || message.contains("unauthorized") || message.contains("invalid_token") || message.contains("invalid token")
    });
    if refused {
        return Some(GraphQlError::SignIn);
    }
    let first = errors.first().and_then(|e| clean_text(e.get("message"), 120)).unwrap_or_else(|| "an unnamed error".into());
    Some(GraphQlError::Other(format!("EA answered with an error: {first}")))
}

fn data(body: &str) -> Result<Value, ParseError> {
    let v: Value = serde_json::from_str(body).map_err(|_| ParseError::NotJson)?;
    match v.get("data") {
        Some(d) if d.is_object() => Ok(d.clone()),
        _ => Err(ParseError::Shape("EA's answer had no data".into())),
    }
}

/// The signed-in EA account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    /// EA's account id (`pd`), or the persona id (`psd`) when `pd` is missing.
    pub id: String,
    pub name: Option<String>,
}

fn id_text(v: Option<&Value>) -> Option<String> {
    scalar_text(v?).filter(|s| !s.is_empty() && s.len() <= 40 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}

pub fn parse_identity(body: &str) -> Result<Player, ParseError> {
    let d = data(body)?;
    let player = d.pointer("/me/player").filter(|p| p.is_object()).ok_or_else(|| ParseError::Shape("EA's account answer had no player".into()))?;
    let id = id_text(player.get("pd")).or_else(|| id_text(player.get("psd"))).ok_or_else(|| ParseError::Shape("EA's account answer had no account id".into()))?;
    Ok(Player { id, name: clean_text(player.get("displayName"), 60) })
}

/// One game the account owns, by EA's game slug (several editions of a game share it, and play time is
/// kept per slug).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EaGame {
    pub slug: String,
    pub name: String,
    /// The first offer seen for it (`Origin.OFR.50.0001234`), kept for the log only.
    pub offer_id: Option<String>,
}

impl EaGame {
    pub fn appid(&self) -> String {
        appid(&self.slug)
    }
}

pub fn appid(slug: &str) -> String {
    format!("ea:{slug}")
}

/// A slug as EA writes them (`battlefield-2042`); anything else can't be an appid.
fn slug_of(v: Option<&Value>) -> Option<String> {
    let s = v?.as_str()?.trim().to_ascii_lowercase();
    (!s.is_empty() && s.len() <= MAX_SLUG_LEN && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') && !s.starts_with('-')).then_some(s)
}

/// "battlefield-4" → "Battlefield 4", for a game EA gave no name for.
fn name_from_slug(slug: &str) -> String {
    slug.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OwnedPage {
    pub games: Vec<EaGame>,
    /// The cursor of the next page; none on the last.
    pub next: Option<String>,
    /// Games that couldn't be read (no product, no usable slug): with any, the list can't say what was
    /// removed.
    pub skipped: usize,
}

pub fn parse_owned(body: &str) -> Result<OwnedPage, ParseError> {
    let d = data(body)?;
    let owned = d.pointer("/me/ownedGameProducts").filter(|o| o.is_object()).ok_or_else(|| ParseError::Shape("EA's library answer had no owned games".into()))?;
    let items = owned.get("items").and_then(Value::as_array).ok_or_else(|| ParseError::Shape("EA's library answer had no items list".into()))?;
    let mut page = OwnedPage { next: clean_text(owned.get("next"), 512), ..OwnedPage::default() };
    for item in items {
        let Some(product) = item.get("product").filter(|p| p.is_object()) else {
            page.skipped += 1;
            continue;
        };
        let base = product.get("baseItem");
        if base.and_then(|b| b.get("gameType")).and_then(Value::as_str).is_some_and(|t| t != "BASE_GAME") {
            continue;
        }
        let Some(slug) = slug_of(product.get("gameSlug")).or_else(|| slug_of(base.and_then(|b| b.get("baseGameSlug")))) else {
            page.skipped += 1;
            continue;
        };
        let name = clean_text(product.get("name"), 200).or_else(|| clean_text(base.and_then(|b| b.get("title")), 200)).unwrap_or_else(|| name_from_slug(&slug));
        let offer_id = clean_text(item.get("originOfferId"), 80);
        if !page.games.iter().any(|g| g.slug == slug) {
            page.games.push(EaGame { slug, name, offer_id });
        }
    }
    Ok(page)
}

/// One game's play time as EA reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Played {
    pub slug: String,
    /// Whole minutes; none when EA gave no believable total.
    pub minutes: Option<i64>,
    pub last_played: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayedPage {
    pub played: Vec<Played>,
    /// The answer filled the whole page: games may have been cut, so the batch is not trusted.
    pub full: bool,
}

/// `1970-01-01T00:00:00.000Z` is EA's "never"; a date before 2000 is not believed.
fn last_played(v: Option<&Value>) -> Option<DateTime<Utc>> {
    let d = DateTime::parse_from_rfc3339(v?.as_str()?).ok()?.with_timezone(&Utc);
    (d.year() >= 2000).then_some(d)
}

pub fn parse_playtimes(body: &str) -> Result<PlayedPage, ParseError> {
    let d = data(body)?;
    let items = d.pointer("/me/recentGames/items").and_then(Value::as_array).ok_or_else(|| ParseError::Shape("EA's play-time answer had no items list".into()))?;
    let mut page = PlayedPage { full: items.len() >= PLAYTIME_PAGE, ..PlayedPage::default() };
    for item in items {
        let Some(slug) = slug_of(item.get("gameSlug")) else { continue };
        let minutes = item.get("totalPlayTimeSeconds").and_then(|s| s.as_i64().or_else(|| s.as_str()?.trim().parse().ok())).filter(|s| *s >= 0).map(|s| s / 60).filter(|m| *m <= MAX_LIFETIME_MINUTES);
        page.played.push(Played { slug, minutes, last_played: last_played(item.get("lastSessionEndDate")) });
    }
    Ok(page)
}

/// The owned games as the lifetime-minutes rule reads them, and the appids whose total isn't known.
/// `played` is what EA's play-time answers gave by slug; `unasked` the slugs whose answer was cut or
/// missing; `previous` each appid's stored total. A game EA reports is its total. A game EA left out of
/// a whole answer was never played (0 minutes) unless Moth already holds a positive total for it, which
/// the answer cannot lower: EA calls the list "recent games", and a game falling off it is not one
/// whose play went away.
pub fn lifetime_titles(games: &[EaGame], played: &HashMap<String, Played>, unasked: &HashSet<String>, previous: &HashMap<String, i64>) -> (Vec<Title>, Vec<String>) {
    let mut titles = vec![];
    let mut unreadable = vec![];
    for g in games {
        let appid = g.appid();
        let title = |minutes, last_played| Title { title_id: g.slug.clone(), name: g.name.clone(), category: EA_CATEGORY.into(), minutes, last_played };
        match played.get(&g.slug) {
            Some(Played { minutes: Some(m), last_played, .. }) => titles.push(title(*m, *last_played)),
            Some(_) => unreadable.push(appid),
            None if unasked.contains(&g.slug) => unreadable.push(appid),
            None if previous.get(&appid).is_some_and(|m| *m > 0) => unreadable.push(appid),
            None => titles.push(title(0, None)),
        }
    }
    (titles, unreadable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::psn;
    use chrono::{Duration, TimeZone};

    const TOKEN: &str = "QVQxOjIuMDozLjA6NjA6bWFkZXVwbWFkZXVwbWFkZXVwbWFkZXVwbWFkZXVwbWFkZXVwbWFkZXVwbWFk";

    #[test]
    fn the_token_comes_from_the_whole_page_line_or_alone() {
        let page = clean_token(Lang::English, include_str!("../testdata/ea_token_page.json")).unwrap();
        assert_eq!((page.access.as_str(), page.expires_in), (TOKEN, Some(14399)));
        assert!(!format!("{page:?}").contains(TOKEN), "Debug never shows the token");
        assert_eq!(clean_token(Lang::English, &format!("{{\"access_token\":\"{TOKEN}\",\"expires_in\":3600}}")).unwrap().expires_in, Some(3600), "a number works too");
        for alone in [format!("  {TOKEN} "), format!("\"{TOKEN}\""), format!("Bearer {TOKEN}"), format!("{TOKEN}==")] {
            assert_eq!(clean_token(Lang::English, &alone).unwrap().expires_in, None, "{alone}");
        }
    }

    #[test]
    fn a_signed_out_page_or_anything_else_says_what_to_do() {
        let out = clean_token(Lang::English, include_str!("../testdata/ea_token_page_signed_out.json")).unwrap_err();
        assert!(out.contains("signed out"), "{out}");
        for bad in ["", "short", "{\"access_token\":\"\"}", "{not json", &format!("{TOKEN} more"), &format!("{TOKEN}==="), &"a".repeat(MAX_TOKEN_LEN + 1), "<html>"] {
            assert!(clean_token(Lang::English, bad).unwrap_err().contains("isn't EA's token"), "{bad}");
        }
    }

    #[test]
    fn a_token_is_not_used_near_its_end() {
        assert_eq!(expires_at(1000, Some(14399)), Some(15399));
        assert_eq!(expires_at(1000, Some(-5)), None);
        assert_eq!(expires_at(1000, Some(MAX_TOKEN_LIFE_SECS + 1)), None);
        assert!(token_usable(None, 1_000_000) && token_usable(Some(15399), 1000));
        assert!(!token_usable(Some(15399), 15399 - EXPIRY_MARGIN_SECS) && !token_usable(Some(15399), 20_000));
        assert!(!token_usable(Some(i64::MIN), i64::MAX) && token_usable(Some(i64::MAX), 0));
    }

    #[test]
    fn the_requests_ask_for_what_the_parsers_read() {
        assert!(identity_body()["query"].as_str().unwrap().contains("player { pd psd displayName }"));
        let owned = owned_body(Some("cursor-2"));
        assert_eq!((owned["variables"]["limit"].as_u64(), owned["variables"]["next"].as_str()), (Some(100), Some("cursor-2")));
        assert!(owned_body(None)["variables"]["next"].is_null());
        let q = owned["query"].as_str().unwrap();
        assert!(q.contains("ownedGameProducts(") && q.contains("storefronts: [EA]") && q.contains("gameSlug") && q.contains("next items"));
        let p = playtime_body(&["anthem".into(), "titanfall-2".into()]);
        assert_eq!(p["variables"]["gameSlugs"], json!(["anthem", "titanfall-2"]));
        assert!(p["query"].as_str().unwrap().contains("paging: { limit: 100 }") && PLAYTIME_BATCH < PLAYTIME_PAGE);
    }

    #[test]
    fn the_account_is_its_pd() {
        assert_eq!(parse_identity(include_str!("../testdata/ea_identity.json")).unwrap(), Player { id: "1000123456789".into(), name: Some("MothPlayer".into()) });
        assert_eq!(parse_identity(r#"{"data":{"me":{"player":{"pd":1000123,"psd":"9"}}}}"#).unwrap().id, "1000123", "a number works too");
        assert_eq!(parse_identity(r#"{"data":{"me":{"player":{"psd":"1000987"}}}}"#).unwrap().id, "1000987");
        assert_eq!(parse_identity(r#"{"data":{"me":{"player":{"pd":"../x"}}}}"#), Err(ParseError::Shape("EA's account answer had no account id".into())));
        assert_eq!(parse_identity(r#"{"data":{"me":null}}"#), Err(ParseError::Shape("EA's account answer had no player".into())));
        assert_eq!(parse_identity("<html>"), Err(ParseError::NotJson));
    }

    #[test]
    fn the_library_keeps_base_games_by_slug_and_counts_what_it_could_not_read() {
        let first = parse_owned(include_str!("../testdata/ea_owned_page1.json")).unwrap();
        assert_eq!(first.games.iter().map(|g| (g.slug.as_str(), g.name.as_str())).collect::<Vec<_>>(), [("battlefield-2042", "Battlefield™ 2042"), ("titanfall-2", "Titanfall® 2"), ("dead-space", "Dead Space")]);
        assert_eq!(first.games[0].offer_id.as_deref(), Some("Origin.OFR.50.0004357"), "the first edition's offer");
        assert_eq!(first.games[0].appid(), "ea:battlefield-2042");
        assert_eq!((first.next.as_deref(), first.skipped), (Some("MTAw"), 2), "a null product and a missing slug; the DLC is not a game");
        let last = parse_owned(include_str!("../testdata/ea_owned_page2.json")).unwrap();
        assert_eq!((last.games.len(), last.games[0].name.as_str(), last.next, last.skipped), (1, "Mass Effect Legendary Edition", None, 0), "a product without a name takes its base item's title");
        assert_eq!(parse_owned(r#"{"data":{"me":{"ownedGameProducts":{"next":null,"items":[{"product":{"gameSlug":"star-wars-jedi-survivor"}}]}}}}"#).unwrap().games[0].name, "Star Wars Jedi Survivor", "no name at all: the slug, readable");
        assert_eq!(parse_owned(r#"{"data":{"me":{"ownedGameProducts":{"items":"no"}}}}"#), Err(ParseError::Shape("EA's library answer had no items list".into())));
        assert_eq!(parse_owned(r#"{"data":{"me":{}}}"#), Err(ParseError::Shape("EA's library answer had no owned games".into())));
        assert_eq!(parse_owned(r#"{"errors":[{"message":"x"}]}"#), Err(ParseError::Shape("EA's answer had no data".into())));
    }

    #[test]
    fn play_time_is_whole_minutes_and_epoch_dates_are_never() {
        let page = parse_playtimes(include_str!("../testdata/ea_playtimes.json")).unwrap();
        assert!(!page.full);
        let by: HashMap<&str, &Played> = page.played.iter().map(|p| (p.slug.as_str(), p)).collect();
        assert_eq!(by["battlefield-2042"].minutes, Some(3 * 60 + 25), "12345 seconds");
        assert_eq!(by["battlefield-2042"].last_played, Some(Utc.with_ymd_and_hms(2026, 11, 13, 21, 40, 0).unwrap()));
        assert_eq!((by["titanfall-2"].minutes, by["titanfall-2"].last_played), (Some(0), None), "1970 is EA's never");
        assert_eq!(by["dead-space"].minutes, None, "no total");
        assert_eq!(by["mass-effect-legendary-edition"].minutes, Some(600), "seconds as text");
        let many: Vec<Value> = (0..PLAYTIME_PAGE).map(|i| json!({"gameSlug": format!("g-{i}"), "totalPlayTimeSeconds": 60})).collect();
        assert!(parse_playtimes(&json!({"data":{"me":{"recentGames":{"items": many}}}}).to_string()).unwrap().full, "a full page may have been cut");
        assert_eq!(parse_playtimes(r#"{"data":{"me":{"recentGames":null}}}"#), Err(ParseError::Shape("EA's play-time answer had no items list".into())));
    }

    #[test]
    fn errors_without_data_say_whether_the_token_was_refused() {
        assert_eq!(graphql_error(include_str!("../testdata/ea_graphql_unauthenticated.json")), Some(GraphQlError::SignIn));
        assert_eq!(graphql_error(include_str!("../testdata/ea_graphql_validation.json")), Some(GraphQlError::Other("EA answered with an error: Cannot query field \"ownedGameProducts\" on type \"User\".".into())));
        assert_eq!(graphql_error(r#"{"data":{"me":{"player":{"pd":"1"}}},"errors":[{"message":"partial"}]}"#), None, "data with some errors is read");
        assert_eq!(graphql_error(include_str!("../testdata/ea_identity.json")), None);
        assert_eq!(graphql_error("<html>"), None);
    }

    fn game(slug: &str) -> EaGame {
        EaGame { slug: slug.into(), name: slug.into(), offer_id: None }
    }

    #[test]
    fn a_game_missing_from_play_time_is_unplayed_unless_moth_holds_hours_for_it() {
        let games = [game("a"), game("b"), game("c"), game("d"), game("e")];
        let when = Utc.with_ymd_and_hms(2026, 11, 13, 21, 0, 0).unwrap();
        let played = HashMap::from([("a".to_string(), Played { slug: "a".into(), minutes: Some(90), last_played: Some(when) }), ("e".to_string(), Played { slug: "e".into(), minutes: None, last_played: None })]);
        let unasked = HashSet::from(["d".to_string()]);
        let previous = HashMap::from([("ea:b".to_string(), 300), ("ea:c".to_string(), 0)]);
        let (titles, unreadable) = lifetime_titles(&games, &played, &unasked, &previous);
        assert_eq!(titles.iter().map(|t| (t.appid(), t.minutes)).collect::<Vec<_>>(), [("ea:a".to_string(), 90), ("ea:c".to_string(), 0)]);
        assert_eq!((titles[0].device(), titles[0].last_played), ("PC", Some(when)));
        assert_eq!(unreadable, ["ea:b", "ea:d", "ea:e"], "held hours stay, a cut batch and a missing total are not zero");
    }

    #[test]
    fn the_lifetime_rule_makes_the_first_sighting_hours_before_moth_and_a_gain_one_pc_session() {
        let when = Utc.with_ymd_and_hms(2026, 11, 13, 21, 0, 0).unwrap();
        let now = when + Duration::hours(1);
        let titles = |m| lifetime_titles(&[game("a")], &HashMap::from([("a".to_string(), Played { slug: "a".into(), minutes: Some(m), last_played: Some(when) })]), &HashSet::new(), &HashMap::new()).0;
        let first = psn::plan(&HashMap::new(), &HashMap::new(), &titles(600), &[], None, now);
        assert!(first.gains.is_empty() && first.stored[0].minutes == 600);
        let later = psn::plan(&HashMap::from([("ea:a".to_string(), 600)]), &HashMap::new(), &titles(645), &[], Some(when - Duration::hours(5)), now);
        let g = &later.gains[0];
        assert_eq!((g.appid.as_str(), g.minutes, g.device, g.end), ("ea:a", 45.0, "PC", when));
        let lower = psn::plan(&HashMap::from([("ea:a".to_string(), 600)]), &HashMap::new(), &titles(10), &[], None, now);
        assert_eq!((lower.lower, lower.stored[0].minutes, lower.stored[0].lower), (1, 600, Some(10)), "a lower total waits for a second reading");
    }

    #[test]
    fn odd_slugs_never_become_appids() {
        for bad in ["", "-x", "a b", "../etc", "a/b", &"x".repeat(MAX_SLUG_LEN + 1)] {
            assert_eq!(slug_of(Some(&json!(bad))), None, "{bad}");
        }
        assert_eq!(slug_of(Some(&json!(" Battlefield-4 "))).as_deref(), Some("battlefield-4"));
        assert_eq!(name_from_slug("star-wars_jedi--survivor"), "Star Wars Jedi Survivor");
    }
}
