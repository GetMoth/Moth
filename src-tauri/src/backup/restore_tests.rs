use super::*;
use crate::imported_hours;
use crate::repo;
use crate::undo::UndoEntry;
use rusqlite::Connection;
use crate::backup::test_support::*;
use rusqlite::params;

#[test]
fn wishlist_days_round_trip_through_a_backup_and_the_earlier_day_wins_on_restore() {
    let a = db();
    let ua = repo::current_user(&a).unwrap();
    let mut prefs = repo::load_prefs(&a, &ua).unwrap();
    prefs.wishlist = vec!["30".into(), "40".into()];
    prefs.wishlist_added.insert("30".into(), "2026-03-03".into());
    prefs.wishlist_added.insert("40".into(), "2026-05-05".into());
    repo::save_prefs(&a, &ua, &prefs).unwrap();
    let text = to_json(&build(&a, "2026-10-15T10:00:00+02:00").unwrap()).unwrap();
    let b = db();
    let ub = repo::current_user(&b).unwrap();
    let mut here = repo::load_prefs(&b, &ub).unwrap();
    here.wishlist = vec!["40".into()];
    here.wishlist_added.insert("40".into(), "2026-01-01".into());
    repo::save_prefs(&b, &ub, &here).unwrap();
    restore(&b, &parse(&text).unwrap(), "2026-10-15").unwrap();
    let got = repo::load_prefs(&b, &ub).unwrap();
    assert_eq!((got.wishlist_added.get("30").map(String::as_str), got.wishlist_added.get("40").map(String::as_str)), (Some("2026-03-03"), Some("2026-01-01")));
    let old: Prefs = serde_json::from_str(r#"{"wishlist":["30"]}"#).unwrap();
    assert!(old.wishlist_added.is_empty());
}

#[test]
fn a_backup_round_trips_and_a_second_restore_adds_nothing() {
    let a = db();
    repo::insert_local_game(&a, "local:celeste", "Celeste").unwrap();
    add_session(&a, "local:celeste", "2026-08-01T20:00:00+02:00");
    add_session(&a, "local:celeste", "2026-08-02T20:00:00+02:00");
    let uuid = repo::current_user(&a).unwrap();
    imported_hours::upsert(&a, &uuid, &ImportedRow { appid: "local:celeste".into(), hours: 7.5, source: "csv".into(), imported_at: "2026-10-01".into() }).unwrap();
    let mut prefs = repo::load_prefs(&a, &uuid).unwrap();
    prefs.completed.insert("local:celeste".into(), "2026-08-03".into());
    repo::save_prefs(&a, &uuid, &prefs).unwrap();
    repo::set_settings_toggle(&a, &uuid, "share_hours", true).unwrap();
    let text = to_json(&build(&a, "2026-10-14T10:00:00+02:00").unwrap()).unwrap();

    let b = db();
    let doc = parse(&text).unwrap();
    let (summary, _) = restore(&b, &doc, "2026-10-14").unwrap();
    assert_eq!((summary.sessions_added, summary.added_games, summary.settings_restored, summary.hours_imported), (2, 1, 1, 7.5));
    assert_eq!(repo::load_sessions(&b).unwrap().len(), 2);
    let ub = repo::current_user(&b).unwrap();
    assert_eq!(repo::load_prefs(&b, &ub).unwrap().completed["local:celeste"], "2026-08-03");
    assert_eq!(imported_hours::load_by_appid(&b, &ub).unwrap()["local:celeste"], 7.5);

    let (again, _) = restore(&b, &doc, "2026-10-14").unwrap();
    assert_eq!((again.sessions_added, again.sessions_duplicate, again.added_games, again.settings_restored), (0, 2, 0, 0));
    assert_eq!(repo::load_sessions(&b).unwrap().len(), 2);
}

#[test]
fn undo_removes_exactly_what_the_restore_added() {
    let a = db();
    repo::insert_local_game(&a, "local:x", "X").unwrap();
    add_session(&a, "local:x", "2026-08-01T20:00:00+02:00");
    let ua = repo::current_user(&a).unwrap();
    repo::set_settings_toggle(&a, &ua, "share_dropped", true).unwrap();
    let mut p = repo::load_prefs(&a, &ua).unwrap();
    p.hidden.push("local:x".into());
    repo::save_prefs(&a, &ua, &p).unwrap();
    let doc = parse(&to_json(&build(&a, "t").unwrap()).unwrap()).unwrap();

    let mut b = db();
    add_session(&b, "local:keep", "2026-07-01T20:00:00+02:00");
    let (_, undo) = restore(&b, &doc, "now").unwrap();
    assert_eq!(repo::load_sessions(&b).unwrap().len(), 2);
    crate::undo::apply(&mut b, undo).unwrap();
    let left = repo::load_sessions(&b).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].appid, "local:keep");
    let ub = repo::current_user(&b).unwrap();
    assert!(repo::load_prefs(&b, &ub).unwrap().hidden.is_empty());
    let held: i64 = b.query_row("SELECT count(*) FROM settings_toggles WHERE uuid = ?1 AND key = 'share_dropped'", [&ub], |r| r.get(0)).unwrap();
    assert_eq!(held, 0);
    assert!(crate::set_events::recorded_matches_lists(&b).unwrap());
    assert!(!known_appids(&b).unwrap().contains("local:x"));
}

