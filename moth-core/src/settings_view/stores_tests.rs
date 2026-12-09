use std::collections::{HashMap, HashSet};

use super::stores::health;
use super::*;
use crate::connector_state::ConnectorState;
use crate::permission::PermissionState;

const CATALOG_ORDER: [&str; 16] = ["steam", "gog", "xbox", "playstation", "epic", "nintendo", "battlenet", "ea", "ubisoft", "amazon", "itch", "humble", "riot", "googleplay", "applearcade", "quest"];
const BY_HAND: [&str; 11] = ["playstation", "nintendo", "battlenet", "ea", "ubisoft", "amazon", "humble", "riot", "googleplay", "applearcade", "quest"];
const KEY_STORES: [&str; 2] = ["itch", "xbox"];

fn input(stores: Vec<StoreIn>, differing_games: u32) -> SettingsInput {
    SettingsInput {
        lang: crate::i18n::Lang::English,
        toggles: HashMap::new(),
        values: HashMap::new(),
        hours_per_week: 14.0,
        week_start: "monday".into(),
        stores,
        differing_games,
        profile: ProfileIn::default(),
        permission: PermissionState::Unasked,
        session_count: 0,
        game_count: 0,
        about: AboutIn { version: "0.1.0".into(), build: crate::build_stamp::parse(None, None, None), repo_head: None },
        watcher: Default::default(),
        problems_recent: 0,
        keychain_missing: false,
        devices: Default::default(),
        themes: Default::default(),
    }
}

fn connected(id: &str) -> StoreIn {
    StoreIn { id: id.into(), connected: true, games: 10, synced: Some("today".into()), days_since_sync: Some(0), ..Default::default() }
}

fn section(stores: Vec<StoreIn>, differing: u32) -> StoresSection {
    build(&input(stores, differing)).stores
}

fn row_of(section: &StoresSection, id: &str) -> StoreRow {
    section.rows.iter().find(|r| r.id == id).unwrap().clone()
}

fn kinds(row: &StoreRow) -> Vec<StoreActionKind> {
    row.actions.iter().map(|a| a.kind).collect()
}

fn chip(s: &StoreIn) -> (String, Tone) {
    let h = health(crate::i18n::Lang::English, s);
    (h.label, h.tone)
}

#[test]
fn with_nothing_connected_the_rows_keep_the_catalog_order() {
    let s = section(vec![], 0);
    let ids: Vec<&str> = s.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, CATALOG_ORDER);
    assert!(s.rows.iter().all(|r| !r.connected));
}

#[test]
fn connected_rows_move_up_and_keep_the_catalog_order_among_themselves() {
    let s = section(vec![connected("itch"), connected("gog"), connected("steam")], 0);
    let ids: Vec<&str> = s.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids[..3], ["steam", "gog", "itch"]);
    let rest: Vec<&str> = CATALOG_ORDER.iter().copied().filter(|id| !["steam", "gog", "itch"].contains(id)).collect();
    assert_eq!(ids[3..], rest[..]);
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 16);
}

#[test]
fn a_store_the_caller_does_not_know_about_is_ignored() {
    let s = section(vec![connected("nonesuch")], 0);
    assert_eq!(s.rows.len(), 16);
    assert!(s.rows.iter().all(|r| !r.connected));
    assert_eq!(s.status.sync_all, None);
}

#[test]
fn by_hand_stores_never_offer_connect_or_any_action_and_carry_no_flow() {
    let s = section(vec![connected("steam")], 0);
    for id in BY_HAND {
        let row = row_of(&s, id);
        assert!(row.by_hand && !row.connected, "{id}");
        assert!(row.actions.is_empty() && !kinds(&row).contains(&StoreActionKind::Connect), "{id}");
        assert!(row.connect_flow.is_none() && row.code_dialog.is_none() && row.login_window.is_none() && row.health.is_none(), "{id}");
        assert!(row.sub.starts_with("Log by hand"), "{id}");
    }
}

#[test]
fn a_caller_claiming_a_by_hand_store_is_connected_still_gets_no_connect_or_sync_action() {
    let s = section(vec![connected("playstation")], 0);
    let row = row_of(&s, "playstation");
    assert!(row.actions.is_empty() && row.connect_flow.is_none());
    assert!(!kinds(&row).contains(&StoreActionKind::Connect));
}

