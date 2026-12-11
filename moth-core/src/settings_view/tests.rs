use std::collections::HashMap;

use super::*;
use crate::permission::PermissionState;

fn input() -> SettingsInput {
    let toggles: HashMap<String, bool> = [("detect_games", true), ("public_rewind_link", true), ("share_hours", true), ("goals_and_streaks", false), ("notify_release_alerts", true)]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    SettingsInput {
        lang: crate::i18n::Lang::English,
        toggles,
        values: [("idle_minutes", "45"), ("screen", "auto"), ("text_scale", "1")].into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        hours_per_week: 14.0,
        week_start: "monday".into(),
        stores: vec![StoreIn { id: "steam".into(), connected: true, games: 902, synced: Some("today".into()), review: 0, ..Default::default() }],
        differing_games: 0,
        profile: ProfileIn::default(),
        permission: PermissionState::Unasked,
        session_count: 307,
        game_count: 30,
        about: about_in(),
        watcher: Default::default(),
        problems_recent: 0,
        keychain_missing: false,
        devices: Default::default(),
        themes: Default::default(),
    }
}

#[test]
fn all_seventeen_stores_in_order_with_connected_first() {
    let v = build(&input());
    let names: Vec<&str> = v.stores.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names.len(), 16);
    assert_eq!(names[0], "Steam");
    assert_eq!(names[1..5], ["GOG", "Xbox", "PlayStation", "Epic"]);
    let steam = &v.stores.rows[0];
    assert_eq!(steam.sub, "902 games · refreshed today");
    assert_eq!(steam.health.as_ref().map(|h| h.label.as_str()), Some("Up to date"));
    assert_eq!(steam.actions.iter().map(|a| a.kind).collect::<Vec<_>>(), [StoreActionKind::Sync, StoreActionKind::ChangeKey, StoreActionKind::Disconnect]);
}

#[test]
fn stores_without_a_connector_read_log_by_hand_and_have_no_actions() {
    let v = build(&input());
    let by_hand: Vec<_> = v.stores.rows.iter().filter(|r| r.by_hand).collect();
    assert_eq!(by_hand.len(), 11, "11 stores with no API");
    assert!(by_hand.iter().all(|r| r.sub.starts_with("Log by hand") && r.actions.is_empty()));
    let reasons: Vec<&str> = by_hand.iter().map(|r| r.sub.as_str()).collect();
    assert!(reasons.iter().all(|s| s.contains(" · ") && s.len() > 20), "{reasons:?}");
    assert_eq!(reasons.iter().collect::<std::collections::HashSet<_>>().len(), reasons.len(), "each reason is its own");
    let epic = v.stores.rows.iter().find(|r| r.id == "epic").unwrap();
    assert_eq!(epic.connect_flow, Some(ConnectFlow::LoginWindow));
    assert_eq!(epic.actions.last().unwrap().kind, StoreActionKind::Connect);
}

fn key_row(i: &SettingsInput, id: &str) -> StoreRow {
    build(i).stores.rows.into_iter().find(|r| r.id == id).unwrap()
}

#[test]
fn itch_and_xbox_are_key_rows_with_connect_until_connected() {
    let v = build(&input());
    for (id, sub) in [("itch", "Not connected · owned games, no play time"), ("xbox", "Not connected · games and achievements through OpenXBL")] {
        let row = v.stores.rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!((row.connect_flow, row.connected, row.by_hand, row.sub.as_str()), (Some(ConnectFlow::ApiKey), false, false, sub));
        assert_eq!(row.actions.iter().map(|a| a.kind).collect::<Vec<_>>(), [StoreActionKind::Connect]);
        assert!(row.code_dialog.is_none() && row.login_window.is_none() && row.health.is_none());
    }
}

#[test]
fn a_connected_key_store_syncs_changes_its_key_and_disconnects() {
    let mut i = input();
    i.stores.push(StoreIn { id: "itch".into(), connected: true, games: 41, synced: Some("2 hours ago".into()), review: 0, games_with_hours: 0, ..Default::default() });
    let row = key_row(&i, "itch");
    assert_eq!(row.sub, "41 games · refreshed 2 hours ago");
    assert_eq!(row.actions.iter().map(|a| (a.kind, a.label.as_str())).collect::<Vec<_>>(), [(StoreActionKind::Sync, "Refresh itch.io"), (StoreActionKind::ChangeKey, "Change key"), (StoreActionKind::Disconnect, "Disconnect")]);
    assert_eq!(row.health.as_ref().map(|h| h.label.as_str()), Some("Up to date"));
}

#[test]
fn xbox_says_games_and_achievements_only_until_a_game_carries_hours() {
    let mut i = input();
    i.stores.push(StoreIn { id: "xbox".into(), connected: true, games: 12, synced: Some("today".into()), ..Default::default() });
    assert_eq!(key_row(&i, "xbox").sub, "12 games · refreshed today · Games and achievements only");
    i.stores[1].games_with_hours = 3;
    assert_eq!(key_row(&i, "xbox").sub, "12 games · refreshed today");
    i.stores[1].games = 0;
    i.stores[1].games_with_hours = 0;
    assert_eq!(key_row(&i, "xbox").sub, "0 games · refreshed today", "nothing to say before any game");
}

