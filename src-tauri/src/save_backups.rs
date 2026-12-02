//! Save backups through Ludusavi (G7): finds Ludusavi on this computer (the program picked in
//! Settings, `PATH`, the usual install places, Flathub), runs `find` and `backup` for one game at a
//! time with a time limit, and keeps the last answer per game in `save_backups.json` in the data
//! folder. A backup after a session starts on its own thread, so the watcher never waits. Moth never
//! restores or deletes saves: "Restore in Ludusavi" opens Ludusavi. The words, arguments and the
//! reading of Ludusavi's answers are `moth_core::save_backup`'s. See src-tauri/README.md "Save
//! backups through Ludusavi".

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use moth_core::i18n::{tr, Lang};
use moth_core::launch::Os;
use moth_core::save_backup::{self as core, BackupRecord, FoundBy, Run, SaveBackupCard, SaveBackupSettings, SettingsIn};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::commands::AppState;
use crate::ipc::IpcResult;
use crate::repo;

const FILE: &str = "save_backups.json";

/// Games with a backup queued or running, so one session's end never starts a second one.
static RUNNING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// One Ludusavi run at a time: two would share its config, cache and backup folder.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
/// Read-change-write of `save_backups.json`.
static FILE_LOCK: Mutex<()> = Mutex::new(());

/// What `save_backups.json` holds: the program picked by hand and each game's last backup.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_program: Option<String>,
    #[serde(default)]
    pub games: BTreeMap<String, BackupRecord>,
}

pub fn load(data_dir: &Path) -> Saved {
    std::fs::read_to_string(data_dir.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn change(data_dir: &Path, edit: impl FnOnce(&mut Saved)) -> anyhow::Result<()> {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut saved = load(data_dir);
    edit(&mut saved);
    crate::json_io::write_json(&data_dir.join(FILE), &serde_json::to_value(&saved)?)
}

/// A Ludusavi this computer can start: the program, the arguments before Moth's own (`run <id>` for
/// Flatpak), what Settings shows, and how it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub exe: PathBuf,
    pub pre: Vec<String>,
    pub shown: String,
    pub by: FoundBy,
}

impl Program {
    fn file(exe: PathBuf, by: FoundBy) -> Program {
        Program { shown: exe.display().to_string(), exe, pre: Vec::new(), by }
    }
}

#[cfg(unix)]
fn is_runnable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_runnable(p: &Path) -> bool {
    p.is_file()
}

/// A `PATH` lookup: a program name to its file.
pub type OnPath = Box<dyn Fn(&str) -> Option<PathBuf>>;

/// Where to look, without touching the process environment (the tests give their own).
pub struct LookIn {
    pub os: Os,
    pub home: Option<String>,
    pub local_app_data: Option<String>,
    pub on_path: OnPath,
}

impl LookIn {
    fn from_process() -> LookIn {
        let os = crate::commands::current_os();
        let home = std::env::var(if os == Os::Windows { "USERPROFILE" } else { "HOME" }).ok().filter(|h| !h.is_empty());
        LookIn { os, home, local_app_data: std::env::var("LOCALAPPDATA").ok(), on_path: Box::new(crate::proton_run::find_program) }
    }
}

/// The Ludusavi Moth uses: the one picked by hand when it is still there, else the first on `PATH`,
/// in a usual place or installed from Flathub. Never on a phone.
pub fn locate(look: &LookIn, chosen: Option<&str>) -> Option<Program> {
    if !crate::platform::DESKTOP_LOOPS {
        return None;
    }
    if let Some(chosen) = chosen.map(PathBuf::from).filter(|p| p.is_absolute() && is_runnable(p)) {
        return Some(Program::file(chosen, FoundBy::Chosen));
    }
    if let Some(found) = (look.on_path)(core::program_name(look.os)) {
        return Some(Program::file(found, FoundBy::Path));
    }
    for place in core::places(look.os, look.home.as_deref(), look.local_app_data.as_deref()) {
        if !place.flatpak && is_runnable(Path::new(&place.path)) {
            return Some(Program::file(PathBuf::from(place.path), FoundBy::Place));
        }
        if place.flatpak && Path::new(&place.path).is_dir() {
            if let Some(flatpak) = (look.on_path)("flatpak") {
                return Some(Program { exe: flatpak, pre: vec!["run".into(), core::FLATPAK_ID.into()], shown: "Flatpak".into(), by: FoundBy::Flatpak });
            }
        }
    }
    None
}

fn located(data_dir: &Path) -> Option<Program> {
    locate(&LookIn::from_process(), load(data_dir).chosen_program.as_deref())
}

/// How a run ended without an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunError {
    NotStarted,
    TimedOut,
}

