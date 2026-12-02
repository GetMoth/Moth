//! Ties an install to a game Moth knows: by the store's own id first, by normalised name for
//! folders and anything the id did not settle. Installs that match nothing are returned too.

use std::collections::{HashMap, HashSet};

use super::{Found, Install, KnownGame};

/// Letters and digits only, lower-cased, without trademark marks, a leading "the" or any
/// bracketed note: "The Witcher® 3: Wild Hunt (GOG)" and "witcher_3 wild-hunt" share a key.
pub fn name_key(name: &str) -> String {
    let mut depth = 0usize;
    let mut kept = String::new();
    for c in name.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            '™' | '®' | '©' => {}
            '&' if depth == 0 => kept.push_str(" and "),
            c if depth == 0 && c.is_alphanumeric() => kept.extend(c.to_lowercase()),
            _ if depth == 0 => kept.push(' '),
            _ => {}
        }
    }
    let words: Vec<&str> = kept.split_whitespace().collect();
    let words = match words.as_slice() {
        ["the", rest @ ..] if !rest.is_empty() => rest,
        all => all,
    };
    let key = words.concat();
    if key.is_empty() {
        return name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    }
    key
}

/// A folder name read as a game name: underscores and dots between words become spaces and a
/// trailing version ("v1.4.2", "1.0.3") or build tag is dropped.
pub fn folder_game_name(folder: &str) -> String {
    let unspaced = !folder.contains(' ');
    let base = if unspaced { folder.replace('_', " ") } else { folder.to_string() };
    let mut words: Vec<String> = base.split_whitespace().map(String::from).collect();
    while words.len() > 1 && words.last().is_some_and(|w| is_version(w)) {
        words.pop();
    }
    if unspaced {
        words = words.iter().flat_map(|w| dotted_words(w)).collect();
    }
    words.join(" ")
}

/// "Dead.Cells.1.0.3" is the words Dead and Cells; a trailing run of two or more numbers is a version.
fn dotted_words(word: &str) -> Vec<String> {
    let mut parts: Vec<&str> = word.split('.').filter(|p| !p.is_empty()).collect();
    let numbers = parts.iter().rev().take_while(|p| p.bytes().all(|b| b.is_ascii_digit())).count();
    if numbers >= 2 && numbers < parts.len() {
        parts.truncate(parts.len() - numbers);
    } else if let Some(at) = parts.iter().position(|p| is_v_number(p)).filter(|at| *at > 0 && parts[*at + 1..].iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()))) {
        parts.truncate(at);
    }
    parts.into_iter().map(String::from).collect()
}