#[test]
fn a_failed_key_sync_shows_the_short_reason_and_the_toast_keeps_the_library() {
    let mut i = input();
    i.stores.push(StoreIn { id: "xbox".into(), connected: true, last_error: Some("OpenXBL didn't accept this key. Copy the whole key and paste it again.".into()), ..Default::default() });
    assert_eq!(key_row(&i, "xbox").health.unwrap().label, "Needs attention · OpenXBL didn't accept this key. Copy the whole key and paste it again.");
    assert!(disconnect_toast(crate::i18n::Lang::English, "itch").starts_with("itch.io disconnected. Your sessions stay."));
    assert!(disconnect_toast(crate::i18n::Lang::English, "xbox").contains("restore your Xbox library"));
}

#[test]
fn local_games_add_no_store_row_and_do_not_count_as_a_store() {
    let mut i = input();
    let before = build(&i).stores.status.sub;
    i.stores.push(StoreIn { id: "hoyoverse".into(), connected: true, games: 3, synced: None, review: 0, ..Default::default() });
    let v = build(&i);
    assert!(v.stores.rows.iter().all(|r| r.id != "hoyoverse"));
    assert_eq!(v.stores.status.sub, before);
}

#[test]
fn store_hours_to_review_are_not_a_warning_in_settings() {
    let mut i = input();
    i.differing_games = 2;
    i.stores[0].review = 2;
    let v = build(&i);
    assert!(v.stores.status.ok && v.stores.status.review.is_none());
    assert_eq!(v.stores.rows[0].health.as_ref().unwrap().label, "Up to date");
}

#[test]
fn the_subtitle_and_profile_have_no_sign_in_or_sync_state() {
    let out = build(&input());
    assert_eq!(out.subtitle, "Changes save automatically.");
    assert!(out.profile.handle.is_none());
    let mut i = input();
    i.profile = ProfileIn { name: Some("Mira".into()), avatar_url: None, handle: Some("mira.plays".into()) };
    let v = build(&i);
    assert_eq!((v.profile.handle.as_deref(), v.profile.initial.as_str(), v.profile.name.value.as_str()), (Some("@mira.plays"), "M", "Mira"));
    let json = serde_json::to_string(&v.profile).unwrap().to_lowercase();
    for word in ["sign in", "sign out", "signed", "create account", "plan", "email", "password"] {
        assert!(!json.contains(word), "{word}");
    }
}

#[test]
fn the_banner_shows_only_while_notifications_are_denied() {
    let mut i = input();
    assert!(build(&i).banner.is_none());
    i.permission = PermissionState::Denied;
    let b = build(&i).banner.unwrap();
    assert_eq!((b.title.as_str(), b.cta.as_str()), ("Notifications are off for Moth", "Allow notifications"));
    i.permission = PermissionState::Granted;
    assert!(build(&i).banner.is_none());
}

#[test]
fn the_other_devices_switch_sits_with_the_notifications_and_says_when_android_blocks_it() {
    let mut i = input();
    i.toggles.insert(crate::playing_elsewhere::SWITCH_KEY.into(), true);
    let row = |i: &SettingsInput| build(i).groups.into_iter().find(|g| g.id == "notifications").unwrap().rows.into_iter().find(|r| r.key == crate::playing_elsewhere::SWITCH_KEY).unwrap();
    let r = row(&i);
    assert_eq!((r.label.as_str(), r.kind, r.alert.is_none()), ("Another device is recording", RowKind::Switch, true));
    assert!(r.options.iter().any(|o| o.value == "on" && o.on));
    i.permission = PermissionState::Denied;
    assert_eq!(row(&i).alert.map(|a| (a.text, a.action)), Some(("Notifications are blocked".to_string(), None)));
    i.toggles.insert(crate::playing_elsewhere::SWITCH_KEY.into(), false);
    assert!(row(&i).alert.is_none(), "nothing to warn about while it is off");
    assert_eq!(change_toast(&i, crate::playing_elsewhere::SWITCH_KEY), "Games on your other devices turned off.");
}

