//! Getting one game's art from one source: the Steam CDN, GOG's GamesDB and product API,
//! Lutris.net's public database, or SteamGridDB (with the person's own key). Each function makes a few requests through a `Fetcher` (so tests
//! use the stub server) and answers with a checked picture, nothing found, or "try again later".
//! Addresses and response shapes live in `moth_core::art_sources`; nothing here logs an address.

use std::time::Duration;

use moth_core::art_hosts::is_allowed_art_url;
use moth_core::art_image::{accept_download, MAX_ART_BYTES};
use moth_core::art_sources::{self, LutrisGame, SgdbGame, SgdbGrid};
use moth_core::covers::steam_cover_urls;

use crate::art_net::{Fetcher, Reply, Want};

/// Where the sources live. Production values by default; tests point them at the stub server.
#[derive(Clone)]
pub struct Endpoints {
    pub gamesdb: String,
    pub gog_api: String,
    pub lutris: String,
    pub sgdb: String,
    /// Tests only: the stub server's origin also counts as an allowed address.
    extra_origin: Option<String>,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints { gamesdb: art_sources::GOG_GAMESDB.into(), gog_api: art_sources::GOG_API.into(), lutris: art_sources::LUTRIS_ORIGIN.into(), sgdb: art_sources::SGDB_ORIGIN.into(), extra_origin: None }
    }
}

impl Endpoints {
    #[cfg(test)]
    pub fn for_stub(origin: &str) -> Endpoints {
        Endpoints { gamesdb: format!("{origin}/gamesdb"), gog_api: format!("{origin}/api"), lutris: origin.to_string(), sgdb: origin.to_string(), extra_origin: Some(origin.to_string()) }
    }

    /// The allow-list every address a response names must pass before it is requested.
    pub fn allows(&self, url: &str) -> bool {
        is_allowed_art_url(url) || self.extra_origin.as_deref().is_some_and(|o| url.starts_with(&format!("{o}/")))
    }
}

/// A picture that passed the checks, ready to store.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub bytes: Vec<u8>,
    pub ext: &'static str,
    pub wide: bool,
}

#[derive(Debug, PartialEq)]
pub enum Net<T> {
    Got(T),
    Nothing,
    Transient,
}

pub type Stop<'a> = &'a (dyn Fn() -> bool + Sync);

pub fn get_image(fetcher: &dyn Fetcher, url: &str) -> Net<Found> {
    match fetcher.get(url, Want::Image) {
        Reply::Transient => Net::Transient,
        Reply::NotFound | Reply::Declined | Reply::Unusable => Net::Nothing,
        Reply::Body(bytes) => match accept_download(&bytes) {
            Some(d) if bytes.len() <= MAX_ART_BYTES => Net::Got(Found { bytes, ext: d.ext, wide: d.wide }),
            _ => Net::Nothing,
        },
    }
}

fn get_text(fetcher: &dyn Fetcher, url: &str, gone: Net<String>) -> Net<String> {
    get_parsed_with(fetcher, url, Want::Json, Net::Nothing, gone, |b| art_sources::is_json_document(b).then(|| b.to_owned()))
}

/// The tall Steam cover, then the wide header some old titles have instead; for newer games, whose art sits at
/// hashed addresses, the ones Steam's store API names.
pub fn steam_art(fetcher: &dyn Fetcher, steam_id: &str, stop: Stop) -> Net<Found> {
    match first_image(fetcher, steam_cover_urls(steam_id).iter().map(String::as_str), stop) {
        Net::Nothing => {}
        other => return other,
    }
    let Some(browse) = art_sources::steam_browse_url(steam_id) else { return Net::Nothing };
    if stop() {
        return Net::Transient;
    }
    let body = match get_text(fetcher, &browse, Net::Transient) {
        Net::Got(body) => body,
        other => return remap(other),
    };
    let urls = art_sources::steam_hashed_candidates(steam_id, &body, &is_allowed_art_url);
    first_image(fetcher, urls.iter().map(String::as_str), stop)
}

fn first_image<'a>(fetcher: &dyn Fetcher, urls: impl Iterator<Item = &'a str>, stop: Stop) -> Net<Found> {
    for url in urls {
        if stop() {
            return Net::Transient;
        }
        match get_image(fetcher, url) {
            Net::Transient => return Net::Transient,
            Net::Nothing => continue,
            Net::Got(found) => return Net::Got(found),
        }
    }
    Net::Nothing
}

