//! The words and shapes of the cover controls: the Cover block on the game card's Details tab,
//! the "Choose from search" dialog (lutris.net, and with a saved key a SteamGridDB tab), the toasts, the "Art: N of M" line and the Settings switch's
//! copy. Every platform shows these as they are.

use serde::Serialize;

use crate::covers::ArtKind;
use crate::i18n::{tr, tr_plural, tr_plural_with, tr_with, Lang};

/// The Settings switch that lets Moth ask lutris.net and SteamGridDB for covers by game name.
pub const LOOKUP_KEY: &str = "art_lookup";
pub const LOOKUP_TITLE: &str = "Look up missing cover art online";
pub const LOOKUP_DESCRIPTION: &str =
    "For games with no store cover, Moth sends only the game's name to lutris.net. With a SteamGridDB key, it sends the name and your key to steamgriddb.com first.";

/// The Cover block on the card: where the art comes from now, and the three things to do about it.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CoverControls {
    pub title: String,
    /// "From Steam." and friends: honest about where the picture came from.
    pub source_line: String,
    pub change_label: String,
    /// Only when a custom cover exists.
    pub remove_label: Option<String>,
    pub search_label: String,
}

fn source_line(lang: Lang, current: Option<ArtKind>, store: &str) -> String {
    match current {
        Some(ArtKind::Custom) => tr(lang, "Your own picture."),
        Some(ArtKind::Portrait | ArtKind::Cover | ArtKind::Connector) => tr_with(lang, "From {}.", &[store]),
        Some(ArtKind::SteamGridDb) => tr(lang, "From SteamGridDB."),
        Some(ArtKind::Lutris) => tr(lang, "From lutris.net."),
        Some(ArtKind::Wide) => tr(lang, "A wide banner, cropped to fit."),
        Some(ArtKind::Icon) => tr(lang, "The app's own icon from this phone."),
        None => tr(lang, "No cover found. Moth draws one."),
    }
}

pub fn controls(lang: Lang, current: Option<ArtKind>, store: &str) -> CoverControls {
    CoverControls {
        title: tr(lang, "Cover"),
        source_line: source_line(lang, current, store),
        change_label: tr(lang, "Change cover"),
        remove_label: (current == Some(ArtKind::Custom)).then(|| tr(lang, "Remove custom cover")),
        search_label: tr(lang, "Choose from search"),
    }
}

/// One picture the search found.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CoverOption {
    /// Which result this is (0 to 5); the choice sends only this number back.
    pub index: u32,
    pub title: String,
    pub meta: String,
    /// A local `art://` address of the downloaded thumbnail.
    pub url: String,
    pub wide: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CoverSearchView {
    pub title: String,
    pub query: String,
    pub body: String,
    pub empty_text: String,
    pub options: Vec<CoverOption>,
}

pub fn search_view(lang: Lang, game: &str, options: Vec<CoverOption>) -> CoverSearchView {
    CoverSearchView {
        title: tr(lang, "Choose a cover"),
        query: game.to_string(),
        body: tr_with(lang, "Pictures from lutris.net for “{}”. Only the game's name was sent.", &[game]),
        empty_text: tr_with(lang, "lutris.net has no cover for “{}”. Use Change cover to pick a picture.", &[game]),
        options,
    }
}

/// The SteamGridDB tab. Searching sent the game's name to steamgriddb.com with the person's key.
pub fn sgdb_search_view(lang: Lang, game: &str, clear: bool, options: Vec<CoverOption>) -> CoverSearchView {
    let pictures = if clear || options.is_empty() { tr_with(lang, "Pictures SteamGridDB has for “{}”.", &[game]) } else { tr_with(lang, "No clear match for “{}”. These are the closest results, labelled by game.", &[game]) };
    CoverSearchView {
        title: tr(lang, "Choose a cover"),
        query: game.to_string(),
        body: tr_with(lang, "{} Searching sent the game's name and your key to steamgriddb.com, and nothing else.", &[&pictures]),
        empty_text: tr_with(lang, "No usable cover for “{}”. Try lutris.net, or use Change cover to pick a picture.", &[game]),
        options,
    }
}

pub const SGDB_NO_KEY: &str = crate::i18n::i18n_key("Add a SteamGridDB key in Settings to search there.");
pub const SGDB_UNREACHABLE: &str = "Couldn't reach SteamGridDB. Make sure you're online, then try again.";
pub const SGDB_KEY_REJECTED: &str = crate::i18n::i18n_key("SteamGridDB didn't accept your key. Remove it in Settings, then paste a new one.");

/// "2024 · cover" (or "2024 · banner, cropped to fit") for the picker; the year is left out when unknown.
pub fn option_meta(lang: Lang, year: Option<i64>, wide: bool) -> String {
    let shape = tr(lang, if wide { "banner, cropped to fit" } else { "cover" });
    year.map_or_else(|| shape.clone(), |y| tr_with(lang, "{} · {}", &[&y.to_string(), &shape]))
}

/// Answer of `choose` when the thumbnail is gone; the dialog matches this exact text.
pub const PICTURE_GONE: &str = crate::i18n::i18n_key("Picture unavailable. Search again.");

/// Shown when the search could not reach lutris.net.
pub const SEARCH_UNREACHABLE: &str = "Couldn't reach lutris.net. Make sure you're online, then try again.";

pub fn changed_toast(lang: Lang, name: &str) -> String {
    tr_with(lang, "Changed the cover of {}.", &[name])
}

