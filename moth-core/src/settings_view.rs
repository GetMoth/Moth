//! The Settings screen (v20 §8.6): every section, label and line of copy, plus
//! the toast each change answers with. Plain data in, plain data out; the
//! caller loads stores, switches, prefs and the profile and applies changes.
//! Rows are keyed by the storage key they write, and every choice carries its
//! own value text, so the screen sends `(key, value)` and nothing else.

mod about;
mod profile;
mod data;
mod devices;
mod groups;
mod help;
mod nav;
mod stores;
#[cfg(test)]
mod stores_tests;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

/// Every theme the app ships, free and paid, in the order Settings › Look lists them; each has a card in `app/src/themes/cards`.
pub const THEME_IDS: &[&str] = &["night", "void", "arctic", "sweetheart", "christmas", "coffee", "paper", "cassette", "polar", "crt", "reef"];

use serde::Serialize;

use crate::i18n::{tr, tr_with, Lang};
use crate::permission::PermissionState;

pub use about::{AboutIn, AboutLink, AboutRow, AboutSection, UpdateKind, UpdateStatus, decide as decide_update, ROLLBACK_COMMAND, UPDATE_COMMAND};
pub use profile::{HandleField, MenuItem, NameField, ProfileIn, ProfileMenu, ProfileSection};
pub use data::{DataLink, DataRow, ImportChoice, ImportHelp, DataSection, DeleteBlock, DeleteDialog, KeepRow, KeepsSection};
pub use devices::{ClockHint, DeviceEntry, DevicesIn, DevicesSection, DevicesStatus, PeerIn};
pub use help::{HelpRow, HelpSection};
pub use nav::{group_of, NavAlerts, NavGroup};
pub use groups::{OptionChoice, OptionGroup, OptionRow, RowKind, ShareSection, ShareToggle, ThemeLicence, ThemeLicenceState};
pub use stores::{disconnect_toast, ByHandLine, ConnectFlow, Health, KeyField, ProfileNameField, StoreAction, StoreActionKind, StoreIn, StoreRow, StoresSection, SyncStatus, TURNED_OFF};

pub const WEEKLY_GOAL_KEY: &str = "weekly_goal";
pub const WEEK_START_KEY: &str = "week_start";

/// The one tone vocabulary (`plain`, `good`, `late`), shared with the game card, so the generated
/// `Tone` binding is a single type and every value Rust emits is one the screen styles.
pub use crate::game_card::Tone;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SectionHead {
    pub id: String,
    pub title: String,
    pub description: String,
}

pub(crate) fn head(lang: Lang, id: &str, title: &str, description: &str) -> SectionHead {
    SectionHead { id: id.into(), title: tr(lang, title), description: tr(lang, description) }
}

/// What the shell reads at startup and after a change: the Settings that restyle the whole app.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DisplayPrefs {
    pub reduce_motion: bool,
    /// `auto`, `desktop` or `tv`.
    pub screen: String,
    /// `night` or `void`: the colours of the ground and the greys.
    pub theme: String,
    /// 1, 1.12 or 1.25.
    pub text_scale: f64,
    pub high_contrast: bool,
    pub show_covers: bool,
    pub lit_by_play: bool,
    /// `auto`, `full`, `balanced` or `lite`: how much glow, particles and motion the effects use.
    /// Auto lets the app step down by itself on a slow machine (Phase 12f).
    pub effects: String,
    /// `auto`, `xbox`, `playstation`, `deck` or `switch`: which button glyphs the controller prompts show.
    pub button_prompts: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Banner {
    pub title: String,
    pub sub: String,
    pub cta: String,
}

#[derive(Debug, Clone)]
pub struct SettingsInput {
    pub lang: Lang,
    pub toggles: HashMap<String, bool>,
    pub values: HashMap<String, String>,
    pub hours_per_week: f64,
    pub week_start: String,
    /// The stores with a connector (Steam, GOG, Epic, hand-registered local games), by id.
    pub stores: Vec<StoreIn>,
    /// Distinct games whose store hours differ from Moth's, not yet answered.
    pub differing_games: u32,
    pub profile: ProfileIn,
    pub permission: PermissionState,
    pub session_count: u32,
    pub game_count: u32,
    pub about: AboutIn,
    /// The session watcher's state; the Detect games row says so when recording is down.
    pub watcher: crate::watcher_health::WatcherHealth,
    /// Kinds of problem recorded in the last 30 days (`logs/problems.json`).
    pub problems_recent: u32,
    /// This computer has no keyring (no Secret Service on Linux), so sign-ins sit in an owner-only file.
    pub keychain_missing: bool,
    pub devices: DevicesIn,
    pub themes: ThemeAccessIn,
}

