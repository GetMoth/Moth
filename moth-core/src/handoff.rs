//! Store hand-offs on the game card (Phase 14d): "Open install folder", "Uninstall…" and "Show in
//! store". Moth never deletes a game itself; Uninstall hands off to whatever installed it, with a
//! link where that launcher has one and a sentence on where to do it where it hasn't. Pure.
//!
//! Links checked: `steam://uninstall/<id>` (Steam's documented protocol), `goggalaxy://openGameView/<id>`
//! (already used to start GOG games), `ms-settings:appsfeatures` and `ms-windows-store://search/?query=`
//! (Microsoft's documented URIs). Heroic's protocol has only `launch` and `ping`
//! (`src/backend/protocol.ts`), Lutris's none for removal, and the Epic launcher's isn't documented,
//! so those get words, not links.

use serde::Serialize;

use crate::installed::Source;
use crate::launch::{InstalledVia, Os};
use crate::stores::{external_id, Store};

/// What the card knows about a game's install.
pub struct HandoffIn<'a> {
    pub appid: &'a str,
    pub name: &'a str,
    pub os: Os,
    pub source: Option<Source>,
    pub folder: Option<&'a str>,
    pub installed_via: Option<&'a InstalledVia>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HandoffButton {
    pub label: String,
    /// Said in a toast when the button has no link (where to uninstall), or after it opens one.
    pub note: Option<String>,
}

/// The three buttons, each present only when it can do something.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Housekeeping {
    pub open_folder: Option<HandoffButton>,
    pub uninstall: Option<HandoffButton>,
    pub store: Option<HandoffButton>,
    /// Only where Moth still lists the game as installed but its folder is gone.
    pub remove_install: Option<HandoffButton>,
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
    let name = i.name;
    let words = match (i.installed_via, i.source) {
        (Some(InstalledVia::Heroic { .. }), _) => format!("Uninstall {name} in Heroic: open the game there, then its menu, Uninstall."),
        (Some(InstalledVia::Lutris(_)), _) => format!("Uninstall {name} in Lutris: right-click it there, then Uninstall."),
        (None, _) if Store::of(i.appid) == Store::Steam => format!("Steam asks before it removes {name}."),
        (None, Some(Source::Gog)) if i.os != Os::Linux => format!("{name} opens in GOG Galaxy; uninstall it from its page there."),
        (None, Some(Source::Epic)) => format!("Uninstall {name} in the Epic Games Launcher: Library, the game's ⋯ menu, Uninstall."),
        (None, Some(Source::Itch)) => format!("Uninstall {name} in the itch app: the game's ⋯ menu, Manage, Uninstall."),
        (None, Some(Source::Xbox)) if i.os == Os::Windows => format!("Find {name} in Installed apps, then Uninstall."),
        (None, Some(Source::Xbox)) => format!("Uninstall {name} in the Xbox app."),
        (None, Some(Source::Manual | Source::Folder)) => format!("Moth didn't install {name}, so there's no launcher to hand this to. Delete its folder yourself if you want it gone; Moth keeps its play history."),
        _ => return None,
    };
    Some(words)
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

pub fn housekeeping(i: &HandoffIn) -> Housekeeping {
    let open_folder = i.folder.map(|_| HandoffButton { label: "Open install folder".into(), note: None });
    let uninstall = i.folder.and_then(|_| uninstall_note(i)).map(|note| HandoffButton { label: "Uninstall…".into(), note: Some(note) });
    let store = store_url(i.appid, i.name, i.os).map(|_| HandoffButton { label: "Show in store".into(), note: None });
    let remove_install = (i.source.is_some() && i.folder.is_none())
        .then(|| HandoffButton { label: "Remove from installed".into(), note: Some(format!("{} is no longer listed as installed. Moth keeps its play history.", i.name)) });
    Housekeeping { open_folder, uninstall, store, remove_install }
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
        HandoffIn { appid, name: "Hades", os, source, folder: Some("/g/hades"), installed_via: via }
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
        let not_here = HandoffIn { appid: "1145360", name: "Hades", os: Os::Linux, source: None, folder: None, installed_via: None };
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
