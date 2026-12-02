//! Addresses and response shapes of the art sources: GOG's product API and GamesDB, Lutris.net's
//! public game database, and SteamGridDB's v2 API (the one source that needs the person's own key). Pure: the caller (src-tauri) makes the requests; this builds
//! the addresses and reads the JSON, and every address it returns has passed `art_hosts`.
//!
//! Every field is read defensively, so a change in item fields means "no art found", never a crash or a stray address.
//! A body that is not a JSON document, or a Lutris/SteamGridDB body without its list envelope (`None`), is "try again later"; for the Steam and GOG readers a missing envelope is "no art found".

use chrono::Datelike;
use serde_json::Value;
use url::Url;

use crate::art_hosts::absolute;
#[cfg(test)]
use crate::art_hosts::is_allowed_art_url;

pub const GOG_API: &str = "https://api.gog.com";
pub const GOG_GAMESDB: &str = "https://gamesdb.gog.com";
pub const LUTRIS_ORIGIN: &str = "https://lutris.net";
pub const SGDB_ORIGIN: &str = "https://www.steamgriddb.com";
pub const STEAM_API: &str = "https://api.steampowered.com";
const STEAM_ASSETS: &str = "https://shared.akamai.steamstatic.com";

/// The size name GOG's image CDN uses for the tall cover that Galaxy shows.
const GOG_VERTICAL_FORMATTER: &str = "glx_vertical_cover";
const MAX_NAME_CHARS: usize = 100;

/// GOG product ids are plain digits.
pub fn gog_product_id(external_id: &str) -> Option<&str> {
    (!external_id.is_empty() && external_id.len() <= 16 && external_id.bytes().all(|b| b.is_ascii_digit())).then_some(external_id)
}

pub fn gamesdb_url(base: &str, product_id: &str) -> String {
    format!("{base}/platforms/gog/external_releases/{product_id}")
}

pub fn gog_product_url(base: &str, product_id: &str) -> String {
    format!("{base}/products/{product_id}")
}

/// Candidate addresses for GOG's tall cover, best first; `ok` is the allow-list. GamesDB's `vertical_cover.url_format` is a
/// template with `{formatter}` (an image size name) and `{ext}`: the Galaxy-sized cover as JPEG and
/// as WebP, then the untouched original.
pub fn gog_vertical_candidates(gamesdb_json: &str, ok: &dyn Fn(&str) -> bool) -> Vec<String> {
    let Ok(root) = serde_json::from_str::<Value>(gamesdb_json) else { return Vec::new() };
    let cover = root.get("game").and_then(|g| g.get("vertical_cover")).or_else(|| root.get("vertical_cover"));
    let Some(template) = cover.and_then(|c| c.get("url_format")).and_then(Value::as_str) else { return Vec::new() };
    let template = absolute("https://images.gog-statics.com", template);
    let formatter = pick_formatter(cover);
    let sized = |ext: &str| template.replace("{formatter}", &formatter).replace("{ext}", ext);
    let original = template.replace("_{formatter}", "").replace("{formatter}", "");
    [sized("jpg"), sized("webp"), original.replace("{ext}", "jpg")].into_iter().filter(|u| ok(u) && !u.contains('{')).collect()
}

/// The response lists the sizes it has when it can; use ours if offered, else any vertical-cover one.
fn pick_formatter(cover: Option<&Value>) -> String {
    let offered: Vec<&str> = cover.and_then(|c| c.get("formatters")).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if offered.is_empty() || offered.contains(&GOG_VERTICAL_FORMATTER) {
        return GOG_VERTICAL_FORMATTER.to_string();
    }
    offered.iter().find(|f| f.contains("vertical_cover")).map_or_else(|| GOG_VERTICAL_FORMATTER.to_string(), |f| (*f).to_string())
}

/// The wide background image the product API always carries: a banner, kept as a fallback only.
pub fn gog_background(product_json: &str, ok: &dyn Fn(&str) -> bool) -> Option<String> {
    let root: Value = serde_json::from_str(product_json).ok()?;
    let address = root.get("images")?.get("background")?.as_str()?;
    let url = absolute("https://images.gog.com", address);
    ok(&url).then_some(url)
}

