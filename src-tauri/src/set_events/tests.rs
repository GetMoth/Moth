use moth_core::events::sets::{IDENTITY_MERGE_PREFIX, IDENTITY_PREFIX, PREF_PREFIX};
use moth_core::events::Fact;
use rusqlite::types::Value as Sql;
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::session_events::{emit, has_events_under, present_prefix};

use super::apply::{apply_remote_in, apply_row, Outcome};
use super::identity::table_identities;
use super::record::recorded_matches;
use super::recorded::{json_of, legacy_prefs_key, load_unapplied, recorded_prefs, scalar_key, session_known};
use super::tables::{LISTS, SCALAR_COLUMNS, SETTINGS};
use super::write::{delete_row, write_check};
use super::*;

fn mem() -> Connection {
    crate::db::open(std::path::Path::new(":memory:")).unwrap()
}

fn link(conn: &Connection, appid: &str, canonical: &str) {
    conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES (?1, ?2) ON CONFLICT(appid) DO UPDATE SET canonical_id = excluded.canonical_id", [appid, canonical]).unwrap();
}

#[test]
fn an_answer_whose_session_lookup_fails_reports_the_error() {
    let conn = mem();
    conn.execute_batch("ALTER TABLE sessions RENAME TO sessions_gone").unwrap();
    let err = write_check(&conn, "u", &["dmine:1".to_string()], &Value::from("keep")).unwrap_err();
    assert!(format!("{err:#}").contains("sessions"), "{err:#}");
}

#[test]
fn answers_for_twin_sessions_keep_their_own_rows() {
    let conn = mem();
    for id in ["dmine:1", "dtheirs:1"] {
        conn.execute("INSERT INTO sessions (appid, start, end, minutes, kind, event_id) VALUES ('730', '2026-10-01T20:00:00+02:00', '2026-10-01T21:00:00+02:00', 60, 'auto', ?1)", [id]).unwrap();
    }
    let answer = Value::from("keep");
    assert!(write_check(&conn, "u", &["dmine:1".to_string()], &answer).unwrap());
    assert!(write_check(&conn, "u", &["dtheirs:1".to_string()], &answer).unwrap());
    assert!(write_check(&conn, "u", &["dtheirs:1".to_string()], &Value::from("trim")).unwrap());
    let rows: Vec<(String, String)> = conn.prepare("SELECT event_id, answer FROM session_checks ORDER BY event_id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    assert_eq!(rows, [("dmine:1".to_string(), "keep".to_string()), ("dtheirs:1".to_string(), "trim".to_string())]);
    delete_row(&conn, "session_checks", "u", &["dmine:1".to_string()]).unwrap();
    let left: i64 = conn.query_row("SELECT count(*) FROM session_checks", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 1);
}

#[test]
fn every_change_to_the_table_is_recorded_once_and_the_log_matches() {
    let conn = mem();
    link(&conn, "gog:1", "1");
    link(&conn, "epic:1", "1");
    assert_eq!(sync_identities(&conn).unwrap(), 2);
    assert_eq!(sync_identities(&conn).unwrap(), 0, "nothing new, nothing written");
    link(&conn, "gog:1", "2");
    conn.execute("DELETE FROM game_identity WHERE appid = 'epic:1'", []).unwrap();
    assert_eq!(sync_identities(&conn).unwrap(), 2);
    assert_eq!(recorded_identities(&conn).unwrap(), table_identities(&conn).unwrap());
    let target: String = conn.query_row("SELECT DISTINCT target FROM event_log WHERE target = 'identity:gog:1'", [], |r| r.get(0)).unwrap();
    assert_eq!(target, "identity:gog:1");
}

#[test]
fn links_from_before_the_log_get_their_first_sets_once() {
    let conn = mem();
    link(&conn, "local:a", "7");
    migrate(&conn).unwrap();
    let count = |c: &Connection| c.query_row::<i64, _, _>("SELECT count(*) FROM event_log WHERE kind = 'set' AND target LIKE 'identity:%'", [], |r| r.get(0)).unwrap();
    assert_eq!(count(&conn), 1);
    migrate(&conn).unwrap();
    assert_eq!(count(&conn), 1);
    assert_eq!(recorded_identities(&conn).unwrap()["local:a"], "7");
}

#[test]
fn a_merge_records_the_link_it_makes() {
    let conn = mem();
    conn.execute("INSERT INTO owned_games (user, appid, name, playtime_minutes) VALUES ('steam:u', '9', 'G', 10), ('steam:u', 'local:g', 'G', 5)", []).ok();
    crate::merge::merge_games(&conn, "local:g", "9").unwrap();
    assert_eq!(recorded_identities(&conn).unwrap().get("local:g").map(String::as_str), Some("9"));
}

#[test]
fn saving_prefs_records_the_queue_pins_and_shelves_and_only_what_changed() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    let mut prefs = crate::repo::load_prefs(&conn, &uuid).unwrap();
    prefs.selected = vec!["10".into(), "20".into()];
    prefs.plan_pins.insert("10".into(), 1);
    prefs.shelves = vec!["Cozy".into()];
    prefs.tags.insert("10".into(), vec!["Cozy".into()]);
    crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
    let first = event_count(&conn);
    assert!(first >= 5, "two queue rows, a pin, a shelf and its game: {first}");
    crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
    assert_eq!(event_count(&conn), first, "an unchanged save writes nothing");
    prefs.selected = vec!["20".into(), "10".into()];
    prefs.plan_pins.clear();
    crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
    assert_eq!(event_count(&conn), first + 3, "two moved queue rows and one removed pin");
    assert!(crate::db::write(&conn, sync_lists).unwrap() <= SCALAR_COLUMNS.len(), "only the seeded scalar prefs were missing from the log");
    assert!(recorded_matches(&conn, &LISTS).unwrap());
}

#[test]
fn a_settings_change_is_an_event_and_the_log_matches_the_table() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::set_settings_toggle(&conn, &uuid, "share_hours", true).unwrap();
    let after_first = event_count(&conn);
    crate::repo::set_settings_toggle(&conn, &uuid, "share_hours", true).unwrap();
    assert_eq!(event_count(&conn), after_first);
    crate::repo::set_settings_toggle(&conn, &uuid, "share_hours", false).unwrap();
    assert_eq!(event_count(&conn), after_first + 1);
    assert!(recorded_matches(&conn, &SETTINGS).unwrap());
}

