//! Cloud gaming (Phase 14f): Xbox Cloud Gaming and GeForce NOW, linked to a game by the person,
//! started by opening the service's own link, and counted towards the same game with its own device.
//! Pure: parses the link the person pastes and builds the link Moth opens.
//!
//! Links: GeForce NOW's is NVIDIA's documented deep link
//! (`https://play.geforcenow.com/games?game-id=<id>&utm_source=…&utm_campaign=…`, GeForceNOW-SDK
//! `GfnSdk-Deep-Linking.md`). Xbox Cloud Gaming documents none; the browser's address while a game
//! streams is `https://www.xbox.com/<locale>/play/launch/<slug>/<product id>`, and Moth rebuilds that
//! from the product id the person's link carries. Neither service offers play-time numbers or a game
//! search, so linking is by pasting the service's link.

use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Service {
    XboxCloud,
    GeforceNow,
}

impl Service {
    pub const ALL: [Service; 2] = [Service::XboxCloud, Service::GeforceNow];

    pub fn id(self) -> &'static str {
        match self {
            Service::XboxCloud => "xbox_cloud",
            Service::GeforceNow => "geforce_now",
        }
    }

    pub fn from_id(id: &str) -> Option<Service> {
        Service::ALL.into_iter().find(|s| s.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Service::XboxCloud => "Xbox Cloud",
            Service::GeforceNow => "GeForce NOW",
        }
    }

    /// The device its sessions count on, in the game's split.
    pub fn device(self) -> &'static str {
        match self {
            Service::XboxCloud => "Cloud · Xbox",
            Service::GeforceNow => "Cloud · GeForce NOW",
        }
    }
}

