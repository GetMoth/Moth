//! Checks on a Steam Web API key and SteamID before anything is sent to Steam or saved.

/// A Web API key is 32 hex characters. Returned trimmed and upper-cased as Steam shows it.
pub fn check_key(key: &str) -> Result<String, String> {
    let k = key.trim();
    if k.len() == 32 && k.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(k.to_ascii_uppercase())
    } else {
        Err(crate::i18n::i18n_key("A Steam Web API key is 32 letters and digits (0-9, A-F). Copy it from steamcommunity.com/dev/apikey.").to_string())
    }
}

/// A SteamID64 is 17 digits starting 7656119.
pub fn check_steam_id(id: &str) -> Result<String, String> {
    let i = id.trim();
    if i.len() == 17 && i.starts_with("7656119") && i.chars().all(|c| c.is_ascii_digit()) {
        Ok(i.to_string())
    } else {
        Err(crate::i18n::i18n_key("A SteamID is 17 digits starting 7656119. Find it on your Steam profile page or at steamid.io.").to_string())
    }
}

/// `•••• 1234`: only the last four characters survive.
pub fn mask_key(key: &str) -> String {
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("•••• {tail}")
}

/// What Steam's answer to one test call means, in the same words as the other keyed stores (`api_key::explain_status`).
pub fn explain_status(lang: crate::i18n::Lang, status: u16) -> String {
    use crate::i18n::tr_with;
    match status {
        401 | 403 => tr_with(lang, crate::ipc_error::KEY_REFUSED, &["Steam"]),
        429 => tr_with(lang, "{} got too many requests. Try again later.", &["Steam"]),
        500..=599 => tr_with(lang, "{} is having trouble right now. Try again later.", &["Steam"]),
        other => tr_with(lang, "{} answered with an unexpected status ({}).", &["Steam", &other.to_string()]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_ids_are_format_checked() {
        assert_eq!(check_key(" 0123456789abcdef0123456789ABCDEF ").unwrap(), "0123456789ABCDEF0123456789ABCDEF");
        for bad in ["", "short", "0123456789abcdef0123456789ABCDEG", "0123456789abcdef0123456789ABCDEF0"] {
            assert!(check_key(bad).is_err(), "{bad}");
        }
        assert_eq!(check_steam_id("76561198000000000").unwrap(), "76561198000000000");
        for bad in ["", "1234", "76561198 00000000", "86561198000000000", "7656119800000000x"] {
            assert!(check_steam_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn masking_keeps_four_characters() {
        assert_eq!(mask_key("0123456789ABCDEF0123456789ABCD12"), "•••• CD12");
        assert_eq!(mask_key("ab"), "•••• ab");
    }

    #[test]
    fn steam_failures_read_plainly() {
        assert_eq!(explain_status(crate::i18n::Lang::English, 403), "Steam didn't accept this key. Copy the whole key and paste it again.");
        assert!(explain_status(crate::i18n::Lang::English, 503).contains("trouble"));
        let de = explain_status(crate::i18n::Lang::German, 403);
        assert!(de.starts_with("Steam") && !de.contains("didn't"), "{de}");
    }
}
