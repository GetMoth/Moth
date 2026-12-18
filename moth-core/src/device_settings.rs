//! Which Settings stay on the device that set them. Only games, data and the library's own plan sync;
//! a setting that describes this device's screen, behaviour, hardware, notifications or connections
//! does not. The split is one rule: a switch describing the person's library, plan or what they share
//! about it syncs; anything describing this device does not. Every multi-choice setting is local. The
//! synced list is the allow-list, so a setting added later stays on its device until it is named here.
//! Rationale in src-tauri/README.md, "Settings stay on the device".

use crate::events::sets::PREF_PREFIX;

/// Switches that travel between devices: they belong to the person's plan, the devices they play on and what their public card shows.
pub const SYNCED_TOGGLES: [&str; 10] = ["goals_and_streaks", "public_rewind_link", "share_hours", "share_top", "share_type", "share_genres", "share_achievements", "share_dropped", "device_android", "device_ios"];

/// Everything else: display, behaviour, hardware, notifications, connections.
pub const DEVICE_TOGGLES: [&str; 30] = [
    "detect_games",
    "track_other_accounts",
    "auto_reports",
    "start_at_login",
    "auto_sync",
    "allow_manual_sessions",
    "sync_achievements",
    "check_store_hours",
    "card_housekeeping",
    "backup_saves",
    "check_for_updates",
    "experimental_connectors",
    "connector_off_gog",
    "connector_off_epic",
    "connector_off_playstation",
    "connector_off_nintendo",
    "connector_off_xboxlive",
    "connector_off_ea",
    "high_contrast",
    "notify_release_alerts",
    "notify_free_nights",
    "notify_store_mismatches",
    "notify_times_up",
    "notify_recording",
    "notify_other_devices",
    "offer_crash_reports",
    "lit_by_play",
    "show_covers",
    "art_lookup",
    "reduce_motion",
];

/// Multi-choice settings that stay on this device: screen, theme, text size, effects, button prompts, idle time, the system's notification answer, the country prices are asked for.
pub const DEVICE_VALUES: [&str; 9] = ["idle_minutes", "screen", "theme", "text_scale", "effects", "button_prompts", "notif_permission", "language", "prices_country"];

/// `settings_values` rows that belong to the person rather than one device and travel through device sync.
pub const SYNCED_VALUES: [&str; 1] = ["star_nudge"];

/// The settings whose rows wear the "This device only" chip in Settings (v22 request 10). A subset of the device-local
/// ones: the chip marks what a person would expect to follow them to another device and does not. The screen never
/// keeps its own list; the builder reads this one.
pub const CHIP_KEYS: [&str; 13] = [
    "screen",
    "theme",
    "text_scale",
    "effects",
    "button_prompts",
    "reduce_motion",
    "start_at_login",
    "idle_minutes",
    "detect_games",
    "notif_permission",
    "auto_reports",
    "check_for_updates",
    "language",
];

/// Whether the row for this setting carries the chip.
pub fn shows_device_chip(key: &str) -> bool {
    CHIP_KEYS.contains(&key)
}

/// The device-local switch that turns one unofficial connector off, or none for a store with an official API.
pub fn connector_off_key(store: &str) -> Option<&'static str> {
    match store {
        "gog" => Some("connector_off_gog"),
        "epic" => Some("connector_off_epic"),
        "playstation" => Some("connector_off_playstation"),
        "nintendo" => Some("connector_off_nintendo"),
        "xboxlive" => Some("connector_off_xboxlive"),
        "ea" => Some("connector_off_ea"),
        _ => None,
    }
}

pub fn is_synced_toggle(key: &str) -> bool {
    SYNCED_TOGGLES.contains(&key)
}

/// The `settings_values` rows that hold theme keys, one per licence id (`licence:<id>`, the token as the value).
/// They are the person's, not the device's, so they travel to paired devices (THEMES_SPEC decision 3).
pub const LICENCE_KEY_PREFIX: &str = "licence:";

/// Whether a `settings_values` row travels: theme keys and `SYNCED_VALUES` do; every other multi-choice setting is this device's.
pub fn is_synced_value(name: &str) -> bool {
    name.starts_with(LICENCE_KEY_PREFIX) || SYNCED_VALUES.contains(&name)
}

/// Whether the log key (`pref:<table>:<profile>\u{1f}<name>` or without the profile) names a setting that never leaves its device.
pub fn is_device_only_key(key: &str) -> bool {
    let Some((table, rest)) = key.strip_prefix(PREF_PREFIX).and_then(|r| r.split_once(':')) else {
        return false;
    };
    let name = rest.rsplit(crate::events::sets::KEY_SEPARATOR).next().unwrap_or(rest);
    match table {
        "settings_values" => !is_synced_value(name),
        "settings_toggles" => !is_synced_toggle(name),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_key_is_device_only_by_table_and_name_never_by_an_ending() {
        assert!(is_device_only_key("pref:settings_values:screen"));
        assert!(is_device_only_key("pref:settings_values:u1\u{1f}text_scale"));
        assert!(is_device_only_key("pref:settings_toggles:detect_games"));
        assert!(is_device_only_key("pref:settings_toggles:some_future_switch"));
        assert!(!is_device_only_key("pref:settings_toggles:share_hours"));
        assert!(!is_device_only_key("pref:settings_toggles:u1\u{1f}goals_and_streaks"));
        assert!(!is_device_only_key("pref:prefs_ownership:local:screen"));
        assert!(!is_device_only_key("pref:prefs_queue:u1\u{1f}local:detect_games"));
        assert!(!is_device_only_key("game_identity:x"));
    }

    #[test]
    fn theme_keys_and_star_nudge_are_the_only_values_that_travel() {
        assert!(!is_device_only_key("pref:settings_values:licence:M-1"));
        assert!(!is_device_only_key("pref:settings_values:u1\u{1f}licence:R-abcd1234-2"));
        assert!(!is_device_only_key("pref:settings_values:star_nudge"));
        assert!(!is_device_only_key("pref:settings_values:u1\u{1f}star_nudge"));
        assert!(is_device_only_key("pref:settings_values:licences"), "the old one-row store stays put");
        assert!(is_device_only_key("pref:settings_values:Licence:M-1"));
        assert!(DEVICE_VALUES.iter().all(|v| !is_synced_value(v)));
    }

    #[test]
    fn every_chipped_setting_is_really_device_local() {
        for key in CHIP_KEYS {
            assert!(DEVICE_TOGGLES.contains(&key) || DEVICE_VALUES.contains(&key), "{key}");
            assert!(!is_synced_toggle(key), "{key}");
        }
        assert!(shows_device_chip("screen"));
        assert!(!shows_device_chip("goals_and_streaks"));
        assert!(!shows_device_chip("share_hours"));
    }

    #[test]
    fn no_switch_is_on_both_lists() {
        for key in SYNCED_TOGGLES {
            assert!(!DEVICE_TOGGLES.contains(&key), "{key}");
        }
    }
}