#[test]
fn a_locked_keychain_changes_the_not_connected_line_to_unlock_it() {
    let locked = StoreIn { id: "gog".into(), locked: true, ..Default::default() };
    let row = row_of(&section(vec![locked], 0), "gog");
    assert!(!row.connected && row.sub == "Unlock your keyring");
    assert!(kinds(&row).contains(&StoreActionKind::Connect));
    assert_ne!(row_of(&section(vec![], 0), "gog").sub, "Unlock your keyring");
}

#[test]
fn hoyoverse_is_not_a_store_row_even_with_local_games() {
    for s in [section(vec![], 0), section(vec![connected("hoyoverse")], 0)] {
        assert!(s.rows.iter().all(|r| r.id != "hoyoverse" && r.name != "HoYoverse"));
    }
}

#[test]
fn unconnected_cloud_stores_offer_only_connect_with_their_flow() {
    let s = section(vec![], 0);
    let flows = [("steam", ConnectFlow::SteamKeys), ("gog", ConnectFlow::LoginWindow), ("epic", ConnectFlow::LoginWindow), ("itch", ConnectFlow::ApiKey), ("xbox", ConnectFlow::ApiKey)];
    for (id, flow) in flows {
        let row = row_of(&s, id);
        let experimental = matches!(id, "gog" | "epic");
        assert_eq!(row.experimental, experimental, "{id}");
        assert_eq!(kinds(&row), [StoreActionKind::Connect], "{id}");
        assert_eq!(row.actions.last().unwrap().label, "Connect");
        assert_eq!(row.connect_flow, Some(flow), "{id}");
        assert!(row.health.is_none() && !row.by_hand && !row.connected, "{id}");
        assert!(row.sub.starts_with("Not connected"), "{id}");
    }
}

#[test]
fn connected_steam_itch_and_xbox_offer_sync_change_key_and_disconnect() {
    let s = section(vec![StoreIn { key_saved: true, ..connected("steam") }, connected("itch"), connected("xbox")], 0);
    for (id, name) in [("steam", "Steam"), ("itch", "itch.io"), ("xbox", "Xbox")] {
        let row = row_of(&s, id);
        assert_eq!(kinds(&row), [StoreActionKind::Sync, StoreActionKind::ChangeKey, StoreActionKind::Disconnect], "{id}");
        assert_eq!(row.actions.iter().map(|a| a.label.clone()).collect::<Vec<_>>(), [format!("Refresh {name}"), "Change key".to_string(), "Disconnect".to_string()]);
        assert!(row.connected && !row.by_hand, "{id}");
        assert!(row.code_dialog.is_none() && row.login_window.is_none(), "{id}: key stores have no code dialog");
    }
}

#[test]
fn steam_without_a_saved_key_offers_adding_one_and_is_not_an_error() {
    let steam = row_of(&section(vec![connected("steam")], 0), "steam");
    assert_eq!(kinds(&steam), [StoreActionKind::Sync, StoreActionKind::ChangeKey, StoreActionKind::Disconnect]);
    assert_eq!(steam.actions[1].label, "Add a key");
    assert!(steam.connected && steam.health.is_some_and(|h| h.tone == Tone::Good));
}

#[test]
fn connected_gog_and_epic_use_the_login_window_and_cannot_change_a_key() {
    let s = section(vec![connected("gog"), connected("epic")], 0);
    for (id, name) in [("gog", "GOG"), ("epic", "Epic")] {
        let row = row_of(&s, id);
        assert_eq!(row.connect_flow, Some(ConnectFlow::LoginWindow), "{id}");
        assert_eq!(kinds(&row), [StoreActionKind::Sync, StoreActionKind::TurnOff, StoreActionKind::Disconnect], "{id}");
        assert!(row.experimental && !row.off, "{id}");
        assert_eq!(row.login_window.as_ref().unwrap().waiting, format!("Waiting for {name} sign-in…"));
        assert_eq!(row.code_dialog.as_ref().unwrap().title, format!("Connect {name}"));
    }
}