#[test]
fn dropped_completed_ownership_and_hour_fixes_are_sets_that_can_be_cleared() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    let mut prefs = crate::repo::load_prefs(&conn, &uuid).unwrap();
    prefs.dropped.insert("10".into(), "2026-10-01".into());
    prefs.completed.insert("20".into(), "2026-10-02".into());
    prefs.ownership.insert("10".into(), "gift".into());
    prefs.hour_fixes.insert("20".into(), 12.5);
    prefs.hidden = vec!["30".into()];
    crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
    let recorded = recorded_prefs(&conn).unwrap();
    for table in ["prefs_dropped", "prefs_completed", "prefs_ownership", "prefs_hour_fixes", "prefs_hidden"] {
        assert!(recorded.keys().any(|k| k.starts_with(&format!("{PREF_PREFIX}{table}:"))), "{table}");
    }
    prefs.dropped.clear();
    crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
    let recorded = recorded_prefs(&conn).unwrap();
    assert!(!recorded.keys().any(|k| k.starts_with(&format!("{PREF_PREFIX}prefs_dropped:"))));
    assert!(crate::db::write(&conn, sync_lists).unwrap() <= SCALAR_COLUMNS.len(), "only the seeded scalar prefs were missing from the log");
    assert!(recorded_matches(&conn, &LISTS).unwrap());
}

#[test]
fn a_dismissed_inbox_item_is_recorded() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::dismiss_inbox_item(&conn, &uuid, "k1", "2026-10-19").unwrap();
    assert!(crate::db::write(&conn, sync_lists).unwrap() <= SCALAR_COLUMNS.len(), "only the seeded scalar prefs were missing from the log");
    assert!(recorded_matches(&conn, &LISTS).unwrap());
    let recorded = recorded_prefs(&conn).unwrap();
    assert!(recorded.keys().any(|k| k.starts_with(&format!("{PREF_PREFIX}inbox_dismissed:"))));
}

#[test]
fn start_at_login_stays_on_its_device_and_out_of_the_log() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::set_settings_toggle(&conn, &uuid, "start_at_login", true).unwrap();
    crate::repo::set_settings_toggle(&conn, &uuid, "show_tray", false).ok();
    sync_settings(&conn).unwrap();
    assert!(!recorded_prefs(&conn).unwrap().keys().any(|k| k.contains("start_at_login")));
    assert!(recorded_matches(&conn, &SETTINGS).unwrap());
}

#[test]
fn display_behaviour_and_hardware_settings_never_enter_the_log_but_plan_and_sharing_do() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::set_settings_toggle(&conn, &uuid, "detect_games", false).unwrap();
    crate::repo::set_settings_toggle(&conn, &uuid, "reduce_motion", true).unwrap();
    crate::repo::set_settings_toggle(&conn, &uuid, "share_hours", false).unwrap();
    crate::repo::set_settings_toggle(&conn, &uuid, "goals_and_streaks", true).unwrap();
    crate::repo::set_settings_value(&conn, &uuid, "screen", "tv").unwrap();
    crate::repo::set_settings_value(&conn, &uuid, "idle_minutes", "15").unwrap();
    sync_settings(&conn).unwrap();
    let recorded = recorded_prefs(&conn).unwrap();
    for name in ["detect_games", "reduce_motion", "screen", "idle_minutes"] {
        assert!(!recorded.keys().any(|k| k.ends_with(name)), "{name}");
    }
    for name in ["share_hours", "goals_and_streaks"] {
        assert!(recorded.keys().any(|k| k.ends_with(name)), "{name}");
    }
    assert!(recorded_matches(&conn, &SETTINGS).unwrap());
}

#[test]
fn the_sql_lists_and_the_device_settings_lists_name_the_same_switches() {
    use moth_core::device_settings::{is_synced_toggle, is_synced_value, DEVICE_TOGGLES, DEVICE_VALUES, SYNCED_TOGGLES, SYNCED_VALUES};
    let query = SETTINGS.iter().find(|t| t.table == "settings_toggles").unwrap().query;
    for (key, _) in crate::repo::SETTINGS_TOGGLES {
        assert!(is_synced_toggle(key) != DEVICE_TOGGLES.contains(key), "{key} must be on exactly one list");
        assert_eq!(query.contains(&format!("'{key}'")), is_synced_toggle(key), "{key}");
    }
    assert_eq!(query.matches('\'').count(), SYNCED_TOGGLES.len() * 2);
    assert_eq!(crate::repo::SETTINGS_TOGGLES.len(), SYNCED_TOGGLES.len() + DEVICE_TOGGLES.len());
    let values_query = SETTINGS.iter().find(|t| t.table == "settings_values").unwrap().query;
    for (key, _, _) in crate::repo::SETTINGS_VALUES {
        assert!(is_synced_value(key) != DEVICE_VALUES.contains(key), "{key} must be on exactly one list");
        assert_eq!(values_query.contains(&format!("'{key}'")), is_synced_value(key), "{key}");
    }
    assert_eq!(crate::repo::SETTINGS_VALUES.len(), SYNCED_VALUES.len() + DEVICE_VALUES.len());
}

#[test]
fn values_another_device_sent_for_device_only_settings_are_ignored_and_old_synced_ones_stay_put() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::set_settings_toggle(&conn, &uuid, "detect_games", false).unwrap();
    crate::repo::set_settings_value(&conn, &uuid, "idle_minutes", "60").unwrap();
    crate::repo::set_settings_toggle(&conn, &uuid, "share_top", false).unwrap();
    remote(&conn, "pref:settings_toggles:detect_games", Value::from(1));
    remote(&conn, "pref:settings_values:idle_minutes", Value::from("15"));
    remote(&conn, "pref:settings_values:screen", Value::from("tv"));
    remote(&conn, "pref:settings_toggles:reduce_motion", Value::from(1));
    remote(&conn, "pref:settings_toggles:share_top", Value::from(1));
    crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
    sync_settings(&conn).unwrap();
    let toggles = crate::repo::load_settings_toggles(&conn, &uuid).unwrap();
    let values = crate::repo::load_settings_values(&conn, &uuid).unwrap();
    assert!(!toggles["detect_games"], "this device's own choice stays");
    assert!(!toggles["reduce_motion"], "a remote value for a device-only switch is not applied");
    assert_eq!(values["idle_minutes"], "60");
    assert_eq!(values["screen"], "auto");
    assert!(toggles["share_top"], "a synced switch still follows the log");
    assert_eq!(nulls(&conn), 0, "nothing was deleted anywhere");
    assert!(recorded_matches(&conn, &SETTINGS).unwrap());
}

