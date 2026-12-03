//! The words in the store-connect dialogs: Steam's key-and-ID form, the single-key form itch.io
//! and Xbox share, and the code-paste flow GOG and Epic share. Plain data; the dialogs render it.

use serde::Serialize;

use crate::api_key::{key_page, service_name};
use crate::first_run::sources::SteamPrivate;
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
    /// "Connect Steam"; "Change Steam key" once connected; "Reconnect Steam" while `why` is set.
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
    /// The steps to get a key, in order. The key page to copy sits in the first one.
    pub guide: Vec<String>,
    /// Steam's Steam Guard rule and the way round it. Empty while the profile route is off.
    pub guard_note: String,
    /// One line at the top on why Steam has to be connected again; `None` while it doesn't.
    pub why: Option<String>,
    /// The profile-name way beside the key; `None` while the profile route is off (then the key form is all there is).
    pub profile: Option<SteamProfileCopy>,
}

/// The profile-name way of the Steam dialog: no key and no sign-in, the public profile is read. With it the dialog opens
/// on a choice of two ways, this one and the key.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SteamProfileCopy {
    pub label: String,
    pub placeholder: String,
    pub find_link: String,
    pub find_url: String,
    pub submit_label: String,
    pub close_label: String,
    /// What the choice of ways is called, for a screen reader.
    pub ways_label: String,
    pub way_label: String,
    /// "Easiest", the tag beside the profile way.
    pub way_tag: String,
    pub way_sub: String,
    pub key_way_label: String,
    pub key_way_sub: String,
    /// The box in place of the profile form while Steam can't see the games; `None` while it can.
    pub private: Option<SteamPrivate>,
}

/// Where the Steam connection stands, as far as the dialog cares. Decided from the stored Steam sync error and the
/// needs-key flag, never from words on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SteamState {
    #[default]
    Fine,
    /// The public profile hides the games (`steam_public::PRIVATE_ERROR`).
    Private,
    /// Steam stopped accepting the saved connection: the row asks to Reconnect.
    KeyRefused,
    /// Linked without a key while the key is the only way (`needs_key`).
    NeedsKey,
}

pub fn steam_state(last_error: Option<&str>, needs_key: bool) -> SteamState {
    if needs_key {
        return SteamState::NeedsKey;
    }
    match last_error {
        Some(e) if e == crate::steam_public::PRIVATE_ERROR => SteamState::Private,
        Some(e) if crate::connector_state::login_expired(e) => SteamState::KeyRefused,
        _ => SteamState::Fine,
    }
}

fn steam_profile_copy(lang: Lang, state: SteamState) -> SteamProfileCopy {
    SteamProfileCopy {
        label: tr(lang, "Steam profile name or ID"),
        placeholder: tr(lang, "Your profile name, or the number in its address"),
        find_link: tr(lang, "Where do I find this?"),
        find_url: crate::steam_public::FIND_ID_URL.into(),
        submit_label: tr(lang, "Connect"),
        close_label: tr(lang, "Cancel"),
        ways_label: tr(lang, "How Moth finds your Steam games"),
        way_label: tr(lang, "Profile name"),
        way_tag: tr(lang, "Easiest"),
        way_sub: tr(lang, "No key, no sign-in. Play time shows if your profile shares it."),
        key_way_label: tr(lang, "Steam key"),
        key_way_sub: tr(lang, "Also adds achievements. Needs Steam Guard on your phone."),
        private: (state == SteamState::Private).then(|| crate::first_run::sources::steam_private(lang)),
    }
}

fn steam_why(lang: Lang, state: SteamState, profile: bool) -> Option<String> {
    let fact = match state {
        SteamState::KeyRefused => tr(lang, "Steam stopped accepting the saved key."),
        SteamState::NeedsKey => tr(lang, "Steam needs a Web API key now."),
        SteamState::Fine | SteamState::Private => return None,
    };
    let next = tr(lang, if profile { "Pick a way to connect again. Your games and play time stay." } else { "Add a key to connect again. Your games and play time stay." });
    Some(format!("{fact} {next}"))
}

