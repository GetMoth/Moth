use chrono::{Datelike, NaiveDate, Weekday};

use super::{day_label, day_label_dow, month_short, weekday_short, Lang};

/// The role a date plays in a sentence. `From` and `To` are the two ends of a move ("moved from 3 Mar to 10 Apr"),
/// `Until` the end of a span, `Since` the start of one that runs to now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatePrep {
    On,
    By,
    Around,
    After,
    From,
    To,
    Until,
    Since,
}

/// Whether `day_phrase` carries the preposition or case for `lang`, so its catalogue texts leave it out.
pub fn joins_date(lang: Lang) -> bool {
    matches!(lang, Lang::Italian | Lang::French | Lang::Spanish | Lang::German | Lang::Dutch | Lang::Russian | Lang::Estonian | Lang::Latvian)
}

/// `day_phrase` for the On role with the weekday in front of the day ("am Mo 5. Mär", "le lun. 5 mars", "E 5. märtsil").
pub fn day_phrase_dow(lang: Lang, date: NaiveDate, this_year: i32) -> String {
    let weekday = weekday_short(lang, date);
    match lang {
        Lang::French => format!("le {weekday} {}", french(lang, date, this_year, DatePrep::On).trim_start_matches("le ")),
        Lang::Estonian => format!("{weekday} {}", estonian(date, this_year, DatePrep::On)),
        Lang::Latvian => format!("{weekday} {}", latvian(date, this_year, DatePrep::On)),
        Lang::Italian => day_label_dow(lang, date, this_year),
        Lang::Czech | Lang::Danish | Lang::Norwegian | Lang::Swedish => format!("{} {}", weekday.to_lowercase(), day_label(lang, date, this_year)),
        Lang::Russian => format!("{} {}", if date.weekday() == Weekday::Tue { "\u{432}\u{43e}" } else { "\u{432}" }, day_label_dow(lang, date, this_year)),
        _ => format!("{}{}", lead(lang, DatePrep::On).unwrap_or(""), day_label_dow(lang, date, this_year)),
    }
}

/// A date ready to drop into a sentence for its role (see app/src/i18n/README.md for which languages carry the preposition).
pub fn day_phrase(lang: Lang, date: NaiveDate, this_year: i32, prep: DatePrep) -> String {
    match lang {
        Lang::Italian => italian(lang, date, this_year, prep),
        Lang::French => french(lang, date, this_year, prep),
        Lang::Estonian => estonian(date, this_year, prep),
        Lang::Latvian => latvian(date, this_year, prep),
        Lang::Russian if date.day() == 2 && matches!(prep, DatePrep::From | DatePrep::Since) => format!("\u{441}\u{43e} {}", day_label(lang, date, this_year)),
        Lang::Russian if date.day() == 2 && prep == DatePrep::By => format!("\u{43a}\u{43e} {}", day_label(lang, date, this_year)),
        _ => match lead(lang, prep) {
            Some(lead) => format!("{lead}{}", day_label(lang, date, this_year)),
            None => day_label(lang, date, this_year),
        },
    }
}

fn lead(lang: Lang, prep: DatePrep) -> Option<&'static str> {
    use DatePrep::*;
    let table: [&str; 8] = match lang {
        Lang::Spanish => ["el ", "para el ", "hacia el ", "después del ", "del ", "al ", "hasta el ", "desde el "],
        Lang::German => ["am ", "bis zum ", "etwa am ", "nach dem ", "vom ", "auf den ", "bis zum ", "seit dem "],
        Lang::Dutch => ["op ", "tegen ", "rond ", "na ", "van ", "naar ", "tot ", "sinds "],
        Lang::Russian => ["", "к ", "около ", "после ", "с ", "на ", "до ", "с "],
        _ => return None,
    };
    let at = match prep {
        On => 0,
        By => 1,
        Around => 2,
        After => 3,
        From => 4,
        To => 5,
        Until => 6,
        Since => 7,
    };
    Some(table[at])
}

fn year_tail(date: NaiveDate, this_year: i32) -> String {
    if date.year() == this_year { String::new() } else { format!(" {}", date.year()) }
}

fn italian(lang: Lang, date: NaiveDate, this_year: i32, prep: DatePrep) -> String {
    use DatePrep::*;
    let d = date.day();
    let day = if d == 1 { "1\u{b0}".to_string() } else { d.to_string() };
    let vowel = matches!(d, 8 | 11);
    let (plain, elided) = match prep {
        On => ("il ", "l'"),
        By => ("entro il ", "entro l'"),
        Around => ("intorno al ", "intorno all'"),
        After => ("dopo il ", "dopo l'"),
        From | Since => ("dal ", "dall'"),
        To => ("al ", "all'"),
        Until => ("fino al ", "fino all'"),
    };
    let lead = if vowel { elided } else { plain };
    format!("{lead}{day} {}{}", month_short(lang, date), year_tail(date, this_year))
}

