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

/// A row plus the sentence its change answers with (`{}`, where there is one, is the chosen option).
struct Built {
    row: OptionRow,
    toast: String,
}

fn switch(input: &SettingsInput, key: &str, label: &str, sub: &str) -> Built {
    let now = on(input, key);
    let lang = input.lang;
    let options = [("off", "Off", !now), ("on", "On", now)].map(|(v, l, o)| OptionChoice { value: v.into(), label: tr(lang, l), on: o, hint: None, licence: None, status: None }).to_vec();
    Built { row: OptionRow { key: key.into(), label: tr(lang, label), sub: tr(lang, sub), kind: RowKind::Switch, options, inert_note: None, alert: None, device_only: crate::device_settings::shows_device_chip(key) }, toast: tr_with(lang, if now { "{} turned on." } else { "{} turned off." }, &[&tr(lang, label)]) }
}

/// A switch whose row reads as the event ("A followed game comes out") while its toast keeps the setting's name ("Release alerts turned on.").
fn named_switch(input: &SettingsInput, key: &str, label: &str, name: &str) -> Built {
    let mut b = switch(input, key, label, "");
    let now = on(input, key);
    b.toast = tr_with(input.lang, if now { "{} turned on." } else { "{} turned off." }, &[&tr(input.lang, name)]);
    b
}

