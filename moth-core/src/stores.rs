//! Store identity: which store an appid belongs to, and what that store can do.
//! The only place that knows the appid namespace (root README, "Appid namespace");
//! everything else asks here instead of testing prefixes.

/// A store namespace. Declaration order is the order copies of one game are ranked
/// in (the first listed is the primary copy), with `Local` always last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Store {
    Steam,
    Gog,
    Epic,
    Itch,
    Xbox,
    /// Games the person owns as files, started in an emulator (`emu:<system>:<slug>`, Phase 14e). No
    /// cloud store: never synced or reconciled.
    Emulated,
    /// PlayStation titles from the unofficial PlayStation connector (`ps:<titleId>`, Phase 15c).
    PlayStation,
    /// Switch titles from the unofficial Nintendo connector (`switch:<applicationId>`, Phase 15d).
    Switch,
    /// EA app games from the unofficial EA connector (`ea:<game slug>`, G9).
    Ea,
    Other,
    Local,
}

/// How a store's cover art reaches Moth. Only `Steam` and `Gog` are fetched keyless by the cover cache;
/// `AccountSync` art arrives with the signed-in sync step (Epic's catalog needs the account's token).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverSource {
    Steam,
    Gog,
    AccountSync,
    None,
}

/// What a store can do, asked by name rather than by testing which store it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreFacts {
    /// The store API returns lifetime playtime, so the store-hours check applies.
    pub reports_lifetime_playtime: bool,
    /// A launcher URL can start the game (itch/Xbox fall back to the timer).
    pub has_launch_url: bool,
    /// Where this store's own art can be fetched from without an account.
    pub cover_source: CoverSource,
    /// Year Platforms colour. From the markup's `SC` map, except Epic, itch.io and Local/Other.
    pub color: &'static str,
}

const STEAM_COLOR: &str = "#c3aeff";
const NEUTRAL_COLOR: &str = "#857f9d";

impl Store {
    pub const ALL: [Store; 11] = [Store::Steam, Store::Gog, Store::Epic, Store::Itch, Store::Xbox, Store::Emulated, Store::PlayStation, Store::Switch, Store::Ea, Store::Other, Store::Local];

    pub fn of(appid: &str) -> Store {
        if let Some(store) = Store::ALL.iter().copied().find(|s| s.prefix().is_some_and(|p| appid.starts_with(p))) {
            store
        } else if is_steam_appid(appid) {
            Store::Steam
        } else {
            Store::Other
        }
    }

    /// Lower-case id, as used in sessions' `source` and connector ids.
    pub fn id(self) -> &'static str {
        match self {
            Store::Steam => "steam",
            Store::Gog => "gog",
            Store::Epic => "epic",
            Store::Itch => "itch",
            Store::Xbox => "xbox",
            Store::Emulated => "emulated",
            Store::PlayStation => "playstation",
            Store::Switch => "switch",
            Store::Ea => "ea",
            Store::Local => "local",
            Store::Other => "other",
        }
    }

    /// The name the Library, Year and CSVs print.
    pub fn name(self) -> &'static str {
        match self {
            Store::Steam => "Steam",
            Store::Gog => "GOG",
            Store::Epic => "Epic",
            Store::Itch => "itch.io",
            Store::Xbox => "Xbox",
            Store::Emulated => "Emulated",
            Store::PlayStation => "PlayStation",
            Store::Switch => "Nintendo",
            Store::Ea => "EA",
            Store::Local => "Local",
            Store::Other => "Other",
        }
    }

    pub fn from_name(name: &str) -> Option<Store> {
        Store::ALL.iter().copied().find(|s| s.name() == name)
    }

    /// The appid prefix; `None` for Steam (bare digits) and Other (no namespace).
    pub fn prefix(self) -> Option<&'static str> {
        match self {
            Store::Gog => Some("gog:"),
            Store::Epic => Some("epic:"),
            Store::Itch => Some("itch:"),
            Store::Xbox => Some("xbox:"),
            Store::Emulated => Some("emu:"),
            Store::PlayStation => Some("ps:"),
            Store::Switch => Some("switch:"),
            Store::Ea => Some("ea:"),
            Store::Local => Some("local:"),
            Store::Steam | Store::Other => None,
        }
    }

    pub fn appid(self, external_id: &str) -> String {
        format!("{}{external_id}", self.prefix().unwrap_or(""))
    }

    pub fn facts(self) -> StoreFacts {
        let (reports_lifetime_playtime, has_launch_url, cover_source, color) = match self {
            Store::Steam => (true, true, CoverSource::Steam, STEAM_COLOR),
            Store::Gog => (true, true, CoverSource::Gog, "#e7a6d8"),
            Store::Epic => (true, true, CoverSource::AccountSync, "#8fb3ff"),
            Store::Itch => (false, false, CoverSource::None, "#6fc9bd"),
            Store::Xbox => (true, false, CoverSource::None, NEUTRAL_COLOR),
            Store::Emulated => (false, false, CoverSource::None, "#b98ad8"),
            // Unofficial connectors: their totals are the pre-Moth hours and the sessions after, so
            // the store-hours check (which asks about what Moth missed) doesn't apply.
            Store::PlayStation => (false, false, CoverSource::None, "#7652e6"),
            Store::Switch => (false, false, CoverSource::None, "#e38fa0"),
            Store::Ea => (false, false, CoverSource::None, "#ff4747"),
            Store::Local | Store::Other => (false, false, CoverSource::None, NEUTRAL_COLOR),
        };
        StoreFacts { reports_lifetime_playtime, has_launch_url, cover_source, color }
    }
}