/// `masked_key` is `•••• 1234`; the key itself never gets here.
pub fn steam_dialog(lang: Lang, masked_key: Option<&str>, steam_id: Option<&str>, state: SteamState) -> SteamDialogCopy {
    let connected = masked_key.is_some();
    let profile = crate::steam_openid::STEAM_PROFILE_SHIPPED;
    let saved = masked_key.map(|k| match steam_id {
        Some(id) => tr_with(lang, "Steam is connected with key {} for SteamID {}.", &[k, id]),
        None => tr_with(lang, "Steam is connected with key {}.", &[k]),
    });
    let why = steam_why(lang, state, profile);
    let title = match (why.is_some(), connected) {
        (true, _) => tr(lang, "Reconnect Steam"),
        (false, true) => tr(lang, "Change Steam key"),
        (false, false) => tr(lang, "Connect Steam"),
    };
    SteamDialogCopy {
        title,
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
            tr(lang, "Open the key page in your browser and sign in."),
            tr(lang, "Type any domain name, for example localhost."),
            tr(lang, "Agree to the terms and click Register."),
            tr(lang, "Copy the key Steam shows you and paste it here."),
        ],
        guard_note: if profile {
            tr(lang, "Steam only gives a key to accounts with Steam Guard on the phone. If it blocks you, use your profile name instead.")
        } else {
            String::new()
        },
        why,
        profile: profile.then(|| steam_profile_copy(lang, state)),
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
    fn the_steam_key_dialog_has_four_steps_and_the_steam_guard_line() {
        let d = steam_dialog(Lang::English, None, None, SteamState::Fine);
        assert_eq!(
            d.guide,
            [
                "Open the key page in your browser and sign in.",
                "Type any domain name, for example localhost.",
                "Agree to the terms and click Register.",
                "Copy the key Steam shows you and paste it here.",
            ]
        );
        assert_eq!(d.guard_note, "Steam only gives a key to accounts with Steam Guard on the phone. If it blocks you, use your profile name instead.");
        assert_eq!(d.key_page, STEAM_KEY_PAGE);
    }

    #[test]
    fn the_steam_dialog_offers_two_ways_with_the_profile_name_as_the_easiest() {
        let p = steam_dialog(Lang::English, None, None, SteamState::Fine).profile.unwrap();
        assert_eq!((p.way_label.as_str(), p.way_tag.as_str()), ("Profile name", "Easiest"));
        assert_eq!(p.way_sub, "No key, no sign-in. Play time shows if your profile shares it.");
        assert_eq!((p.key_way_label.as_str(), p.key_way_sub.as_str()), ("Steam key", "Also adds achievements. Needs Steam Guard on your phone."));
        assert_eq!((p.label.as_str(), p.submit_label.as_str()), ("Steam profile name or ID", "Connect"));
        assert_eq!((p.find_link.as_str(), p.find_url.as_str()), ("Where do I find this?", crate::steam_public::FIND_ID_URL));
        assert!(p.private.is_none());
    }

    #[test]
    fn the_steam_dialog_changes_wording_once_connected_and_shows_only_the_mask() {
        let idle = steam_dialog(Lang::English, None, None, SteamState::Fine);
        assert_eq!((idle.title.as_str(), idle.submit_label.as_str(), idle.close_label.as_str()), ("Connect Steam", "Connect Steam", "Cancel"));
        assert!(idle.saved.is_none() && idle.why.is_none());
        let on = steam_dialog(Lang::English, Some("•••• CD12"), Some("76561198000000000"), SteamState::Fine);
        assert_eq!((on.title.as_str(), on.submit_label.as_str()), ("Change Steam key", "Replace key"));
        assert_eq!(on.saved.as_deref(), Some("Steam is connected with key •••• CD12 for SteamID 76561198000000000."));
    }

    #[test]
    fn the_state_comes_from_the_stored_sync_error_and_the_needs_key_flag() {
        assert_eq!(steam_state(None, false), SteamState::Fine);
        assert_eq!(steam_state(Some(crate::steam_public::PRIVATE_ERROR), false), SteamState::Private);
        assert_eq!(steam_state(Some("couldn't refresh the sign-in (it may have expired)"), false), SteamState::KeyRefused);
        assert_eq!(steam_state(Some("HTTP 500"), false), SteamState::Fine);
        assert_eq!(steam_state(Some(crate::steam_public::PRIVATE_ERROR), true), SteamState::NeedsKey);
    }

    #[test]
    fn a_private_profile_swaps_the_form_for_the_first_run_box() {
        let d = steam_dialog(Lang::English, None, None, SteamState::Private);
        assert!(d.why.is_none() && d.title == "Connect Steam");
        let private = d.profile.unwrap().private.unwrap();
        assert_eq!(private, crate::first_run::sources::steam_private(Lang::English));
        assert_eq!((private.heading.as_str(), private.open_settings.as_str(), private.try_again.as_str()), ("Steam can't see your games yet", "Open Steam privacy settings", "Try again"));
    }

    #[test]
    fn a_refused_key_opens_the_dialog_as_reconnect_with_one_line_on_why() {
        let d = steam_dialog(Lang::English, Some("•••• CD12"), Some("76561198000000000"), SteamState::KeyRefused);
        assert_eq!(d.title, "Reconnect Steam");
        assert_eq!(d.why.as_deref(), Some("Steam stopped accepting the saved key. Pick a way to connect again. Your games and play time stay."));
        assert!(d.profile.unwrap().private.is_none());
        let needs = steam_dialog(Lang::English, None, Some("76561198000000000"), SteamState::NeedsKey);
        assert_eq!(needs.why.as_deref(), Some("Steam needs a Web API key now. Pick a way to connect again. Your games and play time stay."));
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
