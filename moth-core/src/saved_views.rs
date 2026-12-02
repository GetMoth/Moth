//! Saved Library views: a name for a filter set and a sort, kept per person and synced like shelves.
//! Pure: ids come in as arguments, the prefs hold one JSON body per view (`Prefs.saved_views`).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::library_view::{TimeBucket, MOST_PLAYED_KEY, STATUS_FILTERS};
use crate::prefs::Prefs;

const QUICK_FILTER_KEYS: [&str; 1] = ["phone"];

fn known_status(key: &str) -> bool {
    STATUS_FILTERS.contains(&key) || QUICK_FILTER_KEYS.contains(&key)
}

pub const MAX_VIEWS: usize = 40;
pub const MAX_NAME_CHARS: usize = 60;
const SORTS: [&str; 8] = ["suggested", "installed", "recent", "least_left", MOST_PLAYED_KEY, "a_to_z", "z_to_a", "release"];
const DEFAULT_SORT: &str = "suggested";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    #[default]
    Grid,
    List,
}

/// The Library's filter state, field for field.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct SavedFilters {
    pub statuses: Vec<String>,
    pub shelves: Vec<String>,
    pub times: Vec<TimeBucket>,
    pub stores: Vec<String>,
    pub platforms: Vec<String>,
    pub genres: Vec<String>,
    pub features: Vec<String>,
    pub query: String,
}

impl SavedFilters {
    /// Chosen filter values plus the search text, as the person counts them.
    pub fn count(&self) -> u32 {
        let n = self.statuses.len() + self.shelves.len() + self.times.len() + self.stores.len() + self.platforms.len() + self.genres.len() + self.features.len();
        (n + usize::from(!self.query.trim().is_empty())) as u32
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    name: String,
    sort: String,
    mode: ViewMode,
    filters: SavedFilters,
    position: i64,
}

impl Default for Stored {
    fn default() -> Self {
        Stored { name: String::new(), sort: String::new(), mode: ViewMode::Grid, filters: SavedFilters::default(), position: 0 }
    }
}

/// One view as the chips row and its menu show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SavedView {
    pub id: String,
    pub name: String,
    pub sort: String,
    pub mode: ViewMode,
    pub filters: SavedFilters,
    pub filter_count: u32,
    /// "Update Short ones"
    pub update_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SavedViewsView {
    /// In the person's order.
    pub views: Vec<SavedView>,
    pub all_label: String,
    pub save_label: String,
    pub name_label: String,
    /// "Keeps your {n} filters and the sort": `{n}` is the number of chosen filters.
    pub keeps_many: String,
    pub keeps_one: String,
    pub keeps_none: String,
    pub save_new_label: String,
    pub rename_label: String,
    pub delete_label: String,
    pub max_views: u32,
}

fn stored_of(body: &str) -> Option<Stored> {
    serde_json::from_str(body).ok().filter(|s: &Stored| !s.name.trim().is_empty())
}

fn body_of(s: &Stored) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

fn shelf_names(prefs: &Prefs) -> HashSet<&str> {
    prefs.shelves.iter().map(String::as_str).chain(prefs.tags.values().flatten().map(String::as_str)).collect()
}

fn item(lang: Lang, id: &str, s: &Stored, shelves: &HashSet<&str>) -> SavedView {
    let mut filters = s.filters.clone();
    filters.shelves.retain(|n| shelves.contains(n.as_str()));
    filters.statuses.retain(|k| known_status(k));
    SavedView { id: id.to_string(), name: s.name.clone(), sort: if SORTS.contains(&s.sort.as_str()) { s.sort.clone() } else { DEFAULT_SORT.to_string() }, mode: s.mode, filter_count: filters.count(), filters, update_label: tr_with(lang, "Save changes to {}", &[&s.name]) }
}

fn ordered(prefs: &Prefs) -> Vec<(String, Stored)> {
    let mut all: Vec<(String, Stored)> = prefs.saved_views.iter().filter_map(|(id, body)| Some((id.clone(), stored_of(body)?))).collect();
    all.sort_by(|a, b| (a.1.position, &a.0).cmp(&(b.1.position, &b.0)));
    all
}

pub fn view(lang: Lang, prefs: &Prefs) -> SavedViewsView {
    let shelves = shelf_names(prefs);
    SavedViewsView {
        views: ordered(prefs).iter().map(|(id, s)| item(lang, id, s, &shelves)).collect(),
        all_label: tr(lang, "All games"),
        save_label: tr(lang, "Save view"),
        name_label: tr(lang, "Name this view"),
        keeps_many: tr(lang, "Keeps your {n} filters and the sort"),
        keeps_one: tr(lang, "Keeps your 1 filter and the sort"),
        keeps_none: tr(lang, "Keeps the sort"),
        save_new_label: tr(lang, "Save as new"),
        rename_label: tr(lang, "Rename"),
        delete_label: tr(lang, "Delete view"),
        max_views: MAX_VIEWS as u32,
    }
}

/// Trimmed, 1 to 60 characters without control characters, and not taken by another view (any letter case).
fn clean_name(lang: Lang, prefs: &Prefs, name: &str, except: Option<&str>) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(tr(lang, "Give the view a name."));
    }
    if name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(tr_plural(lang, MAX_NAME_CHARS as i64, "A view name is up to {} character, with no special characters.", "A view name is up to {} characters, with no special characters."));
    }
    let taken = ordered(prefs).into_iter().any(|(id, s)| Some(id.as_str()) != except && s.name.to_lowercase() == name.to_lowercase());
    if taken {
        return Err(tr_with(lang, "You already have a view called {}. Pick another name.", &[name]));
    }
    Ok(name.to_string())
}

