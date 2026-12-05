//! "Finished, with no hours": finds old finishes (played as a kid, no store behind them) and writes
//! the hours the person gives as hours from before Moth. The rule is `moth_core::fill_hours`; this
//! keeps the "don't ask again" answers in `fill_hours_dismissed`. See src-tauri/README.md
//! "Finished with no hours".

use moth_core::i18n::{tr, tr_with};
use crate::ipc::IpcResult;
use std::collections::HashSet;

use anyhow::Result;
use moth_core::fill_hours::{valid_hours, zero_hour_finished, FillHoursEntry, FillHoursRefusal, FillHoursView, FinishedGame, MAX_BATCH};
use moth_core::toasts;
use rusqlite::Connection;
use tauri::State;

use crate::commands::AppState;
use crate::library::{self, World};
use crate::library_commands::{change, err, load, LibraryChange};
use crate::library_ops::{self, HoursFix};
use crate::prefs::Prefs;
use crate::undo::UndoStore;
use crate::wiping::Wiping;

fn load_dismissed(conn: &Connection) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT appid FROM fill_hours_dismissed")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn stores_label(members: &[&crate::views::GameCard]) -> String {
    let mut stores: Vec<&str> = vec![];
    for c in members {
        let s = moth_core::stores::store_of(&c.appid);
        if !stores.contains(&s) {
            stores.push(s);
        }
    }
    stores.join(", ")
}

fn candidates(w: &World) -> Vec<FinishedGame> {
    w.groups
        .iter()
        .filter_map(|g| {
            let members: Vec<_> = g.members.iter().filter_map(|a| w.card(a)).collect();
            let primary = w.card(&g.primary)?;
            (primary.ownership != "wishlist" && library::group_counts(members.iter().copied())).then(|| FinishedGame {
                appid: g.primary.clone(),
                name: primary.name.clone(),
                store: stores_label(&members),
                finished: members.iter().any(|c| c.completed_at.is_some()),
                lifetime_hours: crate::views::group_played_hours(&members),
                hltb_main: members.iter().find_map(|c| c.hltb_main),
                hidden: members.iter().any(|c| c.hidden),
            })
        })
        .collect()
}

/// A game counts as dismissed when any of its copies was.
fn dismissed_groups(w: &World, dismissed: &HashSet<String>) -> HashSet<String> {
    w.groups.iter().filter(|g| g.members.iter().any(|m| dismissed.contains(m))).map(|g| g.primary.clone()).collect()
}

/// `only` narrows the question to one game (right after it was marked finished).
pub fn view(conn: &Connection, w: &World, only: Option<&str>) -> Result<FillHoursView> {
    let mut games = candidates(w);
    if let Some(appid) = only {
        let primary = w.members(appid).into_iter().next().unwrap_or_default();
        games.retain(|g| g.appid == primary);
    }
    Ok(zero_hour_finished(crate::repo::language(conn), &games, &dismissed_groups(w, &load_dismissed(conn)?)))
}

/// Writes `hours` as the game's hours from before Moth and marks its finish as one from before Moth.
pub fn fill(w: &World, prefs: &mut Prefs, appid: &str, hours: f64) -> Result<String, String> {
    let lang = w.lang();
    let hours = valid_hours(hours).map_err(|_| tr_with(lang, "Hours must be more than 0 and at most {}.", &[&(moth_core::fill_hours::MAX_HOURS as i64).to_string()]))?;
    let members = w.members(appid);
    let game = candidates(w).into_iter().find(|g| Some(&g.appid) == members.first()).ok_or_else(|| tr(lang, "Moth can't find that game any more."))?;
    if !members.iter().any(|m| prefs.completed.contains_key(m)) {
        return Err(tr_with(lang, "{} isn't marked finished any more.", &[&game.name]));
    }
    if game.lifetime_hours > 0.0 {
        return Err(tr_with(lang, "{} already has hours, so there is nothing to fill in. Change them on its card.", &[&game.name]));
    }
    let hidden = members.first().and_then(|m| prefs.hour_fixes.get(m)).copied().unwrap_or(0.0).min(0.0).abs();
    library_ops::fix_hours(prefs, &members, &HoursFix::Total { hours }, hidden, 0.0, 0.0)?;
    library_ops::set_finished_before_moth(prefs, &members, true);
    Ok(toasts::hours_filled(w.lang(), &game.name, hours))
}