#[test]
fn a_turned_off_gog_or_epic_says_so_offers_only_turn_on_and_does_not_count_as_connected() {
    let s = section(vec![StoreIn { off: true, ..connected("gog") }, connected("epic")], 0);
    let gog = row_of(&s, "gog");
    assert!(gog.off && gog.experimental && !gog.connected && !gog.by_hand);
    assert_eq!(gog.sub, "Refreshing paused");
    assert_eq!(kinds(&gog), [StoreActionKind::TurnOn]);
    assert_eq!(gog.actions[0].label, "Resume refreshing");
    assert!(gog.health.is_none());
    assert_eq!(s.status.sub.split(' ').next(), Some("1"), "only Epic counts as connected");
    for id in ["steam", "itch", "xbox", "playstation", "nintendo"] {
        assert!(!row_of(&s, id).experimental, "{id} has no off switch in the store list");
    }
}

#[test]
fn unconnected_gog_and_epic_also_carry_the_login_window_words() {
    let s = section(vec![], 0);
    for id in ["gog", "epic"] {
        let row = row_of(&s, id);
        assert!(row.login_window.is_some() && row.code_dialog.is_some(), "{id}");
        assert_eq!(row.sub, "Not connected");
    }
}

#[test]
fn a_connected_row_reads_in_sync_to_review_stale_or_error_by_what_the_caller_found() {
    let mut stale = connected("gog");
    stale.days_since_sync = Some(30);
    let mut review = connected("epic");
    review.review = 4;
    let mut failed = connected("itch");
    failed.last_error = Some("itch.io rejected this key.".into());
    let s = section(vec![connected("steam"), stale, review, failed], 4);
    let label = |id: &str| row_of(&s, id).health.map(|h| (h.label, h.tone));
    assert_eq!(label("steam"), Some(("Up to date".into(), Tone::Good)));
    assert_eq!(label("gog"), Some(("Not refreshed in 30 days".into(), Tone::Late)));
    assert_eq!(label("epic"), Some(("Up to date".into(), Tone::Good)));
    assert_eq!(label("itch"), Some(("Needs attention · itch.io rejected this key.".into(), Tone::Late)));
    assert_eq!(label("xbox"), None, "an unconnected store has no chip");
}

#[test]
fn the_connected_sub_names_the_games_and_when_it_synced() {
    let one = StoreIn { games: 1, ..connected("gog") };
    assert_eq!(row_of(&section(vec![one], 0), "gog").sub, "1 game · refreshed today");
    let never = StoreIn { synced: None, days_since_sync: None, ..connected("gog") };
    assert_eq!(row_of(&section(vec![never], 0), "gog").sub, "10 games");
}

#[test]
fn health_puts_an_error_before_stale_before_review_before_in_sync() {
    let base = StoreIn { id: "gog".into(), connected: true, ..Default::default() };
    let with = |review, days, error: Option<&str>| StoreIn { review, days_since_sync: days, last_error: error.map(String::from), ..base.clone() };
    assert_eq!(chip(&with(2, Some(20), Some("boom"))), ("Needs attention · boom".into(), Tone::Late));
    assert_eq!(chip(&with(2, Some(20), None)), ("Not refreshed in 20 days".into(), Tone::Late));
    assert_eq!(chip(&with(2, Some(1), None)), ("Up to date".into(), Tone::Good), "a game to review goes to Needs you, not Settings");
    assert_eq!(chip(&with(0, Some(1), None)), ("Up to date".into(), Tone::Good));
}

#[test]
fn health_calls_a_store_stale_only_after_seven_days_and_never_when_it_never_synced() {
    let store = |days| StoreIn { id: "gog".into(), connected: true, days_since_sync: days, ..Default::default() };
    assert_eq!(chip(&store(Some(7))).0, "Up to date");
    assert_eq!(chip(&store(Some(8))).0, "Not refreshed in 8 days");
    assert_eq!(chip(&store(None)).0, "Up to date");
}

