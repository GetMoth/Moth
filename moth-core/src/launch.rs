use crate::stores::{external_id, Store};

/// How a launcher that found the game installed can start it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstalledVia {
    /// Lutris, by its game slug.
    Lutris(String),
    /// Heroic, with its runner (`gog`, `legendary`) and app name.
    Heroic { runner: String, app_name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    Windows,
    Mac,
}

/// The URL that asks a launcher to start `appid`, or `None` when nothing can
/// (a `local:` game Moth only knows by name), in which case Play falls back
/// to a timer. The launcher that installed the game wins over the store.
pub fn launch_url(appid: &str, installed_via: Option<&InstalledVia>, os: Os) -> Option<String> {
    match installed_via {
        Some(InstalledVia::Lutris(slug)) => return Some(format!("lutris:rungame/{}", encode(slug))),
        Some(InstalledVia::Heroic { runner, app_name }) => return Some(heroic(runner, app_name)),
        None => {}
    }
    let store = Store::of(appid);
    if !store.facts().has_launch_url {
        return None;
    }
    let id = external_id(appid);
    match store {
        Store::Gog => Some(match os {
            Os::Linux => heroic("gog", id),
            Os::Windows | Os::Mac => format!("goggalaxy://openGameView/{}", encode(id)),
        }),
        Store::Epic => Some(match os {
            Os::Linux => heroic("legendary", id),
            Os::Windows | Os::Mac => format!("com.epicgames.launcher://apps/{}?action=launch&silent=true", encode(id)),
        }),
        Store::Steam => Some(format!("steam://rungameid/{appid}")),
        _ => None,
    }
}

fn heroic(runner: &str, app_name: &str) -> String {
    format!("heroic://launch?appName={}&runner={}", encode(app_name), encode(runner))
}

/// Percent-encodes everything but RFC 3986 unreserved characters, so an id
/// from a store file can't add query parameters or path segments to the URL.
fn encode(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    for b in part.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_map_to_their_launchers() {
        assert_eq!(launch_url("1030300", None, Os::Linux).as_deref(), Some("steam://rungameid/1030300"));
        assert_eq!(launch_url("gog:1429058266", None, Os::Linux).as_deref(), Some("heroic://launch?appName=1429058266&runner=gog"));
        assert_eq!(launch_url("gog:1429058266", None, Os::Windows).as_deref(), Some("goggalaxy://openGameView/1429058266"));
        assert_eq!(launch_url("epic:Sugar", None, Os::Windows).as_deref(), Some("com.epicgames.launcher://apps/Sugar?action=launch&silent=true"));
        assert_eq!(launch_url("local:zenless-zone-zero", None, Os::Linux), None);
    }

    #[test]
    fn ids_are_percent_encoded_in_launch_urls() {
        assert_eq!(launch_url("epic:a&runner=x b", None, Os::Linux).as_deref(), Some("heroic://launch?appName=a%26runner%3Dx%20b&runner=legendary"));
        assert_eq!(launch_url("gog:1/../2", None, Os::Windows).as_deref(), Some("goggalaxy://openGameView/1%2F..%2F2"));
        assert_eq!(launch_url("epic:x?y", None, Os::Windows).as_deref(), Some("com.epicgames.launcher://apps/x%3Fy?action=launch&silent=true"));
        let evil = InstalledVia::Lutris("a/b c".into());
        assert_eq!(launch_url("1", Some(&evil), Os::Linux).as_deref(), Some("lutris:rungame/a%2Fb%20c"));
    }

    #[test]
    fn the_installing_launcher_wins() {
        let lutris = InstalledVia::Lutris("chaos-zero-nightmare".into());
        assert_eq!(launch_url("local:chaos-zero-nightmare", Some(&lutris), Os::Linux).as_deref(), Some("lutris:rungame/chaos-zero-nightmare"));
        let heroic = InstalledVia::Heroic { runner: "legendary".into(), app_name: "Quail".into() };
        assert_eq!(launch_url("epic:Quail", Some(&heroic), Os::Linux).as_deref(), Some("heroic://launch?appName=Quail&runner=legendary"));
    }
}
