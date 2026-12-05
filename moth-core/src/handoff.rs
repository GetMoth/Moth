//! Store hand-offs on the game card (Phase 14d): "Open install folder", "Uninstall…", "Show in
//! store" and "Install" (G3). Moth never installs or deletes a game itself; Install and Uninstall
//! hand off to a launcher, with a link where that launcher has one and a sentence on where to do it
//! where it hasn't. Pure. See src-tauri/README.md "Store hand-offs".
//!
//! Links checked: `steam://uninstall/<id>` (Steam's documented protocol), `goggalaxy://openGameView/<id>`
//! (already used to start GOG games), `ms-settings:appsfeatures` and `ms-windows-store://search/?query=`
//! (Microsoft's documented URIs). Heroic's protocol has only `launch` and `ping`
//! (`src/backend/protocol.ts`), Lutris's none for removal, and the Epic launcher's isn't documented,
//! so those get words, not links. Install: `steam://install/<id>` (Steam's documented protocol),
//! Heroic's `launch`, which offers to install a game that isn't installed, and the itch app's
//! `itch://install?game_id=<id>` (`src/main/reactors/url.ts`). A phone gets no Install: no launcher
//! there installs a PC game, and `steam://install` needs Steam on the computer Moth runs on.

use serde::Serialize;

use crate::i18n::{tr, tr_with, Lang};
use crate::installed::Source;
use crate::launch::{InstalledVia, Os};
use crate::stores::{external_id, Store};

/// What the card knows about a game's install.
pub struct HandoffIn<'a> {
    pub appid: &'a str,
    pub name: &'a str,
    pub os: Os,
    /// Moth runs on a phone (Android, which reports itself as Linux): nothing there installs a PC game.
    pub phone: bool,
    pub source: Option<Source>,
    pub folder: Option<&'a str>,
    pub installed_via: Option<&'a InstalledVia>,
    /// A store library holds the game (not only the wishlist, a folder or a hand-added row).
    pub owned: bool,
    /// The launchers on this computer that can install a game Moth hands them.
    pub helpers: InstallHelpers,
    pub lang: Lang,
}

/// Launchers found on this computer that install games for their stores.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InstallHelpers {
    /// Steam (a Steam root with `steamapps/` exists).
    pub steam: bool,
    /// Heroic (GOG and Epic), with its switch in Settings on.
    pub heroic: bool,
    /// The itch app (its `butler.db` exists).
    pub itch_app: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HandoffButton {
    pub label: String,
    /// Said in a toast when the button has no link (where to uninstall), or after it opens one.
    pub note: Option<String>,
}

/// The hand-off buttons, each present only when it can do something.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Housekeeping {
    pub open_folder: Option<HandoffButton>,
    pub uninstall: Option<HandoffButton>,
    pub store: Option<HandoffButton>,
    /// Only where Moth still lists the game as installed but its folder is gone.
    pub remove_install: Option<HandoffButton>,
    /// Only for an owned game that isn't installed, when a launcher here can install it.
    pub install: Option<HandoffButton>,
    /// For an owned Steam game that isn't installed when nothing here can install it: where to get it instead.
    pub install_hint: Option<String>,
}