#[test]
fn an_answer_is_known_here_only_once_its_session_has_arrived() {
    let conn = mem();
    assert!(!session_known(&conn, "2026-10-01T20:00:00+02:00"));
    conn.execute("INSERT INTO sessions (appid, start, end, minutes, source, kind) VALUES ('730', '2026-10-01T20:00:00+02:00', '2026-10-01T21:00:00+02:00', 60, 'manual', 'manual')", []).unwrap();
    assert!(session_known(&conn, "2026-10-01T20:00:00+02:00"));
}

fn remote(conn: &Connection, key: &str, value: Value) {
    emit(conn, Fact::Set { key: key.to_string(), value }, Some("manual")).unwrap();
}

const LICENCE_SEED: [u8; 32] = [7; 32];

fn member_token(id: &str, paid_on: &str) -> String {
    let keys = vec![moth_core::licence::PackKey { theme: "void".into(), key: "k".into() }];
    moth_core::licence::sign(&moth_core::licence::member_licence(id, "a", keys, paid_on.parse().unwrap()), &LICENCE_SEED)
}

fn held_expiry(conn: &Connection, id: &str) -> Option<chrono::NaiveDate> {
    crate::licences::held(conn, &moth_core::licence::public_key(&LICENCE_SEED)).into_iter().find(|l| l.id == id).map(|l| l.expires)
}

#[test]
fn the_settings_query_reads_exactly_the_theme_key_rows() {
    let query = SETTINGS.iter().find(|t| t.table == "settings_values").unwrap().query;
    let prefix = moth_core::device_settings::LICENCE_KEY_PREFIX;
    assert!(query.contains(&format!("substr(key, 1, {}) = '{prefix}'", prefix.len())));
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::set_settings_value(&conn, &uuid, "screen", "tv").unwrap();
    conn.execute("INSERT INTO settings_values (uuid, key, value) VALUES (?1, 'licences', 'old'), (?1, 'LICENCE:x', 'y')", [&uuid]).unwrap();
    assert!(rows(&conn, "settings_values").unwrap().is_empty());
}

#[test]
fn a_theme_key_another_device_sent_is_applied_and_the_page_hears_of_it() {
    crate::licences::use_test_key(&LICENCE_SEED);
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::data_changed::heard();
    remote(&conn, "pref:settings_values:licence:M", Value::from(member_token("M", "2026-11-01")));
    crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
    assert_eq!(held_expiry(&conn, "M"), Some("2026-12-09".parse().unwrap()));
    assert!(crate::data_changed::heard().iter().any(|areas| areas.contains(&moth_core::data_changed::DataArea::Themes)));
    crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
    assert!(crate::data_changed::heard().is_empty(), "nothing new, nothing announced");

    remote(&conn, "pref:settings_values:licence:M", Value::from(member_token("M", "2026-12-01")));
    crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
    assert_eq!(held_expiry(&conn, "M"), Some("2027-01-08".parse().unwrap()), "a renewal from another device replaces the copy here");
    assert!(!crate::data_changed::heard().is_empty());
    assert!(recorded_matches(&conn, &SETTINGS).unwrap());
}

#[test]
fn an_older_copy_arriving_later_never_shortens_a_key_and_the_longer_one_is_recorded_again() {
    crate::licences::use_test_key(&LICENCE_SEED);
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    let newer = member_token("M", "2026-12-01");
    crate::licences::import(&conn, &newer, &moth_core::licence::public_key(&LICENCE_SEED), "2026-12-02".parse().unwrap(), moth_core::i18n::Lang::English).unwrap();
    remote(&conn, "pref:settings_values:licence:M", Value::from(member_token("M", "2026-11-01")));
    crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
    assert_eq!(held_expiry(&conn, "M"), Some("2027-01-08".parse().unwrap()), "the longer copy stays");
    assert!(crate::data_changed::heard().iter().all(|areas| !areas.contains(&moth_core::data_changed::DataArea::Themes)));
    sync_settings(&conn).unwrap();
    assert_eq!(recorded_prefs(&conn).unwrap().get("pref:settings_values:licence:M"), Some(&Value::from(newer)), "the next pass puts the longer copy back in the log");
    assert!(recorded_matches(&conn, &SETTINGS).unwrap());
}

#[test]
fn starring_or_not_now_travels_through_device_sync_and_keeps_the_stronger_state() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::data_changed::heard();
    remote(&conn, "pref:settings_values:star_nudge", Value::from("snoozed:2026-12-25"));
    crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
    assert_eq!(crate::repo::load_settings_values(&conn, &uuid).unwrap()["star_nudge"], "snoozed:2026-12-25");
    assert!(crate::data_changed::heard().iter().all(|areas| !areas.contains(&moth_core::data_changed::DataArea::Themes)));

    remote(&conn, "pref:settings_values:star_nudge", Value::from("snoozed:2026-12-20"));
    crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
    assert_eq!(crate::repo::load_settings_values(&conn, &uuid).unwrap()["star_nudge"], "snoozed:2026-12-25");
    sync_settings(&conn).unwrap();
    assert_eq!(recorded_prefs(&conn).unwrap().get("pref:settings_values:star_nudge"), Some(&Value::from("snoozed:2026-12-25")));

    remote(&conn, "pref:settings_values:star_nudge", Value::from("starred"));
    crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
    assert_eq!(crate::repo::load_settings_values(&conn, &uuid).unwrap()["star_nudge"], "starred");

    remote(&conn, "pref:settings_values:star_nudge", Value::from("snoozed:2026-12-31"));
    crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
    assert_eq!(crate::repo::load_settings_values(&conn, &uuid).unwrap()["star_nudge"], "starred");
    sync_settings(&conn).unwrap();
    assert_eq!(recorded_prefs(&conn).unwrap().get("pref:settings_values:star_nudge"), Some(&Value::from("starred")));

    let local = mem();
    let local_uuid = crate::repo::current_user(&local).unwrap();
    crate::repo::set_settings_value(&local, &local_uuid, "star_nudge", "snoozed:2026-12-25").unwrap();
    assert_eq!(recorded_prefs(&local).unwrap().get("pref:settings_values:star_nudge"), Some(&Value::from("snoozed:2026-12-25")));
    crate::repo::set_settings_value(&local, &local_uuid, "star_nudge", "starred").unwrap();
    assert_eq!(recorded_prefs(&local).unwrap().get("pref:settings_values:star_nudge"), Some(&Value::from("starred")));
}

