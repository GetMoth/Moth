use std::path::PathBuf;

use moth_core::first_run::{Case, Step};

use super::*;

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new() -> Tree {
        let root = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("moth-firstrun-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("install").join("files").join("data")).unwrap();
        Tree { root }
    }

    fn repo(&self) -> PathBuf {
        self.root.join("install")
    }

    fn data(&self) -> PathBuf {
        self.repo().join("files").join("data")
    }

    fn conn(&self) -> Connection {
        crate::db::open(&self.data().join("moth.sqlite3")).unwrap()
    }

    fn connect_steam(&self) {
        crate::secrets::save(&crate::steam_setup::key_path(&self.data()), b"AAAABBBBCCCCDDDDEEEEFFFF00001111").unwrap();
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

fn game(conn: &Connection, appid: &str, name: &str, minutes: i64) {
    conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', '7656')", [repo::current_user(conn).unwrap()]).unwrap();
    conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('7656', ?1, ?2, ?3)", rusqlite::params![appid, name, minutes]).unwrap();
}

fn installed(conn: &Connection, appid: &str) {
    conn.execute("INSERT INTO installed_games (appid, source, path, detected_at, last_seen) VALUES (?1, 'steam', NULL, '2026-10-01T10:00:00Z', '2026-10-01T10:00:00Z')", [appid]).unwrap();
}

/// Eleven games: ten on Steam (one nearly done, one short and installed, one played a lot) and a
/// GOG copy of the tenth.
fn seed_library(conn: &Connection) {
    for i in 0..10 {
        game(conn, &format!("{}", 100 + i), &format!("Game {i}"), if i == 0 { 6000 } else { 60 * i });
    }
    game(conn, "gog:109", "Game 9", 0);
    repo::upsert_hltb_time(conn, "101", Some(1.2), None, None, false).unwrap();
    repo::upsert_hltb_time(conn, "102", Some(3.0), None, None, false).unwrap();
    game(conn, "110", "Short one", 0);
    repo::upsert_hltb_time(conn, "110", Some(3.0), None, None, false).unwrap();
    installed(conn, "110");
}

fn prefs(conn: &Connection) -> Prefs {
    repo::load_prefs(conn, &repo::current_user(conn).unwrap()).unwrap()
}

fn user(conn: &Connection) -> String {
    repo::current_user(conn).unwrap()
}

fn due(conn: &Connection) -> bool {
    first_run_due(conn, &user(conn), prefs(conn).onboarding_done).unwrap()
}

fn picks(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| (*s).to_string()).collect()
}

fn undo_all(conn: &mut Connection, undo: &UndoStore, token: &str) {
    crate::undo::apply(conn, undo.take(token).expect("token")).unwrap();
}

#[test]
fn an_empty_library_is_the_no_stores_case_and_first_run_is_due() {
    let t = Tree::new();
    let conn = t.conn();
    let view = build_first_run_view(&conn, &t.data(), &t.repo(), None).unwrap();
    assert_eq!(view.case, Case::NoStores);
    assert_eq!(view.steps.last(), Some(&Step::StartsTonight));
    assert!(view.reveal.is_none() && view.first_three.is_none() && view.no_stores.is_some());
    assert_eq!(view.stores.tiles.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["steam", "epic", "gog"]);
    assert!(view.stores.tiles.iter().all(|s| !s.can_disconnect));
    assert_eq!(view.sources.tiles.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["itch", "xbox", "playstation", "nintendo"]);
    assert_eq!(view.evenings.stepper.hours, 8, "a fresh run starts on the default, not on the stored 4");
    assert!(due(&conn));
}

#[test]
fn hiding_one_copy_hides_the_whole_game_and_finished_or_endless_games_count_as_settled() {
    let t = Tree::new();
    t.connect_steam();
    let conn = t.conn();
    seed_library(&conn);
    let user = user(&conn);
    let mut p = prefs(&conn);
    p.hidden.push("gog:109".into());
    p.completed.insert("103".into(), "2026-01-01".into());
    p.endless.push("104".into());
    repo::save_prefs(&conn, &user, &p).unwrap();
    let input = build_input(&conn, &t.data(), &t.repo(), None).unwrap();
    assert!(input.cards.iter().all(|c| c.id != "109"), "the Steam twin goes with its hidden GOG copy");
    assert_eq!(input.cards.len(), 10);
    let settled = |id: &str| input.cards.iter().find(|c| c.id == id).unwrap().settled;
    assert!(settled("103") && settled("104") && !settled("105"));
}

#[test]
fn a_seeded_library_counts_each_game_once_and_picks_the_first_three() {
    let t = Tree::new();
    t.connect_steam();
    let conn = t.conn();
    seed_library(&conn);
    let input = build_input(&conn, &t.data(), &t.repo(), None).unwrap();
    assert_eq!(input.cards.len(), 11, "the GOG copy merges into its Steam twin");
    let twin = input.cards.iter().find(|c| c.id == "109").unwrap();
    assert_eq!(twin.copies, 2);
    assert_eq!(input.cards.iter().filter(|c| c.copies == 2).count(), 1);
    let top = input.cards.iter().find(|c| c.id == "100").unwrap();
    assert!((top.store_hours - 100.0).abs() < 1e-9 && top.started);
    let short = input.cards.iter().find(|c| c.id == "110").unwrap();
    assert!(short.installed && !short.started && short.installed_on.is_some());
    assert_eq!(input.stores[0].state, StoreState::Done);
    assert_eq!(input.stores[0].count, 11);
    assert_eq!(input.stores[1].state, StoreState::Idle);

    let view = build_first_run_view(&conn, &t.data(), &t.repo(), None).unwrap();
    assert!(view.stores.tiles[0].can_disconnect && view.stores.tiles[0].games == 11);
    let reveal = view.reveal.expect("reveal");
    assert_eq!(reveal.big_number, "11");
    let picks = view.first_three.expect("first three").picks;
    assert_eq!(picks[0].appid, "101", "nearly done comes first: {picks:?}");
    assert!(picks.iter().any(|p| p.appid == "110"), "short and installed: {picks:?}");
    assert!(picks.len() <= 3);
}

#[test]
fn a_running_sync_reads_as_importing_and_a_failed_store_as_failed() {
    let t = Tree::new();
    t.connect_steam();
    let conn = t.conn();
    assert_eq!(build_input(&conn, &t.data(), &t.repo(), Some("all")).unwrap().stores[0].state, StoreState::Importing);
    assert_eq!(build_input(&conn, &t.data(), &t.repo(), Some("gog")).unwrap().stores[0].state, StoreState::Importing, "connected, never answered: importing");
    crate::sync_state::record_error(&conn, "steam", "offline").unwrap();
    assert_eq!(build_input(&conn, &t.data(), &t.repo(), None).unwrap().stores[0].state, StoreState::Failed);
    crate::sync_state::record_success(&conn, &std::env::temp_dir().join("moth-sync-state-none"), "steam", "2026-10-14T10:00:00Z").unwrap();
    assert_eq!(build_input(&conn, &t.data(), &t.repo(), None).unwrap().stores[0].state, StoreState::Done);
    assert!(build_input(&conn, &t.data(), &t.repo(), Some("all")).unwrap().lengths_pending);
}

#[test]
fn a_library_that_has_games_or_sessions_never_triggers_first_run_even_with_the_flag_off() {
    let t = Tree::new();
    let conn = t.conn();
    assert!(!prefs(&conn).onboarding_done && due(&conn));
    game(&conn, "10", "Ten", 0);
    assert!(!prefs(&conn).onboarding_done && !due(&conn));
    assert!(!crate::settings::shell_prefs(&conn).unwrap().first_run_due);

    let t = Tree::new();
    let conn = t.conn();
    repo::insert_local_game(&conn, "local:x", "X").unwrap();
    assert!(!due(&conn), "a hand-added game counts as a library");

    let t = Tree::new();
    let conn = t.conn();
    repo::append_tracked_session(&conn, &repo::TrackedSession { appid: "local:y", start: "2026-10-01T10:00:00+00:00", end: "2026-10-01T11:00:00+00:00", minutes: 60.0, flagged: false, note: None, device: None, recovered: false }).unwrap();
    assert!(!due(&conn), "recorded play counts as a library");
}

#[test]
fn replay_setup_opens_first_run_for_a_library_with_games_and_touches_nothing_else() {
    let t = Tree::new();
    let mut conn = t.conn();
    seed_library(&conn);
    let user = user(&conn);
    let mut p = prefs(&conn);
    p.onboarding_done = true;
    p.hours_per_week = 12.0;
    p.selected = vec!["105".into()];
    repo::save_prefs(&conn, &user, &p).unwrap();
    assert!(!due(&conn));
    replay(&mut conn, &FirstRunDraft::default()).unwrap();
    let after = prefs(&conn);
    assert!(!after.onboarding_done && after.hours_per_week == 12.0 && after.selected == ["105"]);
    assert!(due(&conn) && crate::settings::shell_prefs(&conn).unwrap().first_run_due);
    let view = build_first_run_view(&conn, &t.data(), &t.repo(), None).unwrap();
    assert_eq!(view.evenings.stepper.hours, 12, "the replay shows the person's own hours");
    set_step(&mut conn, &FirstRunDraft::default(), &t.data(), 3, None, None).unwrap();
    assert_eq!(prefs(&conn).hours_per_week, 12.0, "entering Evenings in a replay does not reset the hours");
}

#[test]
fn the_resume_step_round_trips_and_evenings_writes_the_default_once() {
    let t = Tree::new();
    let mut conn = t.conn();
    let draft = FirstRunDraft::default();
    let uuid = user(&conn);
    assert!(first_run_state::load(&conn, &uuid).unwrap().is_none());
    let r = set_step(&mut conn, &draft, &t.data(), 2, None, None).unwrap();
    assert_eq!((r.step, r.hours_set, r.finished), (2, false, false));
    assert_eq!(prefs(&conn).hours_per_week, 4.0);
    let r = set_step(&mut conn, &draft, &t.data(), 1, None, None).unwrap();
    assert_eq!(r.step, 1);
    let r = set_step(&mut conn, &draft, &t.data(), 3, None, None).unwrap();
    assert!(r.hours_set);
    assert_eq!(prefs(&conn).hours_per_week, 8.0);
    let r = set_step(&mut conn, &draft, &t.data(), 3, Some(14), Some("sunday")).unwrap();
    assert!(r.hours_set);
    let p = prefs(&conn);
    assert_eq!((p.hours_per_week, p.week_start.as_str()), (14.0, "sunday"));
    set_step(&mut conn, &draft, &t.data(), 4, None, None).unwrap();
    assert_eq!(prefs(&conn).hours_per_week, 14.0, "the default is not written again");
    let stored = first_run_state::load(&conn, &uuid).unwrap().unwrap();
    assert_eq!((stored.step, stored.finished_at), (4, None));
    assert!(due(&conn));
}

#[test]
fn the_profile_step_is_ordinal_eight_resumes_there_and_writes_no_hours() {
    let t = Tree::new();
    let mut conn = t.conn();
    let draft = FirstRunDraft::default();
    let profile = Step::Profile.ordinal();
    assert_eq!(profile, 8);
    let r = set_step(&mut conn, &draft, &t.data(), profile, None, None).unwrap();
    assert_eq!((r.step, r.hours_set), (8, false), "Profile comes before Evenings, so the default hours wait");
    assert_eq!(prefs(&conn).hours_per_week, 4.0);
    let stored = first_run_state::load(&conn, &user(&conn)).unwrap().unwrap();
    assert_eq!(stored.step, 8, "a reload after a language change comes back to Profile");
    for old in 0..=7u8 {
        set_step(&mut conn, &draft, &t.data(), old, None, None).unwrap();
        assert_eq!(first_run_state::load(&conn, &user(&conn)).unwrap().unwrap().step, old, "saved ordinal {old} keeps its screen");
    }
    let steam = Step::SteamLibrary.ordinal();
    assert_eq!((steam, first_run_state::MAX_STEP), (11, 11), "9 and 10 are held for the phone's steps");
    set_step(&mut conn, &draft, &t.data(), steam, None, None).unwrap();
    assert_eq!(first_run_state::load(&conn, &user(&conn)).unwrap().unwrap().step, 11);
}

#[test]
fn a_run_under_way_stays_due_after_its_library_fills_up() {
    let t = Tree::new();
    let mut conn = t.conn();
    set_step(&mut conn, &FirstRunDraft::default(), &t.data(), 0, None, None).unwrap();
    seed_library(&conn);
    assert!(due(&conn));
}

#[test]
fn step_and_evenings_inputs_are_validated_before_anything_is_written() {
    let t = Tree::new();
    let mut conn = t.conn();
    let draft = FirstRunDraft::default();
    for (step, hours, week) in [(12, None, None), (4, Some(1), None), (4, Some(81), None), (4, Some(8), Some("friday")), (4, None, Some("friday"))] {
        assert!(set_step(&mut conn, &draft, &t.data(), step, hours, week).is_err(), "{step} {hours:?} {week:?}");
    }
    assert!(first_run_state::load(&conn, &user(&conn)).unwrap().is_none());
    assert_eq!(prefs(&conn).hours_per_week, 4.0);
}

fn public_steam(t: &Tree, conn: &Connection) {
    crate::steam_setup::connect_public(&t.data(), conn, "76561198000000000", Some("Mira")).unwrap();
}

#[test]
fn a_steam_connected_by_profile_without_a_key_reads_as_needing_one_until_a_key_is_saved() {
    const { assert!(!moth_core::steam_openid::STEAM_PROFILE_SHIPPED && !moth_core::steam_openid::STEAM_WINDOW_SHIPPED) };
    let t = Tree::new();
    let conn = t.conn();
    public_steam(&t, &conn);
    crate::sync_state::record_error(&conn, "steam", moth_core::steam_public::PRIVATE_ERROR).unwrap();
    assert!(crate::steam_setup::steam_key(&t.repo(), &t.data()).is_none());
    let c = crate::settings::connections(&t.repo(), &t.data());
    assert!(!c.steam && c.steam_needs_key, "not a connection while the key is the only way");
    let sources = build_sources(&conn, &t.data(), &t.repo(), None, &NoNearby).unwrap();
    let steam = sources.sources.iter().find(|s| s.id == "steam").unwrap();
    assert!(!steam.connected && steam.last_error.is_none() && !steam.private_games, "not connected, and no failure from before");
    assert_eq!(crate::repo::linked_steam_id(&conn).unwrap().as_deref(), Some("76561198000000000"), "the link stays, so the key dialog has the SteamID");
    t.connect_steam();
    let c = crate::settings::connections(&t.repo(), &t.data());
    assert!(c.steam && !c.steam_needs_key, "with a key it works");
    crate::steam_setup::disconnect(&t.repo(), &t.data(), &conn).unwrap();
    let c = crate::settings::connections(&t.repo(), &t.data());
    assert!(!c.steam && !c.steam_needs_key);
    assert!(crate::repo::linked_steam_id(&conn).unwrap().is_none());
}

#[test]
fn a_private_games_list_is_told_apart_from_a_failure() {
    let t = Tree::new();
    let conn = t.conn();
    public_steam(&t, &conn);
    t.connect_steam();
    crate::sync_state::record_error(&conn, "steam", moth_core::steam_public::PRIVATE_ERROR).unwrap();
    let sources = build_sources(&conn, &t.data(), &t.repo(), None, &NoNearby).unwrap();
    let steam = sources.sources.iter().find(|s| s.id == "steam").unwrap();
    assert!(steam.private_games && steam.last_error.is_none() && !steam.importing);
    crate::sync_state::record_error(&conn, "steam", "offline").unwrap();
    let sources = build_sources(&conn, &t.data(), &t.repo(), None, &NoNearby).unwrap();
    let steam = sources.sources.iter().find(|s| s.id == "steam").unwrap();
    assert!(!steam.private_games && steam.last_error.as_deref() == Some("offline"));
}

#[test]
fn the_nearby_provider_finds_nobody_for_now_and_the_folder_follows_the_platform() {
    let t = Tree::new();
    let conn = t.conn();
    let sources = build_sources(&conn, &t.data(), &t.repo(), None, &NoNearby).unwrap();
    assert!(sources.nearby.is_empty());
    assert_eq!(sources.folder_allowed, !cfg!(target_os = "android"));
    assert_eq!(sources.sources.len(), 7);
}

#[test]
fn the_evenings_preview_answers_for_any_hours_in_range_and_refuses_the_rest() {
    let e = evenings_for(moth_core::i18n::Lang::English, 12, "sunday").unwrap();
    assert_eq!((e.stepper.hours, e.example.as_str()), (12, "At 12h a week, a 12-hour game takes about a week."));
    assert!(e.week.iter().any(|w| w.value == "sunday" && w.on));
    let low = evenings_for(moth_core::i18n::Lang::English, 2, "monday").unwrap();
    assert!(!low.stepper.can_down && low.stepper.can_up);
    let high = evenings_for(moth_core::i18n::Lang::English, 80, "monday").unwrap();
    assert!(high.stepper.can_down && !high.stepper.can_up);
    assert!(evenings_for(moth_core::i18n::Lang::English, 1, "monday").is_err());
    assert!(evenings_for(moth_core::i18n::Lang::English, 81, "monday").is_err());
    assert!(evenings_for(moth_core::i18n::Lang::English, 8, "friday").is_err());
}

fn args<'a>(picks: &'a [String], start_first: bool, hours: u32, week: &'a str) -> FinishArgs<'a> {
    FinishArgs { picks, start_first, hours_per_week: Some(hours), week_start: Some(week) }
}

/// The phone's Finish: no picks, and no hours or week start, so the backend keeps what is stored or seeds the default.
fn phone_finish<'a>() -> FinishArgs<'a> {
    FinishArgs { picks: &[], start_first: false, hours_per_week: None, week_start: None }
}

#[test]
fn finishing_writes_prefs_and_one_undo_entry_and_undo_returns_to_first_run() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    seed_library(&conn);
    set_step(&mut conn, &draft, &t.data(), 4, None, None).unwrap();
    crate::profile::set_name_as(&conn, &UndoStore::default(), "Mira", true).unwrap().unwrap();
    crate::profile::set_handle(&conn, &UndoStore::default(), "mira.plays").unwrap().unwrap();
    crate::avatar::store(&t.data(), b"picture").unwrap();
    let mut p = prefs(&conn);
    p.selected = vec!["105".into(), "101".into()];
    let uuid = user(&conn);
    repo::save_prefs(&conn, &uuid, &p).unwrap();
    let before_undo_len = undo_len(&undo);

    let chosen = picks(&["101", "110", "102"]);
    let done = finish(&mut conn, &draft, &undo, &t.data(), &args(&chosen, true, 12, "sunday")).unwrap();
    assert_eq!(done.toast, first_run::LANDING_TOAST);
    assert_eq!(done.start.as_deref(), Some("101"));
    assert_eq!(undo_len(&undo), before_undo_len + 1, "one entry for the whole setup");
    let after = prefs(&conn);
    assert!(after.onboarding_done && after.hours_per_week == 12.0 && after.week_start == "sunday");
    assert_eq!(after.selected, ["101", "110", "102", "105"], "the picks lead and the queue behind them stays");
    assert!(!due(&conn));
    let row = first_run_state::load(&conn, &user(&conn)).unwrap().unwrap();
    assert!(row.finished_at.is_some());

    undo_all(&mut conn, &undo, &done.undo);
    let back = prefs(&conn);
    assert!(!back.onboarding_done);
    assert_eq!((back.hours_per_week, back.week_start.as_str()), (4.0, "monday"));
    assert_eq!(back.selected, ["105", "101"]);
    assert!(repo::load_profile(&conn).unwrap().display_name.is_none());
    assert!(crate::profile::load_handle(&conn, &user(&conn)).unwrap().is_none());
    assert!(crate::avatar::current(&t.data()).is_none());
    assert!(first_run_state::load(&conn, &user(&conn)).unwrap().unwrap().finished_at.is_none());
    assert!(due(&conn), "the app returns to first run even though the library has games");
    assert_eq!(seed_count(&conn), 12, "stores and imported games are not part of Undo");
}

