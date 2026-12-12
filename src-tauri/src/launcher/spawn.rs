use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moth_core::launch_plan::{self, failure_cause, failure_reason, start_failed, Program, StartOutcome};
use moth_core::proton::ProtonRun;
use moth_core::start_failure::FixesIn;
use crate::watch::Procs;
use tauri::Emitter;

use super::*;

/// Starts the program. On success the caller starts the live session; the waiter thread reports a
/// failed start (gone within seconds, or an early error) and ends that session without saving it.
/// One start: the game's program (checked inside its folder), and for a Windows game on Linux the
/// umu-run wrapping. `fixes` says what the failure card may offer; `on_success` runs once the game
/// has outlived the failure window (a fix that worked is remembered there).
pub struct StartRequest<'a> {
    pub appid: &'a str,
    pub name: &'a str,
    pub program: &'a Program,
    pub folder: Option<&'a str>,
    pub proton: Option<ProtonRun>,
    /// An emulated game (Phase 14e): the emulator and its arguments, `{file}` standing for the game's
    /// file once it is checked inside its folder.
    pub emulator: Option<(String, Vec<String>)>,
    pub fixes: FixesIn,
    pub on_success: Option<Box<dyn FnOnce() + Send>>,
}

impl<'a> StartRequest<'a> {
    pub fn new(appid: &'a str, name: &'a str, program: &'a Program, folder: Option<&'a str>) -> Self {
        StartRequest { appid, name, program, folder, proton: None, emulator: None, fixes: FixesIn::default(), on_success: None }
    }
}

/// The command to run: the game's program itself, or `umu-run` (through `gamemoderun` when present)
/// with the game's program as its argument and umu's variables.
/// A command that runs in the environment Moth was started with, not the webview's library paths.
pub(super) fn outer_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    crate::outer_env::restore(&mut cmd);
    cmd
}

pub(super) fn command_for(req: &StartRequest, resolved: &Path, emulator: Option<&Path>) -> Command {
    let game = Program { path: resolved.to_string_lossy().into_owned(), args: req.program.args.clone(), working_dir: req.program.working_dir.clone() };
    if let (Some(emulator), Some((_, args))) = (emulator, &req.emulator) {
        let mut cmd = outer_command(emulator);
        cmd.args(args.iter().map(|a| a.replace("{file}", &game.path)));
        return cmd;
    }
    match &req.proton {
        Some(run) => {
            let c = moth_core::proton::command(run, &game);
            let mut cmd = outer_command(&c.program);
            cmd.args(&c.args).envs(c.env);
            cmd
        }
        None => {
            let mut cmd = outer_command(resolved);
            cmd.args(&game.args);
            cmd
        }
    }
}

pub fn start(app: Option<tauri::AppHandle>, db_path: PathBuf, data_dir: &Path, req: StartRequest) -> Result<(), String> {
    let lang = app.as_ref().map(crate::steam_login_window::app_lang).unwrap_or_default();
    let Some(_claim) = StartClaim::take(req.appid) else { return Err(already_running_text(lang, req.name)) };
    let resolved = checked_program(lang, req.program, req.folder)?;
    let emulator = req.emulator.as_ref().map(|(program, _)| checked_emulator(lang, program)).transpose()?;
    let file = req.program.file_name().to_string();
    let log_file = log_path(data_dir, req.appid);
    let _ = std::fs::create_dir_all(log_file.parent().unwrap_or(data_dir));
    let log = open_log(&log_file);
    let token = uuid::Uuid::new_v4().to_string();

    let mut cmd = command_for(&req, &resolved, emulator.as_deref());
    cmd.current_dir(working_dir(req.program, &resolved, req.folder)).env(MARKER_ENV, &token);
    let host = crate::flatpak::sandboxed();
    let mut cmd = if host { crate::flatpak::host_command(&cmd) } else { cmd };
    cmd.stdin(Stdio::null());
    match log.and_then(|f| f.try_clone().ok().map(|g| (f, g))) {
        Some((out, err)) => cmd.stdout(Stdio::from(out)).stderr(Stdio::from(err)),
        None => cmd.stdout(Stdio::null()).stderr(Stdio::null()),
    };
    own_process_group(&mut cmd);
    let child = cmd.spawn().map_err(|e| {
        log::warn!("launch failed appid={} kind={:?}", req.appid, spawn_error(&e));
        reason_now(lang, spawn_error(&e), &file)
    })?;
    let root_pid = if host { u32::MAX } else { child.id() };
    let job = crate::launcher_job::assign(&child);
    log::info!("launch requested appid={} runner={} follow={}", req.appid, if req.proton.is_some() { "proton" } else { "native" }, if job.is_some() { "job" } else { "process_tree" });
    let trim_path = log_file.clone();
    let prefix = req.proton.as_ref().map(|r| r.prefix.clone());
    started().push(Started { appid: req.appid.to_string(), root_pid, token: token.clone(), root_exited: false, root_exited_at: None, prefix: prefix.clone(), awaiting_game: req.proton.is_some(), job: job.clone() });
    keep_log_trimmed(trim_path, token.clone());

    let child = Arc::new(Mutex::new(Some(child)));
    let failed = Arc::new(AtomicBool::new(false));
    if let Some(on_success) = req.on_success {
        if let Err(e) = after_failure_window(on_success, failed.clone()) {
            return Err(abandon_start(&token, &child, e));
        }
    }

    let watch = RootWatch { app, db_path, appid: req.appid.to_string(), name: req.name.to_string(), at: Instant::now(), fixes_in: req.fixes, token: token.clone(), root_pid, prefix, job, log_file, file, failed };
    let waiter = child.clone();
    let spawned = std::thread::Builder::new().name("moth-launched".into()).spawn(move || watch.run(&waiter));
    spawned.map(|_| ()).map_err(|e| abandon_start(&token, &child, e))
}

