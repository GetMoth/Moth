//! Remote Play as a device (Phase 15a): the watcher's poll sees a console streaming app run
//! (`moth_core::remote_play`), and when it closes the time is saved on the console's device: for the
//! game picked on its card, or, when none was, kept as a question ("What did you play on PS5?") in
//! Needs you until it's answered. An unanswered stream is never put on a guessed game. See
//! src-tauri/README.md "Remote Play".

use crate::ipc::IpcResult;
use std::path::PathBuf;

use chrono::{DateTime, Datelike, Local, Utc};
use moth_core::remote_play::{self, Finished, StreamGame, Open, Pick, RemotePlayButton, RemotePlayQuestion, Streamer};
use rusqlite::{params, Connection, OptionalExtension};
use sysinfo::System;
use tauri::{AppHandle, Emitter, State};

use crate::commands::AppState;
use crate::repo;

const SOURCE: &str = "remote_play";

fn parse(at: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(at).ok().map(|d| d.with_timezone(&Utc))
}

fn load_open(conn: &Connection, s: Streamer) -> rusqlite::Result<Option<Open>> {
    let row: Option<(String, Option<String>, Option<String>)> =
        conn.query_row("SELECT start, appid, last_seen FROM remote_play_open WHERE streamer = ?1", [s.id()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
    Ok(row.and_then(|(start, appid, last_seen)| {
        let start = parse(&start)?;
        Some(Open { start, appid, last_seen: last_seen.as_deref().and_then(parse).unwrap_or(start) })
    }))
}

fn load_pick(conn: &Connection, s: Streamer) -> rusqlite::Result<Option<Pick>> {
    let row: Option<(String, String)> = conn.query_row("SELECT appid, at FROM remote_play_picks WHERE streamer = ?1", [s.id()], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    Ok(row.and_then(|(appid, at)| Some(Pick { appid, at: parse(&at)? })))
}

/// Saves a stream on its console's device.
pub(crate) fn save(conn: &Connection, appid: &str, s: Streamer, start: DateTime<Utc>, end: DateTime<Utc>) -> anyhow::Result<f64> {
    let minutes = crate::numeric::round((end - start).num_seconds() as f64 / 60.0, 1);
    let (start, end) = (start.to_rfc3339(), end.to_rfc3339());
    repo::append_session(conn, &repo::NewSession { appid, start: &start, end: &end, minutes, source: Some(SOURCE), edited: false, kind: repo::KIND_AUTO, device: Some(s.console().device()) })?;
    if let Err(e) = crate::console_events::merge_remote_play(conn) {
        log::warn!("remote play: the PlayStation hours were not checked against this stream: {e:#}");
    }
    Ok(minutes)
}

/// What one poll ended: the streams kept, as (streamer, saved to a game, or the question's id).
#[derive(Debug, PartialEq)]
pub enum Ended {
    Saved { streamer: Streamer, appid: String, minutes: f64 },
    Asked { streamer: Streamer, id: i64 },
}

/// One poll for one streaming app. Rows kept from before `last_seen` existed count as last seen at
/// their start, so they end uncertain and are asked about.
fn step_one(conn: &Connection, s: Streamer, is_running: bool, now: DateTime<Utc>) -> anyhow::Result<Option<Ended>> {
    if !is_running && load_open(conn, s)?.is_none() {
        return Ok(None);
    }
    crate::db::write(conn, |tx| step_in(tx, s, is_running, now))
}

/// The state change of one poll, inside the caller's transaction: the open row, the saved session
/// and the question change together or not at all, so a failed save leaves the stream open to be ended again.
fn step_in(conn: &Connection, s: Streamer, is_running: bool, now: DateTime<Utc>) -> anyhow::Result<Option<Ended>> {
    let open = load_open(conn, s)?;
    if open.is_none() && !is_running {
        return Ok(None);
    }
    let pick = load_pick(conn, s)?;
    let stored_start = open.as_ref().map(|o| o.start);
    let (next, done) = remote_play::step(open, is_running, now, pick.as_ref());
    match &next {
        Some(o) if Some(o.start) != stored_start => {
            conn.execute("INSERT OR REPLACE INTO remote_play_open (streamer, start, appid, last_seen) VALUES (?1, ?2, ?3, ?4)", params![s.id(), o.start.to_rfc3339(), o.appid, o.last_seen.to_rfc3339()])?;
            conn.execute("DELETE FROM remote_play_picks WHERE streamer = ?1", [s.id()])?;
        }
        Some(o) => {
            conn.execute("UPDATE remote_play_open SET last_seen = ?2 WHERE streamer = ?1", params![s.id(), o.last_seen.to_rfc3339()])?;
        }
        None => {
            conn.execute("DELETE FROM remote_play_open WHERE streamer = ?1", [s.id()])?;
        }
    }
    Ok(match done {
        Some(Finished { start, end, appid: Some(appid), .. }) => {
            let minutes = save(conn, &appid, s, start, end)?;
            Some(Ended::Saved { streamer: s, appid, minutes })
        }
        Some(Finished { start, end, appid: None, .. }) => {
            conn.execute("INSERT INTO remote_play_pending (streamer, start, end) VALUES (?1, ?2, ?3)", params![s.id(), start.to_rfc3339(), end.to_rfc3339()])?;
            Some(Ended::Asked { streamer: s, id: conn.last_insert_rowid() })
        }
        None => None,
    })
}

/// One poll: steps each streaming app with whether it runs now.
pub fn step(conn: &Connection, running: &[Streamer], now: DateTime<Utc>) -> anyhow::Result<Vec<Ended>> {
    let mut ended = Vec::new();
    for s in Streamer::ALL {
        ended.extend(step_one(conn, s, running.contains(&s), now)?);
    }
    Ok(ended)
}

/// When the watcher starts: a stream left open by a Moth that quit or crashed ended where it was last
/// seen (never now), and is asked about. Apps still running are left to the next poll.
pub fn close_stale(conn: &Connection, running: &[Streamer], now: DateTime<Utc>) -> anyhow::Result<Vec<Ended>> {
    let mut ended = Vec::new();
    for s in Streamer::ALL.into_iter().filter(|s| !running.contains(s)) {
        ended.extend(step_one(conn, s, false, now)?);
    }
    Ok(ended)
}

/// The running programs' lower-case names.
fn process_names(conn: &Connection, sys: &System) -> Vec<String> {
    let own = crate::watch::own_user(sys);
    let others = crate::watch::track_other_accounts_enabled(conn);
    sys.processes().values().filter(|p| others || !crate::watch::is_other_account(&own, p)).map(|p| p.name().to_string_lossy().to_lowercase()).collect()
}

fn question_id(ended: &Ended) -> Option<i64> {
    match ended {
        Ended::Asked { id, .. } => Some(*id),
        Ended::Saved { .. } => None,
    }
}

fn report(ended: anyhow::Result<Vec<Ended>>, app: Option<&AppHandle>) {
    match ended {
        Ok(ended) if !ended.is_empty() => {
            if let Some(app) = app {
                for e in &ended {
                    let _ = app.emit(crate::events::REMOTE_PLAY_ENDED, question_id(e));
                }
            }
        }
        Ok(_) => {}
        Err(e) => log::warn!("remote play: {e:#}"),
    }
}

/// The poll for a list of running program names. Nothing is detected while `allowed` is false
/// ("Detect games" off, or the tray's pause window open): an open stream is then left as it was and
/// ends where it was last seen once detection is back.
pub fn poll_names(conn: &Connection, names: &[String], now: DateTime<Utc>, allowed: bool) -> anyhow::Result<Vec<Ended>> {
    if !allowed {
        return Ok(Vec::new());
    }
    step(conn, &remote_play::running(names), now)
}

/// Called from the watcher's poll; a failure is logged, never a reason to stop recording.
pub fn poll(conn: &Connection, sys: &System, app: Option<&AppHandle>, allowed: bool) {
    report(poll_names(conn, &process_names(conn, sys), Utc::now(), allowed), app);
}

/// Called once when the watcher starts.
pub fn recover(conn: &Connection, sys: &System, app: Option<&AppHandle>) {
    report(close_stale(conn, &remote_play::running(&process_names(conn, sys)), Utc::now()), app);
}

fn choices(conn: &Connection, sql: &str, args: &[&dyn rusqlite::ToSql], limit: usize) -> anyhow::Result<Vec<StreamGame>> {
    let mut stmt = conn.prepare(sql)?;
    let ids: Vec<String> = stmt.query_map(args, |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(ids.into_iter().take(limit).filter_map(|appid| repo::game_name(conn, &appid).ok().map(|name| StreamGame { appid, name })).collect())
}

fn when(lang: moth_core::i18n::Lang, start: DateTime<Utc>, end: DateTime<Utc>) -> String {
    let (s, e) = (start.with_timezone(&Local), end.with_timezone(&Local));
    let day = if s.date_naive() == Local::now().date_naive() { String::new() } else { format!("{} ", moth_core::i18n::day_label_dow(lang, s.date_naive(), Local::now().year())) };
    format!("{day}{}–{}", s.format("%H:%M"), e.format("%H:%M"))
}

pub fn questions(conn: &Connection) -> anyhow::Result<Vec<RemotePlayQuestion>> {
    let mut stmt = conn.prepare("SELECT id, streamer, start, end FROM remote_play_pending ORDER BY id")?;
    let rows: Vec<(i64, String, String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (id, streamer, start, end) in rows {
        let (Some(s), Some(start), Some(end)) = (Streamer::from_id(&streamer), parse(&start), parse(&end)) else { continue };
        let lang = repo::language(conn);
        let device = s.console().device();
        let recent = choices(conn, "SELECT appid FROM sessions WHERE device = ?1 GROUP BY appid ORDER BY MAX(start) DESC LIMIT 6", &[&device], 6)?;
        let others = choices(conn, "SELECT appid FROM sessions GROUP BY appid ORDER BY MAX(start) DESC LIMIT 40", &[], 40)?;
        out.push(remote_play::question(lang, id, s, (end - start).num_seconds() as f64 / 60.0, &when(lang, start, end), recent, others));
    }
    Ok(out)
}

#[tauri::command(async)]
pub fn get_remote_play_questions(state: State<AppState>) -> IpcResult<Vec<RemotePlayQuestion>> {
    Ok(questions(&state.open_read()?).map_err(|e| e.to_string())?)
}

pub fn answer(conn: &Connection, id: i64, appid: &str) -> Result<String, String> {
    let lang = repo::language(conn);
    crate::commands::ensure_game_known(conn, appid)?;
    let (s, minutes) = crate::db::write_msg(conn, |tx| {
        let row: Option<(String, String, String)> = tx.query_row("SELECT streamer, start, end FROM remote_play_pending WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(|e| e.to_string())?;
        let (streamer, start, end) = row.ok_or_else(|| moth_core::i18n::tr(lang, "That question was already answered."))?;
        let (Some(s), Some(start), Some(end)) = (Streamer::from_id(&streamer), parse(&start), parse(&end)) else { return Err(moth_core::i18n::tr(lang, "That stream can't be read.")) };
        let minutes = save(tx, appid, s, start, end).map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM remote_play_pending WHERE id = ?1", [id]).map_err(|e| e.to_string())?;
        Ok((s, minutes))
    })?;
    let name = repo::game_name(conn, appid).map_err(|e| e.to_string())?;
    Ok(remote_play::saved_toast(repo::language(conn), &name, s.console(), minutes))
}

#[tauri::command]
pub async fn answer_remote_play(app: tauri::AppHandle, id: i64, appid: String) -> IpcResult<String> {
    crate::writer::run(&app, "answer_remote_play", move |app| answer_remote_play_now(tauri::Manager::state(app), id, appid)).await
}

pub fn answer_remote_play_now(state: State<AppState>, id: i64, appid: String) -> Result<String, String> {
    answer(&state.open()?, id, &appid)
}

/// "It wasn't a game": the stream is dropped.
#[tauri::command]
pub async fn discard_remote_play(app: tauri::AppHandle, id: i64) -> IpcResult<String> {
    crate::writer::run(&app, "discard_remote_play", move |app| discard_remote_play_now(tauri::Manager::state(app), id)).await
}

pub fn discard_remote_play_now(state: State<AppState>, id: i64) -> Result<String, String> {
    let conn = state.open()?;
    conn.execute("DELETE FROM remote_play_pending WHERE id = ?1", [id]).map_err(|e| e.to_string())?;
    Ok(moth_core::i18n::tr(repo::language(&conn), "Not recorded."))
}

/// How to open a streaming app: its program, `flatpak run <id>`, or (macOS) its `.app`.
fn find(s: Streamer) -> Option<(PathBuf, Vec<String>)> {
    if let Some(p) = s.programs().iter().find_map(|n| crate::proton_run::find_program(n)) {
        return Some((p, vec![]));
    }
    if let Some(p) = s.install_paths().iter().map(PathBuf::from).find(|p| p.exists()) {
        return if p.extension().is_some_and(|e| e == "app") { Some((PathBuf::from("/usr/bin/open"), vec!["-a".into(), p.to_string_lossy().into_owned()])) } else { Some((p, vec![])) };
    }
    let id = s.flatpak()?;
    let installed = ["/var/lib/flatpak/app"].iter().map(PathBuf::from).chain(std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/flatpak/app"))).any(|d| d.join(id).is_dir());
    if !installed {
        return None;
    }
    crate::proton_run::find_program("flatpak").map(|f| (f, vec!["run".into(), id.into()]))
}

/// "Play on PS5 (Remote Play)": for a streaming app installed here, on a game already played on that
/// console (a first stream is answered at the end instead).
#[tauri::command(async)]
pub fn get_remote_play_buttons(state: State<AppState>, appid: String) -> IpcResult<Vec<RemotePlayButton>> {
    let conn = state.open_read()?;
    let played_on = |device: &str| conn.query_row("SELECT COUNT(*) FROM sessions WHERE appid = ?1 AND device = ?2", params![appid, device], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0;
    Ok(Streamer::ALL.into_iter().filter(|s| played_on(s.console().device()) && find(*s).is_some()).map(|s| remote_play::button(repo::language(&conn), s)).collect())
}

#[tauri::command(async)]
pub fn play_remote(state: State<AppState>, appid: String, streamer: String) -> IpcResult<String> {
    let conn = state.open()?;
    let lang = repo::language(&conn);
    let s = Streamer::from_id(&streamer).ok_or_else(|| moth_core::i18n::tr(lang, "Unknown streaming app."))?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    let (program, args) = find(s).ok_or_else(|| moth_core::i18n::tr_with(lang, "{} isn't installed on this computer.", &[s.name()]))?;
    conn.execute("INSERT OR REPLACE INTO remote_play_picks (streamer, appid, at) VALUES (?1, ?2, ?3)", params![s.id(), appid, Utc::now().to_rfc3339()]).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(program);
    crate::outer_env::restore(&mut cmd);
    let mut child = cmd.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map_err(|e| moth_core::i18n::tr_with(lang, "Moth couldn't open {}: {}", &[s.name(), &e.to_string()]))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    let name = repo::game_name(&conn, &appid).map_err(|e| e.to_string())?;
    Ok(remote_play::started_toast(repo::language(&conn), s, &name, repo::detect_games_on(&conn) && !crate::live::read_state(&conn).map(|st| st.detection_paused(Utc::now())).unwrap_or(false)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::path::Path;

    fn t(min: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 10, 16, 20, 0, 0).unwrap() + chrono::Duration::minutes(min)
    }

    fn db() -> Connection {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        repo::insert_local_game(&conn, "local:elden-ring", "Elden Ring").unwrap();
        conn
    }

    #[test]
    fn an_unpicked_stream_becomes_a_question_and_its_answer_a_ps5_session() {
        let conn = db();
        stream_for(&conn, 72);
        let ended = poll_names(&conn, &[], t(72) + chrono::Duration::seconds(10), true).unwrap();
        let Ended::Asked { id, .. } = ended[0] else { panic!("{ended:?}") };
        assert_eq!(question_id(&ended[0]), Some(id));
        assert!(repo::load_sessions(&conn).unwrap().is_empty(), "nothing saved on a guessed game");
        let q = questions(&conn).unwrap();
        assert_eq!((q.len(), q[0].title.as_str()), (1, "What did you play on PS5?"));
        assert!(answer(&conn, id, "local:elden-ring").unwrap().starts_with("Saved 1h 12m of Elden Ring on PS5"));
        let s = &repo::load_sessions(&conn).unwrap()[0];
        assert_eq!((s.appid.as_str(), s.device.as_deref(), s.minutes), ("local:elden-ring", Some("PS5"), Some(72.2)));
        assert!(questions(&conn).unwrap().is_empty());
        assert!(answer(&conn, id, "local:elden-ring").is_err(), "answered once");
        assert_eq!(repo::load_sessions(&conn).unwrap().len(), 1, "a second answer saves nothing more");
    }

    #[test]
    fn a_failed_save_keeps_the_stream_open_to_be_ended_again() {
        let conn = db();
        conn.execute("INSERT INTO remote_play_picks (streamer, appid, at) VALUES ('ps_remote_play', 'local:elden-ring', ?1)", [t(-1).to_rfc3339()]).unwrap();
        stream_for(&conn, 45);
        conn.execute_batch("CREATE TRIGGER fail_insert BEFORE INSERT ON sessions BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        assert!(poll_names(&conn, &[], t(46), true).is_err());
        assert!(load_open(&conn, Streamer::PsRemotePlay).unwrap().is_some(), "the finished stream is not lost");
        conn.execute_batch("DROP TRIGGER fail_insert").unwrap();
        let ended = poll_names(&conn, &[], t(47), true).unwrap();
        assert!(matches!(ended[..], [Ended::Saved { .. }]), "{ended:?}");
        assert_eq!(repo::load_sessions(&conn).unwrap().len(), 1);
    }

    #[test]
    fn a_failed_question_insert_keeps_the_stream_open_and_a_failed_answer_keeps_the_question() {
        let conn = db();
        stream_for(&conn, 45);
        conn.execute_batch("CREATE TRIGGER fail_ask BEFORE INSERT ON remote_play_pending BEGIN SELECT RAISE(ABORT, 'locked'); END;").unwrap();
        assert!(poll_names(&conn, &[], t(46), true).is_err());
        assert!(load_open(&conn, Streamer::PsRemotePlay).unwrap().is_some());
        conn.execute_batch("DROP TRIGGER fail_ask").unwrap();
        let ended = poll_names(&conn, &[], t(47), true).unwrap();
        let [Ended::Asked { id, .. }] = ended[..] else { panic!("{ended:?}") };
        conn.execute_batch("CREATE TRIGGER fail_insert BEFORE INSERT ON sessions BEGIN SELECT RAISE(ABORT, 'disk full'); END;").unwrap();
        assert!(answer(&conn, id, "local:elden-ring").is_err());
        assert_eq!(questions(&conn).unwrap().len(), 1, "the question is still there");
    }

    #[test]
    fn a_game_picked_on_its_card_is_saved_without_asking() {
        let conn = db();
        conn.execute("INSERT INTO remote_play_picks (streamer, appid, at) VALUES ('greenlight', 'local:elden-ring', ?1)", [t(-1).to_rfc3339()]).unwrap();
        for at in mins(40) {
            step(&conn, &[Streamer::Greenlight], at).unwrap();
        }
        let ended = step(&conn, &[], t(40) + chrono::Duration::seconds(10)).unwrap();
        assert_eq!(ended, [Ended::Saved { streamer: Streamer::Greenlight, appid: "local:elden-ring".into(), minutes: 40.2 }]);
        assert_eq!(repo::load_sessions(&conn).unwrap()[0].device.as_deref(), Some("Xbox Series X"));
        assert!(questions(&conn).unwrap().is_empty());
    }

    fn mins(m: i64) -> Vec<DateTime<Utc>> {
        (0..=m * 6).map(|i| t(0) + chrono::Duration::seconds(i * 10)).collect()
    }

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    fn stream_for(conn: &Connection, minutes: i64) {
        for at in mins(minutes) {
            poll_names(conn, &names(&["remoteplay.exe"]), at, true).unwrap();
        }
    }

    #[test]
    fn last_seen_follows_each_poll_that_sees_the_app() {
        let conn = db();
        stream_for(&conn, 30);
        let open = load_open(&conn, Streamer::PsRemotePlay).unwrap().unwrap();
        assert_eq!((open.start, open.last_seen), (t(0), t(30)));
    }

    #[test]
    fn moth_quitting_at_21_and_starting_next_morning_asks_about_one_hour_not_thirteen() {
        let conn = db();
        stream_for(&conn, 60);
        let ended = close_stale(&conn, &[], t(13 * 60)).unwrap();
        let [Ended::Asked { id, .. }] = ended[..] else { panic!("{ended:?}") };
        assert!(repo::load_sessions(&conn).unwrap().is_empty(), "nothing is saved silently");
        let (start, end): (String, String) = conn.query_row("SELECT start, end FROM remote_play_pending WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((parse(&start), parse(&end)), (Some(t(0)), Some(t(60) + chrono::Duration::seconds(10))));
        assert!(load_open(&conn, Streamer::PsRemotePlay).unwrap().is_none());
        assert!(close_stale(&conn, &[], t(14 * 60)).unwrap().is_empty(), "closed once");
    }

    #[test]
    fn closing_stale_streams_leaves_a_running_app_to_the_next_poll() {
        let conn = db();
        stream_for(&conn, 60);
        assert!(close_stale(&conn, &[Streamer::PsRemotePlay], t(13 * 60)).unwrap().is_empty());
        assert!(load_open(&conn, Streamer::PsRemotePlay).unwrap().is_some());
    }

    #[test]
    fn a_pc_asleep_overnight_with_the_app_open_ends_the_stream_before_the_sleep() {
        let conn = db();
        stream_for(&conn, 60);
        let ended = poll_names(&conn, &names(&["remoteplay.exe"]), t(9 * 60 + 600), true).unwrap();
        assert!(matches!(ended[..], [Ended::Asked { .. }]), "{ended:?}");
        let open = load_open(&conn, Streamer::PsRemotePlay).unwrap().unwrap();
        assert_eq!((open.start, open.last_seen), (t(9 * 60 + 600), t(9 * 60 + 600)), "a fresh stream starts after waking");
        let pending: String = conn.query_row("SELECT end FROM remote_play_pending", [], |r| r.get(0)).unwrap();
        assert_eq!(parse(&pending), Some(t(60)));
    }

    #[test]
    fn a_normal_end_saves_the_picked_game_up_to_the_last_sighting() {
        let conn = db();
        conn.execute("INSERT INTO remote_play_picks (streamer, appid, at) VALUES ('ps_remote_play', 'local:elden-ring', ?1)", [t(-1).to_rfc3339()]).unwrap();
        stream_for(&conn, 45);
        let ended = poll_names(&conn, &[], t(45) + chrono::Duration::seconds(10), true).unwrap();
        assert_eq!(ended, [Ended::Saved { streamer: Streamer::PsRemotePlay, appid: "local:elden-ring".into(), minutes: 45.2 }]);
    }

    #[test]
    fn an_old_open_row_without_last_seen_is_asked_about_not_saved() {
        let conn = db();
        conn.execute("INSERT INTO remote_play_open (streamer, start, appid) VALUES ('greenlight', ?1, 'local:elden-ring')", [t(0).to_rfc3339()]).unwrap();
        assert!(close_stale(&conn, &[], t(600)).unwrap().is_empty(), "nothing was ever seen after the start, so it is too short to keep");
        conn.execute("INSERT INTO remote_play_open (streamer, start, appid, last_seen) VALUES ('greenlight', ?1, 'local:elden-ring', ?2)", params![t(0).to_rfc3339(), t(90).to_rfc3339()]).unwrap();
        assert!(matches!(close_stale(&conn, &[], t(900)).unwrap()[..], [Ended::Asked { .. }]));
    }

    #[test]
    fn nothing_is_recorded_while_detection_is_off_or_paused() {
        let conn = db();
        for at in mins(30) {
            assert!(poll_names(&conn, &names(&["chiaki"]), at, false).unwrap().is_empty());
        }
        assert!(load_open(&conn, Streamer::ChiakiNg).unwrap().is_none(), "no stream was opened");
        assert!(poll_names(&conn, &[], t(31), false).unwrap().is_empty());
        assert!(questions(&conn).unwrap().is_empty());
    }

    #[test]
    fn a_quick_look_at_the_app_records_nothing() {
        let conn = db();
        step(&conn, &[Streamer::ChiakiNg], t(0)).unwrap();
        assert!(step(&conn, &[], t(1)).unwrap().is_empty());
        assert!(questions(&conn).unwrap().is_empty());
    }
}