fn seed_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM owned_games", [], |r| r.get(0)).unwrap()
}

fn undo_len(undo: &UndoStore) -> usize {
    undo.held()
}

#[test]
fn finishing_without_a_started_run_still_undoes_back_to_first_run() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    seed_library(&conn);
    let done = finish(&mut conn, &draft, &undo, &t.data(), &args(&picks(&["101"]), false, 8, "monday")).unwrap();
    assert!(done.start.is_none());
    assert!(!due(&conn));
    undo_all(&mut conn, &undo, &done.undo);
    assert!(!prefs(&conn).onboarding_done && due(&conn));
}

#[test]
fn finish_refuses_bad_input_and_writes_nothing() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    seed_library(&conn);
    let four = picks(&["100", "101", "102", "103"]);
    let dup = picks(&["101", "101"]);
    let ghost = picks(&["999999"]);
    let none: Vec<String> = vec![];
    let one = picks(&["101"]);
    let cases = [
        args(&four, false, 8, "monday"),
        args(&dup, false, 8, "monday"),
        args(&ghost, false, 8, "monday"),
        args(&none, true, 8, "monday"),
        args(&one, false, 1, "monday"),
        args(&one, false, 81, "monday"),
        args(&one, false, 8, "friday"),
    ];
    for c in &cases {
        assert!(finish(&mut conn, &draft, &undo, &t.data(), c).is_err());
    }
    let p = prefs(&conn);
    assert!(!p.onboarding_done && p.selected.is_empty() && p.hours_per_week == 4.0);
    assert!(first_run_state::load(&conn, &user(&conn)).unwrap().is_none());
}

