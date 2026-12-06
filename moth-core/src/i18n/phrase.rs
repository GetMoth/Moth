use chrono::{Datelike, NaiveDate};

use super::{day_label, month_short, Lang};

/// The role a date plays in a sentence. `From` and `To` are the two ends of a move ("moved from 3 Mar to 10 Apr"),
/// `Until` the end of a span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatePrep {
    On,
    By,
    Around,
    After,
    From,
    To,
    Until,
}

/// A date ready to drop into a sentence for its role (see app/src/i18n/README.md for which languages carry the preposition).
pub fn day_phrase(lang: Lang, date: NaiveDate, this_year: i32, prep: DatePrep) -> String {
    match lang {
        Lang::Italian => italian(lang, date, this_year, prep),
        Lang::French => french(lang, date, this_year, prep),
        Lang::Estonian => estonian(date, this_year, prep),
        Lang::Latvian => latvian(date, this_year, prep),
        _ => match lead(lang, prep) {
            Some(lead) => format!("{lead}{}", day_label(lang, date, this_year)),
            None => day_label(lang, date, this_year),
        },
    }
}

fn lead(lang: Lang, prep: DatePrep) -> Option<&'static str> {
    use DatePrep::*;
    let table: [&str; 7] = match lang {
        Lang::Spanish => ["el ", "para el ", "hacia el ", "después del ", "del ", "al ", "hasta el "],
        Lang::German => ["am ", "bis zum ", "etwa am ", "nach dem ", "vom ", "auf den ", "bis zum "],
        Lang::Dutch => ["op ", "tegen ", "rond ", "na ", "van ", "naar ", "tot "],
        Lang::Russian => ["", "к ", "около ", "после ", "с ", "на ", "до "],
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
        From => ("dal ", "dall'"),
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
        From => format!("no {day}{genitive}"),
        To => format!("uz {day}{accusative}"),
    }
}
