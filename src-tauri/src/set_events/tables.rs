/// A table the person edits, read as rows: the first `keys` columns of the query are the row's key and
/// the rest are its value.
pub(super) struct Synced {
    pub(super) table: &'static str,
    pub(super) query: &'static str,
    pub(super) keys: usize,
}

/// Settings describe the device they are on, so only the switches in `moth_core::device_settings::SYNCED_TOGGLES` are read for the log; no multi-choice value is. Rows of the others are never recorded or applied, and the values already on a device stay as they are. The one kind of `settings_values` row that travels is a theme key (`licence:<id>`, `licences.rs`): it is the person's, not the device's.
pub(super) const SETTINGS: [Synced; 2] = [
    Synced { table: "settings_values", query: "SELECT uuid, key, value FROM settings_values WHERE substr(key, 1, 8) = 'licence:'", keys: 2 },
    Synced {
        table: "settings_toggles",
        query: "SELECT uuid, key, enabled FROM settings_toggles WHERE key IN ('goals_and_streaks', 'public_rewind_link', 'share_hours', 'share_top', 'share_type', 'share_genres', 'share_achievements', 'share_dropped', 'device_android', 'device_ios')",
        keys: 2,
    },
];

pub(super) const LISTS: [Synced; 40] = [
    Synced { table: "prefs_queue", query: "SELECT uuid, appid, position FROM prefs_queue", keys: 2 },
    Synced { table: "plan_pins", query: "SELECT uuid, appid, lane FROM plan_pins", keys: 2 },
    Synced { table: "plan_due", query: "SELECT uuid, appid, due FROM plan_due", keys: 2 },
    Synced { table: "plan_due_release", query: "SELECT uuid, appid, release_appid FROM plan_due_release", keys: 2 },
    Synced { table: "game_goals", query: "SELECT uuid, appid, body FROM game_goals", keys: 2 },
    Synced { table: "prefs_length_choice", query: "SELECT uuid, appid, length FROM prefs_length_choice", keys: 2 },
    Synced { table: "saved_views", query: "SELECT uuid, id, body FROM saved_views", keys: 2 },
    Synced { table: "plan_reminders", query: "SELECT uuid, day, appid FROM plan_reminders", keys: 2 },
    Synced { table: "shelves", query: "SELECT uuid, name, 1 FROM shelves", keys: 2 },
    Synced { table: "shelf_games", query: "SELECT s.uuid, s.name, g.appid, 1 FROM shelf_games g JOIN shelves s ON s.id = g.shelf_id", keys: 3 },
    Synced { table: "prefs_scalar", query: SCALAR_QUERY, keys: 2 },
    Synced { table: "prefs_endless", query: "SELECT uuid, appid, 1 FROM prefs_endless", keys: 2 },
    Synced { table: "prefs_wishlist", query: "SELECT uuid, appid, 1 FROM prefs_wishlist", keys: 2 },
    Synced { table: "prefs_wishlist_alerts", query: "SELECT uuid, appid, 1 FROM prefs_wishlist_alerts", keys: 2 },
    Synced { table: "prefs_wishlist_dismissed", query: "SELECT uuid, appid, 1 FROM prefs_wishlist_dismissed", keys: 2 },
    Synced { table: "prefs_wishlist_origin", query: "SELECT uuid, appid, origin FROM prefs_wishlist_origin", keys: 2 },
    Synced { table: "prefs_wishlist_added", query: "SELECT uuid, appid, added FROM prefs_wishlist_added", keys: 2 },
    Synced { table: "prefs_hidden", query: "SELECT uuid, appid, 1 FROM prefs_hidden", keys: 2 },
    Synced { table: "prefs_dismissed_gaps", query: "SELECT uuid, gap_key, 1 FROM prefs_dismissed_gaps", keys: 2 },
    Synced { table: "prefs_completed", query: "SELECT uuid, appid, completed_at FROM prefs_completed", keys: 2 },
    Synced { table: "prefs_finished_before_moth", query: "SELECT uuid, appid, 1 FROM prefs_finished_before_moth", keys: 2 },
    Synced { table: "prefs_dropped", query: "SELECT uuid, appid, dropped_at FROM prefs_dropped", keys: 2 },
    Synced { table: "prefs_set_aside", query: "SELECT uuid, appid, set_at FROM prefs_set_aside", keys: 2 },
    Synced { table: "prefs_ownership", query: "SELECT uuid, appid, kind FROM prefs_ownership", keys: 2 },
    Synced { table: "prefs_kind_choice", query: "SELECT uuid, appid, choice FROM prefs_kind_choice", keys: 2 },
    Synced { table: "prefs_hour_fixes", query: "SELECT uuid, appid, hours FROM prefs_hour_fixes", keys: 2 },
    Synced { table: "prefs_manual_times", query: "SELECT uuid, appid, hours FROM prefs_manual_times", keys: 2 },
    Synced { table: "prefs_worth_noting", query: "SELECT uuid, appid, kind, state FROM prefs_worth_noting", keys: 3 },
    Synced { table: "recon_ignored", query: "SELECT uuid, appid, store, store_minutes FROM recon_ignored", keys: 3 },
    Synced { table: "inbox_dismissed", query: "SELECT uuid, key, dismissed_at FROM inbox_dismissed", keys: 2 },
    Synced { table: "acquisition_decisions", query: "SELECT appid, verdict FROM acquisition_decisions", keys: 1 },
    Synced { table: "fill_hours_dismissed", query: "SELECT appid, 1 FROM fill_hours_dismissed", keys: 1 },
    Synced { table: "session_checks", query: "SELECT uuid, coalesce(event_id, start), answer FROM session_checks", keys: 2 },
    Synced { table: "ignored_processes", query: "SELECT key, 1 FROM ignored_processes", keys: 1 },
    Synced { table: "choice_rules", query: "SELECT kind, scope, choice FROM choice_rules", keys: 2 },
    Synced { table: "local_games", query: "SELECT appid, name FROM local_games WHERE appid NOT LIKE 'emu:%'", keys: 1 },
    Synced { table: "shared_games", query: "SELECT appid, name FROM shared_games", keys: 1 },
    Synced { table: "shared_minutes", query: "SELECT appid, minutes FROM shared_games WHERE minutes > 0", keys: 1 },
    Synced { table: "imported_hours", query: "SELECT uuid, appid, hours, source, imported_at FROM imported_hours", keys: 2 },
    Synced { table: "profile", query: PROFILE_QUERY, keys: 2 },
];