pub fn dismiss(conn: &Connection, w: &World, appid: &str) -> Result<(), String> {
    let primary = w.members(appid).into_iter().next().filter(|p| w.card(p).is_some()).ok_or_else(|| format!("no game {appid}"))?;
    crate::db::write_msg(conn, |conn| {
        crate::set_events::put(conn, "", "fill_hours_dismissed", &[&primary], Some(serde_json::Value::from(1))).map_err(err)?;
        Ok(())
    })
}

#[tauri::command(async)]
pub fn get_fill_hours(state: State<AppState>, appid: Option<String>) -> IpcResult<FillHoursView> {
    let (conn, w) = crate::library_commands::load_read(&state)?;
    Ok(view(&conn, &w, appid.as_deref()).map_err(err)?)
}

/// What one Save did: the library after it (none when every row was refused) and the rows left alone.
#[derive(Debug, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FillHoursBatchChange {
    pub change: Option<LibraryChange>,
    pub refused: Vec<FillHoursRefusal>,
}

const NOTHING: &str = "nothing was written";

/// Applies each good entry and returns the toast; the others come back as refusals, untouched.
pub fn fill_batch(w: &World, prefs: &mut Prefs, entries: &[FillHoursEntry]) -> Result<(String, Vec<FillHoursRefusal>), String> {
    let lang = w.lang();
    if entries.is_empty() {
        return Err(tr(lang, "There are no hours to save."));
    }
    if entries.len() > MAX_BATCH {
        return Err(tr_with(lang, "Too many games at once (at most {}).", &[&MAX_BATCH.to_string()]));
    }
    let mut refused = vec![];
    let mut done: Vec<String> = vec![];
    let mut toasts_for_done = vec![];
    for e in entries {
        let primary = w.members(&e.appid).into_iter().next().unwrap_or_else(|| e.appid.clone());
        if done.contains(&primary) {
            refused.push(FillHoursRefusal { appid: e.appid.clone(), message: tr(lang, "That game is listed twice.") });
            continue;
        }
        match fill(w, prefs, &e.appid, e.hours) {
            Ok(t) => {
                done.push(primary);
                toasts_for_done.push(t);
            }
            Err(message) => refused.push(FillHoursRefusal { appid: e.appid.clone(), message }),
        }
    }
    let toast = match toasts_for_done.len() {
        0 => return Ok((String::new(), refused)),
        1 => toasts_for_done.remove(0),
        n => toasts::hours_filled_many(w.lang(), n),
    };
    Ok((toast, refused))
}

fn answer_batch(state: &AppState, undo: &UndoStore, entries: &[FillHoursEntry]) -> Result<FillHoursBatchChange, String> {
    let only = (entries.len() == 1).then(|| entries[0].appid.clone());
    let mut refused = vec![];
    let result = change(state, undo, only.as_deref(), |w, prefs| {
        let (toast, refusals) = fill_batch(w, prefs, entries)?;
        refused = refusals;
        if toast.is_empty() { Err(NOTHING.to_string()) } else { Ok(toast) }
    });
    match result {
        Ok(change) => Ok(FillHoursBatchChange { change: Some(change), refused }),
        Err(e) if e == NOTHING => Ok(FillHoursBatchChange { change: None, refused }),
        Err(e) => Err(e),
    }
}

#[tauri::command]
pub async fn answer_fill_hours_batch(app: tauri::AppHandle, entries: Vec<FillHoursEntry>) -> IpcResult<FillHoursBatchChange> {
    crate::writer::run(&app, "answer_fill_hours_batch", move |app| answer_fill_hours_batch_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), entries)).await
}

pub fn answer_fill_hours_batch_now(state: State<AppState>, undo: State<UndoStore>, wiping: State<Wiping>, entries: Vec<FillHoursEntry>) -> Result<FillHoursBatchChange, String> {
    wiping.check()?;
    answer_batch(&state, &undo, &entries)
}

#[tauri::command]
pub async fn dismiss_fill_hours(app: tauri::AppHandle, appid: String) -> IpcResult<()> {
    crate::writer::run(&app, "dismiss_fill_hours", move |app| dismiss_fill_hours_now(tauri::Manager::state(app), tauri::Manager::state(app), appid)).await
}

