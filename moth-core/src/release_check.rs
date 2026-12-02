//! Release dates for wishlist games and DLC from any store, not only Steam: the reading of GOG's and
//! Steam's answers and the rules for what is kept in `release_dates.json`. Pure: answers, entries and
//! `today` come in as arguments; the HTTP is `src-tauri/src/release_check.rs`. See src-tauri/README.md
//! "Release dates".

use chrono::NaiveDate;
use serde_json::{json, Map, Value};

use crate::planner::parse_steam_release_date;

/// Steam's own text for a calendar day ("Mar 12, 2027"), so every reader of `release_dates.json`
/// understands a date that came from another store.
pub fn steam_text(day: NaiveDate) -> String {
    day.format("%b %-d, %Y").to_string()
}

/// Whether a release entry is asked about today: nothing is cached yet, or it was not asked today and
/// its date is still ahead, or not a calendar date yet, or Steam still says "coming soon". One that is
/// out is never asked again.
pub fn due(entry: Option<&Value>, today: NaiveDate) -> bool {
    let Some(entry) = entry else { return true };
    if entry.get("fetched_at").and_then(Value::as_str) == Some(today.to_string().as_str()) {
        return false;
    }
    let coming_soon = entry.get("coming_soon").and_then(Value::as_bool).unwrap_or(true);
    match entry.get("date").and_then(Value::as_str).and_then(parse_steam_release_date) {
        Some(d) => coming_soon || d > today,
        None => true,
    }
}

/// What GOG's `api.gog.com/products/<id>` says: `Some(Some(day))` a release day, `Some(None)` no
/// date yet, `None` an answer that is not a product.
pub fn gog_product(body: &Value) -> Option<GogProduct> {
    let obj = body.as_object()?;
    obj.get("id")?;
    let day = obj.get("release_date").and_then(Value::as_str).and_then(|s| NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok());
    let dlc = obj.get("game_type").and_then(Value::as_str) == Some("dlc");
    Some(GogProduct { day, dlc })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GogProduct {
    pub day: Option<NaiveDate>,
    pub dlc: bool,
}

/// The Steam appid of the one store-search result whose name is the same as `name` once both are
/// normalised (`lutris_match::normalise`: case, punctuation and articles go, every other word stays).
/// `Some(None)`: no such result, or two different apps with that name. `None`: not a search answer.
pub fn steam_search_match(body: &Value, name: &str) -> Option<Option<String>> {
    let items = body.get("items")?.as_array()?;
    let wanted = crate::lutris_match::normalise(name);
    if wanted.is_empty() {
        return Some(None);
    }
    let mut ids: Vec<String> = items
        .iter()
        .filter(|i| i.get("type").and_then(Value::as_str).is_none_or(|t| t == "app"))
        .filter(|i| i.get("name").and_then(Value::as_str).is_some_and(|n| crate::lutris_match::normalise(n) == wanted))
        .filter_map(|i| i.get("id").and_then(|v| v.as_u64().map(|n| n.to_string()).or_else(|| v.as_str().filter(|s| crate::stores::is_steam_appid(s)).map(String::from))))
        .collect();
    ids.sort();
    ids.dedup();
    Some(if ids.len() == 1 { ids.pop() } else { None })
}

/// The game a Steam DLC belongs to, from appdetails' `fullgame` (appid and name).
pub fn steam_fullgame(data: &Value) -> Option<Base> {
    let full = data.get("fullgame")?;
    let appid = full.get("appid").and_then(|v| v.as_str().map(String::from).or_else(|| v.as_u64().map(|n| n.to_string())))?;
    let name = full.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty())?;
    crate::stores::is_steam_appid(&appid).then(|| Base { appid, name: name.to_string() })
}

/// The base game of a DLC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Base {
    pub appid: String,
    pub name: String,
}

impl Base {
    pub fn to_json(&self) -> Value {
        json!({"appid": self.appid, "name": self.name})
    }

    pub fn from_json(v: &Value) -> Option<Base> {
        Some(Base { appid: v.get("appid")?.as_str()?.to_string(), name: v.get("name")?.as_str()?.to_string() })
    }
}

