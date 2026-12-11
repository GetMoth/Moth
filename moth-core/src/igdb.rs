//! IGDB (api.igdb.com v4) as the second source of game lengths, after HowLongToBeat. Pure: the
//! request bodies Moth sends and the reading of the answers. The HTTP, the person's Twitch key and the
//! pacing live in src-tauri/src/igdb.rs. See src-tauri/README.md "HLTB" ("IGDB after HowLongToBeat").

use serde_json::Value;

use crate::numeric::round;

/// Twitch's client-credentials token for IGDB.
pub const TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
pub const API_BASE: &str = "https://api.igdb.com/v4";
/// Moth's lengths relay (`worker/`, `POST /v1/lengths`), asked for the person who has no key of their
/// own. An empty address switches it off: nothing is then asked.
pub const RELAY_URL: &str = "https://reports.getmoth.app/v1/lengths";
/// IGDB's `external_game_source` number for Steam.
pub const STEAM_SOURCE: u32 = 1;
const SEARCH_LIMIT: u32 = 10;
/// The longest name sent in a search.
pub const MAX_QUERY_CHARS: usize = 200;

/// IGDB's three times, in hours: "hastily" is the main story, "normally" main plus extras,
/// "completely" everything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lengths {
    pub main: Option<f64>,
    pub extra: Option<f64>,
    pub full: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub access_token: String,
    /// Seconds from the answer until the token stops working.
    pub expires_in: u64,
}

/// A Twitch Client ID or Secret: short ASCII letters and digits. Anything else is a paste mistake and
/// could not travel in a header anyway.
pub fn looks_valid(client_id: &str, client_secret: &str) -> bool {
    let ok = |s: &str| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric());
    ok(client_id) && ok(client_secret)
}

/// The name as it may sit inside an IGDB query string: no quotes, backslashes or control characters.
fn quoted(text: &str) -> String {
    let clean: String = text.chars().filter(|c| !c.is_control() && *c != '"' && *c != '\\').take(MAX_QUERY_CHARS).collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `POST /games`: a name search with the names to match against. `None` for a name with nothing left
/// to search for.
pub fn search_body(name: &str) -> Option<String> {
    let q = quoted(name);
    (!q.is_empty()).then(|| format!("search \"{q}\"; fields name,alternative_names.name; limit {SEARCH_LIMIT};"))
}

/// `POST /external_games`: the IGDB game for a Steam appid. `None` for anything that is not a Steam appid.
pub fn steam_body(appid: &str) -> Option<String> {
    (!appid.is_empty() && appid.len() <= 12 && appid.bytes().all(|b| b.is_ascii_digit())).then(|| format!("fields game; where external_game_source = {STEAM_SOURCE} & uid = \"{appid}\"; limit 1;"))
}

/// `POST /game_time_to_beats` for one IGDB game.
pub fn times_body(game: u64) -> String {
    format!("fields game_id,hastily,normally,completely; where game_id = {game}; limit 1;")
}

pub fn parse_token(body: &str) -> Option<Token> {
    let v: Value = serde_json::from_str(body).ok()?;
    let access_token = v.get("access_token")?.as_str().filter(|t| !t.is_empty() && t.len() <= 256 && t.bytes().all(|b| b.is_ascii_graphic()))?.to_string();
    Some(Token { access_token, expires_in: v.get("expires_in").and_then(Value::as_u64).unwrap_or(0) })
}

/// The game an `external_games` answer names.
pub fn parse_steam(body: &str) -> Option<u64> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.as_array()?.iter().find_map(|row| row.get("game").and_then(Value::as_u64))
}

/// The one search result that is clearly `query` (the same strict rule as Lutris covers,
/// `lutris_match::best_match`): first by the main names, then by the alternative names. Two equally
/// good answers mean no answer.
pub fn parse_search(body: &str, query: &str) -> Option<u64> {
    let v: Value = serde_json::from_str(body).ok()?;
    let rows: Vec<(u64, &Value)> = v.as_array()?.iter().filter_map(|row| Some((row.get("id")?.as_u64()?, row))).collect();
    let names: Vec<(u64, &str)> = rows.iter().filter_map(|(id, row)| Some((*id, row.get("name")?.as_str()?))).collect();
    let pick = |list: &[(u64, &str)]| crate::lutris_match::best_match(query, &list.iter().map(|(_, n)| *n).collect::<Vec<_>>()).map(|i| list[i].0);
    if let Some(id) = pick(&names) {
        return Some(id);
    }
    let alternatives: Vec<(u64, &str)> = rows
        .iter()
        .flat_map(|(id, row)| row.get("alternative_names").and_then(Value::as_array).into_iter().flatten().filter_map(move |a| Some((*id, a.get("name")?.as_str()?))))
        .collect();
    pick(&alternatives)
}