fn command(p: &Program, args: &[String]) -> Command {
    let mut cmd = Command::new(&p.exe);
    crate::outer_env::restore(&mut cmd);
    cmd.args(&p.pre).args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Runs Ludusavi once and answers its standard output (at most `MAX_ANSWER_BYTES`). A run longer
/// than `limit` is killed. Standard error is only logged: Ludusavi writes its warnings there.
pub fn run(p: &Program, args: &[String], limit: Duration) -> Result<String, RunError> {
    let mut child = command(p, args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|_| RunError::NotStarted)?;
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out.take(core::MAX_ANSWER_BYTES as u64 + 1).read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
    }
    if let Some(err) = child.stderr.take() {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err.take(64 << 10).read_to_end(&mut buf);
            let text = String::from_utf8_lossy(&buf);
            if let Some(last) = text.lines().rev().find(|l| !l.trim().is_empty()) {
                log::info!("save backups: ludusavi said {}", moth_core::diag_log::value(last.trim()));
            }
        });
    }
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::TimedOut);
            }
        }
    }
    // A child Ludusavi started (Flatpak's sandbox) may keep the pipe open; its answer is in by now or never.
    let out = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn failed_run(e: RunError) -> Run {
    match e {
        RunError::NotStarted => Run::NotStarted,
        RunError::TimedOut => Run::TimedOut,
    }
}

/// The time limits of one backup: `find`, `backup`, `backups`.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub find: Duration,
    pub backup: Duration,
    pub list: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { find: Duration::from_secs(core::FIND_TIMEOUT_SECS), backup: Duration::from_secs(core::BACKUP_TIMEOUT_SECS), list: Duration::from_secs(core::LIST_TIMEOUT_SECS) }
    }
}

/// Finds the game's title in Ludusavi, backs it up, asks where its backups are and keeps the answer.
/// Blocks for as long as Ludusavi takes (each step has its limit) and while another run goes on.
pub fn back_up(data_dir: &Path, program: &Program, appid: &str, name: &str, limits: Limits) -> BackupRecord {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let run_of = match run(program, &core::find_args(appid, name), limits.find) {
        Err(e) => failed_run(e),
        Ok(out) => match core::parse_find(&out) {
            core::Lookup::Found(title) => match run(program, &core::backup_args(&title), limits.backup) {
                Ok(out) => Run::Backup { answer: core::parse_backup(&out, &title), title },
                Err(e) => failed_run(e),
            },
            other => Run::Lookup(other),
        },
    };
    let folder = match &run_of {
        Run::Backup { title, answer: core::BackupAnswer::Saved { .. } | core::BackupAnswer::Partial { .. } } => run(program, &core::backups_args(title), limits.list).ok().and_then(|out| core::parse_backup_folder(&out, title)),
        _ => None,
    };
    let previous = load(data_dir).games.get(appid).cloned();
    let record = core::record(&run_of, Utc::now(), previous.as_ref(), folder);
    log::info!("save backups: appid={appid} outcome={:?} failure={:?} files={} bytes={}", record.outcome, record.failure, record.files, record.bytes);
    if let Err(e) = change(data_dir, |s| {
        s.games.insert(appid.to_string(), record.clone());
    }) {
        log::warn!("save backups: the result was not kept: {e:#}");
    }
    record
}

/// Takes the game's place in the running set, or `None` when a backup of it is already queued or running.
struct Slot(String);