/// Percent-encodes a search query.
fn query(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Where the launcher that installed the game lets you remove it: a link when it has one.
pub fn uninstall_url(i: &HandoffIn) -> Option<String> {
    if i.installed_via.is_some() {
        return None;
    }
    let id = external_id(i.appid);
    match (i.source, Store::of(i.appid)) {
        (_, Store::Steam) => Some(format!("steam://uninstall/{}", query(i.appid))),
        (Some(Source::Gog), Store::Gog) if i.os != Os::Linux => Some(format!("goggalaxy://openGameView/{}", query(id))),
        (Some(Source::Xbox), _) if i.os == Os::Windows => Some("ms-settings:appsfeatures".into()),
        _ => None,
    }
}

fn uninstall_note(i: &HandoffIn) -> Option<String> {
    let english = match (i.installed_via, i.source) {
        (Some(InstalledVia::Heroic { .. }), _) => "Uninstall {} in Heroic: open the game there, then its menu, Uninstall.",
        (Some(InstalledVia::Lutris(_)), _) => "Uninstall {} in Lutris: right-click it there, then Uninstall.",
        (None, _) if Store::of(i.appid) == Store::Steam => "Steam asks before it removes {}.",
        (None, Some(Source::Gog)) if i.os != Os::Linux => "{} opens in GOG Galaxy; uninstall it from its page there.",
        (None, Some(Source::Epic)) => "Uninstall {} in the Epic Games Launcher: Library, the game's ⋯ menu, Uninstall.",
        (None, Some(Source::Itch)) => "Uninstall {} in the itch app: the game's ⋯ menu, Manage, Uninstall.",
        (None, Some(Source::Xbox)) if i.os == Os::Windows => "Find {} in Installed apps, then Uninstall.",
        (None, Some(Source::Xbox)) => "Uninstall {} in the Xbox app.",
        (None, Some(Source::Manual | Source::Folder)) => "Moth didn't install {}, so there's no launcher to hand this to. Delete its folder yourself if you want it gone; Moth keeps its play history.",
        _ => return None,
    };
    Some(tr_with(i.lang, english, &[i.name]))
}

/// The game's store page, or a search for it where Moth knows no page.
pub fn store_url(appid: &str, name: &str, os: Os) -> Option<String> {
    let id = external_id(appid);
    match Store::of(appid) {
        Store::Steam => Some(format!("https://store.steampowered.com/app/{}", query(appid))),
        Store::Gog if os != Os::Linux => Some(format!("goggalaxy://openGameView/{}", query(id))),
        Store::Gog => Some(format!("https://www.gog.com/en/games?query={}", query(name))),
        Store::Epic => Some(format!("https://store.epicgames.com/en-US/browse?q={}", query(name))),
        Store::Itch => Some(format!("https://itch.io/search?q={}", query(name))),
        Store::Xbox if os == Os::Windows => Some(format!("ms-windows-store://search/?query={}", query(name))),
        _ => None,
    }
}

/// Which launcher installs a game Moth lists as owned and not installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallVia {
    Steam,
    HeroicGog,
    /// Heroic knows Epic games by their app name, which Moth's `epic:` id (the catalogue item) is not;
    /// the caller looks it up in Heroic's records when the button is pressed.
    HeroicEpic,
    ItchApp,
}

pub fn install_via(i: &HandoffIn) -> Option<InstallVia> {
    if !i.owned || i.phone || i.source.is_some() || i.installed_via.is_some() {
        return None;
    }
    match Store::of(i.appid) {
        Store::Steam if i.helpers.steam => Some(InstallVia::Steam),
        Store::Gog if i.helpers.heroic => Some(InstallVia::HeroicGog),
        Store::Epic if i.helpers.heroic => Some(InstallVia::HeroicEpic),
        Store::Itch if i.helpers.itch_app && external_id(i.appid).bytes().all(|b| b.is_ascii_digit()) => Some(InstallVia::ItchApp),
        _ => None,
    }
}

/// The link that asks the launcher to install the game. `epic_app_name` is Heroic's name for an Epic
/// game; without it there is no link and the caller opens the store page.
pub fn install_url(i: &HandoffIn, epic_app_name: Option<&str>) -> Option<String> {
    let id = external_id(i.appid);
    match install_via(i)? {
        InstallVia::Steam => Some(format!("steam://install/{}", query(i.appid))),
        InstallVia::HeroicGog => Some(format!("heroic://launch?appName={}&runner=gog", query(id))),
        InstallVia::HeroicEpic => epic_app_name.filter(|n| !n.is_empty()).map(|n| format!("heroic://launch?appName={}&runner=legendary", query(n))),
        InstallVia::ItchApp => Some(format!("itch://install?game_id={id}")),
    }
}

