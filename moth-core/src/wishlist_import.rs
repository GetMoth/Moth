//! Store wishlists as the stores answer them, and the rules that fold one into Moth's wishlist. Plain
//! data in, plain data out; the HTTP calls and the database live in `src-tauri/src/wishlist_import.rs`.
//! See src-tauri/README.md "Store wishlists".

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::stores::{external_id, Store};

const MAX_TITLE_CHARS: usize = 200;
const MAX_EPIC_ID_LEN: usize = 64;

/// The stores whose wishlist Moth reads.
pub const STORES: [Store; 3] = [Store::Steam, Store::Gog, Store::Epic];

/// `Prefs.wishlist_origin` value for a store, or `None` for a store without a wishlist import.
pub fn origin_key(store: Store) -> Option<&'static str> {
    STORES.contains(&store).then(|| store.id())
}

/// What a wishlist card says about where the entry came from.
pub fn origin_label(origin: &str) -> Option<&'static str> {
    match origin {
        "steam" => Some("Steam wishlist"),
        "gog" => Some("GOG wishlist"),
        "epic" => Some("Epic wishlist"),
        _ => None,
    }
}

/// The name a game has until its title is looked up.
pub fn placeholder_name(appid: &str) -> String {
    match Store::of(appid) {
        Store::Gog => format!("GOG {}", external_id(appid)),
        Store::Epic => format!("Epic {}", external_id(appid)),
        _ => format!("Steam app {appid}"),
    }
}

fn digits(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_digit())
}

fn id_text(v: &Value) -> Option<String> {
    match v {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

fn dedup(ids: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.into_iter().filter(|i| seen.insert(i.clone())).collect()
}

/// `IWishlistService/GetWishlist`: `{response:{items:[{appid, priority, date_added}]}}`, in the
/// order Steam gives them. A private profile and an empty list both answer with no items.
pub fn parse_steam(body: &Value) -> Vec<String> {
    let items = body.get("response").and_then(|r| r.get("items")).and_then(Value::as_array);
    dedup(items.into_iter().flatten().filter_map(|i| id_text(i.get("appid")?)).filter(|id| digits(id, 12)).collect())
}

/// The day (`YYYY-MM-DD`, UTC) each item of the same answer was put on the wishlist, from its `date_added` unix time.
/// An item with no usable time is left out.
pub fn parse_steam_added(body: &Value) -> HashMap<String, String> {
    let items = body.get("response").and_then(|r| r.get("items")).and_then(Value::as_array);
    items
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let id = id_text(i.get("appid")?).filter(|id| digits(id, 12))?;
            let secs = i.get("date_added").and_then(|d| d.as_i64().or_else(|| d.as_str()?.parse().ok())).filter(|s| *s > 0)?;
            Some((id, chrono::DateTime::from_timestamp(secs, 0)?.date_naive().to_string()))
        })
        .collect()
}

/// Whether `day` is a real `YYYY-MM-DD` date.
pub fn is_day(day: &str) -> bool {
    day.len() == 10 && chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok()
}

/// Dates every wishlist entry: a day the store gave wins when it is earlier than the held one, and an entry still
/// without a day gets `today`. A day that is not a date is replaced. Entries off the wishlist lose their day.
/// Returns whether anything changed. `today` comes from the caller; nothing here reads a clock.
pub fn stamp_added(prefs: &mut crate::prefs::Prefs, store_days: &HashMap<String, String>, today: &str) -> bool {
    let before = prefs.wishlist_added.clone();
    let wished: HashSet<&String> = prefs.wishlist.iter().collect();
    prefs.wishlist_added.retain(|a, d| wished.contains(a) && is_day(d));
    for appid in &prefs.wishlist {
        let from_store = store_days.get(appid).filter(|d| is_day(d));
        let held = prefs.wishlist_added.get(appid).cloned();
        let day = match (held, from_store) {
            (Some(h), Some(s)) if s < &h => Some(s.clone()),
            (Some(h), _) => Some(h),
            (None, Some(s)) => Some(s.clone()),
            (None, None) => is_day(today).then(|| today.to_string()),
        };
        if let Some(d) = day {
            prefs.wishlist_added.insert(appid.clone(), d);
        }
    }
    prefs.wishlist_added != before
}

/// Steam's `appdetails` answer for one app: the name, when the lookup succeeded.
pub fn parse_steam_name(body: &Value, appid: &str) -> Option<String> {
    let entry = body.get(appid)?;
    if entry.get("success").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    title(entry.get("data")?.get("name")?)
}

fn title(v: &Value) -> Option<String> {
    let t = v.as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!t.is_empty()).then(|| t.chars().take(MAX_TITLE_CHARS).collect())
}

/// `embed.gog.com/user/wishlist.json`: `{"wishlist":{"<productId>":true,...}}`, ids sorted. An empty
/// wishlist may come as `[]`. `None` when the body has no wishlist at all (not the answer we expect).
pub fn parse_gog(body: &Value) -> Option<Vec<String>> {
    match body.get("wishlist")? {
        Value::Object(map) => {
            let mut ids: Vec<&String> = map.iter().filter(|(k, v)| digits(k, 16) && v.as_bool() != Some(false)).map(|(k, _)| k).collect();
            ids.sort_by_key(|k| (k.len(), k.as_str()));
            Some(ids.into_iter().map(|k| format!("gog:{k}")).collect())
        }
        Value::Array(a) if a.is_empty() => Some(vec![]),
        _ => None,
    }
}

/// `api.gog.com/products/<id>`: the title.
pub fn parse_gog_title(body: &Value) -> Option<String> {
    title(body.get("title")?)
}

