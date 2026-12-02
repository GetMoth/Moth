//! Picks which Lutris.net search result, if any, is the game Moth was asked about. The rule is
//! strict on purpose: a wrong cover is worse than the generated placeholder, so only a normalised
//! exact match (optionally ignoring edition words) or a near-identical word set counts, and two
//! equally good answers mean no answer.

use std::collections::BTreeSet;

/// Words that name an edition of a game, not a different game.
const EDITION_WORDS: &[&str] = &[
    "remastered", "remaster", "definitive", "edition", "goty", "deluxe", "complete", "enhanced", "ultimate", "anniversary", "gold", "standard", "legendary", "hd",
    "directors", "cut", "collection",
];
const FILLER: &[&str] = &["the", "a", "an", "of"];
const ROMAN: &[(&str, &str)] = &[("ii", "2"), ("iii", "3"), ("iv", "4"), ("v", "5"), ("vi", "6"), ("vii", "7"), ("viii", "8"), ("ix", "9")];
/// Word-set similarity (Jaccard) a non-identical title must reach.
pub const MIN_SIMILARITY: f64 = 0.85;
/// A runner-up this close to the best score makes the answer ambiguous.
const AMBIGUOUS_WITHIN: f64 = 0.05;

/// Lower-case words, punctuation and trademark signs gone, `&` read as "and".
fn words(name: &str) -> Vec<String> {
    let spaced: String = name
        .to_lowercase()
        .replace('&', " and ")
        .replace("'s ", "s ")
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    spaced.split_whitespace().map(String::from).collect()
}

/// "Hades II" and "Hades 2" are one title: a Roman numeral after the first word is its digit.
fn with_digits(words: Vec<String>) -> Vec<String> {
    words
        .into_iter()
        .enumerate()
        .map(|(i, w)| match ROMAN.iter().find(|(r, _)| *r == w) {
            Some((_, digit)) if i > 0 => (*digit).to_string(),
            _ => w,
        })
        .collect()
}

/// The comparable form of a title with every word kept (only filler articles and punctuation go).
pub fn normalise(name: &str) -> String {
    with_digits(words(name)).into_iter().filter(|w| !FILLER.contains(&w.as_str())).collect::<Vec<_>>().join(" ")
}

fn core_words(name: &str) -> BTreeSet<String> {
    with_digits(words(name)).into_iter().filter(|w| !FILLER.contains(&w.as_str()) && !EDITION_WORDS.contains(&w.as_str()) && w != "and").collect()
}

fn similarity(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    a.intersection(b).count() as f64 / a.union(b).count() as f64
}

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
struct Score(f64);

/// 3.0 for the same title, 2.0 for the same title without edition words, else the word-set
/// similarity (only when it clears `MIN_SIMILARITY`, and never for single-word titles).
fn score(query: &str, candidate: &str) -> Option<Score> {
    let (q, c) = (normalise(query), normalise(candidate));
    if q.is_empty() || c.is_empty() {
        return None;
    }
    if q == c {
        return Some(Score(3.0));
    }
    let (qw, cw) = (core_words(query), core_words(candidate));
    if qw.is_empty() || qw == cw {
        return (!qw.is_empty()).then_some(Score(2.0));
    }
    let s = similarity(&qw, &cw);
    (s >= MIN_SIMILARITY && qw.len() >= 2 && cw.len() >= 2).then_some(Score(s))
}

