//! Reading itch.io's answers: the profile that validates a key and the pages of owned keys.
//! Parsing is defensive: a field that is missing or the wrong type skips that entry, it never
//! panics. Shapes follow itch.io's server-side API docs (`/profile`, `/profile/owned-keys`).

use std::collections::HashSet;

use serde_json::Value;

use crate::json_read::{clean_text, scalar_text};
use crate::stores::Store;

/// Pages read before stopping. 50 keys a page makes this 10,000 owned keys.
pub const MAX_PAGES: u32 = 200;

/// Pages in a row that add no new game before the read gives up. A bundle and a purchase can hold
/// the same games, so one repeated page is not the end; a server that ignores the page number
/// repeats forever.
pub const STALL_PAGES: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItchProfile {
    pub id: String,
    pub username: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItchGame {
    pub id: String,
    pub title: String,
    /// What itch.io calls it (`classification`): a game, a tool, a soundtrack, an asset pack.
    pub meta: crate::game_kind::StoreMeta,
}

/// An id that arrives as a JSON number or a string, as digits only.
fn id_text(v: &Value) -> Option<String> {
    scalar_text(v).filter(|text| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
}

fn clean_title(v: Option<&Value>) -> Option<String> {
    clean_text(v, 200)
}

/// `{"user": {"id": 1, "username": "x"}}`. The username falls back to the display name.
pub fn parse_profile(body: &Value) -> Option<ItchProfile> {
    let user = body.get("user")?;
    let id = id_text(user.get("id")?)?;
    let username = clean_title(user.get("username")).or_else(|| clean_title(user.get("display_name"))).unwrap_or_else(|| id.clone());
    Some(ItchProfile { id, username })
}

/// One page of owned keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnedKeys {
    /// How many keys the page held (an empty page ends the read).
    pub keys: usize,
    pub games: Vec<ItchGame>,
    /// Appids of keys that named a game but had no readable title: still owned, never removed.
    pub unreadable: Vec<String>,
    /// Each game's `cover_url` (`connector_art::itch_images`), by appid.
    pub images: Vec<(String, String)>,
}

/// `{"owned_keys": [{"game_id": 1, "game": {"id": 1, "title": "x"}}]}`. A key without a game id is
/// skipped; one with an id but no title is `unreadable`. `None` when the body has no `owned_keys`
/// list: an error object or a page of another shape is not an empty library.
pub fn parse_owned_keys(body: &Value) -> Option<OwnedKeys> {
    let keys = body.get("owned_keys")?.as_array()?;
    let mut out = OwnedKeys { keys: keys.len(), images: crate::connector_art::itch_images(body), ..Default::default() };
    for k in keys {
        let game = k.get("game").unwrap_or(&Value::Null);
        let Some(id) = game.get("id").or_else(|| k.get("game_id")).and_then(id_text) else { continue };
        match clean_title(game.get("title")) {
            Some(title) => out.games.push(ItchGame { id, title, meta: crate::game_kind::itch_meta(game) }),
            None => out.unreadable.push(Store::Itch.appid(&id)),
        }
    }
    Some(out)
}

/// Adds a page's games, once each (a bundle and a purchase can both hold a game). Returns how many
/// were new; a page that adds none means the server ignored the page number and the read stops.
pub fn add_page(seen: &mut HashSet<String>, all: &mut Vec<ItchGame>, page: Vec<ItchGame>) -> usize {
    let before = all.len();
    for game in page {
        if seen.insert(game.id.clone()) {
            all.push(game);
        }
    }
    all.len() - before
}

pub fn appid(game: &ItchGame) -> String {
    Store::Itch.appid(&game.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_profile_gives_the_id_and_a_name() {
        let p = parse_profile(&json!({"user": {"id": 4242, "username": "mothfan", "display_name": "Moth Fan"}})).unwrap();
        assert_eq!((p.id.as_str(), p.username.as_str()), ("4242", "mothfan"));
        assert_eq!(parse_profile(&json!({"user": {"id": "7", "display_name": "Shown"}})).unwrap().username, "Shown");
        assert_eq!(parse_profile(&json!({"user": {"id": 9}})).unwrap().username, "9");
        for bad in [json!({}), json!({"user": {}}), json!({"user": {"id": -1}}), json!({"user": {"id": "abc"}}), json!([1])] {
            assert!(parse_profile(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn owned_keys_skip_what_is_incomplete() {
        let body = json!({"owned_keys": [
            {"game_id": 1, "game": {"id": 1, "title": "Celeste Classic", "classification": "game"}},
            {"game_id": 2, "game": {"title": "Id from the key"}},
            {"game_id": 3, "game": {"id": 3}},
            {"game_id": 4},
            {"game": {"id": 5, "title": "  "}},
            {"game": {"id": "6", "title": "String id"}},
            "junk"
        ]});
        let OwnedKeys { keys, games, unreadable, .. } = parse_owned_keys(&body).unwrap();
        assert_eq!(keys, 7);
        let ids: Vec<&str> = games.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["1", "2", "6"]);
        assert_eq!(unreadable, ["itch:3", "itch:4", "itch:5"]);
        assert_eq!(games[0].meta.store_type.as_deref(), Some("game"));
        assert!(games[1].meta.is_empty());
        assert_eq!(parse_owned_keys(&json!({"owned_keys": []})).unwrap().keys, 0);
        for odd in [json!({"owned_keys": null}), json!({}), json!({"errors": ["invalid key"]}), json!([]), json!("x")] {
            assert!(parse_owned_keys(&odd).is_none(), "{odd}");
        }
    }

    #[test]
    fn a_game_owned_twice_counts_once_and_a_repeated_page_adds_nothing() {
        let page = || vec![ItchGame { id: "1".into(), title: "A".into(), meta: Default::default() }, ItchGame { id: "1".into(), title: "A again".into(), meta: Default::default() }];
        let (mut seen, mut all) = (HashSet::new(), vec![]);
        assert_eq!(add_page(&mut seen, &mut all, page()), 1);
        assert_eq!(add_page(&mut seen, &mut all, page()), 0);
        assert_eq!(appid(&all[0]), "itch:1");
    }
}
