use crate::i18n::{tr_with, Lang};
use chrono::{Datelike, NaiveDate};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Hours as v20 shows them: `27.3h`, `14h` (no trailing `.0`), and minutes
/// under an hour (`45m`).
pub fn fh(hours: f64) -> String {
    if hours.is_nan() {
        return "–".to_string();
    }
    if hours == 0.0 {
        return "0h".to_string();
    }
    if hours > 0.0 && hours < 1.0 {
        let minutes = ((hours * 60.0).round() as i64).max(1);
        return if minutes >= 60 { "1h".to_string() } else { format!("{minutes}m") };
    }
    let r = (hours * 10.0).round() / 10.0;
    if r.fract() == 0.0 {
        format!("{r:.0}h")
    } else {
        format!("{r:.1}h")
    }
}

/// A duration as `1h 26m`, `2h` or `45m`.
pub fn fhm(hours: f64) -> String {
    let m = (hours * 60.0).round() as i64;
    if m < 60 {
        return format!("{m}m");
    }
    if m % 60 == 0 {
        format!("{}h", m / 60)
    } else {
        format!("{}h {}m", m / 60, m % 60)
    }
}

pub fn hours_whole(lang: Lang, h: i64) -> String {
    tr_with(lang, "{}h", &[&h.to_string()])
}

/// `fh` in `lang`: `27,3 h`-style numbers and the language's hour and minute marks.
pub fn fh_l(lang: Lang, hours: f64) -> String {
    if hours.is_nan() {
        return "–".to_string();
    }
    if hours > 0.0 && hours < 1.0 {
        let minutes = ((hours * 60.0).round() as i64).max(1);
        return if minutes >= 60 { hours_whole(lang, 1) } else { tr_with(lang, "{}m", &[&minutes.to_string()]) };
    }
    let r = (hours * 10.0).round() / 10.0;
    let places = if r.fract() == 0.0 { 0 } else { 1 };
    tr_with(lang, "{}h", &[&crate::i18n::decimal(lang, r, places)])
}

pub fn fhm_l(lang: Lang, hours: f64) -> String {
    let m = (hours * 60.0).round() as i64;
    if m < 60 {
        return tr_with(lang, "{}m", &[&m.to_string()]);
    }
    if m % 60 == 0 {
        hours_whole(lang, m / 60)
    } else {
        tr_with(lang, "{}h {}m", &[&(m / 60).to_string(), &(m % 60).to_string()])
    }
}

pub fn ago_text(days: Option<i64>) -> String {
    match days {
        None => "never".to_string(),
        Some(d) if d <= 0 => "today".to_string(),
        Some(1) => "yesterday".to_string(),
        Some(d) => format!("{d} days ago"),
    }
}

/// `5 Oct`, or `12 Mar 2027` when the year isn't `this_year`.
pub fn day_label(date: NaiveDate, this_year: i32) -> String {
    let base = format!("{} {}", date.day(), month_short(date));
    if date.year() == this_year {
        base
    } else {
        format!("{base} {}", date.year())
    }
}

/// `Sat 20 Sep`, with the year when it isn't `this_year`.
pub fn day_label_dow(date: NaiveDate, this_year: i32) -> String {
    format!("{} {}", date.format("%a"), day_label(date, this_year))
}

pub fn month_short(date: NaiveDate) -> &'static str {
    MONTHS[date.month0() as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fh_matches_the_v20_number_rules() {
        assert_eq!(fh(27.34), "27.3h");
        assert_eq!(fh(14.0), "14h");
        assert_eq!(fh(0.75), "45m");
        assert_eq!(fh(0.001), "1m");
        assert_eq!(fh(0.0), "0h");
        assert_eq!(fh(-0.0), "0h", "an empty f64 sum is negative zero");
        assert_eq!((fh(0.995), fh(0.9917), fh(0.99), fh(1.04)), ("1h".to_string(), "1h".to_string(), "59m".to_string(), "1h".to_string()));
    }

    #[test]
    fn fhm_combines_hours_and_minutes() {
        assert_eq!(fhm(1.0 + 26.0 / 60.0), "1h 26m");
        assert_eq!(fhm(2.0), "2h");
        assert_eq!(fhm(0.75), "45m");
    }

    #[test]
    fn ago_text_reads_like_the_prototype() {
        assert_eq!(ago_text(None), "never");
        assert_eq!(ago_text(Some(0)), "today");
        assert_eq!(ago_text(Some(1)), "yesterday");
        assert_eq!(ago_text(Some(5)), "5 days ago");
    }

    #[test]
    fn day_label_dow_prefixes_the_weekday() {
        assert_eq!(day_label_dow(NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(), 2026), "Sun 20 Sep");
    }

    #[test]
    fn day_label_adds_the_year_only_when_it_differs() {
        let d = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
        assert_eq!(day_label(d, 2026), "5 Oct");
        assert_eq!(day_label(NaiveDate::from_ymd_opt(2027, 3, 12).unwrap(), 2026), "12 Mar 2027");
    }
}
