//! PlayStation trophies (G4), read the way the open-source `psn-api` library reads them (Sony publishes
//! none of this; UNVERIFIED against a live account, see src-tauri/README.md "Console achievements").
//! Pure: URLs, parsing, and how a title's trophies become a list.
//!
//! - `GET …/trophy/v1/users/me/trophyTitles?limit&offset`: the account's trophy sets
//!   (`trophyTitles[]` with `npCommunicationId`, `npServiceName`, `definedTrophies`, `earnedTrophies`),
//!   paged by `nextOffset`.
//! - `GET …/trophy/v1/users/me/titles/trophyTitles?npTitleIds=A,B` (at most 5 ids): links a game's
//!   title id (`PPSA01234_00`, what the play history lists) to its trophy set.
//! - `GET …/trophy/v1/npCommunicationIds/{id}/trophyGroups/all/trophies?npServiceName=…`: names,
//!   details and grades; the same under `…/users/me/…` gives `earned`, `earnedDateTime` and
//!   `trophyEarnedRate`. `npServiceName` is `trophy` for PS3/PS4/Vita sets and `trophy2` for PS5.

use serde_json::Value;

use crate::console_achievements::{day_of, percent, text, Item};
use crate::unofficial::ParseError;

pub const TROPHY_BASE: &str = "https://m.np.playstation.com/api/trophy";
/// Titles per `npTitleIds` call: Sony answers "Bad Request" above five.
pub const LINK_BATCH: usize = 5;
/// Trophy sets per page of the account's list (`psn-api` says 800 is the most).
pub const SETS_PAGE: u32 = 800;
pub const MAX_SET_PAGES: u32 = 10;

/// One trophy set as the account's list or a link answer gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrophySet {
    pub np_communication_id: String,
    /// `trophy` or `trophy2`.
    pub service: String,
    pub defined: u32,
    pub earned: u32,
}

fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Bronze, silver, gold and platinum added up.
fn count(v: Option<&Value>) -> u32 {
    let Some(v) = v else { return 0 };
    ["bronze", "silver", "gold", "platinum"].iter().filter_map(|k| v.get(*k)?.as_u64()).map(|n| n.min(10_000) as u32).sum()
}

fn set_of(v: &Value) -> Option<TrophySet> {
    let id = v.get("npCommunicationId")?.as_str().filter(|i| id_ok(i))?.to_string();
    let service = match v.get("npServiceName").and_then(Value::as_str) {
        Some("trophy") => "trophy",
        Some("trophy2") => "trophy2",
        _ => return None,
    };
    Some(TrophySet { np_communication_id: id, service: service.into(), defined: count(v.get("definedTrophies")), earned: count(v.get("earnedTrophies")) })
}

fn json(body: &str) -> Result<Value, ParseError> {
    serde_json::from_str(body).map_err(|_| ParseError::NotJson)
}

/// The `npTitleIds` query of one link call: at most `LINK_BATCH` title ids, upper case as Sony writes them.
pub fn link_batches(title_ids: &[String]) -> Vec<String> {
    let ids: Vec<String> = title_ids.iter().filter(|i| id_ok(i)).map(|i| i.to_ascii_uppercase()).collect();
    ids.chunks(LINK_BATCH).map(|c| c.join(",")).collect()
}

/// A link answer: each asked title id (upper case) with its trophy set, or `None` when it has none
/// (never played with trophies synced, or an app).
pub fn parse_links(body: &str) -> Result<Vec<(String, Option<TrophySet>)>, ParseError> {
    let v = json(body)?;
    let rows = v.get("titles").and_then(Value::as_array).ok_or_else(|| ParseError::Shape("the trophy link answer had no titles list".into()))?;
    Ok(rows
        .iter()
        .filter_map(|r| {
            let id = r.get("npTitleId")?.as_str().filter(|i| id_ok(i))?.to_ascii_uppercase();
            let set = r.get("trophyTitles").and_then(Value::as_array).and_then(|s| s.iter().find_map(set_of));
            Some((id, set))
        })
        .collect())
}

/// One page of the account's trophy sets, and the next page's offset.
pub fn parse_sets(body: &str) -> Result<(Vec<TrophySet>, Option<u32>), ParseError> {
    let v = json(body)?;
    let rows = v.get("trophyTitles").and_then(Value::as_array).ok_or_else(|| ParseError::Shape("the trophy list had no trophyTitles".into()))?;
    let next = v.get("nextOffset").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
    Ok((rows.iter().filter_map(set_of).collect(), next))
}

