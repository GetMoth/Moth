//! Reading OpenXBL's answers (a third-party gateway to Xbox Live). The shapes below are what
//! OpenXBL v2 is believed to return and are UNVERIFIED against a live account: `account` as the
//! Xbox profile document, `achievements` as `{"titles": [...]}`. Everything is read defensively,
//! so a missing or odd field skips that title and never panics; a field that isn't there means
//! "not reported" (hours unknown, never a guess of zero).

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde_json::{json, Value};

use crate::console_achievements::{day_of, percent, text, Item};

use crate::json_read::{clean_text, scalar_text};
use crate::stores::Store;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XboxAccount {
    pub xuid: String,
    pub gamertag: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XboxAchievements {
    pub unlocked: u32,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XboxTitle {
    pub title_id: String,
    pub name: String,
    /// Lifetime minutes when OpenXBL returned a usable number; `None` when it said nothing (unknown,
    /// never zero).
    pub minutes: Option<i64>,
    pub achievements: Option<XboxAchievements>,
    /// `titleHistory.lastTimePlayed` (titlehub's answer; OpenXBL passes the same through).
    pub last_played: Option<DateTime<Utc>>,
    /// `type` is `Game`, or absent on a title that earns achievements: apps (Netflix) are not games.
    pub is_game: bool,
    /// The title earns Xbox achievements: a total or a total gamerscore above 0 (`totalAchievements`
    /// is often 0 on recent games, the gamerscore is not).
    pub has_achievements: bool,
    /// Every device is `Win32`: a game the Xbox PC app saw launched from another store (Steam, Epic).
    pub other_store: bool,
    /// `currentAchievements`, also when the total is not given.
    pub unlocked_count: u32,
}

/// More than a person could play (about 9.5 years nonstop): a value past this is a unit mix-up.
const MAX_MINUTES: f64 = 5_000_000.0;

fn text_id(v: &Value) -> Option<String> {
    scalar_text(v).filter(|text| !text.is_empty() && text.len() <= 40 && text.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn number(v: &Value) -> Option<f64> {
    let n = match v {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    (n.is_finite() && n >= 0.0).then_some(n)
}

fn whole_count(v: Option<&Value>) -> Option<u32> {
    let n = number(v?)?;
    (n <= f64::from(u32::MAX)).then_some(n as u32)
}

fn setting<'a>(user: &'a Value, name: &str) -> Option<&'a Value> {
    user.get("settings")?.as_array()?.iter().find(|s| s.get("id").and_then(Value::as_str) == Some(name))?.get("value")
}

/// The profile document (`profileUsers[0]` with `id` and a `Gamertag` setting), or a flat
/// `{"xuid", "gamertag"}`.
pub fn parse_account(body: &Value) -> Option<XboxAccount> {
    let user = body.get("profileUsers").and_then(Value::as_array).and_then(|u| u.first()).unwrap_or(body);
    let xuid = user.get("id").or_else(|| user.get("xuid")).and_then(text_id)?;
    let tag = clean_text(setting(user, "Gamertag").or_else(|| setting(user, "ModernGamertag")).or_else(|| user.get("gamertag")), 60);
    Some(XboxAccount { gamertag: tag.unwrap_or_else(|| xuid.clone()), xuid })
}

/// A named stat in a `stats` list (`[{"name": "MinutesPlayed", "value": "120"}]`).
fn stat(stats: &Value, name: &str) -> Option<f64> {
    stats.as_array()?.iter().find(|s| s.get("name").and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case(name))).and_then(|s| s.get("value")).and_then(number)
}

fn plausible(n: Option<f64>) -> Option<f64> {
    n.filter(|m| *m <= MAX_MINUTES)
}

/// Minutes played, from the first field that holds a plausible number: `minutesPlayed`,
/// `timePlayed` (read as minutes), a `MinutesPlayed` stat, or the same inside `titleHistory`. Each
/// source is range-checked on its own, so one absurd value never hides a good one. `None` is
/// "not reported", which callers must not treat as zero hours.
pub fn minutes_played(title: &Value) -> Option<i64> {
    let direct = plausible(["minutesPlayed", "MinutesPlayed", "timePlayed"].iter().find_map(|k| plausible(title.get(*k).and_then(number))));
    let nested = || plausible(title.get("titleHistory").and_then(|h| ["minutesPlayed", "MinutesPlayed"].iter().find_map(|k| plausible(h.get(*k).and_then(number)))));
    let stats = || plausible(title.get("stats").and_then(|s| stat(s, "MinutesPlayed")));
    direct.or_else(nested).or_else(stats).map(|m| m.round() as i64)
}

fn achievements_of(title: &Value) -> Option<XboxAchievements> {
    let a = title.get("achievement")?;
    let total = whole_count(a.get("totalAchievements"))?;
    let unlocked = whole_count(a.get("currentAchievements")).unwrap_or(0).min(total);
    (total > 0).then_some(XboxAchievements { unlocked, total })
}

fn earns_achievements(t: &Value) -> bool {
    let a = t.get("achievement");
    let positive = |k: &str| a.and_then(|a| a.get(k)).and_then(number).is_some_and(|n| n > 0.0);
    positive("totalAchievements") || positive("totalGamerscore")
}

fn parse_title(t: &Value) -> Option<XboxTitle> {
    let title_id = t.get("titleId").and_then(text_id)?;
    let name = clean_text(t.get("name"), 200)?;
    let last_played = t.get("titleHistory").and_then(|h| h.get("lastTimePlayed")).and_then(Value::as_str).and_then(|d| DateTime::parse_from_rfc3339(d).ok()).map(|d| d.with_timezone(&Utc));
    let has_achievements = earns_achievements(t);
    let is_game = match t.get("type").and_then(Value::as_str) {
        Some(kind) => kind.eq_ignore_ascii_case("game"),
        None => has_achievements,
    };
    let devices: Vec<&str> = t.get("devices").and_then(Value::as_array).map(|d| d.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let other_store = !devices.is_empty() && devices.iter().all(|d| d.eq_ignore_ascii_case("win32"));
    let unlocked_count = whole_count(t.get("achievement").and_then(|a| a.get("currentAchievements"))).unwrap_or(0);
    Some(XboxTitle { title_id, name, minutes: minutes_played(t), achievements: achievements_of(t), last_played, is_game, has_achievements, other_store, unlocked_count })
}

/// A title the Microsoft sign-in route keeps in the library: a game, and not one the Xbox PC app only
/// saw launched from another store (kept when it earns Xbox achievements, a Microsoft game on Steam).
pub fn is_library_game(t: &XboxTitle) -> bool {
    t.is_game && !(t.other_store && !t.has_achievements)
}

/// What a title list held: the readable titles, the appids of rows that carry an id but could not
/// be read (no name), and how many rows had no usable id at all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XboxList {
    pub titles: Vec<XboxTitle>,
    pub unreadable: Vec<String>,
    pub skipped: usize,
    /// Each title's `displayImage` (`connector_art::xbox_images`), by appid.
    pub images: Vec<(String, String)>,
}

/// The titles of `{"titles": [...]}` (or a bare array), once per title id. `None` when the body is
/// neither (an error object, `{}`, a page of another shape): that is not an empty library.
pub fn parse_titles(body: &Value) -> Option<XboxList> {
    let body = unwrap_content(body);
    let list = body.get("titles").and_then(Value::as_array).or_else(|| body.as_array())?;
    let mut out = XboxList::default();
    let mut seen = HashSet::new();
    for row in list {
        match parse_title(row) {
            Some(t) => {
                if seen.insert(t.title_id.clone()) {
                    out.titles.push(t);
                }
            }
            None => match row.get("titleId").and_then(text_id) {
                Some(id) => out.unreadable.push(Store::Xbox.appid(&id)),
                None => out.skipped += 1,
            },
        }
    }
    out.images = crate::connector_art::xbox_images(body);
    Some(out)
}

pub fn appid(title: &XboxTitle) -> String {
    Store::Xbox.appid(&title.title_id)
}

/// OpenXBL sometimes wraps Xbox Live's answer as `{"content": …, "code": 200}`; both are read.
fn unwrap_content(body: &Value) -> &Value {
    body.get("content").filter(|c| c.is_object() || c.is_array()).unwrap_or(body)
}

/// One page of a title's achievements (Xbox One and later: `achievements.xboxlive.com/users/xuid(…)/
/// achievements?titleId=…`, contract 2, or OpenXBL's per-title route that passes it through) and the
/// continuation token of the next. `None` when the answer has no achievements list. An achievement is
/// unlocked when `progressState` is `Achieved`; its percentage is `rarity.currentPercentage`.
pub fn parse_title_achievements(body: &Value) -> Option<(Vec<Item>, Option<String>)> {
    let body = unwrap_content(body);
    let rows = body.get("achievements").and_then(Value::as_array)?;
    let mut items: Vec<Item> = vec![];
    for a in rows {
        let Some(id) = a.get("id").and_then(text_id) else { continue };
        if items.iter().any(|i| i.id == id) {
            continue;
        }
        let unlocked = a.get("progressState").and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("achieved"));
        let unlocked_on = if unlocked { day_of(a.get("progression").and_then(|p| p.get("timeUnlocked"))) } else { None };
        let description = text(if unlocked { a.get("description") } else { a.get("lockedDescription").or_else(|| a.get("description")) }, 500);
        items.push(Item { id, name: text(a.get("name"), 200), description, unlocked, unlocked_on, percent: percent(a.get("rarity").and_then(|r| r.get("currentPercentage"))), kind: None });
    }
    let next = body.get("pagingInfo").and_then(|p| p.get("continuationToken")).and_then(scalar_text).filter(|t| !t.is_empty() && t.len() <= 64 && t.bytes().all(|b| b.is_ascii_alphanumeric()));
    Some((items, next))
}

/// The body of one `userstats.xboxlive.com/batch` call asking each title's `MinutesPlayed` (as
/// Playnite's Xbox library asks it).
pub fn minutes_batch_body(xuid: &str, title_ids: &[String]) -> Value {
    let stats: Vec<Value> = title_ids.iter().map(|id| json!({"name": "MinutesPlayed", "titleid": id})).collect();
    json!({"arrangebyfield": "xuid", "xuids": [xuid], "stats": stats})
}

/// Titles per `MinutesPlayed` batch call.
pub const MINUTES_BATCH: usize = 50;

/// Each title's lifetime minutes from a batch answer (`statlistscollection[0].stats[]` with
/// `titleid`, `name` and the value as text). `None` when the answer has no stat list; a title the
/// answer leaves out, or whose value is not a plausible number, is simply missing.
pub fn parse_minutes_batch(body: &Value) -> Option<HashMap<String, i64>> {
    let lists = body.get("statlistscollection").and_then(Value::as_array)?;
    let mut out = HashMap::new();
    for list in lists {
        for s in list.get("stats").and_then(Value::as_array).into_iter().flatten() {
            if !s.get("name").and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case("MinutesPlayed")) {
                continue;
            }
            let Some(id) = s.get("titleid").or_else(|| s.get("titleId")).and_then(text_id) else { continue };
            if let Some(m) = plausible(s.get("value").and_then(number)) {
                out.insert(id, m.round() as i64);
            }
        }
    }
    Some(out)
}