/// The local profile as three rows (`name`, `handle`, `avatar`), one `Set` each; the avatar row is the small synced copy of the picture (`avatar::synced_copy`), an empty string once it was removed.
const PROFILE_QUERY: &str = "SELECT uuid, 'name', display_name FROM profiles WHERE display_name IS NOT NULL \
    UNION ALL SELECT uuid, 'handle', handle FROM account WHERE handle IS NOT NULL \
    UNION ALL SELECT uuid, 'avatar', data FROM profile_avatar";

/// The scalar preferences, one synced row each (`prefs_scalar`, keyed by column name), so a device that changes one setting never carries the others along. The first four are never null; the last two are removed from the log when cleared.
pub(super) const SCALAR_COLUMNS: [&str; 8] = ["hours_per_week", "goal", "sort_order", "milestones_seen_at", "plan_slots", "tracking_since", "onboarding_done", "week_start"];
pub(super) const SCALAR_NULLABLE: [&str; 2] = ["milestones_seen_at", "tracking_since"];
pub(super) const SCALAR_NUMBERS: [&str; 3] = ["hours_per_week", "plan_slots", "onboarding_done"];
const SCALAR_QUERY: &str = "SELECT uuid, 'hours_per_week', hours_per_week FROM prefs \
    UNION ALL SELECT uuid, 'goal', goal FROM prefs \
    UNION ALL SELECT uuid, 'sort_order', sort_order FROM prefs \
    UNION ALL SELECT uuid, 'milestones_seen_at', milestones_seen_at FROM prefs WHERE milestones_seen_at IS NOT NULL \
    UNION ALL SELECT uuid, 'plan_slots', plan_slots FROM prefs \
    UNION ALL SELECT uuid, 'tracking_since', tracking_since FROM prefs WHERE tracking_since IS NOT NULL \
    UNION ALL SELECT uuid, 'onboarding_done', onboarding_done FROM prefs \
    UNION ALL SELECT uuid, 'week_start', week_start FROM prefs";

const NO_PROFILE: [&str; 7] = ["acquisition_decisions", "fill_hours_dismissed", "ignored_processes", "choice_rules", "local_games", "shared_games", "shared_minutes"];

pub(super) fn has_profile(table: &str) -> bool {
    !NO_PROFILE.contains(&table)
}

