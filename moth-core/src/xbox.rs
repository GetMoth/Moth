//! Reading OpenXBL's answers (a third-party gateway to Xbox Live). The shapes below are what
//! OpenXBL v2 is believed to return and are UNVERIFIED against a live account: `account` as the
//! Xbox profile document, `achievements` as `{"titles": [...]}`. Everything is read defensively,
//! so a missing or odd field skips that title and never panics; a field that isn't there means
//! "not reported" (hours unknown, never a guess of zero).

use std::collections::HashSet;

use serde_json::Value;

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

fn parse_title(t: &Value) -> Option<XboxTitle> {
    let title_id = t.get("titleId").and_then(text_id)?;
    let name = clean_text(t.get("name"), 200)?;
    Some(XboxTitle { title_id, name, minutes: minutes_played(t), achievements: achievements_of(t) })
}

/// What a title list held: the readable titles, the appids of rows that carry an id but could not
/// be read (no name), and how many rows had no usable id at all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XboxList {
    pub titles: Vec<XboxTitle>,
    pub unreadable: Vec<String>,
    pub skipped: usize,
}

/// The titles of `{"titles": [...]}` (or a bare array), once per title id. `None` when the body is
/// neither (an error object, `{}`, a page of another shape): that is not an empty library.
pub fn parse_titles(body: &Value) -> Option<XboxList> {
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
    Some(out)
}

pub fn appid(title: &XboxTitle) -> String {
    Store::Xbox.appid(&title.title_id)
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
}
