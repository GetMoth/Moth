//! Fixed words of the desktop "Found your Steam library" step. The counts on the screen (games, hours,
//! days since a sign-in, owned and shared games) come with the read and are worded on the page.

use serde::Serialize;

use crate::connect_copy::STEAM_KEY_PAGE;
use crate::i18n::{tr, Lang};

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunSteamLibrary"))]
pub struct SteamLibraryCopy {
    pub back: String,
    pub primary: String,
    pub skip: String,
    /// Under the account name: "Signed in to Steam on this computer".
    pub account_line: String,
    pub signed_in_today: String,
    pub found_top: String,
    pub found_lit: String,
    pub found_body: String,
    pub several_title: String,
    pub several_body: String,
    /// What the account list is called, for a screen reader.
    pub several_label: String,
    pub several_primary: String,
    pub several_none: String,
    pub no_account_title: String,
    pub no_account_body: String,
    pub open_steam: String,
    pub look_again: String,
    pub without_steam: String,
    pub nothing_title: String,
    pub nothing_body: String,
    pub choose_folder: String,
    pub folder_error: String,
    pub installed_top: String,
    pub installed_lit: String,
    pub installed_body: String,
    pub key_title: String,
    pub key_body: String,
    /// The key box on the installed-only screen, where a key brings in more.
    pub key_body_installed: String,
    pub key_none_title: String,
    pub key_none_body: String,
    pub key_add: String,
    pub key_field_title: String,
    pub key_label: String,
    pub key_refused: String,
    pub paste: String,
    pub key_page: String,
    pub key_page_url: String,
    pub not_now: String,
    pub private_title: String,
    pub private_body: String,
    pub added_title: String,
    pub change_key: String,
}

pub fn steam_library_copy(lang: Lang) -> SteamLibraryCopy {
    SteamLibraryCopy {
        back: tr(lang, "Back"),
        primary: tr(lang, "Continue"),
        skip: tr(lang, "Skip for now"),
        account_line: tr(lang, "Signed in to Steam on this computer"),
        signed_in_today: tr(lang, "Signed in today"),
        found_top: tr(lang, "Found your"),
        found_lit: tr(lang, "Steam library"),
        found_body: tr(lang, "Read from Steam on this computer. No key and no sign-in needed."),
        several_title: tr(lang, "Which Steam account is yours?"),
        several_body: tr(lang, "More than one Steam account has been used on this computer. Pick yours, most recent first."),
        several_label: tr(lang, "Steam accounts"),
        several_primary: tr(lang, "Use this account"),
        several_none: tr(lang, "None of these are mine"),
        no_account_title: tr(lang, "Steam is here, but no one is signed in"),
        no_account_body: tr(lang, "Open Steam and sign in once. Moth reads your library from it as soon as you come back to this window."),
        open_steam: tr(lang, "Open Steam"),
        look_again: tr(lang, "Look again"),
        without_steam: tr(lang, "Continue without Steam"),
        nothing_title: tr(lang, "No Steam library on this computer"),
        nothing_body: tr(lang, "Steam isn't installed here, or keeps its files in a folder Moth doesn't know. You can connect other stores next."),
        choose_folder: tr(lang, "Choose the Steam folder"),
        folder_error: tr(lang, "That folder doesn't hold a Steam library."),
        installed_top: tr(lang, "Found your installed"),
        installed_lit: tr(lang, "Steam games"),
        installed_body: tr(lang, "Steam hasn't saved your play time or the rest of your library on this computer, so only installed games came in. Hours start counting from tonight."),
        key_title: tr(lang, "Optional: add a Steam key"),
        key_body: tr(lang, "Marks the games you own and adds any that Steam hasn't saved on this computer."),
        key_body_installed: tr(lang, "Adds every game you own with its hours, and marks the ones that are yours."),
        key_none_title: tr(lang, "Have a Steam key?"),
        key_none_body: tr(lang, "A key brings in your Steam library and hours without Steam on this computer."),
        key_add: tr(lang, "Add a key"),
        key_field_title: tr(lang, "Add a Steam key"),
        key_label: tr(lang, "Steam key"),
        key_refused: tr(lang, "Steam refused this key. Copy it again from your Steam key page: it has 32 letters and numbers."),
        paste: tr(lang, "Paste"),
        key_page: tr(lang, "Open the Steam key page"),
        key_page_url: STEAM_KEY_PAGE.to_string(),
        not_now: tr(lang, "Not now"),
        private_title: tr(lang, "Key saved, but your Steam game details are private"),
        private_body: tr(lang, "Set them to Public in Steam privacy settings so the key can mark the games you own. Moth tries again when you come back. Your library above stays either way."),
        added_title: tr(lang, "Key added"),
        change_key: tr(lang, "Change key"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(c: &SteamLibraryCopy) -> Vec<String> {
        let v = serde_json::to_value(c).unwrap();
        v.as_object().unwrap().values().map(|x| x.as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn english_reads_as_designed() {
        let c = steam_library_copy(Lang::English);
        assert_eq!((c.found_top.as_str(), c.found_lit.as_str()), ("Found your", "Steam library"));
        assert_eq!(c.choose_folder, "Choose the Steam folder");
        assert_eq!(c.folder_error, "That folder doesn't hold a Steam library.");
        assert_eq!(c.key_page_url, STEAM_KEY_PAGE);
    }

    #[test]
    fn german_has_every_word_translated() {
        let en = steam_library_copy(Lang::English);
        let de = steam_library_copy(Lang::German);
        assert_eq!(de.found_lit, "Steam-Bibliothek");
        assert_eq!(de.choose_folder, "Steam-Ordner wählen");
        assert_eq!(de.folder_error, "Dieser Ordner enthält keine Steam-Bibliothek.");
        for (e, d) in all(&en).iter().zip(all(&de)) {
            if e.starts_with("https://") || e == "Steam" {
                continue;
            }
            assert_ne!(e, &d, "German keeps the English {e:?}");
        }
    }

    #[test]
    fn every_language_translates_the_step_and_says_no_check() {
        let en = all(&steam_library_copy(Lang::English));
        for lang in Lang::ALL.iter().copied().filter(|l| *l != Lang::English) {
            let words = all(&steam_library_copy(lang));
            let same: Vec<&String> = en.iter().zip(&words).filter(|(e, w)| e == w && !e.starts_with("https://")).map(|(e, _)| e).collect();
            assert!(same.is_empty(), "{lang:?} keeps English: {same:?}");
        }
        assert!(en.iter().all(|w| !w.to_lowercase().contains("check")));
    }
}