#[test]
fn option_groups_follow_the_readme_and_carry_current_values() {
    let v = build(&input());
    let titles: Vec<(&str, &str)> = v.groups.iter().map(|g| (g.id.as_str(), g.title.as_str())).collect();
    assert_eq!(titles, [("tracking", ""), ("store_refresh", ""), ("look", ""), ("library", "Library"), ("tv", "TV and controller"), ("week", "Your week"), ("notifications", "Notify me"), ("privacy", "")]);
    let keys = |id: &str| v.groups.iter().find(|g| g.id == id).unwrap().rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>();
    assert_eq!(keys("look"), ["theme", "language", "text_scale", "effects", "reduce_motion", "high_contrast"], "the theme first, the language under it");
    assert_eq!(keys("library"), ["show_covers", "lit_by_play", "sync_achievements", "card_housekeeping"]);
    assert_eq!(keys("tv"), ["screen", "button_prompts"]);
    assert_eq!(keys("store_refresh"), ["auto_sync"]);
    assert_eq!(keys("tracking"), ["detect_games", "idle_minutes", "start_at_login", "allow_manual_sessions", "check_store_hours", "track_other_accounts"]);
    let subs: Vec<&str> = v.groups.iter().flat_map(|g| &g.rows).filter(|r| !r.sub.is_empty()).map(|r| r.key.as_str()).collect();
    assert_eq!(subs, ["track_other_accounts", "auto_reports", crate::cover_view::LOOKUP_KEY, "public_rewind_link"], "an explaining line only where the label could mislead");
    let goal = v.groups.iter().flat_map(|g| &g.rows).find(|r| r.key == "weekly_goal").unwrap();
    assert_eq!(goal.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["7h", "10h", "14h", "20h", "30h"]);
    assert!(goal.options[2].on);
    let idle = v.groups.iter().flat_map(|g| &g.rows).find(|r| r.key == "idle_minutes").unwrap();
    assert_eq!(idle.options.iter().find(|o| o.on).unwrap().label, "45 min");
    let text = v.groups.iter().flat_map(|g| &g.rows).find(|r| r.key == "text_scale").unwrap();
    assert_eq!(text.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["Default", "Large", "Larger"]);
    assert!(v.groups.iter().flat_map(|g| &g.rows).all(|r| r.key != "reset_demo"));
}

#[test]
fn the_language_row_lists_every_language_in_its_own_name_and_marks_the_chosen_one() {
    let mut i = input();
    let row = |i: &SettingsInput| build(i).groups.iter().flat_map(|g| &g.rows).find(|r| r.key == "language").unwrap().clone();
    let r = row(&i);
    assert_eq!((r.key.as_str(), r.kind, r.device_only), ("language", RowKind::List, true));
    assert_eq!(r.options.len(), crate::i18n::Lang::ALL.len() + 1);
    assert_eq!((r.options[0].value.as_str(), r.options[0].label.as_str(), r.options[0].hint.as_deref()), ("auto", "Same as this device", None));
    assert_eq!(r.options.iter().filter(|o| o.on).map(|o| o.value.as_str()).collect::<Vec<_>>(), ["en"]);
    i.values.insert("language".into(), "ja".into());
    i.lang = crate::i18n::Lang::Japanese;
    let r = row(&i);
    let ja = r.options.iter().find(|o| o.on).unwrap();
    assert_eq!((ja.value.as_str(), ja.label.as_str()), ("ja", "日本語"));
    assert_eq!(r.label, "言語");
    i.values.insert("language".into(), "auto".into());
    let auto = row(&i).options[0].clone();
    assert!(auto.on);
    assert_eq!(auto.hint.as_deref(), Some("日本語"), "auto names the language it resolved to");
}

#[test]
fn the_theme_row_offers_every_theme_as_cards_and_reaches_the_shell() {
    let mut i = input();
    let v = build(&i);
    let theme = v.groups.iter().flat_map(|g| &g.rows).find(|r| r.key == "theme").unwrap();
    assert_eq!(theme.kind, RowKind::Cards);
    assert!(theme.device_only);
    assert_eq!(theme.options.iter().map(|o| (o.value.as_str(), o.label.as_str(), o.on)).collect::<Vec<_>>(), [("night", "Night", true), ("void", "Void", false), ("arctic", "Arctic", false), ("sweetheart", "Sweetheart", false), ("christmas", "Christmas", false), ("coffee", "Coffee", false), ("paper", "Paper", false), ("cassette", "Cassette", false), ("polar", "Polar", false), ("crt", "CRT", false), ("reef", "Reef", false)]);
    assert_eq!(theme.options.iter().map(|o| o.value.as_str()).collect::<Vec<_>>(), super::THEME_IDS, "Settings lists every theme in THEME_IDS");
    assert!(theme.options.iter().all(|o| o.hint.is_some()));
    assert_eq!(v.display.theme, "night");
    i.values.insert("theme".into(), "void".into());
    assert_eq!(build(&i).display.theme, "void");
    assert_eq!(change_toast(&i, "theme"), "Theme set to Void.");
    assert!(v.groups.iter().flat_map(|g| &g.rows).filter(|r| r.kind != RowKind::Cards).flat_map(|r| &r.options).all(|o| o.hint.is_none()));
}

#[test]
fn an_unusual_weekly_goal_joins_the_choices() {
    let mut i = input();
    i.hours_per_week = 16.0;
    let v = build(&i);
    let goal = v.groups.iter().flat_map(|g| &g.rows).find(|r| r.key == "weekly_goal").unwrap();
    assert_eq!(goal.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["7h", "10h", "14h", "16h", "20h", "30h"]);
    assert_eq!(goal.options.iter().find(|o| o.on).unwrap().label, "16h");
}