/// What the toast says after the Install button opens the launcher.
pub fn install_note(i: &HandoffIn) -> Option<String> {
    let (lang, name) = (i.lang, i.name);
    Some(match install_via(i)? {
        InstallVia::Steam => tr_with(lang, "Steam asks where to install {}.", &[name]),
        InstallVia::HeroicGog => tr_with(lang, "Heroic asks before it installs {}. It needs your GOG account signed in there.", &[name]),
        InstallVia::HeroicEpic => tr_with(lang, "Heroic asks before it installs {}. It needs your Epic account signed in there.", &[name]),
        InstallVia::ItchApp => tr_with(lang, "The itch app installs {}. It needs your itch.io account signed in there.", &[name]),
    })
}

/// For an owned Steam game that isn't installed and that Install can't hand to Steam here: the line the
/// card shows in its place.
pub fn install_hint(i: &HandoffIn) -> Option<String> {
    let waiting = i.owned && i.source.is_none() && i.installed_via.is_none() && Store::of(i.appid) == Store::Steam;
    if !waiting || install_via(i).is_some() {
        return None;
    }
    Some(tr(i.lang, if i.phone { "Install it from Steam on a computer." } else { "Install it from Steam. Moth can't find Steam on this computer." }))
}

/// Said when Heroic doesn't list an Epic game yet, so its store page opens instead.
pub fn install_fallback_note(lang: Lang, name: &str) -> String {
    tr_with(lang, "Heroic doesn't list {} yet. Its store page opens instead.", &[name])
}

/// Heroic's Epic records (Legendary's `metadata/<app name>.json`) name the catalogue item each app is:
/// `{"app_name": …, "metadata": {"id": <catalogue item id>, …}}`. The app name, when it is `item_id`'s.
pub fn legendary_app_name(metadata_json: &str, item_id: &str) -> Option<String> {
    let doc: serde_json::Value = serde_json::from_str(metadata_json).ok()?;
    let id = doc.get("metadata")?.get("id")?.as_str()?;
    let name = doc.get("app_name")?.as_str()?;
    let ok = !name.is_empty() && name.len() < 128 && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    (id == item_id && ok).then(|| name.to_string())
}

pub fn housekeeping(i: &HandoffIn) -> Housekeeping {
    let open_folder = i.folder.map(|_| HandoffButton { label: tr(i.lang, "Open install folder"), note: None });
    let uninstall = i.folder.and_then(|_| uninstall_note(i)).map(|note| HandoffButton { label: tr(i.lang, "Uninstall…"), note: Some(note) });
    let store = store_url(i.appid, i.name, i.os).map(|_| HandoffButton { label: tr(i.lang, "Show in store"), note: None });
    let remove_install = (i.source.is_some() && i.folder.is_none())
        .then(|| HandoffButton { label: tr(i.lang, "Remove from installed"), note: Some(tr_with(i.lang, "{} is no longer listed as installed. Moth keeps its play history.", &[i.name])) });
    let install = install_note(i).map(|note| HandoffButton { label: tr(i.lang, "Install"), note: Some(note) });
    Housekeeping { open_folder, uninstall, store, remove_install, install, install_hint: install_hint(i) }
}

/// Xbox / Microsoft Store games start through the Xbox app: `shell:AppsFolder\<family>!<app>`.
/// The package family name is the manifest's identity name, `_`, and the publisher id: the first
/// 8 bytes of SHA-256 over the publisher (UTF-16LE), plus one zero bit, as 13 Crockford base-32
/// characters. The caller hashes; this formats.
pub fn publisher_id(hash8: [u8; 8]) -> String {
    const ALPHABET: &[u8] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let value = (u128::from(u64::from_be_bytes(hash8))) << 1;
    (0..13).rev().map(|i| ALPHABET[((value >> (i * 5)) & 0x1f) as usize] as char).collect()
}

/// The identity a package's `appxmanifest.xml` declares: name, publisher and the first application id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageIdentity {
    pub name: String,
    pub publisher: String,
    pub app_id: String,
}