#[test]
fn sync_all_is_offered_once_any_store_is_connected_and_explains_itself_before() {
    let none = section(vec![], 0).status;
    assert_eq!((none.sync_all, none.sync_all_off.as_deref()), (None, Some("Connect a store to refresh.")));
    assert!(!none.ok && none.title == "No stores connected");
    assert_eq!(none.sub, "Connect a store here, or pair a device to copy its games.");
    let some = section(vec![connected("steam")], 0).status;
    assert_eq!((some.sync_all.as_deref(), some.sync_all_off), (Some("Refresh all stores"), None));
    assert_eq!((some.cancel.as_str(), some.sync_command.as_str(), some.cancel_command.as_str()), ("Cancel", "Refresh all stores", "Cancel refresh"));
    assert!(some.ok && some.review.is_none() && some.title == "Everything is up to date");
}

#[test]
fn local_games_alone_keep_sync_all_but_are_not_a_connected_store() {
    let status = section(vec![connected("hoyoverse")], 0).status;
    assert_eq!(status.sync_all.as_deref(), Some("Refresh all stores"));
    assert!(status.sync_all_off.is_none());
    assert!(status.sub.starts_with("No stores connected yet"), "{}", status.sub);
}

#[test]
fn differing_games_stay_out_of_settings_and_go_to_needs_you() {
    let status = section(vec![connected("steam"), connected("gog")], 3).status;
    assert!(status.ok && status.review.is_none());
    assert_eq!(status.sub, "2 stores connected");
    assert_eq!((status.sync_all.as_deref(), status.sync_all_off), (Some("Refresh all stores"), None));
}

#[test]
fn the_by_hand_reasons_are_all_distinct_and_the_key_stores_say_what_they_bring() {
    let s = section(vec![], 0);
    let subs: HashSet<String> = BY_HAND.iter().map(|id| row_of(&s, id).sub).collect();
    assert_eq!(subs.len(), BY_HAND.len());
    for id in KEY_STORES {
        assert!(row_of(&s, id).sub.starts_with("Not connected · "), "{id}");
    }
}

#[test]
fn a_cloud_row_carries_the_shared_connector_line_and_only_steam_carries_the_key_field() {
    let s = section(vec![StoreIn { last_sync_secs: Some(20 * 60), account: Some("mira".into()), games: 1032, ..connected("steam") }, StoreIn { last_sync_secs: Some(3 * 3600), ..connected("epic") }], 0);
    let steam = row_of(&s, "steam");
    let line = steam.line.as_ref().unwrap();
    assert_eq!((line.text.as_str(), line.sync_now), ("1,032 games \u{b7} Refreshed 20 min ago", false));
    let key = steam.key_field.as_ref().unwrap();
    assert_eq!((key.label.as_str(), key.tag.as_str(), key.placeholder.as_str(), key.save_label.as_str()), ("Steam Web API key", "", "Paste your key", "Save key"));
    assert_eq!(key.hint, "Moth reads your Steam library with this key. It stays in your keyring and never syncs.");
    assert_eq!(key.link_label, "Get a key from Steam");
    assert!(key.profile_name.is_none(), "the profile-name field waits behind the link");
    let epic = row_of(&s, "epic");
    assert!(epic.line.as_ref().unwrap().sync_now && epic.key_field.is_none());
    assert!(row_of(&s, "playstation").line.is_none());
}

#[test]
fn steam_connects_only_with_the_key_and_its_dialog_carries_the_warning() {
    let s = section(vec![], 0);
    let steam = row_of(&s, "steam");
    assert_eq!(steam.connect_flow, Some(ConnectFlow::SteamKeys), "Connect opens the key dialog: no QR code, no Steam window");
    let copy = steam.steam_connect.unwrap();
    assert_eq!(copy.warning.as_deref(), Some("Moth doesn't sign in to your Steam account. Steam's security can treat third-party sign-ins as a stolen session."));
    assert!(s.rows.iter().filter(|r| r.id != "steam").all(|r| r.steam_connect.is_none()));
    let json = serde_json::to_string(&s).unwrap();
    assert!(!json.contains("steam_qr") && !json.contains("steam_window") && !json.contains("Steam app"), "nothing offers the QR code, the Steam window or scanning with the Steam app");
    assert!(!json.contains("profile name"), "nor a profile name");
    let mut phone = section(vec![], 0);
    phone.paste_code_only();
    assert_eq!(row_of(&phone, "steam").connect_flow, Some(ConnectFlow::SteamKeys), "a phone asks for the key");
}