fn unapplied_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM set_unapplied", [], |r| r.get(0)).unwrap()
}

fn nulls(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM event_log WHERE kind = 'set' AND target LIKE 'pref:%' AND json LIKE '%\"value\":null%'", [], |r| r.get(0)).unwrap()
}

#[test]
fn an_old_combined_prefs_row_of_another_width_is_ignored_and_never_answered_with_a_removal() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    let before: i64 = conn.query_row("SELECT hours_per_week FROM prefs", [], |r| r.get(0)).unwrap_or(0);
    remote(&conn, &format!("{PREF_PREFIX}prefs:"), json!([1, 2, 3, 4, 5, 6, 7, 8, 9]));
    assert_eq!(apply_remote(&conn, &uuid).unwrap(), 0);
    assert_eq!(unapplied_count(&conn), 0);
    let after: i64 = conn.query_row("SELECT hours_per_week FROM prefs", [], |r| r.get(0)).unwrap_or(0);
    assert_eq!(before, after, "the table was not touched");
    let events = event_count(&conn);
    assert_eq!(sync_lists(&conn).unwrap(), 0, "nothing recorded back");
    assert_eq!(apply_remote(&conn, &uuid).unwrap(), 0);
    assert_eq!(event_count(&conn), events);
    assert_eq!(nulls(&conn), 0);
    assert!(crate::db::write(&conn, sync_lists).unwrap() <= SCALAR_COLUMNS.len(), "only the seeded scalar prefs were missing from the log");
    assert!(recorded_matches(&conn, &LISTS).unwrap());
}

fn column_of(conn: &Connection, column: &str) -> Value {
    match conn.query_row(&format!("SELECT {column} FROM prefs"), [], |r| Ok(json_of(r.get::<_, Sql>(0)?))).unwrap() {
        Value::Number(n) if n.as_f64().is_some_and(|f| f.fract() == 0.0) => Value::from(n.as_f64().unwrap_or_default() as i64),
        other => other,
    }
}

#[test]
fn a_remote_value_for_one_setting_leaves_the_others_alone() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    put(&conn, &uuid, "prefs_scalar", &["goal"], Some(json!("finish"))).unwrap();
    remote(&conn, &scalar_key("hours_per_week"), json!(12));
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(column_of(&conn, "hours_per_week"), json!(12));
    assert_eq!(column_of(&conn, "goal"), json!("finish"), "a setting the other device did not touch is kept");
    assert!(recorded_matches_lists(&conn).unwrap());
}

#[test]
fn a_newer_remote_weekly_hours_replaces_a_chosen_one_and_is_written_down() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    put(&conn, &uuid, "prefs_scalar", &["hours_per_week"], Some(json!(9))).unwrap();
    remote(&conn, &scalar_key("hours_per_week"), json!(14));
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(column_of(&conn, "hours_per_week"), json!(14));
    let view = crate::choice::questions::view(&conn, chrono::Utc::now()).unwrap();
    assert_eq!(view.decided.len(), 1);
    assert!(view.decided[0].text.contains("weekly hours from 9h to 14h"));
}

#[test]
fn a_value_of_the_wrong_type_for_a_setting_is_refused() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    let before = column_of(&conn, "hours_per_week");
    remote(&conn, &scalar_key("hours_per_week"), json!("lots"));
    remote(&conn, &scalar_key("nonsense"), json!(1));
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(column_of(&conn, "hours_per_week"), before);
    assert_eq!(unapplied_count(&conn), 2);
}

#[test]
fn the_old_combined_row_applies_per_column_and_a_newer_own_value_beats_it() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    remote(&conn, &legacy_prefs_key(), json!([21, "main", "name", null, 4, null, 1, "sunday"]));
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(column_of(&conn, "hours_per_week"), json!(21));
    assert_eq!(column_of(&conn, "week_start"), json!("sunday"));
    assert_eq!(column_of(&conn, "plan_slots"), json!(4));
    put(&conn, &uuid, "prefs_scalar", &["hours_per_week"], Some(json!(9))).unwrap();
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(column_of(&conn, "hours_per_week"), json!(9), "a newer value of its own is not undone by the old row");
    assert_eq!(column_of(&conn, "week_start"), json!("sunday"));
    assert!(recorded_matches_lists(&conn).unwrap());
}

#[test]
fn writing_a_setting_never_writes_the_old_combined_key() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    put(&conn, &uuid, "prefs_scalar", &["goal"], Some(json!("finish"))).unwrap();
    sync_lists(&conn).unwrap();
    assert!(!has_events_under(&conn, &legacy_prefs_key()).unwrap());
    assert!(has_events_under(&conn, &scalar_key("goal")).unwrap());
}

#[test]
fn a_key_part_holding_the_separator_is_refused_and_nothing_is_written() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    let events = event_count(&conn);
    assert!(put(&conn, &uuid, "prefs_queue", &["a\u{1f}b"], Some(json!(1))).is_err());
    assert_eq!(event_count(&conn), events);
}

#[test]
fn a_key_of_an_unknown_shape_or_a_value_the_table_refuses_is_not_turned_into_a_removal() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    remote(&conn, &format!("{PREF_PREFIX}prefs_queue:a\u{1f}b\u{1f}c"), json!(1));
    remote(&conn, &format!("{PREF_PREFIX}acquisition_decisions:730"), json!("maybe"));
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(unapplied_count(&conn), 2);
    let events = event_count(&conn);
    assert_eq!(sync_lists(&conn).unwrap(), 0);
    assert_eq!(event_count(&conn), events);
    assert_eq!(nulls(&conn), 0);
}

#[test]
fn a_local_edit_of_a_refused_row_is_recorded_and_wins() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    remote(&conn, &format!("{PREF_PREFIX}acquisition_decisions:730"), json!("maybe"));
    apply_remote(&conn, &uuid).unwrap();
    conn.execute("INSERT INTO acquisition_decisions (appid, verdict, decided_at) VALUES ('730', 'bought', '2026-10-01')", []).unwrap();
    assert_eq!(sync_lists(&conn).unwrap(), 1);
    assert_eq!(apply_remote(&conn, &uuid).unwrap(), 0);
    assert_eq!(unapplied_count(&conn), 0);
    let verdict: String = conn.query_row("SELECT verdict FROM acquisition_decisions WHERE appid = '730'", [], |r| r.get(0)).unwrap();
    assert_eq!(verdict, "bought");
}