/// What one step of a check gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step<T> {
    /// The step was not needed or could not be asked (no GOG id, an earlier step already had a date).
    Skipped,
    /// The request failed: nothing is concluded from it.
    Failed,
    Answered(T),
}

/// The Steam game found for an item from another store.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SteamFound {
    /// `None`: no Steam game has this name.
    pub appid: Option<String>,
    /// Steam's text and its `coming_soon` flag, when appdetails had a `release_date`.
    pub release: Option<(String, bool)>,
    pub base: Option<Base>,
    pub dlc: bool,
}

/// The `release_dates.json` entry after a check of an item from another store, or `None` when nothing
/// is written (a step failed and none gave a date). Rules, in order:
/// - the item's own store (`own`) gave a calendar day: that day;
/// - else the same-named Steam game gave one: Steam's text and flag;
/// - else, when every step answered: "no date yet" (Steam's own words if it had some, such as
///   "Coming soon"), except that a calendar day already known and still ahead is kept, so a lookup that
///   finds less never wipes a known date.
///
/// The Steam appid found, the DLC's base game and whether it is a DLC are kept across checks.
pub fn entry_after(old: Option<&Value>, own: &Step<GogProduct>, steam: &Step<SteamFound>, today: NaiveDate) -> Option<Value> {
    let mut entry: Map<String, Value> = Map::new();
    for key in ["steam_appid", "base", "dlc"] {
        if let Some(v) = old.and_then(|o| o.get(key)) {
            entry.insert(key.to_string(), v.clone());
        }
    }
    if let Step::Answered(found) = steam {
        if let Some(id) = &found.appid {
            entry.insert("steam_appid".into(), json!(id));
        }
        if let Some(b) = &found.base {
            entry.insert("base".into(), b.to_json());
        }
        if found.dlc {
            entry.insert("dlc".into(), json!(true));
        }
    }
    if let Step::Answered(p) = own {
        if p.dlc {
            entry.insert("dlc".into(), json!(true));
        }
    }
    let steam_day = match steam {
        Step::Answered(SteamFound { release: Some((text, coming_soon)), .. }) => parse_steam_release_date(text).map(|_| (text.clone(), *coming_soon)),
        _ => None,
    };
    let (date, coming_soon, source) = match (own, steam_day) {
        (Step::Answered(GogProduct { day: Some(d), .. }), _) => (steam_text(*d), *d > today, "gog"),
        (_, Some((text, coming_soon))) => (text, coming_soon, "steam"),
        _ if matches!(own, Step::Failed) || matches!(steam, Step::Failed) => return None,
        _ => {
            let kept = old.and_then(|o| Some((o.get("date")?.as_str()?, o.get("coming_soon").and_then(Value::as_bool).unwrap_or(true), o.get("source").and_then(Value::as_str).unwrap_or(""))));
            match kept.filter(|(d, _, _)| parse_steam_release_date(d).is_some_and(|d| d > today)) {
                Some((d, cs, src)) => (d.to_string(), cs, if src.is_empty() { "steam" } else { src }),
                None => match steam {
                    Step::Answered(SteamFound { release: Some((text, cs)), .. }) => (text.clone(), *cs, "steam"),
                    _ => (String::new(), true, ""),
                },
            }
        }
    };
    entry.insert("date".into(), json!(date));
    entry.insert("coming_soon".into(), json!(coming_soon));
    entry.insert("fetched_at".into(), json!(today.to_string()));
    if !source.is_empty() {
        entry.insert("source".into(), json!(source));
    }
    Some(Value::Object(entry))
}

/// One wishlist game or DLC not out yet, for the goal picker ("finish these before that release").
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UpcomingRelease {
    /// The release's own appid (`gog:1179418179`, `5006530`): what `setGoalBefore` takes.
    pub appid: String,
    pub name: String,
    /// Store display name: "Steam", "GOG", "Epic", "Local"...
    pub store: String,
    /// `YYYY-MM-DD`; `None` while it has no date yet (Moth checks every day).
    pub release_date: Option<String>,
    /// A DLC (or expansion) rather than a game.
    pub dlc: bool,
    /// The game a DLC belongs to (Steam's `fullgame`, or the owned game Steam lists it under).
    pub base_appid: Option<String>,
    pub base_name: Option<String>,
    /// That base game's appid in the person's library (not the wishlist), when they own it: the same appid,
    /// or a game with the same name once normalised.
    pub base_library_appid: Option<String>,
    /// On the person's wishlist; `false` for a DLC of an owned game that Steam lists.
    pub on_wishlist: bool,
}

