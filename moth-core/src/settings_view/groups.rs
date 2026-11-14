use chrono::Datelike;
use serde::Serialize;

use crate::cover_view;
use crate::i18n::{tr, tr_with, Lang};
use crate::licence::Access;
use super::{head, on, SectionHead, SettingsInput, WEEKLY_GOAL_KEY, WEEK_START_KEY};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum RowKind {
    Switch,
    Segments,
    /// One card per choice, each with a small preview and its `hint`.
    Cards,
    /// A button showing the chosen option that opens the full list to pick from.
    List,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct OptionChoice {
    /// What the screen sends back with the row's key: "on"/"off" for switches.
    pub value: String,
    pub label: String,
    pub on: bool,
    /// The line under a card's name; only `cards` rows have one.
    pub hint: Option<String>,
    /// A paid theme's card state; `None` for every free choice.
    pub licence: Option<ThemeLicence>,
    /// The line about that state: "Ends on 22 Nov".
    pub status: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ThemeLicenceState {
    Owned,
    Locked,
    Ending,
    Expired,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ThemeLicence {
    pub state: ThemeLicenceState,
    /// ISO date the licence ends or ended; `None` when locked or owned for good.
    pub date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct OptionRow {
    pub key: String,
    pub label: String,
    pub sub: String,
    pub kind: RowKind,
    pub options: Vec<OptionChoice>,
    /// Said under rows that change nothing yet.
    pub inert_note: Option<String>,
    /// A problem with this row's real state, with the button that helps (`restart_watcher`).
    pub alert: Option<RowAlert>,
    /// The row wears the "This device only" chip: other devices keep their own setting.
    pub device_only: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RowAlert {
    pub text: String,
    /// The command the button runs; `None` for a note without one.
    pub action: Option<String>,
    pub action_label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct OptionGroup {
    /// The section id the Settings sidebar groups by (`tracking`, `display`, `week`, `notifications`, `privacy`).
    pub id: String,
    pub title: String,
    pub rows: Vec<OptionRow>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShareToggle {
    pub key: String,
    pub label: String,
    pub icon: String,
    pub on: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShareSection {
    pub head: SectionHead,
    pub toggles: Vec<ShareToggle>,
}

/// A row plus the sentence its change answers with (`{}` is the chosen option).
struct Built {
    row: OptionRow,
    toast: String,
}

fn switch(input: &SettingsInput, key: &str, label: &str, sub: &str) -> Built {
    let now = on(input, key);
    let lang = input.lang;
    let options = [("off", "Off", !now), ("on", "On", now)].map(|(v, l, o)| OptionChoice { value: v.into(), label: tr(lang, l), on: o, hint: None, licence: None, status: None }).to_vec();
    Built { row: OptionRow { key: key.into(), label: tr(lang, label), sub: tr(lang, sub), kind: RowKind::Switch, options, inert_note: None, alert: None, device_only: crate::device_settings::shows_device_chip(key) }, toast: tr_with(lang, "{} turned {}.", &[&tr(lang, label), "{}"]) }
}

fn detect_games(i: &SettingsInput) -> Built {
    let lang = i.lang;
    let mut b = switch(i, "detect_games", "Detect games automatically", "Records when a game from a connected store starts.");
    let d = crate::watcher_health::detecting(&i.watcher, on(i, "detect_games"));
    b.row.alert = d.reason.map(|text| RowAlert { text, action: d.restartable.then(|| "restart_watcher".to_string()), action_label: d.restartable.then(|| tr(lang, "Restart")) });
    b
}

fn segments(lang: Lang, key: &str, label: &str, sub: &str, current: &str, options: &[(&str, &str)], toast: &str) -> Built {
    let options = options.iter().map(|(v, l)| OptionChoice { value: (*v).into(), label: tr(lang, l), on: *v == current, hint: None, licence: None, status: None }).collect();
    Built { row: OptionRow { key: key.into(), label: tr(lang, label), sub: tr(lang, sub), kind: RowKind::Segments, options, inert_note: None, alert: None, device_only: crate::device_settings::shows_device_chip(key) }, toast: tr(lang, toast) }
}

fn cards(input: &SettingsInput, key: &str, label: &str, sub: &str, current: &str, options: &[(&str, &str, &str)], toast: &str) -> Built {
    let lang = input.lang;
    let options = options
        .iter()
        .map(|(v, l, h)| with_access(OptionChoice { value: (*v).into(), label: tr(lang, l), on: *v == current, hint: Some(tr(lang, h)), licence: None, status: None }, key, input))
        .filter(|o| !input.themes.store_rules || o.on || !matches!(o.licence.as_ref().map(|l| &l.state), Some(ThemeLicenceState::Locked | ThemeLicenceState::Expired)))
        .collect();
    Built { row: OptionRow { key: key.into(), label: tr(lang, label), sub: tr(lang, sub), kind: RowKind::Cards, options, inert_note: None, alert: None, device_only: crate::device_settings::shows_device_chip(key) }, toast: tr(lang, toast) }
}

/// Paid themes get a state from the licences; everything else stays as it was.
fn with_access(mut choice: OptionChoice, key: &str, input: &SettingsInput) -> OptionChoice {
    let themes = &input.themes;
    let lang = input.lang;
    let (true, Some(today)) = (key == "theme" && themes.paid.contains(&choice.value), themes.today) else { return choice };
    let (state, date, status) = match crate::licence::access(&themes.licences, &choice.value, today) {
        Access::Owned => (ThemeLicenceState::Owned, None, None),
        Access::Locked => (ThemeLicenceState::Locked, None, Some(tr(lang, "Locked"))),
        Access::Ending(d) => (ThemeLicenceState::Ending, Some(d), Some(tr_with(lang, "Ends on {}", &[&crate::i18n::day_label(lang, d, today.year())]))),
        Access::Expired(d) => (ThemeLicenceState::Expired, Some(d), Some(tr_with(lang, "Expired on {}. Renew to use it again", &[&crate::i18n::day_label(lang, d, today.year())]))),
    };
    choice.licence = Some(ThemeLicence { state, date: date.map(|d| d.to_string()) });
    choice.status = status;
    choice
}

fn value<'a>(input: &'a SettingsInput, key: &str, default: &'a str) -> &'a str {
    input.values.get(key).map_or(default, String::as_str)
}

fn goal_options(lang: Lang, hours: f64) -> Vec<(String, String)> {
    let current = hours.round().max(1.0) as u32;
    let mut all: Vec<u32> = vec![7, 10, 14, 20, 30];
    if !all.contains(&current) {
        all.push(current);
    }
    all.sort_unstable();
    all.into_iter().map(|h| (h.to_string(), tr_with(lang, "{}h", &[&h.to_string()]))).collect()
}

fn tracking(i: &SettingsInput) -> Vec<Built> {
    vec![
        detect_games(i),
        segments(i.lang, "idle_minutes", "Stop recording when idle", "No input for this long ends the session.", value(i, "idle_minutes", "45"), &[("15", "15 min"), ("30", "30 min"), ("45", "45 min"), ("60", "60 min")], "Idle stop set to {} minutes."),
        switch(i, "start_at_login", "Start Moth when you log in", "Opens in the tray, so the first game is recorded too."),
        switch(i, "track_other_accounts", "Also track games run by other accounts", "For a shared computer. Off, those games wait in Needs you if they're in your game folders."),
        switch(i, "allow_manual_sessions", "Allow manual sessions", "For console or handheld play Moth can't see."),
        switch(i, "auto_sync", "Refresh stores by itself", "Every few hours while Moth runs."),
        switch(i, "sync_achievements", "Show achievements", "Shows unlocked achievements from stores that share them."),
        switch(i, "check_store_hours", "Check store hours", "Compares Moth with each store and asks before adding what it missed."),
        switch(i, "card_housekeeping", "Folder and Uninstall on the game card", "Open a game's folder, or uninstall it through its launcher."),
    ]
}

fn language(i: &SettingsInput) -> Built {
    let lang = i.lang;
    let current = value(i, "language", "en");
    let device = OptionChoice { value: "auto".into(), label: tr(lang, "Same as this device"), on: current == "auto", hint: (current == "auto").then(|| lang.native_name().into()), licence: None, status: None };
    let options = std::iter::once(device).chain(Lang::ALL.iter().map(|l| OptionChoice { value: l.code().into(), label: l.native_name().into(), on: l.code() == current, hint: None, licence: None, status: None })).collect();
    Built { row: OptionRow { key: "language".into(), label: tr(lang, "Language"), sub: tr(lang, "Menus, dates and numbers. Game names stay as the stores spell them."), kind: RowKind::List, options, inert_note: None, alert: None, device_only: crate::device_settings::shows_device_chip("language") }, toast: tr(lang, "Language set to {}.") }
}

fn display(i: &SettingsInput) -> Vec<Built> {
    vec![
        language(i),
        cards(i, "theme", "Theme", "Changes the colours of the whole app. Every colour keeps its meaning.", value(i, "theme", "night"), &[("night", "Night", "The default: violet night and an amber lamp"), ("void", "Void", "The lamp is out: black space, silver starlight and one red light for what's live. Saves battery on OLED phones and TVs"), ("arctic", "Arctic", "The lamp is frozen in: white ice, cobalt and aurora light, and frost that grows over the game you're playing"), ("sweetheart", "Sweetheart", "Sugar and hearts: blush pink, raspberry light, and glitter that glazes the game you're playing"), ("christmas", "Christmas", "Christmas Eve: pine green, cranberry and gold, and fairy lights strung round the game you're playing")], "Theme set to {}."),
        segments(i.lang, "screen", "Screen", "Auto uses the TV layout on consoles and smart TVs.", value(i, "screen", "auto"), &[("auto", "Auto"), ("desktop", "Desktop"), ("tv", "TV")], "Screen set to {}."),
        segments(i.lang, "text_scale", "Text size", "Makes text and controls larger.", value(i, "text_scale", "1"), &[("1", "Default"), ("1.12", "Large"), ("1.25", "Larger")], "Text size set to {}."),
        switch(i, "high_contrast", "High contrast", "Brighter grey text and stronger dividers."),
        segments(i.lang, "effects", "Effects", "Glows, particles and moving light. Auto lowers them when Moth runs slowly or a Deck is on battery.", value(i, "effects", "auto"), &[("auto", "Auto"), ("full", "Full"), ("balanced", "Balanced"), ("lite", "Lite")], "Effects set to {}."),
        segments(i.lang, "button_prompts", "Button prompts", "Auto follows the connected controller.", value(i, "button_prompts", "auto"), &[("auto", "Auto"), ("xbox", "Xbox"), ("playstation", "PlayStation"), ("deck", "Steam Deck"), ("switch", "Switch")], "Button prompts set to {}."),
    ]
}

fn week(i: &SettingsInput) -> Vec<Built> {
    let goals = goal_options(i.lang, i.hours_per_week);
    let options: Vec<(&str, &str)> = goals.iter().map(|(v, l)| (v.as_str(), l.as_str())).collect();
    let current = (i.hours_per_week.round().max(1.0) as u32).to_string();
    vec![
        segments(i.lang, WEEK_START_KEY, "Week starts on", "Affects Tonight and your Year.", &i.week_start, &[("monday", "Monday"), ("sunday", "Sunday")], "Week starts on {}."),
        segments(i.lang, WEEKLY_GOAL_KEY, "Weekly goal", "Used to estimate finish dates.", &current, &options, "Weekly goal set to {}."),
        switch(i, "goals_and_streaks", "Goals and streaks", "Shows a weekly target and night streaks."),
    ]
}

fn notifications(i: &SettingsInput) -> Vec<Built> {
    vec![
        switch(i, "notify_release_alerts", "Release alerts", "A note the day before a game you're watching comes out."),
        switch(i, crate::times_up::TOGGLE_KEY, "Time's up", "One quiet note once you've played the time you picked on Tonight."),
        switch(i, "notify_recording", "Recording note", "On a phone, a quiet line while Moth is recording a game, here or on a paired device."),
        switch(i, "notify_sunday_recap", "Sunday recap", "A short look back at your week, on Sunday evening."),
        switch(i, "notify_free_nights", "Free-night reminders", "On a night you asked about, a nudge at the time you usually start."),
        switch(i, "notify_store_mismatches", "Store mismatches", "When a store reports hours Moth didn't record."),
    ]
}

fn privacy(i: &SettingsInput) -> Vec<Built> {
    vec![
        switch(i, "offer_crash_reports", "Offer to report crashes", "After a crash, Moth offers a report. Nothing leaves unless you send it."),
        switch(i, "auto_reports", "Send problem reports automatically", "Crashes, repairs and sync problems, at most once a day per problem."),
        switch(i, cover_view::LOOKUP_KEY, cover_view::LOOKUP_TITLE, cover_view::LOOKUP_DESCRIPTION),
        switch(i, "public_rewind_link", "Public Rewind link", "Anyone with your link can see the card you chose to share."),
    ]
}

fn appearance(i: &SettingsInput) -> Vec<Built> {
    vec![
        switch(i, "reduce_motion", "Reduce motion", "Softens transitions and stops drifting glows."),
        switch(i, "show_covers", "Show game covers", "Turn off for a text-only, faster Library."),
        switch(i, "lit_by_play", "Lit by play", "Covers brighten with play and dim when a game goes quiet."),
    ]
}

/// Display and Appearance are one section since Settings shows one group at a time (Phase 12e).
fn all(i: &SettingsInput) -> Vec<(&'static str, String, Vec<Built>)> {
    let lang = i.lang;
    let display_rows = display(i).into_iter().chain(appearance(i)).collect();
    vec![("tracking", tr(lang, "Tracking"), tracking(i)), ("display", tr(lang, "Display"), display_rows), ("week", tr(lang, "Your week"), week(i)), ("notifications", tr(lang, "Notifications"), notifications(i)), ("privacy", tr(lang, "Privacy"), privacy(i))]
}

pub(super) fn groups(i: &SettingsInput) -> Vec<OptionGroup> {
    all(i).into_iter().map(|(id, title, rows)| OptionGroup { id: id.into(), title, rows: rows.into_iter().map(|b| b.row).collect() }).collect()
}

pub(super) fn change_toast(i: &SettingsInput, key: &str) -> String {
    let found = all(i).into_iter().flat_map(|(_, _, rows)| rows).find(|b| b.row.key == key);
    let Some(built) = found else { return tr(i.lang, "Saved.") };
    let chosen = built.row.options.iter().find(|c| c.on).map_or("", |c| c.label.as_str());
    let chosen = if built.row.kind == RowKind::Switch { chosen.to_lowercase() } else { chosen.to_string() };
    let chosen = if built.row.key == "idle_minutes" { chosen.trim_end_matches(" min").to_string() } else { chosen };
    built.toast.replace("{}", &chosen)
}

const SHARES: [(&str, &str, &str); 6] = [
    ("share_hours", "Hours played", "clock"),
    ("share_top", "Top games", "trophy"),
    ("share_type", "Your type", "sparkle"),
    ("share_genres", "Genres", "chart-bar"),
    ("share_achievements", "Achievements", "trophy"),
    ("share_dropped", "Games set aside", "moon"),
];

pub(super) fn share(i: &SettingsInput) -> ShareSection {
    let lang = i.lang;
    ShareSection {
        head: head(lang, "share", "Shared in your Rewind", "What your Rewind link or image shows. Nothing else leaves this device."),
        toggles: SHARES.iter().map(|(key, label, icon)| ShareToggle { key: (*key).into(), label: tr(lang, label), icon: (*icon).into(), on: on(i, key) }).collect(),
    }
}
