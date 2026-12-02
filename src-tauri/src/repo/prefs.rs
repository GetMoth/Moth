use std::collections::HashMap;

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

use crate::prefs::Prefs;

pub(super) fn lenient<T: rusqlite::types::FromSql>(r: &rusqlite::Row, idx: usize, what: &str, default: T) -> T {
    match r.get::<_, T>(idx) {
        Ok(v) => v,
        Err(e) => {
            log::warn!("ignoring unreadable stored value for {what}: {e}");
            default
        }
    }
}

fn keep_readable<V>(table: &str, rows: impl Iterator<Item = rusqlite::Result<Option<V>>>) -> Result<Vec<V>> {
    let mut out = Vec::new();
    let mut skipped = 0usize;
    for row in rows {
        match row? {
            Some(v) => out.push(v),
            None => skipped += 1,
        }
    }
    if skipped > 0 {
        log::warn!("skipped {skipped} unreadable row(s) in {table}");
    }
    Ok(out)
}

pub(super) fn load_scalar_prefs(conn: &Connection, uuid: &str) -> Result<Prefs> {
    let scalars = conn
        .query_row(
            "SELECT hours_per_week, goal, sort_order, milestones_seen_at, plan_slots, tracking_since, onboarding_done, week_start FROM prefs WHERE uuid = ?1",
            [uuid],
            |r| {
                let d = Prefs::default();
                Ok(Prefs {
                    hours_per_week: lenient(r, 0, "hours_per_week", d.hours_per_week),
                    goal: lenient(r, 1, "goal", d.goal),
                    sort_order: lenient(r, 2, "sort_order", d.sort_order),
                    milestones_seen_at: lenient(r, 3, "milestones_seen_at", None),
                    plan_slots: lenient(r, 4, "plan_slots", d.plan_slots),
                    tracking_since: lenient(r, 5, "tracking_since", None),
                    onboarding_done: lenient(r, 6, "onboarding_done", d.onboarding_done),
                    week_start: lenient(r, 7, "week_start", d.week_start),
                    ..Prefs::default()
                })
            },
        )
        .optional()?;

    Ok(scalars.unwrap_or_default())
}