#[test]
fn no_row_is_inert_any_more() {
    let v = build(&input());
    let inert: Vec<&str> = v.groups.iter().flat_map(|g| &g.rows).filter(|r| r.inert_note.is_some()).map(|r| r.key.as_str()).collect();
    assert!(inert.is_empty(), "{inert:?}");
    assert!(v.groups.iter().flat_map(|g| &g.rows).any(|r| r.key == "offer_crash_reports"));
}

#[test]
fn toasts_say_what_changed() {
    let mut i = input();
    i.toggles.insert("notify_release_alerts".into(), false);
    assert_eq!(change_toast(&i, "notify_release_alerts"), "Release alerts turned off.");
    i.week_start = "sunday".into();
    assert_eq!(change_toast(&i, "week_start"), "Week starts on Sunday.");
    i.hours_per_week = 20.0;
    assert_eq!(change_toast(&i, "weekly_goal"), "Hours a week set to 20h.");
    i.values.insert("idle_minutes".into(), "30".into());
    assert_eq!(change_toast(&i, "idle_minutes"), "Idle stop set to 30 minutes.");
    assert_eq!(change_toast(&i, "nope"), "Saved.");
}

#[test]
fn share_toggles_and_data_rows_use_real_counts() {
    let v = build(&input());
    assert_eq!(v.share.toggles.len(), 6);
    assert!(v.share.toggles[0].on && !v.share.toggles[5].on);
    assert_eq!(v.data.exports[1].sub, "307 sessions with date, start, game, store, device and hours.");
    assert_eq!(v.data.exports[2].sub, "30 games with status, hours, store and finish estimate.");
    assert!(v.data.links.iter().all(|l| l.id != "reset_demo") && v.data.links.len() == 1);
    assert_eq!(v.keeps.dialog.confirm_word, "DELETE");
    assert!(v.keeps.rows[2].sub.starts_with("Encrypted"));
}

#[test]
fn display_prefs_read_the_restyling_settings() {
    let mut i = input();
    i.toggles.insert("reduce_motion".into(), true);
    i.values.insert("text_scale".into(), "1.25".into());
    i.values.insert("screen".into(), "tv".into());
    let d = display_prefs(&i.toggles, &i.values);
    assert!(d.reduce_motion && d.show_covers && d.lit_by_play && !d.high_contrast);
    assert_eq!((d.text_scale, d.screen.as_str()), (1.25, "tv"));
    assert_eq!(d.button_prompts, "auto");
    i.values.insert("button_prompts".into(), "playstation".into());
    assert_eq!(display_prefs(&i.toggles, &i.values).button_prompts, "playstation");
}

#[test]
fn week_and_goal_values_are_validated() {
    assert_eq!(parse_weekly_goal(crate::i18n::Lang::English, "14").unwrap(), 14.0);
    assert!(parse_weekly_goal(crate::i18n::Lang::English, "0").is_err() && parse_weekly_goal(crate::i18n::Lang::English, "81").is_err() && parse_weekly_goal(crate::i18n::Lang::English, "x").is_err());
    assert_eq!(parse_week_start(crate::i18n::Lang::English, "sunday").unwrap(), "sunday");
    assert!(parse_week_start(crate::i18n::Lang::English, "friday").is_err());
}

#[test]
fn only_a_connected_steam_row_offers_change_key_and_code_stores_carry_their_dialog_words() {
    let mut i = input();
    i.stores.iter_mut().for_each(|s| s.key_saved = s.id == "steam");
    i.stores.push(StoreIn { id: "gog".into(), connected: true, games: 5, synced: Some("today".into()), review: 0, ..Default::default() });
    let v = build(&i);
    let kinds = |id: &str| v.stores.rows.iter().find(|r| r.id == id).unwrap().actions.iter().map(|a| a.kind).collect::<Vec<_>>();
    assert_eq!(kinds("steam"), [StoreActionKind::Sync, StoreActionKind::ChangeKey, StoreActionKind::Disconnect]);
    assert_eq!(kinds("gog"), [StoreActionKind::Sync, StoreActionKind::TurnOff, StoreActionKind::Disconnect]);
    let steam = &v.stores.rows[0];
    assert_eq!(steam.actions[1].label, "Change key");
    assert!(steam.code_dialog.is_none());
    let epic = v.stores.rows.iter().find(|r| r.id == "epic").unwrap();
    assert_eq!(epic.code_dialog.as_ref().unwrap().title, "Connect Epic");
    assert_eq!(epic.login_window.as_ref().unwrap().waiting, "Waiting for Epic sign-in…");
    let gog = v.stores.rows.iter().find(|r| r.id == "gog").unwrap();
    assert_eq!(gog.connect_flow, Some(ConnectFlow::LoginWindow));
    assert_eq!(gog.login_window.as_ref().unwrap().waiting, "Waiting for GOG sign-in…");
    assert_eq!(gog.code_dialog.as_ref().unwrap().title, "Connect GOG");
}