/// Steam's store API answer naming a game's art. Newer games keep their art at addresses with a hash in them, so
/// the plain CDN paths 404 for them.
pub fn steam_browse_url(appid: &str) -> Option<String> {
    (!appid.is_empty() && appid.len() <= 12 && appid.bytes().all(|b| b.is_ascii_digit())).then(|| {
        format!("{STEAM_API}/IStoreBrowseService/GetItems/v1?input_json=%7B%22ids%22%3A%5B%7B%22appid%22%3A{appid}%7D%5D%2C%22context%22%3A%7B%22language%22%3A%22english%22%2C%22country_code%22%3A%22US%22%7D%2C%22data_request%22%3A%7B%22include_assets%22%3Atrue%7D%7D")
    })
}

/// Addresses of the tall library cover, then the wide header, from `steam_browse_url`'s answer; `ok` is the allow-list.
pub fn steam_hashed_candidates(appid: &str, browse_json: &str, ok: &dyn Fn(&str) -> bool) -> Vec<String> {
    let Ok(root) = serde_json::from_str::<Value>(browse_json) else { return Vec::new() };
    let Some(assets) = root.pointer("/response/store_items/0/assets") else { return Vec::new() };
    let Some(format) = assets.get("asset_url_format").and_then(Value::as_str) else { return Vec::new() };
    if !format.starts_with(&format!("steam/apps/{appid}/${{FILENAME}}")) {
        return Vec::new();
    }
    ["library_capsule", "header"]
        .iter()
        .filter_map(|k| assets.get(*k)?.as_str())
        .filter(|f| f.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'.')) && !f.contains(".."))
        .map(|f| format!("{STEAM_ASSETS}/store_item_assets/{}", format.replace("${FILENAME}", f)))
        .filter(|u| ok(u))
        .collect()
}

/// One game in a Lutris.net search answer.
#[derive(Debug, Clone, PartialEq)]
pub struct LutrisGame {
    pub slug: String,
    pub name: String,
    pub year: Option<i64>,
    /// The tall cover, when the database has one.
    pub coverart: Option<String>,
    pub banner: Option<String>,
    /// The genres the answer lists (`genres: [{"name": "Action"}]`), as written; the Library folds them
    /// through `game_tags::genres` like the GamesDB's.
    pub genres: Vec<String>,
}

/// At most this many genres are kept from one answer, each at most `MAX_GENRE_CHARS` long.
const MAX_GENRES: usize = 12;
const MAX_GENRE_CHARS: usize = 40;

fn lutris_genres(game: &Value) -> Vec<String> {
    let list = game.get("genres").and_then(Value::as_array).cloned().unwrap_or_default();
    list.iter()
        .filter_map(|g| g.get("name").and_then(Value::as_str).or_else(|| g.as_str()))
        .map(str::trim)
        .filter(|g| !g.is_empty() && g.chars().count() <= MAX_GENRE_CHARS && !g.chars().any(char::is_control))
        .take(MAX_GENRES)
        .map(String::from)
        .collect()
}

impl LutrisGame {
    pub fn has_art(&self) -> bool {
        self.coverart.is_some() || self.banner.is_some()
    }
}

/// The search address for `name`; the name is trimmed, stripped of control characters and capped.
pub fn lutris_search_url(origin: &str, name: &str) -> Option<String> {
    let clean = search_term(name)?;
    Url::parse_with_params(&format!("{origin}/api/games"), &[("search", &clean)]).ok().map(String::from)
}

/// A name fit to put in a search address: no control characters, capped, at least two letters or digits.
fn search_term(name: &str) -> Option<String> {
    let clean: String = name.chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();
    let clean = clean.trim();
    (clean.chars().filter(|c| c.is_alphanumeric()).count() >= 2).then(|| clean.to_string())
}

fn art_field(origin: &str, game: &Value, keys: &[&str], ok: &dyn Fn(&str) -> bool) -> Option<String> {
    keys.iter().filter_map(|k| game.get(*k).and_then(Value::as_str)).map(|a| absolute(origin, a)).find(|u| ok(u))
}