#[test]
fn skipping_sets_the_defaults_and_no_picks_and_keeps_chosen_hours() {
    let t = Tree::new();
    let mut conn = t.conn();
    let draft = FirstRunDraft::default();
    skip(&mut conn, &draft).unwrap();
    let p = prefs(&conn);
    assert!(p.onboarding_done && p.hours_per_week == 8.0 && p.selected.is_empty());
    assert!(!due(&conn));
    assert!(first_run_state::load(&conn, &user(&conn)).unwrap().unwrap().finished_at.is_some());

    let t = Tree::new();
    let mut conn = t.conn();
    set_step(&mut conn, &draft, &t.data(), 4, Some(15), None).unwrap();
    skip(&mut conn, &draft).unwrap();
    assert_eq!(prefs(&conn).hours_per_week, 15.0);
}

#[test]
fn a_first_run_left_at_the_defaults_is_a_seed_and_a_chosen_answer_is_not() {
    let wall = |conn: &Connection| -> Option<i64> {
        let key = moth_core::events::sets::pref_key("prefs_scalar", &["hours_per_week".to_string()]);
        conn.query_row("SELECT wall_ms FROM set_latest WHERE key = ?1", [key], |r| r.get(0)).ok()
    };
    let draft = FirstRunDraft::default();
    let t = Tree::new();
    let mut conn = t.conn();
    set_step(&mut conn, &draft, &t.data(), 3, Some(8), Some("monday")).unwrap();
    skip(&mut conn, &draft).unwrap();
    assert_eq!(wall(&conn), Some(0), "defaults the person left alone go in as seeds");
    assert!(!crate::set_events::prefs_chosen(&conn).unwrap());

    let t = Tree::new();
    let mut conn = t.conn();
    set_step(&mut conn, &draft, &t.data(), 3, Some(15), Some("monday")).unwrap();
    assert!(wall(&conn).is_some_and(|w| w > 0), "a changed answer is a real value");
    assert!(crate::set_events::prefs_chosen(&conn).unwrap());
}