#[test]
fn a_refused_row_is_applied_by_the_next_pass_once_it_can_be() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    let key = format!("{PREF_PREFIX}prefs_queue:10");
    remote(&conn, &key, json!(3));
    conn.execute("INSERT INTO set_unapplied (key, value, local, reason) VALUES (?1, '3', NULL, 'older')", [&key]).unwrap();
    assert_eq!(retry_unapplied(&conn).unwrap(), 1);
    assert_eq!(unapplied_count(&conn), 0);
    let position: i64 = conn.query_row("SELECT position FROM prefs_queue WHERE appid = '10'", [], |r| r.get(0)).unwrap();
    assert_eq!(position, 3);
}

#[test]
fn fields_a_newer_version_added_are_applied_by_their_known_columns_and_written_back_with_the_row() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    let key = format!("{PREF_PREFIX}recon_ignored:730\u{1f}steam");
    remote(&conn, &key, json!({"store_minutes": 90, "reason": "dupe"}));
    assert_eq!(apply_remote(&conn, &uuid).unwrap(), 1);
    assert_eq!(unapplied_count(&conn), 0);
    assert_eq!(sync_lists(&conn).unwrap(), 0, "the known columns match, so nothing is recorded back");
    conn.execute("UPDATE recon_ignored SET store_minutes = 120 WHERE appid = '730'", []).unwrap();
    assert_eq!(sync_lists(&conn).unwrap(), 1);
    let text: String = conn.query_row("SELECT json FROM event_log WHERE target = ?1 ORDER BY rowid DESC LIMIT 1", [&key], |r| r.get(0)).unwrap();
    let event: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(event["payload"]["data"]["value"], json!({"store_minutes": 120, "reason": "dupe"}));
}

fn event_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM event_log WHERE kind = 'set' AND target LIKE 'pref:%'", [], |r| r.get(0)).unwrap()
}

#[test]
fn put_records_a_change_once_and_projects_it() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    let before = event_count(&conn);
    assert!(put(&conn, &uuid, "prefs_hidden", &["77"], Some(json!(1))).unwrap());
    assert_eq!(event_count(&conn), before + 1);
    assert!(!put(&conn, &uuid, "prefs_hidden", &["77"], Some(json!(1))).unwrap(), "unchanged writes nothing");
    assert_eq!(event_count(&conn), before + 1);
    let hidden: i64 = conn.query_row("SELECT count(*) FROM prefs_hidden WHERE appid = '77'", [], |r| r.get(0)).unwrap();
    assert_eq!(hidden, 1);
    assert!(put(&conn, &uuid, "prefs_hidden", &["77"], None).unwrap());
    let hidden: i64 = conn.query_row("SELECT count(*) FROM prefs_hidden WHERE appid = '77'", [], |r| r.get(0)).unwrap();
    assert_eq!(hidden, 0);
    assert!(recorded_matches_lists(&conn).unwrap());
}

#[test]
fn an_old_unflagged_local_link_is_not_a_merged_alias_and_keeps_its_name() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    remote(&conn, &format!("{IDENTITY_PREFIX}local:x"), json!("123"));
    apply_remote(&conn, &uuid).unwrap();
    assert!(hidden_aliases(&conn).unwrap().is_empty());
    remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:x"), json!(true));
    apply_remote(&conn, &uuid).unwrap();
    assert!(hidden_aliases(&conn).unwrap().contains("local:x"));
}

#[test]
fn a_self_link_and_a_same_game_copy_are_not_merged_aliases() {
    let conn = mem();
    put_merged_identity(&conn, "local:self", "local:self").unwrap();
    put_identity(&conn, "gog:1", Some("123")).unwrap();
    assert!(hidden_aliases(&conn).unwrap().is_empty());
    put_merged_identity(&conn, "local:old", "123").unwrap();
    assert_eq!(hidden_aliases(&conn).unwrap().into_iter().collect::<Vec<_>>(), vec!["local:old".to_string()]);
}

#[test]
fn arriving_with_an_old_unflagged_local_link_and_its_name_keeps_the_name_and_logs_no_removal() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    remote(&conn, &format!("{PREF_PREFIX}local_games:local:x"), json!("X"));
    remote(&conn, &format!("{IDENTITY_PREFIX}local:x"), json!("123"));
    apply_remote(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    let names: Vec<String> = conn.prepare("SELECT appid FROM local_games").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(names, vec!["local:x".to_string()]);
    let latest = crate::session_events::latest_rows(&conn, &format!("{PREF_PREFIX}local_games:local:x")).unwrap();
    assert!(latest.iter().all(|(_, _, _, v)| !v.is_null()));
}

#[test]
fn adoption_keeps_a_removed_game_that_this_device_has_sessions_for() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    remote(&conn, &format!("{PREF_PREFIX}local_games:local:c"), serde_json::Value::Null);
    conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:c', 'C')", []).unwrap();
    conn.execute("INSERT INTO sessions (appid, start, end, minutes, source) VALUES ('local:c', '2026-01-01T10:00:00', '2026-01-01T11:00:00', 60, 'manual')", []).unwrap();
    conn.execute("DELETE FROM set_adopted", []).unwrap();
    adopt_new_lists(&conn).unwrap();
    let n: i64 = conn.query_row("SELECT count(*) FROM local_games WHERE appid = 'local:c'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);
}

#[test]
fn adoption_leaves_an_emulator_name_alone_when_the_log_holds_a_removal_for_it() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    remote(&conn, &format!("{PREF_PREFIX}local_games:emu:snes:zelda"), serde_json::Value::Null);
    conn.execute("INSERT INTO local_games (appid, name) VALUES ('emu:snes:zelda', 'Zelda')", []).unwrap();
    conn.execute("DELETE FROM set_adopted", []).unwrap();
    adopt_new_lists(&conn).unwrap();
    assert_eq!(names(&conn), vec![("emu:snes:zelda".to_string(), "Zelda".to_string())]);
}

fn names(conn: &Connection) -> Vec<(String, String)> {
    conn.prepare("SELECT appid, name FROM local_games ORDER BY appid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn adoption_gives_an_unnamed_main_game_the_name_of_the_merged_alias_it_deletes() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', 'Old Name')", []).unwrap();
    put_merged_identity(&conn, "local:old", "local:main").unwrap();
    conn.execute("DELETE FROM set_adopted", []).unwrap();
    adopt_new_lists(&conn).unwrap();
    assert_eq!(names(&conn), vec![("local:main".to_string(), "Old Name".to_string())]);
}

