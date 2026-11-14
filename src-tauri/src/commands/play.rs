use crate::ipc::IpcResult;

use rusqlite::Connection;
use tauri::State;


use crate::undo::UndoStore;
use crate::{repo, views};

use super::*;

pub(super) fn live_action(app: &tauri::AppHandle, state: &State<AppState>, action: crate::live::Action) -> Result<views::LiveStatus, String> {
    let conn = state.open()?;
    crate::live::apply(&conn, &state.data_dir, Some(app), action).map_err(|e| e.to_string())?;
    views::live_status(&conn, &state.data_dir).map_err(|e| e.to_string())
}

/// The copy of a game Play should start: the clicked one, unless it has no launcher of its own and
/// another copy of the same game does (a Lutris install beside an Epic entry that would send Heroic
/// off to install it).
pub(super) fn launch_copy(conn: &Connection, data_dir: &std::path::Path, appid: &str) -> String {
    let has_launcher = |a: &str| repo::installed_via(conn, a).ok().flatten().is_some();
    if has_launcher(appid) || moth_core::stores::Store::of(appid) == moth_core::stores::Store::Steam {
        return appid.to_string();
    }
    let Ok(world) = crate::library::World::load(conn, data_dir) else { return appid.to_string() };
    world.group_of(appid).and_then(|g| g.members.iter().find(|m| has_launcher(m))).cloned().unwrap_or_else(|| appid.to_string())
}

/// A store-URL Play is recorded by the watcher, which cannot take it over while another game's session is live or detection is paused: then it gets a timer instead.
#[cfg(not(target_os = "android"))]
fn url_play_needs_timer(conn: &Connection, appid: &str) -> Result<bool, String> {
    let state = crate::live::read_state(conn).map_err(|e| e.to_string())?;
    Ok(state.live.as_ref().is_some_and(|l| l.appid != appid) || state.detection_paused(chrono::Utc::now()))
}

pub(crate) fn timer_needed(conn: &Connection, appid: &str) -> Result<bool, String> {
    ensure_game_known(conn, appid)?;
    Ok(!repo::detect_games_on(conn) || !repo::is_detectable(conn, appid).map_err(|e| e.to_string())?)
}

/// With game detection off the timer stands in for the watcher, so it ends when the PC sleeps, like the cloud timer; a timer for a game no watcher can see (another device) keeps running.
fn timer_action(conn: &Connection, appid: &str) -> crate::live::Action {
    if !repo::detect_games_on(conn) && repo::is_detectable(conn, appid).unwrap_or(false) {
        crate::live::Action::StartCloudTimer(appid.to_string())
    } else {
        crate::live::Action::StartTimer(appid.to_string())
    }
}

/// Opens nothing (no-launch mode): a game the watcher can see is recorded when it runs, any other gets a timer.
pub(crate) fn start_play(app: &tauri::AppHandle, conn: &Connection, data_dir: &std::path::Path, appid: &str) -> Result<crate::tonight::PlayResult, String> {
    let appid = &launch_copy(conn, data_dir, appid);
    let timer = timer_needed(conn, appid)?;
    if timer {
        crate::live::apply(conn, data_dir, Some(app), timer_action(conn, appid)).map_err(|e| e.to_string())?;
    }
    let status = views::live_status(conn, data_dir).map_err(|e| e.to_string())?;
    let name = repo::game_name(conn, appid).map_err(|e| e.to_string())?;
    let message = moth_core::play_text::message(false, false, timer, &name);
    Ok(crate::tonight::PlayResult { launched: false, started: false, timer, confirm: None, problem: None, umu: None, message, status })
}

pub(super) fn result_of(conn: &Connection, data_dir: &std::path::Path, appid: &str, r: PlayParts) -> Result<crate::tonight::PlayResult, String> {
    let status = views::live_status(conn, data_dir).map_err(|e| e.to_string())?;
    let name = repo::game_name(conn, appid).map_err(|e| e.to_string())?;
    let message = moth_core::play_text::message(r.launched, r.started, r.timer, &name);
    Ok(crate::tonight::PlayResult { launched: r.launched, started: r.started, timer: r.timer, confirm: r.confirm, problem: r.problem, umu: r.umu, message, status })
}