#[test]
fn a_leftover_steam_app_sign_in_does_not_read_as_signed_in() {
    let s = section(vec![StoreIn { signed_in: true, ..connected("steam") }], 0);
    let steam = row_of(&s, "steam");
    assert!(steam.key_field.is_some(), "the key field stays");
    assert_eq!(kinds(&steam), [StoreActionKind::Sync, StoreActionKind::ChangeKey, StoreActionKind::Disconnect]);
    assert_eq!(steam.connect_flow, Some(ConnectFlow::SteamKeys), "Reconnect and Change key open the key dialog");
}

#[test]
fn a_steam_linked_without_a_key_reads_as_needing_one_not_as_a_failure() {
    const { assert!(!crate::steam_openid::STEAM_PROFILE_SHIPPED, "the profile-name route is off by Nenad's decision of 2026-12-05") };
    let leftover = StoreIn { id: "steam".into(), needs_key: true, games: 40, last_error: Some("Steam game details are private".into()), ..Default::default() };
    let s = section(vec![leftover.clone()], 0);
    let steam = row_of(&s, "steam");
    assert!(!steam.connected && steam.health.is_none() && steam.key_field.is_none());
    assert_eq!(kinds(&steam), [StoreActionKind::Connect]);
    assert_eq!(steam.connect_flow, Some(ConnectFlow::SteamKeys));
    let line = steam.line.unwrap();
    assert_eq!((line.state, line.text.as_str(), line.action.is_none()), (ConnectorState::NotConnected, "Needs a Web API key", true), "no Retry, no Can't connect");
    assert_eq!(steam.sub, "Needs a Web API key");
    let locked = row_of(&section(vec![StoreIn { locked: true, ..leftover.clone() }], 0), "steam");
    assert_eq!(locked.line.unwrap().state, ConnectorState::KeyringLocked, "a locked keyring is told first");
    let keyed = row_of(&section(vec![StoreIn { needs_key: true, ..connected("steam") }], 0), "steam");
    assert!(keyed.connected && keyed.line.unwrap().state == ConnectorState::Connected, "a Steam with its key keeps working");
    let gog = row_of(&section(vec![StoreIn { id: "gog".into(), needs_key: true, last_error: Some("boom".into()), ..Default::default() }], 0), "gog");
    assert_eq!(gog.line.unwrap().state, ConnectorState::Failed, "only Steam reads it");
}

#[test]
fn a_remote_pause_turns_the_row_off_with_a_why_and_no_way_to_turn_it_on() {
    let s = section(vec![StoreIn { id: "epic".into(), off_remote: true, ..Default::default() }], 0);
    let epic = row_of(&s, "epic");
    assert!(epic.actions.is_empty());
    let line = epic.line.unwrap();
    assert_eq!(line.state, crate::connector_state::ConnectorState::TurnedOffRemote);
    assert!(line.why.is_some() && epic.sub == line.text);
}

#[test]
fn a_switch_you_flipped_keeps_only_turn_on() {
    let s = section(vec![StoreIn { off: true, ..connected("gog") }], 0);
    let gog = row_of(&s, "gog");
    assert_eq!(kinds(&gog), [StoreActionKind::TurnOn]);
    assert_eq!(gog.line.unwrap().text, "Refreshing paused");
}

#[test]
fn an_unconnected_xbox_offers_sign_in_with_microsoft_beside_the_key_only_when_the_build_and_switch_allow() {
    let offered = StoreIn { id: "xbox".into(), microsoft_sign_in: true, ..Default::default() };
    let s = section(vec![offered.clone()], 0);
    let row = row_of(&s, "xbox");
    assert_eq!(kinds(&row), [StoreActionKind::Connect, StoreActionKind::MicrosoftSignIn]);
    assert_eq!(row.actions[1].label, "Sign in with Microsoft");
    assert_eq!(row.connect_flow, Some(ConnectFlow::ApiKey), "the OpenXBL key stays the Connect flow");
    assert_eq!(kinds(&row_of(&section(vec![], 0), "xbox")), [StoreActionKind::Connect]);
    let keyed = StoreIn { connected: true, games: 3, ..offered };
    assert!(!kinds(&row_of(&section(vec![keyed], 0), "xbox")).contains(&StoreActionKind::MicrosoftSignIn), "a connected key row offers no second sign-in");
}
