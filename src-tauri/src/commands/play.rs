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

pub(super) fn launch_copy(conn: &Connection, data_dir: &std::path::Path, appid: &str) -> String {
    pick_copy(conn, appid, || crate::library::World::shared(conn, data_dir).ok())
}

fn pick_copy(conn: &Connection, appid: &str, load: impl FnOnce() -> Option<std::sync::Arc<crate::library::World>>) -> String {
    let has_launcher = |a: &str| repo::installed_via(conn, a).ok().flatten().is_some();
    if has_launcher(appid) || crate::installed_store::load_installed(conn).is_ok_and(|rows| rows.contains_key(appid)) {
        return appid.to_string();
    }
    let Some(world) = load() else { return appid.to_string() };
    let installed = |a: &str| world.card(a).is_some_and(|c| c.installed);
    if installed(appid) {
        return appid.to_string();
    }
    world.group_of(appid).and_then(|g| g.members.iter().find(|m| has_launcher(m)).or_else(|| g.members.iter().find(|m| installed(m)))).cloned().unwrap_or_else(|| appid.to_string())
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
    let message = moth_core::play_text::message(repo::language(conn), false, false, timer, &name);
    Ok(crate::tonight::PlayResult { launched: false, started: false, timer, confirm: None, problem: None, umu: None, message, status })
}