/// "Play on Xbox Cloud": the browser opened and a timer runs on the service's device.
pub(crate) fn cloud_play_result(conn: &Connection, state: &State<AppState>, appid: &str) -> Result<crate::tonight::PlayResult, String> {
    result_of(conn, &state.data_dir, appid, PlayParts { launched: true, timer: true, ..Default::default() })
}

#[derive(Default)]
pub(super) struct PlayParts {
    launched: bool,
    started: bool,
    timer: bool,
    confirm: Option<crate::launcher::StartConfirm>,
    problem: Option<String>,
    umu: Option<moth_core::proton::UmuHelp>,
}

pub(super) fn start_timer(app: &tauri::AppHandle, state: &State<AppState>, conn: &Connection, appid: String) -> Result<(), String> {
    let action = timer_action(conn, &appid);
    crate::live::apply(conn, &state.data_dir, Some(app), action).map(|_| ()).map_err(|e| e.to_string())
}

/// What the failure card may offer for this game (Phase 14c).
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(super) fn fixes_for(appid: &str, proton: Option<&moth_core::proton::ProtonRun>, editable: bool) -> moth_core::start_failure::FixesIn {
    let used = proton.and_then(|r| r.proton.clone());
    let other_protons = if proton.is_some() { crate::proton_run::protons().into_iter().filter(|p| Some(&p.path) != used.as_ref()).map(|p| (p.name, p.path)).collect() } else { vec![] };
    let steam_id = (moth_core::stores::Store::of(appid) == moth_core::stores::Store::Steam).then(|| appid.to_string());
    moth_core::start_failure::FixesIn { proton: proton.is_some(), other_protons, steam_id, editable }
}

/// Play (Phase 14): the launch plan decides. Another launcher always starts the game when one can, and
/// the watcher records it; Moth starts the games no launcher can (hand-added programs, DRM-free games
/// in plain folders; Windows ones on Linux through umu-run) and records from that moment; a game
/// nothing can start gets a timer. A program picked by hand asks once (`confirmed`). `launch: false`
/// starts nothing and only records.
#[tauri::command(async)]
pub fn play(app: tauri::AppHandle, state: State<AppState>, appid: String, confirmed: Option<bool>, launch: Option<bool>) -> IpcResult<crate::tonight::PlayResult> {
    Ok(play_with_plan(app, state, appid, confirmed, launch)?)
}

/// What the Play command and first run's Play both do: the launch plan decides, unless `launch` is
/// `Some(false)`, which starts nothing and only records.
pub(crate) fn play_with_plan(app: tauri::AppHandle, state: State<AppState>, appid: String, confirmed: Option<bool>, launch: Option<bool>) -> Result<crate::tonight::PlayResult, String> {
    if launch == Some(false) {
        let conn = state.open()?;
        return start_play(&app, &conn, &state.data_dir, &appid);
    }
    play_game(app, state, appid, confirmed, None)
}

/// "Try another Proton" from the failure card: starts with that Proton once; it is kept for the game
/// when the game then runs.
#[tauri::command(async)]
pub fn play_with_proton(app: tauri::AppHandle, state: State<AppState>, appid: String, proton: String) -> IpcResult<crate::tonight::PlayResult> {
    if !crate::proton_run::protons().iter().any(|p| p.path == proton) {
        return Err("That Proton is no longer on this computer.".into());
    }
    Ok(play_game(app, state, appid, Some(true), Some(proton))?)
}

/// An emulated game (Phase 14e): its emulator starts its file, checked inside the folder the person
/// added; with no emulator for its system, a timer.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(super) fn play_emulated(app: &tauri::AppHandle, state: &State<AppState>, conn: &Connection, appid: String) -> Result<crate::tonight::PlayResult, String> {
    let Some(start) = crate::emulators::start_for(conn, &appid)? else {
        start_timer(app, state, conn, appid.clone())?;
        return result_of(conn, &state.data_dir, &appid, PlayParts { timer: true, ..Default::default() });
    };
    let name = repo::game_name(conn, &appid).map_err(|e| e.to_string())?;
    let program = moth_core::launch_plan::Program::bare(start.file.clone());
    let mut req = crate::launcher::StartRequest::new(&appid, &name, &program, Some(&start.folder));
    req.emulator = Some((start.program, start.args));
    let id = appid.clone();
    let parts = match crate::launcher::start(Some(app.clone()), state.db_path(), &state.data_dir, req) {
        Ok(()) => {
            let note = recording_note(repo::language(conn), crate::live::apply(conn, &state.data_dir, Some(app), crate::live::Action::StartLaunched(appid)).map(|_| ()).map_err(|e| e.to_string()));
            PlayParts { launched: true, started: true, problem: note, ..Default::default() }
        }
        Err(problem) => PlayParts { problem: Some(problem), ..Default::default() },
    };
    result_of(conn, &state.data_dir, &id, parts)
}