fn own_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own process group: Ctrl+C in a terminal running Moth, or Moth quitting, doesn't take the game with it.
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
}

fn after_failure_window(on_success: Box<dyn FnOnce() + Send>, failed: Arc<AtomicBool>) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("moth-launch-ok".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs_f64(launch_plan::ERROR_WITHIN_SECS) + HANDOVER_GRACE * 2);
            if !failed.load(Ordering::SeqCst) {
                on_success();
            }
        })
        .map(|_| ())
}

struct RootWatch {
    app: Option<tauri::AppHandle>,
    db_path: PathBuf,
    appid: String,
    name: String,
    at: Instant,
    fixes_in: FixesIn,
    token: String,
    root_pid: u32,
    prefix: Option<String>,
    job: Option<Arc<crate::launcher_job::Job>>,
    log_file: PathBuf,
    file: String,
    failed: Arc<AtomicBool>,
}

impl RootWatch {
    fn run(self, waiter: &Mutex<Option<std::process::Child>>) {
        let RootWatch { app, db_path, appid, name, at, fixes_in, token, root_pid, prefix, job, log_file, file, failed } = self;
        let Some(mut child) = waiter.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        let status = child.wait();
        let exit_ok = status.as_ref().map(|s| s.success()).unwrap_or(false);
        let secs = at.elapsed().as_secs_f64();
        log::info!("launch root exited appid={appid} code={} secs={}", status.ok().and_then(|s| s.code()).map_or_else(|| "none".to_string(), |c| c.to_string()), secs.round());
        if let Some(s) = started().iter_mut().find(|s| s.token == token) {
            s.root_exited = true;
            s.root_exited_at = Some(Instant::now());
        }
        std::thread::sleep(HANDOVER_GRACE);
        let mut sys = Procs::default();
        crate::watch::refresh_processes(&mut sys);
        if tree_alive(&sys, root_pid, &Marker::new(&token, prefix.as_deref(), job.as_deref())) {
            log::info!("launch handed over appid={appid}; following the game's own processes");
            return;
        }
        let tail = log_tail(&log_file);
        let outcome = StartOutcome { spawn_error: None, secs, exit_ok, log_tail: &tail };
        started().retain(|s| s.token != token);
        if !start_failed(&outcome) {
            return;
        }
        failed.store(true, Ordering::SeqCst);
        let lang = app.as_ref().map(crate::steam_login_window::app_lang).unwrap_or_default();
        let reason = failure_reason(lang, &outcome, &file);
        let cause = failure_cause(&outcome);
        log::warn!("launch verdict appid={appid} failed cause={cause:?}");
        let fixes = moth_core::start_failure::fixes(cause, &FixesIn { lang, ..fixes_in.clone() });
        if !super::state::is_started(&appid) {
            discard_live(app.as_ref(), &db_path, &appid);
        }
        if let Some(app) = &app {
            let _ = app.emit(crate::events::LAUNCH_FAILED, LaunchFailure { appid, name, reason, cause, fixes });
        }
    }
}

/// A watcher thread that could not be started leaves nobody to see the game end: the entry is dropped
/// (it would never clear) and the program just started is stopped, so a failed Play leaves nothing behind.
fn abandon_start(token: &str, child: &Mutex<Option<std::process::Child>>, error: std::io::Error) -> String {
    started().retain(|s| s.token != token);
    if let Some(mut c) = child.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    error.to_string()
}