impl Slot {
    fn take(appid: &str) -> Option<Slot> {
        RUNNING.lock().unwrap_or_else(|p| p.into_inner()).insert(appid.to_string()).then(|| Slot(appid.to_string()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        RUNNING.lock().unwrap_or_else(|p| p.into_inner()).remove(&self.0);
    }
}

fn running(appid: &str) -> bool {
    RUNNING.lock().unwrap_or_else(|p| p.into_inner()).contains(appid)
}

fn switch_on(conn: &Connection) -> bool {
    repo::current_user(conn).and_then(|u| repo::load_settings_toggles(conn, &u)).ok().and_then(|t| t.get(core::TOGGLE_KEY).copied()).unwrap_or(false)
}

/// Called by the watcher after it saved an ended session: starts a backup of that game on its own
/// thread when `moth_core::save_backup::due_after_session` says so. Reads a switch and a few file
/// names; never waits for Ludusavi.
pub fn after_session(conn: &Connection, data_dir: &Path, ended: &moth_core::live::Ended) {
    let on = switch_on(conn);
    if !on {
        return;
    }
    let program = located(data_dir);
    let last = load(data_dir).games.get(&ended.appid).map(|r| r.at);
    if !core::due_after_session(on, program.is_some(), &ended.appid, ended.source, ended.reason, ended.kept, running(&ended.appid), last, Utc::now()) {
        return;
    }
    let (Some(program), Some(slot)) = (program, Slot::take(&ended.appid)) else { return };
    let Ok(name) = repo::game_name(conn, &ended.appid) else { return };
    let (data_dir, appid) = (data_dir.to_path_buf(), ended.appid.clone());
    let spawned = std::thread::Builder::new().name("save-backup".into()).spawn(move || {
        let _slot = slot;
        back_up(&data_dir, &program, &appid, &name, Limits::default());
    });
    if let Err(e) = spawned {
        log::warn!("save backups: no thread for the backup: {e}");
    }
}

fn installed(conn: &Connection, appid: &str) -> bool {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM installed_games WHERE appid = ?1)", [appid], |r| r.get(0)).unwrap_or(false)
}

/// The card's lines, given what is known: none on a phone, without Ludusavi, for a console or phone
/// game, or for a game neither installed here nor ever backed up.
pub fn card_for(lang: Lang, found: bool, appid: &str, installed: bool, record: Option<&BackupRecord>, now: DateTime<Utc>) -> Option<SaveBackupCard> {
    (found && core::has_pc_saves(appid) && (installed || record.is_some())).then(|| core::card(lang, record, now))
}

fn card_now(conn: &Connection, data_dir: &Path, appid: &str) -> Option<SaveBackupCard> {
    let saved = load(data_dir);
    let found = locate(&LookIn::from_process(), saved.chosen_program.as_deref()).is_some();
    card_for(repo::language(conn), found, appid, installed(conn, appid), saved.games.get(appid), Utc::now())
}

#[tauri::command(async)]
pub fn get_save_backup(state: State<AppState>, appid: String) -> IpcResult<Option<SaveBackupCard>> {
    let conn = state.open_read()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    Ok(card_now(&conn, &state.data_dir, &appid))
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SaveBackupDone {
    pub card: Option<SaveBackupCard>,
    pub toast: String,
}

/// "Back up now": waits for Ludusavi (within the time limits) and answers the card and the toast.
#[tauri::command(async)]
pub fn back_up_saves_now(state: State<AppState>, appid: String) -> IpcResult<SaveBackupDone> {
    let conn = state.open_read()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    let lang = repo::language(&conn);
    let program = located(&state.data_dir).ok_or_else(|| tr(lang, "Ludusavi isn't found on this computer."))?;
    let name = repo::game_name(&conn, &appid).map_err(|e| e.to_string())?;
    let slot = Slot::take(&appid).ok_or_else(|| tr(lang, "A backup of this game is already running."))?;
    let record = back_up(&state.data_dir, &program, &appid, &name, Limits::default());
    drop(slot);
    Ok(SaveBackupDone { toast: core::toast(lang, &record), card: card_now(&conn, &state.data_dir, &appid) })
}

#[tauri::command(async)]
pub fn open_save_backup_folder(state: State<AppState>, appid: String) -> IpcResult<()> {
    let lang = crate::change_cover::lang_of(&state);
    let folder = load(&state.data_dir).games.get(&appid).and_then(|r| r.folder.clone()).filter(|f| Path::new(f).is_dir()).ok_or_else(|| tr(lang, "The backup folder is no longer there."))?;
    Ok(tauri_plugin_opener::open_path(folder, None::<&str>).map_err(|e| e.to_string())?)
}

/// "Restore in Ludusavi": opens Ludusavi's own window, where restoring happens.
#[tauri::command(async)]
pub fn open_ludusavi(state: State<AppState>) -> IpcResult<()> {
    let lang = crate::change_cover::lang_of(&state);
    let program = located(&state.data_dir).ok_or_else(|| tr(lang, "Ludusavi isn't found on this computer."))?;
    let mut child = command(&program, &[]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|_| tr(lang, "Ludusavi couldn't be started."))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn settings_view(conn: &Connection, data_dir: &Path) -> SaveBackupSettings {
    let saved = load(data_dir);
    let program = locate(&LookIn::from_process(), saved.chosen_program.as_deref());
    let input = SettingsIn { found: program.as_ref().map(|p| (p.shown.as_str(), p.by)), chosen: saved.chosen_program.as_deref(), on: switch_on(conn) };
    core::settings(repo::language(conn), &input)
}

/// Settings → Tracking, "Save backups"; `None` on a phone.
#[tauri::command(async)]
pub fn get_save_backup_settings(state: State<AppState>) -> IpcResult<Option<SaveBackupSettings>> {
    if !crate::platform::DESKTOP_LOOPS {
        return Ok(None);
    }
    Ok(Some(settings_view(&state.open_read()?, &state.data_dir)))
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SaveBackupSettingsChange {
    pub view: SaveBackupSettings,
    pub toast: Option<String>,
}

#[tauri::command]
pub async fn set_save_backups(app: AppHandle, on: bool) -> IpcResult<SaveBackupSettingsChange> {
    crate::writer::run(&app, "set_save_backups", move |app| {
        let state = app.state::<AppState>();
        let conn = state.open()?;
        let user = repo::current_user(&conn).map_err(|e| e.to_string())?;
        repo::set_settings_toggle(&conn, &user, core::TOGGLE_KEY, on).map_err(|e| e.to_string())?;
        Ok(SaveBackupSettingsChange { view: settings_view(&conn, &state.data_dir), toast: Some(core::switch_toast(repo::language(&conn), on)) })
    })
    .await
}

/// A picked program is kept only when it answers `--version` as Ludusavi does.
pub fn check_program(path: &Path) -> Result<String, RunError> {
    let program = Program::file(path.to_path_buf(), FoundBy::Chosen);
    let out = run(&program, &["--version".to_string()], Duration::from_secs(core::VERSION_TIMEOUT_SECS))?;
    core::version_of(&out).ok_or(RunError::NotStarted)
}

/// Opens the native file dialog (the page never supplies a path) and keeps the program when it is Ludusavi.
#[tauri::command]
pub async fn choose_ludusavi(app: AppHandle) -> IpcResult<SaveBackupSettingsChange> {
    use tauri_plugin_dialog::DialogExt;
    let state = app.state::<AppState>();
    let handle = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || handle.dialog().file().blocking_pick_file()).await.map_err(|e| e.to_string())?;
    let conn = state.open_read()?;
    let lang = repo::language(&conn);
    let Some(picked) = picked else { return Ok(SaveBackupSettingsChange { view: settings_view(&conn, &state.data_dir), toast: None }) };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    let checked = path.clone();
    let version = tauri::async_runtime::spawn_blocking(move || check_program(&checked)).await.map_err(|e| e.to_string())?;
    if version.is_err() {
        return Err(tr(lang, "That program isn't Ludusavi.").into());
    }
    change(&state.data_dir, |s| s.chosen_program = Some(path.to_string_lossy().into_owned())).map_err(|e| e.to_string())?;
    Ok(SaveBackupSettingsChange { view: settings_view(&conn, &state.data_dir), toast: Some(tr(lang, "Moth uses this Ludusavi now.")) })
}

#[tauri::command(async)]
pub fn forget_ludusavi(state: State<AppState>) -> IpcResult<SaveBackupSettingsChange> {
    change(&state.data_dir, |s| s.chosen_program = None).map_err(|e| e.to_string())?;
    let conn = state.open_read()?;
    Ok(SaveBackupSettingsChange { view: settings_view(&conn, &state.data_dir), toast: Some(tr(repo::language(&conn), "Moth looks for Ludusavi by itself again.")) })
}

#[tauri::command(async)]
pub fn open_ludusavi_page() -> IpcResult<()> {
    Ok(crate::outer_env::open_url(core::PAGE)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::live::{EndReason, LiveSource};
    #[allow(unused_imports)]
    use moth_core::save_backup::{Failure, Outcome};

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-save-backups-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A stand-in Ludusavi: a shell script that answers each subcommand with a fixture.
    #[cfg(unix)]
    fn stub(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        for (name, text) in [
            ("find.json", include_str!("../../moth-core/testdata/ludusavi_find.json")),
            ("backup.json", include_str!("../../moth-core/testdata/ludusavi_backup_ok.json")),
            ("backups.json", include_str!("../../moth-core/testdata/ludusavi_backups.json")),
            ("unknown.json", include_str!("../../moth-core/testdata/ludusavi_find_unknown.json")),
        ] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let tool = dir.join(name);
        std::fs::write(&tool, format!("#!/bin/sh\nD='{}'\necho \"$@\" >> \"$D/calls\"\n{body}\n", dir.display())).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        tool
    }

    #[cfg(unix)]
    const ANSWERS: &str = r#"case "$2" in
  find) cat "$D/find.json" ;;
  backup) cat "$D/backup.json"; echo 'warning: something human' >&2 ;;
  backups) cat "$D/backups.json" ;;
esac
case "$1" in --version) echo 'ludusavi 0.31.0' ;; esac"#;