pub fn dismiss_fill_hours_now(state: State<AppState>, wiping: State<Wiping>, appid: String) -> Result<(), String> {
    wiping.check()?;
    let (conn, w) = load(&state)?;
    dismiss(&conn, &w, &appid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo;

    struct Scratch {
        dir: std::path::PathBuf,
        conn: Connection,
    }

    impl Scratch {
        fn new() -> Scratch {
            let dir = std::env::temp_dir().join(format!("moth-fill-hours-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
            Scratch { dir, conn }
        }

        fn world(&self) -> World {
            World::load(&self.conn, &self.dir).unwrap()
        }

        fn finish(&self, appid: &str) {
            let user = repo::current_user(&self.conn).unwrap();
            let mut prefs = repo::load_prefs(&self.conn, &user).unwrap();
            prefs.completed.insert(appid.to_string(), "2026-01-01".to_string());
            repo::save_prefs(&{ Connection::open(self.dir.join("moth.sqlite3")).unwrap() }, &user, &prefs).unwrap();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.dir).ok();
        }
    }

    fn asked(s: &Scratch, only: Option<&str>) -> Vec<String> {
        view(&s.conn, &s.world(), only).unwrap().prompts.into_iter().map(|p| p.appid).collect()
    }

    #[test]
    fn a_finished_game_with_no_hours_is_asked_about_and_carries_its_hltb_time() {
        let s = Scratch::new();
        repo::insert_local_game(&s.conn, "local:1", "Old Game").unwrap();
        repo::insert_local_game(&s.conn, "local:2", "Unfinished").unwrap();
        repo::upsert_hltb_time(&s.conn, "local:1", Some(12.0), None, None, false).unwrap();
        s.finish("local:1");
        let v = view(&s.conn, &s.world(), None).unwrap();
        assert_eq!(v.prompts.len(), 1);
        assert_eq!((v.prompts[0].appid.as_str(), v.prompts[0].hltb_main), ("local:1", Some(12.0)));
    }

    #[test]
    fn a_finished_game_with_a_session_is_left_alone() {
        let s = Scratch::new();
        repo::insert_local_game(&s.conn, "local:1", "Played").unwrap();
        s.finish("local:1");
        repo::append_session(&s.conn, &repo::NewSession { appid: "local:1", start: "2026-01-01T10:00:00+00:00", end: "2026-01-01T11:00:00+00:00", minutes: 60.0, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: None }).unwrap();
        assert!(asked(&s, None).is_empty());
    }

    #[test]
    fn typed_hours_become_the_total_when_a_negative_fix_had_cancelled_the_tracked_ones() {
        let s = Scratch::new();
        repo::insert_local_game(&s.conn, "local:1", "Cancelled").unwrap();
        repo::append_session(&s.conn, &repo::NewSession { appid: "local:1", start: "2026-01-01T10:00:00+00:00", end: "2026-01-01T11:00:00+00:00", minutes: 60.0, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: None }).unwrap();
        s.finish("local:1");
        let user = repo::current_user(&s.conn).unwrap();
        let mut prefs = repo::load_prefs(&s.conn, &user).unwrap();
        prefs.hour_fixes.insert("local:1".into(), -1.0);
        repo::save_prefs(&s.conn, &user, &prefs).unwrap();
        let w = s.world();
        fill(&w, &mut prefs, "local:1", 5.0).unwrap();
        assert_eq!(prefs.hour_fixes["local:1"], 4.0, "1 tracked hour plus a 4 hour fix is the 5 typed");
    }

    #[test]
    fn dismissing_stops_the_question_for_that_game_only() {
        let s = Scratch::new();
        repo::insert_local_game(&s.conn, "local:1", "A").unwrap();
        repo::insert_local_game(&s.conn, "local:2", "B").unwrap();
        s.finish("local:1");
        s.finish("local:2");
        dismiss(&s.conn, &s.world(), "local:1").unwrap();
        dismiss(&s.conn, &s.world(), "local:1").unwrap();
        assert_eq!(asked(&s, None), ["local:2"]);
        assert!(dismiss(&s.conn, &s.world(), "local:nope").is_err());
    }

    #[test]
    fn asking_about_one_game_ignores_the_others() {
        let s = Scratch::new();
        repo::insert_local_game(&s.conn, "local:1", "A").unwrap();
        repo::insert_local_game(&s.conn, "local:2", "B").unwrap();
        s.finish("local:1");
        s.finish("local:2");
        assert_eq!(asked(&s, Some("local:2")), ["local:2"]);
    }

    #[test]
    fn the_hours_land_as_hours_from_before_moth_and_the_finish_is_marked_old() {
        let s = Scratch::new();
        repo::insert_local_game(&s.conn, "local:1", "Old Game").unwrap();
        s.finish("local:1");
        let w = s.world();
        let mut prefs = w.prefs.clone();
        assert_eq!(fill(&w, &mut prefs, "local:1", 12.0).unwrap(), "12h added to Old Game, as hours from before Moth.");
        assert_eq!(prefs.hour_fixes["local:1"], 12.0);
        assert_eq!(prefs.finished_before_moth, ["local:1"]);

        let user = repo::current_user(&s.conn).unwrap();
        let conn = Connection::open(s.dir.join("moth.sqlite3")).unwrap();
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        assert!(asked(&s, None).is_empty(), "the game now has hours");
        let card = s.world().card("local:1").unwrap().played_hours;
        assert_eq!(card, 12.0);
    }

    #[test]
    fn bad_hours_unfinished_missing_and_already_played_games_are_refused() {
        let s = Scratch::new();
        repo::insert_local_game(&s.conn, "local:1", "Old Game").unwrap();
        repo::insert_local_game(&s.conn, "local:2", "Unfinished").unwrap();
        s.finish("local:1");
        let w = s.world();
        let mut prefs = w.prefs.clone();
        for bad in [0.0, -3.0, f64::NAN, f64::INFINITY, 10_001.0] {
            assert!(fill(&w, &mut prefs, "local:1", bad).is_err(), "{bad}");
        }
        assert!(fill(&w, &mut prefs, "local:2", 5.0).is_err());
        assert!(fill(&w, &mut prefs, "local:nope", 5.0).is_err());
        assert!(prefs.hour_fixes.is_empty() && prefs.finished_before_moth.is_empty(), "a refusal changes nothing");
    }

    fn entry(appid: &str, hours: f64) -> FillHoursEntry {
        FillHoursEntry { appid: appid.into(), hours }
    }

    fn batch_scratch(n: usize) -> (Scratch, AppState, UndoStore) {
        let s = Scratch::new();
        for i in 1..=n {
            repo::insert_local_game(&s.conn, &format!("local:{i}"), &format!("Game {i}")).unwrap();
            s.finish(&format!("local:{i}"));
        }
        let state = AppState { data_dir: s.dir.clone(), repo_root: s.dir.clone() };
        (s, state, UndoStore::default())
    }

    #[test]
    fn a_batch_of_good_rows_is_one_change_with_one_undo() {
        let (s, state, undo) = batch_scratch(3);
        let r = answer_batch(&state, &undo, &[entry("local:1", 5.0), entry("local:2", 7.5), entry("local:3", 1.0)]).unwrap();
        assert!(r.refused.is_empty());
        let change = r.change.unwrap();
        assert_eq!(change.toast, "Added hours to 3 games.");
        assert!(asked(&s, None).is_empty());
        let prefs = s.world().prefs.clone();
        assert_eq!((prefs.hour_fixes["local:1"], prefs.hour_fixes["local:2"], prefs.finished_before_moth.len()), (5.0, 7.5, 3));

        let entry_back = undo.take(&change.undo).unwrap();
        let mut conn = Connection::open(s.dir.join("moth.sqlite3")).unwrap();
        crate::undo::apply(&mut conn, entry_back).unwrap();
        assert_eq!(asked(&s, None).len(), 3, "one undo brings every game back");
        assert!(s.world().prefs.hour_fixes.is_empty());
    }

    #[test]
    fn one_game_in_a_batch_keeps_the_single_game_toast_and_card() {
        let (_s, state, undo) = batch_scratch(1);
        let change = answer_batch(&state, &undo, &[entry("local:1", 12.0)]).unwrap().change.unwrap();
        assert_eq!(change.toast, "12h added to Game 1, as hours from before Moth.");
        assert!(change.card.is_some());
    }

    #[test]
    fn bad_rows_are_refused_in_words_and_the_good_ones_still_land() {
        let (s, state, undo) = batch_scratch(4);
        repo::insert_local_game(&s.conn, "local:9", "Unfinished").unwrap();
        repo::append_session(&s.conn, &repo::NewSession { appid: "local:4", start: "2026-01-01T10:00:00+00:00", end: "2026-01-01T11:00:00+00:00", minutes: 60.0, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: None }).unwrap();
        let rows = [entry("local:1", 5.0), entry("local:2", 0.0), entry("local:3", 3.0), entry("local:3", 4.0), entry("local:4", 2.0), entry("local:9", 2.0), entry("local:nope", 2.0), entry("local:1", f64::NAN)];
        let r = answer_batch(&state, &undo, &rows).unwrap();
        assert_eq!(r.change.as_ref().unwrap().toast, "Added hours to 2 games.");
        let refused: Vec<(&str, &str)> = r.refused.iter().map(|x| (x.appid.as_str(), x.message.as_str())).collect();
        assert_eq!(refused.len(), 6, "{refused:?}");
        assert!(refused.iter().any(|(a, m)| *a == "local:4" && m.starts_with("Game 4 already has hours")));
        assert!(refused.iter().any(|(a, m)| *a == "local:9" && m.contains("isn't marked finished")));
        assert!(refused.iter().any(|(a, m)| *a == "local:3" && m.contains("listed twice")));
        assert!(refused.iter().any(|(a, m)| *a == "local:2" && m.contains("more than 0")));
        let prefs = s.world().prefs.clone();
        assert_eq!((prefs.hour_fixes.get("local:1"), prefs.hour_fixes.get("local:3"), prefs.hour_fixes.get("local:2")), (Some(&5.0), Some(&3.0), None));
        assert!(!prefs.finished_before_moth.contains(&"local:2".to_string()), "a refused row writes nothing");
    }

    #[test]
    fn a_batch_where_every_row_is_refused_writes_and_pushes_nothing() {
        let (s, state, undo) = batch_scratch(1);
        let r = answer_batch(&state, &undo, &[entry("local:1", -1.0)]).unwrap();
        assert!(r.change.is_none());
        assert_eq!(r.refused.len(), 1);
        assert!(s.world().prefs.hour_fixes.is_empty());
    }

    #[test]
    fn an_empty_or_oversized_batch_is_refused_whole() {
        let (s, state, undo) = batch_scratch(1);
        assert!(answer_batch(&state, &undo, &[]).is_err());
        let many: Vec<FillHoursEntry> = (0..=MAX_BATCH).map(|i| entry(&format!("local:{i}"), 1.0)).collect();
        assert!(answer_batch(&state, &undo, &many).unwrap_err().contains("at most 2000"));
        let exact: Vec<FillHoursEntry> = (0..MAX_BATCH).map(|_| entry("local:nope", 1.0)).collect();
        assert!(answer_batch(&state, &undo, &exact).unwrap().refused.len() == MAX_BATCH);
        assert!(s.world().prefs.hour_fixes.is_empty());
    }

    #[test]
    fn the_list_names_the_stores_of_a_game() {
        let s = Scratch::new();
        repo::insert_local_game(&s.conn, "local:1", "A").unwrap();
        s.finish("local:1");
        assert_eq!(view(&s.conn, &s.world(), None).unwrap().prompts[0].store, "Local");
    }

    fn own(s: &mut Scratch, appid: &str, name: &str, minutes: i64) {
        crate::key_connector::link_account(&s.conn, moth_core::stores::Store::Itch, "1").ok();
        let account = moth_core::api_key::bucket(moth_core::stores::Store::Itch, "1");
        let mut games = repo::load_owned_games(&s.conn, &account).unwrap();
        games.insert(appid.to_string(), repo::OwnedGame { name: name.into(), playtime_minutes: minutes, installed: None });
        repo::replace_owned_games(&s.conn, &account, &games).unwrap();
    }

    #[test]
    fn a_finished_game_with_no_hours_can_be_filled_whatever_its_id_or_copies() {
        for ids in [vec!["gog:7"], vec!["epic:7"], vec!["local:7"], vec!["gog:7", "epic:7"], vec!["epic:7", "local:7"]] {
            for minutes in [0, -1] {
                let mut s = Scratch::new();
                for id in &ids {
                    if id.starts_with("local:") {
                        repo::insert_local_game(&s.conn, id, "Banner Saga 3").unwrap();
                    } else {
                        own(&mut s, id, "Banner Saga 3", minutes);
                    }
                }
                let w0 = s.world();
                let primary = w0.groups[0].primary.clone();
                s.finish(&primary);
                let v = view(&s.conn, &s.world(), Some(ids[ids.len() - 1])).unwrap();
                assert_eq!(v.prompts.len(), 1, "{ids:?} {minutes}");
                let w = s.world();
                let mut prefs = w.prefs.clone();
                let r = fill(&w, &mut prefs, &v.prompts[0].appid, 12.0);
                assert!(r.is_ok(), "{ids:?} {minutes}: {r:?}");
            }
        }
    }
}
