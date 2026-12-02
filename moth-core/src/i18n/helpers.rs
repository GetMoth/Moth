use super::{tr_plural, tr_with, Lang};
use crate::connector_state::plural_grouped;

pub(crate) fn plural(lang: Lang, n: u32, one: &str, many: &str) -> String {
    plural_grouped(lang, i64::from(n), one, many)
}

pub(crate) fn thousands(lang: Lang, n: i64) -> String {
    super::group(lang, n)
}

pub(crate) fn duration_text(lang: Lang, days: f64) -> String {
    let days = if days.is_finite() { days.max(0.0) } else { 0.0 };
    if days < 60.0 {
        let w = ((days / 7.0).round() as i64).max(1);
        return tr_plural(lang, w, "{} week", "{} weeks");
    }
    let months = (days / 30.4).round() as i64;
    let (y, m) = (months / 12, months % 12);
    let years = tr_plural(lang, y, "{} year", "{} years");
    let rest = tr_plural(lang, m, "{} month", "{} months");
    match (y, m) {
        (0, _) => rest,
        (_, 0) => years,
        _ => tr_with(lang, "{} {}", &[&years, &rest]),
    }
}

pub(crate) fn join_and(lang: Lang, items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => tr_with(lang, "{} and {}", &[&init.join(", "), last]),
    }
}

pub(crate) fn ago_text(lang: Lang, days: Option<i64>) -> String {
    match days {
        None => super::tr(lang, "never"),
        Some(d) if d <= 0 => super::tr(lang, "today"),
        Some(1) => super::tr(lang, "yesterday"),
        Some(d) => super::tr_plural(lang, d, "{} days ago", "{} days ago"),
    }
}

enum Final {
    Consonant,
    Rieul,
    Vowel,
}

fn final_sound(c: char) -> Option<Final> {
    let pick = |has: bool, rieul: bool| Some(if rieul { Final::Rieul } else if has { Final::Consonant } else { Final::Vowel });
    match c {
        '\u{ac00}'..='\u{d7a3}' => {
            let jong = (c as u32 - 0xac00) % 28;
            pick(jong != 0, jong == 8)
        }
        '0' | '3' | '6' => pick(true, false),
        '1' | '7' | '8' => pick(true, true),
        '2' | '4' | '5' | '9' => pick(false, false),
        'l' | 'L' => pick(true, true),
        'm' | 'M' | 'n' | 'N' => pick(true, false),
        c if c.is_ascii_alphabetic() => pick(false, false),
        _ => None,
    }
}

fn sound_before(text: &str) -> Option<Final> {
    let mut letters = text.chars().rev().filter(|c| c.is_alphanumeric());
    let last = letters.next()?;
    if matches!(last, 'g' | 'G') && matches!(letters.next(), Some('n' | 'N')) {
        return Some(Final::Consonant);
    }
    final_sound(last)
}

/// Korean particles that depend on the sound before them are written as pairs in the catalogue
/// (`이(가)`, `을(를)`, `와(과)`, `은(는)`, `(으)로`); this picks the right half once the slots are filled.
/// A word that ends in something with no reading (a symbol, an emoji) keeps the pair.
pub(crate) fn korean_particles(text: &str) -> String {
    const PAIRS: [(&str, &str, &str); 9] = [("이(가)", "이", "가"), ("가(이)", "이", "가"), ("을(를)", "을", "를"), ("를(을)", "을", "를"), ("와(과)", "과", "와"), ("과(와)", "과", "와"), ("은(는)", "은", "는"), ("는(은)", "은", "는"), ("(으)로", "으로", "로")];
    let mut out = text.to_string();
    for (pair, with_final, without_final) in PAIRS {
        let mut result = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(at) = rest.find(pair) {
            result.push_str(&rest[..at]);
            let sound = sound_before(&result);
            let pick = match sound {
                Some(Final::Consonant) => with_final,
                Some(Final::Rieul) if pair == "(으)로" => without_final,
                Some(Final::Rieul) => with_final,
                Some(Final::Vowel) => without_final,
                None => pair,
            };
            result.push_str(pick);
            rest = &rest[at + pair.len()..];
        }
        result.push_str(rest);
        out = result;
    }
    out
}