fn decode_entities(text: &str) -> String {
    text.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// The value of attribute `name` in one start tag; spaces, tabs and line breaks may separate the
/// attributes and surround the `=`.
fn attr_in(tag: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(found) = tag[from..].find(name) {
        let at = from + found;
        from = at + name.len();
        if !tag[..at].ends_with(char::is_whitespace) {
            continue;
        }
        let rest = tag[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        return Some(decode_entities(rest[1..].split(quote).next()?));
    }
    None
}

fn tag<'a>(xml: &'a str, element: &str) -> Option<&'a str> {
    let open = format!("<{element}");
    let mut from = 0;
    while let Some(found) = xml[from..].find(&open) {
        let start = from + found;
        from = start + open.len();
        if xml[from..].starts_with(char::is_whitespace) {
            let end = xml[start..].find('>')?;
            return Some(&xml[start..start + end]);
        }
    }
    None
}

pub fn package_identity(manifest: &str) -> Option<PackageIdentity> {
    let identity = tag(manifest, "Identity")?;
    let app = tag(manifest, "Application")?;
    let ok = |s: &str| !s.is_empty() && s.len() < 256 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    let name = attr_in(identity, "Name").filter(|n| ok(n))?;
    let app_id = attr_in(app, "Id").filter(|n| ok(n))?;
    let publisher = attr_in(identity, "Publisher").filter(|p| !p.is_empty())?;
    Some(PackageIdentity { name, publisher, app_id })
}