/// Whether `body` is a JSON object or array at all; anything else (a captive-portal page, say) is a failed answer.
pub fn is_json_document(body: &str) -> bool {
    serde_json::from_str::<Value>(body).is_ok_and(|v| v.is_object() || v.is_array())
}

/// Games from `{"results": [...]}` (a bare list is read too). Entries without a slug or a name are
/// skipped; art addresses that fail the allow-list are dropped. `None` when the body is not a list at all
/// (a failed answer); `Some(vec![])` for a valid empty list.
pub fn parse_lutris_results(origin: &str, body: &str, ok: &dyn Fn(&str) -> bool) -> Option<Vec<LutrisGame>> {
    let root = serde_json::from_str::<Value>(body).ok()?;
    let list = root.get("results").and_then(Value::as_array).or_else(|| root.as_array())?;
    Some(list.iter()
        .filter_map(|g| {
            let slug = g.get("slug").and_then(Value::as_str).filter(|s| !s.is_empty())?;
            let name = g.get("name").and_then(Value::as_str).filter(|s| !s.is_empty())?;
            Some(LutrisGame {
                slug: slug.to_string(),
                name: name.to_string(),
                year: g.get("year").and_then(Value::as_i64),
                coverart: art_field(origin, g, &["coverart", "coverart_url"], ok),
                banner: art_field(origin, g, &["banner_url", "banner"], ok),
                genres: lutris_genres(g),
            })
        })
        .collect())
}

/// The one result that is clearly `name`, if any.
pub fn match_game<'a>(name: &str, games: &'a [LutrisGame]) -> Option<&'a LutrisGame> {
    let names: Vec<&str> = games.iter().map(|g| g.name.as_str()).collect();
    crate::lutris_match::best_match(name, &names).map(|i| &games[i]).filter(|g| g.has_art())
}

/// Results worth offering in the picker: those with a cover or banner, in the database's own
/// relevance order, one per slug, at most `n`.
pub fn picker_games(games: &[LutrisGame], n: usize) -> Vec<&LutrisGame> {
    let mut seen = std::collections::BTreeSet::new();
    games.iter().filter(|g| g.has_art() && seen.insert(g.slug.as_str())).take(n).collect()
}

/// One game in a SteamGridDB search answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SgdbGame {
    pub id: u64,
    pub name: String,
    pub year: Option<i64>,
}

/// One cover SteamGridDB offers for a game.
#[derive(Debug, Clone, PartialEq)]
pub struct SgdbGrid {
    pub id: u64,
    pub url: String,
    pub score: i64,
}

/// `/api/v2/search/autocomplete/{term}`; the term is one percent-encoded path segment, so it can't add
/// a path or a query.
pub fn sgdb_search_url(origin: &str, name: &str) -> Option<String> {
    let term = search_term(name)?;
    let mut url = Url::parse(origin).ok()?;
    url.path_segments_mut().ok()?.extend(["api", "v2", "search", "autocomplete"]).push(&term);
    Some(url.into())
}

/// The tall, still, safe-for-work covers of one game. SteamGridDB filters on its side too; `parse_sgdb_grids` checks again.
pub fn sgdb_grids_url(origin: &str, game_id: u64) -> String {
    format!("{origin}/api/v2/grids/game/{game_id}?dimensions=600x900&types=static&nsfw=false&humor=false")
}

/// True only for an address the person's key may be sent to: https, the API host itself, default port,
/// no credentials. The CDN hosts and every redirect target are refused, so the key never leaves the API.
pub fn sgdb_may_send_key(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else { return false };
    u.scheme() == "https" && u.username().is_empty() && u.password().is_none() && matches!(u.port(), None | Some(443)) && u.host_str() == Some(crate::art_hosts::SGDB_API_HOST)
}

