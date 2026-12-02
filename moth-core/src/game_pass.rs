//! Game Pass "leaving soon" (G1): reading Microsoft's public catalogue answers and the day a game
//! leaves, for the card's "Leaves Game Pass on …" note. Pure: answers and dates in, days out; the
//! fetch is `src-tauri/src/game_pass.rs`. The endpoints are undocumented; see src-tauri/README.md
//! "Game Pass leaving soon" for what was checked and the rules.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json_read::clean_text;
use crate::same_guess::same_name;

/// The "Leaving soon" collections on xbox.com's Game Pass pages: PC, then console.
pub const LEAVING_SOON_LISTS: [&str; 2] = ["cc7fc951-d00f-410e-9e02-5e4628e04163", "393f05bf-e596-4ef6-9487-6d4fa0eab987"];
pub const MARKET: &str = "US";
/// More than this in one list means the answer isn't the short "leaving soon" row.
pub const MAX_LIST: usize = 200;
/// Products asked for in one display-catalogue request.
pub const BATCH: usize = 20;
/// An end date further away than this from the day the list was read is not a leaving date.
const MAX_AHEAD_DAYS: i64 = 120;
/// Microsoft's end times fall in the early morning UTC of the day after the announced day
/// (16 Oct 09:59 UTC for games announced as leaving on 15 Oct); this moves them back onto it.
const END_SHIFT_HOURS: i64 = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeavingTitle {
    pub product_id: String,
    pub title: String,
    /// Days the product's Game Pass offers end, earliest first; empty when the listing gives none.
    pub ends: Vec<NaiveDate>,
}

/// One read of the lists: what was on them and the day it was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeavingList {
    pub listed_on: NaiveDate,
    pub titles: Vec<LeavingTitle>,
}

pub fn list_url(base: &str, list: &str) -> String {
    format!("{base}/sigls/v2?id={list}&language=en-us&market={MARKET}")
}

pub fn products_url(base: &str, ids: &[String]) -> String {
    format!("{base}/v7.0/products?bigIds={}&market={MARKET}&languages=en-us", ids.join(","))
}

/// A Microsoft Store product id: 12 letters and digits, upper-cased.
pub fn product_id(text: &str) -> Option<String> {
    (text.len() == 12 && text.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| text.to_ascii_uppercase())
}

/// A collection answer: a header object, then `{"id": …}` per product. Ids in order, each once.
pub fn parse_list(json: &str) -> Result<Vec<String>, String> {
    let doc: Value = serde_json::from_str(json).map_err(|_| "The Game Pass list couldn't be read.".to_string())?;
    let items = doc.as_array().ok_or("The Game Pass list wasn't a list.")?;
    let mut ids: Vec<String> = Vec::new();
    for id in items.iter().filter_map(|i| i.get("id")?.as_str()).filter_map(product_id) {
        if !ids.contains(&id) {
            if ids.len() == MAX_LIST {
                return Err("The Game Pass list was unexpectedly long.".into());
            }
            ids.push(id);
        }
    }
    Ok(ids)
}

/// `2026-11-16T09:59:59.9999999Z` as a UTC time; Microsoft writes seven fractional digits.
fn utc(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text.get(..19)?, "%Y-%m-%dT%H:%M:%S").ok()
}

/// Whether an availability is a subscription's: its remediation is an `Upsell` to a Game Pass
/// product (`CFQ7TTC0…`: Ultimate, PC Game Pass, Premium, Essential, Console).
fn by_subscription(availability: &Value) -> bool {
    let upsell = |r: &Value| r.get("Type").and_then(Value::as_str) == Some("Upsell") && r.get("BigId").and_then(Value::as_str).is_some_and(|b| b.starts_with("CFQ7TTC0"));
    availability.get("Remediations").and_then(Value::as_array).is_some_and(|rs| rs.iter().take(10).any(upsell))
}