#[test]
fn undoing_a_setup_back_to_the_defaults_leaves_seeds_not_chosen_values() {
    let wall = |conn: &Connection, key: &str| -> Option<i64> {
        let key = moth_core::events::sets::pref_key("prefs_scalar", &[key.to_string()]);
        conn.query_row("SELECT wall_ms FROM set_latest WHERE key = ?1", [key], |r| r.get(0)).ok()
    };
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    let t = Tree::new();
    let mut conn = t.conn();
    seed_library(&conn);
    set_step(&mut conn, &draft, &t.data(), 4, None, None).unwrap();
    let done = finish(&mut conn, &draft, &undo, &t.data(), &args(&picks(&["101"]), false, 12, "sunday")).unwrap();
    assert!(crate::set_events::prefs_chosen(&conn).unwrap());

    undo_all(&mut conn, &undo, &done.undo);
    let back = prefs(&conn);
    assert_eq!((back.hours_per_week, back.week_start.as_str()), (4.0, "monday"));
    assert!(!crate::set_events::prefs_chosen(&conn).unwrap(), "the defaults put back are seeds, so another device's values still win");
    assert_eq!((wall(&conn, "hours_per_week"), wall(&conn, "week_start")), (Some(0), Some(0)));
}

#[test]
fn once_a_chosen_row_holds_every_first_run_save_is_real() {
    let hours = |conn: &Connection| repo::load_prefs(conn, &repo::current_user(conn).unwrap()).unwrap();
    let draft = FirstRunDraft::default();
    let t = Tree::new();
    let mut conn = t.conn();
    set_step(&mut conn, &draft, &t.data(), 3, Some(10), Some("monday")).unwrap();
    set_step(&mut conn, &draft, &t.data(), 3, Some(8), Some("monday")).unwrap();
    assert_eq!(hours(&conn).hours_per_week, 8.0, "stepping back to 8 h after a chosen 10 h is an answer");
    skip(&mut conn, &draft).unwrap();
    assert!(hours(&conn).onboarding_done, "done is written even at 8 h / Monday");

    let t = Tree::new();
    let mut conn = t.conn();
    let user = repo::current_user(&conn).unwrap();
    let mut received = repo::load_prefs(&conn, &user).unwrap();
    received.hours_per_week = 15.0;
    received.week_start = "sunday".to_string();
    repo::save_prefs(&conn, &user, &received).unwrap();
    set_step(&mut conn, &draft, &t.data(), 3, None, None).unwrap();
    assert_eq!(hours(&conn).hours_per_week, 15.0, "an untouched Evenings keeps the received hours");
    skip(&mut conn, &draft).unwrap();
    let after = hours(&conn);
    assert_eq!((after.hours_per_week, after.week_start.as_str(), after.onboarding_done), (15.0, "sunday", true));
}

#[test]
fn an_old_database_gets_the_state_table_when_it_opens() {
    let t = Tree::new();
    let old = t.data().join("old.sqlite3");
    {
        let conn = t.conn();
        conn.execute("DROP TABLE first_run_state", []).unwrap();
        conn.execute("VACUUM INTO ?1", [old.to_str().unwrap()]).unwrap();
    }
    let raw = Connection::open(&old).unwrap();
    raw.pragma_update(None, "user_version", 0).unwrap();
    assert!(raw.query_row("SELECT count(*) FROM first_run_state", [], |r| r.get::<_, i64>(0)).is_err());
    drop(raw);
    let conn = crate::db::open(&old).unwrap();
    let uuid = user(&conn);
    assert!(first_run_state::load(&conn, &uuid).unwrap().is_none());
    first_run_state::set_step(&conn, &uuid, 2, "2026-10-16T10:00:00Z").unwrap();
    assert_eq!(first_run_state::load(&conn, &uuid).unwrap().unwrap().step, 2);
}