/// On the phone: a game paired with an installed app, under this copy or another copy of the same game, opens that
/// app and the usage import records the play afterwards; any other game gets a timer. Opening a game ends another
/// game's running timer first, like Play on the desktop.
#[cfg(target_os = "android")]
pub(super) fn play_on_phone(app: &tauri::AppHandle, state: &State<AppState>, conn: &Connection, appid: String) -> Result<crate::tonight::PlayResult, String> {
    let mapped = crate::phone_usage::mapped_packages(conn).map_err(|e| e.to_string())?;
    let copies: Vec<String> = crate::library::World::load(conn, &state.data_dir).ok().and_then(|w| w.group_of(&appid).map(|g| g.members.clone())).unwrap_or_default();
    let Some((package, appid)) = crate::phone_usage::package_for(&mapped, &copies, &appid) else {
        start_timer(app, state, conn, appid.clone())?;
        return result_of(conn, &state.data_dir, &appid, PlayParts { timer: true, ..Default::default() });
    };
    let other_running = crate::live::read_state(conn).map_err(|e| e.to_string())?.live.is_some_and(|l| l.appid != appid);
    let recorded_by_usage = crate::android_bridge::has_usage_access().unwrap_or(false);
    let parts = match crate::android_bridge::launch_app(&package) {
        Ok(()) => {
            let stopped = if other_running { crate::live::apply(conn, &state.data_dir, Some(app), crate::live::Action::Stop).map(|_| ()).map_err(|e| e.to_string()) } else { Ok(()) };
            let timer = !recorded_by_usage;
            let recorded = stopped.and_then(|()| if timer { start_timer(app, state, conn, appid.clone()) } else { Ok(()) });
            PlayParts { launched: true, started: true, timer, problem: recording_note(repo::language(conn), recorded), ..Default::default() }
        }
        Err(e) => PlayParts { problem: Some(format!("Could not open the app: {e}")), ..Default::default() },
    };
    result_of(conn, &state.data_dir, &appid, parts)
}

#[cfg(target_os = "android")]
pub(super) fn play_game(app: tauri::AppHandle, state: State<AppState>, appid: String, _confirmed: Option<bool>, _proton_override: Option<String>) -> Result<crate::tonight::PlayResult, String> {
    let conn = state.open()?;
    ensure_game_known(&conn, &appid)?;
    play_on_phone(&app, &state, &conn, appid)
}