#[test]
fn the_import_row_has_a_button_per_file_kind_and_the_avatar_menu_follows_the_profile() {
    let v = build(&input());
    let kinds: Vec<_> = v.data.import_choices.iter().map(|c| (c.kind, c.label.as_str())).collect();
    use crate::data_io::ImportKind as K;
    assert_eq!(kinds, [(K::MothJson, "Moth backup (.json)"), (K::Csv, "CSV"), (K::Playnite, "Playnite export (.json)"), (K::Rawg, "RAWG (.json, .csv)"), (K::InfiniteBacklog, "Infinite Backlog (.csv)"), (K::Bottles, "Bottles"), (K::Faugus, "Faugus Launcher")]);
    let helps: Vec<_> = v.data.import_help.iter().map(|h| (h.kind, h.title.as_str())).collect();
    assert_eq!(helps, [(K::Playnite, "How to export from Playnite"), (K::Rawg, "How to export from RAWG"), (K::InfiniteBacklog, "How to export from Infinite Backlog"), (K::Bottles, "What Bottles brings"), (K::Faugus, "What Faugus Launcher brings")]);
    let phone = crate::settings_view::for_phone(crate::i18n::Lang::English, build(&input()));
    assert!(phone.data.import_choices.iter().all(|c| !c.kind.linux_only()) && phone.data.import_help.iter().all(|h| h.kind != K::Bottles));
    assert!(v.data.import.cta.is_none() && v.profile.name.save_label == "Save");
    let out: Vec<_> = v.profile.menu.items.iter().map(|m| m.id.as_str()).collect();
    assert_eq!((v.profile.menu.who.as_str(), out), ("You", vec!["search", "year", "rewinds", "public_page", "settings"]));
    let mut i = input();
    i.profile = ProfileIn { name: Some("Mira".into()), handle: Some("mira.plays".into()), ..ProfileIn::default() };
    let m = build(&i).profile.menu;
    assert_eq!((m.who.as_str(), m.sub.as_str(), m.items[3].id.as_str()), ("Mira", "@mira.plays", "public_page"));
}

#[test]
fn disconnect_toasts_say_what_stays() {
    assert!(disconnect_toast(crate::i18n::Lang::English, "steam").contains("Your sessions stay"));
    assert_eq!(disconnect_toast(crate::i18n::Lang::English, "epic"), "Epic disconnected. Your games and sessions stay on this device.");
}

const BUILT: &str = "0123456789abcdef0123456789abcdef01234567";
const NEWER: &str = "89abcdef0123456789abcdef0123456789abcdef";

fn about_in() -> AboutIn {
    AboutIn { version: "0.1.0".into(), build: crate::build_stamp::parse(Some(BUILT), Some("0"), Some("20261014093000")), repo_head: Some(BUILT.into()) }
}

fn status(build: crate::build_stamp::BuildStamp, head: Option<&str>) -> UpdateStatus {
    decide_update(crate::i18n::Lang::English, &build, head)
}

#[test]
fn about_lists_version_build_and_date() {
    let v = build(&input()).about;
    let rows: Vec<(&str, &str)> = v.rows.iter().map(|r| (r.id.as_str(), r.value.as_str())).collect();
    assert_eq!(rows, [("version", "0.1.0"), ("build", "0123456"), ("built", "14 Oct 2026")]);
    assert_eq!((v.command.as_str(), v.rollback_command.as_str()), ("moth-update", "nix profile rollback"));
    assert_eq!(v.status.text, "This is the latest version");
    assert_eq!(v.status.tone, Tone::Good);
}

#[test]
fn update_status_covers_every_case() {
    use crate::build_stamp::parse;
    let clean = parse(Some(BUILT), Some("0"), None);
    assert_eq!(status(clean.clone(), Some(BUILT)).kind, UpdateKind::UpToDate);
    let newer = status(clean.clone(), Some(NEWER));
    assert_eq!((newer.kind, newer.text.as_str()), (UpdateKind::Newer, "The repo has newer commits (0123456 \u{2192} 89abcde)"));
    let local = status(parse(Some(BUILT), Some("1"), None), Some(BUILT));
    assert_eq!((local.kind, local.text.as_str()), (UpdateKind::Local, "Built from local changes. Run `moth-update` to update."));
    assert_eq!(status(parse(Some(BUILT), Some("1"), None), Some(NEWER)).kind, UpdateKind::Newer);
    for bad in [status(clean, None), status(parse(None, None, None), Some(BUILT)), status(parse(Some(BUILT), None, None), Some("garbage"))] {
        assert_eq!((bad.kind, bad.text.as_str()), (UpdateKind::Unavailable, "Update status unavailable here"));
    }
}