#[test]
fn a_saved_run_with_the_old_account_route_resumes_on_its_step_and_loses_the_column() {
    let t = Tree::new();
    let old = t.data().join("old-route.sqlite3");
    {
        let conn = t.conn();
        let uuid = user(&conn);
        conn.execute("DROP TABLE first_run_state", []).unwrap();
        conn.execute(
            "CREATE TABLE first_run_state (uuid TEXT PRIMARY KEY, step INTEGER NOT NULL DEFAULT 0, account TEXT, hours_set INTEGER NOT NULL DEFAULT 0, started_at TEXT NOT NULL, finished_at TEXT)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO first_run_state VALUES (?1, 2, 'steam', 1, '2026-10-16T10:00:00Z', NULL)", [&uuid]).unwrap();
        conn.execute("VACUUM INTO ?1", [old.to_str().unwrap()]).unwrap();
    }
    Connection::open(&old).unwrap().pragma_update(None, "user_version", 0).unwrap();
    let conn = crate::db::open(&old).unwrap();
    let columns: Vec<String> = conn.prepare("SELECT name FROM pragma_table_info('first_run_state')").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    assert_eq!(columns, ["uuid", "step", "hours_set", "started_at", "finished_at"]);
    let row = first_run_state::load(&conn, &user(&conn)).unwrap().unwrap();
    assert_eq!((row.step, row.hours_set, row.finished_at.clone()), (2, true, None));
    assert_eq!(FirstRunResume::from(Some(&row)).step, 2);
    let mut conn = conn;
    let r = set_step(&mut conn, &FirstRunDraft::default(), &t.data(), 3, None, None).unwrap();
    assert_eq!(r.step, 3);
}

#[test]
fn backup_leaves_the_state_out_and_delete_all_removes_it_with_the_database() {
    let t = Tree::new();
    let mut conn = t.conn();
    set_step(&mut conn, &FirstRunDraft::default(), &t.data(), 3, None, None).unwrap();
    let json = crate::backup::to_json(&crate::backup::build(&conn, "2026-10-16T10:00:00Z").unwrap()).unwrap();
    assert!(!json.contains("first_run") && !json.contains("hours_set"));
    drop(conn);

    let result = crate::delete_all::delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
    crate::db::allow_opens(&t.data().join("moth.sqlite3"));
    assert!(!t.data().join("moth.sqlite3").exists());
    let copy = Connection::open(&result.backup_db).unwrap();
    assert_eq!(copy.query_row("SELECT count(*) FROM first_run_state", [], |r| r.get::<_, i64>(0)).unwrap(), 1, "the safety copy is an exact copy of the database file");

    let fresh = t.conn();
    assert!(first_run_state::load(&fresh, &user(&fresh)).unwrap().is_none());
    assert!(due(&fresh));
}

/// A set another device made, as the sync brings it in.
fn their_set(conn: &Connection, device: &str, seq: u64, key: &str, value: serde_json::Value) {
    use moth_core::events::{Attribution, DeviceId, Event, EventId, Fact, Hlc, Payload};
    let id = EventId { device: DeviceId::new(device).unwrap(), seq };
    let (source, precision) = moth_core::events::sessions::classify(Some("manual"));
    let wall_ms = 1_900_000_000_000 + seq;
    let event = Event { id: id.clone(), hlc: Hlc { wall_ms, counter: 0, device: id.device.clone() }, source, precision, attribution: Attribution::Exact, schema: moth_core::events::CURRENT_SCHEMA, payload: Payload::Fact(Fact::Set { key: key.into(), value }), extra: Default::default(), payload_extra: Default::default() };
    crate::session_events::import_at(conn, &[event], wall_ms).unwrap();
}

#[test]
fn the_phone_steps_are_ordinals_nine_and_ten_and_write_no_hours() {
    let t = Tree::new();
    let mut conn = t.conn();
    let draft = FirstRunDraft::default();
    assert_eq!((Step::Sync.ordinal(), Step::PhoneGames.ordinal()), (9, 10));
    for step in [Step::Sync, Step::PhoneGames, Step::Stores, Step::Profile] {
        let r = set_step(&mut conn, &draft, &t.data(), step.ordinal(), None, None).unwrap();
        assert_eq!((r.step, r.hours_set), (step.ordinal(), false), "{step:?} comes before Evenings");
    }
    assert_eq!(prefs(&conn).hours_per_week, 4.0);
    assert_eq!(first_run_state::load(&conn, &user(&conn)).unwrap().unwrap().step, 8, "a closed phone run resumes on its saved step");
    assert!(set_step(&mut conn, &draft, &t.data(), 12, None, None).is_err());
}

#[test]
fn a_phone_paired_with_nothing_has_no_paired_block_and_finishes_on_the_default_as_a_seed() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    let view = build_first_run_view(&conn, &t.data(), &t.repo(), None).unwrap();
    assert!(view.paired.is_none());
    assert_eq!(view.phone_steps, [Step::Sync, Step::PhoneGames, Step::Stores, Step::Profile]);
    assert!(view.stores.tiles.iter().chain(&view.sources.tiles).all(|t| t.synced_from.is_none()));
    for step in [Step::Sync, Step::PhoneGames, Step::Stores, Step::Profile] {
        set_step(&mut conn, &draft, &t.data(), step.ordinal(), None, None).unwrap();
    }
    finish(&mut conn, &draft, &undo, &t.data(), &phone_finish()).unwrap();
    let after = prefs(&conn);
    assert_eq!((after.hours_per_week, after.onboarding_done, after.selected.len()), (8.0, true, 0), "every step skipped: done, 8 h a week, an empty queue");
    assert!(!crate::set_events::prefs_chosen(&conn).unwrap(), "the default is a seed, so a device paired later still wins");
    assert!(!due(&conn));
}

#[test]
fn a_paired_phone_names_the_pc_shows_what_came_over_and_finishes_on_the_synced_hours() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    crate::sync_peers::tests::theirs(&conn, "dpc", 1, 1_000_000);
    seed_library(&conn);
    let hours_key = moth_core::events::sets::pref_key("prefs_scalar", &["hours_per_week".to_string()]);
    their_set(&conn, "dpc", 2, &hours_key, serde_json::json!(12.0));
    their_set(&conn, "dpc", 3, &moth_core::events::sets::pref_key("profile", &["name".to_string()]), serde_json::json!("Mira"));
    crate::set_events::apply_remote(&conn, &user(&conn)).unwrap();

    let view = build_first_run_view(&conn, &t.data(), &t.repo(), None).unwrap();
    let paired = view.paired.as_ref().expect("the other device in the log is a paired device");
    let pc = crate::sync_peers::roster(&conn, chrono::Utc::now().timestamp()).unwrap().peers[0].name.clone();
    assert_eq!(paired.device_name, pc);
    assert_eq!(paired.games, 11);
    assert_eq!(paired.name_from.as_deref(), Some(format!("Synced from {pc}").as_str()), "the name came over from the PC");
    assert_eq!(paired.avatar_from, None);
    let steam = view.stores.tiles.iter().find(|t| t.id == "steam").unwrap();
    assert_eq!((steam.synced_from.as_deref(), steam.synced_line.as_deref()), (Some(pc.as_str()), Some("11 games")), "Steam is not signed in here, its games came over");

    finish(&mut conn, &draft, &undo, &t.data(), &phone_finish()).unwrap();
    assert_eq!(prefs(&conn).hours_per_week, 12.0);
    assert_eq!(crate::set_events::profile_writer(&conn, "name").unwrap().as_deref(), Some("dpc"), "finishing writes no name of its own");
}