#[cfg(not(target_os = "android"))]
pub(super) fn play_game(app: tauri::AppHandle, state: State<AppState>, appid: String, confirmed: Option<bool>, proton_override: Option<String>) -> Result<crate::tonight::PlayResult, String> {
    use moth_core::launch_plan::{direct_possible, plan, LaunchPlan, PlanInput, SetupReason};
    let conn = state.open()?;
    ensure_game_known(&conn, &appid)?;
    let appid = launch_copy(&conn, &state.data_dir, &appid);
    if crate::launcher::is_started(&appid) {
        return already_started(&app, &conn, &state.data_dir, &appid);
    }
    if moth_core::stores::Store::of(&appid) == moth_core::stores::Store::Emulated {
        return play_emulated(&app, &state, &conn, appid);
    }
    let via = repo::installed_via(&conn, &appid).map_err(|e| e.to_string())?;
    let install = crate::launcher::facts(&conn, &appid).map_err(|e| e.to_string())?;
    let config = crate::launch_setup::load(&conn, &appid).map_err(|e| e.to_string())?;
    let input = PlanInput { appid: &appid, os: current_os(), installed_via: via.as_ref(), install: &install, config: config.as_ref(), umu: crate::proton_run::umu().is_some() };
    let editable = direct_possible(&input);
    let chosen = plan(&input);
    let through_proton = matches!(chosen, LaunchPlan::Proton(_));
    let parts = match chosen {
        LaunchPlan::Spawn(program) | LaunchPlan::Proton(program) => {
            let proton = through_proton.then(|| crate::proton_run::run_for(&conn, &state.data_dir, &appid, config.as_ref(), proton_override.clone())).flatten();
            if let Some(confirm) = crate::launcher::needs_confirm(&conn, &appid, &install, &program).map_err(|e| e.to_string())? {
                if confirmed != Some(true) {
                    return result_of(&conn, &state.data_dir, &appid, PlayParts { confirm: Some(confirm), ..Default::default() });
                }
                crate::launcher::trust(&conn, &appid, &program.path).map_err(|e| e.to_string())?;
            }
            let name = repo::game_name(&conn, &appid).map_err(|e| e.to_string())?;
            let mut req = crate::launcher::StartRequest::new(&appid, &name, &program, install.folder.as_deref());
            req.fixes = fixes_for(&appid, proton.as_ref(), editable);
            let through_umu = proton.is_some();
            req.proton = proton;
            if let Some(p) = proton_override {
                let (db, id, seen) = (state.db_path(), appid.clone(), crate::launch_setup::stored_now(&conn, &appid));
                req.on_success = Some(Box::new(move || crate::launch_setup::remember_proton(&db, &id, &p, seen)));
            }
            match crate::launcher::start(Some(app.clone()), state.db_path(), &state.data_dir, req) {
                Ok(()) => {
                    let note = if through_umu { None } else { recording_note(repo::language(&conn), crate::live::apply(&conn, &state.data_dir, Some(&app), crate::live::Action::StartLaunched(appid.clone())).map(|_| ()).map_err(|e| e.to_string())) };
                    PlayParts { launched: true, started: true, problem: note, ..Default::default() }
                }
                Err(problem) => PlayParts { problem: Some(problem), ..Default::default() },
            }
        }
        LaunchPlan::Url(url) => {
            crate::outer_env::open_url(&url)?;
            let timer = timer_needed(&conn, &appid)? || url_play_needs_timer(&conn, &appid)?;
            let note = if timer {
                start_timer(&app, &state, &conn, appid.clone()).err().map(|e| format!("It's opening, but Moth couldn't start the timer: {e}"))
            } else {
                crate::live::apply(&conn, &state.data_dir, Some(&app), crate::live::Action::Unblock(appid.clone())).err().map(|e| format!("It's opening, but Moth couldn't lift the block on recording: {e}"))
            };
            PlayParts { launched: true, timer: timer && note.is_none(), problem: note, ..Default::default() }
        }
        LaunchPlan::NeedsSetup(SetupReason::NeedsUmu) => {
            start_timer(&app, &state, &conn, appid.clone())?;
            let help = crate::proton_run::umu_help_in(repo::language(&conn));
            note_umu_missing_once(&conn, &help);
            PlayParts { timer: true, umu: Some(help), ..Default::default() }
        }
        LaunchPlan::Timer | LaunchPlan::NeedsSetup(_) => {
            // Nothing here starts it, but one cloud service does (Phase 14f): Play opens that.
            let cloud = crate::cloud_play::links(&conn, &appid).map_err(|e| e.to_string())?;
            if let [(service, _)] = cloud.as_slice() {
                crate::cloud_play::start(&app, &state, &conn, &appid, *service)?;
                return result_of(&conn, &state.data_dir, &appid, PlayParts { launched: true, timer: true, ..Default::default() });
            }
            start_timer(&app, &state, &conn, appid.clone())?;
            PlayParts { timer: true, ..Default::default() }
        }
    };
    result_of(&conn, &state.data_dir, &appid, parts)
}

/// Play on a game Moth already started: when nothing records it (Stop and save leaves it blocked until it
/// exits), Play records it again from now; otherwise it only says so.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn already_started(app: &tauri::AppHandle, conn: &Connection, data_dir: &std::path::Path, appid: &str) -> Result<crate::tonight::PlayResult, String> {
    let recording = crate::live::read_state(conn).map_err(|e| e.to_string())?.live.is_some_and(|l| l.followed() == appid || l.appid == appid);
    if recording || crate::launcher::is_awaiting(appid) {
        let name = repo::game_name(conn, appid).map_err(|e| e.to_string())?;
        return result_of(conn, data_dir, appid, PlayParts { problem: Some(crate::launcher::already_running_text(&name)), ..Default::default() });
    }
    let note = recording_note(repo::language(conn), crate::live::apply(conn, data_dir, Some(app), crate::live::Action::StartLaunched(appid.to_string())).map(|_| ()).map_err(|e| e.to_string()));
    result_of(conn, data_dir, appid, PlayParts { problem: note, ..Default::default() })
}