fn known_sort(lang: Lang, sort: &str) -> Result<(), String> {
    if SORTS.contains(&sort) {
        Ok(())
    } else {
        Err(tr(lang, "Library can't sort that way."))
    }
}

fn known_statuses(lang: Lang, filters: &SavedFilters) -> Result<(), String> {
    match filters.statuses.iter().find(|k| !known_status(k)) {
        Some(bad) => Err(tr_with(lang, "{} isn't a known status.", &[bad])),
        None => Ok(()),
    }
}

fn known(lang: Lang, prefs: &Prefs, id: &str) -> Result<Stored, String> {
    prefs.saved_views.get(id).and_then(|b| stored_of(b)).ok_or_else(|| tr(lang, "That view is gone."))
}

pub fn save(lang: Lang, prefs: &mut Prefs, id: String, name: &str, sort: &str, mode: ViewMode, filters: SavedFilters) -> Result<String, String> {
    known_sort(lang, sort)?;
    known_statuses(lang, &filters)?;
    let name = clean_name(lang, prefs, name, None)?;
    if prefs.saved_views.len() >= MAX_VIEWS {
        return Err(tr_plural(lang, MAX_VIEWS as i64, "You have {} view. Delete one before saving another.", "You have {} views. Delete one before saving another."));
    }
    let position = ordered(prefs).last().map_or(0, |(_, s)| s.position + 1);
    prefs.saved_views.insert(id, body_of(&Stored { name: name.clone(), sort: sort.to_string(), mode, filters, position }));
    Ok(tr_with(lang, "Saved view {}.", &[&name]))
}

pub fn update(lang: Lang, prefs: &mut Prefs, id: &str, sort: &str, mode: ViewMode, filters: SavedFilters) -> Result<String, String> {
    known_sort(lang, sort)?;
    known_statuses(lang, &filters)?;
    let mut s = known(lang, prefs, id)?;
    (s.sort, s.mode, s.filters) = (sort.to_string(), mode, filters);
    let name = s.name.clone();
    prefs.saved_views.insert(id.to_string(), body_of(&s));
    Ok(tr_with(lang, "Saved {}.", &[&name]))
}