#[test]
fn a_device_paired_a_moment_ago_counts_before_anything_came_over() {
    let t = Tree::new();
    let conn = t.conn();
    crate::sync_peers::note_paired(&conn, "dnewpc", "Mira's PC").unwrap();
    let view = build_first_run_view(&conn, &t.data(), &t.repo(), None).unwrap();
    let paired = view.paired.expect("paired, nothing synced yet");
    assert_eq!((paired.device_name.as_str(), paired.phase, paired.games), ("Mira's PC", moth_core::first_run::PairedPhase::Paired, 0));
    assert_eq!(paired.title, "Paired with Mira's PC");
}

fn week_key() -> String {
    moth_core::events::sets::pref_key("prefs_scalar", &["week_start".to_string()])
}

fn hours_key() -> String {
    moth_core::events::sets::pref_key("prefs_scalar", &["hours_per_week".to_string()])
}

fn writer_of(conn: &Connection, key: &str) -> Option<String> {
    crate::session_events::latest_event_of(conn, key).unwrap().map(|id| moth_core::events::sessions::owner_of(id.device.as_str()).to_string())
}

/// The PC's chosen 12 h and Sunday, and its name for the person, come over once the phone has paired.
fn pc_profile_arrives(conn: &Connection) {
    crate::sync_peers::tests::theirs(conn, "dpc", 1, 1_000_000);
    their_set(conn, "dpc", 2, &hours_key(), serde_json::json!(12.0));
    their_set(conn, "dpc", 3, &week_key(), serde_json::json!("sunday"));
    their_set(conn, "dpc", 4, &moth_core::events::sets::pref_key("profile", &["name".to_string()]), serde_json::json!("Mira"));
    their_set(conn, "dpc", 5, &moth_core::events::sets::pref_key("prefs_scalar", &["onboarding_done".to_string()]), serde_json::json!(1));
    crate::set_events::apply_remote(conn, &user(conn)).unwrap();
}

#[test]
fn a_paired_phone_keeps_the_pc_profile_and_hours_through_finish_and_undo() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    set_step(&mut conn, &draft, &t.data(), Step::Sync.ordinal(), None, None).unwrap();
    pc_profile_arrives(&conn);
    assert!(prefs(&conn).onboarding_done && due(&conn), "the PC's finished setup does not end this phone's run");
    for step in [Step::PhoneGames, Step::Stores, Step::Profile] {
        set_step(&mut conn, &draft, &t.data(), step.ordinal(), None, None).unwrap();
    }
    for sent in [args(&[], false, 12, "sunday"), phone_finish()] {
        let done = finish(&mut conn, &draft, &undo, &t.data(), &sent).unwrap();
        assert!(!due(&conn));
        undo_all(&mut conn, &undo, &done.undo);
        let back = prefs(&conn);
        assert!(due(&conn), "Undo reopens setup");
        assert_eq!((back.hours_per_week, back.week_start.as_str()), (12.0, "sunday"), "Undo puts no pre-pairing default over the PC's choice");
        assert!(crate::set_events::prefs_chosen(&conn).unwrap());
        assert_eq!((writer_of(&conn, &hours_key()).as_deref(), writer_of(&conn, &week_key()).as_deref()), (Some("dpc"), Some("dpc")));
        assert_eq!(repo::load_profile(&conn).unwrap().display_name.as_deref(), Some("Mira"));
        assert_eq!(crate::set_events::profile_writer(&conn, "name").unwrap().as_deref(), Some("dpc"));
        set_step(&mut conn, &draft, &t.data(), Step::Profile.ordinal(), None, None).unwrap();
    }
}

#[test]
fn the_phone_finish_keeps_hours_a_paired_device_chose_after_the_view_was_built() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    crate::sync_peers::note_paired(&conn, "dpc", "Mira's PC").unwrap();
    for step in [Step::Sync, Step::PhoneGames, Step::Stores, Step::Profile] {
        set_step(&mut conn, &draft, &t.data(), step.ordinal(), None, None).unwrap();
    }
    let stale = build_first_run_view(&conn, &t.data(), &t.repo(), None).unwrap();
    assert_eq!(stale.evenings.stepper.hours, 8, "the view was built before the PC's hours came");
    pc_profile_arrives(&conn);
    finish(&mut conn, &draft, &undo, &t.data(), &phone_finish()).unwrap();
    let after = prefs(&conn);
    assert_eq!((after.hours_per_week, after.week_start.as_str(), after.onboarding_done), (12.0, "sunday", true));
    assert_eq!((writer_of(&conn, &hours_key()).as_deref(), writer_of(&conn, &week_key()).as_deref()), (Some("dpc"), Some("dpc")), "the phone wrote no hours of its own");
}

/// A set another device made at `wall_ms`, as the sync brings it in. Near-now walls keep this device's later writes the newest in the log.
fn their_set_at(conn: &Connection, device: &str, seq: u64, key: &str, value: serde_json::Value, wall_ms: u64) {
    use moth_core::events::{Attribution, DeviceId, Event, EventId, Fact, Hlc, Payload};
    let id = EventId { device: DeviceId::new(device).unwrap(), seq };
    let (source, precision) = moth_core::events::sessions::classify(Some("manual"));
    let event = Event { id: id.clone(), hlc: Hlc { wall_ms, counter: 0, device: id.device.clone() }, source, precision, attribution: Attribution::Exact, schema: moth_core::events::CURRENT_SCHEMA, payload: Payload::Fact(Fact::Set { key: key.into(), value }), extra: Default::default(), payload_extra: Default::default() };
    crate::session_events::import_at(conn, &[event], wall_ms).unwrap();
    crate::set_events::apply_remote(conn, &user(conn)).unwrap();
}

fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis() as u64
}

fn hours_and_week(conn: &Connection) -> (f64, String) {
    let p = prefs(conn);
    (p.hours_per_week, p.week_start)
}

#[test]
fn undo_after_a_replay_goes_back_to_hours_chosen_here_after_an_older_choice_on_the_phone() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    seed_library(&conn);
    their_set_at(&conn, "dphone", 1, &hours_key(), serde_json::json!(6.0), now_ms() - 60_000);
    assert_eq!(prefs(&conn).hours_per_week, 6.0);
    let mut p = prefs(&conn);
    p.hours_per_week = 10.0;
    repo::save_prefs(&conn, &user(&conn), &p).unwrap();
    assert_eq!(writer_of(&conn, &hours_key()).as_deref(), Some(crate::session_events::device_id(&conn).unwrap().as_str()), "Settings here wrote the newest hours");

    replay(&mut conn, &draft).unwrap();
    set_step(&mut conn, &draft, &t.data(), Step::Evenings.ordinal(), Some(14), Some("monday")).unwrap();
    let done = finish(&mut conn, &draft, &undo, &t.data(), &args(&[], false, 14, "monday")).unwrap();
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(hours_and_week(&conn), (10.0, "monday".to_string()), "the phone's older 6 does not keep the run's 14");
}

