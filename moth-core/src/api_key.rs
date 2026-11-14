//! Checks and words for the two stores that connect with a pasted API key (itch.io, Xbox through
//! OpenXBL): what a key may look like, and what each failed test call means. The key is never
//! part of any sentence here.

use crate::i18n::{tr_with, Lang};
use crate::stores::Store;

/// Longest key either service issues, with room to spare.
const MAX_LEN: usize = 128;
const MIN_LEN: usize = 16;

/// The store behind a Settings row id, when that store connects with a pasted key.
pub fn key_store(id: &str) -> Option<Store> {
    match id {
        "itch" => Some(Store::Itch),
        "xbox" => Some(Store::Xbox),
        _ => None,
    }
}

/// The `store_account` a key-connected account's games and snapshots are kept under (`itch:4242`),
/// told apart from a SteamID and from each other.
pub fn bucket(store: Store, user_id: &str) -> String {
    format!("{}:{user_id}", store.id())
}

/// What the service is called in a sentence ("itch.io", "OpenXBL").
pub fn service_name(store: Store) -> &'static str {
    if store == Store::Xbox { "OpenXBL" } else { store.name() }
}

/// Where the key is made. Shown as text to copy; Moth never opens it.
pub fn key_page(store: Store) -> &'static str {
    if store == Store::Xbox { "https://xbl.io" } else { "https://itch.io/user/settings/api-keys" }
}

/// Trimmed key, or why it can't be one. Only letters, digits, `-`, `_` and `.` pass: that is every
/// key either service issues, and it keeps control characters out of the header the key goes in.
pub fn check_key(lang: Lang, store: Store, key: &str) -> Result<String, String> {
    let k = key.trim();
    let shape = (MIN_LEN..=MAX_LEN).contains(&k.len()) && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if shape {
        Ok(k.to_string())
    } else {
        Err(tr_with(lang, "That does not look like a {} key. Copy it whole from {}.", &[service_name(store), key_page(store)]))
    }
}

/// What a test or sync call's HTTP status means. Fixed sentences: nothing from the request.
pub fn explain_status(lang: Lang, store: Store, status: u16) -> String {
    let service = service_name(store);
    match status {
        401 | 403 => tr_with(lang, "{} rejected this key. Check it was copied whole.", &[service]),
        429 => tr_with(lang, "{} says too many requests. Try again in a while.", &[service]),
        500..=599 => tr_with(lang, "{} is having trouble right now. Try again later.", &[service]),
        other => tr_with(lang, "{} answered with an unexpected status ({}).", &[service, &other.to_string()]),
    }
}

pub fn unreachable_text(lang: Lang, store: Store) -> String {
    tr_with(lang, "Could not reach {}. Check your internet connection and try again.", &[service_name(store)])
}

pub fn unreadable_text(lang: Lang, store: Store) -> String {
    tr_with(lang, "{} sent an answer Moth could not read.", &[service_name(store)])
}

pub fn unknown_account_text(lang: Lang, store: Store) -> String {
    tr_with(lang, "{} accepted the key but did not say whose it is.", &[service_name(store)])
}

/// The line under the row while the connector reports no play time (Xbox only).
pub const GAMES_ONLY: &str = "Games and achievements only";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_shape_checked_and_trimmed() {
        assert_eq!(check_key(Lang::English, Store::Itch, "  abcdEFGH12345678abcdEFGH12345678abcd\n").unwrap(), "abcdEFGH12345678abcdEFGH12345678abcd");
        assert!(check_key(Lang::English, Store::Xbox, "3f2b1c9e-1111-4222-8333-444455556666").is_ok());
        for bad in ["", "short", "has space in the middle 123456", "line\nbreak1234567890123", "ünicode-key-1234567890123", &"a".repeat(129)] {
            assert!(check_key(Lang::English, Store::Itch, bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn failure_sentences_name_the_service_and_never_a_key() {
        assert!(check_key(Lang::English, Store::Itch, "x").unwrap_err().contains("itch.io/user/settings/api-keys"));
        assert!(check_key(Lang::English, Store::Xbox, "x").unwrap_err().contains("OpenXBL"));
        assert_eq!(explain_status(Lang::English, Store::Itch, 401), "itch.io rejected this key. Check it was copied whole.");
        assert!(explain_status(Lang::English, Store::Xbox, 429).starts_with("OpenXBL says too many"));
        assert!(explain_status(Lang::English, Store::Xbox, 502).contains("trouble"));
        assert!(explain_status(Lang::English, Store::Itch, 418).contains("418"));
    }

    #[test]
    fn buckets_are_namespaced_by_store() {
        assert_eq!((bucket(Store::Itch, "42"), bucket(Store::Xbox, "42")), ("itch:42".to_string(), "xbox:42".to_string()));
    }

    #[test]
    fn only_itch_and_xbox_connect_with_a_key() {
        assert_eq!((key_store("itch"), key_store("xbox"), key_store("steam"), key_store("gog")), (Some(Store::Itch), Some(Store::Xbox), None, None));
    }
}
