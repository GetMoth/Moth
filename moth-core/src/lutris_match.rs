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