/// What starts the game through the Xbox app.
pub fn xbox_app_url(identity: &PackageIdentity, publisher_id: &str) -> String {
    format!("shell:AppsFolder\\{}_{publisher_id}!{}", identity.name, identity.app_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inp<'a>(appid: &'a str, source: Option<Source>, os: Os, via: Option<&'a InstalledVia>) -> HandoffIn<'a> {
        HandoffIn { appid, name: "Hades", os, phone: false, source, folder: Some("/g/hades"), installed_via: via, owned: true, helpers: InstallHelpers::default(), lang: Lang::English }
    }

    fn not_installed(appid: &str, helpers: InstallHelpers) -> HandoffIn<'_> {
        HandoffIn { appid, name: "Hades", os: Os::Linux, phone: false, source: None, folder: None, installed_via: None, owned: true, helpers, lang: Lang::English }
    }

    #[test]
    fn the_card_buttons_and_notes_leave_in_the_readers_language() {
        let via = InstalledVia::Heroic { runner: "gog".into(), app_name: "1".into() };
        let h = housekeeping(&HandoffIn { lang: Lang::German, ..inp("gog:1", Some(Source::Gog), Os::Linux, Some(&via)) });
        let u = h.uninstall.unwrap();
        assert_eq!((u.label.as_str(), u.note.as_deref()), ("Deinstallieren…", Some("Hades in Heroic deinstallieren: Öffne das Spiel dort, dann sein Menü, Deinstallieren.")));
        let gone = housekeeping(&HandoffIn { lang: Lang::German, folder: None, ..inp("gog:1", Some(Source::Gog), Os::Linux, None) }).remove_install.unwrap();
        assert_eq!(gone.note.as_deref(), Some("Hades ist nicht mehr als installiert aufgeführt. Moth behält die Spielzeit."));
    }

    #[test]
    fn install_hands_an_owned_game_to_the_launcher_that_can_install_it() {
        let none = InstallHelpers::default();
        let both = InstallHelpers { steam: true, heroic: true, itch_app: true };
        assert_eq!(install_url(&not_installed("1145360", both), None).as_deref(), Some("steam://install/1145360"));
        assert!(housekeeping(&not_installed("1145360", both)).install.unwrap().note.unwrap().contains("Steam asks where"));
        assert_eq!(install_url(&not_installed("gog:1207658930", both), None).as_deref(), Some("heroic://launch?appName=1207658930&runner=gog"));
        assert_eq!(install_via(&not_installed("gog:1207658930", none)), None, "no Heroic: the store page is the way");
        assert_eq!(install_via(&not_installed("epic:4b5461ca", both)), Some(InstallVia::HeroicEpic));
        assert_eq!(install_url(&not_installed("epic:4b5461ca", both), None), None, "no app name yet: the caller opens the store");
        assert_eq!(install_url(&not_installed("epic:4b5461ca", both), Some("Fortnite&x")).as_deref(), Some("heroic://launch?appName=Fortnite%26x&runner=legendary"));
        assert_eq!(install_url(&not_installed("itch:7", both), None).as_deref(), Some("itch://install?game_id=7"));
        assert_eq!(install_via(&not_installed("itch:7&x", both)), None);
        assert_eq!(install_via(&not_installed("itch:7", none)), None);
        for appid in ["xbox:1", "local:x", "ps:1"] {
            assert_eq!(housekeeping(&not_installed(appid, both)).install, None, "{appid}");
        }
    }

    #[test]
    fn install_only_for_an_owned_game_that_is_not_installed() {
        let both = InstallHelpers { steam: true, heroic: true, itch_app: true };
        assert!(housekeeping(&inp("1145360", Some(Source::Steam), Os::Linux, None)).install.is_none(), "installed");
        let gone = HandoffIn { folder: None, ..inp("1145360", Some(Source::Steam), Os::Linux, None) };
        assert!(housekeeping(&gone).install.is_none() && housekeeping(&gone).remove_install.is_some(), "listed as installed, folder gone");
        assert!(housekeeping(&HandoffIn { owned: false, ..not_installed("1145360", both) }).install.is_none(), "wishlist only");
        let heroic = InstalledVia::Heroic { runner: "gog".into(), app_name: "1".into() };
        assert!(install_via(&HandoffIn { installed_via: Some(&heroic), ..not_installed("gog:1", both) }).is_none());
        assert_eq!(housekeeping(&not_installed("1145360", both)).install.unwrap().label, "Install");
    }

    #[test]
    fn steam_install_only_where_steam_is_found_and_never_on_a_phone() {
        let all = InstallHelpers { steam: true, heroic: true, itch_app: true };
        let pc = housekeeping(&not_installed("1145360", all));
        assert!(pc.install.is_some() && pc.install_hint.is_none(), "PC with Steam: Install, no line");

        let no_steam = housekeeping(&not_installed("1145360", InstallHelpers { steam: false, ..all }));
        assert_eq!(no_steam.install, None, "PC without Steam: no dead button");
        assert_eq!(no_steam.install_hint.as_deref(), Some("Install it from Steam. Moth can't find Steam on this computer."));

        for appid in ["1145360", "gog:1", "epic:4b5461ca", "itch:7"] {
            let phone = HandoffIn { phone: true, ..not_installed(appid, all) };
            assert_eq!(install_via(&phone), None, "{appid}: nothing on a phone installs a PC game");
            assert_eq!(housekeeping(&phone).install, None, "{appid}");
        }
        let phone = housekeeping(&HandoffIn { phone: true, ..not_installed("1145360", all) });
        assert_eq!(phone.install_hint.as_deref(), Some("Install it from Steam on a computer."));

        let line = |i: HandoffIn| housekeeping(&i).install_hint;
        assert_eq!(line(HandoffIn { owned: false, ..not_installed("1145360", InstallHelpers::default()) }), None, "wishlist only");
        assert_eq!(line(inp("1145360", Some(Source::Steam), Os::Linux, None)), None, "installed");
        assert_eq!(line(not_installed("gog:1", InstallHelpers::default())), None, "not a Steam game: Show in store covers it");
    }

    #[test]
    fn heroic_epic_records_give_the_app_name_of_a_catalogue_item() {
        let meta = r#"{"app_name": "Quail", "app_title": "Hades", "metadata": {"id": "4b5461ca8d1c488787b5200b420de066", "namespace": "min"}}"#;
        assert_eq!(legendary_app_name(meta, "4b5461ca8d1c488787b5200b420de066").as_deref(), Some("Quail"));
        assert_eq!(legendary_app_name(meta, "other"), None);
        assert_eq!(legendary_app_name(r#"{"app_name": "a b", "metadata": {"id": "x"}}"#, "x"), None, "odd characters refused");
        assert_eq!(legendary_app_name("not json", "x"), None);
    }

    #[test]
    fn uninstall_hands_off_to_whatever_installed_the_game() {
        assert_eq!(uninstall_url(&inp("1145360", Some(Source::Steam), Os::Linux, None)).as_deref(), Some("steam://uninstall/1145360"));
        assert_eq!(uninstall_url(&inp("gog:1", Some(Source::Gog), Os::Windows, None)).as_deref(), Some("goggalaxy://openGameView/1"));
        assert_eq!(uninstall_url(&inp("xbox:x", Some(Source::Xbox), Os::Windows, None)).as_deref(), Some("ms-settings:appsfeatures"));
        let heroic = InstalledVia::Heroic { runner: "gog".into(), app_name: "1".into() };
        let h = inp("gog:1", Some(Source::Heroic), Os::Linux, Some(&heroic));
        assert_eq!(uninstall_url(&h), None);
        assert!(housekeeping(&h).uninstall.unwrap().note.unwrap().contains("in Heroic"));
        let epic = inp("epic:Sugar", Some(Source::Epic), Os::Windows, None);
        assert!(uninstall_url(&epic).is_none() && housekeeping(&epic).uninstall.unwrap().note.unwrap().contains("Epic Games Launcher"));
        let manual = housekeeping(&inp("local:celeste", Some(Source::Manual), Os::Linux, None));
        assert!(manual.uninstall.unwrap().note.unwrap().contains("Moth didn't install"));
    }

    #[test]
    fn nothing_installed_means_no_folder_or_uninstall_and_the_store_where_known() {
        let not_here = HandoffIn { appid: "1145360", name: "Hades", os: Os::Linux, phone: false, source: None, folder: None, installed_via: None, owned: false, helpers: InstallHelpers::default(), lang: Lang::English };
        let h = housekeeping(&not_here);
        assert!(h.open_folder.is_none() && h.uninstall.is_none());
        assert_eq!(store_url("1145360", "Hades", Os::Linux).as_deref(), Some("https://store.steampowered.com/app/1145360"));
        assert_eq!(store_url("epic:x", "Hades II", Os::Linux).as_deref(), Some("https://store.epicgames.com/en-US/browse?q=Hades+II"));
        assert_eq!(store_url("gog:1", "Hades & Co", Os::Linux).as_deref(), Some("https://www.gog.com/en/games?query=Hades+%26+Co"));
        assert_eq!(store_url("local:x", "X", Os::Linux), None);
        assert!(housekeeping(&HandoffIn { appid: "local:x", ..not_here }).store.is_none());
    }

    #[test]
    fn the_xbox_app_id_is_built_from_the_manifest() {
        // Microsoft's own publisher hashes to the well-known `8wekyb3d8bbwe`; the 8 bytes are the
        // start of SHA-256 over its UTF-16LE text (computed by the caller).
        let hash: [u8; 8] = [0x47, 0x1d, 0x3f, 0x2c, 0x6d, 0x42, 0xd7, 0xc7];
        assert_eq!(publisher_id(hash), "8wekyb3d8bbwe");
        let manifest = r#"<?xml version="1.0"?><Package><Identity Name="Microsoft.624F8B84B80" Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US" Version="1.0.0.0"/>
            <Applications><Application Id="Game" Executable="gamelaunchhelper.exe"/></Applications></Package>"#;
        let id = package_identity(manifest).unwrap();
        assert_eq!((id.name.as_str(), id.app_id.as_str()), ("Microsoft.624F8B84B80", "Game"));
        assert!(id.publisher.starts_with("CN=Microsoft Corporation"));
        assert_eq!(xbox_app_url(&id, "8wekyb3d8bbwe"), r"shell:AppsFolder\Microsoft.624F8B84B80_8wekyb3d8bbwe!Game");
        let spread = "<Package><Identity\n\tName = \"Pub.Game\"\r\n  Publisher=\"CN=A &amp;amp; B\" /><Applications><Application\nId='Game'/></Applications></Package>";
        let id = package_identity(spread).unwrap();
        assert_eq!((id.name.as_str(), id.app_id.as_str(), id.publisher.as_str()), ("Pub.Game", "Game", "CN=A &amp; B"), "one level of entities is decoded, not two");
        assert!(package_identity(r#"<Identity Name="a;rm" Publisher="CN=x"/><Application Id="G"/>"#).is_none(), "odd characters refused");
    }
}