#[test]
fn undo_puts_back_the_hours_a_paired_device_chose_during_the_run() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    seed_library(&conn);
    set_step(&mut conn, &draft, &t.data(), Step::Hello.ordinal(), None, None).unwrap();
    assert_eq!(prefs(&conn).hours_per_week, 4.0);
    their_set_at(&conn, "dpc", 1, &hours_key(), serde_json::json!(12.0), now_ms());
    assert_eq!(prefs(&conn).hours_per_week, 12.0);
    set_step(&mut conn, &draft, &t.data(), Step::Evenings.ordinal(), Some(14), Some("monday")).unwrap();
    let done = finish(&mut conn, &draft, &undo, &t.data(), &args(&[], false, 14, "monday")).unwrap();
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(hours_and_week(&conn), (12.0, "monday".to_string()), "Undo leaves the PC's 12, not the run's 14 or the 4 from before");
    assert!(crate::set_events::prefs_chosen(&conn).unwrap(), "the 12 stays a choice");
}

/// The old one-array row an older build writes, holding `hours` and Monday.
fn old_build_row(conn: &Connection, device: &str, hours: f64) {
    let legacy = moth_core::events::sets::pref_key("prefs", &[]);
    their_set_at(conn, device, 1, &legacy, serde_json::json!([hours, "main", "name", null, 4, null, 0, "monday"]), now_ms());
}

#[test]
fn an_old_build_row_holding_the_default_hours_does_not_turn_off_undo() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    seed_library(&conn);
    set_step(&mut conn, &draft, &t.data(), Step::Hello.ordinal(), None, None).unwrap();
    old_build_row(&conn, "dold", 4.0);
    set_step(&mut conn, &draft, &t.data(), Step::Evenings.ordinal(), Some(14), Some("sunday")).unwrap();
    let done = finish(&mut conn, &draft, &undo, &t.data(), &args(&[], false, 14, "sunday")).unwrap();
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(hours_and_week(&conn), (4.0, "monday".to_string()));
}

#[test]
fn hours_an_old_build_chose_during_a_phone_run_stay_through_undo() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    set_step(&mut conn, &draft, &t.data(), Step::Sync.ordinal(), None, None).unwrap();
    old_build_row(&conn, "dold", 9.0);
    for step in [Step::PhoneGames, Step::Stores, Step::Profile] {
        set_step(&mut conn, &draft, &t.data(), step.ordinal(), None, None).unwrap();
    }
    let done = finish(&mut conn, &draft, &undo, &t.data(), &phone_finish()).unwrap();
    assert_eq!(prefs(&conn).hours_per_week, 9.0);
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(prefs(&conn).hours_per_week, 9.0, "Undo puts no 4 over the old build's choice");
}

#[test]
fn after_a_device_id_switch_undo_keeps_the_runs_own_choice_and_never_a_default() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    seed_library(&conn);
    set_step(&mut conn, &draft, &t.data(), Step::Hello.ordinal(), None, None).unwrap();
    set_step(&mut conn, &draft, &t.data(), Step::Evenings.ordinal(), Some(14), Some("sunday")).unwrap();
    let old = crate::session_events::device_id(&conn).unwrap();
    crate::device_sync::switch_shared_id(&conn, old).unwrap();
    let done = finish(&mut conn, &draft, &undo, &t.data(), &args(&[], false, 14, "sunday")).unwrap();
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(hours_and_week(&conn), (14.0, "sunday".to_string()), "the old id's sets read as another device's choice, so Undo leaves them");
    assert!(crate::set_events::prefs_chosen(&conn).unwrap());
}

/// A session another phone recorded, so the roster knows it as a phone that has synced.
fn phone_played(conn: &Connection, device: &str) {
    use moth_core::events::{Attribution, DeviceId, Event, EventId, Fact, Hlc, Payload};
    let id = EventId { device: DeviceId::new(device).unwrap(), seq: 1 };
    let state = moth_core::events::sessions::SessionState { appid: "730".into(), start: "2026-10-01T20:00:00+02:00".into(), end: None, minutes: Some(5.0), source: Some("android_usage".into()), flagged: false, note: None, edited: false, kind: "auto".into(), place: None, recovered: false, clock_off: None, clock_kept: false };
    let (source, precision) = moth_core::events::sessions::classify(Some("android_usage"));
    let event = Event { id: id.clone(), hlc: Hlc { wall_ms: 1_000_000, counter: 0, device: id.device.clone() }, source, precision, attribution: Attribution::Exact, schema: moth_core::events::CURRENT_SCHEMA, payload: Payload::Fact(Fact::SessionRecorded(state.into())), extra: Default::default(), payload_extra: Default::default() };
    crate::session_events::import_at(conn, &[event], 1_000_000).unwrap();
}

#[test]
fn a_waiting_device_shows_its_own_kind_and_never_outranks_a_device_that_synced() {
    let t = Tree::new();
    let conn = t.conn();
    crate::sync_peers::note_paired(&conn, "ddeck", "Steam Deck").unwrap();
    crate::sync_peers::note_paired_kind(&conn, "ddeck", moth_core::pairing::preview::DeviceKind::Deck).unwrap();
    let view = build_first_run_view(&conn, &t.data(), &t.repo(), None).unwrap();
    assert_eq!(view.paired.expect("paired a moment ago").other_device.icon, moth_core::pairing::preview::DeviceKind::Deck.icon());

    phone_played(&conn, "dsynced");
    let view = build_first_run_view(&conn, &t.data(), &t.repo(), None).unwrap();
    let roster = crate::sync_peers::roster(&conn, chrono::Utc::now().timestamp()).unwrap();
    assert_eq!(roster.peers[0].kind, moth_core::sync_status::Kind::Android);
    assert_eq!(view.paired.expect("paired").device_name, roster.peers[0].name, "a phone that already synced is named before a Deck paired a moment ago");
}

/// The old one-array row an older build writes, holding `hours` and `week`, dated `wall_ms`.
fn old_build_row_at(conn: &Connection, device: &str, hours: f64, week: &str, wall_ms: u64) {
    let legacy = moth_core::events::sets::pref_key("prefs", &[]);
    their_set_at(conn, device, 1, &legacy, serde_json::json!([hours, "main", "name", null, 4, null, 0, week]), wall_ms);
}

fn settings_here(conn: &Connection, hours: f64) {
    let mut p = prefs(conn);
    p.hours_per_week = hours;
    repo::save_prefs(conn, &user(conn), &p).unwrap();
    assert_eq!(writer_of(conn, &hours_key()).as_deref(), Some(crate::session_events::device_id(conn).unwrap().as_str()), "the column has a set of its own, made here");
}

#[test]
fn an_old_build_choice_during_a_phone_rerun_stays_through_undo_over_hours_chosen_here() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    settings_here(&conn, 6.0);
    replay(&mut conn, &draft).unwrap();
    set_step(&mut conn, &draft, &t.data(), Step::Sync.ordinal(), None, None).unwrap();
    old_build_row_at(&conn, "dold", 9.0, "monday", now_ms() + 5);
    assert_eq!(prefs(&conn).hours_per_week, 9.0, "the newer old-build row holds the column over the set made here");
    for step in [Step::PhoneGames, Step::Stores, Step::Profile] {
        set_step(&mut conn, &draft, &t.data(), step.ordinal(), None, None).unwrap();
    }
    let done = finish(&mut conn, &draft, &undo, &t.data(), &phone_finish()).unwrap();
    assert_eq!(prefs(&conn).hours_per_week, 9.0);
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(prefs(&conn).hours_per_week, 9.0, "Undo puts no older 6 over the old build's 9");
}