/// One Epic wishlist entry as far as Moth reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicWish {
    /// `epic:<catalogItemId>` of the offer's first item.
    pub appid: String,
    pub title: Option<String>,
}

/// The `Wishlist.wishlistItems.elements` of a GraphQL answer, with the offer's items mapped to
/// catalog items. `offerId` and `namespace` are not catalog item ids, so an element whose offer has
/// no usable item is counted in the second value and left out. GraphQL `errors` with no data is
/// `Err`. A bundle offer lists several items; the first is taken.
pub fn parse_epic(body: &Value) -> Result<(Vec<EpicWish>, usize), String> {
    let wishlist = body.get("data").and_then(|d| d.get("Wishlist")).and_then(|w| w.get("wishlistItems"));
    let Some(wishlist) = wishlist.filter(|w| !w.is_null()) else {
        return Err(if body.get("errors").is_some() { "the answer carried errors".to_string() } else { "the answer had no wishlist".to_string() });
    };
    let elements = wishlist.get("elements").and_then(Value::as_array).cloned().unwrap_or_default();
    Ok(map_epic(&elements))
}

/// How many elements one page can carry; a full page means there may be another.
pub fn epic_elements_in(body: &Value) -> usize {
    body.pointer("/data/Wishlist/wishlistItems/elements").and_then(Value::as_array).map_or(0, Vec::len)
}

fn map_epic(elements: &[Value]) -> (Vec<EpicWish>, usize) {
    let mut out: Vec<EpicWish> = vec![];
    let mut unmatched = 0;
    for e in elements {
        let offer = e.get("offer");
        let item = offer.and_then(|o| o.get("items")).and_then(Value::as_array).and_then(|a| a.first()).and_then(|i| i.get("id")).and_then(Value::as_str);
        match item.filter(|id| !id.is_empty() && id.len() <= MAX_EPIC_ID_LEN && id.bytes().all(|b| b.is_ascii_alphanumeric())) {
            Some(id) => out.push(EpicWish { appid: format!("epic:{id}"), title: offer.and_then(|o| o.get("title")).and_then(title) }),
            None => unmatched += 1,
        }
    }
    let mut seen = HashSet::new();
    out.retain(|w| seen.insert(w.appid.clone()));
    (out, unmatched)
}

/// What the stored wishlist looks like before a store's answer is applied.
pub struct Held<'a> {
    pub wishlist: &'a [String],
    pub origin: &'a HashMap<String, String>,
    pub dismissed: &'a [String],
    pub owned: &'a HashSet<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub add: Vec<String>,
    pub remove: Vec<String>,
    /// Imported entries the person took off by hand: remembered so the next sync does not bring them back.
    pub newly_dismissed: Vec<String>,
    /// Dismissed entries the store no longer lists: forgotten, so wishing for the game again imports it again.
    pub forgotten: Vec<String>,
    pub existing: usize,
}

fn mine(store: Store, appid: &str) -> bool {
    Store::of(appid) == store
}

/// The rules. `remote` is the store's wishlist when a fetch succeeded, `None` after a failure; an
/// empty list changes nothing either, because an empty answer is also what a private profile gives.
/// Only this store's entries are touched: a hand-added one stays manual even if the store lists it,
/// and an imported one goes only when its origin is this store and a non-empty answer dropped it.
pub fn plan(store: Store, remote: Option<&[String]>, held: &Held) -> Plan {
    let Some(key) = origin_key(store) else { return Plan::default() };
    let wished: HashSet<&str> = held.wishlist.iter().map(String::as_str).collect();
    let imported = |a: &&String| held.origin.get(*a).is_some_and(|o| o == key) && mine(store, a);
    let mut out = Plan::default();
    let mut origins: Vec<&String> = held.origin.keys().filter(imported).collect();
    origins.sort();
    for appid in &origins {
        if !wished.contains(appid.as_str()) {
            out.newly_dismissed.push((*appid).clone());
        } else if held.owned.contains(*appid) {
            out.remove.push((*appid).clone());
        }
    }
    let Some(remote) = remote.filter(|r| !r.is_empty()) else { return out };
    let listed: HashSet<&str> = remote.iter().map(String::as_str).collect();
    let dismissed: HashSet<&str> = held.dismissed.iter().map(String::as_str).chain(out.newly_dismissed.iter().map(String::as_str)).collect();
    for appid in remote.iter().filter(|a| mine(store, a)) {
        if wished.contains(appid.as_str()) {
            out.existing += 1;
        } else if !held.owned.contains(appid) && !dismissed.contains(appid.as_str()) {
            out.add.push(appid.clone());
        }
    }
    for appid in &origins {
        if wished.contains(appid.as_str()) && !listed.contains(appid.as_str()) && !out.remove.contains(appid) {
            out.remove.push((*appid).clone());
        }
    }
    out.forgotten = held.dismissed.iter().filter(|a| mine(store, a) && !listed.contains(a.as_str())).cloned().collect();
    out.newly_dismissed.retain(|a| listed.contains(a.as_str()));
    out
}

/// The sync.log line: counts only.
pub fn log_line(store: Store, listed: usize, plan: &Plan, unmatched: usize) -> String {
    let extra = if unmatched > 0 { format!(", {unmatched} unmatched") } else { String::new() };
    format!("{} wishlist: {listed} items ({} new, {} existing){extra}", store.id(), plan.add.len(), plan.existing)
}

/// The sync.log line for a store that gave nothing to import.
pub fn skipped_line(store: Store, why: &str) -> String {
    format!("{} wishlist: no import ({why})", store.id())
}

#[cfg(test)]
mod tests;
