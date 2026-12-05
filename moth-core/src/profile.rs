//! The local profile: the display name and handle checks and the words around them. No
//! server exists and nothing here signs anyone in; the profile is a name and a handle kept
//! on this device.

use serde::Serialize;

pub const NAME_MAX: usize = 40;
pub const HANDLE_MIN: usize = 3;
pub const HANDLE_MAX: usize = 30;

/// One problem under one field (`name` or `handle`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

fn problem(field: &str, message: &str) -> FieldError {
    FieldError { field: field.to_string(), message: message.to_string() }
}

pub fn check_name(lang: crate::i18n::Lang, name: &str) -> Result<String, FieldError> {
    let name = name.trim();
    let len = name.chars().count();
    if len == 0 || len > NAME_MAX || name.chars().any(char::is_control) {
        return Err(problem("name", &crate::i18n::tr_with(lang, "Use 1 to {} characters for your display name.", &[&NAME_MAX.to_string()])));
    }
    Ok(name.to_string())
}

pub fn check_handle(handle: &str) -> Result<String, FieldError> {
    check_handle_in(crate::i18n::Lang::English, handle)
}

/// `check_handle` with the refusal worded in `lang`.
pub fn check_handle_in(lang: crate::i18n::Lang, handle: &str) -> Result<String, FieldError> {
    let handle = handle.trim().trim_start_matches('@').to_lowercase();
    let len = handle.chars().count();
    let charset = handle.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_'));
    let edge = handle.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) && handle.chars().last().is_some_and(|c| c.is_ascii_alphanumeric());
    if !(HANDLE_MIN..=HANDLE_MAX).contains(&len) || !charset || !edge {
        return Err(problem("handle", &crate::i18n::tr_with(lang, "Handles use {} to {} letters, numbers, dots and underscores. No spaces.", &[&HANDLE_MIN.to_string(), &HANDLE_MAX.to_string()])));
    }
    Ok(handle)
}

/// Latin letters with marks as the plain letter ("José" is "jose"); anything else non-ASCII drops out.
fn ascii_letter(c: char) -> Option<char> {
    let plain = match c {
        'à'..='å' | 'À'..='Å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'Ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'È'..='Ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'Ì'..='Ï' | 'ī' | 'ı' => 'i',
        'ñ' | 'Ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'Ò'..='Ö' | 'ø' | 'Ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'Ù'..='Ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' | 'Ý' => 'y',
        'ś' | 'š' | 'ş' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'ł' | 'Ł' => 'l',
        'ď' | 'đ' => 'd',
        'ř' => 'r',
        'ť' => 't',
        'ß' => 's',
        c if c.is_ascii_alphanumeric() => c,
        _ => return None,
    };
    Some(plain.to_ascii_lowercase())
}

/// Three stable digits from the name, so the same name always suggests the same handle.
fn name_digits(name: &str) -> String {
    let hash = name.trim().bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{:03}", hash % 1000)
}

/// A handle derived from a name, for the form to prefill: "Mira Plays" is "mira.plays". Always a
/// handle `check_handle` accepts: cut at the limit without ending on a separator, padded with
/// digits when short, and "player" plus digits when the name has no Latin letters at all.
pub fn suggest_handle(name: &str) -> String {
    let words: Vec<String> = name.split_whitespace().map(|w| w.chars().filter_map(ascii_letter).collect::<String>()).filter(|w| !w.is_empty()).collect();
    let cut: String = words.join(".").chars().take(HANDLE_MAX).collect();
    let cut = cut.trim_matches(['.', '-', '_']);
    match cut.chars().count() {
        0 => format!("player{}", name_digits(name)),
        n if n < HANDLE_MIN => format!("{cut}{}", name_digits(name)),
        _ => cut.to_string(),
    }
}

/// The hint under the handle field in Settings.
pub fn handle_hint(lang: crate::i18n::Lang) -> String {
    crate::i18n::tr_with(lang, "{} to {} letters, numbers, dots or underscores.", &[&HANDLE_MIN.to_string(), &HANDLE_MAX.to_string()])
}

pub fn handle_saved_toast(lang: crate::i18n::Lang, handle: &str) -> String {
    crate::i18n::tr_with(lang, "Your handle is now @{}.", &[handle])
}

pub fn name_saved_toast(lang: crate::i18n::Lang, name: &str) -> String {
    crate::i18n::tr_with(lang, "Your Monthly recap card now says {}.", &[name])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_take_one_to_forty_printable_characters() {
        let en = crate::i18n::Lang::default();
        assert_eq!(check_name(en, "  Mira  ").unwrap(), "Mira");
        for bad in ["", "   ", "a\nb", &"x".repeat(41)] {
            assert_eq!(check_name(en, bad).unwrap_err().field, "name", "{bad:?}");
        }
        assert_eq!(check_name(en, "").unwrap_err().message, "Use 1 to 40 characters for your display name.");
        assert_eq!(check_name(crate::i18n::Lang::from_code("de").unwrap(), "").unwrap_err().message, "Verwende 1 bis 40 Zeichen für deinen Anzeigenamen.");
    }

    #[test]
    fn handles_have_a_charset_a_length_and_alphanumeric_ends() {
        for bad in ["ab", "has space", ".lead", "trail_.", "dash-ed", "UPPER!", &"x".repeat(31)] {
            assert!(check_handle(bad).is_err(), "{bad}");
        }
        assert_eq!(check_handle("Mira_99").unwrap(), "mira_99");
        assert_eq!(check_handle(" @Mira.Plays ").unwrap(), "mira.plays");
        assert!(check_handle(&"x".repeat(30)).is_ok() && check_handle(&"x".repeat(31)).is_err());
        assert!(handle_hint(crate::i18n::Lang::English).starts_with("3 to 30 letters"));
    }

    #[test]
    fn a_suggested_handle_is_always_one_the_checks_accept() {
        assert_eq!(suggest_handle("Mira Plays!"), "mira.plays");
        assert_eq!(suggest_handle("Christopher Abercrombie Lee"), "christopher.abercrombie.lee");
        assert_eq!(suggest_handle("A very long-winded- name -indeed-goes-on-and-on"), "a.very.longwinded.name.indeedg");
        for name in ["Al", "A", "李小龍", "!!!", "José Núñez", "Zoë", "x-", "-_-", "....", "Mira  Plays ", "Ωmega", "名前 Mira"] {
            let h = suggest_handle(name);
            assert!(check_handle(&h).is_ok(), "{name:?} gave {h:?}");
            assert_eq!(h, suggest_handle(name), "stable");
        }
        assert_eq!(suggest_handle("José Núñez"), "jose.nunez");
        assert!(suggest_handle("Al").starts_with("al") && suggest_handle("Al").len() == 5);
        assert!(suggest_handle("李小龍").starts_with("player") && suggest_handle("李小龍") != suggest_handle("王大明"));
    }
}