#[test]
fn undo_on_a_pc_puts_back_the_hours_an_old_build_chose_during_the_run() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    seed_library(&conn);
    set_step(&mut conn, &draft, &t.data(), Step::Hello.ordinal(), None, None).unwrap();
    old_build_row_at(&conn, "dold", 9.0, "monday", now_ms());
    assert_eq!(prefs(&conn).hours_per_week, 9.0);
    set_step(&mut conn, &draft, &t.data(), Step::Evenings.ordinal(), Some(14), Some("monday")).unwrap();
    let done = finish(&mut conn, &draft, &undo, &t.data(), &args(&[], false, 14, "monday")).unwrap();
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(hours_and_week(&conn), (9.0, "monday".to_string()), "Undo takes the run's 14 back to the old build's 9, not the 4 from before");
}

#[test]
fn an_old_build_row_carrying_the_baseline_hours_is_not_taken_for_a_choice_of_them() {
    let t = Tree::new();
    let mut conn = t.conn();
    let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
    settings_here(&conn, 10.0);
    replay(&mut conn, &draft).unwrap();
    set_step(&mut conn, &draft, &t.data(), Step::Sync.ordinal(), None, None).unwrap();
    their_set_at(&conn, "dpc", 1, &hours_key(), serde_json::json!(12.0), now_ms() + 5);
    old_build_row_at(&conn, "dold", 10.0, "sunday", now_ms() + 10);
    assert_eq!(hours_and_week(&conn), (10.0, "sunday".to_string()), "the old build changed the week start and carried the hours along");
    for step in [Step::PhoneGames, Step::Stores, Step::Profile] {
        set_step(&mut conn, &draft, &t.data(), step.ordinal(), None, None).unwrap();
    }
    let done = finish(&mut conn, &draft, &undo, &t.data(), &phone_finish()).unwrap();
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(hours_and_week(&conn), (12.0, "sunday".to_string()), "the PC's 12 is the newest choice of hours; the old build's week start stays");
}

#[test]
fn undo_after_a_restart_mid_run_still_goes_back_to_the_hours_from_before_the_run() {
    let t = Tree::new();
    let mut conn = t.conn();
    let undo = UndoStore::default();
    seed_library(&conn);
    settings_here(&conn, 10.0);
    let draft = FirstRunDraft::default();
    replay(&mut conn, &draft).unwrap();
    set_step(&mut conn, &draft, &t.data(), Step::Evenings.ordinal(), Some(14), Some("sunday")).unwrap();
    let restarted = FirstRunDraft::default();
    let done = finish(&mut conn, &restarted, &undo, &t.data(), &args(&[], false, 14, "sunday")).unwrap();
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(hours_and_week(&conn), (10.0, "monday".to_string()), "the kept baseline outlives the restart");

    let next = FirstRunDraft::default();
    replay(&mut conn, &next).unwrap();
    settings_here(&conn, 7.0);
    set_step(&mut conn, &next, &t.data(), Step::Evenings.ordinal(), Some(20), Some("monday")).unwrap();
    let done = finish(&mut conn, &FirstRunDraft::default(), &undo, &t.data(), &args(&[], false, 20, "monday")).unwrap();
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(prefs(&conn).hours_per_week, 7.0, "a new run keeps a new baseline, never the last run's");
}

#[test]
fn undo_keeps_the_pc_hours_when_an_old_build_row_ties_with_them_and_its_device_sorts_after() {
    for old_device in ["dzz", "daa"] {
        let t = Tree::new();
        let mut conn = t.conn();
        let (draft, undo) = (FirstRunDraft::default(), UndoStore::default());
        settings_here(&conn, 6.0);
        replay(&mut conn, &draft).unwrap();
        set_step(&mut conn, &draft, &t.data(), Step::Sync.ordinal(), None, None).unwrap();
        let tie = now_ms() + 5;
        their_set_at(&conn, "dpc", 1, &hours_key(), serde_json::json!(12.0), tie);
        old_build_row_at(&conn, old_device, 9.0, "monday", tie);
        assert_eq!(prefs(&conn).hours_per_week, 12.0, "on an equal stamp the column's own set holds it ({old_device})");
        for step in [Step::PhoneGames, Step::Stores, Step::Profile] {
            set_step(&mut conn, &draft, &t.data(), step.ordinal(), None, None).unwrap();
        }
        let done = finish(&mut conn, &draft, &undo, &t.data(), &phone_finish()).unwrap();
        assert_eq!(prefs(&conn).hours_per_week, 12.0);
        undo_all(&mut conn, &undo, &done.undo);
        assert_eq!(prefs(&conn).hours_per_week, 12.0, "Undo leaves the value the table shows, not the tied old row's 9 ({old_device})");
    }
}

#[test]
fn a_step_written_after_finish_keeps_no_baseline_for_the_next_run() {
    let t = Tree::new();
    let mut conn = t.conn();
    let undo = UndoStore::default();
    seed_library(&conn);
    settings_here(&conn, 10.0);
    let draft = FirstRunDraft::default();
    replay(&mut conn, &draft).unwrap();
    set_step(&mut conn, &draft, &t.data(), Step::Evenings.ordinal(), Some(14), Some("monday")).unwrap();
    let done = finish(&mut conn, &draft, &undo, &t.data(), &args(&[], false, 14, "monday")).unwrap();
    set_step(&mut conn, &draft, &t.data(), Step::StartsTonight.ordinal(), None, None).unwrap();
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(prefs(&conn).hours_per_week, 10.0);

    let restarted = FirstRunDraft::default();
    set_step(&mut conn, &restarted, &t.data(), Step::Evenings.ordinal(), Some(15), Some("monday")).unwrap();
    let done = finish(&mut conn, &restarted, &undo, &t.data(), &args(&[], false, 15, "monday")).unwrap();
    undo_all(&mut conn, &undo, &done.undo);
    assert_eq!(prefs(&conn).hours_per_week, 10.0, "Undo goes back to the hours from before the run, not to a baseline a stray step saved after Finish");
}

#[test]
fn a_paired_device_that_never_sends_anything_stops_counting_as_on_its_way() {
    let t = Tree::new();
    let conn = t.conn();
    crate::sync_peers::note_paired(&conn, "dgone", "Old laptop").unwrap();
    let now = chrono::Utc::now().timestamp();
    assert_eq!(crate::sync_peers::waiting_peers(&conn, now).unwrap().len(), 1, "a moment after pairing it is on its way");
    assert!(crate::sync_peers::waiting_peers(&conn, now + 31 * 60).unwrap().is_empty(), "half an hour later with nothing sent, it no longer counts");

    conn.execute("DELETE FROM install WHERE key = 'peer_paired_at:dgone'", []).unwrap();
    assert!(crate::sync_peers::waiting_peers(&conn, now).unwrap().is_empty(), "a pairing an older build made keeps no time, so it never counts as on its way");
}
