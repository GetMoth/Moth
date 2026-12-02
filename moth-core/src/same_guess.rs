//! "Maybe the same game": names an import added as new games that are close to a game the library
//! already has. Pure: plain names in, pairs out. The import still adds every such row as its own
//! game, so a wrong guess loses nothing; the report lets the person merge the right ones.

use serde::Serialize;

const NOISE: [&str; 14] = [
    " game of the year ",
    " goty ",
    " director s cut ",
    " definitive ",
    " complete ",
    " ultimate ",
    " deluxe ",
    " remastered ",
    " remaster ",
    " enhanced ",
    " edition ",
    " the ",
    " hd ",
    " anniversary ",
];
const ROMAN: [&str; 10] = ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"];
const MAX_TAIL: usize = 3;
const MIN_FUZZY_LEN: usize = 10;
const MAX_PAIRS: usize = 500;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SameGuess {
    pub new_appid: String,
    pub new_name: String,
    pub existing_appid: String,
    pub existing_name: String,
}

fn tokens(name: &str) -> Vec<String> {
    let spaced: String = name.chars().flat_map(|c| if c.is_alphanumeric() { c.to_lowercase().collect::<Vec<_>>() } else { vec![' '] }).collect();
    let mut s = format!(" {} ", spaced.split_whitespace().collect::<Vec<_>>().join(" "));
    for noise in NOISE {
        while s.contains(noise) {
            s = s.replace(noise, " ");
        }
    }
    s.split_whitespace().map(String::from).collect()
}

fn is_sequel(token: &str) -> bool {
    token.chars().all(|c| c.is_ascii_digit()) || ROMAN.contains(&token)
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (diag + usize::from(ca != *cb)).min(row[j] + 1).min(up + 1);
            diag = up;
        }
    }
    row[b.len()]
}

fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

fn alike(a: &[String], b: &[String]) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let tail = &long[short.len()..];
    if short.len() >= 2 && !tail.is_empty() && tail.len() <= MAX_TAIL && long.starts_with(short) && !is_sequel(&tail[0]) {
        return true;
    }
    let (ka, kb) = (a.concat(), b.concat());
    ka.chars().count() >= MIN_FUZZY_LEN && kb.chars().count() >= MIN_FUZZY_LEN && digits(&ka) == digits(&kb) && distance(&ka, &kb) <= 2
}

/// Whether two names are close enough to be the same game, by the same rule as `guess_same`.
pub fn same_name(a: &str, b: &str) -> bool {
    alike(&tokens(a), &tokens(b))
}

/// For each newly added game, the first existing game its name is close to.
pub fn guess_same(added: &[(String, String)], known: &[(String, String)]) -> Vec<SameGuess> {
    let known: Vec<(&(String, String), Vec<String>)> = known.iter().map(|k| (k, tokens(&k.1))).collect();
    let mut out = Vec::new();
    for new in added {
        let mine = tokens(&new.1);
        if let Some((k, _)) = known.iter().find(|(k, t)| k.0 != new.0 && alike(&mine, t)) {
            out.push(SameGuess { new_appid: new.0.clone(), new_name: new.1.clone(), existing_appid: k.0.clone(), existing_name: k.1.clone() });
            if out.len() >= MAX_PAIRS {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(a: &str, b: &str) -> usize {
        guess_same(&[("local:new".into(), a.into())], &[("10".into(), b.into())]).len()
    }

    #[test]
    fn edition_words_and_the_do_not_hide_a_match() {
        assert_eq!(pair("The Witcher 3: Wild Hunt - Game of the Year Edition", "The Witcher 3: Wild Hunt"), 1);
        assert_eq!(pair("Dark Souls Remastered", "Dark Souls"), 1);
        assert_eq!(pair("Dark Souls III Deluxe Edition", "Dark Souls III"), 1);
    }

    #[test]
    fn a_subtitle_matches_but_a_sequel_does_not() {
        assert_eq!(pair("Dishonored Death of the Outsider", "Dishonored"), 0);
        assert_eq!(pair("Hollow Knight Voidheart", "Hollow Knight"), 1);
        assert_eq!(pair("Hades II", "Hades"), 0);
        assert_eq!(pair("Hollow Knight 2", "Hollow Knight"), 0);
    }

    #[test]
    fn a_typo_in_a_long_name_matches_unless_a_number_differs() {
        assert_eq!(pair("Disco Elyseum", "Disco Elysium"), 1);
        assert_eq!(pair("Assassins Creed 2 Brotherhood", "Assassins Creed 3 Brotherhood"), 0);
        assert_eq!(pair("Portal", "Portel"), 0, "short names are not guessed at");
    }

    #[test]
    fn a_game_is_not_paired_with_itself_and_only_the_first_hit_counts() {
        let added = vec![("local:a".to_string(), "Hollow Knight Voidheart".to_string())];
        let known = vec![("local:a".to_string(), "Hollow Knight Voidheart".to_string()), ("1".to_string(), "Hollow Knight".to_string()), ("2".to_string(), "Hollow Knight Godmaster".to_string())];
        let out = guess_same(&added, &known);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].existing_appid, "1");
    }
}