/// First the GamesDB's tall cover (best size first), then the product API's background as a banner.
pub fn gog_art(fetcher: &dyn Fetcher, ep: &Endpoints, product_id: &str, pace: Duration, stop: Stop) -> Net<Found> {
    let Some(id) = art_sources::gog_product_id(product_id) else { return Net::Nothing };
    match gog_gamesdb_cover(fetcher, ep, id, pace, stop) {
        Net::Nothing => {}
        other => return other,
    }
    std::thread::sleep(pace);
    if stop() {
        return Net::Transient;
    }
    let product = match get_text(fetcher, &art_sources::gog_product_url(&ep.gog_api, id), Net::Nothing) {
        Net::Got(body) => body,
        Net::Transient => return Net::Transient,
        Net::Nothing => return Net::Nothing,
    };
    let Some(background) = art_sources::gog_background(&product, &|u| ep.allows(u)) else { return Net::Nothing };
    std::thread::sleep(pace);
    if stop() {
        return Net::Transient;
    }
    match get_image(fetcher, &background) {
        Net::Got(found) => Net::Got(Found { wide: true, ..found }),
        other => other,
    }
}

fn gog_gamesdb_cover(fetcher: &dyn Fetcher, ep: &Endpoints, id: &str, pace: Duration, stop: Stop) -> Net<Found> {
    let body = match get_text(fetcher, &art_sources::gamesdb_url(&ep.gamesdb, id), Net::Nothing) {
        Net::Got(body) => body,
        other => return remap(other),
    };
    for url in art_sources::gog_vertical_candidates(&body, &|u| ep.allows(u)) {
        std::thread::sleep(pace);
        if stop() {
            return Net::Transient;
        }
        match get_image(fetcher, &url) {
            Net::Got(found) if !found.wide => return Net::Got(found),
            Net::Transient => return Net::Transient,
            _ => {}
        }
    }
    Net::Nothing
}

fn remap(net: Net<String>) -> Net<Found> {
    match net {
        Net::Got(_) | Net::Nothing => Net::Nothing,
        Net::Transient => Net::Transient,
    }
}

/// The games Lutris.net lists for `name`, in its own order.
pub fn lutris_search(fetcher: &dyn Fetcher, ep: &Endpoints, name: &str) -> Net<Vec<LutrisGame>> {
    let Some(url) = art_sources::lutris_search_url(&ep.lutris, name) else { return Net::Nothing };
    get_parsed_with(fetcher, &url, Want::Json, Net::Nothing, Net::Transient, |b| art_sources::parse_lutris_results(&ep.lutris, b, &|u| ep.allows(u)))
}

/// The cover (else the banner) of the one Lutris.net game that is clearly `name`, and the genres the
/// matched game's entry in the same answer lists (empty when no game matched): the fallback genres for a game the GamesDB has no record of (`game_tags::remember_lutris`).
pub fn lutris_art_and_genres(fetcher: &dyn Fetcher, ep: &Endpoints, name: &str, pace: Duration, stop: Stop) -> (Net<Found>, Vec<String>) {
    let games = match lutris_search(fetcher, ep, name) {
        Net::Got(games) => games,
        Net::Nothing => return (Net::Nothing, vec![]),
        Net::Transient => return (Net::Transient, vec![]),
    };
    let Some(game) = art_sources::match_game(name, &games) else { return (Net::Nothing, vec![]) };
    let genres = game.genres.clone();
    for url in [game.coverart.as_deref(), game.banner.as_deref()].into_iter().flatten() {
        std::thread::sleep(pace);
        if stop() {
            return (Net::Transient, genres);
        }
        match get_image(fetcher, url) {
            Net::Got(found) => return (Net::Got(found), genres),
            Net::Transient => return (Net::Transient, genres),
            Net::Nothing => {}
        }
    }
    (Net::Nothing, genres)
}

/// The games SteamGridDB lists for `name`. The key goes because this call asks for `Want::ApiJson` (see `key_goes_to` in art_net.rs); the envelope rule is in `parse_sgdb_games`.
pub fn sgdb_search(fetcher: &dyn Fetcher, ep: &Endpoints, name: &str) -> Net<Vec<SgdbGame>> {
    let Some(url) = art_sources::sgdb_search_url(&ep.sgdb, name) else { return Net::Nothing };
    get_parsed_with(fetcher, &url, Want::ApiJson, Net::Nothing, Net::Nothing, art_sources::parse_sgdb_games)
}

/// 404/410 and Declined (400/414/422) are nothing there unless the caller says otherwise: `gone` is the answer to a 404/410 and `declined` to a Declined reply. A fixed API route (Steam's store browse, Lutris.net's search) passes `Net::Transient` for `gone`, since a retired route would otherwise read as "no art" for every game. Transient/Unusable, a non-UTF-8 body or a body `parse` rejects are try again later; `want` is passed through.
fn get_parsed_with<T>(fetcher: &dyn Fetcher, url: &str, want: Want, declined: Net<T>, gone: Net<T>, parse: impl FnOnce(&str) -> Option<T>) -> Net<T> {
    match fetcher.get(url, want) {
        Reply::Transient | Reply::Unusable => Net::Transient,
        Reply::NotFound => gone,
        Reply::Declined => declined,
        Reply::Body(bytes) => std::str::from_utf8(&bytes).ok().and_then(parse).map_or(Net::Transient, Net::Got),
    }
}