#[test]
fn a_name_guessed_by_a_receiver_loses_to_the_merging_devices_own_row_at_adoption() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    put_unchosen_name(&conn, &uuid, "local:main", "Guess");
    conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:main', 'Real')", []).unwrap();
    conn.execute("DELETE FROM set_adopted", []).unwrap();
    adopt_new_lists(&conn).unwrap();
    sync_lists(&conn).unwrap();
    assert_eq!(names(&conn), vec![("local:main".to_string(), "Real".to_string())]);
    assert!(chosen_value_holds(&conn, "pref:local_games:local:main").unwrap());
    assert_eq!(present_prefix(&conn, "pref:local_games:", str::to_string).unwrap().get("pref:local_games:local:main"), Some(&json!("Real")));
}

#[test]
fn a_main_game_whose_name_another_device_removed_is_not_named_again_from_an_alias() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    remote(&conn, &format!("{PREF_PREFIX}local_games:local:main"), json!("Gone"));
    remote(&conn, &format!("{PREF_PREFIX}local_games:local:main"), serde_json::Value::Null);
    conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', 'Old Name')", []).unwrap();
    remote(&conn, &format!("{IDENTITY_PREFIX}local:old"), json!("local:main"));
    remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:old"), json!(true));
    apply_remote(&conn, &uuid).unwrap();
    assert!(names(&conn).is_empty());
}

fn put_unchosen_name(conn: &Connection, uuid: &str, appid: &str, name: &str) {
    put_many_unchosen(conn, uuid, vec![("local_games", vec![appid.to_string()], Some(json!(name)))]).unwrap();
    conn.execute("DELETE FROM local_games", []).unwrap();
}

#[test]
fn the_name_a_receiver_gives_a_main_game_is_a_seed_and_a_real_name_arriving_later_replaces_it() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', 'Guess')", []).unwrap();
    remote(&conn, &format!("{IDENTITY_PREFIX}local:old"), json!("local:main"));
    remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:old"), json!(true));
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(names(&conn), vec![("local:main".to_string(), "Guess".to_string())]);
    assert!(!chosen_value_holds(&conn, "pref:local_games:local:main").unwrap());
    remote(&conn, "pref:local_games:local:main", json!("Real"));
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(names(&conn), vec![("local:main".to_string(), "Real".to_string())]);
}

#[test]
fn a_stored_hours_number_that_does_not_read_back_equal_is_recorded_once_not_every_pass() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    conn.execute("INSERT INTO imported_hours (uuid, appid, hours, source, imported_at) VALUES (?1, 'local:x', 1931.8000000000002, 'csv', 'd')", [&uuid]).unwrap();
    assert!(sync_lists(&conn).unwrap() >= 1);
    assert_eq!(sync_lists(&conn).unwrap(), 0);
}

#[test]
fn a_merged_alias_with_an_unreadable_name_does_not_stop_adoption_or_apply() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', X'ff00')", []).unwrap();
    put_merged_identity(&conn, "local:old", "local:main").unwrap();
    conn.execute("DELETE FROM set_adopted", []).unwrap();
    adopt_new_lists(&conn).unwrap();
    assert!(names(&conn).is_empty());
    conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', X'ff00')", []).unwrap();
    apply_remote(&conn, &uuid).unwrap();
    assert!(names(&conn).is_empty());
}

#[test]
fn an_imported_hours_value_that_is_not_hours_is_dropped_and_recorded_over_and_never_reaches_the_table() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    remote(&conn, &format!("{PREF_PREFIX}imported_hours:local:x"), json!(["abc", "csv", "2026-10-01"]));
    remote(&conn, &format!("{PREF_PREFIX}imported_hours:local:y"), json!([-4.0, "csv", "2026-10-01"]));
    remote(&conn, &format!("{PREF_PREFIX}imported_hours:local:z"), json!([1e300, "csv", "2026-10-01"]));
    remote(&conn, &format!("{PREF_PREFIX}imported_hours:local:ok"), json!([2.5, "csv", "2026-10-01"]));
    apply_remote(&conn, &uuid).unwrap();
    remote(&conn, &format!("{PREF_PREFIX}imported_hours:local:s"), json!([2.5, 7, "2026-10-01"]));
    apply_remote(&conn, &uuid).unwrap();
    assert!(load_unapplied(&conn).unwrap().is_empty());
    sync_lists(&conn).unwrap();
    let latest = crate::session_events::latest_rows(&conn, &format!("{PREF_PREFIX}imported_hours:local:x")).unwrap();
    assert!(latest.iter().all(|(_, _, _, v)| v.is_null()));
    let rows = crate::imported_hours::load_all(&conn, &uuid).unwrap();
    assert_eq!(rows.iter().map(|r| r.appid.as_str()).collect::<Vec<_>>(), vec!["local:ok"]);
    conn.execute("INSERT INTO imported_hours (uuid, appid, hours, source, imported_at) VALUES (?1, 'local:bad', 'abc', 'csv', 'd')", [&uuid]).unwrap();
    let rows = crate::imported_hours::load_all(&conn, &uuid).unwrap();
    assert_eq!(rows.iter().map(|r| r.appid.as_str()).collect::<Vec<_>>(), vec!["local:ok"]);
}

#[test]
fn a_main_game_whose_id_starts_another_logged_games_id_is_still_named_from_its_alias() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a-b', 'A B')", []).unwrap();
    sync_lists(&conn).unwrap();
    remote(&conn, &format!("{IDENTITY_PREFIX}local:a-b"), json!("local:a"));
    remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:a-b"), json!(true));
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(names(&conn), vec![("local:a".to_string(), "A B".to_string())]);
}

#[test]
fn a_flagged_merge_arriving_names_the_unnamed_main_game_and_a_named_one_keeps_its_name() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:bmain', 'Kept')", []).unwrap();
    sync_lists(&conn).unwrap();
    conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', 'Old Name'), ('local:b', 'B alias')", []).unwrap();
    remote(&conn, &format!("{IDENTITY_PREFIX}local:old"), json!("local:main"));
    remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:old"), json!(true));
    remote(&conn, &format!("{IDENTITY_PREFIX}local:b"), json!("local:bmain"));
    remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:b"), json!(true));
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(names(&conn), vec![("local:bmain".to_string(), "Kept".to_string()), ("local:main".to_string(), "Old Name".to_string())]);
}

#[test]
fn adding_a_game_by_the_name_of_a_merged_alias_is_refused_as_already_in_the_library() {
    let conn = mem();
    put_merged_identity(&conn, "local:hades", "1145360").unwrap();
    assert!(crate::commands::refuse_merged_alias(&conn, "Hades").is_err());
    assert!(crate::commands::refuse_merged_alias(&conn, "Tunic").is_ok());
}