/// The missing-umu card also lands in Needs you, once.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(super) fn note_umu_missing_once(conn: &Connection, help: &moth_core::proton::UmuHelp) {
    const KIND: &str = "umu_missing";
    let Ok(uuid) = repo::current_user(conn) else { return };
    if repo::notification_exists(conn, &uuid, KIND).unwrap_or(true) {
        return;
    }
    let body = help.command.as_deref().map_or_else(|| help.body.clone(), |c| moth_core::i18n::tr_with(repo::language(conn), "{} Install it with: {}", &[&help.body, c]));
    let _ = repo::push_notification(conn, &uuid, KIND, &help.title, &body, &chrono::Utc::now().to_rfc3339());
}

/// The game has started, so recording that it did must not turn Play into an error (a second Play
/// would start it again): a failure becomes a note, and the watcher still follows the game Moth started.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(super) fn recording_note(lang: moth_core::i18n::Lang, recorded: Result<(), String>) -> Option<String> {
    recorded.err().map(|e| moth_core::i18n::tr_with(lang, "It started, but Moth couldn't begin recording it just now: {}", &[&e]))
}

/// "Use a timer instead" after a start failed: records with a timer, starts nothing.
#[tauri::command]
pub async fn play_timer(app: tauri::AppHandle, appid: String) -> IpcResult<crate::tonight::PlayResult> {
    crate::writer::run(&app, "play_timer", move |app| play_timer_now(app.clone(), tauri::Manager::state(app), appid)).await
}

pub fn play_timer_now(app: tauri::AppHandle, state: State<AppState>, appid: String) -> Result<crate::tonight::PlayResult, String> {
    let conn = state.open()?;
    ensure_game_known(&conn, &appid)?;
    start_timer(&app, &state, &conn, appid.clone())?;
    result_of(&conn, &state.data_dir, &appid, PlayParts { timer: true, ..Default::default() })
}

#[tauri::command]
pub async fn live_pause(app: tauri::AppHandle) -> IpcResult<views::LiveStatus> {
    crate::writer::run(&app, "live_pause", move |app| live_pause_now(app.clone(), tauri::Manager::state(app))).await
}

pub fn live_pause_now(app: tauri::AppHandle, state: State<AppState>) -> Result<views::LiveStatus, String> {
    live_action(&app, &state, crate::live::Action::Pause)
}

#[tauri::command]
pub async fn live_resume(app: tauri::AppHandle) -> IpcResult<views::LiveStatus> {
    crate::writer::run(&app, "live_resume", move |app| live_resume_now(app.clone(), tauri::Manager::state(app))).await
}

pub fn live_resume_now(app: tauri::AppHandle, state: State<AppState>) -> Result<views::LiveStatus, String> {
    live_action(&app, &state, crate::live::Action::Resume)
}

/// Stop and save: the live status plus the token that picks the session back up (none when nothing was recording).
#[tauri::command]
pub async fn live_stop(app: tauri::AppHandle) -> IpcResult<views::LiveStopped> {
    crate::writer::run(&app, "live_stop", move |app| live_stop_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app))).await
}

pub fn live_stop_now(app: tauri::AppHandle, state: State<AppState>, undo: State<UndoStore>) -> Result<views::LiveStopped, String> {
    let conn = state.open()?;
    let (_, entry) = crate::live::stop_undoable(&conn, &state.data_dir, Some(&app)).map_err(|e| e.to_string())?;
    let status = views::live_status(&conn, &state.data_dir).map_err(|e| e.to_string())?;
    Ok(views::LiveStopped { status, undo: entry.map(|e| undo.push(e)) })
}

/// Remove session: ends the recording without saving it; the token picks it back up.
#[tauri::command]
pub async fn live_discard(app: tauri::AppHandle) -> IpcResult<views::LiveStopped> {
    crate::writer::run(&app, "live_discard", move |app| live_discard_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app))).await
}

