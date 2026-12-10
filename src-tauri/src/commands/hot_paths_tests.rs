//! Behaviour tests for the commands the shell, Tonight, Library and the game card call at start or on
//! every view (`app/src/main.tsx`, `App.tsx`, `screens/{tonight,library,card}`). A `#[tauri::command]`
//! takes `State<AppState>`, which only a running app can make, so each test drives the layer the
//! command body hands its `&AppState` (or the connection it opens) to: the same calls, in the same
//! order, against a real database file in a temp dir. The command-contract test checks names and
//! shapes; these check what the bodies answer for an empty database, a known game and a missing id.

use std::path::PathBuf;

use super::*;
use super::tonight::queue_add;
use crate::undo::UndoStore;

/// A data dir with a fresh database, and the `AppState` a command would get for it.
struct Scratch {
    dir: PathBuf,
    state: AppState,
}

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("moth-hot-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        Self { dir, state }
    }

    fn with_games(games: &[(&str, &str)]) -> Self {
        let s = Self::new();
        let conn = s.state.open().unwrap();
        for (appid, name) in games {
            repo::insert_local_game(&conn, appid, name).unwrap();
        }
        s
    }

    fn prefs(&self) -> moth_core::prefs::Prefs {
        let conn = self.state.open_read().unwrap();
        repo::load_prefs(&conn, &repo::current_user(&conn).unwrap()).unwrap()
    }

    /// The saved prefs as JSON: `Prefs` has no `PartialEq`, and the stored form is what must not change.
    fn saved(&self) -> serde_json::Value {
        serde_json::to_value(self.prefs()).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

// ---- get_watch_status (the header pill and Tonight's live card, polled) ----

#[test]
fn watch_status_on_an_empty_database_is_a_watcher_that_is_not_running_and_nothing_live() {
    let s = Scratch::new();
    let status = views::live_status(&s.state.open_read().unwrap(), &s.dir).unwrap();
    assert!(!status.alive, "no heartbeat file: the watcher is not running");
    assert!(status.live.is_none() && status.open_sessions.is_empty());
    assert!(status.elsewhere.is_none());
    assert_eq!(status.detection_paused_until, None);
}

#[test]
fn a_fresh_heartbeat_reads_as_a_live_watcher_and_a_stale_one_does_not() {
    let s = Scratch::new();
    let write = |at: chrono::DateTime<chrono::Utc>| std::fs::write(s.dir.join("watch_status.json"), serde_json::json!({"updated_at": at.to_rfc3339(), "pid": 1, "open_sessions": []}).to_string()).unwrap();
    let conn = s.state.open_read().unwrap();
    write(chrono::Utc::now());
    assert!(views::live_status(&conn, &s.dir).unwrap().alive);
    write(chrono::Utc::now() - chrono::Duration::minutes(10));
    assert!(!views::live_status(&conn, &s.dir).unwrap().alive);
    std::fs::write(s.dir.join("watch_status.json"), "{not json").unwrap();
    assert!(views::live_status(&conn, &s.dir).is_err() || !views::live_status(&conn, &s.dir).unwrap().alive, "a broken file never reads as alive");
}

#[test]
fn a_timer_is_the_live_session_by_name_and_pause_resume_and_stop_reach_the_status() {
    let s = Scratch::with_games(&[("local:hades", "Hades")]);
    let conn = s.state.open().unwrap();
    let act = |action| {
        crate::live::apply(&conn, &s.dir, None, action).unwrap();
        views::live_status(&conn, &s.dir).unwrap()
    };
    let started = act(crate::live::Action::StartTimer("local:hades".into()));
    let live = started.live.as_ref().expect("the timer is live");
    assert_eq!((live.appid.as_str(), live.name.as_str(), live.source.as_str(), live.paused), ("local:hades", "Hades", "timer", false));
    assert_eq!(started.open_sessions.len(), 1);
    assert_eq!((started.open_sessions[0].appid.as_str(), started.open_sessions[0].start.as_str()), ("local:hades", live.start.as_str()));
    assert!(act(crate::live::Action::Pause).live.unwrap().paused);
    assert!(!act(crate::live::Action::Resume).live.unwrap().paused);
    let stopped = act(crate::live::Action::Stop);
    assert!(stopped.live.is_none() && stopped.open_sessions.is_empty());
}

#[test]
fn paused_detection_shows_until_it_is_resumed() {
    let s = Scratch::new();
    let conn = s.state.open().unwrap();
    crate::live::apply(&conn, &s.dir, None, crate::live::Action::PauseDetection { minutes: 60 }).unwrap();
    let until = views::live_status(&conn, &s.dir).unwrap().detection_paused_until.expect("paused");
    let at = chrono::DateTime::parse_from_rfc3339(&until).unwrap();
    assert!(at > chrono::Utc::now() + chrono::Duration::minutes(55) && at <= chrono::Utc::now() + chrono::Duration::minutes(61), "{until}");
    crate::live::apply(&conn, &s.dir, None, crate::live::Action::ResumeDetection).unwrap();
    assert_eq!(views::live_status(&conn, &s.dir).unwrap().detection_paused_until, None);
}

// ---- play / play_timer (Tonight's Play button) ----

#[test]
fn play_timer_refuses_a_game_that_is_not_in_the_library_and_starts_nothing() {
    let s = Scratch::with_games(&[("local:hades", "Hades")]);
    let conn = s.state.open().unwrap();
    assert_eq!(ensure_game_known(&conn, "local:nope"), Err("no game local:nope in the library".to_string()));
    assert!(timer_needed(&conn, "local:nope").is_err());
    assert!(views::live_status(&conn, &s.dir).unwrap().live.is_none());
}

#[test]
fn a_play_answers_the_games_message_with_the_live_status() {
    let s = Scratch::with_games(&[("local:hades", "Hades")]);
    let conn = s.state.open().unwrap();
    assert!(timer_needed(&conn, "local:hades").unwrap(), "a local game no watcher can see gets a timer");
    crate::live::apply(&conn, &s.dir, None, crate::live::Action::StartTimer("local:hades".into())).unwrap();
    let r = result_of(&conn, &s.dir, "local:hades", PlayParts::default()).unwrap();
    assert!(!r.timer && !r.launched && !r.started && r.problem.is_none() && r.confirm.is_none());
    assert!(r.message.contains("Hades"), "{}", r.message);
    assert_eq!(r.status.live.map(|l| l.appid), Some("local:hades".to_string()));
    let unknown = result_of(&conn, &s.dir, "local:nope", PlayParts::default()).unwrap();
    assert!(unknown.message.contains("local:nope"), "a name missing from the library falls back to the id: {}", unknown.message);
}

// ---- get_tonight_view, get_coming_up and the queue commands ----

#[test]
fn tonight_and_coming_up_build_on_a_read_only_connection_to_an_empty_database() {
    let s = Scratch::new();
    let ro = s.state.open_read().unwrap();
    let view = crate::tonight::build_view(&ro, &s.dir).unwrap();
    assert!(view.up_next.items.is_empty() && view.now.game.is_none() && view.lately.is_empty());
    let coming = crate::tonight::coming_up(&ro, &s.dir).unwrap();
    assert!(coming.months.is_empty());
    assert!(!coming.empty.is_empty() && !coming.title.is_empty(), "the empty state has words");
}

#[test]
fn adding_a_known_game_to_the_queue_saves_it_shows_it_in_up_next_and_can_be_undone() {
    let s = Scratch::with_games(&[("local:hades", "Hades"), ("local:celeste", "Celeste")]);
    let undo = UndoStore::default();
    let changed = queue_add(&s.state, &undo, "local:hades").unwrap();
    assert_eq!(changed.toast, "Hades added to the queue.");
    assert!(!changed.undo.is_empty());
    assert_eq!(changed.view.up_next.items.iter().map(|i| i.appid.as_str()).collect::<Vec<_>>(), ["local:hades"]);
    assert_eq!(s.prefs().selected, ["local:hades"], "saved, not only answered");
    let fresh = crate::tonight::build_view(&s.state.open_read().unwrap(), &s.dir).unwrap();
    assert_eq!(fresh.up_next.items.len(), 1, "a later get_tonight_view sees it");

    let entry = undo.take(&changed.undo).expect("the token undoes the change");
    crate::undo::apply(&mut s.state.open().unwrap(), entry).unwrap();
    assert!(s.prefs().selected.is_empty());
    assert!(undo.take(&changed.undo).is_none(), "a token undoes once");
}

#[test]
fn adding_a_missing_game_to_the_queue_is_refused_and_saves_nothing() {
    let s = Scratch::with_games(&[("local:hades", "Hades")]);
    let undo = UndoStore::default();
    let before = s.saved();
    assert_eq!(queue_add(&s.state, &undo, "local:nope").unwrap_err(), "no game local:nope in the library");
    assert_eq!(s.saved(), before);
}

#[test]
fn adding_another_stores_copy_of_a_queued_game_does_not_queue_it_twice() {
    let s = Scratch::new();
    crate::game_kinds::tests::mixed_group(&s.state.open().unwrap(), ["game", "game"]);
    let undo = UndoStore::default();
    queue_add(&s.state, &undo, "gog:9").unwrap();
    let first = s.prefs().selected;
    assert_eq!(first.len(), 1);
    queue_add(&s.state, &undo, "1145360").unwrap();
    assert_eq!(s.prefs().selected, first);
}

#[test]
fn a_tonight_change_with_nothing_to_do_answers_the_view_with_no_toast_and_no_undo() {
    let s = Scratch::with_games(&[("local:hades", "Hades")]);
    let undo = UndoStore::default();
    queue_add(&s.state, &undo, "local:hades").unwrap();
    let before = s.saved();
    let same = crate::tonight::change_if(&s.state, &undo, |_, prefs| {
        prefs.selected.clear();
        Ok(None)
    })
    .unwrap();
    assert_eq!((same.toast.as_str(), same.undo.as_str()), ("", ""));
    assert_eq!(same.view.up_next.items.len(), 1);
    assert_eq!(s.saved(), before, "the prefs the closure touched were not saved");
}

#[test]
fn a_tonight_change_that_fails_part_way_saves_nothing() {
    let s = Scratch::with_games(&[("local:hades", "Hades")]);
    let undo = UndoStore::default();
    let before = s.saved();
    let failed = crate::tonight::change(&s.state, &undo, |_, prefs| {
        prefs.hours_per_week = 40.0;
        Err("refused".to_string())
    });
    assert_eq!(failed.unwrap_err(), "refused");
    assert_eq!(s.saved(), before);
}

// ---- get_coming_back (the "Welcome back" question after a session) ----

#[test]
fn coming_back_asks_nothing_for_a_missing_game_or_one_never_played() {
    let s = Scratch::with_games(&[("local:hades", "Hades")]);
    let ro = s.state.open_read().unwrap();
    let now = chrono::Utc::now();
    assert!(crate::coming_back::build(&ro, &s.dir, "local:nope", now, chrono::Utc).unwrap().is_none());
    assert!(crate::coming_back::build(&ro, &s.dir, "local:hades", now, chrono::Utc).unwrap().is_none());
}

// ---- get_library_view, get_library_shelves, get_game_card, get_swap_view, get_log_session_view ----

#[test]
fn the_library_reads_answer_for_known_games_and_no_card_for_a_missing_id() {
    let s = Scratch::with_games(&[("local:hades", "Hades"), ("local:celeste", "Celeste")]);
    let (ro, w) = crate::library_commands::load_read(&s.state).unwrap();
    assert!(ro.execute("DELETE FROM local_games", []).is_err(), "every get_* reads through a connection that cannot write");
    let library = crate::library::library_view(&w);
    assert_eq!(library.total, 2);
    let mut names: Vec<&str> = library.tiles.iter().map(|t| t.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Celeste", "Hades"]);
    assert_eq!(crate::library::library_shelves(&w).all_count, library.total);

    let card = crate::library::card_view(&w, "local:hades").expect("a card for a known game");
    assert_eq!((card.appid.as_str(), card.header.name.as_str()), ("local:hades", "Hades"));
    assert!(crate::library::card_view(&w, "local:nope").is_none(), "get_game_card answers 'no game local:nope'");

    let log = crate::library::log_session_view(&w);
    let mut logged: Vec<&str> = log.games.iter().map(|g| g.appid.as_str()).collect();
    logged.sort();
    assert_eq!(logged, ["local:celeste", "local:hades"], "either game can have a session logged");
    assert!(crate::library::swap_view(&w).current.is_none(), "nothing is live, so nothing to swap from");
}

#[test]
fn a_library_status_change_saves_answers_the_card_and_refuses_a_missing_game() {
    let s = Scratch::with_games(&[("local:hades", "Hades")]);
    let undo = UndoStore::default();
    let set = |appid: &'static str| {
        crate::library_commands::change(&s.state, &undo, Some(appid), |w, prefs| {
            w.card(appid).ok_or_else(|| format!("no game {appid}"))?;
            crate::library_ops::set_status(prefs, &w.members(appid), moth_core::status::Status::Dropped, &w.today().to_string());
            Ok("dropped".to_string())
        })
    };
    let before = s.saved();
    assert_eq!(set("local:nope").unwrap_err(), "no game local:nope");
    assert_eq!(s.saved(), before, "a refused change saves nothing");
    let changed = set("local:hades").unwrap();
    assert!(!changed.undo.is_empty());
    assert_eq!(changed.card.as_ref().map(|c| c.header.status), Some(moth_core::status::Status::Dropped));
    assert!(s.prefs().dropped.contains_key("local:hades"));
    assert_eq!(changed.library.total, 1);
}

// ---- get_arrivals (Needs-you, on every Tonight load) ----

#[test]
fn arrivals_on_an_empty_database_ask_nothing() {
    let s = Scratch::new();
    assert!(crate::arrivals::build_view(&s.state.open_read().unwrap()).unwrap().prompts.is_empty());
}