#[test]
fn a_link_from_another_device_folds_the_local_rows_here_and_applying_it_again_changes_nothing() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    for id in ["local:a", "local:a--1"] {
        conn.execute("INSERT INTO local_games (appid, name) VALUES (?1, 'A')", [id]).unwrap();
    }
    conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('local:a--1', '/x/run.sh')", []).unwrap();
    conn.execute("INSERT INTO choice_questions (id, kind, question, context, raised_at) VALUES ('proton_keep:local:a--1', 'proton_keep', '{}', '{\"appid\":\"local:a--1\"}', 'x')", []).unwrap();
    remote(&conn, &format!("{IDENTITY_PREFIX}local:a--1"), json!("local:a"));
    apply_remote(&conn, &uuid).unwrap();
    let paths = crate::repo::load_exe_paths(&conn).unwrap();
    assert_eq!(paths.get("local:a").map(String::as_str), Some("/x/run.sh"));
    assert!(!paths.contains_key("local:a--1"));
    let questions: i64 = conn.query_row("SELECT count(*) FROM choice_questions", [], |r| r.get(0)).unwrap();
    assert_eq!(questions, 0);
    assert_eq!(apply_remote(&conn, &uuid).unwrap(), 0);
    assert_eq!(crate::repo::load_exe_paths(&conn).unwrap(), paths);
}

#[test]
fn an_old_link_without_the_merge_flag_folds_only_local_aliases_and_a_flagged_link_folds_any() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('gog:1', '/x/run.sh')", []).unwrap();
    conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('gog:2', '/y/run.sh')", []).unwrap();
    remote(&conn, &format!("{IDENTITY_PREFIX}gog:1"), json!("1"));
    remote(&conn, &format!("{IDENTITY_PREFIX}gog:2"), json!("2"));
    remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}gog:2"), json!(true));
    apply_remote(&conn, &uuid).unwrap();
    let paths = crate::repo::load_exe_paths(&conn).unwrap();
    assert_eq!(paths.get("gog:1").map(String::as_str), Some("/x/run.sh"));
    assert!(!paths.contains_key("gog:2"));
    assert_eq!(paths.get("2").map(String::as_str), Some("/y/run.sh"));
}