fn ends_of(product: &Value) -> Vec<NaiveDate> {
    let skus = product.get("DisplaySkuAvailabilities").and_then(Value::as_array).into_iter().flatten().take(20);
    let availabilities = skus.flat_map(|s| s.get("Availabilities").and_then(Value::as_array).into_iter().flatten().take(60));
    let mut days: Vec<NaiveDate> = availabilities
        .filter(|a| by_subscription(a))
        .filter_map(|a| utc(a.get("Conditions")?.get("EndDate")?.as_str()?))
        .filter(|t| t.year() < 9000)
        .map(|t| (t - Duration::hours(END_SHIFT_HOURS)).date())
        .collect();
    days.sort_unstable();
    days.dedup();
    days
}

/// A display-catalogue answer: each product's id, English title and Game Pass end days.
pub fn parse_products(json: &str) -> Result<Vec<LeavingTitle>, String> {
    let doc: Value = serde_json::from_str(json).map_err(|_| "The Microsoft Store answer couldn't be read.".to_string())?;
    let products = doc.get("Products").and_then(Value::as_array).ok_or("The Microsoft Store answer had no products.")?;
    Ok(products
        .iter()
        .take(BATCH * 2)
        .filter_map(|p| {
            let id = product_id(p.get("ProductId")?.as_str()?)?;
            let title = clean_text(p.get("LocalizedProperties")?.as_array()?.first()?.get("ProductTitle"), 200)?;
            Some(LeavingTitle { product_id: id, title, ends: ends_of(p) })
        })
        .collect())
}

/// Microsoft takes games out of Game Pass on the 15th and on the last day of a month. A game on the
/// list with no end date leaves on the first of those on or after the day the list was read.
pub fn removal_day(listed_on: NaiveDate) -> NaiveDate {
    let fifteenth = listed_on.with_day(15).unwrap_or(listed_on);
    if listed_on <= fifteenth {
        return fifteenth;
    }
    let next_month = if listed_on.month() == 12 { NaiveDate::from_ymd_opt(listed_on.year() + 1, 1, 1) } else { NaiveDate::from_ymd_opt(listed_on.year(), listed_on.month() + 1, 1) };
    next_month.and_then(|d| d.pred_opt()).unwrap_or(listed_on)
}

/// The day a listed game leaves, or `None` once it is past: its earliest end date that is a real
/// leaving date for this read, else `removal_day`.
pub fn leave_day(title: &LeavingTitle, listed_on: NaiveDate, today: NaiveDate) -> Option<NaiveDate> {
    let ahead = listed_on + Duration::days(MAX_AHEAD_DAYS);
    let day = title.ends.iter().copied().find(|d| *d >= listed_on && *d <= ahead).unwrap_or_else(|| removal_day(listed_on));
    (day >= today).then_some(day)
}

/// Words Microsoft adds to a title for its platform edition; they never tell games apart.
const PLATFORM_TAILS: [&str; 10] = [" - windows", " for windows 10", " for windows", " (windows)", " windows edition", " (pc)", " pc", " xbox series x|s", " xbox one", " (game preview)"];

/// A store title without its platform tail ("A Plague Tale: Requiem - Windows" → "A Plague Tale: Requiem").
pub fn base_title(title: &str) -> &str {
    let mut out = title.trim();
    loop {
        let lower = out.to_ascii_lowercase();
        let Some(tail) = PLATFORM_TAILS.iter().find(|t| lower.ends_with(*t) && lower.len() > t.len()) else { return out };
        out = out[..out.len() - tail.len()].trim_end();
    }
}

