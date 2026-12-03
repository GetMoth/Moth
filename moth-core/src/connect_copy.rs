//! The words in the store-connect dialogs: Steam's key-and-ID form, the single-key form itch.io
//! and Xbox share, and the code-paste flow GOG and Epic share. Plain data; the dialogs render it.

use serde::Serialize;

use crate::api_key::{key_page, service_name};
use crate::i18n::{tr, tr_with, Lang};
use crate::stores::Store;

pub const STEAM_KEY_PAGE: &str = "https://steamcommunity.com/dev/apikey";

/// What the Steam key dialog says first, and what a keyless connect answers while the key is the only way.
pub const STEAM_KEY_INTRO: &str = "Moth reads your library with a Steam Web API key and your SteamID. The key stays on this device.";

pub fn steam_key_intro(lang: Lang) -> String {
    tr(lang, STEAM_KEY_INTRO)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SteamDialogCopy {
    pub title: String,
    pub intro: String,
    pub key_page_label: String,
    /// Shown as text to copy; Moth never opens it for the person.
    pub key_page: String,
    pub key_page_aria: String,
    pub key_label: String,
    pub id_label: String,
    /// "Saved" confirmation with the masked key; only while Steam is connected.
    pub saved: Option<String>,
    /// "Cancel", or "Done" once connected.
    pub close_label: String,
    /// "Connect Steam", or "Replace key" once connected.
    pub submit_label: String,
    /// The steps to get a key, in order.
    pub guide: Vec<String>,
    /// Steam's Steam Guard rule and the way round it. Empty while the profile route is off.
    pub guard_note: String,
    /// The profile-name form beside the key form; `None` while the profile route is off.
    pub profile: Option<SteamProfileCopy>,
}

/// The profile-name form of the Steam dialog: no key and no sign-in, the public profile is read.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SteamProfileCopy {
    pub title: String,
    pub intro: String,
    pub label: String,
    pub placeholder: String,
    pub find_link: String,
    pub find_url: String,
    pub submit_label: String,
    pub close_label: String,
    /// "Use a key instead", on the profile form.
    pub use_key: String,
    /// "Use a profile name instead", on the key form.
    pub use_profile: String,
}

fn steam_profile_copy(lang: Lang) -> SteamProfileCopy {
    SteamProfileCopy {
        title: tr(lang, "Connect Steam"),
        intro: tr(lang, "Moth reads your public Steam profile, with no sign-in and no key. Play time shows where your profile shares it."),
        label: tr(lang, "Steam profile name or ID"),
        placeholder: tr(lang, "Your profile name, or the number in its address"),
        find_link: tr(lang, "Where do I find this?"),
        find_url: crate::steam_public::FIND_ID_URL.into(),
        submit_label: tr(lang, "Connect"),
        close_label: tr(lang, "Cancel"),
        use_key: tr(lang, "Use a key instead"),
        use_profile: tr(lang, "Use a profile name instead"),
    }
}

/// `masked_key` is `•••• 1234`; the key itself never gets here.
pub fn steam_dialog(lang: Lang, masked_key: Option<&str>, steam_id: Option<&str>) -> SteamDialogCopy {
    let connected = masked_key.is_some();
    let saved = masked_key.map(|k| match steam_id {
        Some(id) => tr_with(lang, "Steam is connected with key {} for SteamID {}.", &[k, id]),
        None => tr_with(lang, "Steam is connected with key {}.", &[k]),
    });
    SteamDialogCopy {
        title: tr(lang, if connected { "Change Steam key" } else { "Connect Steam" }),
        intro: steam_key_intro(lang),
        key_page_label: tr(lang, "Get a key at"),
        key_page: STEAM_KEY_PAGE.into(),
        key_page_aria: tr(lang, "Steam Web API key page"),
        key_label: tr(lang, "Web API key"),
        id_label: tr(lang, "SteamID (the 17-digit number)"),
        saved,
        close_label: tr(lang, if connected { "Done" } else { "Cancel" }),
        submit_label: tr(lang, if connected { "Replace key" } else { "Connect Steam" }),
        guide: vec![
            tr(lang, "Open the key page above in your browser and sign in."),
            tr(lang, "Type any domain name, for example localhost."),
            tr(lang, "Agree to the terms and click Register."),
            tr(lang, "Copy the key Steam shows you."),
            tr(lang, "Paste it here."),
        ],
        guard_note: if crate::steam_openid::STEAM_PROFILE_SHIPPED {
            tr(lang, "Steam only gives a key to accounts with Steam Guard on the phone. If it blocks you, use your profile name instead.")
        } else {
            String::new()
        },
        profile: crate::steam_openid::STEAM_PROFILE_SHIPPED.then(|| steam_profile_copy(lang)),
    }
}

