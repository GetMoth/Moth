/// v20 §10.11: every whitespace-separated word must appear somewhere in the
/// game's fields (a one- or two-letter typo still counts, see `word_matches`) (name, genres, developer, store, status, shelves),
/// case-insensitively. An empty query matches everything.
pub fn matches(query: &str, fields: &[&str]) -> bool {
    matches_haystack(query, &haystack(fields))
}

/// The lower-cased text `matches` searches. Views ship it per game so a
/// screen can filter on every keystroke with `matches_haystack`'s one rule:
/// each query word is a substring of the haystack.
pub fn haystack(fields: &[&str]) -> String {
    fields.join(" ").to_lowercase()
}

pub fn matches_haystack(query: &str, haystack: &str) -> bool {
    query.split_whitespace().all(|w| word_matches(&w.to_lowercase(), haystack))
}

/// A word is found as a substring, or, from four letters up, as a near miss of one haystack word:
/// one slip (a missing, extra, wrong or swapped letter) for 4-7 letters, two for 8 or more. The
/// first letter must be right, which keeps unrelated short words apart.
fn word_matches(word: &str, haystack: &str) -> bool {
    if haystack.contains(word) {
        return true;
    }
    let letters: Vec<char> = word.chars().collect();
    let allowed = match letters.len() {
        0..=3 => return false,
        4..=7 => 1,
        _ => 2,
    };
    haystack
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().next() == letters.first().copied())
        .any(|t| slips(&letters, &t.chars().collect::<Vec<_>>()) <= allowed)
}

/// Edit distance where swapping two neighbouring letters is one slip (optimal string alignment).
fn slips(a: &[char], b: &[char]) -> usize {
    let mut rows = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1).min(rows[i][j - 1] + 1).min(rows[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_agrees_with_the_frontend_cases() {
        let cases: serde_json::Value = serde_json::from_str(include_str!("../testdata/text_parity.json")).unwrap();
        for case in cases["search"].as_array().unwrap() {
            let (haystack, query, want) = (case[0].as_str().unwrap(), case[1].as_str().unwrap(), case[2].as_bool().unwrap());
            assert_eq!(matches_haystack(query, haystack), want, "{query:?} in {haystack:?}");
        }
    }

    #[test]
    fn every_word_must_match_somewhere() {
        let fields = ["Hades", "Roguelike Action", "Supergiant", "Steam", "Finished", "Couch"];
        assert!(matches("roguelike steam", &fields));
        assert!(matches("  HADES  ", &fields));
        assert!(!matches("roguelike gog", &fields));
        assert!(matches("", &fields));
        assert!(matches_haystack("rogue steam", &haystack(&fields)));
    }

    #[test]
    fn a_typo_still_finds_the_game_but_short_words_and_wrong_first_letters_do_not() {
        let h = haystack(&["Hollow Knight", "Metroidvania"]);
        assert!(matches_haystack("holow", &h));
        assert!(matches_haystack("hollow knigth", &h));
        assert!(matches_haystack("metroidvnia", &h));
        assert!(!matches_haystack("kollow", &h));
        assert!(!matches_haystack("hxl", &h));
        assert!(!matches_haystack("zagreus", &h));
    }
}