pub(super) fn result_of(conn: &Connection, data_dir: &std::path::Path, appid: &str, r: PlayParts) -> Result<crate::tonight::PlayResult, String> {
    let status = views::live_status(conn, data_dir).map_err(|e| e.to_string())?;
    let name = repo::game_name(conn, appid).map_err(|e| e.to_string())?;
    let message = moth_core::play_text::message(repo::language(conn), r.launched, r.started, r.timer, &name);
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

pub(super) fn start_timer(app: Option<&tauri::AppHandle>, state: &AppState, conn: &Connection, appid: String) -> Result<(), String> {
    let action = timer_action(conn, &appid);
    crate::live::apply(conn, &state.data_dir, app, action).map(|_| ()).map_err(|e| e.to_string())
}

/// What the failure card may offer for this game (Phase 14c).
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(super) fn fixes_for(appid: &str, proton: Option<&moth_core::proton::ProtonRun>, editable: bool) -> moth_core::start_failure::FixesIn {
    let used = proton.and_then(|r| r.proton.clone());
    let other_protons = if proton.is_some() { crate::proton_run::protons().into_iter().filter(|p| Some(&p.path) != used.as_ref()).map(|p| (p.name, p.path)).collect() } else { vec![] };
    let steam_id = (moth_core::stores::Store::of(appid) == moth_core::stores::Store::Steam).then(|| appid.to_string());
    moth_core::start_failure::FixesIn { proton: proton.is_some(), other_protons, steam_id, editable, lang: moth_core::i18n::Lang::default() }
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
pub(super) fn play_emulated(app: Option<&tauri::AppHandle>, state: &AppState, conn: &Connection, appid: String) -> Result<crate::tonight::PlayResult, String> {
    let Some(start) = crate::emulators::start_for(conn, &appid)? else {
        start_timer(app, state, conn, appid.clone())?;
        return result_of(conn, &state.data_dir, &appid, PlayParts { timer: true, ..Default::default() });
    };
    let name = repo::game_name(conn, &appid).map_err(|e| e.to_string())?;
    let program = moth_core::launch_plan::Program::bare(start.file.clone());
    let mut req = crate::launcher::StartRequest::new(&appid, &name, &program, Some(&start.folder));
    req.emulator = Some((start.program, start.args));
    let id = appid.clone();
    let parts = match crate::launcher::start(app.cloned(), state.db_path(), &state.data_dir, req) {
        Ok(()) => {
            let note = recording_note(repo::language(conn), crate::live::apply(conn, &state.data_dir, app, crate::live::Action::StartLaunched(appid)).map(|_| ()).map_err(|e| e.to_string()));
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
    let copies: Vec<String> = crate::library::World::shared(conn, &state.data_dir).ok().and_then(|w| w.group_of(&appid).map(|g| g.members.clone())).unwrap_or_default();
    let Some((package, appid)) = crate::phone_usage::package_for(&mapped, &copies, &appid) else {
        start_timer(Some(app), state, conn, appid.clone())?;
        return result_of(conn, &state.data_dir, &appid, PlayParts { timer: true, ..Default::default() });
    };
    let other_running = crate::live::read_state(conn).map_err(|e| e.to_string())?.live.is_some_and(|l| l.appid != appid);
    let recorded_by_usage = crate::android_bridge::has_usage_access().unwrap_or(false);
    let parts = match crate::android_bridge::launch_app(&package) {
        Ok(()) => {
            let stopped = if other_running { crate::live::apply(conn, &state.data_dir, Some(app), crate::live::Action::Stop).map(|_| ()).map_err(|e| e.to_string()) } else { Ok(()) };
            let timer = !recorded_by_usage;
            if recorded_by_usage {
                // The playing line (G2) comes from usage, so the background job looks for the game soon.
                let _ = crate::android_bridge::check_playing_soon();
            }
            let recorded = stopped.and_then(|()| if timer { start_timer(Some(app), state, conn, appid.clone()) } else { Ok(()) });
            PlayParts { launched: true, started: true, timer, problem: recording_note(repo::language(conn), recorded), ..Default::default() }
        }
        Err(e) => {
            log::warn!("play: could not open the app reason={}", moth_core::diag_log::value(&e.to_string()));
            PlayParts { problem: Some(moth_core::i18n::tr(repo::language(conn), "Moth could not open the app.")), ..Default::default() }
        }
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
    play_game_on(Some(&app), &state, appid, confirmed, proton_override)
}

#[cfg(not(target_os = "android"))]
fn play_game_on(app: Option<&tauri::AppHandle>, state: &AppState, appid: String, confirmed: Option<bool>, proton_override: Option<String>) -> Result<crate::tonight::PlayResult, String> {
    use moth_core::launch_plan::{direct_possible, plan, LaunchPlan, PlanInput, SetupReason};
    let conn = state.open()?;
    ensure_game_known(&conn, &appid)?;
    let appid = launch_copy(&conn, &state.data_dir, &appid);
    if crate::launcher::is_started(&appid) {
        return already_started(app, &conn, &state.data_dir, &appid);
    }
    if moth_core::stores::Store::of(&appid) == moth_core::stores::Store::Emulated {
        return play_emulated(app, state, &conn, appid);
    }
    let via = repo::installed_via(&conn, &appid).map_err(|e| e.to_string())?;
    let install = crate::launcher::facts(&conn, &appid).map_err(|e| e.to_string())?;
    let config = crate::launch_setup::load(&conn, &appid).map_err(|e| e.to_string())?;
    let input = PlanInput { appid: &appid, os: current_os(), installed_via: via.as_ref(), install: &install, config: config.as_ref(), umu: crate::proton_run::umu().is_some() };
    let editable = direct_possible(&input);
    let chosen = plan(&input);
    let through_proton = matches!(chosen, LaunchPlan::Proton(_));
    let on = PlayOn { app, state, conn: &conn, appid: &appid };
    let parts = match chosen {
        LaunchPlan::Spawn(program) | LaunchPlan::Proton(program) => on.start_program(&Planned { program, through_proton, install: &install, config: config.as_ref(), editable }, confirmed, proton_override)?,
        LaunchPlan::Url(url) => on.open_through_launcher(&url)?,
        LaunchPlan::NeedsSetup(SetupReason::NeedsUmu) => on.timer_with_umu_help()?,
        LaunchPlan::Timer | LaunchPlan::NeedsSetup(_) => on.cloud_or_timer()?,
    };
    result_of(&conn, &state.data_dir, &appid, parts)
}

#[cfg(not(target_os = "android"))]
struct PlayOn<'a> {
    app: Option<&'a tauri::AppHandle>,
    state: &'a AppState,
    conn: &'a Connection,
    appid: &'a str,
}

#[cfg(not(target_os = "android"))]
struct Planned<'a> {
    program: moth_core::launch_plan::Program,
    through_proton: bool,
    install: &'a moth_core::launch_plan::InstallFacts,
    config: Option<&'a moth_core::launch_plan::LaunchConfig>,
    editable: bool,
}

#[cfg(not(target_os = "android"))]
impl PlayOn<'_> {
    fn start_program(&self, planned: &Planned, confirmed: Option<bool>, proton_override: Option<String>) -> Result<PlayParts, String> {
        let PlayOn { state, conn, appid, .. } = *self;
        let Planned { program, through_proton, install, config, editable } = planned;
        let proton = through_proton.then(|| crate::proton_run::run_for(conn, &state.data_dir, appid, *config, proton_override.clone())).flatten();
        if let Some(confirm) = crate::launcher::needs_confirm(conn, appid, install, program).map_err(|e| e.to_string())? {
            if confirmed != Some(true) {
                return Ok(PlayParts { confirm: Some(confirm), ..Default::default() });
            }
            crate::launcher::trust(conn, appid, &program.path).map_err(|e| e.to_string())?;
        }
        let name = repo::game_name(conn, appid).map_err(|e| e.to_string())?;
        let mut req = crate::launcher::StartRequest::new(appid, &name, program, install.folder.as_deref());
        req.fixes = fixes_for(appid, proton.as_ref(), *editable);
        let through_umu = proton.is_some();
        req.proton = proton;
        if let Some(p) = proton_override {
            let (db, id, seen) = (state.db_path(), appid.to_string(), crate::launch_setup::stored_now(conn, appid));
            req.on_success = Some(Box::new(move || crate::launch_setup::remember_proton(&db, &id, &p, seen)));
        }
        Ok(self.launch(req, through_umu))
    }

    fn launch(&self, req: crate::launcher::StartRequest, through_umu: bool) -> PlayParts {
        let PlayOn { app, state, conn, appid } = *self;
        match crate::launcher::start(app.cloned(), state.db_path(), &state.data_dir, req) {
            Ok(()) => {
                let note = if through_umu { None } else { recording_note(repo::language(conn), crate::live::apply(conn, &state.data_dir, app, crate::live::Action::StartLaunched(appid.to_string())).map(|_| ()).map_err(|e| e.to_string())) };
                PlayParts { launched: true, started: true, problem: note, ..Default::default() }
            }
            Err(problem) => PlayParts { problem: Some(problem), ..Default::default() },
        }
    }

    fn open_through_launcher(&self, url: &str) -> Result<PlayParts, String> {
        let PlayOn { app, state, conn, appid } = *self;
        crate::outer_env::open_url(url)?;
        let timer = timer_needed(conn, appid)? || url_play_needs_timer(conn, appid)?;
        let note = if timer {
            start_timer(app, state, conn, appid.to_string()).err().map(|e| opening_note(repo::language(conn), OpeningNote::Timer, &e))
        } else {
            crate::live::apply(conn, &state.data_dir, app, crate::live::Action::Unblock(appid.to_string())).err().map(|e| opening_note(repo::language(conn), OpeningNote::Unblock, &e.to_string()))
        };
        Ok(PlayParts { launched: true, timer: timer && note.is_none(), problem: note, ..Default::default() })
    }

    fn timer_with_umu_help(&self) -> Result<PlayParts, String> {
        let PlayOn { app, state, conn, appid } = *self;
        start_timer(app, state, conn, appid.to_string())?;
        let help = crate::proton_run::umu_help_in(repo::language(conn));
        note_umu_missing_once(conn, &help);
        Ok(PlayParts { timer: true, umu: Some(help), ..Default::default() })
    }

    fn cloud_or_timer(&self) -> Result<PlayParts, String> {
        let PlayOn { app, state, conn, appid } = *self;
        // Nothing here starts it, but one cloud service does (Phase 14f): Play opens that.
        let cloud = crate::cloud_play::links(conn, appid).map_err(|e| e.to_string())?;
        if let [(service, _)] = cloud.as_slice() {
            crate::cloud_play::start(app, state, conn, appid, *service)?;
            return Ok(PlayParts { launched: true, timer: true, ..Default::default() });
        }
        start_timer(app, state, conn, appid.to_string())?;
        Ok(PlayParts { timer: true, ..Default::default() })
    }
}

/// Play on a game Moth already started: when nothing records it (Stop and save leaves it blocked until it
/// exits), Play records it again from now; otherwise it only says so.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn already_started(app: Option<&tauri::AppHandle>, conn: &Connection, data_dir: &std::path::Path, appid: &str) -> Result<crate::tonight::PlayResult, String> {
    let recording = crate::live::read_state(conn).map_err(|e| e.to_string())?.live.is_some_and(|l| l.followed() == appid || l.appid == appid);
    if recording || crate::launcher::is_awaiting(appid) {
        let name = repo::game_name(conn, appid).map_err(|e| e.to_string())?;
        return result_of(conn, data_dir, appid, PlayParts { problem: Some(crate::launcher::already_running_text(repo::language(conn), &name)), ..Default::default() });
    }
    let note = recording_note(repo::language(conn), crate::live::apply(conn, data_dir, app, crate::live::Action::StartLaunched(appid.to_string())).map(|_| ()).map_err(|e| e.to_string()));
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
    if let Err(e) = repo::push_notification(conn, &uuid, KIND, &help.title, &body, &chrono::Utc::now().to_rfc3339()) {
        log::warn!("umu notification not saved reason={}", moth_core::diag_log::value(&e.to_string()));
    }
}

#[cfg_attr(target_os = "android", allow(dead_code))]
#[derive(Debug, Clone, Copy)]
enum OpeningNote {
    Timer,
    Unblock,
}

/// The note when a launcher opened the game but recording didn't follow: one fixed sentence in the reader's
/// language; the error itself goes to the log.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn opening_note(lang: moth_core::i18n::Lang, what: OpeningNote, error: &str) -> String {
    log::warn!("opened through a launcher, recording did not follow {}", moth_core::diag_log::fields(&[("what", &format!("{what:?}")), ("error", error)]));
    match what {
        OpeningNote::Timer => moth_core::i18n::tr(lang, "It's opening, but Moth couldn't start the timer."),
        OpeningNote::Unblock => moth_core::i18n::tr(lang, "It's opening, but Moth couldn't start recording it."),
    }
}