/// The three times for `game`, in hours. `None` when IGDB has none of them.
pub fn parse_times(body: &str, game: u64) -> Option<Lengths> {
    let v: Value = serde_json::from_str(body).ok()?;
    let row = v.as_array()?.iter().find(|r| r.get("game_id").and_then(Value::as_u64) == Some(game))?;
    let hours = |field: &str| row.get(field).and_then(Value::as_f64).filter(|s| s.is_finite() && *s > 0.0).map(|s| round(s / 3600.0, 2));
    let lengths = Lengths { main: hours("hastily"), extra: hours("normally"), full: hours("completely") };
    (lengths.main.is_some() || lengths.extra.is_some() || lengths.full.is_some()).then_some(lengths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_short_ascii_letters_and_digits() {
        assert!(looks_valid("abc123", "s3cr3t"));
        for (id, secret) in [("", "s"), ("a", ""), ("a b", "s"), ("a", "s\n"), ("ä", "s"), (&"x".repeat(65) as &str, "s")] {
            assert!(!looks_valid(id, secret), "{id:?} {secret:?}");
        }
    }

    #[test]
    fn a_name_cannot_break_out_of_the_query() {
        assert_eq!(search_body("Hades").unwrap(), "search \"Hades\"; fields name,alternative_names.name; limit 10;");
        assert_eq!(search_body("Say \"hi\"; fields *;\\ \n  Two").unwrap(), "search \"Say hi; fields *; Two\"; fields name,alternative_names.name; limit 10;");
        assert_eq!(search_body(" \"\" "), None);
        assert!(search_body(&"a".repeat(500)).unwrap().len() < 300);
    }

    #[test]
    fn only_a_steam_appid_is_asked_for_by_number() {
        assert_eq!(steam_body("1145360").unwrap(), "fields game; where external_game_source = 1 & uid = \"1145360\"; limit 1;");
        for not_steam in ["", "gog:1207664663", "local:x", "12\"3", "1234567890123"] {
            assert_eq!(steam_body(not_steam), None, "{not_steam}");
        }
        assert_eq!(times_body(1234), "fields game_id,hastily,normally,completely; where game_id = 1234; limit 1;");
    }

    #[test]
    fn a_token_answer_is_read_and_a_broken_one_is_not() {
        assert_eq!(parse_token(r#"{"access_token":"abc123","expires_in":5011271,"token_type":"bearer"}"#), Some(Token { access_token: "abc123".into(), expires_in: 5011271 }));
        for bad in [r#"{"status":400,"message":"invalid client secret"}"#, r#"{"access_token":""}"#, r#"{"access_token":"a b"}"#, "<html>"] {
            assert_eq!(parse_token(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_steam_answer_names_its_game() {
        assert_eq!(parse_steam(r#"[{"id":9,"game":113112}]"#), Some(113112));
        assert_eq!(parse_steam("[]"), None);
        assert_eq!(parse_steam(r#"{"message":"x"}"#), None);
    }

    #[test]
    fn the_search_picks_the_one_clear_match_by_name_then_by_alternative_name() {
        let answer = r#"[{"id":1,"name":"Hades II"},{"id":2,"name":"Hades","alternative_names":[{"id":5,"name":"Hades: Battle out of Hell"}]},{"id":3,"name":"Hades Star"}]"#;
        assert_eq!(parse_search(answer, "Hades"), Some(2));
        assert_eq!(parse_search(answer, "HADES 2"), Some(1));
        let alt = r#"[{"id":7,"name":"Biohazard 4","alternative_names":[{"name":"Resident Evil 4"}]},{"id":8,"name":"Something Else"}]"#;
        assert_eq!(parse_search(alt, "Resident Evil 4"), Some(7));
        let twice = r#"[{"id":1,"name":"Prey"},{"id":2,"name":"Prey"}]"#;
        assert_eq!(parse_search(twice, "Prey"), None, "two games of one name: no answer");
        assert_eq!(parse_search(r#"[{"id":1,"name":"Celeste"}]"#, "Hollow Knight"), None);
        assert_eq!(parse_search("nope", "Hades"), None);
    }

    #[test]
    fn times_are_hours_for_the_game_asked_about() {
        let answer = r#"[{"id":1,"game_id":1234,"hastily":36000,"normally":54000,"completely":90000,"count":12}]"#;
        assert_eq!(parse_times(answer, 1234), Some(Lengths { main: Some(10.0), extra: Some(15.0), full: Some(25.0) }));
        assert_eq!(parse_times(answer, 999), None, "another game's row is not this game's");
        assert_eq!(parse_times(r#"[{"game_id":1,"hastily":0,"normally":7200}]"#, 1), Some(Lengths { main: None, extra: Some(2.0), full: None }));
        assert_eq!(parse_times(r#"[{"game_id":1,"hastily":0}]"#, 1), None);
        assert_eq!(parse_times("[]", 1), None);
    }
}