/// `{"success": true, "data": [...]}`: the rows, which may be none. `None` when the body is anything
/// else (not JSON, no `success: true`, `data` not an array), so a caller can tell "no games" from "not an answer".
fn sgdb_data(body: &str) -> Option<Vec<Value>> {
    let root = serde_json::from_str::<Value>(body).ok()?;
    if root.get("success").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    root.get("data").and_then(Value::as_array).cloned()
}

pub fn parse_sgdb_games(body: &str) -> Option<Vec<SgdbGame>> {
    Some(
        sgdb_data(body)?
            .iter()
            .filter_map(|g| {
                let year = g.get("release_date").and_then(Value::as_i64).and_then(|s| chrono::DateTime::from_timestamp(s, 0)).map(|t| i64::from(t.year()));
                Some(SgdbGame { id: g.get("id")?.as_u64()?, name: g.get("name")?.as_str().filter(|n| !n.is_empty())?.to_string(), year })
            })
            .collect(),
    )
}

/// One item from each list per turn, in list order, until every list is used up.
pub fn round_robin<T>(lists: Vec<Vec<T>>) -> Vec<T> {
    let mut iters: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    let mut out = Vec::new();
    loop {
        let before = out.len();
        for it in &mut iters {
            out.extend(it.next());
        }
        if out.len() == before {
            return out;
        }
    }
}

/// The games the SteamGridDB picker shows covers for, and whether that is one clear match (else the first `n` results).
pub fn sgdb_picker_games<'a>(name: &str, games: &'a [SgdbGame], n: usize) -> (bool, Vec<&'a SgdbGame>) {
    match match_sgdb(name, games) {
        Some(game) => (true, vec![game]),
        None => (false, games.iter().take(n).collect()),
    }
}

/// The one result that is clearly `name`, if any (the same strict rule as Lutris).
pub fn match_sgdb<'a>(name: &str, games: &'a [SgdbGame]) -> Option<&'a SgdbGame> {
    let names: Vec<&str> = games.iter().map(|g| g.name.as_str()).collect();
    crate::lutris_match::best_match(name, &names).map(|i| &games[i])
}