/// What the list is built from: a wishlist item or a listed DLC, with its stored release text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpcomingIn {
    pub appid: String,
    pub name: String,
    pub raw_date: Option<String>,
    pub coming_soon: Option<bool>,
    pub dlc: bool,
    pub base: Option<Base>,
    pub on_wishlist: bool,
}

/// The releases not out yet, soonest first, the undated last (then by name); an appid listed twice
/// is kept once (the wishlist entry wins). `owned` is the library's games (appid, name), wishlist left out.
pub fn upcoming(items: Vec<UpcomingIn>, owned: &[(String, String)], today: NaiveDate) -> Vec<UpcomingRelease> {
    use crate::finish_release::{release_pick, Pick};
    let owned_keys: Vec<(&str, String)> = owned.iter().map(|(a, n)| (a.as_str(), crate::lutris_match::normalise(n))).collect();
    let in_library = |b: &Base| -> Option<String> {
        let key = crate::lutris_match::normalise(&b.name);
        owned_keys.iter().find(|(a, _)| *a == b.appid).or_else(|| owned_keys.iter().find(|(_, n)| !key.is_empty() && *n == key)).map(|(a, _)| a.to_string())
    };
    let mut items = items;
    items.sort_by_key(|i| !i.on_wishlist);
    let mut seen = std::collections::HashSet::new();
    let mut rows: Vec<(Option<NaiveDate>, UpcomingRelease)> = items
        .into_iter()
        .filter(|i| seen.insert(i.appid.clone()))
        .filter_map(|i| {
            let day = match release_pick(i.raw_date.as_deref(), i.coming_soon, today) {
                Pick::Day(d) => Some(d),
                Pick::NoDateYet => None,
                Pick::Out => return None,
            };
            let row = UpcomingRelease {
                store: crate::stores::store_of(&i.appid).to_string(),
                release_date: day.map(|d| d.to_string()),
                dlc: i.dlc || i.base.is_some(),
                base_library_appid: i.base.as_ref().and_then(&in_library),
                base_appid: i.base.as_ref().map(|b| b.appid.clone()),
                base_name: i.base.map(|b| b.name),
                on_wishlist: i.on_wishlist,
                appid: i.appid,
                name: i.name,
            };
            Some((day, row))
        })
        .collect();
    rows.sort_by(|a, b| (a.0.is_none(), a.0, &a.1.name, &a.1.appid).cmp(&(b.0.is_none(), b.0, &b.1.name, &b.1.appid)));
    rows.into_iter().map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    const TODAY: (i32, u32, u32) = (2026, 11, 19);

    fn today() -> NaiveDate {
        d(TODAY.0, TODAY.1, TODAY.2)
    }

    #[test]
    fn a_day_from_another_store_is_written_the_way_steam_writes_it() {
        assert_eq!(steam_text(d(2027, 3, 5)), "Mar 5, 2027");
        assert_eq!(parse_steam_release_date(&steam_text(d(2027, 3, 5))), Some(d(2027, 3, 5)));
    }

    #[test]
    fn an_item_is_asked_once_a_day_until_it_is_out() {
        let t = today();
        assert!(due(None, t));
        assert!(!due(Some(&json!({"date": "", "coming_soon": true, "fetched_at": "2026-11-19"})), t), "already asked today");
        assert!(due(Some(&json!({"date": "", "coming_soon": true, "fetched_at": "2026-11-18"})), t), "no date yet");
        assert!(due(Some(&json!({"date": "Mar 12, 2027", "coming_soon": true, "fetched_at": "2026-11-18"})), t), "still ahead");
        assert!(!due(Some(&json!({"date": "Jan 2, 2020", "coming_soon": false, "fetched_at": "2026-11-18"})), t), "out");
    }

    #[test]
    fn gogs_product_answer_gives_the_day_or_no_date() {
        assert_eq!(gog_product(&json!({"id": 1, "release_date": "2027-03-12T00:00:00+0200", "game_type": "dlc"})), Some(GogProduct { day: Some(d(2027, 3, 12)), dlc: true }));
        assert_eq!(gog_product(&json!({"id": 1179418179, "release_date": null, "game_type": "dlc"})), Some(GogProduct { day: None, dlc: true }));
        assert_eq!(gog_product(&json!({"id": 1, "release_date": "soon"})), Some(GogProduct { day: None, dlc: false }));
        assert_eq!(gog_product(&json!({"error": "not found"})), None);
        assert_eq!(gog_product(&json!([])), None);
    }

    #[test]
    fn the_steam_search_takes_only_an_exact_name_and_never_guesses_between_two() {
        let body = json!({"total": 3, "items": [
            {"type": "app", "name": "The Witcher 3: Wild Hunt", "id": 292030},
            {"type": "app", "name": "The Witcher 3: Wild Hunt – Songs of the Past", "id": 5006530},
            {"type": "app", "name": "The Witcher 3: Wild Hunt - Hearts of Stone", "id": 378649}
        ]});
        assert_eq!(steam_search_match(&body, "The Witcher 3: Wild Hunt — Songs of the Past"), Some(Some("5006530".into())));
        assert_eq!(steam_search_match(&body, "Witcher 3 Songs of the Past"), Some(None), "close is not the same");
        assert_eq!(steam_search_match(&body, "The Witcher 3: Wild Hunt - Blood and Wine"), Some(None));
        let twice = json!({"items": [{"type": "app", "name": "Doom", "id": 1}, {"type": "app", "name": "DOOM", "id": 2}]});
        assert_eq!(steam_search_match(&twice, "Doom"), Some(None));
        assert_eq!(steam_search_match(&json!({"nope": 1}), "Doom"), None);
        assert_eq!(steam_search_match(&body, "™"), Some(None), "an empty name matches nothing");
    }

    #[test]
    fn a_dlcs_base_game_comes_from_fullgame() {
        let data = json!({"type": "dlc", "fullgame": {"appid": "292030", "name": "The Witcher 3: Wild Hunt — Remastered"}});
        assert_eq!(steam_fullgame(&data), Some(Base { appid: "292030".into(), name: "The Witcher 3: Wild Hunt — Remastered".into() }));
        assert_eq!(steam_fullgame(&json!({"fullgame": {"appid": 10, "name": "Counter-Strike"}})).map(|b| b.appid), Some("10".into()));
        assert_eq!(steam_fullgame(&json!({"type": "game"})), None);
    }

    fn steam(text: &str, cs: bool) -> Step<SteamFound> {
        Step::Answered(SteamFound { appid: Some("5006530".into()), release: Some((text.into(), cs)), base: Some(Base { appid: "292030".into(), name: "W3".into() }), dlc: true })
    }

    #[test]
    fn the_witcher_dlc_today_has_no_date_yet_and_keeps_what_steam_matched() {
        let own = Step::Answered(GogProduct { day: None, dlc: true });
        let e = entry_after(None, &own, &steam("Coming soon", true), today()).unwrap();
        assert_eq!(e["date"], "Coming soon");
        assert_eq!(e["coming_soon"], true);
        assert_eq!(e["steam_appid"], "5006530");
        assert_eq!(e["base"]["appid"], "292030");
        assert_eq!(e["dlc"], true);
        assert_eq!(e["fetched_at"], "2026-11-19");
    }

    #[test]
    fn the_own_store_wins_then_steam_then_no_date() {
        let t = today();
        let gog = Step::Answered(GogProduct { day: Some(d(2027, 2, 1)), dlc: false });
        assert_eq!(entry_after(None, &gog, &Step::Skipped, t).unwrap()["date"], "Feb 1, 2027");
        assert_eq!(entry_after(None, &gog, &Step::Skipped, t).unwrap()["source"], "gog");
        let no_gog = Step::Answered(GogProduct { day: None, dlc: false });
        let e = entry_after(None, &no_gog, &steam("Mar 12, 2027", true), t).unwrap();
        assert_eq!((e["date"].as_str(), e["source"].as_str()), (Some("Mar 12, 2027"), Some("steam")));
        let nothing = entry_after(None, &Step::Skipped, &Step::Answered(SteamFound::default()), t).unwrap();
        assert_eq!((nothing["date"].as_str(), nothing["coming_soon"].as_bool()), (Some(""), Some(true)));
        assert!(nothing.get("steam_appid").is_none());
    }

    #[test]
    fn a_failed_step_or_a_thinner_answer_never_wipes_a_known_date() {
        let t = today();
        let old = json!({"date": "Mar 12, 2027", "coming_soon": true, "fetched_at": "2026-11-18", "source": "steam", "steam_appid": "5006530"});
        assert_eq!(entry_after(Some(&old), &Step::Failed, &Step::Skipped, t), None);
        assert_eq!(entry_after(Some(&old), &Step::Answered(GogProduct { day: None, dlc: false }), &Step::Failed, t), None);
        let kept = entry_after(Some(&old), &Step::Answered(GogProduct { day: None, dlc: false }), &Step::Answered(SteamFound::default()), t).unwrap();
        assert_eq!((kept["date"].as_str(), kept["fetched_at"].as_str(), kept["steam_appid"].as_str()), (Some("Mar 12, 2027"), Some("2026-11-19"), Some("5006530")));
        let failed_but_dated = entry_after(Some(&old), &Step::Failed, &steam("Apr 2, 2027", true), t).unwrap();
        assert_eq!(failed_but_dated["date"], "Apr 2, 2027", "a date found by either step is used even when the other failed");
    }

    fn item(appid: &str, name: &str, date: Option<&str>, coming_soon: bool) -> UpcomingIn {
        UpcomingIn { appid: appid.into(), name: name.into(), raw_date: date.map(String::from), coming_soon: Some(coming_soon), on_wishlist: true, ..UpcomingIn::default() }
    }

    #[test]
    fn upcoming_releases_come_soonest_first_undated_last_and_released_ones_are_left_out() {
        let witcher = UpcomingIn { base: Some(Base { appid: "292030".into(), name: "The Witcher 3: Wild Hunt".into() }), dlc: true, ..item("gog:1179418179", "Songs of the Past", Some("Coming soon"), true) };
        let steam_dlc = UpcomingIn { base: Some(Base { appid: "1".into(), name: "Parent".into() }), on_wishlist: false, ..item("d1", "Expansion", Some("Feb 1, 2027"), true) };
        let items = vec![
            item("2", "Later", Some("Jun 1, 2027"), true),
            witcher,
            item("3", "Out", Some("Jan 5, 2020"), false),
            item("epic:x", "Never checked", None, true),
            steam_dlc.clone(),
            UpcomingIn { on_wishlist: true, ..steam_dlc },
        ];
        let owned = vec![("gog:1207664663".to_string(), "The Witcher 3: Wild Hunt".to_string()), ("1".to_string(), "Parent".to_string())];
        let rows = upcoming(items, &owned, today());
        assert_eq!(rows.iter().map(|r| r.appid.as_str()).collect::<Vec<_>>(), ["d1", "2", "epic:x", "gog:1179418179"]);
        assert_eq!((rows[0].release_date.as_deref(), rows[0].on_wishlist, rows[0].base_library_appid.as_deref()), (Some("2027-02-01"), true, Some("1")), "listed twice, kept once as the wishlist entry");
        let w = &rows[3];
        assert_eq!((w.store.as_str(), w.release_date.as_deref(), w.dlc), ("GOG", None, true));
        assert_eq!((w.base_appid.as_deref(), w.base_name.as_deref(), w.base_library_appid.as_deref()), (Some("292030"), Some("The Witcher 3: Wild Hunt"), Some("gog:1207664663")), "the base game owned on GOG, found by name");
        assert_eq!((rows[2].dlc, rows[2].base_appid.as_deref()), (false, None));
    }
}
