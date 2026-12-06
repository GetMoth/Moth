use chrono::{Datelike, NaiveDate};

use super::{tr, Lang};

fn separators(lang: Lang) -> (&'static str, &'static str) {
    match lang {
        Lang::German | Lang::Spanish | Lang::Portuguese | Lang::Italian | Lang::Dutch | Lang::Turkish | Lang::Danish => (".", ","),
        Lang::Indonesian | Lang::Vietnamese => (".", ","),
        Lang::Hungarian | Lang::French | Lang::Polish | Lang::Czech | Lang::Swedish | Lang::Norwegian | Lang::Finnish | Lang::Russian | Lang::Ukrainian | Lang::Serbian | Lang::Latvian | Lang::Estonian => ("\u{202f}", ","),
        _ => (",", "."),
    }
}

/// The thousands separator `group` puts between digit groups, for a number the frontend counts up to.
pub fn group_separator(lang: Lang) -> &'static str {
    separators(lang).0
}

pub fn group(lang: Lang, n: i64) -> String {
    let (sep, _) = separators(lang);
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push_str(sep);
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

pub fn decimal(lang: Lang, value: f64, places: usize) -> String {
    let (_, point) = separators(lang);
    let text = format!("{:.*}", places, value);
    let (whole, frac) = text.split_once('.').map_or((text.as_str(), None), |(w, f)| (w, Some(f)));
    let whole: i64 = whole.parse().unwrap_or(0);
    let negative_zero = value < 0.0 && whole == 0;
    let mut out = group(lang, whole);
    if negative_zero {
        out.insert(0, '-');
    }
    if let Some(f) = frac {
        out.push_str(point);
        out.push_str(f);
    }
    out
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

fn lower_in(lang: Lang, word: String, langs: &[Lang]) -> String {
    if langs.contains(&lang) {
        word.to_lowercase()
    } else {
        word
    }
}

pub fn month_short(lang: Lang, date: NaiveDate) -> String {
    lower_in(lang, tr(lang, MONTHS[date.month0() as usize]), &[Lang::Finnish, Lang::Czech, Lang::Danish])
}

pub fn weekday_short(lang: Lang, date: NaiveDate) -> String {
    lower_in(lang, tr(lang, WEEKDAYS[date.weekday().num_days_from_monday() as usize]), &[Lang::Finnish])
}

/// The month as it reads after a day number, where that differs from `month_short`: the genitive ("5 мая", "5 maja").
fn month_in_date(lang: Lang, date: NaiveDate) -> String {
    let genitive = match (lang, date.month()) {
        (Lang::Russian, 5) => Some("\u{43c}\u{430}\u{44f}"),
        (Lang::Polish | Lang::Serbian, 5) => Some("maja"),
        (Lang::Serbian, 6) => Some("juna"),
        (Lang::Serbian, 7) => Some("jula"),
        _ => None,
    };
    genitive.map_or_else(|| month_short(lang, date), str::to_string)
}

/// The full weekday name as it reads inside a sentence: lower case in the languages that write it so ("lundi", "lunes").
pub fn weekday_in_sentence(lang: Lang, date: NaiveDate) -> String {
    let name = tr(lang, &date.format("%A").to_string());
    let lower = matches!(
        lang,
        Lang::Czech | Lang::Danish | Lang::Spanish | Lang::Estonian | Lang::Finnish | Lang::French | Lang::Hungarian | Lang::Italian | Lang::Latvian | Lang::Norwegian | Lang::Dutch | Lang::Polish | Lang::Portuguese | Lang::Russian | Lang::Serbian | Lang::Swedish | Lang::Turkish | Lang::Ukrainian | Lang::Vietnamese
    );
    if lang == Lang::Vietnamese {
        return name.to_lowercase();
    }
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if lower => first.to_lowercase().chain(chars).collect(),
        _ => name,
    }
}

fn cjk(lang: Lang) -> bool {
    matches!(lang, Lang::Japanese | Lang::Chinese | Lang::Korean)
}

fn day_month(lang: Lang, date: NaiveDate) -> String {
    let (d, m) = (date.day(), month_in_date(lang, date));
    match lang {
        Lang::Japanese | Lang::Chinese => format!("{m}{d}\u{65e5}"),
        Lang::Korean => format!("{m} {d}\u{c77c}"),
        Lang::Hungarian => format!("{m} {d}."),
        Lang::German | Lang::Czech | Lang::Danish | Lang::Norwegian | Lang::Finnish | Lang::Serbian | Lang::Latvian | Lang::Estonian => format!("{d}. {m}"),
        _ => format!("{d} {m}"),
    }
}

/// A run of days, ordered and marked the way `day_month` writes one day: "1–5 Mar", "1.–5. Mär", "3月1〜5日".
pub fn day_range(lang: Lang, from: NaiveDate, to: NaiveDate) -> String {
    if from == to {
        return day_month(lang, from);
    }
    if (from.year(), from.month()) != (to.year(), to.month()) {
        return format!("{} \u{2013} {}", day_month(lang, from), day_month(lang, to));
    }
    let (a, b, m) = (from.day(), to.day(), month_in_date(lang, from));
    match lang {
        Lang::Japanese => format!("{m}{a}\u{301c}{b}\u{65e5}"),
        Lang::Chinese => format!("{m}{a}\u{2013}{b}\u{65e5}"),
        Lang::Korean => format!("{m} {a}\u{2013}{b}\u{c77c}"),
        Lang::Hungarian => format!("{m} {a}\u{2013}{b}."),
        Lang::German | Lang::Czech | Lang::Danish | Lang::Norwegian | Lang::Finnish | Lang::Serbian | Lang::Latvian | Lang::Estonian => format!("{a}.\u{2013}{b}. {m}"),
        _ => format!("{a}\u{2013}{b} {m}"),
    }
}

pub fn day_label(lang: Lang, date: NaiveDate, this_year: i32) -> String {
    let base = day_month(lang, date);
    if date.year() == this_year {
        return base;
    }
    let y = date.year();
    match lang {
        Lang::Japanese | Lang::Chinese => format!("{y}\u{5e74}{base}"),
        Lang::Korean => format!("{y}\u{b144} {base}"),
        Lang::Hungarian => format!("{y}. {base}"),
        _ => format!("{base} {y}"),
    }
}

pub fn day_label_dow(lang: Lang, date: NaiveDate, this_year: i32) -> String {
    let (w, rest) = (weekday_short(lang, date), day_label(lang, date, this_year));
    if cjk(lang) {
        format!("{rest} {w}")
    } else {
        format!("{w} {rest}")
    }
}