/// The index of the one candidate that is clearly `query`, or `None`.
pub fn best_match(query: &str, candidates: &[&str]) -> Option<usize> {
    let mut scored: Vec<(usize, Score)> = candidates.iter().enumerate().filter_map(|(i, c)| score(query, c).map(|s| (i, s))).collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    let (best_index, best) = *scored.first()?;
    let runner_up = scored.get(1).map(|(_, s)| s.0);
    let tied = runner_up.is_some_and(|r| r >= best.0 || (best.0 < 2.0 && best.0 - r < AMBIGUOUS_WITHIN));
    (!tied).then_some(best_index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(query: &str, candidates: &[&str]) -> Option<String> {
        best_match(query, candidates).map(|i| candidates[i].to_string())
    }

    #[test]
    fn the_same_title_matches_whatever_the_case_and_punctuation() {
        let table = [
            ("Zenless Zone Zero", "zenless zone zero"),
            ("Hades", "HADES"),
            ("Dishonored: Death of the Outsider", "Dishonored - Death of the Outsider"),
            ("Marvel's Spider-Man", "Marvels Spider Man"),
            ("Tom Clancy's The Division", "Tom Clancys The Division"),
            ("Disco Elysium", "Disco Elysium™"),
            ("Katamari Damacy Reroll", "katamari damacy reroll"),
            ("Ratchet & Clank", "Ratchet and Clank"),
        ];
        for (query, candidate) in table {
            assert_eq!(pick(query, &["Something Else Entirely", candidate]).as_deref(), Some(candidate), "{query}");
        }
    }

    #[test]
    fn an_edition_or_subtitle_of_the_same_game_matches() {
        let hit = "The Witcher 3: Wild Hunt";
        assert_eq!(pick("The Witcher 3: Wild Hunt — Remastered", &["The Witcher 2", hit]).as_deref(), Some(hit));
        assert_eq!(pick("Witcher 3 Wild Hunt Complete Edition", &[hit]).as_deref(), Some(hit));
        assert_eq!(pick("Hades II", &["Hades", "Hades 2"]).as_deref(), Some("Hades 2"));
        assert_eq!(pick("Core Keeper", &["Core Keeper: Definitive Edition"]).as_deref(), Some("Core Keeper: Definitive Edition"));
    }

    #[test]
    fn a_different_game_is_never_accepted() {
        let table = [
            ("Hades", vec!["Hades II", "Hades' Star", "Hadestown"]),
            ("Resident Evil 2", vec!["Resident Evil 3", "Resident Evil", "Resident Evil 4"]),
            ("Total War: Warhammer III", vec!["Total War", "Total War: Warhammer", "Total War: Warhammer II"]),
            ("Soulframe", vec!["Warframe", "Soul Calibur"]),
            ("Chaos Zero Nightmare", vec!["Zenless Zone Zero", "Nightmare Reaper"]),
            ("Fallout", vec!["Fallout 2", "Fallout 3"]),
            ("The", vec!["The Witness"]),
            ("", vec!["Anything"]),
        ];
        for (query, candidates) in table {
            assert_eq!(best_match(query, &candidates), None, "{query}");
        }
    }

    #[test]
    fn two_equally_good_answers_mean_no_answer() {
        assert_eq!(best_match("Prey", &["Prey", "Prey"]), None);
        assert_eq!(best_match("Doom", &["DOOM", "Doom"]), None);
        assert_eq!(best_match("Mass Effect Legendary Edition", &["Mass Effect", "Mass Effect: Legendary Edition"]), Some(1));
        assert_eq!(best_match("Prey", &["Prey (2017)", "Prey"]), Some(1));
    }

    #[test]
    fn a_near_identical_word_set_needs_a_high_bar() {
        assert!(best_match("Star Wars Jedi Fallen Order Deluxe", &["Star Wars Jedi: Fallen Order"]).is_some());
        assert_eq!(best_match("Star Wars Jedi Survivor", &["Star Wars Jedi: Fallen Order"]), None);
        assert_eq!(best_match("Dark Souls", &["Dark Souls III"]), None);
    }

    #[test]
    fn normalise_keeps_every_word_but_articles() {
        assert_eq!(normalise("The Witcher 3: Wild Hunt — Remastered"), "witcher 3 wild hunt remastered");
        assert_eq!(normalise("  Hades   II "), "hades 2");
        assert_eq!(normalise("V Rising"), "v rising");
        assert_eq!(normalise("™ ® ©"), "");
    }
}