/// The tall covers SteamGridDB has for one game id, best score first.
pub fn sgdb_grids(fetcher: &dyn Fetcher, ep: &Endpoints, game_id: u64) -> Net<Vec<SgdbGrid>> {
    get_parsed_with(fetcher, &art_sources::sgdb_grids_url(&ep.sgdb, game_id), Want::ApiJson, Net::Transient, Net::Nothing, |body| art_sources::parse_sgdb_grids(body, &|u| ep.allows(u)))
}

/// SteamGridDB tries the best covers of the one game that is clearly `name`, at most this many.
const SGDB_TRIES: usize = 3;

/// The result, and whether the grids call was reached (true once a game matched and no stop came before it).
/// The bool only matters for `Net::Nothing`: false there means the search answered with no clear match, so the game is Unmatched.
pub fn sgdb_lookup(fetcher: &dyn Fetcher, ep: &Endpoints, name: &str, pace: Duration, stop: Stop) -> (Net<Found>, bool) {
    let games = match sgdb_search(fetcher, ep, name) {
        Net::Got(games) => games,
        Net::Nothing => return (Net::Nothing, false),
        Net::Transient => return (Net::Transient, false),
    };
    let Some(game) = art_sources::match_sgdb(name, &games) else { return (Net::Nothing, false) };
    std::thread::sleep(pace);
    if stop() {
        return (Net::Transient, false);
    }
    (sgdb_grid_art(fetcher, ep, game.id, pace, stop), true)
}

