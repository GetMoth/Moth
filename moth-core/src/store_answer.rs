//! Whether a store's library answer has the shape this version reads, for Steam, GOG, Epic and itch.io.
//! Plain text in, plain data out. A store that answers with a body Moth can't read (not JSON, the game
//! list missing or of another type, a page out of order) has changed its format: Settings shows "Can't
//! read the game list from <store>", the problem list and report bundle get `store_answer_changed`,
//! and Moth doesn't ask that store again until an update (src-tauri `store_unreadable`). The
//! experimental connectors use the same state through `unofficial`'s `broken_in`.
//!
//! What is never decided here: network errors, refused sign-ins, rate limits and server errors come from
//! the HTTP status before a body is read, and a request the store redirected (to its sign-in page) is a
//! sign-in problem. A JSON error object the store sends instead of a list (`errorCode`, `error`,
//! `errors`) is `Refused`: an ordinary failed refresh, because the store still answers in a known way.
//! Rationale in src-tauri/README.md, "Unreadable store answers".

use serde::Deserialize;
use serde_json::Value;

use crate::itch::{parse_owned_keys, OwnedKeys};
use crate::stores::Store;

/// Why an answer counts as changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The body isn't JSON at all.
    NotJson,
    /// JSON, but the game list or its paging is missing or of another type.
    Shape,
    /// An empty page before the last one the store itself announced.
    EmptyBeforeLast,
    /// The paging handed back a page (or cursor) it had already sent.
    RepeatedPage,
}

/// Why a library answer was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// The store changed its answer's format; this version can't read it.
    Changed(Store, Why),
    /// The store sent its own error object instead of the list; the text is its error code, cut short.
    Refused(Store, String),
}

impl Unread {
    pub fn is_changed(&self) -> bool {
        matches!(self, Unread::Changed(..))
    }

    /// English, for the log and the error's inner text. The person reads `connector_state::cant_read`
    /// for a changed answer and the ordinary failed-refresh line for a refused one.
    pub fn log_text(&self) -> String {
        match self {
            Unread::Changed(store, why) => {
                let name = store.name();
                match why {
                    Why::NotJson | Why::Shape => format!("{name} sent a library page Moth could not read, so the reload was stopped."),
                    Why::EmptyBeforeLast => format!("{name} sent an empty library page before the last one, so the reload was stopped."),
                    Why::RepeatedPage if *store == Store::Epic => format!("{name}'s library paging repeated a page cursor, so the reload was stopped."),
                    Why::RepeatedPage => format!("{name}'s library paging repeated a page, so the reload was stopped."),
                }
            }
            Unread::Refused(store, code) => format!("{} answered with an error ({code}), so the reload was stopped.", store.name()),
        }
    }
}

const CODE_CHARS: usize = 96;

/// The store's own error object, when the body is one: Epic's `errorCode`, GOG's OAuth `error`,
/// itch.io's `errors` list. Its code is kept to letters, digits and `._:-` so no token or text the
/// store echoes can travel into a message.
fn refused(store: Store, body: &Value) -> Option<Unread> {
    let code = match store {
        Store::Epic => body.get("errorCode").and_then(Value::as_str),
        Store::Gog => body.get("error").and_then(Value::as_str),
        Store::Itch => body.get("errors").and_then(Value::as_array).and_then(|e| e.first()).and_then(Value::as_str),
        _ => None,
    }?;
    let clean: String = code.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-') { c } else { '_' }).take(CODE_CHARS).collect();
    Some(Unread::Refused(store, if clean.is_empty() { "error".into() } else { clean }))
}

fn json(store: Store, body: &str) -> Result<Value, Unread> {
    serde_json::from_str(body).map_err(|_| Unread::Changed(store, Why::NotJson))
}

// --- Steam -----------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SteamOwnedGame {
    pub appid: i64,
    pub name: String,
    pub playtime_forever: i64,
}

#[derive(Deserialize, Default)]
struct SteamInner {
    games: Option<Vec<SteamOwnedGame>>,
    game_count: Option<i64>,
}

#[derive(Deserialize)]
struct SteamOuter {
    #[serde(default)]
    response: SteamInner,
}