pub(super) fn load_shelf_tags(conn: &Connection, uuid: &str) -> Result<HashMap<String, Vec<String>>> {
    let mut stmt = conn.prepare(
        "SELECT sg.appid, s.name FROM shelf_games sg JOIN shelves s ON s.id = sg.shelf_id WHERE s.uuid = ?1 ORDER BY s.name",
    )?;
    let mut tags: HashMap<String, Vec<String>> = HashMap::new();
    for row in stmt.query_map([uuid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (appid, shelf) = row?;
        tags.entry(appid).or_default().push(shelf);
    }
    Ok(tags)
}

pub(super) fn load_shelf_names(conn: &Connection, uuid: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT name FROM shelves WHERE uuid = ?1 ORDER BY id")?;
    let rows = stmt.query_map([uuid], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(super) fn load_recon_ignored(conn: &Connection, uuid: &str) -> Result<HashMap<String, i64>> {
    let mut stmt = conn.prepare("SELECT appid, store, store_minutes FROM recon_ignored WHERE uuid = ?1")?;
    let rows = stmt.query_map([uuid], |r| Ok(r.get::<_, String>(0).ok().zip(r.get::<_, String>(1).ok()).zip(r.get::<_, i64>(2).ok()).map(|((appid, store), minutes)| (format!("{appid}:{store}"), minutes))))?;
    Ok(keep_readable("recon_ignored", rows)?.into_iter().collect())
}

pub(super) fn load_plan_reminders(conn: &Connection, uuid: &str) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT day, appid FROM plan_reminders WHERE uuid = ?1")?;
    let rows = stmt.query_map([uuid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(super) fn load_queue(conn: &Connection, uuid: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT appid FROM prefs_queue WHERE uuid = ?1 ORDER BY position")?;
    let rows = stmt.query_map([uuid], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

// Composite (appid, kind) key folded into "appid:kind", like `dismissed_gaps`.
pub(super) fn load_worth_noting(conn: &Connection, uuid: &str) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT appid, kind, state FROM prefs_worth_noting WHERE uuid = ?1")?;
    let mut out = HashMap::new();
    for row in stmt.query_map([uuid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))? {
        let (appid, kind, state) = row?;
        out.insert(format!("{appid}:{kind}"), state);
    }
    Ok(out)
}

pub fn load_prefs(conn: &Connection, uuid: &str) -> Result<Prefs> {
    let mut prefs = load_scalar_prefs(conn, uuid)?;

    prefs.selected = load_queue(conn, uuid)?;
    prefs.endless = string_set(conn, "prefs_endless", "appid", uuid)?;
    prefs.wishlist = string_set(conn, "prefs_wishlist", "appid", uuid)?;
    prefs.hidden = string_set(conn, "prefs_hidden", "appid", uuid)?;
    prefs.dismissed_gaps = string_set(conn, "prefs_dismissed_gaps", "gap_key", uuid)?;
    prefs.completed = string_map(conn, "prefs_completed", "completed_at", uuid)?;
    prefs.finished_before_moth = string_set(conn, "prefs_finished_before_moth", "appid", uuid)?;
    prefs.finished_before_moth.retain(|a| prefs.completed.contains_key(a));
    prefs.manual_times = f64_map(conn, "prefs_manual_times", "hours", uuid)?;
    prefs.tags = load_shelf_tags(conn, uuid)?;
    prefs.set_aside = string_map(conn, "prefs_set_aside", "set_at", uuid)?;
    prefs.worth_noting = load_worth_noting(conn, uuid)?;
    prefs.wishlist_alerts = string_set(conn, "prefs_wishlist_alerts", "appid", uuid)?;
    prefs.dropped = string_map(conn, "prefs_dropped", "dropped_at", uuid)?;
    prefs.plan_pins = i64_map(conn, "plan_pins", "lane", uuid)?;
    prefs.plan_due = string_map(conn, "plan_due", "due", uuid)?;
    prefs.plan_due_release = string_map(conn, "plan_due_release", "release_appid", uuid)?;
    prefs.game_goals = string_map(conn, "game_goals", "body", uuid)?;
    prefs.length_choice = string_map(conn, "prefs_length_choice", "length", uuid)?;
    prefs.saved_views = conn
        .prepare("SELECT id, body FROM saved_views WHERE uuid = ?1")?
        .query_map(params![uuid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    prefs.plan_reminders = load_plan_reminders(conn, uuid)?;
    prefs.ownership = string_map(conn, "prefs_ownership", "kind", uuid)?;
    prefs.hour_fixes = f64_map(conn, "prefs_hour_fixes", "hours", uuid)?;
    prefs.recon_ignored = load_recon_ignored(conn, uuid)?;
    prefs.shelves = load_shelf_names(conn, uuid)?;
    prefs.kind_choice = string_map(conn, "prefs_kind_choice", "choice", uuid)?;
    prefs.wishlist_origin = string_map(conn, "prefs_wishlist_origin", "origin", uuid)?;
    prefs.wishlist_added = string_map(conn, "prefs_wishlist_added", "added", uuid)?;
    prefs.dismissed_wishlist_import = string_set(conn, "prefs_wishlist_dismissed", "appid", uuid)?;

    Ok(prefs)
}

pub(super) fn string_set(conn: &Connection, table: &str, col: &str, uuid: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!("SELECT {col} FROM {table} WHERE uuid = ?1 ORDER BY rowid"))?;
    let rows = stmt.query_map([uuid], |r| Ok(r.get::<_, String>(0).ok()))?;
    keep_readable(table, rows)
}

fn typed_map<V: rusqlite::types::FromSql>(conn: &Connection, table: &str, col: &str, uuid: &str) -> Result<HashMap<String, V>> {
    let mut stmt = conn.prepare(&format!("SELECT appid, {col} FROM {table} WHERE uuid = ?1"))?;
    let rows = stmt.query_map([uuid], |r| Ok(r.get::<_, String>(0).ok().zip(r.get::<_, V>(1).ok())))?;
    Ok(keep_readable(table, rows)?.into_iter().collect())
}

pub(super) fn string_map(conn: &Connection, table: &str, col: &str, uuid: &str) -> Result<HashMap<String, String>> {
    typed_map(conn, table, col, uuid)
}

pub(super) fn f64_map(conn: &Connection, table: &str, col: &str, uuid: &str) -> Result<HashMap<String, f64>> {
    typed_map(conn, table, col, uuid)
}

pub(super) fn i64_map(conn: &Connection, table: &str, col: &str, uuid: &str) -> Result<HashMap<String, i64>> {
    typed_map(conn, table, col, uuid)
}

pub fn save_prefs(conn: &Connection, uuid: &str, prefs: &Prefs) -> Result<()> {
    write_prefs(conn, uuid, prefs, false)
}

/// `save_prefs` for first-run defaults the person did not choose: the scalar preferences go in at wall time 0, so
/// the values of a device they already use win when the two pair, and a value somebody chose is left as it is.
pub fn save_prefs_unchosen(conn: &Connection, uuid: &str, prefs: &Prefs) -> Result<()> {
    write_prefs(conn, uuid, prefs, true)
}

fn write_prefs(conn: &Connection, uuid: &str, prefs: &Prefs, unchosen: bool) -> Result<()> {
    let mut kept = prefs.clone();
    kept.wishlist_added.retain(|appid, _| prefs.wishlist.contains(appid));
    let prefs = &kept;
    crate::db::write(conn, |tx| {
        let old = load_prefs(tx, uuid)?;
        let has_row: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM prefs WHERE uuid = ?1)", [uuid], |r| r.get(0))?;
        let (scalar, rest): (Vec<_>, Vec<_>) = crate::prefs_rows::edits(&old, prefs).into_iter().partition(|(table, _, _)| *table == "prefs_scalar");
        if !has_row && scalar.is_empty() {
            tx.execute(
                "INSERT INTO prefs (uuid, hours_per_week, goal, sort_order, milestones_seen_at, plan_slots, tracking_since, onboarding_done, week_start) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![uuid, prefs.hours_per_week, prefs.goal, prefs.sort_order, prefs.milestones_seen_at, prefs.plan_slots, prefs.tracking_since, prefs.onboarding_done, prefs.week_start],
            )?;
        }
        crate::set_events::put_many(tx, uuid, rest)?;
        let (seeds, real): (Vec<_>, Vec<_>) = scalar.into_iter().partition(|(_, parts, _)| unchosen && matches!(parts.first().map(String::as_str), Some("hours_per_week" | "week_start")));
        crate::set_events::put_many_unchosen(tx, uuid, seeds)?;
        crate::set_events::put_many(tx, uuid, real)?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::test_support::*;
    use crate::repo::*;

    // A fresh in-memory DB per test, schema applied by db::open the same
    // way the real app does it -- these exercise the actual SQL, not a
    // mock, so a broken migration or a typo'd column name fails here too.
    #[test]
    fn wrongly_typed_stored_values_fall_back_instead_of_failing_the_load() {
        let conn = mem_conn();
        let uuid = current_user(&conn).unwrap();
        let mut prefs = load_prefs(&conn, &uuid).unwrap();
        prefs.manual_times.insert("1".into(), 2.0);
        prefs.manual_times.insert("2".into(), 3.0);
        prefs.plan_pins.insert("1".into(), 1);
        save_prefs(&conn, &uuid, &prefs).unwrap();
        conn.execute("UPDATE prefs SET hours_per_week = 'lots', plan_slots = 'two'", []).unwrap();
        conn.execute("UPDATE prefs_manual_times SET hours = 'many' WHERE appid = '1'", []).unwrap();
        conn.execute("UPDATE plan_pins SET lane = 'top'", []).unwrap();
        conn.execute("INSERT INTO recon_ignored (uuid, appid, store, store_minutes) VALUES (?1, '10', 'Steam', 720.5), (?1, '11', 'Steam', 'abc'), (?1, '12', 'Steam', 30)", [&uuid]).unwrap();
        conn.execute("INSERT OR REPLACE INTO settings_toggles (uuid, key, enabled) VALUES (?1, 'notify_finished', 'yes')", [&uuid]).unwrap();

        let back = load_prefs(&conn, &uuid).unwrap();
        let d = crate::prefs::Prefs::default();
        assert_eq!(back.hours_per_week, d.hours_per_week);
        assert_eq!(back.plan_slots, d.plan_slots);
        assert_eq!(back.manual_times.get("2"), Some(&3.0));
        assert!(!back.manual_times.contains_key("1") && back.plan_pins.is_empty());
        assert_eq!(back.recon_ignored, HashMap::from([("12:Steam".to_string(), 30)]));
        assert!(load_settings_toggles(&conn, &uuid).is_ok());
        crate::backup::build(&conn, "2026-10-24T10:00:00+02:00").unwrap();

        let mut next = back;
        next.hours_per_week = 6.0;
        save_prefs(&conn, &uuid, &next).unwrap();
        assert_eq!(load_prefs(&conn, &uuid).unwrap().hours_per_week, 6.0);
    }

    #[test]
    fn saving_prefs_rewrites_only_the_tables_that_changed() {
        let conn = mem_conn();
        let user = current_user(&conn).unwrap();
        let mut prefs = load_prefs(&conn, &user).unwrap();
        prefs.selected = vec!["1".into(), "2".into()];
        save_prefs(&conn, &user, &prefs).unwrap();
        conn.execute_batch(
            "CREATE TRIGGER queue_untouched_ins BEFORE INSERT ON prefs_queue BEGIN SELECT RAISE(ABORT, 'queue rewritten'); END;
             CREATE TRIGGER queue_untouched_del BEFORE DELETE ON prefs_queue BEGIN SELECT RAISE(ABORT, 'queue rewritten'); END;",
        )
        .unwrap();
        prefs.hidden = vec!["3".into()];
        save_prefs(&conn, &user, &prefs).unwrap();
        let again = load_prefs(&conn, &user).unwrap();
        assert_eq!(again.hidden, vec!["3".to_string()]);
        assert_eq!(again.selected, vec!["1".to_string(), "2".to_string()]);
    }

    #[test]
    fn save_prefs_with_duplicate_ids_keeps_the_change() {
        let conn = mem_conn();
        let uuid = current_user(&conn).unwrap();
        let mut prefs = load_prefs(&conn, &uuid).unwrap();
        prefs.wishlist = vec!["local:a".into(), "local:b".into(), "local:a".into()];
        prefs.hidden = vec!["1".into(), "1".into()];
        prefs.dismissed_gaps = vec!["g".into(), "g".into()];
        save_prefs(&conn, &uuid, &prefs).unwrap();
        let back = load_prefs(&conn, &uuid).unwrap();
        assert_eq!(back.wishlist.len(), 2);
        assert_eq!(back.hidden, vec!["1".to_string()]);
        assert_eq!(back.dismissed_gaps, vec!["g".to_string()]);
    }

    #[test]
    fn save_prefs_round_trips_patched_fields() {
        let conn = mem_conn();
        let uuid = current_user(&conn).unwrap();
        let mut prefs = load_prefs(&conn, &uuid).unwrap();
        prefs.hours_per_week = 12.5;
        prefs.selected = vec!["100".to_string(), "200".to_string()];
        prefs.tags.insert("100".to_string(), vec!["cozy".to_string()]);
        save_prefs(&conn, &uuid, &prefs).unwrap();

        let reloaded = load_prefs(&conn, &uuid).unwrap();
        assert_eq!(reloaded.hours_per_week, 12.5);
        assert_eq!(reloaded.selected, vec!["100".to_string(), "200".to_string()]);
        assert_eq!(reloaded.tags.get("100"), Some(&vec!["cozy".to_string()]));
    }

    #[test]
    fn library_prefs_round_trip_and_shelves_outlive_their_games() {
        let conn = mem_conn();
        let uuid = current_user(&conn).unwrap();
        let mut prefs = load_prefs(&conn, &uuid).unwrap();
        prefs.shelves = vec!["Couch".into(), "Empty".into()];
        prefs.tags.insert("gog:1".into(), vec!["Couch".into()]);
        prefs.hour_fixes.insert("100".into(), -1.5);
        prefs.recon_ignored.insert("gog:1:Steam".into(), 720);
        save_prefs(&conn, &uuid, &prefs).unwrap();

        let back = load_prefs(&conn, &uuid).unwrap();
        assert_eq!(back.shelves, vec!["Couch".to_string(), "Empty".to_string()]);
        assert_eq!(back.hour_fixes.get("100"), Some(&-1.5));
        assert_eq!(back.recon_ignored.get("gog:1:Steam"), Some(&720));
        assert_eq!(back.tags.get("gog:1"), Some(&vec!["Couch".to_string()]));

        let mut gone = back;
        gone.shelves.retain(|s| s != "Empty");
        gone.tags.clear();
        save_prefs(&conn, &uuid, &gone).unwrap();
        assert_eq!(load_prefs(&conn, &uuid).unwrap().shelves, vec!["Couch".to_string()]);
        let mut none = load_prefs(&conn, &uuid).unwrap();
        none.shelves.clear();
        save_prefs(&conn, &uuid, &none).unwrap();
        assert!(load_prefs(&conn, &uuid).unwrap().shelves.is_empty());
    }

    #[test]
    fn the_before_moth_flag_round_trips_and_only_lives_on_finished_games() {
        let conn = mem_conn();
        let uuid = current_user(&conn).unwrap();
        let mut prefs = load_prefs(&conn, &uuid).unwrap();
        prefs.completed.insert("100".into(), "2026-01-02".into());
        prefs.completed.insert("200".into(), "2026-10-02".into());
        prefs.finished_before_moth = vec!["100".into(), "100".into(), "300".into()];
        save_prefs(&conn, &uuid, &prefs).unwrap();
        assert_eq!(load_prefs(&conn, &uuid).unwrap().finished_before_moth, ["100"], "no duplicates, nothing for an unfinished game");

        let mut back = load_prefs(&conn, &uuid).unwrap();
        back.completed.remove("100");
        save_prefs(&conn, &uuid, &back).unwrap();
        assert!(load_prefs(&conn, &uuid).unwrap().finished_before_moth.is_empty(), "un-finishing drops the flag");
    }

    #[test]
    fn v20_prefs_round_trip_and_queue_keeps_its_order() {
        let conn = mem_conn();
        let uuid = current_user(&conn).unwrap();
        let mut prefs = load_prefs(&conn, &uuid).unwrap();
        prefs.selected = vec!["300".into(), "100".into(), "200".into(), "100".into()];
        prefs.dropped.insert("400".into(), "2026-10-14".into());
        prefs.plan_pins.insert("300".into(), 1);
        prefs.plan_due.insert("300".into(), "2026-12-25".into());
        prefs.game_goals.insert("300".into(), r#"{"mode":"new_run","length":"main","start_day":"2026-11-09"}"#.into());
        prefs.plan_reminders.insert("2026-10-17".into(), "300".into());
        prefs.ownership.insert("100".into(), "game_pass".into());
        prefs.tags.insert("100".into(), vec!["Couch".into(), "Short".into()]);
        save_prefs(&conn, &uuid, &prefs).unwrap();

        let reloaded = load_prefs(&conn, &uuid).unwrap();
        assert_eq!(reloaded.selected, vec!["300".to_string(), "100".to_string(), "200".to_string()]);
        assert_eq!(reloaded.dropped.get("400").map(String::as_str), Some("2026-10-14"));
        assert_eq!(reloaded.plan_pins.get("300"), Some(&1));
        assert_eq!(reloaded.plan_reminders.get("2026-10-17").map(String::as_str), Some("300"));
        assert_eq!(reloaded.plan_due.get("300").map(String::as_str), Some("2026-12-25"));
        assert!(reloaded.game_goals["300"].contains("new_run"));
        assert_eq!(reloaded.ownership.get("100").map(String::as_str), Some("game_pass"));
        assert_eq!(reloaded.tags.get("100"), Some(&vec!["Couch".to_string(), "Short".to_string()]));
    }

    #[test]
    fn an_emptied_shelf_survives_its_last_game() {
        let conn = mem_conn();
        let uuid = current_user(&conn).unwrap();
        let mut prefs = load_prefs(&conn, &uuid).unwrap();
        prefs.tags.insert("100".into(), vec!["Couch".into()]);
        save_prefs(&conn, &uuid, &prefs).unwrap();
        let mut prefs = load_prefs(&conn, &uuid).unwrap();
        prefs.tags.clear();
        save_prefs(&conn, &uuid, &prefs).unwrap();

        let shelves: i64 = conn.query_row("SELECT count(*) FROM shelves WHERE uuid = ?1 AND name = 'Couch'", [&uuid], |r| r.get(0)).unwrap();
        assert_eq!(shelves, 1);
        assert!(load_prefs(&conn, &uuid).unwrap().tags.is_empty());
    }

    #[test]
    fn week_start_defaults_to_monday_and_round_trips_sunday() {
        let conn = mem_conn();
        let uuid = current_user(&conn).unwrap();
        let mut prefs = load_prefs(&conn, &uuid).unwrap();
        assert_eq!(prefs.week_start, "monday");
        prefs.week_start = "sunday".to_string();
        save_prefs(&conn, &uuid, &prefs).unwrap();
        assert_eq!(load_prefs(&conn, &uuid).unwrap().week_start, "sunday");
    }
}