#[test]
fn a_name_guessed_from_the_id_on_restore_is_only_a_seed_so_a_real_name_from_another_device_wins() {
    let a = db();
    add_session(&a, "local:celeste", "2026-08-01T20:00:00+02:00");
    let doc = build(&a, "2026-10-14T10:00:00+02:00").unwrap();
    let b = db();
    restore(&b, &doc, "2026-10-14").unwrap();
    let name = |c: &Connection| c.query_row("SELECT name FROM local_games WHERE appid = 'local:celeste'", [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(name(&b), "celeste");
    crate::set_events::sync_lists(&b).unwrap();
    assert!(!crate::set_events::chosen_value_holds(&b, "pref:local_games:local:celeste").unwrap());
}

#[test]
fn restoring_again_after_the_name_was_removed_brings_the_game_back() {
    let a = db();
    add_session(&a, "local:celeste", "2026-08-01T20:00:00+02:00");
    let doc = build(&a, "2026-10-14T10:00:00+02:00").unwrap();
    let b = db();
    restore(&b, &doc, "2026-10-14").unwrap();
    let ub = repo::current_user(&b).unwrap();
    crate::set_events::put(&b, &ub, "local_games", &["local:celeste"], None).unwrap();
    b.execute("DELETE FROM sessions", []).unwrap();
    assert!(!known_appids(&b).unwrap().contains("local:celeste"));
    restore(&b, &doc, "2026-10-15").unwrap();
    assert!(known_appids(&b).unwrap().contains("local:celeste"));
    crate::set_events::sync_lists(&b).unwrap();
    assert!(crate::set_events::recorded_matches_lists(&b).unwrap());
}

#[test]
fn restoring_again_after_undo_brings_back_a_game_the_backup_names() {
    let a = db();
    repo::insert_local_game(&a, "local:celeste", "Celeste").unwrap();
    add_session(&a, "local:celeste", "2026-08-01T20:00:00+02:00");
    let doc = build(&a, "2026-10-14T10:00:00+02:00").unwrap();
    let b = db();
    restore(&b, &doc, "2026-10-14").unwrap();
    let ub = repo::current_user(&b).unwrap();
    crate::set_events::put(&b, &ub, "local_games", &["local:celeste"], None).unwrap();
    b.execute("DELETE FROM sessions", []).unwrap();
    restore(&b, &doc, "2026-10-15").unwrap();
    assert!(known_appids(&b).unwrap().contains("local:celeste"));
}

#[test]
fn a_named_game_whose_name_was_removed_and_has_no_sessions_is_not_counted_as_added() {
    let a = db();
    repo::insert_local_game(&a, "local:hades", "Hades").unwrap();
    let doc = build(&a, "2026-10-14T10:00:00+02:00").unwrap();
    let b = db();
    restore(&b, &doc, "2026-10-14").unwrap();
    crate::set_events::put(&b, &repo::current_user(&b).unwrap(), "local_games", &["local:hades"], None).unwrap();
    let (summary, _) = restore(&b, &doc, "2026-10-15").unwrap();
    assert_eq!(summary.added_games, 0);
    assert!(!known_appids(&b).unwrap().contains("local:hades"));
}

#[test]
fn a_game_id_holding_the_key_separator_is_skipped_with_a_line() {
    let a = db();
    add_session(&a, "local:celeste", "2026-08-01T20:00:00+02:00");
    let mut doc = build(&a, "2026-10-14T10:00:00+02:00").unwrap();
    doc.games.push(BackupGame { appid: "local:bad\u{1f}id".into(), name: "Bad".into() });
    let mut s = doc.sessions[0].clone();
    s.appid = "local:worse\u{1f}id".into();
    doc.sessions.push(s);
    let b = db();
    let (summary, _) = restore(&b, &doc, "2026-10-14").unwrap();
    assert_eq!(summary.sessions_added, 1);
    assert!(known_appids(&b).unwrap().iter().all(|id| !id.contains('\u{1f}')));
    assert!(summary.skipped.iter().any(|r| r.reason.contains("control character")), "{:?}", summary.skipped);
}

#[test]
fn remembered_choices_travel_in_a_backup_except_those_about_another_computer_and_undo_removes_them() {
    use moth_core::choices::{game_scope, ChoiceKind};
    let a = db();
    crate::choice::rules::remember(&a, ChoiceKind::PsnAccount, &game_scope("7"), "keep_both").unwrap();
    crate::choice::rules::remember(&a, ChoiceKind::SeveralRunning, &game_scope("7"), "this").unwrap();
    let doc = parse(&to_json(&build(&a, "t").unwrap()).unwrap()).unwrap();
    assert_eq!(doc.choice_rules.len(), 2);
    let b = db();
    let (_, undo) = restore(&b, &doc, "now").unwrap();
    let held = crate::choice::rules::list(&b).unwrap();
    assert_eq!((held.len(), held[0].kind, held[0].choice.as_str()), (1, ChoiceKind::PsnAccount, "keep_both"));
    let UndoEntry::Many(entries) = undo else { panic!("a restore undoes as one group") };
    let added = entries.iter().find_map(|e| if let UndoEntry::ChoiceRules { added } = e { Some(added.clone()) } else { None }).unwrap();
    remove_choices(&b, &added).unwrap();
    assert!(crate::choice::rules::list(&b).unwrap().is_empty());
    assert!(crate::set_events::drift(&b).unwrap().iter().all(|(_, keys)| keys.is_empty()));
}

#[test]
fn undoing_a_restores_settings_removes_them_through_the_log() {
    let a = db();
    let ua = repo::current_user(&a).unwrap();
    repo::set_settings_toggle(&a, &ua, "share_dropped", true).unwrap();
    let doc = parse(&to_json(&build(&a, "t").unwrap()).unwrap()).unwrap();

    let b = db();
    let ub = repo::current_user(&b).unwrap();
    let (_, undo) = restore(&b, &doc, "now").unwrap();
    let key = moth_core::events::sets::pref_key("settings_toggles", &["share_dropped".to_string()]);
    let logged = |b: &Connection| crate::session_events::present_prefix(b, &key, |s| s.to_string()).unwrap().contains_key(&key);
    assert!(logged(&b));
    let UndoEntry::Many(entries) = undo else { panic!("a restore undoes as one group") };
    let (toggles, values) = entries.iter().find_map(|e| if let UndoEntry::SettingsAdded { toggles, values, .. } = e { Some((toggles.clone(), values.clone())) } else { None }).unwrap();
    remove_settings(&b, &ub, &toggles, &values).unwrap();
    let held: i64 = b.query_row("SELECT count(*) FROM settings_toggles WHERE uuid = ?1 AND key = 'share_dropped'", [&ub], |r| r.get(0)).unwrap();
    assert_eq!(held, 0);
    assert!(!logged(&b));
    assert!(crate::set_events::drift(&b).unwrap().iter().all(|(_, keys)| keys.is_empty()));
}

#[test]
fn same_game_links_and_ignored_programs_round_trip_and_undo_and_old_files_lack_them() {
    let a = db();
    repo::insert_local_game(&a, "local:a", "A").unwrap();
    repo::insert_local_game(&a, "local:b", "B").unwrap();
    crate::set_events::put_identity(&a, "local:a", Some("local:b")).unwrap();
    crate::set_events::put(&a, "", "ignored_processes", &["launcher.exe"], Some(serde_json::Value::from(1))).unwrap();
    let doc = parse(&to_json(&build(&a, "t").unwrap()).unwrap()).unwrap();
    assert_eq!((doc.game_identity.len(), doc.ignored_processes.clone()), (1, vec!["launcher.exe".to_string()]));

    let b = db();
    repo::insert_local_game(&b, "local:a", "A").unwrap();
    repo::insert_local_game(&b, "local:b", "B").unwrap();
    let (summary, undo) = restore(&b, &doc, "now").unwrap();
    assert_eq!(summary.library_items_restored, 2);
    assert_eq!(repo::load_identities(&b).unwrap().get("local:a").map(String::as_str), Some("local:b"));
    assert_eq!(ignored_programs(&b).unwrap(), ["launcher.exe"]);
    let (again, _) = restore(&b, &doc, "now").unwrap();
    assert_eq!(again.library_items_restored, 0);

    let mut conn = b;
    crate::undo::apply(&mut conn, undo).unwrap();
    assert!(repo::load_identities(&conn).unwrap().is_empty() && ignored_programs(&conn).unwrap().is_empty());

    let old = parse(&format!("{{\"format\":\"{FORMAT}\",\"version\":1}}")).unwrap();
    assert!(old.game_identity.is_empty() && old.ignored_processes.is_empty());
}

#[test]
fn dismissed_fill_questions_and_kept_long_sessions_round_trip_and_undo() {
    let a = db();
    repo::insert_local_game(&a, "local:a", "A").unwrap();
    add_session(&a, "local:a", "2026-10-01T20:00:00+02:00");
    let ua = repo::current_user(&a).unwrap();
    crate::set_events::put(&a, "", "fill_hours_dismissed", &["local:a"], Some(serde_json::Value::from(1))).unwrap();
    crate::set_events::put(&a, &ua, "session_checks", &["2026-10-01T20:00:00+02:00"], Some(serde_json::Value::from("keep"))).unwrap();
    let doc = parse(&to_json(&build(&a, "t").unwrap()).unwrap()).unwrap();
    assert_eq!((doc.dismissed_fills.clone(), doc.kept_sessions.clone()), (vec!["local:a".to_string()], vec!["2026-10-01T20:00:00+02:00".to_string()]));

    let b = db();
    let ub = repo::current_user(&b).unwrap();
    let (summary, undo) = restore(&b, &doc, "now").unwrap();
    assert_eq!(dismissed_fills(&b).unwrap(), ["local:a"]);
    assert_eq!(kept_sessions(&b, &ub).unwrap(), ["2026-10-01T20:00:00+02:00"]);
    assert_eq!(summary.library_items_restored, 2);
    assert_eq!(restore(&b, &doc, "now").unwrap().0.library_items_restored, 0, "a second restore adds nothing");
    let mut conn = b;
    crate::undo::apply(&mut conn, undo).unwrap();
    assert!(dismissed_fills(&conn).unwrap().is_empty() && kept_sessions(&conn, &ub).unwrap().is_empty());
    let old = parse(&format!("{{\"format\":\"{FORMAT}\",\"version\":1}}")).unwrap();
    assert!(old.dismissed_fills.is_empty() && old.kept_sessions.is_empty());
}

#[test]
fn the_notification_permission_answer_is_neither_exported_nor_restored() {
    let a = db();
    let ua = repo::current_user(&a).unwrap();
    a.execute("INSERT INTO settings_values (uuid, key, value) VALUES (?1, 'notif_permission', 'granted')", [&ua]).unwrap();
    let doc = build(&a, "t").unwrap();
    assert!(!to_json(&doc).unwrap().contains("notif_permission"));
    let mut tampered = BackupDoc { format: FORMAT.into(), ..Default::default() };
    tampered.settings.values.insert("notif_permission".into(), "granted".into());
    let b = db();
    let (summary, _) = restore(&b, &tampered, "t").unwrap();
    let ub = repo::current_user(&b).unwrap();
    assert_eq!(summary.settings_restored, 0);
    let n: i64 = b.query_row("SELECT count(*) FROM settings_values WHERE uuid = ?1 AND key = 'notif_permission'", [&ub], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
}

#[test]
fn no_per_device_setting_is_exported_or_restored_and_the_others_are() {
    use moth_core::device_settings::{DEVICE_TOGGLES, DEVICE_VALUES};
    let a = db();
    let ua = repo::current_user(&a).unwrap();
    for key in DEVICE_TOGGLES {
        a.execute("INSERT OR REPLACE INTO settings_toggles (uuid, key, enabled) VALUES (?1, ?2, 1)", params![ua, key]).unwrap();
    }
    for key in DEVICE_VALUES {
        a.execute("INSERT OR REPLACE INTO settings_values (uuid, key, value) VALUES (?1, ?2, 'x')", params![ua, key]).unwrap();
    }
    a.execute("INSERT OR REPLACE INTO settings_toggles (uuid, key, enabled) VALUES (?1, 'share_hours', 1)", [&ua]).unwrap();
    let doc = build(&a, "t").unwrap();
    for key in DEVICE_TOGGLES.iter().chain(DEVICE_VALUES.iter()) {
        assert!(!doc.settings.toggles.contains_key(*key) && !doc.settings.values.contains_key(*key), "{key} exported");
    }
    assert_eq!(doc.settings.toggles.get("share_hours"), Some(&true));

    let mut old = BackupDoc { format: FORMAT.into(), ..Default::default() };
    for key in DEVICE_TOGGLES {
        old.settings.toggles.insert(key.to_string(), true);
    }
    for key in DEVICE_VALUES {
        old.settings.values.insert(key.to_string(), "x".into());
    }
    old.settings.toggles.insert("share_hours".into(), true);
    let b = db();
    restore(&b, &old, "t").unwrap();
    let ub = repo::current_user(&b).unwrap();
    let held: Vec<String> = b.prepare("SELECT key FROM settings_toggles WHERE uuid = ?1").unwrap().query_map([&ub], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    assert!(held.iter().all(|k| !DEVICE_TOGGLES.contains(&k.as_str())), "{held:?}");
    assert!(held.contains(&"share_hours".to_string()), "a synced setting still restores");
    let values: i64 = b.query_row("SELECT count(*) FROM settings_values WHERE uuid = ?1 AND key IN ('idle_minutes','screen','theme','text_scale','effects','button_prompts','notif_permission')", [&ub], |r| r.get(0)).unwrap();
    assert_eq!(values, 0);
}

fn views_build(conn: &Connection) {
    let user = repo::current_user(conn).unwrap();
    let prefs = repo::load_prefs(conn, &user).unwrap();
    let tmp = std::env::temp_dir().join(format!("moth-backup-views-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let sessions = repo::load_sessions(conn).unwrap();
    crate::views::compute_games(conn, &tmp, None, &sessions, &prefs).unwrap();
    std::fs::remove_dir_all(&tmp).ok();
}

#[test]
fn a_malformed_backup_restores_without_crashing_and_the_views_still_build() {
    let text = r#"{"format":"moth-backup","sessions":[{"appid":"local:x","start":"2026-08-01 20:00"},{"appid":"local:x","start":"2026-08-02T20:00:00+02:00","end":"nope"},{"appid":"local:x","start":"2026-08-03T20:00:00+02:00","minutes":30}],"games":[{"appid":"local:x","name":"X"}],"prefs":{"hours_per_week":1e9,"set_aside":{"local:x":"soon"},"completed":{"local:x":"2026-13-45"},"dropped":{"local:x":""},"plan_due":{"local:x":"tomorrow"},"manual_times":{"local:x":-5}}}"#;
    let b = db();
    let (summary, _) = restore(&b, &parse(text).unwrap(), "2026-10-14").unwrap();
    assert_eq!(summary.sessions_added, 1);
    assert_eq!(summary.skipped.len(), 2 + 5, "{:?}", summary.skipped);
    let ub = repo::current_user(&b).unwrap();
    let prefs = repo::load_prefs(&b, &ub).unwrap();
    assert!(prefs.set_aside.is_empty() && prefs.completed.is_empty() && prefs.plan_due.is_empty() && prefs.manual_times.is_empty());
    views_build(&b);
}

#[test]
fn a_bad_stored_row_cannot_crash_the_views() {
    let b = db();
    repo::insert_local_game(&b, "local:x", "X").unwrap();
    b.execute("INSERT INTO sessions (appid, start, end, minutes, kind) VALUES ('local:x', '2026-08-01 20:00', 'x', 30, 'auto')", []).unwrap();
    b.execute("INSERT INTO sessions (appid, start, end, minutes, kind) VALUES ('local:x', '2026-08-02T20:00:00+02:00', 'x', 30, 'auto')", []).unwrap();
    let ub = repo::current_user(&b).unwrap();
    b.execute("INSERT INTO prefs_set_aside (uuid, appid, set_at) VALUES (?1, 'local:x', 'soon')", [&ub]).unwrap();
    let sessions = repo::load_sessions(&b).unwrap();
    assert_eq!(sessions.len(), 1);
    assert!(sessions[0].end.is_none());
    views_build(&b);
}

#[test]
fn restored_unusable_hours_are_dropped() {
    let mut doc = BackupDoc { format: FORMAT.into(), games: vec![BackupGame { appid: "local:y".into(), name: "Y".into() }], ..Default::default() };
    doc.imported_hours.push(ImportedRow { appid: "local:y".into(), hours: 1e12, ..Default::default() });
    doc.sessions.push(BackupSession { appid: "local:y".into(), start: "2026-08-03T20:00:00+02:00".into(), ..Default::default() });
    let b = db();
    let (summary, _) = restore(&b, &doc, "t").unwrap();
    assert_eq!(summary.hours_imported, 0.0);
    assert_eq!(summary.conflicts.len(), 1);
}

#[test]
fn a_restore_that_fails_part_way_leaves_the_database_as_it_was() {
    let text = r#"{"format":"moth-backup","sessions":[{"appid":"local:z","start":"2026-08-03T20:00:00+02:00","minutes":30}],"games":[{"appid":"local:z","name":"Z"}],"prefs":{"hidden":["local:z"]}}"#;
    let mut b = db();
    b.execute_batch("CREATE TRIGGER boom BEFORE INSERT ON prefs_hidden BEGIN SELECT RAISE(ABORT, 'injected'); END;").unwrap();
    let err = crate::data_io::import_text(&mut b, moth_core::data_io::ImportKind::MothJson, text, "2026-10-14").err().unwrap();
    assert!(err.contains("injected"), "{err}");
    assert!(repo::load_sessions(&b).unwrap().is_empty());
    assert!(repo::load_local_games(&b).unwrap().is_empty());
    let ub = repo::current_user(&b).unwrap();
    assert!(repo::load_prefs(&b, &ub).unwrap().hidden.is_empty());
    b.execute_batch("DROP TRIGGER boom").unwrap();
    crate::data_io::import_text(&mut b, moth_core::data_io::ImportKind::MothJson, text, "2026-10-14").unwrap();
    assert_eq!(repo::load_sessions(&b).unwrap().len(), 1);
}

#[test]
fn store_sessions_without_their_game_are_restored_as_sessions_only_with_a_note() {
    let mut doc = BackupDoc { format: FORMAT.into(), ..Default::default() };
    doc.games.push(BackupGame { appid: "570".into(), name: "Dota 2".into() });
    doc.games.push(BackupGame { appid: "local:y".into(), name: "Y".into() });
    for (appid, start) in [("570", "2026-08-03T20:00:00+02:00"), ("570", "2026-08-04T20:00:00+02:00"), ("gog:7", "2026-08-05T20:00:00+02:00"), ("local:y", "2026-08-06T20:00:00+02:00")] {
        doc.sessions.push(BackupSession { appid: appid.into(), start: start.into(), minutes: Some(30.0), ..Default::default() });
    }
    let b = db();
    let (summary, _) = restore(&b, &doc, "t").unwrap();
    assert_eq!(summary.sessions_added, 4);
    let games = all_games(&b).unwrap();
    assert_eq!(games.iter().map(|g| g.appid.as_str()).collect::<Vec<_>>(), ["local:y"], "no store game is made up");
    assert!(b.query_row("SELECT count(*) FROM owned_games", [], |r| r.get::<_, i64>(0)).unwrap() == 0);
    assert!(summary.conflicts.iter().any(|c| c.contains("Waiting for Steam: 2 sessions for 1 game")), "{:?}", summary.conflicts);
    assert!(summary.conflicts.iter().any(|c| c.contains("Waiting for GOG")), "{:?}", summary.conflicts);
}

#[test]
fn hours_for_a_store_game_the_library_lacks_are_reported_not_dropped_silently() {
    let mut doc = BackupDoc { format: FORMAT.into(), ..Default::default() };
    doc.imported_hours.push(ImportedRow { appid: "gog:7".into(), hours: 40.0, ..Default::default() });
    let b = db();
    let (summary, _) = restore(&b, &doc, "t").unwrap();
    assert_eq!(summary.hours_imported, 0.0);
    assert!(summary.conflicts.iter().any(|c| c.contains("1 game were not restored")), "{:?}", summary.conflicts);
}

#[test]
fn a_restore_brings_back_the_earlier_tracking_date_and_fills_a_missing_name() {
    let b = db();
    let uuid = repo::current_user(&b).unwrap();
    b.execute("UPDATE profiles SET tracking_since = '2026-10-29', display_name = NULL WHERE uuid = ?1", [&uuid]).unwrap();
    let doc = BackupDoc { format: FORMAT.into(), profile: BackupProfile { display_name: Some("Nenad".into()), tracking_since: Some("2026-08-14".into()), steam_id: None }, ..Default::default() };
    restore(&b, &doc, "t").unwrap();
    let p = repo::load_profile(&b).unwrap();
    assert_eq!((p.tracking_since.as_str(), p.display_name.as_deref()), ("2026-08-14", Some("Nenad")));
    let later = BackupDoc { format: FORMAT.into(), profile: BackupProfile { display_name: Some("Other".into()), tracking_since: Some("2026-12-01".into()), steam_id: None }, ..Default::default() };
    restore(&b, &later, "t").unwrap();
    let p = repo::load_profile(&b).unwrap();
    assert_eq!((p.tracking_since.as_str(), p.display_name.as_deref()), ("2026-08-14", Some("Nenad")));
}

#[test]
fn a_value_setting_in_an_old_backup_is_ignored_without_a_complaint() {
    let mut doc = BackupDoc { format: FORMAT.into(), ..Default::default() };
    doc.settings.values.insert("screen".into(), "hologram".into());
    doc.settings.values.insert("effects".into(), "lite".into());
    let b = db();
    let (summary, _) = restore(&b, &doc, "t").unwrap();
    assert_eq!(summary.settings_restored, 0);
    assert!(summary.conflicts.is_empty(), "{:?}", summary.conflicts);
}

#[test]
fn backups_keep_the_recovered_after_a_crash_label() {
    let a = db();
    repo::append_tracked_session(&a, &repo::TrackedSession { appid: "local:a", start: "2026-10-01T20:00:00+00:00", end: "2026-10-01T20:45:00+00:00", minutes: 45.0, flagged: false, note: None, device: Some("PC"), recovered: true }).unwrap();
    repo::append_tracked_session(&a, &repo::TrackedSession { appid: "local:a", start: "2026-10-02T20:00:00+00:00", end: "2026-10-02T20:30:00+00:00", minutes: 30.0, flagged: false, note: None, device: Some("PC"), recovered: false }).unwrap();
    let text = to_json(&build(&a, "2026-10-15T10:00:00+00:00").unwrap()).unwrap();
    let b = db();
    restore(&b, &parse(&text).unwrap(), "2026-10-15").unwrap();
    let mut rows = repo::load_sessions(&b).unwrap();
    rows.sort_by(|x, y| x.start.cmp(&y.start));
    assert_eq!(rows.len(), 2);
    assert!(rows[0].recovered);
    assert!(!rows[1].recovered);
}

#[test]
fn star_nudge_forward_merge_counts_as_restored_and_undo_restores_previous_value() {
    let mut b = db();
    let ub = repo::current_user(&b).unwrap();
    repo::set_settings_value(&b, &ub, "star_nudge", "not_shown").unwrap();

    let mut doc = BackupDoc { format: FORMAT.into(), ..Default::default() };
    doc.settings.values.insert("star_nudge".into(), "starred".into());

    let (summary, undo) = restore(&b, &doc, "2026-10-15").unwrap();
    assert_eq!(summary.settings_restored, 1);
    assert_eq!(repo::load_settings_values(&b, &ub).unwrap().get("star_nudge").map(String::as_str), Some("starred"));

    crate::undo::apply(&mut b, undo).unwrap();
    assert_eq!(repo::load_settings_values(&b, &ub).unwrap().get("star_nudge").map(String::as_str), Some("not_shown"));
}