#[test]
fn the_health_chip_reads_a_failed_refresh_first_then_a_stale_one() {
    let store = |review, days, error: Option<&str>| StoreIn { id: "gog".into(), connected: true, review, days_since_sync: days, last_error: error.map(String::from), ..Default::default() };
    let chip = |s: &StoreIn| {
        let h = super::stores::health(crate::i18n::Lang::English, s);
        (h.label, h.tone)
    };
    assert_eq!(chip(&store(0, Some(0), None)), ("Up to date".to_string(), Tone::Good));
    assert_eq!(chip(&store(0, Some(12), None)), ("Not refreshed in 12 days".to_string(), Tone::Late));
    assert_eq!(chip(&store(3, Some(12), Some("token expired"))), ("Needs attention · token expired".to_string(), Tone::Late));
}

fn detect_row(i: &SettingsInput) -> OptionRow {
    build(i).groups.into_iter().flat_map(|g| g.rows).find(|r| r.key == "detect_games").unwrap()
}

#[test]
fn detect_games_has_no_alert_while_the_switch_is_on_and_the_watcher_is_fine() {
    assert!(detect_row(&input()).alert.is_none());
}

#[test]
fn detect_games_says_off_with_the_reason_and_a_restart_when_the_watcher_failed() {
    let mut i = input();
    i.watcher = crate::watcher_health::WatcherHealth { state: crate::watcher_health::WatcherState::Failed, error: Some("database is locked".into()), retry_in_secs: Some(5), restarts: 1, status_file_failures: None };
    let alert = detect_row(&i).alert.unwrap();
    assert!(alert.text.starts_with("Off right now: recording isn't running."), "{}", alert.text);
    assert!(alert.text.contains("database is locked"));
    assert_eq!(alert.action.as_deref(), Some("restart_watcher"));
    assert_eq!(alert.action_label.as_deref(), Some("Restart"));
}

#[test]
fn detect_games_says_off_without_a_restart_when_the_switch_is_off() {
    let mut i = input();
    i.toggles.insert("detect_games".into(), false);
    let alert = detect_row(&i).alert.unwrap();
    assert!(alert.text.contains("switch is off"));
    assert!(alert.action.is_none());
}

#[test]
fn the_sidebar_holds_every_section_once_in_eight_groups() {
    let v = build(&input());
    let ids: Vec<&str> = v.nav.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(ids, ["profile", "stores", "tracking", "look", "plan", "prices", "privacy", "help"]);
    let mut sections: Vec<&str> = v.nav.iter().flat_map(|g| g.sections.iter().map(String::as_str)).collect();
    let mut expected = vec![v.stores.head.id.as_str(), v.devices.head.id.as_str(), v.share.head.id.as_str(), v.profile.head.id.as_str(), v.data.head.id.as_str(), v.keeps.head.id.as_str(), v.about.head.id.as_str(), "help", "guides", "game_sources", "prices", "covers"];
    expected.extend(v.groups.iter().map(|g| g.id.as_str()));
    sections.sort_unstable();
    expected.sort_unstable();
    assert_eq!(sections, expected, "every section has exactly one group");
    assert_eq!(group_of("share"), Some("privacy"));
    assert_eq!(group_of("keeps"), Some("privacy"));
    assert_eq!(group_of("prices"), Some("prices"));
    assert_eq!(group_of("devices"), Some("profile"));
    assert_eq!(group_of("nowhere"), None);
}

#[test]
fn the_sidebar_marks_the_groups_that_need_a_look() {
    let calm = build(&input());
    assert!(calm.nav.iter().all(|g| g.alert.is_none()));
    let mut i = input();
    i.permission = PermissionState::Denied;
    i.stores[0].last_error = Some("the key was refused".into());
    i.watcher.state = crate::watcher_health::WatcherState::Failed;
    let v = build(&i);
    let alerted: Vec<(&str, &str)> = v.nav.iter().filter_map(|g| Some((g.id.as_str(), g.alert.as_deref()?))).collect();
    assert_eq!(alerted, [("stores", "A store needs attention"), ("tracking", "Recording isn't running"), ("plan", "Notifications are blocked")]);
    i.watcher.state = crate::watcher_health::WatcherState::Running;
    i.toggles.insert("detect_games".into(), false);
    assert!(build(&i).nav.iter().find(|g| g.id == "tracking").unwrap().alert.is_none(), "a switch turned off on purpose is not an alarm");
}

#[test]
fn the_stores_moth_can_only_log_by_hand_collapse_into_one_line() {
    let v = build(&input());
    let line = v.stores.by_hand_line.expect("11 stores have no API");
    let by_hand = v.stores.rows.iter().filter(|r| r.by_hand).count();
    assert_eq!(by_hand, 11, "11 with no API");
    assert_eq!(line.names, "PlayStation, Nintendo, Battle.net and 8 more");
    assert_eq!((line.title.as_str(), line.show.as_str(), line.hide.as_str()), ("Log by hand", "Show", "Hide"));
}