/// A trophy's id as text (`trophyId` is a number).
fn trophy_id(t: &Value) -> Option<String> {
    match t.get("trophyId")? {
        Value::Number(n) => n.as_u64().map(|n| n.to_string()),
        Value::String(s) if !s.is_empty() && s.len() <= 12 && s.bytes().all(|b| b.is_ascii_digit()) => Some(s.clone()),
        _ => None,
    }
}

fn trophies(body: &str) -> Result<Vec<Value>, ParseError> {
    let v = json(body)?;
    v.get("trophies").and_then(Value::as_array).cloned().ok_or_else(|| ParseError::Shape("the trophy answer had no trophies list".into()))
}

/// A title's trophies: the set's definitions (names, details, grades) joined with the account's
/// earned state (earned, day, earned rate) by trophy id. A trophy the earned list lacks is not earned;
/// one only the earned list has keeps its id without a name.
pub fn parse_trophies(definitions: &str, earned: &str) -> Result<Vec<Item>, ParseError> {
    let defs = trophies(definitions)?;
    let mine = trophies(earned)?;
    let mut items: Vec<Item> = vec![];
    for d in &defs {
        let Some(id) = trophy_id(d) else { continue };
        if items.iter().any(|i| i.id == id) {
            continue;
        }
        items.push(Item { id, name: text(d.get("trophyName"), 200), description: text(d.get("trophyDetail"), 500), kind: text(d.get("trophyType"), 20), ..Default::default() });
    }
    for e in &mine {
        let Some(id) = trophy_id(e) else { continue };
        let pos = match items.iter().position(|i| i.id == id) {
            Some(p) => p,
            None => {
                items.push(Item { id: id.clone(), kind: text(e.get("trophyType"), 20), ..Default::default() });
                items.len() - 1
            }
        };
        let item = &mut items[pos];
        item.unlocked = e.get("earned").and_then(Value::as_bool).unwrap_or(false);
        item.unlocked_on = if item.unlocked { day_of(e.get("earnedDateTime")) } else { None };
        item.percent = percent(e.get("trophyEarnedRate"));
    }
    items.sort_by_key(|i| i.id.parse::<u64>().unwrap_or(u64::MAX));
    Ok(items)
}

pub fn sets_url(base: &str) -> String {
    format!("{base}/v1/users/me/trophyTitles")
}

pub fn links_url(base: &str) -> String {
    format!("{base}/v1/users/me/titles/trophyTitles")
}

pub fn definitions_url(base: &str, set: &TrophySet) -> String {
    format!("{base}/v1/npCommunicationIds/{}/trophyGroups/all/trophies", set.np_communication_id)
}

pub fn earned_url(base: &str, set: &TrophySet) -> String {
    format!("{base}/v1/users/me/npCommunicationIds/{}/trophyGroups/all/trophies", set.np_communication_id)
}

/// The link kept on an `achievements.json` entry, so a title is linked once.
pub fn set_json(set: &TrophySet) -> Value {
    serde_json::json!({"id": set.np_communication_id, "service": set.service})
}