fn sgdb_grid_art(fetcher: &dyn Fetcher, ep: &Endpoints, game_id: u64, pace: Duration, stop: Stop) -> Net<Found> {
    let grids = match sgdb_grids(fetcher, ep, game_id) {
        Net::Got(grids) => grids,
        Net::Nothing => return Net::Nothing,
        Net::Transient => return Net::Transient,
    };
    for grid in grids.iter().take(SGDB_TRIES) {
        std::thread::sleep(pace);
        if stop() {
            return Net::Transient;
        }
        match get_image(fetcher, &grid.url) {
            Net::Got(found) if !found.wide => return Net::Got(found),
            Net::Transient => return Net::Transient,
            _ => {}
        }
    }
    Net::Nothing
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art_net::HttpFetcher;
    use crate::stub_http::{serve_raw, Answer, Stub};
    use moth_core::art_image::samples::{jpeg, png};
    use std::sync::{Arc, Mutex};

    fn no_stop() -> impl Fn() -> bool + Sync {
        || false
    }

    /// A stub whose answers may name its own address (known only after it binds).
    fn serve_origin(answer: impl Fn(&str, &str) -> Answer + Send + Sync + 'static) -> Stub {
        let origin = Arc::new(Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| answer(&seen.lock().map(|o| o.clone()).unwrap_or_default(), t));
        if let Ok(mut o) = origin.lock() {
            *o = stub.base.clone();
        }
        stub
    }

    fn gog_stub(cover_ok: bool) -> Stub {
        serve_origin(move |origin, t| match t {
            t if t.starts_with("/gamesdb/") => Answer::json(&format!(r#"{{"game":{{"vertical_cover":{{"url_format":"{origin}/img/abc_{{formatter}}.{{ext}}"}}}}}}"#)),
            t if t.starts_with("/img/abc_glx_vertical_cover.jpg") && cover_ok => Answer::image(jpeg(600, 900)),
            "/img/abc.jpg" if cover_ok => Answer::image(jpeg(1200, 1800)),
            t if t.starts_with("/api/products/") => Answer::json(&format!(r#"{{"images":{{"background":"{origin}/img/bg.jpg"}}}}"#)),
            "/img/bg.jpg" => Answer::image(jpeg(1600, 800)),
            _ => Answer::status(404),
        })
    }

    fn run_gog(stub: &Stub, id: &str) -> Net<Found> {
        gog_art(&HttpFetcher::for_stub(&stub.base), &Endpoints::for_stub(&stub.base), id, Duration::ZERO, &no_stop())
    }

    #[test]
    fn gog_uses_the_gamesdb_cover_first() {
        let stub = gog_stub(true);
        assert_eq!(run_gog(&stub, "1207658924"), Net::Got(Found { bytes: jpeg(600, 900), ext: "jpg", wide: false }));
        assert_eq!(stub.count("/api/products"), 0, "the product API is only the fallback");
        assert_eq!(stub.count("/gamesdb/platforms/gog/external_releases/1207658924"), 1);
    }

    #[test]
    fn gog_falls_back_through_the_other_cover_sizes_then_to_the_background_banner() {
        let stub = gog_stub(false);
        assert_eq!(run_gog(&stub, "5"), Net::Got(Found { bytes: jpeg(1600, 800), ext: "jpg", wide: true }));
        assert_eq!(stub.count("/img/abc_glx_vertical_cover"), 2, "jpg then webp");
        assert_eq!(stub.count("/img/abc.jpg"), 1, "then the original");
        assert_eq!(stub.count("/api/products/5"), 1);
    }

    #[test]
    fn gog_gives_up_cleanly_when_neither_endpoint_has_art_or_the_id_is_odd() {
        let stub = serve_raw(|_| Answer::status(404));
        assert_eq!(run_gog(&stub, "5"), Net::Nothing);
        assert_eq!(run_gog(&stub, "../5"), Net::Nothing);
        assert_eq!(stub.count("../"), 0);
    }

    #[test]
    fn a_failing_gamesdb_is_transient_not_a_reason_to_hit_the_product_api() {
        let stub = serve_raw(|_| Answer::status(503));
        assert_eq!(run_gog(&stub, "5"), Net::Transient);
        assert_eq!(stub.count("/api/products"), 0);
    }

    #[test]
    fn gog_never_requests_an_address_off_the_allow_list() {
        let stub = serve_raw(|t| {
            if t.starts_with("/gamesdb/") {
                return Answer::json(r#"{"game":{"vertical_cover":{"url_format":"https://evil.example/{formatter}.{ext}"}}}"#);
            }
            Answer::status(404)
        });
        assert_eq!(run_gog(&stub, "5"), Net::Nothing);
        assert_eq!(stub.requests().len(), 2, "gamesdb, then the product API; the foreign address was never requested");
    }

    fn lutris_stub(results: &'static str) -> Stub {
        serve_origin(move |origin, t| {
            if t.starts_with("/api/games") {
                return Answer::json(&results.replace("{origin}", origin));
            }
            match t {
                "/media/cover.jpg" => Answer::image(png(600, 900)),
                "/media/banner.jpg" => Answer::image(jpeg(940, 400)),
                _ => Answer::status(404),
            }
        })
    }

    fn run_lutris(stub: &Stub, name: &str) -> Net<Found> {
        lutris_art_and_genres(&HttpFetcher::for_stub(&stub.base), &Endpoints::for_stub(&stub.base), name, Duration::ZERO, &no_stop()).0
    }

    const ZZZ: &str = r#"{"results":[{"name":"Zenless Zone Zero","slug":"zzz","year":2024,"coverart":"{origin}/media/cover.jpg","banner_url":"{origin}/media/banner.jpg"}]}"#;
    const BANNER_ONLY: &str = r#"{"results":[{"name":"Soulframe","slug":"soulframe","banner_url":"{origin}/media/banner.jpg"}]}"#;

    #[test]
    fn lutris_finds_the_cover_of_a_clear_match() {
        let stub = lutris_stub(ZZZ);
        assert_eq!(run_lutris(&stub, "Zenless Zone Zero"), Net::Got(Found { bytes: png(600, 900), ext: "png", wide: false }));
        assert!(stub.requests()[0].starts_with("/api/games?search=Zenless"), "{:?}", stub.requests());
        assert_eq!(stub.count("/media/banner.jpg"), 0);
    }

    #[test]
    fn lutris_uses_the_banner_when_there_is_no_cover_and_marks_it_wide() {
        let stub = lutris_stub(BANNER_ONLY);
        assert_eq!(run_lutris(&stub, "Soulframe"), Net::Got(Found { bytes: jpeg(940, 400), ext: "jpg", wide: true }));
    }

    #[test]
    fn lutris_falls_to_the_banner_when_the_cover_file_is_gone() {
        let stub = serve_origin(|origin, t| match t {
            t if t.starts_with("/api/games") => Answer::json(&ZZZ.replace("{origin}", origin)),
            "/media/banner.jpg" => Answer::image(jpeg(940, 400)),
            _ => Answer::status(404),
        });
        assert!(matches!(run_lutris(&stub, "Zenless Zone Zero"), Net::Got(Found { wide: true, .. })));
    }

    #[test]
    fn lutris_does_not_guess_when_the_match_is_wrong_or_ambiguous() {
        const WRONG: [&str; 3] = [
            r#"{"results":[{"name":"Zenless Zone Zero 2","slug":"a","coverart":"{origin}/media/cover.jpg"}]}"#,
            r#"{"results":[{"name":"Something Else","slug":"a","coverart":"{origin}/media/cover.jpg"}]}"#,
            r#"{"results":[{"name":"Zenless Zone Zero","slug":"a","coverart":"{origin}/media/cover.jpg"},{"name":"Zenless Zone Zero","slug":"b","coverart":"{origin}/media/cover.jpg"}]}"#,
        ];
        for body in WRONG {
            let stub = lutris_stub(body);
            assert_eq!(run_lutris(&stub, "Zenless Zone Zero"), Net::Nothing, "{body}");
            assert_eq!(stub.requests().len(), 1, "no image was requested");
        }
    }

    #[test]
    fn lutris_ignores_art_hosted_somewhere_else() {
        let stub = lutris_stub(r#"{"results":[{"name":"Zenless Zone Zero","slug":"a","coverart":"https://evil.example/c.jpg"}]}"#);
        assert_eq!(run_lutris(&stub, "Zenless Zone Zero"), Net::Nothing);
        assert_eq!(stub.requests().len(), 1);
    }

    #[test]
    fn odd_images_and_wrong_content_are_never_returned() {
        let stub = serve_raw(|t| match t {
            "/html" => Answer::image(b"<html>sorry</html>".to_vec()),
            "/tiny" => Answer::image(png(10, 10)),
            "/missing" => Answer::status(404),
            "/refused" => Answer::status(403),
            "/busy" => Answer::status(503),
            _ => Answer::image(jpeg(600, 900)),
        });
        let net = HttpFetcher::for_stub(&stub.base);
        let get = |p: &str| get_image(&net, &format!("{}{p}", stub.base));
        assert_eq!(get("/html"), Net::Nothing);
        assert_eq!(get("/tiny"), Net::Nothing);
        assert_eq!(get("/missing"), Net::Nothing);
        assert_eq!(get("/refused"), Net::Nothing);
        assert_eq!(get("/busy"), Net::Transient);
        assert!(matches!(get("/fine"), Net::Got(_)));
    }

    fn sgdb_art(fetcher: &dyn Fetcher, ep: &Endpoints, name: &str, pace: Duration, stop: Stop) -> Net<Found> {
        sgdb_lookup(fetcher, ep, name, pace, stop).0
    }

    fn sgdb_stub(games: &'static str) -> Stub {
        serve_origin(move |origin, t| match t {
            t if t.starts_with("/api/v2/search/autocomplete/") => Answer::json(games),
            t if t.starts_with("/api/v2/grids/game/") => Answer::json(&format!(
                r#"{{"success":true,"data":[{{"id":1,"url":"{origin}/grid/low.png","width":600,"height":900,"score":1}},{{"id":2,"url":"{origin}/grid/top.png","width":600,"height":900,"score":9}}]}}"#
            )),
            "/grid/top.png" => Answer::image(png(600, 900)),
            "/grid/low.png" => Answer::image(png(600, 900)),
            _ => Answer::status(404),
        })
    }

    fn run_sgdb(stub: &Stub, name: &str) -> Net<Found> {
        sgdb_art(&HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into())), &Endpoints::for_stub(&stub.base), name, Duration::ZERO, &no_stop())
    }

    const SGDB_ZZZ: &str = r#"{"success":true,"data":[{"id":7,"name":"Zenless Zone Zero"}]}"#;

    #[test]
    fn sgdb_takes_the_best_scored_cover_of_a_clear_match() {
        let stub = sgdb_stub(SGDB_ZZZ);
        assert_eq!(run_sgdb(&stub, "Zenless Zone Zero"), Net::Got(Found { bytes: png(600, 900), ext: "png", wide: false }));
        assert_eq!(stub.count("/grid/top.png"), 1);
        assert_eq!(stub.count("/grid/low.png"), 0);
    }

    #[test]
    fn sgdb_does_not_guess_when_the_match_is_wrong_or_the_list_is_empty() {
        for body in [r#"{"success":true,"data":[{"id":7,"name":"Something Else Entirely"}]}"#, r#"{"success":true,"data":[]}"#] {
            let stub = sgdb_stub(body);
            assert_eq!(run_sgdb(&stub, "Zenless Zone Zero"), Net::Nothing, "{body}");
            assert_eq!(stub.count("/api/v2/grids"), 0, "{body}");
        }
    }

    #[test]
    fn sgdb_skips_a_grid_declared_tall_that_downloads_wide() {
        let stub = serve_origin(|origin, t| match t {
            t if t.starts_with("/api/v2/search/autocomplete/") => Answer::json(SGDB_ZZZ),
            t if t.starts_with("/api/v2/grids/game/") => Answer::json(&format!(
                r#"{{"success":true,"data":[{{"id":1,"url":"{origin}/grid/liar.png","width":600,"height":900,"score":9}},{{"id":2,"url":"{origin}/grid/true.png","width":600,"height":900,"score":1}}]}}"#
            )),
            "/grid/liar.png" => Answer::image(png(920, 430)),
            "/grid/true.png" => Answer::image(png(600, 900)),
            _ => Answer::status(404),
        });
        assert_eq!(run_sgdb(&stub, "Zenless Zone Zero"), Net::Got(Found { bytes: png(600, 900), ext: "png", wide: false }));
        assert_eq!(stub.count("/grid/liar.png"), 1);
        assert_eq!(stub.count("/grid/true.png"), 1);
    }

    #[test]
    fn gog_gamesdb_cover_that_serves_a_wide_picture_is_not_returned() {
        let stub = serve_origin(|origin, t| match t {
            t if t.starts_with("/gamesdb/") => Answer::json(&format!(r#"{{"game":{{"vertical_cover":{{"url_format":"{origin}/img/abc_{{formatter}}.{{ext}}"}}}}}}"#)),
            t if t.starts_with("/img/") => Answer::image(jpeg(1600, 800)),
            _ => Answer::status(404),
        });
        let found = gog_gamesdb_cover(&HttpFetcher::for_stub(&stub.base), &Endpoints::for_stub(&stub.base), "1", Duration::ZERO, &no_stop());
        assert_eq!(found, Net::Nothing);
        assert!(stub.count("/img/") >= 1);
    }

    fn sgdb_net(stub: &Stub) -> HttpFetcher {
        HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()))
    }

    #[test]
    fn sgdb_says_try_later_unless_the_answer_is_a_success_with_a_list() {
        let json = |body: &'static str| serve_raw(move |_| Answer::json(body));
        for body in [r#"{"success":false,"errors":["Unauthorized"]}"#, r#"{"data":[]}"#, r#"{"success":true}"#, r#"{"success":true,"data":"x"}"#, "[]", "not json", "<html>"] {
            let stub = json(body);
            let ep = Endpoints::for_stub(&stub.base);
            assert_eq!(sgdb_search(&sgdb_net(&stub), &ep, "Zenless Zone Zero"), Net::Transient, "{body}");
            assert_eq!(sgdb_grids(&sgdb_net(&stub), &ep, 7), Net::Transient, "{body}");
        }
        let non_utf8 = serve_raw(|_| Answer { content_type: "application/json", ..Answer::image(vec![0xff, 0xfe, 0x00]) });
        let ep = Endpoints::for_stub(&non_utf8.base);
        assert_eq!(sgdb_search(&sgdb_net(&non_utf8), &ep, "Zenless Zone Zero"), Net::Transient);
        let empty = json(r#"{"success":true,"data":[]}"#);
        let ep = Endpoints::for_stub(&empty.base);
        assert_eq!(sgdb_search(&sgdb_net(&empty), &ep, "Zenless Zone Zero"), Net::Got(Vec::new()));
        assert_eq!(sgdb_grids(&sgdb_net(&empty), &ep, 7), Net::Got(Vec::new()));
        let bad_grids = serve_origin(|_, t| if t.starts_with("/api/v2/search/") { Answer::json(SGDB_ZZZ) } else { Answer::json(r#"{"success":false}"#) });
        assert_eq!(run_sgdb(&bad_grids, "Zenless Zone Zero"), Net::Transient);
    }

    #[test]
    fn sgdb_search_treats_a_per_game_refusal_as_nothing_and_grids_as_try_later() {
        for (status, nothing) in [(404u16, true), (410, true), (400, true), (414, true), (422, true), (405, false), (451, false), (402, false), (401, false), (403, false), (408, false), (429, false), (500, false), (503, false)] {
            let stub = serve_raw(move |_| Answer::status(status));
            let ep = Endpoints::for_stub(&stub.base);
            let (search, grids) = (sgdb_search(&sgdb_net(&stub), &ep, "Zenless Zone Zero"), sgdb_grids(&sgdb_net(&stub), &ep, 7));
            assert_eq!((matches!(search, Net::Nothing), matches!(search, Net::Transient)), (nothing, !nothing), "{status}");
            let grids_nothing = nothing && !matches!(status, 400 | 414 | 422);
            assert_eq!((matches!(grids, Net::Nothing), matches!(grids, Net::Transient)), (grids_nothing, !grids_nothing), "{status}");
        }
    }

    #[test]
    fn sgdb_oversize_wrong_type_and_off_list_redirects_are_try_later() {
        let big = serve_raw(|_| Answer::json(&format!(r#"{{"success":true,"data":[],"pad":"{}"}}"#, "x".repeat(2 * 1024 * 1024))));
        assert_eq!(sgdb_search(&sgdb_net(&big), &Endpoints::for_stub(&big.base), "Zenless Zone Zero"), Net::Transient);
        let html = serve_raw(|_| Answer { content_type: "text/html", ..Answer::image(b"<html>sign in</html>".to_vec()) });
        assert_eq!(sgdb_search(&sgdb_net(&html), &Endpoints::for_stub(&html.base), "Zenless Zone Zero"), Net::Transient);
        let away = serve_raw(|_| Answer::redirect("http://127.0.0.2:9/elsewhere"));
        assert_eq!(sgdb_grids(&sgdb_net(&away), &Endpoints::for_stub(&away.base), 7), Net::Transient);
        assert_eq!(away.requests().len(), 1);
    }

    #[test]
    fn sgdb_ignores_covers_hosted_somewhere_else() {
        let stub = serve_origin(|_, t| match t {
            t if t.starts_with("/api/v2/search/") => Answer::json(SGDB_ZZZ),
            t if t.starts_with("/api/v2/grids/") => Answer::json(r#"{"success":true,"data":[{"id":1,"url":"https://evil.example/a.png","width":600,"height":900,"score":1}]}"#),
            _ => Answer::status(404),
        });
        assert_eq!(run_sgdb(&stub, "Zenless Zone Zero"), Net::Nothing);
    }

    #[test]
    fn the_sgdb_key_goes_only_to_the_api_host() {
        let net = HttpFetcher::new().with_sgdb_key(Some("k".into()));
        assert!(net.key_goes_to("https://www.steamgriddb.com/api/v2/search/autocomplete/x"));
        assert!(!net.key_goes_to("https://cdn2.steamgriddb.com/grid/a.png"));
        assert!(!net.key_goes_to("http://www.steamgriddb.com/api/v2/x"));
        assert!(!net.key_goes_to("https://evil.example/api/v2/x"));
    }

    fn has_bearer(head: &str) -> bool {
        head.to_lowercase().contains("authorization: bearer k")
    }

    #[test]
    fn the_key_rides_on_the_two_api_calls_and_not_on_the_cover_download() {
        let stub = sgdb_stub(SGDB_ZZZ);
        assert!(matches!(run_sgdb(&stub, "Zenless Zone Zero"), Net::Got(_)));
        let heads = stub.heads();
        let line = |h: &String| h.lines().next().unwrap_or("").to_string();
        assert_eq!(heads.len(), 3, "search, grids, image");
        for h in &heads {
            assert_eq!(has_bearer(h), line(h).contains("/api/v2/"), "{}", line(h));
        }
    }

    #[test]
    fn an_answer_that_names_an_api_address_as_a_cover_never_gets_the_key() {
        let lutris = lutris_stub(r#"{"results":[{"name":"Zenless Zone Zero","slug":"a","coverart":"{origin}/api/v2/grids/game/1"}]}"#);
        let net = HttpFetcher::for_stub(&lutris.base).with_sgdb_key(Some("k".into()));
        let _ = lutris_art_and_genres(&net, &Endpoints::for_stub(&lutris.base), "Zenless Zone Zero", Duration::ZERO, &no_stop()).0;
        let heads = lutris.heads();
        assert_eq!(heads.len(), 2, "the search, then the named address: {heads:?}");
        assert!(heads.iter().all(|h| !has_bearer(h)));
        let gog = serve_origin(|origin, t| if t.starts_with("/gamesdb/") { Answer::json(&format!(r#"{{"game":{{"vertical_cover":{{"url_format":"{origin}/api/v2/x_{{formatter}}.{{ext}}"}}}}}}"#)) } else { Answer::status(404) });
        let net = HttpFetcher::for_stub(&gog.base).with_sgdb_key(Some("k".into()));
        let _ = gog_art(&net, &Endpoints::for_stub(&gog.base), "5", Duration::ZERO, &no_stop());
        assert!(gog.heads().len() >= 2 && gog.heads().iter().all(|h| !has_bearer(h)));
    }

    #[test]
    fn a_refused_key_is_reported_by_the_fetcher_and_the_lookup_is_try_later() {
        let stub = serve_raw(|_| Answer::status(401));
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        assert_eq!(sgdb_art(&net, &Endpoints::for_stub(&stub.base), "Zenless Zone Zero", Duration::ZERO, &no_stop()), Net::Transient);
        assert!(net.key_rejected());
        assert_eq!(stub.requests().len(), 1);
    }

    #[test]
    fn a_stop_signal_ends_the_lookup_before_the_next_request() {
        let stub = lutris_stub(ZZZ);
        let found = lutris_art_and_genres(&HttpFetcher::for_stub(&stub.base), &Endpoints::for_stub(&stub.base), "Zenless Zone Zero", Duration::ZERO, &|| true).0;
        assert_eq!(found, Net::Transient);
        assert_eq!(stub.requests().len(), 1, "only the search ran");
    }

    struct Counting {
        urls: Mutex<Vec<String>>,
    }

    impl Counting {
        fn new() -> Counting {
            Counting { urls: Mutex::new(Vec::new()) }
        }

        fn seen(&self) -> Vec<String> {
            self.urls.lock().map(|u| u.clone()).unwrap_or_default()
        }
    }

    impl Fetcher for Counting {
        fn get(&self, url: &str, _want: Want) -> Reply {
            if let Ok(mut u) = self.urls.lock() {
                u.push(url.to_string());
            }
            Reply::NotFound
        }
    }

    #[test]
    fn a_404_from_a_fixed_api_route_is_transient_but_from_a_per_product_route_is_nothing() {
        let all_404 = Counting::new();
        assert_eq!(steam_art(&all_404, "10", &no_stop()), Net::Transient, "the store browse route answering 404 is a retired route");
        let stub = serve_raw(|_| Answer::status(404));
        let (fetcher, ep) = (HttpFetcher::for_stub(&stub.base), Endpoints::for_stub(&stub.base));
        assert_eq!(lutris_search(&fetcher, &ep, "Hades"), Net::Transient);
        assert_eq!(lutris_art_and_genres(&fetcher, &ep, "Hades", Duration::ZERO, &no_stop()).0, Net::Transient);
        assert_eq!(gog_art(&fetcher, &ep, "5", Duration::ZERO, &no_stop()), Net::Nothing);
        assert_eq!(sgdb_search(&sgdb_net(&stub), &ep, "Hades"), Net::Nothing);
    }

    #[test]
    fn a_stop_signal_ends_a_steam_lookup_before_its_first_request() {
        let fetcher = Counting::new();
        assert_eq!(steam_art(&fetcher, "10", &|| true), Net::Transient);
        assert!(fetcher.seen().is_empty());
    }

    #[test]
    fn a_stop_signal_after_the_cdn_paths_ends_a_steam_lookup_before_the_browse_call() {
        let fetcher = Counting::new();
        let cdn = steam_cover_urls("10").len();
        let stop = || fetcher.seen().len() >= cdn;
        assert_eq!(steam_art(&fetcher, "10", &stop), Net::Transient);
        let seen = fetcher.seen();
        assert_eq!(seen.len(), cdn, "only the CDN paths were requested");
        assert!(art_sources::steam_browse_url("10").is_some_and(|b| !seen.contains(&b)));
    }

    #[test]
    fn a_stop_signal_after_the_gog_product_call_ends_the_background_download() {
        let stub = gog_stub(false);
        let fetcher = HttpFetcher::for_stub(&stub.base);
        let stop = || stub.count("/api/products") >= 1;
        assert_eq!(gog_art(&fetcher, &Endpoints::for_stub(&stub.base), "5", Duration::ZERO, &stop), Net::Transient);
        assert_eq!(stub.count("/api/products"), 1);
        assert_eq!(stub.count("/img/bg.jpg"), 0, "the background was not requested");
    }

    #[test]
    fn a_stop_signal_after_the_gamesdb_call_ends_the_candidate_loop_before_any_image_request() {
        let stub = gog_stub(true);
        let fetcher = HttpFetcher::for_stub(&stub.base);
        let stop = || stub.count("/gamesdb/") >= 1;
        assert_eq!(gog_art(&fetcher, &Endpoints::for_stub(&stub.base), "5", Duration::ZERO, &stop), Net::Transient);
        assert_eq!(stub.count("/img/"), 0);
    }

    #[test]
    fn a_stop_signal_after_the_gamesdb_call_ends_a_gog_lookup_before_the_product_call() {
        let fetcher = Counting::new();
        let stop = || !fetcher.seen().is_empty();
        assert_eq!(gog_art(&fetcher, &Endpoints::default(), "5", Duration::ZERO, &stop), Net::Transient);
        let seen = fetcher.seen();
        assert_eq!(seen.len(), 1, "only the GamesDB was asked");
        assert!(seen.iter().all(|u| !u.contains("/products/")));
    }

    #[test]
    fn a_stop_signal_ends_a_steamgriddb_lookup_before_the_grids_call() {
        let stub = sgdb_stub(SGDB_ZZZ);
        let fetcher = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        let stop = || stub.count("/search/") >= 1;
        assert_eq!(sgdb_art(&fetcher, &Endpoints::for_stub(&stub.base), "Zenless Zone Zero", Duration::ZERO, &stop), Net::Transient);
        assert_eq!(stub.count("/grids/"), 0);
    }

    #[test]
    fn a_stop_signal_ends_a_steamgriddb_lookup_before_each_grid_download() {
        let stub = serve_origin(|origin, t| match t {
            t if t.starts_with("/api/v2/search/autocomplete/") => Answer::json(SGDB_ZZZ),
            t if t.starts_with("/api/v2/grids/game/") => Answer::json(&format!(
                r#"{{"success":true,"data":[{{"id":1,"url":"{origin}/grid/a.png","width":600,"height":900,"score":9}},{{"id":2,"url":"{origin}/grid/b.png","width":600,"height":900,"score":1}}]}}"#
            )),
            _ => Answer::status(404),
        });
        let fetcher = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        let ep = Endpoints::for_stub(&stub.base);
        let before_first = || stub.count("/grids/") >= 1;
        assert_eq!(sgdb_art(&fetcher, &ep, "Zenless Zone Zero", Duration::ZERO, &before_first), Net::Transient);
        assert_eq!(stub.count("/grid/"), 0, "no download once stopped after the grids call");
        let before_second = || stub.count("/grid/") >= 1;
        assert_eq!(sgdb_art(&fetcher, &ep, "Zenless Zone Zero", Duration::ZERO, &before_second), Net::Transient);
        assert_eq!(stub.count("/grid/"), 1, "the first download ran and the second did not");
    }
}
