//! Reading a Steam account from its public profile, with no Web API key (v22 request 01): what the
//! person typed, the profile document and the games list. No network in here; the caller fetches the
//! documents. See src-tauri/README.md, "Steam sign-in".

pub const COMMUNITY: &str = "https://steamcommunity.com";
pub const PRIVACY_SETTINGS_URL: &str = "https://steamcommunity.com/my/edit/settings?snapshot=true";
pub const FIND_ID_URL: &str = "https://help.steampowered.com/en/faqs/view/2816-BE67-5B69-0FEC";

pub const NOT_A_PROFILE: &str = crate::i18n::i18n_key("Enter your Steam profile name, the web address of your profile, or the 17-digit ID.");
pub const NOT_FOUND: &str = crate::i18n::i18n_key("Steam doesn't know that profile name. Fix the spelling and try again.");
/// Stored as the Steam sync error when the games list is private, so first run can show frame 1f.
pub const PRIVATE_ERROR: &str = "Steam can't see your games yet";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileRef {
    Id(String),
    Vanity(String),
}

pub fn is_steam_id(s: &str) -> bool {
    s.len() == 17 && s.starts_with("7656119") && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_vanity(s: &str) -> bool {
    (2..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A profile name, a profile address (`/id/<name>` or `/profiles/<id>`) or a 17-digit ID.
pub fn parse_profile_input(input: &str) -> Result<ProfileRef, &'static str> {
    let t = input.trim().trim_end_matches('/');
    if is_steam_id(t) {
        return Ok(ProfileRef::Id(t.to_string()));
    }
    let lower = t.to_ascii_lowercase();
    let path = ["https://steamcommunity.com/", "http://steamcommunity.com/", "https://www.steamcommunity.com/", "steamcommunity.com/"].iter().find_map(|p| lower.starts_with(p).then(|| &t[p.len()..]));
    if let Some(path) = path {
        let path = path.split(['?', '#']).next().unwrap_or("");
        let mut parts = path.split('/');
        return match (parts.next(), parts.next()) {
            (Some(k), Some(v)) if k.eq_ignore_ascii_case("profiles") && is_steam_id(v) => Ok(ProfileRef::Id(v.to_string())),
            (Some(k), Some(v)) if k.eq_ignore_ascii_case("id") && is_vanity(v) => Ok(ProfileRef::Vanity(v.to_string())),
            _ => Err(NOT_A_PROFILE),
        };
    }
    if is_vanity(t) && !t.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(ProfileRef::Vanity(t.to_string()));
    }
    Err(NOT_A_PROFILE)
}

pub fn profile_xml_url(r: &ProfileRef) -> String {
    match r {
        ProfileRef::Id(id) => format!("{COMMUNITY}/profiles/{id}/?xml=1"),
        ProfileRef::Vanity(name) => format!("{COMMUNITY}/id/{name}/?xml=1"),
    }
}

pub fn games_xml_url(steam_id: &str) -> String {
    format!("{COMMUNITY}/profiles/{steam_id}/games/?tab=all&xml=1")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileFacts {
    pub steam_id: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    NotFound,
    Unreadable,
}

fn decode(s: &str) -> String {
    let inner = s.trim().strip_prefix("<![CDATA[").and_then(|r| r.strip_suffix("]]>")).unwrap_or(s.trim());
    inner.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The text between `<tag>` and `</tag>`, first occurrence at or after `from`; the end of the match.
fn element(xml: &str, tag: &str, from: usize) -> Option<(String, usize)> {
    let open = format!("<{tag}>");
    let start = xml[from..].find(&open)? + from + open.len();
    let end = xml[start..].find(&format!("</{tag}>"))? + start;
    Some((decode(&xml[start..end]), end + tag.len() + 3))
}

/// The profile document (`?xml=1`): who the account is.
pub fn parse_profile_xml(xml: &str) -> Result<ProfileFacts, ProfileError> {
    if xml.contains("<error>") {
        return Err(ProfileError::NotFound);
    }
    let (steam_id, _) = element(xml, "steamID64", 0).ok_or(ProfileError::Unreadable)?;
    if !is_steam_id(&steam_id) {
        return Err(ProfileError::Unreadable);
    }
    let name = element(xml, "steamID", 0).map(|(n, _)| n).filter(|n| !n.is_empty());
    Ok(ProfileFacts { steam_id, name })
}

#[derive(Debug, Clone, PartialEq)]
pub struct PublicGame {
    pub appid: u32,
    pub name: String,
    /// Minutes on record; `None` when the list carries no hours for this game, which alone does not say zero (the sync reads it as unplayed only beside games that do carry hours).
    pub playtime_minutes: Option<i64>,
}

/// The entries of a games list and whether every `<game>` in it could be read.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicList {
    pub games: Vec<PublicGame>,
    /// False when an entry was cut off or had no readable id or name: the list may be missing games.
    pub complete: bool,
}

/// Whether a redirect target is Steam's sign-in page, which is how a private page answers. Any other
/// redirect (a profile name's canonical address, say) is not a sign of privacy.
pub fn is_login_redirect(location: &str) -> bool {
    let path = location.strip_prefix(COMMUNITY).unwrap_or(location);
    let path = path.strip_prefix("http://steamcommunity.com").unwrap_or(path);
    path.split(['?', '#']).next().unwrap_or("").trim_start_matches('/').split('/').next().is_some_and(|first| first.eq_ignore_ascii_case("login"))
}

/// The minutes to store for a game: the list's, else the saved ones, else zero.
pub fn minutes_to_store(game: &PublicGame, saved: Option<i64>) -> i64 {
    game.playtime_minutes.or(saved).unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Games {
    List(PublicList),
    /// Steam will not show this account's game details to someone who is not signed in as them.
    Private,
    Unreadable,
}

fn hours_to_minutes(text: &str) -> Option<i64> {
    text.replace(',', "").trim().parse::<f64>().ok().map(|h| (h * 60.0).round() as i64)
}

/// The games document. A redirect to the sign-in page, an `<error>` element or a document with no
/// list at all is what a private game list looks like; a list with no entries is an empty library.
pub fn parse_games(status: u16, redirected_to_login: bool, body: &str) -> Games {
    if redirected_to_login || status == 401 || status == 403 {
        return Games::Private;
    }
    if status != 200 {
        return Games::Unreadable;
    }
    if body.contains("<error>") {
        return Games::Private;
    }
    if !body.contains("<gamesList") {
        return Games::Unreadable;
    }
    if !body.contains("<games>") {
        return Games::Private;
    }
    let mut out = Vec::new();
    let mut complete = true;
    let mut at = 0;
    while let Some(open) = body[at..].find("<game>") {
        let start = at + open;
        let Some(close) = body[start..].find("</game>") else {
            complete = false;
            break;
        };
        let block = &body[start..start + close];
        at = start + close + 7;
        let (Some((id, _)), Some((name, _))) = (element(block, "appID", 0), element(block, "name", 0)) else {
            complete = false;
            continue;
        };
        let Ok(appid) = id.trim().parse::<u32>() else {
            complete = false;
            continue;
        };
        let playtime_minutes = element(block, "hoursOnRecord", 0).and_then(|(h, _)| hours_to_minutes(&h));
        out.push(PublicGame { appid, name, playtime_minutes });
    }
    Games::List(PublicList { games: out, complete })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_name_an_address_or_an_id_all_name_an_account() {
        assert_eq!(parse_profile_input("76561198000000000"), Ok(ProfileRef::Id("76561198000000000".into())));
        assert_eq!(parse_profile_input("  mira_plays "), Ok(ProfileRef::Vanity("mira_plays".into())));
        assert_eq!(parse_profile_input("https://steamcommunity.com/id/mira-plays/"), Ok(ProfileRef::Vanity("mira-plays".into())));
        assert_eq!(parse_profile_input("https://steamcommunity.com/profiles/76561198000000000/games?tab=all"), Ok(ProfileRef::Id("76561198000000000".into())));
        assert_eq!(parse_profile_input("steamcommunity.com/id/mira?x=1"), Ok(ProfileRef::Vanity("mira".into())));
    }

    #[test]
    fn nonsense_and_other_sites_are_refused() {
        let long = "x".repeat(33);
        for bad in ["", "   ", "a", "has space", "https://example.com/id/mira", "https://steamcommunity.com/", "https://steamcommunity.com/groups/x", "12345", "7656119800000000", "mira!", long.as_str()] {
            assert_eq!(parse_profile_input(bad), Err(NOT_A_PROFILE), "{bad}");
        }
    }

    #[test]
    fn the_profile_and_games_addresses_are_on_steamcommunity() {
        assert_eq!(profile_xml_url(&ProfileRef::Vanity("mira".into())), "https://steamcommunity.com/id/mira/?xml=1");
        assert_eq!(profile_xml_url(&ProfileRef::Id("76561198000000000".into())), "https://steamcommunity.com/profiles/76561198000000000/?xml=1");
        assert_eq!(games_xml_url("76561198000000000"), "https://steamcommunity.com/profiles/76561198000000000/games/?tab=all&xml=1");
    }

    const PROFILE: &str = "<?xml version=\"1.0\"?><profile><steamID64>76561198000000000</steamID64><steamID><![CDATA[Mira & Co]]></steamID><privacyState>public</privacyState></profile>";

    #[test]
    fn the_profile_document_gives_the_id_the_name_and_how_public_it_is() {
        let p = parse_profile_xml(PROFILE).unwrap();
        assert_eq!((p.steam_id.as_str(), p.name.as_deref()), ("76561198000000000", Some("Mira & Co")));
    }

    #[test]
    fn an_unknown_profile_is_not_found_and_a_stranger_document_is_unreadable() {
        assert_eq!(parse_profile_xml("<response><error><![CDATA[The specified profile could not be found.]]></error></response>"), Err(ProfileError::NotFound));
        assert_eq!(parse_profile_xml("<error>The specified profile could not be found.</error>"), Err(ProfileError::NotFound));
        assert_eq!(parse_profile_xml("<html>sign in</html>"), Err(ProfileError::Unreadable));
        assert_eq!(parse_profile_xml("<profile><steamID64>12</steamID64></profile>"), Err(ProfileError::Unreadable));
    }

    const GAMES: &str = "<gamesList><steamID64>76561198000000000</steamID64><games>\
        <game><appID>10</appID><name><![CDATA[Counter-Strike]]></name><hoursOnRecord>1,234.5</hoursOnRecord></game>\
        <game><appID>220</appID><name><![CDATA[Half-Life 2]]></name></game>\
        <game><appID>x</appID><name>bad</name></game>\
        </games></gamesList>";

    #[test]
    fn a_games_list_gives_names_and_minutes_when_the_list_carries_hours() {
        let Games::List(list) = parse_games(200, false, GAMES) else { panic!("expected a list") };
        assert_eq!(list.games, [PublicGame { appid: 10, name: "Counter-Strike".into(), playtime_minutes: Some(74_070) }, PublicGame { appid: 220, name: "Half-Life 2".into(), playtime_minutes: None }]);
    }

    #[test]
    fn a_list_with_an_unreadable_entry_is_not_complete() {
        let Games::List(list) = parse_games(200, false, GAMES) else { panic!("expected a list") };
        assert!(!list.complete, "the entry with appID x was skipped");
        let whole = "<gamesList><games><game><appID>10</appID><name>A</name></game></games></gamesList>";
        let Games::List(list) = parse_games(200, false, whole) else { panic!("expected a list") };
        assert!(list.complete);
        let cut = "<gamesList><games><game><appID>10</appID><name>A</name></game><game><appID>11</appID><na";
        let Games::List(list) = parse_games(200, false, cut) else { panic!("expected a list") };
        assert!(!list.complete && list.games.len() == 1);
        let nameless = "<gamesList><games><game><appID>10</appID></game></games></gamesList>";
        let Games::List(list) = parse_games(200, false, nameless) else { panic!("expected a list") };
        assert!(!list.complete && list.games.is_empty());
    }

    #[test]
    fn only_a_redirect_to_the_sign_in_page_means_private() {
        for login in ["/login/home/?goto=%2Fprofiles%2F1%2Fgames", "https://steamcommunity.com/login/home", "login/home", "/LOGIN"] {
            assert!(is_login_redirect(login), "{login}");
        }
        for other in ["/id/mira/games/?tab=all&xml=1", "https://steamcommunity.com/profiles/1/games/", "/id/login/", "", "/loginfoo"] {
            assert!(!is_login_redirect(other), "{other}");
        }
    }

    #[test]
    fn a_game_without_hours_keeps_its_saved_minutes() {
        let game = |m| PublicGame { appid: 1, name: "A".into(), playtime_minutes: m };
        assert_eq!(minutes_to_store(&game(Some(30)), Some(500)), 30);
        assert_eq!(minutes_to_store(&game(None), Some(500)), 500);
        assert_eq!(minutes_to_store(&game(None), None), 0);
        assert_eq!(minutes_to_store(&game(Some(0)), Some(500)), 0, "an explicit zero is a zero");
    }

    #[test]
    fn private_details_read_as_a_redirect_to_sign_in_an_error_or_a_missing_list() {
        assert_eq!(parse_games(302, true, ""), Games::Private);
        assert_eq!(parse_games(200, false, "<response><error>This profile is private.</error></response>"), Games::Private);
        assert_eq!(parse_games(200, false, "<gamesList><steamID64>1</steamID64></gamesList>"), Games::Private);
        assert_eq!(parse_games(403, false, ""), Games::Private);
    }

    #[test]
    fn other_answers_are_unreadable_and_an_empty_list_is_an_empty_library() {
        assert_eq!(parse_games(500, false, GAMES), Games::Unreadable);
        assert_eq!(parse_games(200, false, "<html></html>"), Games::Unreadable);
        assert_eq!(parse_games(200, false, "<gamesList><games></games></gamesList>"), Games::List(PublicList { games: vec![], complete: true }));
    }
}