pub fn set_from_json(v: Option<&Value>) -> Option<TrophySet> {
    let v = v?;
    let id = v.get("id")?.as_str().filter(|i| id_ok(i))?.to_string();
    let service = v.get("service")?.as_str().filter(|s| matches!(*s, "trophy" | "trophy2"))?.to_string();
    Some(TrophySet { np_communication_id: id, service, defined: 0, earned: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINKS: &str = r#"{"titles":[
        {"npTitleId":"PPSA01234_00","trophyTitles":[{"npServiceName":"trophy2","npCommunicationId":"NPWR20188_00","trophySetVersion":"01.00","trophyTitleName":"Elden Ring","hasTrophyGroups":false,
          "definedTrophies":{"bronze":30,"silver":7,"gold":4,"platinum":1},"progress":40,"earnedTrophies":{"bronze":12,"silver":2,"gold":1,"platinum":0},"hiddenFlag":false,"lastUpdatedDateTime":"2026-11-10T21:00:00Z"}]},
        {"npTitleId":"CUSA00001_00","trophyTitles":[]},
        {"npTitleId":"../x","trophyTitles":[]}
    ]}"#;

    #[test]
    fn title_ids_link_to_their_trophy_set_five_at_a_time() {
        let ids: Vec<String> = (1..=7).map(|i| format!("ppsa0000{i}_00")).chain(["bad id".to_string()]).collect();
        let batches = link_batches(&ids);
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0], "PPSA00001_00,PPSA00002_00,PPSA00003_00,PPSA00004_00,PPSA00005_00");
        let links = parse_links(LINKS).unwrap();
        assert_eq!(links.len(), 2);
        assert_eq!(links[0], ("PPSA01234_00".into(), Some(TrophySet { np_communication_id: "NPWR20188_00".into(), service: "trophy2".into(), defined: 42, earned: 15 })));
        assert_eq!(links[1], ("CUSA00001_00".into(), None));
        assert_eq!(parse_links("{}"), Err(ParseError::Shape("the trophy link answer had no titles list".into())));
        assert_eq!(parse_links("<html>"), Err(ParseError::NotJson));
        assert_eq!(set_from_json(Some(&set_json(&links[0].1.clone().unwrap()))).unwrap().np_communication_id, "NPWR20188_00");
    }

    #[test]
    fn the_account_list_pages_and_skips_sets_it_cannot_use() {
        let body = r#"{"trophyTitles":[
            {"npServiceName":"trophy","npCommunicationId":"NPWR10000_00","definedTrophies":{"bronze":10,"silver":2,"gold":1,"platinum":1},"earnedTrophies":{"bronze":10,"silver":2,"gold":1,"platinum":1}},
            {"npServiceName":"trophy3","npCommunicationId":"NPWR10001_00"},
            {"npServiceName":"trophy2"}
        ],"totalItemCount":1200,"nextOffset":800}"#;
        let (sets, next) = parse_sets(body).unwrap();
        assert_eq!((sets.len(), sets[0].earned, next), (1, 14, Some(800)));
        assert!(parse_sets(r#"{"error":{"message":"x"}}"#).is_err());
    }

    #[test]
    fn definitions_and_earned_state_join_by_trophy_id() {
        let defs = r#"{"trophySetVersion":"01.00","hasTrophyGroups":false,"totalItemCount":3,"trophies":[
            {"trophyId":0,"trophyHidden":false,"trophyType":"platinum","trophyName":"Elden Lord","trophyDetail":"All trophies","trophyGroupId":"default"},
            {"trophyId":1,"trophyHidden":false,"trophyType":"bronze","trophyName":"Shardbearer","trophyDetail":"Defeat a shardbearer","trophyGroupId":"default"},
            {"trophyId":2,"trophyHidden":true,"trophyType":"gold","trophyName":"Secret","trophyGroupId":"default"},
            {"trophyHidden":true,"trophyName":"No id"}
        ]}"#;
        let earned = r#"{"trophySetVersion":"01.00","hasTrophyGroups":false,"lastUpdatedDateTime":"2026-11-10T21:00:00Z","totalItemCount":4,"trophies":[
            {"trophyId":1,"trophyHidden":false,"earned":true,"earnedDateTime":"2026-11-10T21:00:00Z","trophyType":"bronze","trophyRare":3,"trophyEarnedRate":"51.2"},
            {"trophyId":0,"trophyHidden":false,"earned":false,"trophyType":"platinum","trophyRare":0,"trophyEarnedRate":"4.6"},
            {"trophyId":"2","earned":true,"trophyEarnedRate":"nope"},
            {"trophyId":3,"earned":true,"earnedDateTime":"2026-11-11T09:00:00Z","trophyType":"silver","trophyEarnedRate":"12.0"}
        ]}"#;
        let items = parse_trophies(defs, earned).unwrap();
        assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["0", "1", "2", "3"]);
        assert_eq!((items[0].name.as_deref(), items[0].unlocked, items[0].percent, items[0].kind.as_deref()), (Some("Elden Lord"), false, Some(4.6), Some("platinum")));
        assert_eq!((items[1].unlocked, items[1].unlocked_on.as_deref(), items[1].percent), (true, Some("2026-11-10"), Some(51.2)));
        assert_eq!((items[2].unlocked, items[2].unlocked_on.as_deref(), items[2].percent), (true, None, None));
        assert_eq!((items[3].name.as_deref(), items[3].unlocked), (None, true), "earned but not in the definitions: kept by id");
        assert!(parse_trophies("{}", earned).is_err());
        assert!(parse_trophies(defs, "nope").is_err());
    }
}