/// The one-key form of itch.io and Xbox (OpenXBL). Same shape as Steam's, without the ID field.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ApiKeyDialogCopy {
    pub title: String,
    pub intro: String,
    pub key_page_label: String,
    /// Shown as text to copy; Moth never opens it for the person.
    pub key_page: String,
    pub key_page_aria: String,
    pub key_label: String,
    /// "Saved" confirmation with the masked key; only while the store is connected.
    pub saved: Option<String>,
    /// "Cancel", or "Done" once connected.
    pub close_label: String,
    /// "Connect itch.io", or "Replace key" once connected.
    pub submit_label: String,
}

fn api_key_intro(lang: Lang, store: Store) -> String {
    tr(lang, if store == Store::Xbox {
        "Moth gets your Xbox games and achievements from OpenXBL (xbl.io), a third-party service with its own terms. It receives your key and nothing else. The key stays on this device."
    } else {
        "Moth reads your itch.io games with an API key. The key stays on this device. itch.io shares no play time, so games start at zero hours."
    })
}

/// `masked_key` is `•••• 1234` and `account` the name the service gave; the key itself never gets here.
pub fn api_key_dialog(lang: Lang, store: Store, masked_key: Option<&str>, account: Option<&str>) -> ApiKeyDialogCopy {
    let (name, service) = (store.name(), service_name(store));
    let connected = masked_key.is_some();
    let saved = masked_key.map(|k| match account {
        Some(who) => tr_with(lang, "{} is connected with key {} for {}.", &[name, k, who]),
        None => tr_with(lang, "{} is connected with key {}.", &[name, k]),
    });
    ApiKeyDialogCopy {
        title: if connected { tr_with(lang, "Change {} key", &[name]) } else { tr_with(lang, "Connect {}", &[name]) },
        intro: api_key_intro(lang, store),
        key_page_label: tr(lang, "Get a key at"),
        key_page: key_page(store).into(),
        key_page_aria: tr_with(lang, "{} key page", &[service]),
        key_label: tr_with(lang, "{} API key", &[service]),
        saved,
        close_label: tr(lang, if connected { "Done" } else { "Cancel" }),
        submit_label: if connected { tr(lang, "Replace key") } else { tr_with(lang, "Connect {}", &[name]) },
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CodeDialogCopy {
    pub title: String,
    pub step_open: String,
    pub address_aria: String,
    pub open_label: String,
    pub step_paste: String,
    pub code_label: String,
    pub cancel: String,
    pub connect: String,
}

pub fn code_dialog(lang: Lang, store: &str) -> CodeDialogCopy {
    CodeDialogCopy {
        title: tr_with(lang, "Connect {}", &[store]),
        step_open: tr_with(lang, "1. Open this address in a browser and sign in to {}.", &[store]),
        address_aria: tr_with(lang, "{} sign-in address", &[store]),
        open_label: tr(lang, "Open the sign-in page"),
        step_paste: tr(lang, if store == "Epic" { "2. Copy the code or the page text and paste it here." } else { "2. Paste the code or the address here." }),
        code_label: tr(lang, "Code"),
        cancel: tr(lang, "Cancel"),
        connect: tr(lang, "Connect"),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LoginWindowCopy {
    /// The window's title.
    pub title: String,
    /// Shown while the login window is open.
    pub waiting: String,
    pub hint: String,
    pub cancel: String,
    /// Opens the code-paste dialog instead.
    pub fallback: String,
}

pub fn login_window_copy(lang: Lang, store: &str) -> LoginWindowCopy {
    LoginWindowCopy {
        title: tr_with(lang, "Connect {}", &[store]),
        waiting: tr_with(lang, "Waiting for {} sign-in…", &[store]),
        hint: tr(lang, "Sign in in the window that opened."),
        cancel: tr(lang, "Cancel"),
        fallback: tr(lang, "Trouble signing in? Paste a code instead"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steam_key_dialog_has_a_numbered_guide_and_the_steam_guard_line() {
        let d = steam_dialog(Lang::English, None, None);
        assert_eq!(
            d.guide,
            [
                "Open the key page above in your browser and sign in.",
                "Type any domain name, for example localhost.",
                "Agree to the terms and click Register.",
                "Copy the key Steam shows you.",
                "Paste it here.",
            ]
        );
        assert_eq!(d.guard_note, "Steam only gives a key to accounts with Steam Guard on the phone. If it blocks you, use your profile name instead.");
    }

    #[test]
    fn the_steam_dialog_offers_the_profile_name_without_a_key_or_a_sign_in() {
        let p = steam_dialog(Lang::English, None, None).profile.unwrap();
        assert_eq!((p.label.as_str(), p.use_key.as_str(), p.use_profile.as_str()), ("Steam profile name or ID", "Use a key instead", "Use a profile name instead"));
        assert_eq!((p.find_link.as_str(), p.find_url.as_str()), ("Where do I find this?", crate::steam_public::FIND_ID_URL));
        assert!(p.intro.contains("no sign-in and no key") && !p.intro.to_lowercase().contains("all your"), "no claim that the hours are complete: {}", p.intro);
    }

    #[test]
    fn the_steam_dialog_changes_wording_once_connected_and_shows_only_the_mask() {
        let idle = steam_dialog(Lang::English, None, None);
        assert_eq!((idle.title.as_str(), idle.submit_label.as_str(), idle.close_label.as_str()), ("Connect Steam", "Connect Steam", "Cancel"));
        assert!(idle.saved.is_none());
        let on = steam_dialog(Lang::English, Some("•••• CD12"), Some("76561198000000000"));
        assert_eq!((on.title.as_str(), on.submit_label.as_str()), ("Change Steam key", "Replace key"));
        assert_eq!(on.saved.as_deref(), Some("Steam is connected with key •••• CD12 for SteamID 76561198000000000."));
    }

    #[test]
    fn the_key_dialog_names_the_service_and_shows_only_the_mask() {
        let idle = api_key_dialog(Lang::English, Store::Itch, None, None);
        assert_eq!((idle.title.as_str(), idle.submit_label.as_str(), idle.key_page.as_str()), ("Connect itch.io", "Connect itch.io", "https://itch.io/user/settings/api-keys"));
        assert!(idle.saved.is_none());
        let on = api_key_dialog(Lang::English, Store::Xbox, Some("\u{2022}\u{2022}\u{2022}\u{2022} 6666"), Some("MothTag"));
        assert_eq!((on.title.as_str(), on.close_label.as_str(), on.key_label.as_str()), ("Change Xbox key", "Done", "OpenXBL API key"));
        assert_eq!(on.saved.as_deref(), Some("Xbox is connected with key \u{2022}\u{2022}\u{2022}\u{2022} 6666 for MothTag."));
        assert!(on.intro.contains("third-party"));
    }

    #[test]
    fn the_code_dialog_names_the_store() {
        assert_eq!(code_dialog(Lang::English, "GOG").step_open, "1. Open this address in a browser and sign in to GOG.");
    }

    #[test]
    fn epic_asks_for_the_page_text_and_gog_for_the_address() {
        assert_eq!(code_dialog(Lang::English, "Epic").step_paste, "2. Copy the code or the page text and paste it here.");
        assert_eq!(code_dialog(Lang::English, "GOG").step_paste, "2. Paste the code or the address here.");
    }

    #[test]
    fn the_login_window_copy_names_the_store_and_offers_the_paste_fallback() {
        let c = login_window_copy(Lang::English, "GOG");
        assert_eq!((c.title.as_str(), c.waiting.as_str(), c.cancel.as_str()), ("Connect GOG", "Waiting for GOG sign-in…", "Cancel"));
        assert_eq!(c.fallback, "Trouble signing in? Paste a code instead");
    }
}