#[test]
fn help_offers_one_report_entry_and_a_feature_request_and_counts_problems() {
    let v = build(&input());
    assert_eq!(v.help.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["noticed", "send", "feature", "discord", "shortcuts"]);
    assert_eq!(v.help.problems_line, "No problems recorded in the last 30 days.");
    let mut i = input();
    i.problems_recent = 3;
    assert!(build(&i).help.problems_line.starts_with("Moth recorded 3 problems"));
}

#[test]
fn help_says_so_only_when_this_computer_has_no_keyring() {
    assert_eq!(build(&input()).help.keychain_note, None);
    let mut i = input();
    i.keychain_missing = true;
    assert_eq!(build(&i).help.keychain_note.as_deref(), Some("No keyring found. Sign-ins are stored in a file only you can read."));
}

#[test]
fn the_profile_section_carries_the_picture_address_only_when_one_is_given() {
    let mut i = input();
    assert!(build(&i).profile.avatar_url.is_none());
    i.profile.avatar_url = Some("art://localhost/avatar?v=7".into());
    assert_eq!(build(&i).profile.avatar_url.as_deref(), Some("art://localhost/avatar?v=7"));
}

#[test]
fn button_prompts_row_lists_auto_and_the_four_sets_and_marks_the_current_one() {
    let mut i = input();
    i.values.insert("button_prompts".into(), "deck".into());
    let v = build(&i);
    let row = v.groups.iter().flat_map(|g| &g.rows).find(|r| r.key == "button_prompts").unwrap();
    assert_eq!(row.options.iter().map(|o| o.value.as_str()).collect::<Vec<_>>(), ["auto", "xbox", "playstation", "deck", "switch"]);
    assert_eq!(row.options.iter().find(|o| o.on).unwrap().label, "Steam Deck");
}

#[test]
fn on_a_phone_the_login_window_stores_use_the_paste_code_steps() {
    let mut section = stores::stores(&input());
    assert!(section.rows.iter().any(|r| r.connect_flow == Some(ConnectFlow::LoginWindow)));
    section.paste_code_only();
    assert!(!section.rows.iter().any(|r| r.connect_flow == Some(ConnectFlow::LoginWindow) || r.login_window.is_some()));
    assert!(section.rows.iter().filter(|r| r.id == "gog" || r.id == "epic").all(|r| r.connect_flow == Some(ConnectFlow::CodePaste) && r.code_dialog.is_some()));
}

#[test]
fn only_the_device_local_rows_wear_the_this_device_only_chip() {
    let v = build(&input());
    let rows: Vec<&OptionRow> = v.groups.iter().flat_map(|g| &g.rows).collect();
    let chipped: Vec<&str> = rows.iter().filter(|r| r.device_only).map(|r| r.key.as_str()).collect();
    for key in ["screen", "theme", "text_scale", "effects", "button_prompts", "reduce_motion", "start_at_login", "idle_minutes", "detect_games", "auto_reports"] {
        assert!(chipped.contains(&key) || !rows.iter().any(|r| r.key == key), "{key} should wear the chip");
    }
    assert!(rows.iter().filter(|r| !r.device_only).all(|r| !crate::device_settings::CHIP_KEYS.contains(&r.key.as_str())));
    assert!(!chipped.is_empty() && rows.iter().any(|r| !r.device_only));
}

#[test]
fn help_rows_follow_the_frame() {
    let v = build(&input());
    assert_eq!(v.help.rows[0].label, "Problems Moth found");
    assert_eq!(v.help.rows[0].sub, "Nothing in the last 30 days.");
}

#[test]
fn the_phone_view_drops_only_the_computer_rows_and_says_where_they_are() {
    let full = build(&input());
    let phone = for_phone(crate::i18n::Lang::English, build(&input()));
    let keys = |v: &SettingsView| v.groups.iter().flat_map(|g| g.rows.iter().map(|r| r.key.clone())).collect::<Vec<_>>();
    let gone: Vec<String> = keys(&full).into_iter().filter(|k| !keys(&phone).contains(k)).collect();
    assert!(gone.iter().all(|k| COMPUTER_ONLY.contains(&k.as_str())), "{gone:?}");
    assert!(gone.contains(&"start_at_login".to_string()));
    assert!(!phone.help.rows.iter().any(|r| r.id == "shortcuts"));
    assert!(phone.phone && phone.computer_note.is_some());
    assert!(!full.phone && full.computer_note.is_none());
}

#[test]
fn every_computer_only_key_names_a_real_row() {
    let keys: Vec<String> = build(&input()).groups.iter().flat_map(|g| g.rows.iter().map(|r| r.key.clone())).collect();
    for k in COMPUTER_ONLY {
        assert!(keys.iter().any(|x| x == k), "{k} names no row");
    }
}