#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use crate::launcher::test_support::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_windows_game_runs_through_umu_run_in_its_prefix_and_is_followed_by_that_prefix() {
        let dir = temp("umu");
        let umu = dir.join("umu-run");
        // A stand-in for umu-run: it leaves a process behind that has lost Moth's marker and isn't a
        // descendant once the stand-in exits, like Proton's processes inside the Steam runtime.
        let release = dir.join("release");
        std::fs::write(&umu, format!("#!/bin/sh\nenv -u MOTH_LAUNCH sh -c 'while [ ! -f {r} ]; do sleep 0.1; done' Hades.exe &\necho \"$WINEPREFIX|$GAMEID|$STORE|$1|$2\"\nexit 0\n", r = release.display())).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&umu, std::fs::Permissions::from_mode(0o755)).unwrap();
        let game_dir = dir.join("Hades");
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(game_dir.join("Hades.exe"), b"MZ").unwrap();
        let db = dir.join("moth.sqlite3");
        crate::db::open(&db).unwrap();
        let prefix = crate::proton_run::prefix_for(&dir, "local:hades");
        let program = Program { path: game_dir.join("Hades.exe").to_string_lossy().into_owned(), args: vec!["-dx11".into()], working_dir: None };
        let folder = game_dir.to_string_lossy().into_owned();
        let mut req = StartRequest::new("local:hades", "Hades", &program, Some(&folder));
        req.proton = Some(ProtonRun { umu: umu.to_string_lossy().into_owned(), gamemode: None, prefix: prefix.to_string_lossy().into_owned(), game_id: "umu-default".into(), store: "none".into(), proton: None, env: vec![] });
        start(None, db, &dir, req).unwrap();
        wait_for("the stand-in to exit", || root_exited("local:hades"));
        let mut sys = Procs::default();
        refreshed(&mut sys);
        assert!(!running(&mut sys).contains(&"local:hades".to_string()), "not followed before its own process appears");
        wait_for("its own process, found by its WINEPREFIX", || {
            refreshed(&mut sys);
            newly_running(&sys).contains(&"local:hades".to_string())
        });
        assert!(running(&mut sys).contains(&"local:hades".to_string()), "followed by its WINEPREFIX");
        assert!(!newly_running(&sys).contains(&"local:hades".to_string()), "reported once");
        let log_file = log_path(&dir, "local:hades");
        wait_for("the stand-in's output", || std::fs::read_to_string(&log_file).is_ok_and(|l| !l.trim().is_empty()));
        let log = std::fs::read_to_string(&log_file).unwrap();
        let resolved = std::fs::canonicalize(game_dir.join("Hades.exe")).unwrap();
        assert_eq!(log.trim(), format!("{}|umu-default|none|{}|-dx11", prefix.display(), resolved.display()));
        std::fs::write(&release, b"").unwrap();
        wait_for("the game's process to end", || {
            refreshed(&mut sys);
            !running(&mut sys).contains(&"local:hades".to_string())
        });
        std::fs::remove_dir_all(dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn an_emulated_game_starts_in_its_emulator_with_its_checked_file() {
        let dir = temp("emu");
        let emu = dir.join("retroarch");
        std::fs::write(&emu, b"#!/bin/sh\necho \"$1|$2|$3\"\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&emu, std::fs::Permissions::from_mode(0o755)).unwrap();
        let games = dir.join("snes");
        std::fs::create_dir_all(&games).unwrap();
        std::fs::write(games.join("Chrono Trigger (USA).sfc"), b"rom").unwrap();
        let db = dir.join("moth.sqlite3");
        crate::db::open(&db).unwrap();
        let rom = Program::bare(games.join("Chrono Trigger (USA).sfc").to_string_lossy());
        let folder = games.to_string_lossy().into_owned();
        let mut req = StartRequest::new("emu:snes:chrono-trigger-usa", "Chrono Trigger", &rom, Some(&folder));
        req.emulator = Some((emu.to_string_lossy().into_owned(), vec!["-L".into(), "/c/snes9x_libretro.so".into(), "{file}".into()]));
        start(None, db, &dir, req).unwrap();
        wait_for("the emulator to end", || ended("emu:snes:chrono-trigger-usa"));
        let log = std::fs::read_to_string(log_path(&dir, "emu:snes:chrono-trigger-usa")).unwrap();
        let resolved = std::fs::canonicalize(games.join("Chrono Trigger (USA).sfc")).unwrap();
        assert_eq!(log.trim(), format!("-L|/c/snes9x_libretro.so|{}", resolved.display()));
        let outside = Program::bare(dir.join("retroarch").to_string_lossy());
        let mut escape = StartRequest::new("emu:snes:x", "X", &outside, Some(&folder));
        escape.emulator = Some((emu.to_string_lossy().into_owned(), vec!["{file}".into()]));
        assert!(start(None, dir.join("moth.sqlite3"), &dir, escape).is_err(), "only files inside the folder the person added");
        let mut no_emulator = StartRequest::new("emu:snes:y", "Y", &rom, Some(&folder));
        no_emulator.emulator = Some((dir.join("gone-retroarch").to_string_lossy().into_owned(), vec!["{file}".into()]));
        assert!(start(None, dir.join("moth.sqlite3"), &dir, no_emulator).is_err(), "an emulator that is not there is not started");
        std::fs::remove_dir_all(dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_start_whose_watcher_thread_could_not_run_leaves_no_entry_and_no_program() {
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let root_pid = child.id();
        started().push(Started { appid: "local:nothread".into(), root_pid, token: "nothread-token".into(), root_exited: false, root_exited_at: None, prefix: None, awaiting_game: false, job: None });
        let slot = Mutex::new(Some(child));
        let text = abandon_start("nothread-token", &slot, std::io::Error::other("no threads"));
        assert_eq!(text, "no threads");
        assert!(ended("local:nothread") && slot.lock().unwrap().is_none());
        assert!(!std::path::Path::new(&format!("/proc/{root_pid}")).exists(), "killed and reaped");
    }

    #[test]
    fn a_started_games_root_and_marked_processes_belong_to_it() {
        let list = vec![Started { appid: "gog:1".into(), root_pid: 10, token: "t".into(), root_exited: false, root_exited_at: None, prefix: None, awaiting_game: false, job: None }, Started { appid: "gog:2".into(), root_pid: 20, token: "u".into(), root_exited: true, root_exited_at: None, prefix: None, awaiting_game: false, job: None }];
        let owners = owners_of(&list, &[10, 11, 20, 30], &|pid, s| pid == 30 && s.appid == "gog:2");
        assert_eq!(owners.get(&10).map(String::as_str), Some("gog:1"));
        assert_eq!(owners.get(&30).map(String::as_str), Some("gog:2"), "a marked process counts even when the root has exited");
        assert!(!owners.contains_key(&20) && !owners.contains_key(&11));
    }

    #[cfg(unix)]
    #[test]
    fn a_started_game_is_followed_and_a_quick_failure_is_reported_once_it_ends() {
        let dir = temp("spawn");
        let script = dir.join("quick-game");
        std::fs::write(&script, b"#!/bin/sh\necho starting\nexit 3\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let db = dir.join("moth.sqlite3");
        crate::db::open(&db).unwrap();
        let program = Program::bare(script.to_string_lossy());
        start(None, db, &dir, StartRequest::new("local:quick", "Quick", &program, Some(&folder))).unwrap();
        assert!(started_appids().contains_key("local:quick"));
        wait_for("the quick game to be forgotten", || ended("local:quick"));
        assert!(!started_appids().contains_key("local:quick"), "forgotten once it and its children ended");
        let log = std::fs::read_to_string(log_path(&dir, "local:quick")).unwrap();
        assert_eq!(log.trim(), "starting");
        std::fs::remove_dir_all(dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_second_start_of_a_running_game_spawns_nothing_and_keeps_the_first_log() {
        let dir = temp("twice");
        let script = dir.join("slow-game");
        std::fs::write(&script, b"#!/bin/sh\necho first-run\nsleep 15\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let db = dir.join("moth.sqlite3");
        crate::db::open(&db).unwrap();
        let program = Program::bare(script.to_string_lossy());
        start(None, db.clone(), &dir, StartRequest::new("local:twice", "Twice", &program, Some(&folder))).unwrap();
        let first_log = log_path(&dir, "local:twice");
        wait_for("the first run's output", || std::fs::read_to_string(&first_log).is_ok_and(|l| l.contains("first-run")));
        let again = start(None, db, &dir, StartRequest::new("local:twice", "Twice", &program, Some(&folder)));
        assert_eq!(again, Err("Twice is already running.".to_string()));
        assert_eq!(started().iter().filter(|s| s.appid == "local:twice").count(), 1);
        assert_eq!(std::fs::read_to_string(log_path(&dir, "local:twice")).unwrap().trim(), "first-run");
        assert!(is_started("local:twice"));
        started().retain(|s| s.appid != "local:twice");
        std::fs::remove_dir_all(dir).ok();
    }
}