pub fn picked_toast(lang: Lang, name: &str) -> String {
    tr_with(lang, "Picked a cover for {}.", &[name])
}

pub fn removed_toast(lang: Lang, name: &str) -> String {
    tr_with(lang, "Removed the custom cover of {}.", &[name])
}

/// "Art: 87 of 94 games have covers · 7 use the generated placeholder"; empty when there are no games.
pub fn art_report(lang: Lang, with_cover: usize, total: usize) -> String {
    if total == 0 {
        return String::new();
    }
    let with_cover = with_cover.min(total);
    let plain = total - with_cover;
    let placeholder = match plain {
        0 => tr(lang, "none use the generated placeholder"),
        n => tr_plural(lang, n as i64, "{} uses the generated placeholder", "{} use the generated placeholder"),
    };
    let covers = tr_plural_with(lang, total as i64, "Art: {2} of {1} game has a cover", "Art: {2} of {1} games have covers", &[&with_cover.to_string()]);
    tr_with(lang, "{} · {}", &[&covers, &placeholder])
}


/// A search or pick failure for the page: the code is decided on the English text, then the sentence is put in `lang`.
pub fn error_text(lang: Lang, english: &str) -> crate::ipc_error::Classified {
    use crate::ipc_error::{classify_in, unreachable, written, ErrorCode};
    match english {
        PICTURE_GONE => written(ErrorCode::PictureGone, tr(lang, PICTURE_GONE)),
        SGDB_UNREACHABLE => unreachable(lang, "SteamGridDB"),
        SEARCH_UNREACHABLE => unreachable(lang, "lutris.net"),
        other => classify_in(lang, other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sgdb_view_names_steamgriddb_and_what_was_sent() {
        let view = sgdb_search_view(Lang::English, "Hades", true, Vec::new());
        assert!(view.body.contains("steamgriddb.com") && view.body.contains("Hades"));
        assert!(view.empty_text.contains("Hades"));
        assert!(view.options.is_empty());
        let option = |title: &str| CoverOption { index: 0, title: title.into(), meta: String::new(), url: String::new(), wide: false };
        assert!(sgdb_search_view(Lang::English, "Hades", true, vec![option("Hades"), option("Hades")]).body.contains("Pictures SteamGridDB has for “Hades”"));
        assert!(!sgdb_search_view(Lang::English, "Hades", false, Vec::new()).body.contains("closest results"));
        for loose in [sgdb_search_view(Lang::English, "Hadez", false, vec![option("Hades"), option("Hades II")]).body, sgdb_search_view(Lang::English, "Hades", false, vec![option("Hades"), option("Hades")]).body] {
            assert!(loose.contains("closest results") && !loose.contains("has for"));
        }
    }

    #[test]
    fn the_source_line_says_where_the_art_came_from() {
        let line = |k, s| controls(Lang::English, k, s).source_line;
        assert_eq!(line(Some(ArtKind::Custom), "Steam"), "Your own picture.");
        assert_eq!(line(Some(ArtKind::Cover), "GOG"), "From GOG.");
        assert_eq!(line(Some(ArtKind::Portrait), "Epic"), "From Epic.");
        assert_eq!(line(Some(ArtKind::Connector), "PlayStation"), "From PlayStation.");
        assert_eq!(line(Some(ArtKind::Lutris), "Local"), "From lutris.net.");
        assert_eq!(line(Some(ArtKind::SteamGridDb), "Local"), "From SteamGridDB.");
        assert!(line(Some(ArtKind::Wide), "Local").contains("cropped"));
        assert!(line(None, "Local").contains("Moth draws one"));
    }

    #[test]
    fn remove_is_offered_only_for_a_custom_cover() {
        assert!(controls(Lang::English, Some(ArtKind::Custom), "Steam").remove_label.is_some());
        for kind in [Some(ArtKind::Cover), Some(ArtKind::Lutris), None] {
            assert!(controls(Lang::English, kind, "Steam").remove_label.is_none());
        }
    }

    #[test]
    fn the_report_counts_and_pluralises() {
        assert_eq!(art_report(Lang::English, 87, 94), "Art: 87 of 94 games have covers · 7 use the generated placeholder");
        assert_eq!(art_report(Lang::English, 93, 94), "Art: 93 of 94 games have covers · 1 uses the generated placeholder");
        assert_eq!(art_report(Lang::English, 94, 94), "Art: 94 of 94 games have covers · none use the generated placeholder");
        assert_eq!(art_report(Lang::English, 1, 1), "Art: 1 of 1 game has a cover · none use the generated placeholder");
        assert_eq!(art_report(Lang::English, 0, 0), "");
        assert_eq!(art_report(Lang::English, 9, 3), "Art: 3 of 3 games have covers · none use the generated placeholder");
    }

    #[test]
    fn the_search_copy_says_what_was_sent_and_the_switch_says_the_same() {
        let v = search_view(Lang::English, "Hades", vec![]);
        assert!(v.body.contains("Only the game's name was sent."));
        assert!(LOOKUP_DESCRIPTION.contains("lutris.net") && LOOKUP_DESCRIPTION.contains("only the game's name"));
        assert!(LOOKUP_DESCRIPTION.contains("steamgriddb.com") && LOOKUP_DESCRIPTION.contains("your key"));
        assert_eq!(option_meta(Lang::English, Some(2024), false), "2024 · cover");
        assert_eq!(option_meta(Lang::English, None, true), "banner, cropped to fit");
    }
}