#[test]
fn the_phone_keeps_a_screen_row_set_away_from_auto_and_drops_a_tracking_dot_it_cannot_act_on() {
    let mut i = input();
    i.values.insert("screen".into(), "tv".into());
    let phone = for_phone(crate::i18n::Lang::English, build(&i));
    assert!(phone.groups.iter().flat_map(|g| &g.rows).any(|r| r.key == "screen"), "a phone stuck on TV can be set back");
    assert!(!phone.computer_note.as_deref().unwrap().contains("TV"), "the TV row is on the phone, so the note does not send it to the computer");
    let auto = for_phone(crate::i18n::Lang::English, build(&input()));
    assert!(!auto.groups.iter().flat_map(|g| &g.rows).any(|r| r.key == "screen"));
    assert!(auto.computer_note.as_deref().unwrap().contains("TV layout and controller prompts"));
    let mut v = build(&input());
    if let Some(n) = v.nav.iter_mut().find(|n| n.id == "tracking") {
        n.alert = Some("Recording stopped".into());
    }
    let phone = for_phone(crate::i18n::Lang::English, v);
    assert!(phone.nav.iter().find(|n| n.id == "tracking").unwrap().alert.is_none());
    assert!(phone.stores.rows.iter().all(|r| r.connect_flow != Some(stores::ConnectFlow::LoginWindow)), "the phone pastes a code instead of watching a login window");
}

#[test]
fn a_paid_theme_card_carries_its_licence_state_and_free_ones_stay_plain() {
    use crate::licence::{Kind, Licence, PackKey};
    let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
    let mut i = input();
    let void = |i: &SettingsInput| build(i).groups.iter().flat_map(|g| &g.rows).find(|r| r.key == "theme").unwrap().options.iter().find(|o| o.value == "void").cloned().unwrap();
    assert!(void(&i).licence.is_none(), "with no date every card stays plain");
    i.themes.today = Some(day("2026-06-01"));
    let locked = void(&i);
    assert_eq!((locked.licence.as_ref().map(|l| l.state), locked.status.as_deref()), (Some(ThemeLicenceState::Locked), Some("Locked")));
    let licence = Licence { id: "L".into(), holder: "t".into(), kind: Kind::Subscriber, themes: vec!["void".into()], issued: day("2026-01-01"), expires: day("2026-12-31"), lifetime: false, packs: vec![PackKey { theme: "void".into(), key: "k".into() }] };
    i.themes.licences = vec![licence];
    assert_eq!(void(&i).licence.map(|l| l.state), Some(ThemeLicenceState::Owned));
    i.themes.today = Some(day("2026-12-20"));
    let ending = void(&i);
    assert_eq!((ending.licence.and_then(|l| l.date), ending.status.as_deref()), (Some("2026-12-31".to_string()), Some("Ends on 31 Dec")));
    i.themes.today = Some(day("2027-02-01"));
    assert_eq!(void(&i).status.as_deref(), Some("Expired on 31 Dec 2026. Renew to use it again"));
    let night = build(&i).groups.iter().flat_map(|g| &g.rows).find(|r| r.key == "theme").unwrap().options.iter().find(|o| o.value == "night").cloned().unwrap();
    assert!(night.licence.is_none() && night.status.is_none());
}

#[test]
fn under_store_rules_paid_themes_the_keys_do_not_cover_are_left_out() {
    let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
    let mut i = input();
    i.themes.today = Some(day("2026-06-01"));
    let values = |i: &SettingsInput| build(i).groups.iter().flat_map(|g| &g.rows).find(|r| r.key == "theme").unwrap().options.iter().map(|o| o.value.clone()).collect::<Vec<_>>();
    assert!(values(&i).contains(&"void".to_string()), "a computer shows it locked");
    i.themes.store_rules = true;
    assert_eq!(values(&i), ["night"], "a store build hides every paid theme no key covers and keeps the free one");
    let key = vec![crate::licence::PackKey { theme: "void".into(), key: "k".into() }];
    i.themes.licences = vec![crate::licence::pack_licence("P", "a", vec!["void".into()], key, day("2026-01-01"))];
    assert_eq!(values(&i), ["night", "void"], "a held key's theme is shown");
}

#[test]
fn every_theme_card_but_night_is_paid_without_a_list_naming_them() {
    use crate::licence::{pack_licence, PackKey};
    let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
    let mut i = input();
    i.themes.today = Some(day("2026-06-01"));
    let row = |i: &SettingsInput| build(i).groups.iter().flat_map(|g| &g.rows).find(|r| r.key == "theme").unwrap().options.clone();
    let cards = row(&i);
    assert_eq!(cards[0].value, "night");
    assert!(cards[0].licence.is_none());
    assert!(cards.len() > 1);
    for card in &cards[1..] {
        assert_eq!(card.licence.as_ref().map(|l| l.state), Some(ThemeLicenceState::Locked), "{} is paid and locked with no key", card.value);
    }
    let theme = cards[1].value.clone();
    i.themes.licences = vec![pack_licence("P", "a", vec![theme.clone()], vec![PackKey { theme: theme.clone(), key: "k".into() }], day("2026-01-01"))];
    let owned = row(&i).into_iter().find(|o| o.value == theme).unwrap();
    assert_eq!(owned.licence.map(|l| l.state), Some(ThemeLicenceState::Owned), "a key is enough; the pack's download is not part of the card state");
}