/// The licences this device holds. Every theme card but the free ones (`licence::FREE_THEMES`) is paid and gets its state from
/// them; with no `today` every card stays plain.
#[derive(Debug, Clone, Default)]
pub struct ThemeAccessIn {
    pub licences: Vec<crate::licence::Licence>,
    pub today: Option<chrono::NaiveDate>,
    /// A store's rules apply (Android): paid themes the held keys do not cover are left out, not shown locked.
    pub store_rules: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SettingsView {
    pub title: String,
    /// The sidebar: groups shown one at a time.
    pub nav: Vec<NavGroup>,
    pub subtitle: String,
    /// Shown while notification permission is denied.
    pub banner: Option<Banner>,
    pub stores: StoresSection,
    pub devices: DevicesSection,
    pub groups: Vec<OptionGroup>,
    pub share: ShareSection,
    pub profile: ProfileSection,
    pub data: DataSection,
    pub keeps: KeepsSection,
    pub help: HelpSection,
    pub about: AboutSection,
    pub display: DisplayPrefs,
    /// Set by `for_phone`: the rows that only act on a computer are gone and this line says where they are.
    pub phone: bool,
    pub computer_note: Option<String>,
}

/// Rows that only act on a computer: the PC's game watcher, starting at login, files on disk, and the TV and controller layout.
pub const COMPUTER_ONLY: [&str; 7] = ["detect_games", "track_other_accounts", "start_at_login", "idle_minutes", "card_housekeeping", "screen", "button_prompts"];

/// The phone's Settings: the same view without the computer-only rows and Help's keyboard shortcuts, plus a line that they live on the computer.
pub fn for_phone(lang: Lang, mut view: SettingsView) -> SettingsView {
    // Screen stays while it is not on Auto, so a phone once set to the TV layout can be set back.
    let kept = |r: &OptionRow| !COMPUTER_ONLY.contains(&r.key.as_str()) || (r.key == "screen" && r.options.iter().any(|o| o.on && o.value != "auto"));
    for g in &mut view.groups {
        g.rows.retain(kept);
    }
    let tracking_alert = view.groups.iter().flat_map(|g| &g.rows).any(|r| r.alert.as_ref().is_some_and(|a| a.action.is_some()));
    for n in &mut view.nav {
        if n.id == "tracking" && !tracking_alert {
            n.alert = None;
        }
    }
    view.stores.paste_code_only();
    view.help.rows.retain(|r| r.id != "shortcuts");
    view.data.without_linux_imports();
    view.phone = true;
    let screen_kept = view.groups.iter().flat_map(|g| &g.rows).any(|r| r.key == "screen");
    let tail = tr(lang, if screen_kept { "files on disk and controller prompts" } else { "files on disk, TV layout and controller prompts" });
    view.computer_note = Some(tr_with(lang, "More settings on your computer: recording, start at login, {}.", &[&tail]));
    view
}

fn on(input: &SettingsInput, key: &str) -> bool {
    input.toggles.get(key).copied().unwrap_or(false)
}

pub fn display_prefs(toggles: &HashMap<String, bool>, values: &HashMap<String, String>) -> DisplayPrefs {
    let t = |k: &str, d: bool| toggles.get(k).copied().unwrap_or(d);
    DisplayPrefs {
        reduce_motion: t("reduce_motion", false),
        screen: values.get("screen").cloned().unwrap_or_else(|| "auto".into()),
        theme: values.get("theme").cloned().unwrap_or_else(|| "night".into()),
        text_scale: values.get("text_scale").and_then(|v| v.parse().ok()).unwrap_or(1.0),
        high_contrast: t("high_contrast", false),
        show_covers: t("show_covers", true),
        lit_by_play: t("lit_by_play", true),
        effects: values.get("effects").cloned().unwrap_or_else(|| "auto".into()),
        button_prompts: values.get("button_prompts").cloned().unwrap_or_else(|| "auto".into()),
    }
}

pub fn build(input: &SettingsInput) -> SettingsView {
    let lang = input.lang;
    let stores = stores::stores(input);
    let groups = groups::groups(input);
    let denied = input.permission == PermissionState::Denied;
    let alerts = NavAlerts {
        stores: !stores.status.ok || stores.rows.iter().any(|r| r.health.as_ref().is_some_and(|h| h.tone == Tone::Late)),
        tracking: groups.iter().flat_map(|g| &g.rows).any(|r| r.alert.as_ref().is_some_and(|a| a.action.is_some())),
        notifications: denied,
    };
    SettingsView {
        title: tr(lang, "Settings"),
        nav: nav::nav(lang, alerts),
        subtitle: tr(lang, "Changes save automatically."),
        banner: denied.then(|| Banner {
            title: tr(lang, "Notifications are off for Moth"),
            sub: tr(lang, "Release alerts and play reminders can't reach you until you allow them."),
            cta: tr(lang, "Allow notifications"),
        }),
        stores,
        devices: devices::devices(lang, &input.devices),
        groups,
        share: groups::share(input),
        profile: profile::section(input),
        data: data::data(input),
        keeps: data::keeps(lang),
        help: help::help(lang, input.problems_recent, input.keychain_missing),
        about: about::about(lang, &input.about),
        display: display_prefs(&input.toggles, &input.values),
        phone: false,
        computer_note: None,
    }
}

/// The toast for a change, built from the view after it was applied.
pub fn change_toast(input: &SettingsInput, key: &str) -> String {
    groups::change_toast(input, key)
}

/// A value for `weekly_goal`: whole hours the stepper and segments allow.
pub fn parse_weekly_goal(lang: Lang, value: &str) -> Result<f64, String> {
    let hours: u32 = value.trim().parse().map_err(|_| tr(lang, "Hours a week must be a whole number."))?;
    if !(crate::onboarding::GOAL_MIN..=crate::onboarding::GOAL_MAX).contains(&hours) {
        return Err(tr_with(lang, "Hours a week must be {} to {}.", &[&crate::onboarding::GOAL_MIN.to_string(), &crate::onboarding::GOAL_MAX.to_string()]));
    }
    Ok(f64::from(hours))
}

pub fn parse_week_start(lang: Lang, value: &str) -> Result<&'static str, String> {
    match value {
        "monday" => Ok("monday"),
        "sunday" => Ok("sunday"),
        _ => Err(tr(lang, "The week starts on Monday or Sunday.")),
    }
}