/// The titles as the lifetime-minutes rule reads them (`psn::plan` with `XBOX_CATEGORY`): those with
/// minutes, and the appids of listed games without (never removed, never credited).
pub fn lifetime_titles(titles: &[XboxTitle], minutes: &HashMap<String, i64>) -> (Vec<crate::psn::Title>, Vec<String>) {
    let mut read = vec![];
    let mut unreadable = vec![];
    for t in titles {
        match minutes.get(&t.title_id) {
            Some(m) => read.push(crate::psn::Title { title_id: t.title_id.clone(), name: t.name.clone(), category: crate::psn::XBOX_CATEGORY.into(), minutes: *m, last_played: t.last_played }),
            None => unreadable.push(appid(t)),
        }
    }
    (read, unreadable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_account_comes_from_the_profile_document() {
        let body = json!({"profileUsers": [{"id": "2533274800000000", "settings": [{"id": "Gamertag", "value": "MothTag"}]}]});
        assert_eq!(parse_account(&body), Some(XboxAccount { xuid: "2533274800000000".into(), gamertag: "MothTag".into() }));
        assert_eq!(parse_account(&json!({"xuid": 77, "gamertag": "Flat"})).unwrap().gamertag, "Flat");
        assert_eq!(parse_account(&json!({"profileUsers": [{"id": "5"}]})).unwrap().gamertag, "5");
        for bad in [json!({}), json!({"profileUsers": []}), json!({"profileUsers": [{"settings": []}]}), json!({"xuid": "not an id"}), json!(null)] {
            assert!(parse_account(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn titles_parse_with_achievements_and_skip_what_is_incomplete() {
        let body = json!({"titles": [
            {"titleId": "1001", "name": "Halo", "displayImage": "https://example.invalid/x.png",
             "achievement": {"currentAchievements": 12, "totalAchievements": 50, "currentGamerscore": 100, "totalGamerscore": 1000, "progressPercentage": 24}},
            {"titleId": 1002, "name": "No achievements"},
            {"titleId": "1003", "name": "Odd counts", "achievement": {"currentAchievements": 90, "totalAchievements": 50}},
            {"titleId": "1004", "name": "Zero total", "achievement": {"currentAchievements": 0, "totalAchievements": 0}},
            {"titleId": "1001", "name": "Halo again"},
            {"name": "No id"},
            {"titleId": "1005"},
            {"titleId": "1006", "name": " "},
            42
        ]});
        let list = parse_titles(&body).unwrap();
        assert_eq!((list.unreadable.as_slice(), list.skipped), (["xbox:1005".to_string(), "xbox:1006".to_string()].as_slice(), 2));
        let titles = list.titles;
        let ids: Vec<&str> = titles.iter().map(|t| t.title_id.as_str()).collect();
        assert_eq!(ids, ["1001", "1002", "1003", "1004"]);
        assert_eq!(titles[0].achievements, Some(XboxAchievements { unlocked: 12, total: 50 }));
        assert_eq!(titles[1].achievements, None);
        assert_eq!(titles[2].achievements, Some(XboxAchievements { unlocked: 50, total: 50 }));
        assert_eq!(titles[3].achievements, None);
        assert_eq!(appid(&titles[0]), "xbox:1001");
        assert_eq!(parse_titles(&json!([{"titleId": "9", "name": "Bare"}])).unwrap().titles.len(), 1);
        assert!(parse_titles(&json!({"titles": []})).unwrap().titles.is_empty());
        for odd in [json!({"titles": "no"}), json!({}), json!({"error": "Unauthorized", "code": 401}), json!(null), json!("x")] {
            assert!(parse_titles(&odd).is_none(), "{odd}");
        }
    }

    #[test]
    fn minutes_come_from_the_first_plausible_field_and_never_from_junk() {
        let m = |v: Value| minutes_played(&v);
        assert_eq!(m(json!({"minutesPlayed": 90})), Some(90));
        assert_eq!(m(json!({"minutesPlayed": "125.4"})), Some(125));
        assert_eq!(m(json!({"timePlayed": 30})), Some(30));
        assert_eq!(m(json!({"stats": [{"name": "minutesplayed", "value": "600"}]})), Some(600));
        assert_eq!(m(json!({"titleHistory": {"minutesPlayed": 15}})), Some(15));
        assert_eq!(m(json!({"minutesPlayed": -5, "titleHistory": {"minutesPlayed": 15}})), Some(15));
        assert_eq!(m(json!({"minutesPlayed": 1e12, "stats": [{"name": "MinutesPlayed", "value": "600"}]})), Some(600), "one absurd source does not hide a good one");
        assert_eq!(m(json!({"minutesPlayed": 0})), Some(0));
        for none in [json!({}), json!({"minutesPlayed": -1}), json!({"minutesPlayed": "abc"}), json!({"minutesPlayed": null}), json!({"timePlayed": "2024-01-01T00:00:00Z"}), json!({"minutesPlayed": 1e12}), json!({"stats": "x"})] {
            assert_eq!(m(none.clone()), None, "{none}");
        }
    }


    /// titlehub's title history, trimmed from xbox-webapi-python's `titlehub_titlehistory.json` fixture
    /// with the `titleHistory` and `type` fields its live answer carries.
    const TITLEHUB: &str = r#"{"xuid":"2719584417856940","titles":[
        {"titleId":"1560034050","name":"Assassin's Creed® Syndicate","type":"Game","devices":["XboxOne"],
         "achievement":{"currentAchievements":22,"totalAchievements":0,"currentGamerscore":465,"totalGamerscore":1300,"progressPercentage":36.0,"sourceVersion":2},
         "titleHistory":{"lastTimePlayed":"2026-11-12T20:15:00.0000000Z","visible":true,"canHide":false}},
        {"titleId":"327370029","name":"Netflix","type":"App","devices":["XboxOne"],"titleHistory":{"lastTimePlayed":"2026-11-01T10:00:00Z"}},
        {"titleId":"1234","name":"Steam game","type":"Game","devices":["Win32"],"achievement":{"currentAchievements":0,"totalAchievements":0,"totalGamerscore":0}},
        {"titleId":"5678","name":"Microsoft game on Steam","type":"Game","devices":["Win32"],"achievement":{"currentAchievements":3,"totalAchievements":0,"totalGamerscore":1000}}
    ]}"#;

    #[test]
    fn titlehub_gives_last_played_and_tells_games_from_apps_and_other_stores() {
        let list = parse_titles(&serde_json::from_str(TITLEHUB).unwrap()).unwrap();
        let t = &list.titles;
        assert_eq!(t[0].last_played.map(|d| d.to_rfc3339()), Some("2026-11-12T20:15:00+00:00".into()));
        assert!(t[0].has_achievements && t[0].achievements.is_none(), "a zero total is not a count, the gamerscore says it has achievements");
        assert_eq!(t.iter().map(is_library_game).collect::<Vec<_>>(), [true, false, false, true]);
        let wrapped = json!({"content": serde_json::from_str::<Value>(TITLEHUB).unwrap(), "code": 200});
        assert_eq!(parse_titles(&wrapped).unwrap().titles.len(), 4, "OpenXBL's wrapper is read too");
    }

    #[test]
    fn a_titles_achievements_are_read_with_their_rarity_and_paging() {
        let body = json!({"achievements": [
            {"id": "5", "name": "Your Team is Your Weapon", "progressState": "Achieved", "progression": {"timeUnlocked": "2015-10-26T18:11:03.6689508Z"},
             "description": "Commanded your team.", "lockedDescription": "Command your team.", "rarity": {"currentCategory": "Common", "currentPercentage": 51.3}},
            {"id": "39", "name": "On My Mark", "progressState": "NotStarted", "progression": {"timeUnlocked": "0001-01-01T00:00:00.0000000Z"},
             "description": "Simultaneously assassinated two Elites.", "lockedDescription": "Simultaneously assassinate two Elites.", "rarity": {"currentPercentage": "3.4"}},
            {"id": "5", "name": "duplicate", "progressState": "Achieved"},
            {"name": "no id"}
        ], "pagingInfo": {"continuationToken": "32", "totalRecords": 73}});
        let (items, next) = parse_title_achievements(&body).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!((items[0].unlocked, items[0].unlocked_on.as_deref(), items[0].percent, items[0].description.as_deref()), (true, Some("2015-10-26"), Some(51.3), Some("Commanded your team.")));
        assert_eq!((items[1].unlocked, items[1].unlocked_on.as_deref(), items[1].percent, items[1].description.as_deref()), (false, None, Some(3.4), Some("Simultaneously assassinate two Elites.")));
        assert_eq!(next.as_deref(), Some("32"));
        let last = json!({"content": {"achievements": [], "pagingInfo": {"continuationToken": null}}});
        assert_eq!(parse_title_achievements(&last), Some((vec![], None)));
        for odd in [json!({}), json!({"error": "x"}), json!(null)] {
            assert!(parse_title_achievements(&odd).is_none(), "{odd}");
        }
    }

    #[test]
    fn minutes_played_come_from_a_userstats_batch() {
        let body = minutes_batch_body("2533274800000000", &["1717113201".into(), "219630713".into()]);
        assert_eq!(body["stats"][1], json!({"name": "MinutesPlayed", "titleid": "219630713"}));
        assert_eq!(body["xuids"], json!(["2533274800000000"]));
        let answer = json!({"statlistscollection": [{"arrangebyfield": "xuid", "arrangebyfieldid": "2533274800000000", "stats": [
            {"xuid": "2533274800000000", "scid": "x", "titleid": "1717113201", "name": "MinutesPlayed", "type": "Integer", "value": "1250"},
            {"titleid": "219630713", "name": "MinutesPlayed", "value": "not a number"},
            {"titleid": "42", "name": "ChestsCashedIn", "value": "5"},
            {"titleid": "43", "name": "MinutesPlayed", "value": "99999999999"}
        ]}]});
        assert_eq!(parse_minutes_batch(&answer).unwrap(), HashMap::from([("1717113201".to_string(), 1250)]));
        assert!(parse_minutes_batch(&json!({"groups": []})).is_none());
        let titles = parse_titles(&serde_json::from_str(TITLEHUB).unwrap()).unwrap().titles;
        let (read, unreadable) = lifetime_titles(&titles[..2], &HashMap::from([("1560034050".to_string(), 600)]));
        assert_eq!((read[0].appid(), read[0].device(), read[0].minutes), ("xbox:1560034050".to_string(), "Xbox", 600));
        assert_eq!(unreadable, ["xbox:327370029"]);
    }
}