/// What `IPlayerService/GetOwnedGames` said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SteamOwned {
    /// The games; empty when the account owns none (`game_count: 0`).
    Games(Vec<SteamOwnedGame>),
    /// No list and no zero count: the profile's game details are private. Not a changed format.
    Private,
}

pub fn steam_owned_games(body: &str) -> Result<SteamOwned, Unread> {
    let value = json(Store::Steam, body)?;
    let outer: SteamOuter = serde_json::from_value(value).map_err(|_| Unread::Changed(Store::Steam, Why::Shape))?;
    match outer.response.games {
        Some(games) => Ok(SteamOwned::Games(games)),
        None if outer.response.game_count == Some(0) => Ok(SteamOwned::Games(vec![])),
        None => Ok(SteamOwned::Private),
    }
}

// --- GOG -------------------------------------------------------------------------------------------

/// One page of `embed.gog.com/account/getFilteredProducts`.
#[derive(Debug, Clone, PartialEq)]
pub struct GogPage {
    pub products: Vec<Value>,
    pub total_pages: i64,
}

/// Page `page` (counted from 1). A page needs a `products` list and a numeric `totalPages`; an empty
/// list on a page before the announced last one is a changed answer, not the end of the library.
pub fn gog_library_page(body: &str, page: i64) -> Result<GogPage, Unread> {
    let value = json(Store::Gog, body)?;
    let changed = |why| Unread::Changed(Store::Gog, why);
    let Some(products) = value.get("products").and_then(Value::as_array) else {
        return Err(refused(Store::Gog, &value).unwrap_or(changed(Why::Shape)));
    };
    let total = value.get("totalPages").and_then(Value::as_i64);
    if products.is_empty() && total.is_some_and(|t| page < t) {
        return Err(changed(Why::EmptyBeforeLast));
    }
    let Some(total_pages) = total else { return Err(changed(Why::Shape)) };
    Ok(GogPage { products: products.clone(), total_pages })
}

/// A page that listed games but added none the read had not already seen: GOG ignored the page number.
pub fn gog_repeated_page(listed: usize, new: usize) -> Option<Unread> {
    (listed > 0 && new == 0).then_some(Unread::Changed(Store::Gog, Why::RepeatedPage))
}

// --- Epic ------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EpicRecord {
    #[serde(rename = "catalogItemId")]
    pub catalog_item_id: Option<String>,
    #[serde(rename = "appName")]
    pub app_name: Option<String>,
}

#[derive(Deserialize, Default)]
struct EpicMeta {
    #[serde(rename = "nextCursor")]
    next_cursor: Option<String>,
    #[serde(rename = "stateToken")]
    state_token: Option<String>,
}

#[derive(Deserialize)]
struct EpicRaw {
    records: Option<Vec<EpicRecord>>,
    #[serde(default, rename = "responseMetadata")]
    response_metadata: Option<EpicMeta>,
}

/// One page of the Epic library service's `library/api/public/items`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicPage {
    pub records: Vec<EpicRecord>,
    /// The next page's cursor; none (or empty) on the last page.
    pub next_cursor: Option<String>,
    pub state_token: Option<String>,
}

/// A page needs both `records` and `responseMetadata`; without either Moth can't tell a last page
/// from a cut-off one.
pub fn epic_library_page(body: &str) -> Result<EpicPage, Unread> {
    let value = json(Store::Epic, body)?;
    if let Some(refusal) = refused(Store::Epic, &value) {
        return Err(refusal);
    }
    let raw: EpicRaw = serde_json::from_value(value).map_err(|_| Unread::Changed(Store::Epic, Why::Shape))?;
    let (Some(records), Some(meta)) = (raw.records, raw.response_metadata) else {
        return Err(Unread::Changed(Store::Epic, Why::Shape));
    };
    Ok(EpicPage { records, next_cursor: meta.next_cursor.filter(|c| !c.is_empty()), state_token: meta.state_token.filter(|t| !t.is_empty()) })
}

/// A cursor the read already followed.
pub fn epic_repeated_cursor() -> Unread {
    Unread::Changed(Store::Epic, Why::RepeatedPage)
}

// --- itch.io ---------------------------------------------------------------------------------------