pub fn live_discard_now(app: tauri::AppHandle, state: State<AppState>, undo: State<UndoStore>) -> Result<views::LiveStopped, String> {
    let conn = state.open()?;
    let (_, entry) = crate::live::discard_undoable(&conn, &state.data_dir, Some(&app)).map_err(|e| e.to_string())?;
    let status = views::live_status(&conn, &state.data_dir).map_err(|e| e.to_string())?;
    Ok(views::LiveStopped { status, undo: entry.map(|e| undo.push(e)) })
}

#[tauri::command]
pub async fn live_swap(app: tauri::AppHandle, appid: String) -> IpcResult<views::LiveStatus> {
    crate::writer::run(&app, "live_swap", move |app| live_swap_now(app.clone(), tauri::Manager::state(app), appid)).await
}

pub fn live_swap_now(app: tauri::AppHandle, state: State<AppState>, appid: String) -> Result<views::LiveStatus, String> {
    ensure_game_known(&state.open()?, &appid)?;
    live_action(&app, &state, crate::live::Action::Swap(appid))
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_support::*;

    #[test]
    fn dates_are_stored_zero_padded_and_a_failed_recording_after_a_start_is_only_a_note() {
        assert_eq!(iso_day("2026-1-5").unwrap().1, "2026-01-05");
        assert_eq!(iso_day(" 2026-10-17 ").unwrap().1, "2026-10-17");
        assert!(iso_day("5/1/2026").is_err() && iso_day("2026-13-01").is_err());
        assert_eq!(recording_note(moth_core::i18n::Lang::English, Ok(())), None);
        assert!(recording_note(moth_core::i18n::Lang::English, Err("disk full".into())).unwrap().contains("started"));
    }

    #[test]
    fn the_watcher_records_a_detectable_game_without_a_timer() {
        let conn = mem_conn();
        let appid = known_steam_game(&conn, true);
        assert!(!timer_needed(&conn, appid).unwrap());
    }

    #[test]
    fn a_detectable_game_gets_a_timer_when_detect_games_is_off() {
        let conn = mem_conn();
        let appid = known_steam_game(&conn, true);
        let uuid = repo::current_user(&conn).unwrap();
        repo::set_settings_toggle(&conn, &uuid, "detect_games", false).unwrap();
        assert!(timer_needed(&conn, appid).unwrap());
        repo::set_settings_toggle(&conn, &uuid, "detect_games", true).unwrap();
        assert!(!timer_needed(&conn, appid).unwrap());
    }

    #[test]
    fn the_timer_of_a_game_played_with_detection_off_ends_on_sleep_and_other_timers_do_not() {
        let conn = mem_conn();
        let appid = known_steam_game(&conn, false);
        let uuid = repo::current_user(&conn).unwrap();
        assert!(matches!(timer_action(&conn, appid), crate::live::Action::StartTimer(_)));
        repo::set_settings_toggle(&conn, &uuid, "detect_games", false).unwrap();
        assert!(matches!(timer_action(&conn, appid), crate::live::Action::StartTimer(_)));
        conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('570', '/x/dota')", []).unwrap();
        assert!(matches!(timer_action(&conn, appid), crate::live::Action::StartCloudTimer(_)));
    }

    #[test]
    fn a_store_url_play_gets_a_timer_while_another_session_is_live_or_detection_is_paused() {
        let conn = mem_conn();
        let appid = known_steam_game(&conn, true);
        assert!(!url_play_needs_timer(&conn, appid).unwrap());
        crate::live::with_state(&conn, |s| s.detection_paused_until = Some(chrono::Utc::now() + chrono::Duration::minutes(30))).unwrap();
        assert!(url_play_needs_timer(&conn, appid).unwrap());
        crate::live::with_state(&conn, |s| s.detection_paused_until = None).unwrap();
        crate::live::with_state(&conn, |s| {
            s.start_timer("other", chrono::Utc::now(), "s1".into());
        })
        .unwrap();
        assert!(url_play_needs_timer(&conn, appid).unwrap());
        assert!(!url_play_needs_timer(&conn, "other").unwrap());
    }

    #[test]
    fn a_game_the_watcher_cannot_see_gets_a_timer() {
        let conn = mem_conn();
        let appid = known_steam_game(&conn, false);
        assert!(timer_needed(&conn, appid).unwrap());
    }

    #[test]
    fn play_plan_refuses_a_game_that_is_not_in_the_library() {
        let conn = mem_conn();
        assert!(timer_needed(&conn, "999999").is_err());
    }
}