fn french(lang: Lang, date: NaiveDate, this_year: i32, prep: DatePrep) -> String {
    use DatePrep::*;
    let d = date.day();
    let day = if d == 1 { "1er".to_string() } else { d.to_string() };
    let lead = match prep {
        On => "le ",
        By => "d'ici le ",
        Around => "vers le ",
        After => "après le ",
        From => "du ",
        To => "au ",
        Until => "jusqu'au ",
        Since => "depuis le ",
    };
    format!("{lead}{day} {}{}", month_short(lang, date), year_tail(date, this_year))
}

/// Estonian month names in the genitive; the case endings below go on this stem.
const ET_GENITIVE: [&str; 12] = ["jaanuari", "veebruari", "märtsi", "aprilli", "mai", "juuni", "juuli", "augusti", "septembri", "oktoobri", "novembri", "detsembri"];

fn estonian(date: NaiveDate, this_year: i32, prep: DatePrep) -> String {
    use DatePrep::*;
    let stem = ET_GENITIVE[date.month0() as usize];
    let year = if date.year() == this_year { String::new() } else { format!("{}. aasta ", date.year()) };
    let day = format!("{year}{}. ", date.day());
    match prep {
        On => format!("{day}{stem}l"),
        By => format!("{day}{stem}ks"),
        Around => format!("{day}{stem} paiku"),
        After => format!("pärast {day}{stem}"),
        From => format!("{day}{stem}lt"),
        To => format!("{day}{stem}le"),
        Until => format!("{day}{stem}ni"),
        Since => format!("{day}{stem}st"),
    }
}

/// Latvian month names as (genitive, dative, accusative, locative).
const LV_CASES: [[&str; 4]; 12] = [
    ["janvāra", "janvārim", "janvāri", "janvārī"],
    ["februāra", "februārim", "februāri", "februārī"],
    ["marta", "martam", "martu", "martā"],
    ["aprīļa", "aprīlim", "aprīli", "aprīlī"],
    ["maija", "maijam", "maiju", "maijā"],
    ["jūnija", "jūnijam", "jūniju", "jūnijā"],
    ["jūlija", "jūlijam", "jūliju", "jūlijā"],
    ["augusta", "augustam", "augustu", "augustā"],
    ["septembra", "septembrim", "septembri", "septembrī"],
    ["oktobra", "oktobrim", "oktobri", "oktobrī"],
    ["novembra", "novembrim", "novembri", "novembrī"],
    ["decembra", "decembrim", "decembri", "decembrī"],
];

fn latvian(date: NaiveDate, this_year: i32, prep: DatePrep) -> String {
    use DatePrep::*;
    let [genitive, dative, accusative, locative] = LV_CASES[date.month0() as usize];
    let year = if date.year() == this_year { String::new() } else { format!("{}. gada ", date.year()) };
    let day = format!("{year}{}. ", date.day());
    match prep {
        On => format!("{day}{locative}"),
        By | Until => format!("līdz {day}{dative}"),
        Around => format!("ap {day}{accusative}"),
        After => format!("pēc {day}{genitive}"),
        Since => format!("kopš {day}{genitive}"),
        From => format!("no {day}{genitive}"),
        To => format!("uz {day}{accusative}"),
    }
}

const FI_INESSIVE: [&str; 12] = ["tammikuussa", "helmikuussa", "maaliskuussa", "huhtikuussa", "toukokuussa", "kesäkuussa", "heinäkuussa", "elokuussa", "syyskuussa", "lokakuussa", "marraskuussa", "joulukuussa"];
const HU_INESSIVE: [&str; 12] = ["januárban", "februárban", "márciusban", "áprilisban", "májusban", "júniusban", "júliusban", "augusztusban", "szeptemberben", "októberben", "novemberben", "decemberben"];
const HU_INESSIVE_OF_YEAR: [&str; 12] = ["januárjában", "februárjában", "márciusában", "áprilisában", "májusában", "júniusában", "júliusában", "augusztusában", "szeptemberében", "októberében", "novemberében", "decemberében"];

/// "in March" (or "in March 2025") for a language that says it with a case ending on the month; `None` where the
/// catalogue's "in {}" frame says it. `month` is 1 to 12.
pub fn in_month(lang: Lang, month: u32, year: Option<i32>) -> Option<String> {
    let at = (month.clamp(1, 12) - 1) as usize;
    Some(match (lang, year) {
        (Lang::Finnish, None) => FI_INESSIVE[at].to_string(),
        (Lang::Finnish, Some(y)) => format!("{} {y}", FI_INESSIVE[at]),
        (Lang::Estonian, None) => format!("{}s", ET_GENITIVE[at]),
        (Lang::Estonian, Some(y)) => format!("{y}. aasta {}s", ET_GENITIVE[at]),
        (Lang::Latvian, None) => LV_CASES[at][3].to_string(),
        (Lang::Latvian, Some(y)) => format!("{y}. gada {}", LV_CASES[at][3]),
        (Lang::Hungarian, None) => HU_INESSIVE[at].to_string(),
        (Lang::Hungarian, Some(y)) => format!("{y} {}", HU_INESSIVE_OF_YEAR[at]),
        _ => return None,
    })
}
