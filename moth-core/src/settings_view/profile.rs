use serde::Serialize;

use super::{head, SectionHead, SettingsInput};
use crate::i18n::{tr, Lang};

/// The local profile as stored.
#[derive(Debug, Clone, Default)]
pub struct ProfileIn {
    /// `profiles.display_name`, the one name.
    pub name: Option<String>,
    /// Address of the profile picture, when there is one.
    pub avatar_url: Option<String>,
    pub handle: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct NameField {
    pub label: String,
    pub value: String,
    pub placeholder: String,
    pub hint: String,
    pub save_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HandleField {
    pub label: String,
    /// The saved handle without the "@".
    pub value: String,
    pub placeholder: String,
    pub hint: String,
    pub save_label: String,
    pub min: u32,
    pub max: u32,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProfileSection {
    pub head: SectionHead,
    pub initial: String,
    /// The profile picture's address; none shows the initial.
    pub avatar_url: Option<String>,
    /// "@mira.plays"; none until a handle is set.
    pub handle: Option<String>,
    pub name: NameField,
    pub handle_field: HandleField,
    pub menu: ProfileMenu,
}

/// One line of the avatar menu. `mobile_only` items appear only on the phone layout.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct MenuItem {
    /// `search`, `year`, `rewinds`, `public_page`, `settings` or `support`.
    pub id: String,
    pub label: String,
    pub icon: String,
    pub mobile_only: bool,
}

/// The avatar menu: who is shown at the top, then its entries.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ProfileMenu {
    pub aria_label: String,
    pub who: String,
    pub sub: String,
    pub items: Vec<MenuItem>,
}

fn menu(lang: Lang, a: &ProfileIn, name: &str) -> ProfileMenu {
    let item = |id: &str, label: &str, icon: &str, mobile_only: bool| MenuItem { id: id.into(), label: tr(lang, label), icon: icon.into(), mobile_only };
    let handle = a.handle.as_ref().map(|h| format!("@{h}"));
    ProfileMenu {
        aria_label: tr(lang, "Your profile"),
        who: if name.is_empty() { tr(lang, "You") } else { name.to_string() },
        sub: handle.unwrap_or_else(|| tr(lang, "Your backlog stays on this device")),
        items: vec![
            item("search", "Search", "magnifying-glass", true),
            item("year", "Your year", "chart-line-up", false),
            item("rewinds", "Your Rewinds", "film-reel", false),
            item("public_page", "Public page", "globe-simple", false),
            item("settings", "Settings", "gear-six", false),
        ]
        .into_iter()
        .chain(crate::support::available().then(|| item("support", "Support Moth", "heart", false)))
        .collect(),
    }
}

pub(super) fn section(input: &SettingsInput) -> ProfileSection {
    let lang = input.lang;
    let a = &input.profile;
    let name = a.name.clone().unwrap_or_default();
    let initial = name.chars().next().map_or_else(|| "M".to_string(), |c| c.to_uppercase().to_string());
    ProfileSection {
        head: head(lang, "profile", "Profile", "Stays on your devices."),
        initial,
        avatar_url: a.avatar_url.clone(),
        handle: a.handle.as_ref().map(|h| format!("@{h}")),
        name: NameField { label: tr(lang, "Display name"), value: name.clone(), placeholder: tr(lang, "You"), hint: tr(lang, "Shown on your Rewind card."), save_label: tr(lang, "Save") },
        handle_field: HandleField {
            label: tr(lang, "Handle"),
            value: a.handle.clone().unwrap_or_default(),
            placeholder: tr(lang, "your.handle"),
            hint: crate::profile::handle_hint(lang),
            save_label: tr(lang, "Save"),
            min: crate::profile::HANDLE_MIN as u32,
            max: crate::profile::HANDLE_MAX as u32,
        },
        menu: menu(lang, a, &name),
    }
}