/// Steam appids are bare digits.
pub fn is_steam_appid(appid: &str) -> bool {
    !appid.is_empty() && appid.bytes().all(|b| b.is_ascii_digit())
}

/// The display name of the store an appid belongs to ("Other" when unknown).
pub fn store_of(appid: &str) -> &'static str {
    Store::of(appid).name()
}

/// The platform segment of a game that has a phone app linked to it. Not a `Store`: no appid belongs to it, a game gets it from a `phone_games` link.
pub const GOOGLE_PLAY: &str = "Google Play";

/// The id inside the store's own namespace (`gog:42` gives `42`; Steam and unknown ids as-is).
pub fn external_id(appid: &str) -> &str {
    Store::of(appid).prefix().and_then(|p| appid.strip_prefix(p)).unwrap_or(appid)
}

/// Year Platforms colour for a store display name; unknown names are neutral.
pub fn color_for_name(name: &str) -> &'static str {
    Store::from_name(name).map_or(NEUTRAL_COLOR, |s| s.facts().color)
}

/// Stores whose APIs report lifetime playtime, for the store-hours check.
pub fn reports_lifetime_playtime(appid: &str) -> bool {
    Store::of(appid).facts().reports_lifetime_playtime
}

/// Stores whose play time arrived after their games were first snapshotted at zero: a zero in an
/// older snapshot means "not asked yet", so the first total is a baseline, not new play.
pub fn zero_means_unasked(appid: &str) -> bool {
    matches!(Store::of(appid), Store::Gog | Store::Epic)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_stores_share_a_colour_except_the_neutral_ones() {
        let colours: Vec<_> = [Store::Steam, Store::Gog, Store::Epic, Store::Itch, Store::Emulated, Store::PlayStation, Store::Switch, Store::Ea].iter().map(|s| s.facts().color).collect();
        let mut sorted = colours.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), colours.len());
    }

    #[test]
    fn every_namespace_resolves_to_its_store() {
        let cases = [("12", Store::Steam), ("gog:1", Store::Gog), ("epic:a", Store::Epic), ("itch:7", Store::Itch), ("xbox:2", Store::Xbox), ("ea:battlefield-4", Store::Ea), ("local:x", Store::Local), ("zz", Store::Other), ("", Store::Other)];
        for (appid, store) in cases {
            assert_eq!(Store::of(appid), store, "{appid}");
        }
        assert_eq!(["Steam", "GOG", "Epic", "itch.io", "Xbox", "Local", "Other"], [store_of("1"), store_of("gog:1"), store_of("epic:1"), store_of("itch:1"), store_of("xbox:1"), store_of("local:1"), store_of("?")]);
    }

    #[test]
    fn appid_and_external_id_round_trip() {
        for store in [Store::Steam, Store::Gog, Store::Epic, Store::Itch, Store::Xbox, Store::Ea, Store::Local] {
            let appid = store.appid("123");
            assert_eq!((Store::of(&appid), external_id(&appid)), (store, "123"));
        }
        assert_eq!(external_id("zz"), "zz");
    }

    #[test]
    fn only_bare_digits_are_steam() {
        assert!(is_steam_appid("1145360"));
        for bad in ["", "gog:1", "12a", "../1"] {
            assert!(!is_steam_appid(bad), "{bad}");
        }
    }

    #[test]
    fn names_round_trip_and_ranking_keeps_local_last() {
        for s in Store::ALL {
            assert_eq!(Store::from_name(s.name()), Some(s));
        }
        assert!(Store::Steam < Store::Gog && Store::Gog < Store::Epic && Store::Other < Store::Local);
    }

    #[test]
    fn facts_match_what_each_store_supports() {
        assert!(Store::Steam.facts().cover_source == CoverSource::Steam && Store::Steam.facts().has_launch_url);
        assert_eq!([Store::Gog, Store::Epic, Store::Local].map(|s| s.facts().cover_source), [CoverSource::Gog, CoverSource::AccountSync, CoverSource::None]);
        assert!(!Store::Itch.facts().has_launch_url && !Store::Xbox.facts().has_launch_url);
        assert!(!Store::Itch.facts().reports_lifetime_playtime && !Store::Local.facts().reports_lifetime_playtime);
        assert!(!Store::Ea.facts().reports_lifetime_playtime && !Store::Ea.facts().has_launch_url, "EA's totals become sessions, like PlayStation's");
        assert!(reports_lifetime_playtime("5") && reports_lifetime_playtime("gog:5") && reports_lifetime_playtime("epic:5") && !reports_lifetime_playtime("itch:5"));
        assert!(zero_means_unasked("gog:5") && zero_means_unasked("epic:a") && !zero_means_unasked("5") && !zero_means_unasked("xbox:5"));
        assert_ne!(Store::Itch.facts().color, Store::Xbox.facts().color);
        assert_eq!((color_for_name("Xbox"), color_for_name("Nope")), ("#857f9d", "#857f9d"));
    }
}