/// Whether this version writes a multi-column row as an object keyed by column. Off until every
/// device reads objects; a row that arrived with fields from a newer version is written back keyed so
/// those fields survive.
pub(super) const WRITE_KEYED: bool = false;

pub(super) const MAX_SHARED_MINUTES: i64 = 60 * 24 * 366 * 100;

fn spec_of(table: &str) -> Option<&'static Write> {
    WRITES.iter().chain(WRITES_UNPROFILED.iter()).find(|s| s.table == table)
}

pub(super) fn value_columns(table: &str) -> Vec<&'static str> {
    match table {
        "shelves" | "shelf_games" => Vec::new(),
        "session_checks" => vec!["answer"],
        _ => spec_of(table).map(|s| s.values.to_vec()).unwrap_or_default(),
    }
}

pub(super) fn synced_table(table: &str) -> Option<&'static Synced> {
    LISTS.iter().chain(SETTINGS.iter()).find(|t| t.table == table)
}

/// How a synced table is written back: its key columns (the profile id aside), its value columns, and a
/// column that wants a timestamp the log does not carry.
pub(super) struct Write {
    pub(super) table: &'static str,
    pub(super) keys: &'static [&'static str],
    pub(super) values: &'static [&'static str],
    pub(super) stamp: Option<&'static str>,
}

const fn w(table: &'static str, keys: &'static [&'static str], values: &'static [&'static str]) -> Write {
    Write { table, keys, values, stamp: None }
}

pub(super) const WRITES: [Write; 34] = [
    w("prefs_queue", &["appid"], &["position"]),
    w("plan_pins", &["appid"], &["lane"]),
    w("plan_due", &["appid"], &["due"]),
    w("plan_due_release", &["appid"], &["release_appid"]),
    w("game_goals", &["appid"], &["body"]),
    w("prefs_length_choice", &["appid"], &["length"]),
    w("saved_views", &["id"], &["body"]),
    w("plan_reminders", &["day"], &["appid"]),
    w("prefs", &[], &SCALAR_COLUMNS),
    w("prefs_scalar", &["column"], &["value"]),
    w("prefs_endless", &["appid"], &[]),
    w("prefs_wishlist", &["appid"], &[]),
    w("prefs_wishlist_alerts", &["appid"], &[]),
    w("prefs_wishlist_dismissed", &["appid"], &[]),
    w("prefs_wishlist_origin", &["appid"], &["origin"]),
    w("prefs_wishlist_added", &["appid"], &["added"]),
    w("prefs_hidden", &["appid"], &[]),
    w("prefs_dismissed_gaps", &["gap_key"], &[]),
    w("prefs_completed", &["appid"], &["completed_at"]),
    w("prefs_finished_before_moth", &["appid"], &[]),
    w("prefs_dropped", &["appid"], &["dropped_at"]),
    w("prefs_set_aside", &["appid"], &["set_at"]),
    w("prefs_ownership", &["appid"], &["kind"]),
    w("prefs_kind_choice", &["appid"], &["choice"]),
    w("prefs_hour_fixes", &["appid"], &["hours"]),
    w("prefs_manual_times", &["appid"], &["hours"]),
    w("prefs_worth_noting", &["appid", "kind"], &["state"]),
    w("recon_ignored", &["appid", "store"], &["store_minutes"]),
    w("inbox_dismissed", &["key"], &["dismissed_at"]),
    w("settings_values", &["key"], &["value"]),
    w("settings_toggles", &["key"], &["enabled"]),
    w("imported_hours", &["appid"], &["hours", "source", "imported_at"]),
    w("profile", &["field"], &["value"]),
    Write { table: "acquisition_decisions", keys: &["appid"], values: &["verdict"], stamp: Some("decided_at") },
];

pub(super) const WRITES_UNPROFILED: [Write; 6] = [
    Write { table: "fill_hours_dismissed", keys: &["appid"], values: &[], stamp: Some("dismissed_at") },
    Write { table: "ignored_processes", keys: &["key"], values: &[], stamp: Some("ignored_at") },
    Write { table: "choice_rules", keys: &["kind", "scope"], values: &["choice"], stamp: Some("decided_at") },
    Write { table: "local_games", keys: &["appid"], values: &["name"], stamp: None },
    Write { table: "shared_games", keys: &["appid"], values: &["name"], stamp: None },
    Write { table: "shared_minutes", keys: &["appid"], values: &["minutes"], stamp: None },
];

pub fn synced_table_name(table: &str) -> Option<&'static str> {
    synced_table(table).map(|t| t.table)
}