pub fn rename(lang: Lang, prefs: &mut Prefs, id: &str, name: &str) -> Result<String, String> {
    let mut s = known(lang, prefs, id)?;
    s.name = clean_name(lang, prefs, name, Some(id))?;
    let msg = tr_with(lang, "Renamed to {}.", &[&s.name]);
    prefs.saved_views.insert(id.to_string(), body_of(&s));
    Ok(msg)
}

pub fn delete(lang: Lang, prefs: &mut Prefs, id: &str) -> Result<String, String> {
    let s = known(lang, prefs, id)?;
    prefs.saved_views.remove(id);
    Ok(tr_with(lang, "Deleted {}. Your games are untouched.", &[&s.name]))
}

/// `ids` first, in that order; a view not named stays after them in its old order.
pub fn order(lang: Lang, prefs: &mut Prefs, ids: &[String]) -> Result<String, String> {
    let current = ordered(prefs);
    let mut seen = HashSet::new();
    let first = ids.iter().filter(|id| seen.insert(id.as_str())).filter_map(|id| current.iter().find(|(c, _)| c == id));
    let rest = current.iter().filter(|(c, _)| !ids.contains(c));
    let next: Vec<(String, Stored)> = first.chain(rest).cloned().collect();
    for (position, (id, mut s)) in next.into_iter().enumerate() {
        s.position = position as i64;
        prefs.saved_views.insert(id, body_of(&s));
    }
    Ok(tr(lang, "Moved views."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filters(statuses: &[&str], shelves: &[&str]) -> SavedFilters {
        SavedFilters { statuses: statuses.iter().map(|s| s.to_string()).collect(), shelves: shelves.iter().map(|s| s.to_string()).collect(), ..Default::default() }
    }

    fn two() -> Prefs {
        let mut p = Prefs::default();
        save(Lang::English, &mut p, "a".into(), "Short ones", "a_to_z", ViewMode::Grid, filters(&["playing"], &[])).unwrap();
        save(Lang::English, &mut p, "b".into(), "Couch co-op", "least_left", ViewMode::List, filters(&[], &["Couch"])).unwrap();
        p
    }

    #[test]
    fn views_come_back_in_saved_order_with_their_labels_and_counts() {
        let mut p = two();
        p.shelves.push("Couch".into());
        let v = view(Lang::English, &p);
        assert_eq!(v.views.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Short ones", "Couch co-op"]);
        assert_eq!((v.views[0].update_label.as_str(), v.views[0].filter_count, v.views[1].mode), ("Save changes to Short ones", 1, ViewMode::List));
        assert_eq!(v.all_label, "All games");
    }

    #[test]
    fn the_phone_quick_filter_is_kept_in_a_saved_view() {
        let mut p = Prefs::default();
        save(Lang::English, &mut p, "a".into(), "On my phone", "suggested", ViewMode::Grid, filters(&["phone"], &[])).unwrap();
        assert_eq!(view(Lang::English, &p).views[0].filters.statuses, ["phone"]);
    }

    #[test]
    fn names_are_trimmed_unique_in_any_case_and_readable_errors_say_why() {
        let mut p = two();
        assert_eq!(save(Lang::English, &mut p, "c".into(), "  ", "a_to_z", ViewMode::Grid, SavedFilters::default()).unwrap_err(), "Give the view a name.");
        assert!(save(Lang::English, &mut p, "c".into(), " short ONES ", "a_to_z", ViewMode::Grid, SavedFilters::default()).unwrap_err().contains("already have a view called short ONES"));
        assert!(save(Lang::English, &mut p, "c".into(), &"x".repeat(61), "a_to_z", ViewMode::Grid, SavedFilters::default()).is_err());
        assert!(save(Lang::English, &mut p, "c".into(), "bad\u{1f}name", "a_to_z", ViewMode::Grid, SavedFilters::default()).is_err());
        assert_eq!(save(Lang::English, &mut p, "c".into(), "  Almost done ", "a_to_z", ViewMode::Grid, SavedFilters::default()).unwrap(), "Saved view Almost done.");
        assert_eq!(view(Lang::English, &p).views[2].name, "Almost done");
    }

    #[test]
    fn renaming_to_its_own_name_in_another_case_is_fine_but_not_to_another_views() {
        let mut p = two();
        assert_eq!(rename(Lang::English, &mut p, "a", "SHORT ones").unwrap(), "Renamed to SHORT ones.");
        assert!(rename(Lang::English, &mut p, "a", "couch CO-OP").is_err());
        assert_eq!(rename(Lang::English, &mut p, "zzz", "x").unwrap_err(), "That view is gone.");
    }

    #[test]
    fn update_keeps_name_and_place_and_delete_says_games_are_untouched() {
        let mut p = two();
        update(Lang::English, &mut p, "a", "least_left", ViewMode::List, filters(&["playing"], &[])).unwrap();
        let v = view(Lang::English, &p);
        assert_eq!((v.views[0].name.as_str(), v.views[0].sort.as_str(), v.views[0].mode), ("Short ones", "least_left", ViewMode::List));
        assert_eq!(delete(Lang::English, &mut p, "a").unwrap(), "Deleted Short ones. Your games are untouched.");
        assert_eq!(view(Lang::English, &p).views.len(), 1);
    }

    #[test]
    fn a_deleted_shelf_drops_out_of_the_view_and_ordering_moves_named_views_first() {
        let mut p = two();
        assert!(view(Lang::English, &p).views[1].filters.shelves.is_empty(), "no shelf called Couch exists any more");
        save(Lang::English, &mut p, "c".into(), "Third", "a_to_z", ViewMode::Grid, SavedFilters::default()).unwrap();
        order(Lang::English, &mut p, &["c".into(), "a".into()]).unwrap();
        assert_eq!(view(Lang::English, &p).views.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["c", "a", "b"]);
    }

    #[test]
    fn an_unknown_sort_is_refused_on_save_and_reads_back_as_suggested() {
        let mut p = two();
        assert!(save(Lang::English, &mut p, "c".into(), "New", "by_magic", ViewMode::Grid, SavedFilters::default()).is_err());
        assert!(update(Lang::English, &mut p, "a", "by_magic", ViewMode::Grid, SavedFilters::default()).is_err());
        p.saved_views.insert("d".into(), r#"{"name":"From newer","sort":"by_magic"}"#.into());
        assert_eq!(view(Lang::English, &p).views.iter().find(|v| v.id == "d").unwrap().sort, "suggested");
        assert!(save(Lang::English, &mut p, "e".into(), "Odd", "a_to_z", ViewMode::Grid, filters(&["backlog"], &[])).unwrap_err().contains("isn't a known status"));
        p.saved_views.insert("f".into(), r#"{"name":"Mixed","filters":{"statuses":["playing","backlog"]}}"#.into());
        let mixed = view(Lang::English, &p).views.into_iter().find(|v| v.id == "f").unwrap();
        assert_eq!((mixed.filters.statuses, mixed.filter_count), (vec!["playing".to_string()], 1));
    }

    #[test]
    fn a_body_that_cannot_be_read_is_skipped_and_the_cap_is_enforced() {
        let mut p = two();
        p.saved_views.insert("junk".into(), "not json".into());
        assert_eq!(view(Lang::English, &p).views.len(), 2);
        for i in 0..MAX_VIEWS {
            let _ = save(Lang::English, &mut p, format!("n{i}"), &format!("View {i}"), "a_to_z", ViewMode::Grid, SavedFilters::default());
        }
        assert!(save(Lang::English, &mut p, "late".into(), "One more", "a_to_z", ViewMode::Grid, SavedFilters::default()).unwrap_err().contains("Delete one"));
    }
}