fn is_v_number(part: &str) -> bool {
    part.strip_prefix(['v', 'V']).is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

fn is_version(word: &str) -> bool {
    let numeric = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit() || c == '.');
    match word.strip_prefix(['v', 'V']) {
        Some(rest) => numeric(rest),
        None => numeric(word) && word.contains('.'),
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Matching {
    pub matched: Vec<Install>,
    pub unmatched: Vec<Found>,
    /// Folders named like more than one game that nobody has settled: linked to none until answered.
    pub ambiguous: Vec<Ambiguous>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ambiguous {
    pub found: Found,
    pub candidates: Vec<String>,
}

/// What a saved answer is stored under: the folder's path, or its name when it has none.
pub fn ambiguity_key(found: &Found) -> String {
    found.path.clone().unwrap_or_else(|| name_key(&found.name))
}

struct Index<'a> {
    by_appid: HashSet<&'a str>,
    by_name: HashMap<String, Vec<&'a KnownGame>>,
}

impl<'a> Index<'a> {
    fn new(known: &'a [KnownGame]) -> Self {
        let mut by_name: HashMap<String, Vec<&KnownGame>> = HashMap::new();
        for game in known {
            let key = name_key(&game.name);
            if !key.is_empty() {
                by_name.entry(key).or_default().push(game);
            }
        }
        Index { by_appid: known.iter().map(|g| g.appid.as_str()).collect(), by_name }
    }

    fn by_id(&self, found: &Found) -> Option<String> {
        let store = found.store?;
        found.ids.iter().map(|id| store.appid(id)).find(|appid| self.by_appid.contains(appid.as_str()))
    }

    /// Games with the install's name. An install a store reported only matches that store's own games
    /// (a Steam install is not a GOG copy's install); a folder, which names no store, matches every copy.
    fn by_name(&self, found: &Found) -> Vec<String> {
        let Some(games) = self.by_name.get(&name_key(&found.name)) else { return vec![] };
        match found.store {
            Some(store) => games.iter().filter(|g| crate::stores::Store::of(&g.appid) == store).map(|g| g.appid.clone()).collect(),
            None => games.iter().map(|g| g.appid.clone()).collect(),
        }
    }
}

/// `found` in the order the scanner listed them (the more trusted source first). A game found by
/// two sources keeps the first.
pub fn match_installs(known: &[KnownGame], found: &[Found], settled: &HashMap<String, Vec<String>>) -> Matching {
    let index = Index::new(known);
    let mut out = Matching::default();
    let mut taken: HashSet<String> = HashSet::new();
    for f in found {
        let by_id = index.by_id(f);
        let mut appids = by_id.clone().map(|a| vec![a]).unwrap_or_else(|| index.by_name(f));
        if by_id.is_none() && f.store.is_none() && appids.len() > 1 {
            let chosen: Vec<String> = settled.get(&ambiguity_key(f)).map(|c| appids.iter().filter(|a| c.contains(a)).cloned().collect()).unwrap_or_default();
            if chosen.is_empty() {
                out.ambiguous.push(Ambiguous { found: f.clone(), candidates: appids });
                continue;
            }
            appids = chosen;
        }
        if appids.is_empty() {
            out.unmatched.push(f.clone());
            continue;
        }
        for appid in appids {
            if taken.insert(appid.clone()) {
                out.matched.push(Install { appid, source: f.source, path: f.path.clone(), name: f.name.clone(), exe: f.exe.clone() });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed::Source;
    use crate::stores::Store;

    fn known(list: &[(&str, &str)]) -> Vec<KnownGame> {
        list.iter().map(|(a, n)| KnownGame { appid: a.to_string(), name: n.to_string() }).collect()
    }

    #[test]
    fn names_share_a_key_across_punctuation_marks_and_notes() {
        let same = [
            ("The Witcher® 3: Wild Hunt", "witcher_3 wild-hunt"),
            ("Hades II", "HADES II (GOG)"),
            ("Half-Life 2", "Half Life 2"),
            ("Dungeons & Dragons", "Dungeons and Dragons"),
            ("Dishonored™ 2", "dishonored 2"),
        ];
        for (a, b) in same {
            assert_eq!(name_key(a), name_key(b), "{a} / {b}");
        }
        assert_ne!(name_key("Hades"), name_key("Hades II"));
        assert_eq!(name_key("[REDACTED]"), "redacted");
        assert_eq!(name_key("(Untitled)"), name_key("untitled"));
        assert_eq!(name_key("Hades (GOG)"), "hades", "a note after a name is still dropped");
        assert!(!name_key("The").is_empty(), "a lone 'the' is a name");
        assert_eq!(name_key("   "), "");
    }

    #[test]
    fn folder_names_lose_underscores_and_versions() {
        let cases = [("Hades_v1.2.3", "Hades"), ("Celeste", "Celeste"), ("Dead.Cells.1.0.3", "Dead Cells"), ("Stardew Valley v1.6", "Stardew Valley"), ("2048", "2048"), ("Dead.Cells.v1.2", "Dead Cells"), ("Dead.Cells.v1", "Dead Cells"), ("Half.Life.2", "Half Life 2")];
        for (folder, name) in cases {
            assert_eq!(folder_game_name(folder), name, "{folder}");
        }
    }

    #[test]
    fn the_store_id_beats_the_name() {
        let k = known(&[("1245620", "Elden Ring"), ("999", "Something Else")]);
        let f = Found::with_id(Source::Steam, Store::Steam, "1245620", "Totally Different Name", None);
        let m = match_installs(&k, &[f], &HashMap::new());
        assert_eq!(m.matched.len(), 1);
        assert_eq!(m.matched[0].appid, "1245620");
        assert!(m.unmatched.is_empty());
    }

    #[test]
    fn epic_tries_each_id_then_the_name() {
        let k = known(&[("epic:Sparrow", "Hades II"), ("epic:9c1b", "Other")]);
        let two = Found { source: Source::Epic, store: Some(Store::Epic), ids: vec!["zzz".into(), "Sparrow".into()], name: "x".into(), path: None, exe: None };
        assert_eq!(match_installs(&k, &[two], &HashMap::new()).matched[0].appid, "epic:Sparrow");
        let by_name = Found { source: Source::Epic, store: Some(Store::Epic), ids: vec!["nope".into()], name: "Hades 2".into(), path: None, exe: None };
        assert!(match_installs(&k, &[by_name], &HashMap::new()).matched.is_empty(), "Hades 2 is not Hades II");
        let right = Found::with_id(Source::Epic, Store::Epic, "nope", "hades ii", None);
        assert_eq!(match_installs(&k, &[right], &HashMap::new()).matched[0].appid, "epic:Sparrow");
    }

    #[test]
    fn a_shared_name_prefers_the_installing_store_and_a_folder_waits_for_an_answer_before_taking_any_copy() {
        let k = known(&[("1", "Celeste"), ("gog:2", "Celeste"), ("local:x", "Unrelated")]);
        let steam = Found::with_id(Source::Steam, Store::Steam, "77", "Celeste", None);
        assert_eq!(match_installs(&k, &[steam], &HashMap::new()).matched.iter().map(|i| i.appid.as_str()).collect::<Vec<_>>(), ["1"]);
        let folder = Found::named(Source::Folder, "celeste", Some("/g/celeste".into()));
        let m = match_installs(&k, std::slice::from_ref(&folder), &HashMap::new());
        assert!(m.matched.is_empty());
        assert_eq!((m.ambiguous[0].found.clone(), m.ambiguous[0].candidates.clone()), (folder.clone(), vec!["1".to_string(), "gog:2".to_string()]));
        let both = HashMap::from([("/g/celeste".to_string(), vec!["1".to_string(), "gog:2".to_string()])]);
        let m = match_installs(&k, std::slice::from_ref(&folder), &both);
        assert_eq!(m.matched.iter().map(|i| i.appid.as_str()).collect::<Vec<_>>(), ["1", "gog:2"]);
        assert_eq!(m.matched[0].path.as_deref(), Some("/g/celeste"));
        let one = HashMap::from([("/g/celeste".to_string(), vec!["gog:2".to_string()])]);
        assert_eq!(match_installs(&k, std::slice::from_ref(&folder), &one).matched.iter().map(|i| i.appid.as_str()).collect::<Vec<_>>(), ["gog:2"]);
        let stale = HashMap::from([("/g/celeste".to_string(), vec!["gone".to_string()])]);
        assert_eq!(match_installs(&k, std::slice::from_ref(&folder), &stale).ambiguous.len(), 1, "an answer naming no candidate settles nothing");
    }

    #[test]
    fn a_store_install_never_attaches_to_another_stores_copy_of_the_name() {
        let k = known(&[("gog:2", "Celeste")]);
        let steam = Found::with_id(Source::Steam, Store::Steam, "77", "Celeste", Some("/steam/Celeste".into()));
        let m = match_installs(&k, &[steam], &HashMap::new());
        assert!(m.matched.is_empty());
        assert_eq!(m.unmatched.len(), 1);
        let folder = Found::named(Source::Folder, "Celeste", Some("/g/Celeste".into()));
        assert_eq!(match_installs(&k, &[folder], &HashMap::new()).matched.len(), 1, "a folder names no store");
    }

    #[test]
    fn unmatched_installs_come_back_and_the_first_source_keeps_a_game() {
        let k = known(&[("5", "Hollow Knight")]);
        let found = [
            Found::with_id(Source::Steam, Store::Steam, "5", "Hollow Knight", Some("/steam".into())),
            Found::named(Source::Folder, "Hollow Knight", Some("/folder".into())),
            Found::named(Source::Folder, "Mystery Game", None),
        ];
        let m = match_installs(&k, &found, &HashMap::new());
        assert_eq!(m.matched.len(), 1);
        assert_eq!((m.matched[0].source, m.matched[0].path.as_deref()), (Source::Steam, Some("/steam")));
        assert_eq!(m.unmatched.len(), 1);
        assert_eq!(m.unmatched[0].name, "Mystery Game");
    }

    #[test]
    fn empty_inputs_match_nothing_and_nameless_games_never_match() {
        assert_eq!(match_installs(&[], &[], &HashMap::new()), Matching::default());
        let k = known(&[("1", "™")]);
        assert!(match_installs(&k, &[Found::named(Source::Folder, "®", None)], &HashMap::new()).matched.is_empty());
    }
}