/// When a game known by any of `names` leaves Game Pass, from the last read of the lists. Matched by
/// name (Moth keeps no Microsoft product id), with `same_guess`'s rule after the platform tail is dropped.
pub fn leaves_on(names: &[&str], list: &LeavingList, today: NaiveDate) -> Option<NaiveDate> {
    list.titles
        .iter()
        .filter(|t| names.iter().any(|n| same_name(n, base_title(&t.title))))
        .filter_map(|t| leave_day(t, list.listed_on, today))
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn a_list_answer_gives_its_product_ids_once_each() {
        let ids = parse_list(include_str!("../testdata/game_pass_sigl.json")).unwrap();
        assert_eq!(ids, ["9NBLGGH4R315", "9P4KMR76PLLQ", "C2C9S2B1VSDG"]);
        assert_eq!(parse_list(r#"[{"siglId": "x", "title": "Leaving soon"}]"#).unwrap(), Vec::<String>::new(), "an empty list is not an error");
        assert!(parse_list(r#"{"error": "x"}"#).is_err() && parse_list("<html>").is_err());
        let long: Vec<String> = (0..=MAX_LIST).map(|i| format!(r#"{{"id": "9N{i:010}"}}"#)).collect();
        assert!(parse_list(&format!("[{}]", long.join(","))).is_err());
        assert_eq!(parse_list(&format!("[{}]", long[..MAX_LIST].join(","))).unwrap().len(), MAX_LIST, "exactly the limit is a list");
        let huge: Vec<String> = (0..100_000).map(|i| format!(r#"{{"id": "9N{i:010}"}}"#)).collect();
        assert!(parse_list(&format!("[{}]", huge.join(","))).is_err(), "refused at the first id past the limit, not after comparing them all");
    }

    #[test]
    fn a_products_answer_gives_titles_and_the_subscription_end_days() {
        let titles = parse_products(include_str!("../testdata/game_pass_products.json")).unwrap();
        assert_eq!(titles.len(), 3, "the product without a valid id and the non-object are dropped");
        assert_eq!(titles[0].title, "Hades™");
        assert_eq!(titles[0].ends, [day("2025-03-15"), day("2026-11-15")], "Upsell to a CFQ7TTC0 pass only, shifted onto the announced day, sorted, once each");
        assert!(titles[1].ends.is_empty(), "9998 means no end");
        assert!(titles[2].ends.is_empty());
        assert!(parse_products(r#"{"Products": "x"}"#).is_err() && parse_products("[]").is_err());
    }

    #[test]
    fn a_game_without_an_end_date_leaves_on_the_next_removal_day() {
        assert_eq!(removal_day(day("2026-11-03")), day("2026-11-15"));
        assert_eq!(removal_day(day("2026-11-15")), day("2026-11-15"));
        assert_eq!(removal_day(day("2026-11-16")), day("2026-11-30"));
        assert_eq!(removal_day(day("2026-12-20")), day("2026-12-31"));
        assert_eq!(removal_day(day("2028-02-16")), day("2028-02-29"));
    }

    #[test]
    fn the_leave_day_is_the_end_date_for_this_read_or_the_removal_day_and_never_past() {
        let titles = parse_products(include_str!("../testdata/game_pass_products.json")).unwrap();
        let listed = day("2026-11-04");
        assert_eq!(leave_day(&titles[0], listed, day("2026-11-14")), Some(day("2026-11-15")), "the 2025 end is an old offer");
        assert_eq!(leave_day(&titles[1], listed, day("2026-11-14")), Some(day("2026-11-15")), "no end date: the removal day");
        assert_eq!(leave_day(&titles[0], listed, day("2026-11-16")), None, "gone");
        let far = LeavingTitle { product_id: "9NBLGGH4R315".into(), title: "X".into(), ends: vec![day("2027-09-01")] };
        assert_eq!(leave_day(&far, listed, listed), Some(day("2026-11-15")), "an end months away is not the leaving date");
    }

    #[test]
    fn games_are_matched_by_name_without_the_platform_tail() {
        let list = LeavingList { listed_on: day("2026-11-04"), titles: parse_products(include_str!("../testdata/game_pass_products.json")).unwrap() };
        let today = day("2026-11-10");
        assert_eq!(leaves_on(&["Hades"], &list, today), Some(day("2026-11-15")));
        assert_eq!(leaves_on(&["A Plague Tale: Requiem"], &list, today), Some(day("2026-11-15")));
        assert_eq!(leaves_on(&["Forza Horizon 5"], &list, today), Some(day("2026-11-15")));
        assert_eq!(leaves_on(&["Hades II", "Forza Horizon 4"], &list, today), None, "a sequel is another game");
        assert_eq!(leaves_on(&["Celeste"], &list, today), None);
        assert_eq!(base_title("Halo Infinite (PC)"), "Halo Infinite");
        assert_eq!(base_title("PC"), "PC");
    }
}
