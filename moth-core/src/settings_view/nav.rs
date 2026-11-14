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

const GROUPS: [(&str, &str, &str, &[&str]); 9] = [
    ("profile", "Profile", "user-circle", &["profile"]),
    ("stores", "Stores", "storefront", &["stores"]),
    ("devices", "Devices", "devices", &["devices"]),
    ("tracking", "Tracking", "record", &["tracking"]),
    ("display", "Display", "monitor", &["display", "week"]),
    ("notifications", "Notifications", "bell", &["notifications"]),
    ("privacy", "Privacy", "lock-simple", &["privacy", "share"]),
    ("data", "Your data", "database", &["data", "keeps"]),
    ("help", "Help & about", "question", &["help", "about"]),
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
                "stores" if alerts.stores => Some(tr(lang, "A store needs a look")),
                "tracking" if alerts.tracking => Some(tr(lang, "Recording isn't running")),
                "notifications" if alerts.notifications => Some(tr(lang, "Notifications are blocked")),
                _ => None,
            },
        })
        .collect()
}

/// The group that holds a section, for links that open Settings at one (`share` → `privacy`).
pub fn group_of(section: &str) -> Option<&'static str> {
    GROUPS.iter().find(|(_, _, _, sections)| sections.contains(&section)).map(|(id, ..)| *id)
}