/// The first owned-keys page, already read as JSON (a body that isn't JSON fails earlier, in
/// src-tauri's `key_http`, as the same changed answer). A page without an `owned_keys` list is a changed
/// answer, not an empty library. Later pages of another shape only end the read early (`itch.rs`).
pub fn itch_owned_keys(body: &Value) -> Result<OwnedKeys, Unread> {
    parse_owned_keys(body).ok_or_else(|| refused(Store::Itch, body).unwrap_or(Unread::Changed(Store::Itch, Why::Shape)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIGN_IN_PAGE: &str = include_str!("../testdata/store_sign_in_page.html");

    fn changed(store: Store, why: Why) -> Unread {
        Unread::Changed(store, why)
    }

    #[test]
    fn steam_reads_its_sample_answer_a_private_profile_and_an_empty_account() {
        let SteamOwned::Games(games) = steam_owned_games(include_str!("../testdata/steam_owned_games.json")).unwrap() else { panic!("games") };
        assert_eq!(games, vec![
            SteamOwnedGame { appid: 620, name: "Portal 2".into(), playtime_forever: 1312 },
            SteamOwnedGame { appid: 413_150, name: "Stardew Valley".into(), playtime_forever: 0 },
        ]);
        assert_eq!(steam_owned_games(include_str!("../testdata/steam_owned_private.json")), Ok(SteamOwned::Private), "private is not a changed format");
        assert_eq!(steam_owned_games(include_str!("../testdata/steam_owned_empty.json")), Ok(SteamOwned::Games(vec![])));
        assert_eq!(steam_owned_games("{}"), Ok(SteamOwned::Private), "an answer without the wrapper reads as before");
    }

    #[test]
    fn steam_answers_of_another_shape_are_changed() {
        assert_eq!(steam_owned_games(SIGN_IN_PAGE), Err(changed(Store::Steam, Why::NotJson)));
        assert_eq!(steam_owned_games(""), Err(changed(Store::Steam, Why::NotJson)));
        for body in [
            r#"{"response": {"games": {"620": {"name": "Portal 2"}}}}"#,
            r#"{"response": {"games": [{"appid": "620", "name": "Portal 2", "playtime_forever": 1}]}}"#,
            r#"{"response": {"games": [{"app_id": 620, "title": "Portal 2", "minutes": 1}]}}"#,
            r#"{"response": []}"#,
        ] {
            assert_eq!(steam_owned_games(body), Err(changed(Store::Steam, Why::Shape)), "{body}");
        }
    }

    #[test]
    fn gog_reads_its_sample_page() {
        let page = gog_library_page(include_str!("../testdata/gog_library_page.json"), 1).unwrap();
        assert_eq!((page.products.len(), page.total_pages), (2, 1));
        assert_eq!(page.products[0]["title"], "Hollow Knight");
        let empty = gog_library_page(r#"{"products": [], "totalPages": 1}"#, 1).unwrap();
        assert!(empty.products.is_empty(), "an empty last page is an empty library");
    }

    #[test]
    fn gog_answers_of_another_shape_are_changed_and_its_error_object_is_refused() {
        assert_eq!(gog_library_page(SIGN_IN_PAGE, 1), Err(changed(Store::Gog, Why::NotJson)));
        for body in ["{}", r#"{"items": [], "totalPages": 1}"#, r#"{"products": {}, "totalPages": 1}"#, r#"{"products": []}"#, r#"{"products": [], "totalPages": "3"}"#, r#"{"products": [], "totalPages": null}"#] {
            assert_eq!(gog_library_page(body, 1), Err(changed(Store::Gog, Why::Shape)), "{body}");
        }
        assert_eq!(gog_library_page(r#"{"products": [], "totalPages": 3}"#, 1), Err(changed(Store::Gog, Why::EmptyBeforeLast)));
        assert_eq!(gog_repeated_page(3, 0), Some(changed(Store::Gog, Why::RepeatedPage)));
        assert_eq!(gog_repeated_page(0, 0), None);
        assert_eq!(gog_repeated_page(3, 1), None);
        let refused = gog_library_page(r#"{"error": "invalid_token", "error_description": "The access token provided is invalid"}"#, 1).unwrap_err();
        assert_eq!(refused, Unread::Refused(Store::Gog, "invalid_token".into()));
        assert!(!refused.is_changed());
    }

    #[test]
    fn epic_reads_its_sample_page() {
        let page = epic_library_page(include_str!("../testdata/epic_library_page.json")).unwrap();
        assert_eq!(page.records.len(), 3);
        assert_eq!(page.records[0].catalog_item_id.as_deref(), Some("4fe75bbc5a674f4f9b356b5c90567da5"));
        assert_eq!(page.records[2].catalog_item_id, None, "a record without an item is kept for the caller to skip");
        assert_eq!((page.next_cursor.as_deref(), page.state_token.as_deref()), (Some("cGFnZS0y"), Some("sample-state")));
        let last = epic_library_page(r#"{"records": [], "responseMetadata": {"nextCursor": ""}}"#).unwrap();
        assert_eq!((last.records.len(), last.next_cursor), (0, None));
    }

    #[test]
    fn epic_answers_of_another_shape_are_changed_and_its_error_object_is_refused() {
        assert_eq!(epic_library_page(SIGN_IN_PAGE), Err(changed(Store::Epic, Why::NotJson)));
        for body in ["{}", r#"{"records": []}"#, r#"{"responseMetadata": {}}"#, r#"{"records": {}, "responseMetadata": {}}"#, r#"{"records": [{"catalogItemId": 7}], "responseMetadata": {}}"#, r#"{"items": [], "metadata": {}}"#] {
            assert_eq!(epic_library_page(body), Err(changed(Store::Epic, Why::Shape)), "{body}");
        }
        let body = r#"{"errorCode": "errors.com.epicgames.common.authentication.token_verification_failed", "errorMessage": "Sorry the token tok-SECRET is invalid"}"#;
        let refused = epic_library_page(body).unwrap_err();
        assert_eq!(refused, Unread::Refused(Store::Epic, "errors.com.epicgames.common.authentication.token_verification_failed".into()));
        assert!(!refused.log_text().contains("SECRET"));
        assert_eq!(epic_repeated_cursor(), changed(Store::Epic, Why::RepeatedPage));
    }

    #[test]
    fn itch_reads_its_sample_page() {
        let keys = itch_owned_keys(&serde_json::from_str(include_str!("../testdata/itch_owned_keys.json")).unwrap()).unwrap();
        assert_eq!(keys.keys, 2);
        assert_eq!(keys.games.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["A Short Hike"]);
        assert_eq!(keys.unreadable, ["itch:5678"], "a key without a title is owned, not a changed answer");
        assert!(itch_owned_keys(&serde_json::json!({"owned_keys": []})).unwrap().games.is_empty());
    }

    #[test]
    fn itch_answers_of_another_shape_are_changed_and_its_error_list_is_refused() {
        for body in [serde_json::json!({}), serde_json::json!({"keys": []}), serde_json::json!({"owned_keys": {}}), serde_json::json!([])] {
            assert_eq!(itch_owned_keys(&body).err(), Some(changed(Store::Itch, Why::Shape)), "{body}");
        }
        assert_eq!(itch_owned_keys(&serde_json::json!({"errors": ["invalid key"]})).err(), Some(Unread::Refused(Store::Itch, "invalid_key".into())));
    }

    #[test]
    fn log_texts_name_the_store_and_keep_the_wording_the_logs_had() {
        assert_eq!(changed(Store::Gog, Why::Shape).log_text(), "GOG sent a library page Moth could not read, so the reload was stopped.");
        assert_eq!(changed(Store::Gog, Why::EmptyBeforeLast).log_text(), "GOG sent an empty library page before the last one, so the reload was stopped.");
        assert_eq!(changed(Store::Gog, Why::RepeatedPage).log_text(), "GOG's library paging repeated a page, so the reload was stopped.");
        assert_eq!(changed(Store::Epic, Why::RepeatedPage).log_text(), "Epic's library paging repeated a page cursor, so the reload was stopped.");
        assert_eq!(changed(Store::Steam, Why::NotJson).log_text(), "Steam sent a library page Moth could not read, so the reload was stopped.");
        assert_eq!(Unread::Refused(Store::Itch, "invalid_key".into()).log_text(), "itch.io answered with an error (invalid_key), so the reload was stopped.");
        let long = refused(Store::Gog, &serde_json::json!({"error": "x".repeat(500)})).unwrap();
        assert!(matches!(&long, Unread::Refused(_, code) if code.len() == CODE_CHARS));
    }
}
