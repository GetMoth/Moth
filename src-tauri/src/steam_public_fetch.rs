//! Reads a Steam account from its public Community pages, with no Web API key: the profile
//! document (to turn a profile name into a SteamID) and the games list. The parsing is
//! `moth_core::steam_public`; this only fetches. See src-tauri/README.md "Steam sign-in".

use std::time::Duration;

use moth_core::steam_public::{self, Games, ProfileError, ProfileFacts, ProfileRef};

const TIMEOUT: Duration = Duration::from_secs(15);

/// The same address on another host, so tests can point the fetch at a stub server.
pub fn rebase(url: &str, community: &str) -> String {
    match url.strip_prefix(steam_public::COMMUNITY) {
        Some(rest) => format!("{}{rest}", community.trim_end_matches('/')),
        None => url.to_string(),
    }
}

/// Redirects are not followed by the client: Steam answers a private page with a redirect to its
/// sign-in page, and that redirect is the signal. Any other redirect is followed once, on the same host.
fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(crate::fetch::USER_AGENT)
        .build()
        .map_err(|_| moth_core::ipc_error::NO_CONNECTION.to_string())
}

/// `ipc_error::UNREACHABLE` for Steam, in English; `for_reader` gives it its code and the reader's language.
pub const OFFLINE: &str = "Couldn't reach Steam. Make sure you're online, then try again.";

/// One of this module's English errors for the page, in `lang`; `OFFLINE` and `STEAM_UNREADABLE` get their code.
pub fn for_reader(lang: moth_core::i18n::Lang, english: &str) -> crate::ipc::IpcError {
    moth_core::ipc_error::classify_named(lang, english, &["Steam"]).into()
}

/// `ipc_error::ANSWER_UNREADABLE` for Steam, in English; `for_reader` translates it.
pub const STEAM_UNREADABLE: &str = "Steam sent an answer Moth couldn't read.";

/// The page's text, at most `bounded::LIBRARY` (the games list is the whole library); a larger one is unreadable.
fn body_text(resp: reqwest::blocking::Response) -> Result<String, String> {
    crate::bounded::text(resp, crate::bounded::LIBRARY).map_err(|e| match e {
        crate::bounded::Refused::TooLarge(_) => STEAM_UNREADABLE.to_string(),
        _ => OFFLINE.to_string(),
    })
}

/// `(status, redirected to the sign-in page, body)`. A redirect that is not to sign-in and does not
/// settle after one hop keeps its 3xx status, which callers read as an answer they cannot use.
fn get(community: &str, url: &str) -> Result<(u16, bool, String), String> {
    let client = client()?;
    let mut target = reqwest::Url::parse(&rebase(url, community)).map_err(|_| OFFLINE.to_string())?;
    for hop in 0..2 {
        let resp = client.get(target.clone()).send().map_err(|_| OFFLINE.to_string())?;
        let status = resp.status().as_u16();
        if !resp.status().is_redirection() {
            return Ok((status, false, body_text(resp)?));
        }
        let Some(location) = resp.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()) else { return Ok((status, false, String::new())) };
        if steam_public::is_login_redirect(location) {
            return Ok((status, true, String::new()));
        }
        let next = target.join(location).ok().filter(|next| next.host_str() == target.host_str());
        match next {
            Some(next) if hop == 0 => target = next,
            _ => return Ok((status, false, String::new())),
        }
    }
    Ok((502, false, String::new()))
}

/// The SteamID and name of what the person typed: a profile name, a profile address or an ID.
pub fn resolve(community: &str, input: &str) -> Result<ProfileFacts, String> {
    let target = steam_public::parse_profile_input(input).map_err(String::from)?;
    let (status, redirected, body) = get(community, &steam_public::profile_xml_url(&target))?;
    if redirected || status == 404 {
        return Err(steam_public::NOT_FOUND.to_string());
    }
    if status != 200 {
        return Err(STEAM_UNREADABLE.to_string());
    }
    steam_public::parse_profile_xml(&body).map_err(|e| match e {
        ProfileError::NotFound => steam_public::NOT_FOUND.to_string(),
        ProfileError::Unreadable => STEAM_UNREADABLE.to_string(),
    })
    .map(|mut facts| {
        if let ProfileRef::Id(id) = &target {
            facts.steam_id.clone_from(id);
        }
        facts
    })
}