    #[cfg(unix)]
    #[test]
    fn a_backup_runs_find_backup_and_backups_and_keeps_the_answer() {
        let dir = temp("run");
        let program = Program::file(stub(&dir, "ludusavi", ANSWERS), FoundBy::Chosen);
        let record = back_up(&dir, &program, "620", "Portal 2", Limits::default());
        assert_eq!(record.outcome, Outcome::BackedUp);
        assert_eq!((record.files, record.bytes, record.title.as_deref(), record.folder.as_deref()), (2, 5_242_980, Some("Portal 2"), Some("/home/deck/ludusavi-backup/Portal 2")));
        assert_eq!(load(&dir).games.get("620"), Some(&record));
        let calls = std::fs::read_to_string(dir.join("calls")).unwrap();
        assert_eq!(
            calls.lines().collect::<Vec<_>>(),
            [
                "--try-manifest-update find --api --backup --normalized --steam-id 620 -- Portal 2",
                "--try-manifest-update backup --api --force -- Portal 2",
                "--no-manifest-update backups --api -- Portal 2",
            ]
        );
        assert_eq!(check_program(&program.exe).as_deref(), Ok("0.31.0"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn an_unknown_game_a_hang_and_a_missing_program_are_kept_as_such() {
        let dir = temp("fail");
        let unknown = Program::file(stub(&dir, "unknown", "cat \"$D/unknown.json\"; exit 1"), FoundBy::Chosen);
        assert_eq!(back_up(&dir, &unknown, "epic:x", "Quail Game", Limits::default()).outcome, Outcome::NotKnown);

        let slow = Program::file(stub(&dir, "slow", "exec sleep 30"), FoundBy::Chosen);
        let quick = Limits { find: Duration::from_millis(300), ..Limits::default() };
        let started = Instant::now();
        let hung = back_up(&dir, &slow, "620", "Portal 2", quick);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(hung.failure, Some(Failure::TimedOut));

        let gone = Program::file(dir.join("no-such-ludusavi"), FoundBy::Chosen);
        assert_eq!(back_up(&dir, &gone, "620", "Portal 2", Limits::default()).failure, Some(Failure::NotStarted));
        assert!(check_program(&dir.join("calls")).is_err(), "not a program");
        std::fs::remove_dir_all(dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn the_picked_program_wins_then_path_then_the_usual_places_then_flathub() {
        let dir = temp("locate");
        let home = dir.join("home");
        let cargo = home.join(".cargo/bin");
        std::fs::create_dir_all(&cargo).unwrap();
        let picked = stub(&dir, "ludusavi", ANSWERS);
        let look = |on_path: Option<PathBuf>, flatpak: Option<PathBuf>| LookIn {
            os: Os::Linux,
            home: Some(home.to_string_lossy().into_owned()),
            local_app_data: None,
            on_path: Box::new(move |name| if name == "flatpak" { flatpak.clone() } else { on_path.clone() }),
        };
        assert_eq!(locate(&look(None, None), None), None);
        assert_eq!(locate(&look(Some("/usr/bin/ludusavi".into()), None), picked.to_str()).unwrap().by, FoundBy::Chosen);
        assert_eq!(locate(&look(Some("/usr/bin/ludusavi".into()), None), Some("/gone/ludusavi")).unwrap().exe, PathBuf::from("/usr/bin/ludusavi"), "a picked program that is gone falls back");
        std::fs::copy(&picked, cargo.join("ludusavi")).unwrap();
        assert_eq!(locate(&look(None, None), None).unwrap(), Program::file(cargo.join("ludusavi"), FoundBy::Place));
        std::fs::remove_file(cargo.join("ludusavi")).unwrap();
        std::fs::create_dir_all(home.join(".local/share/flatpak/app").join(core::FLATPAK_ID)).unwrap();
        assert_eq!(locate(&look(None, None), None), None, "Flathub's Ludusavi needs flatpak to start it");
        let flatpak = locate(&look(None, Some("/usr/bin/flatpak".into())), None).unwrap();
        assert_eq!((flatpak.exe, flatpak.pre, flatpak.by), (PathBuf::from("/usr/bin/flatpak"), vec!["run".to_string(), core::FLATPAK_ID.to_string()], FoundBy::Flatpak));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_card_shows_for_pc_games_here_or_already_backed_up() {
        let now = Utc::now();
        assert!(card_for(Lang::English, true, "620", true, None, now).is_some());
        assert!(card_for(Lang::English, false, "620", true, None, now).is_none(), "no Ludusavi");
        assert!(card_for(Lang::English, true, "ps:CUSA1", true, None, now).is_none());
        assert!(card_for(Lang::English, true, "620", false, None, now).is_none(), "not installed, never backed up");
        let rec = core::record(&Run::NotStarted, now, None, None);
        assert!(card_for(Lang::English, true, "620", false, Some(&rec), now).is_some());
    }

    #[test]
    fn the_file_keeps_the_picked_program_and_each_game() {
        let dir = temp("file");
        assert_eq!(load(&dir), Saved::default());
        change(&dir, |s| s.chosen_program = Some("/opt/ludusavi".into())).unwrap();
        let rec = core::record(&Run::TimedOut, Utc::now(), None, None);
        change(&dir, |s| {
            s.games.insert("620".into(), rec.clone());
        })
        .unwrap();
        let saved = load(&dir);
        assert_eq!((saved.chosen_program.as_deref(), saved.games.get("620")), (Some("/opt/ludusavi"), Some(&rec)));
        std::fs::write(dir.join(FILE), "{ torn").unwrap();
        assert_eq!(load(&dir), Saved::default(), "a broken file reads as empty");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_closed_game_starts_one_backup_only_when_the_switch_is_on() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = temp("after");
        let ended = moth_core::live::Ended { appid: "620".into(), session_id: "s".into(), source: LiveSource::Detected, start: Utc::now(), end: Utc::now(), played_secs: 600.0, reason: EndReason::GameExited, kept: true };
        after_session(&conn, &dir, &ended);
        assert!(!running("620"), "switch off: nothing starts");
        let slot = Slot::take("620").unwrap();
        assert!(Slot::take("620").is_none(), "one at a time per game");
        drop(slot);
        assert!(!running("620"));
        std::fs::remove_dir_all(dir).ok();
    }
}
