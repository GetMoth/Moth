//! The Settings sidebar (Phase 12e): the groups the page shows one at a time, which sections each
//! holds, and which ones need a look. The screen renders the sections a group names, in order.

use serde::Serialize;

use crate::i18n::{tr, Lang};

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct NavGroup {
    pub id: String,
    pub title: String,
    pub icon: String,
    /// Section ids shown together, in order.
    pub sections: Vec<String>,
    /// Something in the group needs the person, said in a few words: a store sync failed or is stale,
    /// recording is down, notifications are blocked.
    pub alert: Option<String>,
}

/// Which group needs a look, as the builder found it.
#[derive(Debug, Clone, Copy, Default)]
pub struct NavAlerts {
    pub stores: bool,
    pub tracking: bool,
    pub notifications: bool,
}

/// The 2026-12-02 redesign (Nenad): eight short pages. `guides` and `game_sources` are sections the screen draws itself.
const GROUPS: [(&str, &str, &str, &[&str]); 8] = [
    ("profile", "Profile", "user-circle", &["profile", "devices"]),
    ("stores", "Stores", "storefront", &["stores", "store_refresh"]),
    ("tracking", "Recording", "record", &["tracking", "game_sources"]),
    ("look", "Look", "palette", &["look", "library", "tv"]),
    ("plan", "Plan & alerts", "bell", &["week", "notifications"]),
    ("prices", "Prices & covers", "tag", &["prices", "covers"]),
    ("privacy", "Privacy & data", "lock-simple", &["privacy", "share", "data", "keeps"]),
    ("help", "Help & about", "question", &["guides", "help", "about"]),
];

pub fn nav(lang: Lang, alerts: NavAlerts) -> Vec<NavGroup> {
    GROUPS
        .iter()
        .map(|(id, title, icon, sections)| NavGroup {
            id: (*id).into(),
            title: tr(lang, title),
            icon: (*icon).into(),
            sections: sections.iter().map(|s| (*s).to_string()).collect(),
            alert: match *id {
                "stores" if alerts.stores => Some(tr(lang, "A store needs attention")),
                "tracking" if alerts.tracking => Some(tr(lang, "Recording isn't running")),
                "plan" if alerts.notifications => Some(tr(lang, "Notifications are blocked")),
                _ => None,
            },
        })
        .collect()
}

/// The group that holds a section, for links that open Settings at one (`share` → `privacy`).
pub fn group_of(section: &str) -> Option<&'static str> {
    GROUPS.iter().find(|(_, _, _, sections)| sections.contains(&section)).map(|(id, ..)| *id)
}