fn detect_games(i: &SettingsInput) -> Built {
    let lang = i.lang;
    let mut b = switch(i, "detect_games", "Detect games automatically", "Records when a game from a connected store starts.");
    let d = crate::watcher_health::detecting(lang, &i.watcher, on(i, "detect_games"));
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

/// Paid themes (every theme card but the free ones) get a state from the licences; everything else stays as it was.
fn with_access(mut choice: OptionChoice, key: &str, input: &SettingsInput) -> OptionChoice {
    let themes = &input.themes;
    let lang = input.lang;
    let (true, Some(today)) = (key == "theme" && crate::licence::is_paid(&choice.value), themes.today) else { return choice };
    let (state, date, status) = match crate::licence::access(&themes.licences, &choice.value, today) {
        Access::Owned => (ThemeLicenceState::Owned, None, None),
        Access::Locked => (ThemeLicenceState::Locked, None, Some(tr(lang, "Locked"))),
        Access::Ending(d) => (ThemeLicenceState::Ending, Some(d), Some(tr_with(lang, "Ends on {}", &[&crate::i18n::day_phrase(lang, d, today.year(), crate::i18n::DatePrep::On)]))),
        Access::Expired(d) => (ThemeLicenceState::Expired, Some(d), Some(tr_with(lang, "Expired on {}. Renew to use it again", &[&crate::i18n::day_phrase(lang, d, today.year(), crate::i18n::DatePrep::On)]))),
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
        segments(i.lang, "idle_minutes", "Stop when idle", "No input for this long ends the session.", value(i, "idle_minutes", "45"), &[("15", "15 min"), ("30", "30 min"), ("45", "45 min"), ("60", "60 min")], "Idle stop set to {} minutes."),
        switch(i, "start_at_login", "Start Moth when you log in", "Starts in the tray so the first game is recorded."),
        switch(i, "allow_manual_sessions", "Allow logging missed play", "Lets you log console or handheld play Moth can't see."),
        named_switch(i, "check_store_hours", "Ask before adding store hours", "Questions about store hours"),
        switch(i, "track_other_accounts", "Also record games run by other accounts", "Records games run by other accounts on a shared computer. When off, those in your game folders go to Notifications."),
    ]
}

/// Settings › Stores: how the stores refresh.
fn store_refresh(i: &SettingsInput) -> Vec<Built> {
    vec![named_switch(i, "auto_sync", "Refresh automatically", "Refresh stores automatically")]
}

/// Settings › Look › Library: what the library and game cards show.
fn library(i: &SettingsInput) -> Vec<Built> {
    vec![
        named_switch(i, "show_covers", "Show covers", "Show game covers"),
        switch(i, "lit_by_play", "Dim games not played lately", "Dims covers of games you haven't played lately."),
        switch(i, "sync_achievements", "Show achievements", "Shows unlocked achievements from stores that share them."),
        named_switch(i, "card_housekeeping", "Folder and Uninstall on game cards", "Folder and Uninstall on the game card"),
    ]
}

fn language(i: &SettingsInput) -> Built {
    let lang = i.lang;
    let current = value(i, "language", "en");
    let device = OptionChoice { value: "auto".into(), label: tr(lang, "Same as this device"), on: current == "auto", hint: (current == "auto").then(|| lang.native_name().into()), licence: None, status: None };
    let options = std::iter::once(device).chain(Lang::ALL.iter().map(|l| OptionChoice { value: l.code().into(), label: l.native_name().into(), on: l.code() == current, hint: None, licence: None, status: None })).collect();
    Built { row: OptionRow { key: "language".into(), label: tr(lang, "Language"), sub: tr(lang, "Menus, dates and numbers. Game names stay as the stores spell them."), kind: RowKind::List, options, inert_note: None, alert: None, device_only: crate::device_settings::shows_device_chip("language") }, toast: tr(lang, "Language set to {}.") }
}

/// Settings › Look: the theme first, then the language and how text and motion look.
fn look(i: &SettingsInput) -> Vec<Built> {
    vec![
        cards(i, "theme", "Theme", "Changes the colours of the app.", value(i, "theme", "night"), &[("night", "Night", "The default: violet and amber"), ("void", "Void", "Black, silver and one red highlight for the game you're playing. Saves battery on OLED phones and TVs"), ("arctic", "Arctic", "White ice, cobalt and aurora colours, with frost over the game you're playing"), ("sweetheart", "Sweetheart", "Blush pink and raspberry, with glitter over the game you're playing"), ("christmas", "Christmas", "Pine green, cranberry and gold"), ("coffee", "Coffee", "Espresso brown, caramel and light blue, with roasted beans pouring round the game you're playing"), ("paper", "Paper", "Warm paper and pencil, with sketches doodled round the game you're playing"), ("cassette", "Cassette", "An 80s tape player: silver panels, waveforms, and reels that turn while you play"), ("polar", "Polar", "Night blue and mint, with the northern lights across every page and the game you're playing set in ice"), ("crt", "CRT", "An old colour TV: scanlines, static and teletext colours, with the game you're playing on its own small screen"), ("reef", "Reef", "A clear, sunlit sea: teal and coral, moving light through the water, and reef fish round the game you're playing")], "Theme set to {}."),
        language(i),
        segments(i.lang, "text_scale", "Text size", "Makes text and controls larger.", value(i, "text_scale", "1"), &[("1", "Default"), ("1.12", "Large"), ("1.25", "Larger")], "Text size set to {}."),
        segments(i.lang, "effects", "Effects", "Glows, particles and animation. Auto lowers them on slow devices or on a Steam Deck on battery.", value(i, "effects", "auto"), &[("auto", "Auto"), ("full", "Full"), ("balanced", "Balanced"), ("lite", "Low")], "Effects set to {}."),
        switch(i, "reduce_motion", "Reduce motion", "Softens transitions and stops drifting glows."),
        switch(i, "high_contrast", "High contrast", "Makes grey text brighter and dividers stronger."),
    ]
}

/// Settings › Look › TV and controller.
fn tv(i: &SettingsInput) -> Vec<Built> {
    vec![
        segments(i.lang, "screen", "Screen", "Auto uses the TV layout on consoles and smart TVs.", value(i, "screen", "auto"), &[("auto", "Auto"), ("desktop", "Desktop"), ("tv", "TV")], "Screen set to {}."),
        segments(i.lang, "button_prompts", "Button prompts", "Auto follows the connected controller.", value(i, "button_prompts", "auto"), &[("auto", "Auto"), ("xbox", "Xbox"), ("playstation", "PlayStation"), ("deck", "Steam Deck"), ("switch", "Switch")], "Button prompts set to {}."),
    ]
}

fn week(i: &SettingsInput) -> Vec<Built> {
    let goals = goal_options(i.lang, i.hours_per_week);
    let options: Vec<(&str, &str)> = goals.iter().map(|(v, l)| (v.as_str(), l.as_str())).collect();
    let current = (i.hours_per_week.round().max(1.0) as u32).to_string();
    vec![
        segments(i.lang, WEEK_START_KEY, "Week starts on", "Affects Plan and Stats.", &i.week_start, &[("monday", "Monday"), ("sunday", "Sunday")], "Week starts on {}."),
        segments(i.lang, WEEKLY_GOAL_KEY, "Hours a week", "Used to estimate finish dates.", &current, &options, "Hours a week set to {}."),
        named_switch(i, "goals_and_streaks", "Progress and streaks", "Weekly progress and streaks"),
    ]
}

fn notifications(i: &SettingsInput) -> Vec<Built> {
    vec![
        named_switch(i, "notify_release_alerts", "A followed game comes out", "Release alerts"),
        named_switch(i, crate::times_up::TOGGLE_KEY, "My planned time is up", "Time's up"),
        named_switch(i, "notify_free_nights", "A play reminder", "Play reminders"),
        named_switch(i, "notify_recording", "Moth is recording on this phone", "Recording notification"),
        other_devices(i),
        named_switch(i, "notify_store_mismatches", "A store's hours don't match", "Store mismatches"),
    ]
}

/// The line while another device records a game. Android shows nothing while Moth's notifications are
/// blocked, so the row says so instead of looking like it works.
fn other_devices(i: &SettingsInput) -> Built {
    use crate::playing_elsewhere::{SWITCH_KEY, SWITCH_LABEL};
    let mut b = named_switch(i, SWITCH_KEY, "Another device is recording", SWITCH_LABEL);
    if i.permission == crate::permission::PermissionState::Denied && on(i, SWITCH_KEY) {
        b.row.alert = Some(RowAlert { text: tr(i.lang, "Notifications are blocked"), action: None, action_label: None });
    }
    b
}

fn privacy(i: &SettingsInput) -> Vec<Built> {
    vec![
        switch(i, "offer_crash_reports", "Offer to report crashes", "Offers a report after a crash. Nothing is sent unless you send it."),
        switch(i, "auto_reports", "Send problem reports automatically", "Sends reports on crashes, repairs and sync problems, at most once per problem per day."),
        switch(i, cover_view::LOOKUP_KEY, cover_view::LOOKUP_TITLE, cover_view::LOOKUP_DESCRIPTION),
        switch(i, "public_rewind_link", "Public recap link", "Lets anyone with your link see the card you share."),
    ]
}

/// The option sections, in the order the Settings groups show them (2026-12-02 redesign: one short list a page).
fn all(i: &SettingsInput) -> Vec<(&'static str, String, Vec<Built>)> {
    let lang = i.lang;
    vec![
        ("tracking", String::new(), tracking(i)),
        ("store_refresh", String::new(), store_refresh(i)),
        ("look", String::new(), look(i)),
        ("library", tr(lang, "Library"), library(i)),
        ("tv", tr(lang, "TV and controller"), tv(i)),
        ("week", tr(lang, "Your week"), week(i)),
        ("notifications", tr(lang, "Notify me"), notifications(i)),
        ("privacy", String::new(), privacy(i)),
    ]
}

/// Rows keep their explaining line only where the label alone could mislead: what leaves the device, and whose games count.
const KEEP_SUB: [&str; 4] = ["track_other_accounts", "auto_reports", cover_view::LOOKUP_KEY, "public_rewind_link"];

pub(super) fn groups(i: &SettingsInput) -> Vec<OptionGroup> {
    all(i)
        .into_iter()
        .map(|(id, title, rows)| OptionGroup {
            id: id.into(),
            title,
            rows: rows
                .into_iter()
                .map(|b| OptionRow { sub: if KEEP_SUB.contains(&b.row.key.as_str()) { b.row.sub } else { String::new() }, ..b.row })
                .collect(),
        })
        .collect()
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
    ("share_type", "Play type", "sparkle"),
    ("share_genres", "Genres", "chart-bar"),
    ("share_achievements", "Achievements", "trophy"),
    ("share_dropped", "Games set aside", "moon"),
];

pub(super) fn share(i: &SettingsInput) -> ShareSection {
    let lang = i.lang;
    ShareSection {
        head: head(lang, "share", "Shared in your monthly recap", "What your recap link or image shows. Nothing else leaves this device."),
        toggles: SHARES.iter().map(|(key, label, icon)| ShareToggle { key: (*key).into(), label: tr(lang, label), icon: (*icon).into(), on: on(i, key) }).collect(),
    }
}
