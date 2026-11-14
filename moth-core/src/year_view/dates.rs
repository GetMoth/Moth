use chrono::NaiveDate;

use crate::i18n::{tr, Lang};

pub(crate) fn month_short_n(lang: Lang, month: u32) -> String {
    tr(
        lang,
        match month {
            1 => "Jan",
            2 => "Feb",
            3 => "Mar",
            4 => "Apr",
            5 => "May",
            6 => "Jun",
            7 => "Jul",
            8 => "Aug",
            9 => "Sep",
            10 => "Oct",
            11 => "Nov",
            _ => "Dec",
        },
    )
}

pub(crate) fn month_full_n(lang: Lang, month: u32) -> String {
    tr(
        lang,
        match month {
            1 => "January",
            2 => "February",
            3 => "March",
            4 => "April",
            5 => "May",
            6 => "June",
            7 => "July",
            8 => "August",
            9 => "September",
            10 => "October",
            11 => "November",
            _ => "December",
        },
    )
}

pub(crate) fn month_short(lang: Lang, d: NaiveDate) -> String {
    crate::i18n::month_short(lang, d)
}

/// `i` counts from Monday = 0.
pub(crate) fn weekday_short_n(lang: Lang, i: usize) -> String {
    tr(
        lang,
        match i {
            0 => "Mon",
            1 => "Tue",
            2 => "Wed",
            3 => "Thu",
            4 => "Fri",
            5 => "Sat",
            _ => "Sun",
        },
    )
}

pub(crate) fn weekday_full_n(lang: Lang, i: usize) -> String {
    tr(
        lang,
        match i {
            0 => "Monday",
            1 => "Tuesday",
            2 => "Wednesday",
            3 => "Thursday",
            4 => "Friday",
            5 => "Saturday",
            _ => "Sunday",
        },
    )
}

pub(crate) fn weekday_short(lang: Lang, d: NaiveDate) -> String {
    crate::i18n::weekday_short(lang, d)
}

/// `5 Oct`, or `12 Mar 2027` when the year isn't `this_year`.
pub(crate) fn day_label(lang: Lang, date: NaiveDate, this_year: i32) -> String {
    crate::i18n::day_label(lang, date, this_year)
}

/// `Sat 20 Sep`, with the year when it isn't `this_year`.
pub(crate) fn day_label_dow(lang: Lang, date: NaiveDate, this_year: i32) -> String {
    crate::i18n::day_label_dow(lang, date, this_year)
}