pub fn games(community: &str, steam_id: &str) -> Result<Games, String> {
    let (status, redirected, body) = get(community, &steam_public::games_xml_url(steam_id))?;
    Ok(steam_public::parse_games(status, redirected, &body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::{serve, serve_raw, Answer};

    const ID: &str = "76561198000000000";

    fn profile(privacy: &str) -> String {
        format!("<profile><steamID64>{ID}</steamID64><steamID><![CDATA[Nenad]]></steamID><privacyState>{privacy}</privacyState></profile>")
    }

    #[test]
    fn steam_out_of_reach_is_a_network_error_in_the_readers_language() {
        let offline = resolve("http://127.0.0.1:1", "nenad").unwrap_err();
        assert_eq!(offline, OFFLINE);
        let de = for_reader(moth_core::i18n::Lang::German, &offline);
        assert_eq!(de.code, moth_core::ipc_error::ErrorCode::Network);
        assert!(de.message.contains("Steam") && !de.message.contains("Couldn't"), "{}", de.message);
        assert_eq!(STEAM_UNREADABLE, moth_core::ipc_error::english(moth_core::ipc_error::ANSWER_UNREADABLE, "Steam"));
        let unreadable = for_reader(moth_core::i18n::Lang::German, STEAM_UNREADABLE);
        assert_eq!(unreadable.message, moth_core::i18n::tr_with(moth_core::i18n::Lang::German, moth_core::ipc_error::ANSWER_UNREADABLE, &["Steam"]));
        assert_ne!(unreadable.message, STEAM_UNREADABLE);
        let missing = for_reader(moth_core::i18n::Lang::German, steam_public::NOT_FOUND);
        assert_ne!(missing.message, steam_public::NOT_FOUND);
    }

    #[test]
    fn a_profile_name_is_resolved_through_the_public_profile_document() {
        let stub = serve(|t| if t.starts_with("/id/nenad/") { (200, profile("public")) } else { (404, String::new()) });
        let facts = resolve(&stub.base, "nenad").unwrap();
        assert_eq!(facts.steam_id, ID);
        assert_eq!(facts.name.as_deref(), Some("Nenad"));
        assert_eq!(stub.requests(), ["/id/nenad/?xml=1"]);
    }

    #[test]
    fn an_unknown_name_and_garbage_input_have_their_own_sentences() {
        let stub = serve(|_| (404, String::new()));
        assert_eq!(resolve(&stub.base, "nobody").unwrap_err(), steam_public::NOT_FOUND);
        assert_eq!(resolve(&stub.base, "??").unwrap_err(), steam_public::NOT_A_PROFILE);
        assert_eq!(stub.count("nobody"), 1);
    }

    #[test]
    fn a_games_page_that_redirects_to_sign_in_reads_as_private() {
        let stub = serve_raw(|_| Answer { status: 302, body: vec![], content_type: "text/html", location: Some("/login/home".into()) });
        assert_eq!(games(&stub.base, ID).unwrap(), Games::Private);
    }

    #[test]
    fn a_redirect_that_is_not_to_sign_in_is_followed_once() {
        let body = "<gamesList><games><game><appID>10</appID><name>A</name></game></games></gamesList>";
        let stub = serve_raw(move |t| {
            if t.starts_with("/profiles/") {
                Answer { status: 301, body: vec![], content_type: "text/html", location: Some("/id/mira/games/?tab=all&xml=1".into()) }
            } else {
                Answer { status: 200, body: body.as_bytes().to_vec(), content_type: "text/xml", location: None }
            }
        });
        let Games::List(list) = games(&stub.base, ID).unwrap() else { panic!("a followed redirect reads the list") };
        assert_eq!(list.games.len(), 1);
        assert_eq!(stub.requests().len(), 2);
    }

    #[test]
    fn a_redirect_chain_or_a_foreign_host_is_unreadable_not_private() {
        let chain = serve_raw(|_| Answer { status: 302, body: vec![], content_type: "text/html", location: Some("/elsewhere".into()) });
        assert_eq!(games(&chain.base, ID).unwrap(), Games::Unreadable);
        let foreign = serve_raw(|_| Answer { status: 302, body: vec![], content_type: "text/html", location: Some("https://example.com/x".into()) });
        assert_eq!(games(&foreign.base, ID).unwrap(), Games::Unreadable);
        assert!(resolve(&chain.base, "nobody").unwrap_err().contains("couldn't read"));
    }

    #[test]
    fn a_games_list_over_64_mb_is_unreadable_and_one_under_it_is_read() {
        let stub = serve_raw(|t| {
            let body = if t.contains("big") { vec![b' '; crate::bounded::LIBRARY as usize + 1] } else { b"<gamesList><games><game><appID>10</appID><name>A</name></game></games></gamesList>".to_vec() };
            Answer { status: 200, body, content_type: "text/xml", location: None }
        });
        assert_eq!(get(&stub.base, &format!("{}/big", stub.base)).unwrap_err(), STEAM_UNREADABLE);
        let Games::List(list) = games(&stub.base, ID).unwrap() else { panic!("the list is read") };
        assert_eq!(list.games.len(), 1);
    }

    #[test]
    fn a_public_games_list_is_read_with_its_hours_when_it_has_them() {
        let body = "<gamesList><games><game><appID>10</appID><name>Counter-Strike</name><hoursOnRecord>1.5</hoursOnRecord></game><game><appID>20</appID><name>Team Fortress</name></game></games></gamesList>";
        let stub = serve(move |_| (200, body.to_string()));
        let Games::List(list) = games(&stub.base, ID).unwrap() else { panic!("expected a list") };
        assert_eq!(list.games.len(), 2);
        assert_eq!((list.games[0].appid, list.games[0].playtime_minutes), (10, Some(90)));
        assert_eq!(list.games[1].playtime_minutes, None);
        assert!(stub.requests()[0].starts_with(&format!("/profiles/{ID}/games/")));
    }

    #[test]
    fn an_unreachable_steam_says_so() {
        assert_eq!(games("http://127.0.0.1:1", ID).unwrap_err(), OFFLINE);
    }

    #[test]
    fn rebasing_only_touches_community_addresses() {
        assert_eq!(rebase("https://steamcommunity.com/id/x/?xml=1", "http://h:1/"), "http://h:1/id/x/?xml=1");
        assert_eq!(rebase("https://example.com/a", "http://h:1"), "https://example.com/a");
    }
}