#[test]
fn a_same_game_link_with_its_self_link_arrives_and_stays_on_every_pass() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    remote(&conn, &format!("{IDENTITY_PREFIX}1"), json!("1"));
    remote(&conn, &format!("{IDENTITY_PREFIX}gog:7"), json!("1"));
    apply_remote(&conn, &uuid).unwrap();
    let table = |c: &Connection| -> Vec<(String, String)> { c.prepare("SELECT appid, canonical_id FROM game_identity ORDER BY appid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap() };
    let want = vec![("1".to_string(), "1".to_string()), ("gog:7".to_string(), "1".to_string())];
    assert_eq!(table(&conn), want);
    sync_lists(&conn).unwrap();
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(table(&conn), want);
}

#[test]
fn links_made_from_both_sides_keep_the_newer_journal_the_dropped_one_and_undo_brings_it_back_as_the_winner() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    sync_lists(&conn).unwrap();
    put_merged_identity(&conn, "x", "r").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    remote(&conn, &format!("{IDENTITY_PREFIX}r"), json!("x"));
    apply_remote(&conn, &uuid).unwrap();
    let table = |c: &Connection| -> Vec<(String, String)> { c.prepare("SELECT appid, canonical_id FROM game_identity ORDER BY appid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap() };
    assert_eq!(table(&conn), vec![("r".to_string(), "x".to_string())]);
    let view = crate::choice::questions::view(&conn, chrono::Utc::now()).unwrap();
    assert_eq!(view.decided.len(), 1);
    assert!(view.decided[0].text.contains("dropped the link of x to r"));
    sync_lists(&conn).unwrap();
    assert_eq!(apply_remote(&conn, &uuid).unwrap(), 0);
    put(&conn, &uuid, "prefs_completed", &["x"], Some(json!("2026-01-01"))).unwrap();
    crate::choice::commands::undo_decided_in(&conn, view.decided[0].id.parse().unwrap()).unwrap();
    let completed: Vec<Vec<String>> = rows(&conn, "prefs_completed").unwrap().into_iter().map(|(p, _)| p).collect();
    assert_eq!(completed, vec![vec!["r".to_string()]]);
    assert_eq!(table(&conn), vec![("x".to_string(), "r".to_string())]);
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(table(&conn), vec![("x".to_string(), "r".to_string())]);
    assert_eq!(identity_merge_flags(&conn).unwrap().get("x"), Some(&true));
    assert_eq!(crate::choice::questions::view(&conn, chrono::Utc::now()).unwrap().decided.len(), 1);
}

#[test]
fn re_pointing_a_link_keeps_its_merge_flag_and_a_new_link_gets_false() {
    let conn = mem();
    put_merged_identity(&conn, "x", "y").unwrap();
    put_identity(&conn, "x", Some("z")).unwrap();
    assert_eq!(identity_merge_flags(&conn).unwrap().get("x"), Some(&true));
    put_identity(&conn, "n", Some("z")).unwrap();
    assert_eq!(identity_merge_flags(&conn).unwrap().get("n"), Some(&false));
    put_identity(&conn, "x", None).unwrap();
    assert!(!identity_merge_flags(&conn).unwrap().contains_key("x"));
}

#[test]
fn a_rule_re_keyed_by_an_arriving_link_stays_re_keyed_and_is_not_written_back_over() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    crate::choice::rules::remember(&conn, moth_core::choices::ChoiceKind::GapCounts, "game:local:a--1", "count").unwrap();
    sync_lists(&conn).unwrap();
    sync_settings(&conn).unwrap();
    remote(&conn, &format!("{IDENTITY_PREFIX}local:a--1"), json!("local:a"));
    apply_remote(&conn, &uuid).unwrap();
    let scopes = |c: &Connection| crate::choice::rules::list(c).unwrap().into_iter().map(|r| r.scope.rsplit('|').next().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(scopes(&conn), vec!["game:local:a".to_string()]);
    sync_lists(&conn).unwrap();
    sync_settings(&conn).unwrap();
    apply_remote(&conn, &uuid).unwrap();
    assert_eq!(scopes(&conn), vec!["game:local:a".to_string()]);
}

#[test]
fn a_rule_forgotten_on_another_device_in_the_same_chunk_as_its_link_is_not_brought_back_by_the_fold() {
    let conn = mem();
    let uuid = crate::repo::current_user(&conn).unwrap();
    crate::repo::load_prefs(&conn, &uuid).unwrap();
    crate::choice::rules::remember(&conn, moth_core::choices::ChoiceKind::GapCounts, "game:local:a--1", "count").unwrap();
    sync_lists(&conn).unwrap();
    sync_settings(&conn).unwrap();
    let scope = crate::choice::rules::list(&conn).unwrap().remove(0).scope;
    let key = format!("{PREF_PREFIX}choice_rules:{}{}{scope}", moth_core::choices::ChoiceKind::GapCounts.key(), moth_core::events::sets::KEY_SEPARATOR);
    remote(&conn, &format!("{IDENTITY_PREFIX}local:a--1"), json!("local:a"));
    remote(&conn, &key, Value::Null);
    apply_remote(&conn, &uuid).unwrap();
    assert!(crate::choice::rules::list(&conn).unwrap().is_empty());
    sync_lists(&conn).unwrap();
    sync_settings(&conn).unwrap();
    apply_remote(&conn, &uuid).unwrap();
    assert!(crate::choice::rules::list(&conn).unwrap().is_empty());
}

#[test]
fn a_link_cleared_by_the_table_also_clears_its_merge_flag_so_a_later_plain_link_does_not_inherit_it() {
    let conn = mem();
    assert!(put_identity_as(&conn, "gog:7", Some("1"), Some(true)).unwrap());
    assert_eq!(identity_merge_flags(&conn).unwrap().get("gog:7"), Some(&true));
    conn.execute("DELETE FROM game_identity WHERE appid = 'gog:7'", []).unwrap();
    sync_identities(&conn).unwrap();
    assert!(!identity_merge_flags(&conn).unwrap().contains_key("gog:7"));
    assert!(put_identity(&conn, "gog:7", Some("2")).unwrap());
    assert_eq!(identity_merge_flags(&conn).unwrap().get("gog:7"), Some(&false));
}

#[test]
fn a_game_link_is_recorded_once_and_the_table_follows() {
    let conn = mem();
    let count = |c: &Connection| c.query_row::<i64, _, _>("SELECT count(*) FROM event_log WHERE kind = 'set' AND target LIKE 'identity:%'", [], |r| r.get(0)).unwrap();
    let before = count(&conn);
    assert!(put_identity(&conn, "local:g", Some("9")).unwrap());
    assert!(!put_identity(&conn, "local:g", Some("9")).unwrap());
    assert_eq!(count(&conn), before + 1);
    assert_eq!(recorded_identities(&conn).unwrap(), table_identities(&conn).unwrap());
    assert!(put_identity(&conn, "local:g", None).unwrap());
    assert_eq!(recorded_identities(&conn).unwrap(), table_identities(&conn).unwrap());
}

#[test]
fn reopening_a_populated_database_keeps_every_projected_row_and_the_log_reproduces_them() {
    let dir = std::env::temp_dir().join(format!("moth-reopen-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("moth.sqlite3");
    let dump = |c: &Connection| -> Vec<String> {
        let mut out = vec![];
        for t in LISTS.iter().chain(SETTINGS.iter()).filter(|t| !["prefs_scalar", "profile"].contains(&t.table)) {
            let table = if t.table == "shared_minutes" { "shared_games" } else { t.table };
            let mut stmt = c.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let n = stmt.column_count();
            let rows: Vec<String> = stmt.query_map([], |r| Ok((0..n).map(|i| format!("{:?}", r.get::<_, Sql>(i).unwrap())).collect::<Vec<_>>().join("|"))).unwrap().map(Result::unwrap).collect();
            out.extend(rows.into_iter().map(|r| format!("{}:{r}", t.table)));
        }
        let mut stmt = c.prepare("SELECT * FROM prefs").unwrap();
        let n = stmt.column_count();
        let rows: Vec<String> = stmt.query_map([], |r| Ok((0..n).map(|i| format!("{:?}", r.get::<_, Sql>(i).unwrap())).collect::<Vec<_>>().join("|"))).unwrap().map(Result::unwrap).collect();
        out.extend(rows.into_iter().map(|r| format!("prefs:{r}")));
        out.sort();
        out
    };
    let before = {
        let conn = crate::db::open(&path).unwrap();
        let uuid = crate::repo::current_user(&conn).unwrap();
        let mut prefs = crate::repo::load_prefs(&conn, &uuid).unwrap();
        prefs.selected = vec!["10".into(), "20".into()];
        prefs.plan_pins.insert("10".into(), 1);
        prefs.hidden = vec!["30".into()];
        prefs.completed.insert("20".into(), "2026-10-02".into());
        prefs.shelves = vec!["Cozy".into()];
        prefs.tags.insert("10".into(), vec!["Cozy".into()]);
        crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
        dump(&conn)
    };
    let conn = crate::db::open(&path).unwrap();
    assert_eq!(dump(&conn), before);
    assert!(recorded_matches_lists(&conn).unwrap());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn shared_minutes_only_ever_rise_and_wait_for_their_game() {
    let conn = mem();
    let prefix = "pref:shared_minutes:";
    let apply = |appid: &str, minutes: i64, current: Option<i64>| {
        let current = current.map(|m| json!(m));
        apply_row(&conn, "shared_minutes", "u", &format!("{prefix}{appid}"), prefix, &json!(minutes), current.as_ref())
    };
    let minutes = || -> i64 { conn.query_row("SELECT minutes FROM shared_games WHERE appid = '1973530'", [], |r| r.get(0)).unwrap() };
    assert!(matches!(apply("1973530", 102, None), Outcome::Waiting), "minutes for a game this device has no row for yet wait");
    conn.execute("INSERT INTO shared_games (appid, name, minutes) VALUES ('1973530', 'Limbus Company', 0)", []).unwrap();
    assert!(matches!(apply("1973530", 102, None), Outcome::Applied(true)));
    assert_eq!(minutes(), 102);
    assert!(matches!(apply("1973530", 40, Some(102)), Outcome::Applied(false)));
    assert_eq!(minutes(), 102, "a smaller report never lowers the store's lifetime minutes");
    assert!(matches!(apply("1973530", 130, Some(102)), Outcome::Applied(true)));
    assert_eq!(minutes(), 130);
    assert!(matches!(apply("1973530", -5, None), Outcome::Unapplied(_)), "an impossible number is kept as unapplied");
}
