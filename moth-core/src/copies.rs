use std::collections::{BTreeMap, BTreeSet};

use crate::stores::Store;

/// One owned copy of a game, as grouping sees it.
#[derive(Debug, Clone)]
pub struct CopyIn {
    pub appid: String,
    pub name: String,
    /// Set when the user (or a later sync) linked this copy to a game.
    pub identity: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyGroup {
    /// The copy the Library lists and the card opens: the first by store
    /// (Steam, GOG, Epic, ...), then id. Stable, so a flag stored on it
    /// doesn't move when hours change.
    pub primary: String,
    /// Every copy including the primary, primary first.
    pub members: Vec<String>,
}

fn name_key(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn group_key(c: &CopyIn, targets: &BTreeSet<&str>) -> String {
    match (&c.identity, name_key(&c.name)) {
        (Some(id), _) => format!("id:{id}"),
        (None, _) if targets.contains(c.appid.as_str()) => format!("id:{}", c.appid),
        (None, key) if key.is_empty() => format!("copy:{}", c.appid),
        (None, key) => format!("name:{key}"),
    }
}

/// v20 §10.7: one entry per game across stores. Copies are the same game when
/// they share an identity (a copy another one is linked to is the root of that identity, so it needs no link of its own), or, with none stored, the same name ignoring case
/// and punctuation.
pub fn group_copies(copies: &[CopyIn]) -> Vec<CopyGroup> {
    let targets: BTreeSet<&str> = copies.iter().filter_map(|c| c.identity.as_deref()).collect();
    let mut by_key: BTreeMap<String, Vec<&CopyIn>> = BTreeMap::new();
    for c in copies {
        by_key.entry(group_key(c, &targets)).or_default().push(c);
    }
    let mut groups: Vec<CopyGroup> = by_key
        .into_values()
        .map(|mut members| {
            members.sort_by(|a, b| Store::of(&a.appid).cmp(&Store::of(&b.appid)).then_with(|| a.appid.cmp(&b.appid)));
            let ids: Vec<String> = members.iter().map(|c| c.appid.clone()).collect();
            CopyGroup { primary: ids[0].clone(), members: ids }
        })
        .collect();
    groups.sort_by(|a, b| a.primary.cmp(&b.primary));
    groups
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum CopyRole {
    Main,
    Also,
    Unplayed,
}

impl CopyRole {
    pub fn label(self) -> &'static str {
        match self {
            CopyRole::Main => "Main copy",
            CopyRole::Also => "Also played here",
            CopyRole::Unplayed => "Owned, not played",
        }
    }
}

/// Hours below this count as not played on that copy.
pub const COPY_PLAYED_HOURS: f64 = 0.05;

/// The most-played copy is the Main copy; others are "Also played here" or
/// "Owned, not played". `hours` is in the same order as the copies.
pub fn copy_roles(hours: &[f64]) -> Vec<CopyRole> {
    let main = hours.iter().enumerate().fold(0, |best, (i, h)| if *h > hours[best] { i } else { best });
    hours.iter().enumerate().map(|(i, h)| if i == main { CopyRole::Main } else if *h > COPY_PLAYED_HOURS { CopyRole::Also } else { CopyRole::Unplayed }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::store_of;

    fn c(appid: &str, name: &str, identity: Option<&str>) -> CopyIn {
        CopyIn { appid: appid.into(), name: name.into(), identity: identity.map(String::from) }
    }

    #[test]
    fn same_name_across_stores_is_one_game_with_steam_first() {
        let g = group_copies(&[c("gog:9", "Hades", None), c("1145360", "HADES", None), c("2", "Celeste", None)]);
        assert_eq!(g.len(), 2);
        let hades = g.iter().find(|g| g.members.len() == 2).unwrap();
        assert_eq!((hades.primary.as_str(), hades.members.as_slice()), ("1145360", &["1145360".to_string(), "gog:9".to_string()][..]));
    }

    #[test]
    fn punctuation_and_case_do_not_split_a_game() {
        let g = group_copies(&[c("1", "Baldur's Gate 3", None), c("gog:2", "baldurs gate 3", None)]);
        assert_eq!(g.len(), 1);
    }

    #[test]
    fn copies_with_no_usable_name_are_never_merged() {
        let g = group_copies(&[c("1", "", None), c("gog:2", "!!!", None), c("epic:3", "  ", None), c("4", "Hades", None)]);
        assert_eq!(g.len(), 4);
    }

    #[test]
    fn a_stored_identity_wins_over_names() {
        let g = group_copies(&[c("1", "Genshin Impact", Some("g")), c("local:x", "Genshin (PC)", Some("g")), c("2", "Genshin Impact", None)]);
        assert_eq!(g.len(), 2);
    }

    #[test]
    fn a_copy_another_is_linked_to_is_its_own_group_root_with_or_without_a_link_of_its_own() {
        let without = group_copies(&[c("1", "Hades", None), c("psn:h", "Hades (PS5)", Some("1"))]);
        let with = group_copies(&[c("1", "Hades", Some("1")), c("psn:h", "Hades (PS5)", Some("1"))]);
        assert_eq!(without.len(), 1);
        assert_eq!(with, without);
        let apart = group_copies(&[c("1", "Hades", Some("1")), c("gog:w", "Hades", Some("gog:w"))]);
        assert_eq!(apart.len(), 2);
    }

    #[test]
    fn roles_follow_hours() {
        assert_eq!(copy_roles(&[1.0, 22.9, 0.0, 9.0]), vec![CopyRole::Also, CopyRole::Main, CopyRole::Unplayed, CopyRole::Also]);
        assert_eq!(copy_roles(&[0.0]), vec![CopyRole::Main]);
    }

    #[test]
    fn stores_come_from_the_id_namespace() {
        assert_eq!([store_of("12"), store_of("gog:1"), store_of("epic:a"), store_of("local:x"), store_of("zz")], ["Steam", "GOG", "Epic", "Local", "Other"]);
    }
}
