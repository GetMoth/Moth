//! "Same game as...": the copy-identity action on the game card. Pure planning of the
//! identity rows to write, and the dialog's candidate list; storage is the caller's.

use crate::i18n::{tr, tr_with, Lang};
use std::collections::{BTreeSet, HashMap};

use serde::Serialize;

use crate::search::matches;

pub const CANDIDATE_LIMIT: usize = 8;

/// One identity row: `appid` is a copy of `canonical` (a copy can point at itself, which keeps it
/// out of name-based grouping).
pub type IdentityRow = (String, String);

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SameGameCopy {
    pub appid: String,
    pub store: String,
    /// "Not the same game"
    pub unlink_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SameGameAction {
    /// "Same game as…"
    pub label: String,
    /// The card's copies, each with its undo action; empty for a game with one copy.
    pub copies: Vec<SameGameCopy>,
}

pub fn action(lang: Lang, copies: &[(String, String)]) -> SameGameAction {
    let listed = if copies.len() > 1 { copies } else { &[] };
    SameGameAction {
        label: tr(lang, "Same game as…"),
        copies: listed.iter().map(|(appid, store)| SameGameCopy { appid: appid.clone(), store: store.clone(), unlink_label: tr(lang, "Not the same game") }).collect(),
    }
}

/// A game (all its copies) the dialog can offer.
pub struct CandidateGame {
    /// The game's first copy.
    pub appid: String,
    pub name: String,
    pub stores: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SameGameCandidate {
    pub appid: String,
    pub name: String,
    /// "GOG · Epic"
    pub meta: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SameGameCandidates {
    pub title: String,
    pub body: String,
    pub placeholder: String,
    pub empty_text: String,
    pub confirm_label: String,
    pub results: Vec<SameGameCandidate>,
}

/// Up to `CANDIDATE_LIMIT` games whose name matches every word typed, alphabetical; nothing typed
/// lists nothing.
pub fn candidates(lang: Lang, name: &str, query: &str, games: &[CandidateGame]) -> SameGameCandidates {
    let q = query.trim();
    let mut hits: Vec<&CandidateGame> = if q.is_empty() { vec![] } else { games.iter().filter(|g| matches(q, &[&g.name])).collect() };
    hits.sort_by_key(|g| (g.name.to_lowercase(), g.appid.clone()));
    SameGameCandidates {
        title: tr(lang, "Same game as…"),
        body: tr_with(lang, "Pick the game {} is another copy of. Their hours and sessions will be counted together.", &[name]),
        placeholder: tr(lang, "Search your games"),
        empty_text: if q.is_empty() { tr(lang, "Type a name to find the game.") } else { tr_with(lang, "No game matches “{}”.", &[q]) },
        confirm_label: tr(lang, "Same game"),
        results: hits.into_iter().take(CANDIDATE_LIMIT).map(|g| SameGameCandidate { appid: g.appid.clone(), name: g.name.clone(), meta: g.stores.join(" · ") }).collect(),
    }
}

/// Follows `appid`'s links to the copy they end at; `None` when it has no link out or the links loop.
pub fn identity_root(links: &HashMap<String, String>, appid: &str) -> Option<String> {
    let mut at = appid;
    for _ in 0..=links.len() {
        match links.get(at) {
            None => return (at != appid).then(|| at.to_string()),
            Some(next) if next == at => return (at != appid).then(|| at.to_string()),
            Some(next) => at = next,
        }
    }
    None
}

fn recorded_root(links: &HashMap<String, String>, members: &[String]) -> Option<String> {
    members.iter().find_map(|m| identity_root(links, m))
}

/// Every copy of both games becomes a copy of the other game's recorded root, else its first copy; the
/// starting game's own recorded root, when this device does not own it, is re-pointed too so nothing is left behind.
pub fn link_rows(this_game: &[String], other_game: &[String], links: &HashMap<String, String>) -> Vec<IdentityRow> {
    let Some(canonical) = recorded_root(links, other_game).or_else(|| other_game.first().cloned()) else { return vec![] };
    let mine_root = recorded_root(links, this_game);
    let mut rows: Vec<IdentityRow> = Vec::new();
    for appid in other_game.iter().chain(this_game).chain(mine_root.as_ref()) {
        if *appid != canonical && !rows.iter().any(|(a, _)| a == appid) {
            rows.push((appid.clone(), canonical.clone()));
        }
    }
    rows
}

/// Takes `appid` out of its game: it becomes its own, and the rest stay together. When the rest already follow a
/// recorded root (possibly owned on another device only) they keep it; otherwise they gather on their first copy.
/// Copies of other devices whose links name `appid` follow the rest, merged aliases left out.
pub fn unlink_rows(members: &[String], appid: &str, links: &HashMap<String, String>, merged: &BTreeSet<String>) -> Vec<IdentityRow> {
    let rest: Vec<&String> = members.iter().filter(|m| m.as_str() != appid).collect();
    let Some(first) = rest.first() else { return vec![] };
    let canonical = rest.iter().find_map(|m| identity_root(links, m)).filter(|r| r != appid).unwrap_or_else(|| (*first).clone());
    let mut rows: Vec<IdentityRow> = rest.iter().map(|m| ((*m).clone(), canonical.clone())).collect();
    let mut pointing: Vec<&String> = links.iter().filter(|(a, c)| c.as_str() == appid && a.as_str() != appid && !members.contains(a) && !merged.contains(*a)).map(|(a, _)| a).collect();
    pointing.sort();
    rows.extend(pointing.into_iter().map(|p| (p.clone(), canonical.clone())));
    rows.push((appid.to_string(), appid.to_string()));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn game(appid: &str, name: &str) -> CandidateGame {
        CandidateGame { appid: appid.into(), name: name.into(), stores: vec!["Steam".into()] }
    }

    #[test]
    fn linking_points_every_copy_of_both_games_at_the_others_first_copy() {
        let none = HashMap::new();
        let rows = link_rows(&ids(&["gog:1", "epic:1"]), &ids(&["10", "xbox:3"]), &none);
        assert_eq!(rows, vec![("xbox:3".into(), "10".into()), ("gog:1".into(), "10".into()), ("epic:1".into(), "10".into())]);
        assert!(link_rows(&ids(&["1"]), &[], &none).is_empty());
    }

    fn links(v: &[(&str, &str)]) -> HashMap<String, String> {
        v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn linking_joins_the_recorded_root_of_the_other_game_and_re_points_the_roots_of_both() {
        let rooted = link_rows(&ids(&["epic:9"]), &ids(&["1", "gog:7"]), &links(&[("1", "psn:h"), ("gog:7", "psn:h")]));
        assert_eq!(rooted, vec![("1".to_string(), "psn:h".to_string()), ("gog:7".to_string(), "psn:h".to_string()), ("epic:9".to_string(), "psn:h".to_string())]);
        let loopless = link_rows(&ids(&["gog:7"]), &ids(&["1", "xbox:3"]), &links(&[("1", "xbox:3")]));
        assert_eq!(loopless, vec![("1".to_string(), "xbox:3".to_string()), ("gog:7".to_string(), "xbox:3".to_string())]);
        let both = link_rows(&ids(&["1"]), &ids(&["z"]), &links(&[("1", "psn:h")]));
        assert_eq!(both, vec![("1".to_string(), "z".to_string()), ("psn:h".to_string(), "z".to_string())]);
        assert_eq!(identity_root(&links(&[("a", "b"), ("b", "c")]), "a").as_deref(), Some("c"));
        assert_eq!(identity_root(&links(&[("a", "b"), ("b", "a")]), "a"), None);
        assert_eq!(identity_root(&links(&[("a", "a")]), "a"), None);
    }

    #[test]
    fn unlinking_makes_the_copy_its_own_and_keeps_the_rest_together() {
        let (none, no_merge) = (HashMap::new(), BTreeSet::new());
        assert_eq!(unlink_rows(&ids(&["1", "gog:1", "epic:1"]), "1", &none, &no_merge), vec![("gog:1".into(), "gog:1".into()), ("epic:1".into(), "gog:1".into()), ("1".into(), "1".into())]);
        assert_eq!(unlink_rows(&ids(&["1", "gog:1"]), "gog:1", &none, &no_merge), vec![("1".into(), "1".into()), ("gog:1".into(), "gog:1".into())]);
        assert!(unlink_rows(&ids(&["1"]), "1", &none, &no_merge).is_empty());
    }

    #[test]
    fn unlinking_the_root_re_points_far_copies_but_not_merged_aliases() {
        let far = links(&[("psn:h", "1"), ("local:m", "1"), ("gog:1", "1"), ("1", "1")]);
        let merged: BTreeSet<String> = ["local:m".to_string()].into();
        let rows = unlink_rows(&ids(&["1", "gog:1"]), "1", &far, &merged);
        assert_eq!(rows, vec![("gog:1".to_string(), "gog:1".to_string()), ("psn:h".to_string(), "gog:1".to_string()), ("1".to_string(), "1".to_string())]);
    }

    #[test]
    fn unlinking_a_copy_keeps_the_rest_on_a_root_not_owned_here() {
        let far = links(&[("1", "psn:h"), ("gog:1", "psn:h"), ("epic:1", "psn:h")]);
        let rows = unlink_rows(&ids(&["1", "gog:1"]), "gog:1", &far, &BTreeSet::new());
        assert_eq!(rows, vec![("1".to_string(), "psn:h".to_string()), ("gog:1".to_string(), "gog:1".to_string())]);
    }

    #[test]
    fn candidates_are_a_bounded_name_search() {
        let games: Vec<CandidateGame> = (0..12).map(|i| game(&i.to_string(), &format!("Hades {i:02}"))).chain([game("99", "Celeste")]).collect();
        let v = candidates(Lang::English, "Hades", "hades", &games);
        assert_eq!((v.results.len(), v.results[0].name.as_str()), (CANDIDATE_LIMIT, "Hades 00"));
        assert!(candidates(Lang::English, "Hades", "  ", &games).results.is_empty());
        assert_eq!(candidates(Lang::English, "Hades", "cel", &games).results[0].appid, "99");
        assert_eq!(candidates(Lang::English, "Hades", "zzz", &games).empty_text, "No game matches “zzz”.");
    }

    #[test]
    fn the_card_lists_copies_only_when_there_are_several() {
        assert!(action(Lang::English, &[("1".into(), "Steam".into())]).copies.is_empty());
        let a = action(Lang::English, &[("1".into(), "Steam".into()), ("gog:1".into(), "GOG".into())]);
        assert_eq!((a.copies.len(), a.label.as_str()), (2, "Same game as…"));
    }
}