/// Covers that are taller than wide, not flagged adult or humour, on an allowed host, best score first
/// (the answer's own order breaks ties). `None` when the body is not a success answer.
pub fn parse_sgdb_grids(body: &str, ok: &dyn Fn(&str) -> bool) -> Option<Vec<SgdbGrid>> {
    let mut grids: Vec<SgdbGrid> = sgdb_data(body)?
        .iter()
        .filter(|g| g.get("nsfw").and_then(Value::as_bool) != Some(true) && g.get("humor").and_then(Value::as_bool) != Some(true))
        .filter(|g| matches!((g.get("width").and_then(Value::as_u64), g.get("height").and_then(Value::as_u64)), (Some(w), Some(h)) if h > w))
        .filter_map(|g| {
            let url = g.get("url").and_then(Value::as_str).filter(|u| ok(u))?.to_string();
            Some(SgdbGrid { id: g.get("id")?.as_u64()?, url, score: g.get("score").and_then(Value::as_i64).unwrap_or(0) })
        })
        .collect();
    grids.sort_by_key(|g| std::cmp::Reverse(g.score));
    Some(grids)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAMESDB: &str = r#"{"game":{"id":"gog_1","vertical_cover":{"url_format":"https://images.gog-statics.com/abc123_{formatter}.{ext}","formatters":["196","glx_vertical_cover"]}}}"#;

    #[test]
    fn a_bad_first_art_key_does_not_hide_a_good_second_one() {
        let body = r#"[{"slug":"a","name":"A","coverart":"https://evil.example/x.png","coverart_url":"https://lutris.net/media/a.png"}]"#;
        let ok = |u: &str| u.starts_with("https://lutris.net/");
        let games = parse_lutris_results("https://lutris.net", body, &ok).unwrap();
        assert_eq!(games[0].coverart.as_deref(), Some("https://lutris.net/media/a.png"));
    }

    #[test]
    fn gog_ids_must_be_digits() {
        assert_eq!(gog_product_id("1207658924"), Some("1207658924"));
        for bad in ["", "12a", "../1", "1 2", "12345678901234567"] {
            assert_eq!(gog_product_id(bad), None, "{bad}");
        }
        assert_eq!(gamesdb_url(GOG_GAMESDB, "5"), "https://gamesdb.gog.com/platforms/gog/external_releases/5");
        assert_eq!(gog_product_url(GOG_API, "5"), "https://api.gog.com/products/5");
    }

    #[test]
    fn the_vertical_cover_template_is_filled_in_best_size_first() {
        let urls = gog_vertical_candidates(GAMESDB, &is_allowed_art_url);
        assert_eq!(
            urls,
            [
                "https://images.gog-statics.com/abc123_glx_vertical_cover.jpg",
                "https://images.gog-statics.com/abc123_glx_vertical_cover.webp",
                "https://images.gog-statics.com/abc123.jpg",
            ]
        );
    }

    #[test]
    fn another_vertical_size_name_is_used_when_ours_is_not_offered() {
        let body = r#"{"vertical_cover":{"url_format":"//images.gog-statics.com/h_{formatter}.{ext}","formatters":["196","gog_vertical_cover_2x"]}}"#;
        assert_eq!(gog_vertical_candidates(body, &is_allowed_art_url)[0], "https://images.gog-statics.com/h_gog_vertical_cover_2x.jpg");
    }

    #[test]
    fn a_template_off_the_allow_list_or_missing_gives_nothing() {
        for body in [
            r#"{"game":{"vertical_cover":{"url_format":"https://evil.example/a_{formatter}.{ext}"}}}"#,
            r#"{"game":{"vertical_cover":{"url_format":"http://images.gog-statics.com/a_{formatter}.{ext}"}}}"#,
            r#"{"game":{"vertical_cover":{}}}"#,
            r#"{"game":null}"#,
            "[]",
            "<html>",
            "",
        ] {
            assert!(gog_vertical_candidates(body, &is_allowed_art_url).is_empty(), "{body}");
        }
    }

    #[test]
    fn the_background_is_read_from_the_product_images() {
        let ok = r#"{"id":1,"images":{"background":"//images-4.gog.com/bg123.jpg","logo":"//images-4.gog.com/l.png"}}"#;
        assert_eq!(gog_background(ok, &is_allowed_art_url).as_deref(), Some("https://images-4.gog.com/bg123.jpg"));
        assert_eq!(gog_background(r#"{"images":{"background":"//evil.example/x.jpg"}}"#, &is_allowed_art_url), None);
        assert_eq!(gog_background(r#"{"images":{}}"#, &is_allowed_art_url), None);
        assert_eq!(gog_background("nope", &is_allowed_art_url), None);
    }

    #[test]
    fn hashed_steam_art_comes_from_the_store_answer_and_only_for_that_game() {
        let body = r#"{"response":{"store_items":[{"assets":{"asset_url_format":"steam/apps/7/${FILENAME}?t=5","library_capsule":"aa11/library_capsule.jpg","header":"bb22/header.jpg"}}]}}"#;
        let got = steam_hashed_candidates("7", body, &is_allowed_art_url);
        assert_eq!(got, vec!["https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/7/aa11/library_capsule.jpg?t=5", "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/7/bb22/header.jpg?t=5"]);
        assert!(steam_hashed_candidates("8", body, &is_allowed_art_url).is_empty());
        let sneaky = body.replace("aa11/library_capsule.jpg", "../../x/y.jpg");
        assert_eq!(steam_hashed_candidates("7", &sneaky, &is_allowed_art_url).len(), 1);
        assert!(steam_hashed_candidates("7", "nope", &is_allowed_art_url).is_empty());
        assert!(steam_browse_url("12").unwrap().contains("%22appid%22%3A12%7D"));
        assert_eq!(steam_browse_url("1/2"), None);
    }

    #[test]
    fn the_search_address_encodes_the_name_and_refuses_junk() {
        let url = lutris_search_url(LUTRIS_ORIGIN, "Marvel's Spider-Man & co\n").unwrap();
        assert!(url.starts_with("https://lutris.net/api/games?search=Marvel"), "{url}");
        assert!(!url.contains(' ') && !url.contains('\n') && !url.contains("&%20co") && url.matches('?').count() == 1);
        assert_eq!(lutris_search_url(LUTRIS_ORIGIN, " "), None);
        assert_eq!(lutris_search_url(LUTRIS_ORIGIN, "?"), None);
        assert!(lutris_search_url(LUTRIS_ORIGIN, &"x".repeat(500)).unwrap().len() < 200);
    }

    const RESULTS: &str = r#"{"count":3,"next":null,"results":[
        {"id":1,"name":"Hades","slug":"hades","year":2020,"coverart":"https://lutris.net/media/games/coverart/hades.jpg","banner_url":"https://lutris.net/media/games/banners/hades.jpg","icon_url":"https://lutris.net/media/games/icon/hades.png"},
        {"id":2,"name":"Hades II","slug":"hades-ii","coverart":"//evil.example/x.jpg","banner_url":"/media/games/banners/hades-ii.jpg"},
        {"id":3,"name":"No art","slug":"no-art"},
        {"id":4,"slug":"nameless"}]}"#;

    #[test]
    fn lutris_results_keep_only_allowed_art_and_complete_entries() {
        let games = parse_lutris_results(LUTRIS_ORIGIN, RESULTS, &is_allowed_art_url).unwrap();
        assert_eq!(games.len(), 3);
        assert_eq!(games[0].coverart.as_deref(), Some("https://lutris.net/media/games/coverart/hades.jpg"));
        assert_eq!(games[0].year, Some(2020));
        assert_eq!((games[1].coverart.as_deref(), games[1].banner.as_deref()), (None, Some("https://lutris.net/media/games/banners/hades-ii.jpg")));
        assert!(!games[2].has_art());
        assert!(parse_lutris_results(LUTRIS_ORIGIN, "garbage", &is_allowed_art_url).is_none());
        assert!(parse_lutris_results(LUTRIS_ORIGIN, r#"{"detail":"nope"}"#, &is_allowed_art_url).is_none());
        assert_eq!(parse_lutris_results(LUTRIS_ORIGIN, r#"{"results":[]}"#, &is_allowed_art_url), Some(vec![]));
        assert_eq!(parse_lutris_results(LUTRIS_ORIGIN, "[]", &is_allowed_art_url), Some(vec![]));
        assert_eq!(parse_lutris_results(LUTRIS_ORIGIN, r#"[{"name":"A","slug":"a","coverart":"https://lutris.net/a.jpg"}]"#, &is_allowed_art_url).unwrap().len(), 1);
    }

    #[test]
    fn lutris_results_keep_their_genres_by_name() {
        let body = r#"[{"name":"Hades","slug":"hades","genres":[{"name":"Action","slug":"action"},{"name":" Indie "},"Roguelike",{"name":""},{"slug":"x"}]},{"name":"B","slug":"b","genres":"nope"}]"#;
        let games = parse_lutris_results(LUTRIS_ORIGIN, body, &is_allowed_art_url).unwrap();
        assert_eq!(games[0].genres, ["Action", "Indie", "Roguelike"]);
        assert!(games[1].genres.is_empty());
        let many = format!(r#"[{{"name":"C","slug":"c","genres":[{}]}}]"#, (0..30).map(|i| format!(r#"{{"name":"G{i}"}}"#)).collect::<Vec<_>>().join(","));
        assert_eq!(parse_lutris_results(LUTRIS_ORIGIN, &many, &is_allowed_art_url).unwrap()[0].genres.len(), MAX_GENRES);
    }

    #[test]
    fn only_json_objects_and_arrays_count_as_an_api_answer() {
        assert!(is_json_document("{}") && is_json_document(r#"{"a":1}"#) && is_json_document("[]"));
        assert!(!is_json_document("<html>portal</html>") && !is_json_document("") && !is_json_document("12") && !is_json_document("null"));
    }

    #[test]
    fn matching_and_the_picker_use_the_parsed_games() {
        let games = parse_lutris_results(LUTRIS_ORIGIN, RESULTS, &is_allowed_art_url).unwrap();
        assert_eq!(match_game("Hades", &games).map(|g| g.slug.as_str()), Some("hades"));
        assert!(match_game("No art", &games).is_none(), "a match without art is not a cover");
        assert!(match_game("Hades III", &games).is_none());
        let picked: Vec<&str> = picker_games(&games, 6).iter().map(|g| g.slug.as_str()).collect();
        assert_eq!(picked, ["hades", "hades-ii"]);
        assert_eq!(picker_games(&games, 1).len(), 1);
    }

    const SGDB_SEARCH: &str = r#"{"success":true,"data":[{"id":5254,"name":"Hades","types":["steam"],"verified":true},{"id":9,"name":"Hades II","release_date":1726012800}]}"#;
    const SGDB_GRIDS: &str = r#"{"success":true,"data":[
        {"id":1,"score":2,"width":600,"height":900,"nsfw":false,"humor":false,"url":"https://cdn2.steamgriddb.com/grid/a.png","thumb":"https://cdn2.steamgriddb.com/thumb/a.jpg"},
        {"id":2,"score":9,"width":600,"height":900,"nsfw":false,"humor":false,"url":"https://cdn2.steamgriddb.com/grid/b.png"},
        {"id":3,"score":50,"width":920,"height":430,"url":"https://cdn2.steamgriddb.com/grid/wide.png"},
        {"id":4,"score":60,"width":600,"height":900,"nsfw":true,"url":"https://cdn2.steamgriddb.com/grid/n.png"},
        {"id":5,"score":70,"width":600,"height":900,"humor":true,"url":"https://cdn2.steamgriddb.com/grid/h.png"},
        {"id":6,"score":80,"width":600,"height":900,"url":"https://evil.example/grid/e.png"},
        {"id":7,"score":1,"width":600,"height":900,"url":"http://cdn2.steamgriddb.com/grid/plain.png"}]}"#;

    #[test]
    fn a_steamgriddb_search_term_is_one_encoded_path_segment() {
        let url = sgdb_search_url(SGDB_ORIGIN, "Hades").unwrap();
        assert_eq!(url, "https://www.steamgriddb.com/api/v2/search/autocomplete/Hades");
        let sneaky = sgdb_search_url(SGDB_ORIGIN, "a/../../b?x=1#y").unwrap();
        assert!(sneaky.starts_with("https://www.steamgriddb.com/api/v2/search/autocomplete/"));
        assert_eq!(sneaky.matches('/').count(), 7, "{sneaky}");
        assert!(!sneaky.contains('?') && !sneaky.contains('#'));
        assert_eq!(sgdb_search_url(SGDB_ORIGIN, " ! "), None);
        assert_eq!(sgdb_search_url(SGDB_ORIGIN, ""), None);
        assert_eq!(sgdb_grids_url(SGDB_ORIGIN, 5254), "https://www.steamgriddb.com/api/v2/grids/game/5254?dimensions=600x900&types=static&nsfw=false&humor=false");
    }

    #[test]
    fn the_key_goes_to_the_api_host_and_nowhere_else() {
        assert!(sgdb_may_send_key("https://www.steamgriddb.com/api/v2/grids/game/1"));
        for bad in [
            "https://cdn2.steamgriddb.com/grid/a.png",
            "http://www.steamgriddb.com/api/v2/x",
            "https://www.steamgriddb.com.evil.example/api",
            "https://evil.example@www.steamgriddb.com/api",
            "https://user:pw@www.steamgriddb.com/api",
            "https://www.steamgriddb.com:8443/api",
            "https://steamgriddb.com/api",
            "https://lutris.net/api",
            "",
        ] {
            assert!(!sgdb_may_send_key(bad), "{bad}");
        }
    }

    #[test]
    fn a_game_is_matched_only_when_clearly_the_one_asked_for() {
        let games = parse_sgdb_games(SGDB_SEARCH).unwrap();
        assert_eq!(games.len(), 2);
        assert_eq!(match_sgdb("Hades", &games).map(|g| g.id), Some(5254));
        assert_eq!(match_sgdb("Hades II", &games).map(|g| g.id), Some(9));
        assert_eq!(match_sgdb("Celeste", &games), None);
        assert_eq!((games[0].year, games[1].year), (None, Some(2024)));
    }

    #[test]
    fn the_picker_uses_the_clear_match_alone_else_the_first_few_results() {
        let game = |id: u64, name: &str| SgdbGame { id, name: name.to_string(), year: None };
        let games = vec![game(8, "Hades II"), game(7, "Hades"), game(6, "Hades Classic"), game(5, "Hades Deluxe")];
        let ids = |name: &str, games: &[SgdbGame]| {
            let (clear, picked) = sgdb_picker_games(name, games, 3);
            (clear, picked.iter().map(|g| g.id).collect::<Vec<_>>())
        };
        assert_eq!(ids("Hades", &games), (true, vec![7]));
        assert_eq!(ids("Hadez", &games), (false, vec![8, 7, 6]));
        assert_eq!(ids("Hades", &[]), (false, vec![]));
        let twins = vec![game(1, "Hades"), game(2, "Hades")];
        assert_eq!(ids("Hades", &twins), (false, vec![1, 2]));
    }

    #[test]
    fn round_robin_takes_one_from_each_list_per_turn_until_all_are_used_up() {
        assert_eq!(round_robin(vec![vec![1, 2, 3], vec![10], vec![20, 21]]), [1, 10, 20, 2, 21, 3]);
        assert_eq!(round_robin(vec![vec![], vec!['a', 'b']]), ['a', 'b']);
        assert_eq!(round_robin::<u8>(vec![]), Vec::<u8>::new());
        assert_eq!(round_robin(vec![Vec::<u8>::new(), vec![]]), Vec::<u8>::new());
    }

    #[test]
    fn only_a_success_answer_with_an_array_is_a_list_and_an_empty_array_is_an_empty_list() {
        for body in [r#"{"success":false,"errors":["Unauthorized"]}"#, r#"{"success":true}"#, r#"{"success":true,"data":"x"}"#, r#"{"data":[]}"#, "[]", "<html>", ""] {
            assert_eq!(parse_sgdb_games(body), None, "{body}");
            assert_eq!(parse_sgdb_grids(body, &is_allowed_art_url), None, "{body}");
        }
        let empty = r#"{"success":true,"data":[]}"#;
        assert_eq!(parse_sgdb_games(empty), Some(Vec::new()));
        assert_eq!(parse_sgdb_grids(empty, &is_allowed_art_url), Some(Vec::new()));
        let odd = r#"{"success":true,"data":[{"id":"x","name":"A"},{"id":1,"name":""},{"id":2},7,null]}"#;
        assert_eq!(parse_sgdb_games(odd), Some(Vec::new()));
    }

    #[test]
    fn equal_scores_keep_the_answers_order_and_a_missing_score_counts_as_zero() {
        let body = r#"{"success":true,"data":[
            {"id":1,"width":600,"height":900,"url":"https://cdn2.steamgriddb.com/grid/a.png"},
            {"id":2,"score":0,"width":600,"height":900,"url":"https://cdn2.steamgriddb.com/grid/b.png"},
            {"id":3,"score":5,"width":600,"height":900,"url":"https://cdn2.steamgriddb.com/grid/c.png"},
            {"id":4,"score":5,"width":600,"height":900,"url":"https://cdn2.steamgriddb.com/grid/d.png"}]}"#;
        let grids = parse_sgdb_grids(body, &is_allowed_art_url).unwrap();
        assert_eq!(grids.iter().map(|g| g.id).collect::<Vec<_>>(), [3, 4, 1, 2]);
        assert_eq!(grids[2].score, 0);
    }

    #[test]
    fn grids_are_tall_safe_on_the_allow_list_and_best_score_first() {
        let grids = parse_sgdb_grids(SGDB_GRIDS, &is_allowed_art_url).unwrap();
        assert_eq!(grids.iter().map(|g| g.id).collect::<Vec<_>>(), [2, 1]);
    }
}