/// Whether a device name is a cloud service's.
pub fn is_cloud_device(device: &str) -> bool {
    Service::ALL.iter().any(|s| s.device() == device)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudLink {
    pub service: Service,
    pub service_id: String,
    /// The link Moth opens to play.
    pub url: String,
}

/// Why a pasted link wasn't taken, in one sentence.
pub const NOT_A_LINK: &str = crate::i18n::i18n_key("That isn't an Xbox Cloud Gaming or GeForce NOW game link. Open the game on the service's site and copy the address.");

fn xbox(url: &Url) -> Option<CloudLink> {
    let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let play = segments.iter().position(|s| s.eq_ignore_ascii_case("play"))?;
    let id = *segments.last()?;
    let id_ok = id.len() == 12 && id.chars().all(|c| c.is_ascii_alphanumeric());
    if !id_ok || segments.len() < play + 3 {
        return None;
    }
    let raw_slug = segments[segments.len() - 2];
    // An escaped character (`%7C` for `|`) is dropped whole.
    let mut slug = String::new();
    let mut skip = 0;
    for c in raw_slug.chars() {
        if skip > 0 {
            skip -= 1;
        } else if c == '%' {
            skip = 2;
        } else if (c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) && slug.len() < 80 {
            slug.push(c);
        }
    }
    let slug = if slug.is_empty() { "game".to_string() } else { slug };
    let id = id.to_ascii_uppercase();
    Some(CloudLink { service: Service::XboxCloud, url: format!("https://www.xbox.com/play/launch/{slug}/{id}"), service_id: id })
}

fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.iter().map(|p| p.len()).collect::<Vec<_>>() == [8, 4, 4, 4, 12] && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn geforce_now(url: &Url) -> Option<CloudLink> {
    let in_query = url.query_pairs().find(|(k, _)| k == "game-id").map(|(_, v)| v.into_owned());
    // The site keeps it after `#` too (`/mall/#/deeplink?game-id=…`).
    let in_fragment = || url.fragment().and_then(|f| f.split_once('?')).and_then(|(_, q)| url::form_urlencoded::parse(q.as_bytes()).find(|(k, _)| k == "game-id").map(|(_, v)| v.into_owned()));
    let id = in_query.or_else(in_fragment)?.to_ascii_lowercase();
    is_uuid(&id).then(|| CloudLink { service: Service::GeforceNow, url: format!("https://play.geforcenow.com/games?game-id={id}&utm_source=moth&utm_campaign=play"), service_id: id })
}

/// The link the person pasted, as Moth keeps it; only the id is taken from it.
pub fn parse_link(text: &str) -> Result<CloudLink, String> {
    let url = Url::parse(text.trim()).map_err(|_| NOT_A_LINK.to_string())?;
    if url.scheme() != "https" {
        return Err(NOT_A_LINK.into());
    }
    let found = match url.host_str() {
        Some("www.xbox.com" | "xbox.com") => xbox(&url),
        Some("play.geforcenow.com") => geforce_now(&url),
        _ => None,
    };
    found.ok_or_else(|| NOT_A_LINK.to_string())
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CloudRow {
    pub service: Service,
    pub name: String,
    /// "Play on Xbox Cloud"
    pub play_label: String,
    pub remove_label: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct CloudView {
    pub title: String,
    pub links: Vec<CloudRow>,
    pub add_label: String,
    pub add_hint: String,
    /// How a cloud session is recorded: by timer, since the browser tab can't be seen.
    pub note: String,
}

pub fn view(lang: crate::i18n::Lang, links: &[Service]) -> CloudView {
    use crate::i18n::{tr, tr_with};
    CloudView {
        title: tr(lang, "Also on"),
        links: links.iter().map(|s| CloudRow { service: *s, name: s.name().into(), play_label: tr_with(lang, "Play on {}", &[s.name()]), remove_label: tr(lang, "Remove") }).collect(),
        add_label: tr(lang, "Add a cloud link…"),
        add_hint: tr(lang, "Paste the game's link from Xbox Cloud Gaming or GeForce NOW."),
        note: tr(lang, "Cloud play records with a timer: press Stop when you're done."),
    }
}

/// The note at the end of a cloud session: switching games inside the service can't be seen, so it
/// says which game got the time.
pub fn end_note(lang: crate::i18n::Lang, name: &str, device: &str, minutes: f64) -> String {
    let service = Service::ALL.iter().find(|s| s.device() == device).map_or(device, |s| s.name());
    crate::i18n::tr_with(lang, "Played {} on {} for {}.", &[name, service, &crate::format::fhm_l(lang, minutes / 60.0)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_xbox_cloud_link_keeps_only_the_product_id() {
        let l = parse_link("https://www.xbox.com/en-US/play/launch/forza-horizon-5/9NKX70BBCDRN").unwrap();
        assert_eq!((l.service, l.service_id.as_str()), (Service::XboxCloud, "9NKX70BBCDRN"));
        assert_eq!(l.url, "https://www.xbox.com/play/launch/forza-horizon-5/9NKX70BBCDRN");
        let game_page = parse_link("https://www.xbox.com/de-DE/play/games/mlb-the-show-23-xbox-series-x%7Cs/9nh55vg268ss?foo=1").unwrap();
        assert_eq!(game_page.service_id, "9NH55VG268SS");
        assert_eq!(game_page.url, "https://www.xbox.com/play/launch/mlb-the-show-23-xbox-series-xs/9NH55VG268SS");
    }

    #[test]
    fn a_geforce_now_link_becomes_nvidias_documented_deep_link() {
        let l = parse_link("https://play.geforcenow.com/mall/#/deeplink?game-id=59013B48-11cb-4307-8ac1-a3480a89ecb7").unwrap();
        assert_eq!(l.service, Service::GeforceNow);
        assert_eq!(l.url, "https://play.geforcenow.com/games?game-id=59013b48-11cb-4307-8ac1-a3480a89ecb7&utm_source=moth&utm_campaign=play");
        assert!(parse_link("https://play.geforcenow.com/games?game-id=59013b48-11cb-4307-8ac1-a3480a89ecb7&utm_source=x").is_ok());
    }

    #[test]
    fn anything_else_is_refused() {
        for bad in [
            "http://www.xbox.com/en-US/play/launch/x/9NKX70BBCDRN",
            "https://www.xbox.com.evil.example/play/launch/x/9NKX70BBCDRN",
            "https://www.xbox.com/en-US/games/store/x/9NKX70BBCDRN",
            "https://play.geforcenow.com/games?game-id=not-a-uuid",
            "javascript:alert(1)",
            "",
        ] {
            assert_eq!(parse_link(bad).unwrap_err(), NOT_A_LINK, "{bad}");
        }
    }

    #[test]
    fn devices_and_notes() {
        assert!(is_cloud_device("Cloud · Xbox") && !is_cloud_device("PC"));
        assert_eq!(end_note(crate::i18n::Lang::English, "Forza Horizon 5", "Cloud · Xbox", 72.0), "Played Forza Horizon 5 on Xbox Cloud for 1h 12m.");
        assert_eq!(view(crate::i18n::Lang::English, &[Service::GeforceNow]).links[0].play_label, "Play on GeForce NOW");
        let de = view(crate::i18n::Lang::German, &[Service::GeforceNow]);
        assert_eq!((de.title.as_str(), de.links[0].play_label.as_str()), ("Auch auf", "Auf GeForce NOW spielen"));
        assert_eq!(end_note(crate::i18n::Lang::German, "Forza Horizon 5", "Cloud · Xbox", 72.0), "Forza Horizon 5 auf Xbox Cloud für 1 h 12 min gespielt.");
    }
}