/// The game has started, so recording that it did must not turn Play into an error (a second Play
/// would start it again): a failure becomes a note, and the watcher still follows the game Moth started.
/// The note is one fixed sentence in the reader's language; the error itself goes to the log.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(super) fn recording_note(lang: moth_core::i18n::Lang, recorded: Result<(), String>) -> Option<String> {
    recorded.err().map(|e| {
        log::warn!("started, recording did not follow {}", moth_core::diag_log::fields(&[("error", &e)]));
        moth_core::i18n::tr(lang, "It started, but Moth couldn't record it.")
    })
}

/// "Use a timer instead" after a start failed: records with a timer, starts nothing.
#[tauri::command]
pub async fn play_timer(app: tauri::AppHandle, appid: String) -> IpcResult<crate::tonight::PlayResult> {
    crate::writer::run(&app, "play_timer", move |app| play_timer_now(app.clone(), tauri::Manager::state(app), appid)).await
}

pub fn play_timer_now(app: tauri::AppHandle, state: State<AppState>, appid: String) -> Result<crate::tonight::PlayResult, String> {
    let conn = state.open()?;
    ensure_game_known(&conn, &appid)?;
    start_timer(Some(&app), &state, &conn, appid.clone())?;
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
        assert_eq!(recording_note(moth_core::i18n::Lang::English, Err("disk full".into())).as_deref(), Some("It started, but Moth couldn't record it."));
        let german = recording_note(moth_core::i18n::Lang::German, Err("disk full".into())).unwrap();
        assert!(!german.contains("disk full") && !german.contains("Moth couldn't"), "{german}");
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
    fn play_notes_are_in_the_readers_language_without_the_raw_error() {
        use moth_core::i18n::Lang;
        assert_eq!(opening_note(Lang::English, OpeningNote::Timer, "disk full"), "It's opening, but Moth couldn't start the timer.");
        assert_eq!(opening_note(Lang::English, OpeningNote::Unblock, "disk full"), "It's opening, but Moth couldn't start recording it.");
        for what in [OpeningNote::Timer, OpeningNote::Unblock] {
            let german = opening_note(Lang::German, what, "disk full");
            assert!(!german.contains("disk full") && !german.contains("Moth couldn't"), "{german}");
        }
        assert_eq!(crate::launcher::already_running_text(Lang::English, "Celeste"), "Celeste is already running.");
        let german = crate::launcher::already_running_text(Lang::German, "Celeste");
        assert!(german.contains("Celeste") && german != "Celeste is already running.", "{german}");
    }

    #[test]
    fn play_plan_refuses_a_game_that_is_not_in_the_library() {
        let conn = mem_conn();
        assert!(timer_needed(&conn, "999999").is_err());
    }

    #[cfg(not(target_os = "android"))]
    mod play_game {
        use super::*;
        use moth_core::live::LiveSource;

        struct Rig {
            state: AppState,
            conn: Connection,
        }

        impl Rig {
            fn new() -> Rig {
                let dir = std::env::temp_dir().join(format!("moth-play-{}", uuid::Uuid::new_v4()));
                std::fs::create_dir_all(&dir).unwrap();
                let state = AppState { data_dir: dir.clone(), repo_root: dir };
                let conn = state.open().unwrap();
                let uuid = repo::current_user(&conn).unwrap();
                repo::set_settings_toggle(&conn, &uuid, "detect_games", true).unwrap();
                Rig { state, conn }
            }

            fn game(&self, appid: &str, name: &str) {
                repo::insert_local_game(&self.conn, appid, name).unwrap();
            }

            fn installed(&self, appid: &str, source: &str, path: &str) {
                self.conn.execute("INSERT INTO installed_games (appid, source, path, detected_at, last_seen) VALUES (?1, ?2, ?3, 'd', 'd')", [appid, source, path]).unwrap();
            }

            fn play(&self, appid: &str, confirmed: Option<bool>) -> Result<crate::tonight::PlayResult, String> {
                play_game_on(None, &self.state, appid.to_string(), confirmed, None)
            }

            fn live(&self) -> Option<moth_core::live::Live> {
                crate::live::read_state(&self.conn).unwrap().live
            }

            fn dir(&self) -> &std::path::Path {
                &self.state.data_dir
            }
        }

        impl Drop for Rig {
            fn drop(&mut self) {
                std::fs::remove_dir_all(&self.state.data_dir).ok();
            }
        }

        fn opened(url: &str) -> bool {
            crate::outer_env::OPENED.with(|opened| opened.borrow().iter().any(|u| u == url))
        }

        fn flags(r: &crate::tonight::PlayResult) -> (bool, bool, bool) {
            (r.launched, r.started, r.timer)
        }

        #[test]
        fn a_game_not_in_the_library_is_refused() {
            let rig = Rig::new();
            assert_eq!(rig.play("local:play-nope", None).unwrap_err(), "no game local:play-nope in the library");
            assert!(rig.live().is_none());
        }

        #[test]
        fn a_steam_game_opens_through_steam_with_a_timer_when_the_watcher_cannot_see_it() {
            let rig = Rig::new();
            rig.game("4242001", "Steam One");
            let r = rig.play("4242001", None).unwrap();
            assert!(opened("steam://rungameid/4242001"));
            assert_eq!(flags(&r), (true, false, true));
            assert_eq!((r.problem, r.confirm, r.umu.is_none()), (None, None, true));
            assert_eq!(r.message, "Recording Steam One.");
            let live = rig.live().unwrap();
            assert_eq!((live.appid.as_str(), live.source), ("4242001", LiveSource::Timer));
            assert!(r.status.live.is_some());
        }

        #[test]
        fn a_steam_game_the_watcher_can_see_opens_and_waits_for_the_watcher() {
            let rig = Rig::new();
            rig.game("4242002", "Steam Two");
            rig.conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('4242002', '/x/two')", []).unwrap();
            let r = rig.play("4242002", None).unwrap();
            assert!(opened("steam://rungameid/4242002"));
            assert_eq!(flags(&r), (true, false, false));
            assert_eq!(r.problem, None);
            assert_eq!(r.message, "Launching Steam Two. Moth records once it opens.");
            assert!(rig.live().is_none());
        }

        #[test]
        fn a_steam_game_the_watcher_can_see_gets_a_timer_while_another_game_is_live() {
            let rig = Rig::new();
            rig.game("4242003", "Steam Three");
            rig.conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('4242003', '/x/three')", []).unwrap();
            crate::live::with_state(&rig.conn, |s| s.start_timer("other", chrono::Utc::now(), "o".into())).unwrap();
            let r = rig.play("4242003", None).unwrap();
            assert_eq!(flags(&r), (true, false, true));
            assert_eq!(rig.live().unwrap().appid, "4242003");
        }

        #[test]
        fn a_game_nothing_can_start_gets_a_timer() {
            let rig = Rig::new();
            rig.game("local:play-timer", "Plain");
            let r = rig.play("local:play-timer", None).unwrap();
            assert_eq!(flags(&r), (false, false, true));
            assert_eq!((r.problem, r.confirm), (None, None));
            assert_eq!(r.message, "Recording Plain.");
            assert_eq!(rig.live().unwrap().source, LiveSource::Timer);
        }

        #[test]
        fn a_hand_added_folder_with_no_program_gets_a_timer() {
            let rig = Rig::new();
            rig.game("local:play-folder", "Folder");
            rig.installed("local:play-folder", "manual", &rig.dir().to_string_lossy());
            let r = rig.play("local:play-folder", None).unwrap();
            assert_eq!(flags(&r), (false, false, true));
            assert_eq!(rig.live().unwrap().appid, "local:play-folder");
        }

        #[test]
        fn a_game_only_one_cloud_service_streams_opens_there_with_a_cloud_timer() {
            let rig = Rig::new();
            rig.game("local:play-cloud", "Cloudy");
            crate::cloud_play::add(&rig.conn, "local:play-cloud", "https://www.xbox.com/en-US/play/launch/cloudy/9NKX70BBCDRN").unwrap();
            let (_, url) = crate::cloud_play::links(&rig.conn, "local:play-cloud").unwrap().remove(0);
            let r = rig.play("local:play-cloud", None).unwrap();
            assert!(opened(&url));
            assert_eq!(flags(&r), (true, false, true));
            assert_eq!(r.message, "Recording Cloudy.");
            let live = rig.live().unwrap();
            assert_eq!(live.appid, "local:play-cloud");
            assert!(crate::cloud_play::take_live_device(&rig.conn, &live.session_id).unwrap().is_some(), "the service's device is noted");
        }

        #[test]
        fn a_windows_program_without_umu_gets_a_timer_the_umu_card_and_one_note() {
            if crate::proton_run::umu().is_some() || cfg!(windows) {
                return;
            }
            let rig = Rig::new();
            rig.game("local:play-exe", "Windowsy");
            let exe = rig.dir().join("Game.exe");
            std::fs::write(&exe, b"MZ").unwrap();
            let exe = exe.to_string_lossy().into_owned();
            rig.installed("local:play-exe", "manual", &exe);
            rig.conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('local:play-exe', ?1)", [&exe]).unwrap();
            let r = rig.play("local:play-exe", None).unwrap();
            assert_eq!(flags(&r), (false, false, true));
            assert!(r.umu.is_some() && r.confirm.is_none());
            assert_eq!(rig.live().unwrap().appid, "local:play-exe");
            let uuid = repo::current_user(&rig.conn).unwrap();
            assert!(repo::notification_exists(&rig.conn, &uuid, "umu_missing").unwrap());
            rig.play("local:play-exe", None).unwrap();
            let notes: i64 = rig.conn.query_row("SELECT count(*) FROM notification_log WHERE kind = 'umu_missing'", [], |r| r.get(0)).unwrap();
            assert_eq!(notes, 1);
        }

        #[test]
        fn an_emulated_game_with_no_emulator_gets_a_timer() {
            let rig = Rig::new();
            rig.game("emu:snes:play-none", "Emu");
            rig.conn.execute("INSERT INTO emu_games (appid, system, folder, file, original) VALUES ('emu:snes:play-none', 'snes', '/roms/snes', 'X.sfc', 'X')", []).unwrap();
            if crate::emulators::start_for(&rig.conn, "emu:snes:play-none").unwrap().is_some() {
                return;
            }
            let r = rig.play("emu:snes:play-none", None).unwrap();
            assert_eq!(flags(&r), (false, false, true));
            assert_eq!(r.message, "Recording Emu.");
            assert_eq!(rig.live().unwrap().source, LiveSource::Timer);
        }

        #[test]
        fn play_on_a_game_moth_already_started_records_it_again_or_says_it_is_running() {
            let rig = Rig::new();
            rig.game("local:play-again", "Again");
            let prefix = rig.dir().join("prefix").to_string_lossy().into_owned();
            crate::launcher::test_support::pretend_started("local:play-again", &prefix);
            let first = rig.play("local:play-again", None);
            let second = rig.play("local:play-again", None);
            let live = rig.live();
            crate::launcher::test_support::forget_prefix(&prefix);
            let first = first.unwrap();
            assert_eq!(flags(&first), (false, false, false));
            assert_eq!(first.problem, None);
            assert_eq!(first.message, "Recording Again.");
            let live = live.unwrap();
            assert_eq!((live.appid.as_str(), live.source), ("local:play-again", LiveSource::Launched));
            let second = second.unwrap();
            assert_eq!(second.problem.as_deref(), Some("Again is already running."));
            assert_eq!(flags(&second), (false, false, false));
        }

        #[cfg(unix)]
        #[test]
        fn a_hand_added_program_asks_once_then_starts_and_is_recorded_from_now() {
            use std::os::unix::fs::PermissionsExt;
            let rig = Rig::new();
            rig.game("local:play-spawn", "Spawny");
            let release = rig.dir().join("release");
            let script = rig.dir().join("spawny-game");
            std::fs::write(&script, format!("#!/bin/sh\nwhile [ ! -f '{}' ]; do sleep 0.1; done\n", release.display())).unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            let path = script.to_string_lossy().into_owned();
            rig.installed("local:play-spawn", "manual", &path);
            rig.conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('local:play-spawn', ?1)", [&path]).unwrap();

            let asked = rig.play("local:play-spawn", None).unwrap();
            assert_eq!(asked.confirm, Some(crate::launcher::StartConfirm { file: "spawny-game".into(), folder: rig.dir().to_string_lossy().into_owned() }));
            assert_eq!(flags(&asked), (false, false, false));
            assert!(!crate::launcher::is_started("local:play-spawn") && rig.live().is_none(), "nothing started before the answer");

            let started = rig.play("local:play-spawn", Some(true));
            let running = crate::launcher::is_started("local:play-spawn");
            let live = rig.live();
            std::fs::write(&release, b"").unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while crate::launcher::is_started("local:play-spawn") && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let started = started.unwrap();
            assert_eq!(flags(&started), (true, true, false));
            assert_eq!((started.problem, started.confirm), (None, None));
            assert_eq!(started.message, "Starting Spawny. Moth records from now.");
            assert!(running);
            let live = live.unwrap();
            assert_eq!((live.appid.as_str(), live.source), ("local:play-spawn", LiveSource::Launched));
            assert!(crate::launcher::trusted(&rig.conn, "local:play-spawn", &path).unwrap());
            assert!(!crate::launcher::is_started("local:play-spawn"), "the stand-in ended");
        }
    }
}

#[cfg(test)]
mod launch_copy_tests {
    use super::*;

    #[test]
    fn play_starts_an_installed_copy_of_a_merged_game() {
        let dir = std::env::temp_dir().join(format!("moth-launch-copy-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        crate::game_kinds::tests::mixed_group(&conn, ["game", "game"]);
        assert_eq!(launch_copy(&conn, &dir, "1145360"), "1145360");
        crate::installed_store::mark_manual(&conn, "gog:9", None, "t").unwrap();
        assert_eq!(launch_copy(&conn, &dir, "1145360"), "gog:9");
        assert_eq!(launch_copy(&conn, &dir, "gog:9"), "gog:9");
        crate::installed_store::mark_manual(&conn, "1145360", None, "t").unwrap();
        assert_eq!(launch_copy(&conn, &dir, "1145360"), "1145360");
        assert_eq!(pick_copy(&conn, "1145360", || panic!("an installed copy needs no world")), "1145360");
        std::fs::remove_dir_all(&dir).ok();
    }
}
