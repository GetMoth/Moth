//! "How it starts" on the game card (Phase 14b). Another launcher always starts a game when it can
//! (Nenad, 2026-10-16); for the games none can start, the person chooses which program Moth starts and
//! with which arguments. Choices live in `launch_configs`, are undoable, and are checked like any other
//! program Moth starts: a file inside the game's folder, not a shell or a system program.

use crate::ipc::{IpcError, IpcResult};
use std::path::{Path, PathBuf};

use moth_core::launch_plan::{split_args, LaunchConfig, PlanInput};
use moth_core::launch_setup::{self, FolderFile, LaunchSetupView, ProgramChoice};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::commands::AppState;
use crate::undo::{UndoEntry, UndoStore};
use crate::{launcher, repo};

/// How deep and how wide the folder walk looks for programs: enough for `bin/x64/Game.exe`, bounded
/// for a game with a huge asset tree.
const WALK_DEPTH: usize = 4;
const WALK_FILES: usize = 4000;

/// A saved choice, as stored (`args` and `env` as JSON lists).
#[derive(Debug, Clone, PartialEq)]
pub struct StoredConfig {
    pub program: String,
    pub args: String,
    pub working_dir: Option<String>,
    /// Linux, Windows games (Phase 14c): another Proton, environment variables, and whether that
    /// Proton was kept because a fix made the game start.
    pub proton: Option<String>,
    pub env: String,
    pub remembered: bool,
}

impl StoredConfig {
    pub(crate) fn new(program: String, args: String) -> StoredConfig {
        StoredConfig { program, args, working_dir: None, proton: None, env: "[]".into(), remembered: false }
    }
}

pub fn load(conn: &Connection, appid: &str) -> anyhow::Result<Option<LaunchConfig>> {
    Ok(load_stored(conn, appid)?.map(|s| LaunchConfig {
        program: s.program,
        args: serde_json::from_str(&s.args).unwrap_or_default(),
        working_dir: s.working_dir,
        proton: s.proton,
        env: serde_json::from_str::<Vec<(String, String)>>(&s.env).unwrap_or_default().into_iter().filter(|(n, _)| moth_core::proton::env_name_ok(n)).collect(),
        remembered: s.remembered,
    }))
}

fn load_stored(conn: &Connection, appid: &str) -> anyhow::Result<Option<StoredConfig>> {
    Ok(conn
        .query_row("SELECT program, args, working_dir, proton, env, remembered FROM launch_configs WHERE appid = ?1", [appid], |r| {
            Ok(StoredConfig { program: r.get(0)?, args: r.get(1)?, working_dir: r.get(2)?, proton: r.get(3)?, env: r.get(4)?, remembered: r.get(5)? })
        })
        .optional()?)
}

/// Puts a game's choice back to `before` (undo): a stored choice, or none.
pub fn restore(conn: &Connection, appid: &str, before: Option<&StoredConfig>) -> anyhow::Result<()> {
    let proton_before: Option<String> = conn.query_row("SELECT proton FROM launch_configs WHERE appid = ?1", [appid], |r| r.get(0)).optional()?.flatten();
    if before.is_none_or(|b| b.proton != proton_before) {
        crate::choice_questions::withdraw(conn, &format!("{}:{appid}", moth_core::choices::ChoiceKind::ProtonKeep.key()))?;
    }
    match before {
        Some(b) => {
            conn.execute(
                "INSERT INTO launch_configs (appid, program, args, working_dir, proton, env, remembered, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(appid) DO UPDATE SET program = excluded.program, args = excluded.args, working_dir = excluded.working_dir,
                   proton = excluded.proton, env = excluded.env, remembered = excluded.remembered, updated_at = excluded.updated_at",
                params![appid, b.program, b.args, b.working_dir, b.proton, b.env, b.remembered, chrono::Utc::now().to_rfc3339()],
            )?;
        }
        None => {
            conn.execute("DELETE FROM launch_configs WHERE appid = ?1", [appid])?;
        }
    }
    Ok(())
}

/// The files in an install folder, for the program candidates. Hidden folders are skipped.
pub fn walk(folder: &Path) -> Vec<FolderFile> {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(folder.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            if out.len() >= WALK_FILES {
                return out;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                if depth + 1 < WALK_DEPTH && !name.starts_with('.') {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let rel = path.strip_prefix(folder).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| name.clone());
            out.push(FolderFile { path: path.to_string_lossy().into_owned(), rel, size: meta.len(), executable: executable(&meta) });
        }
    }
    out
}

#[cfg(unix)]
fn executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn executable(_meta: &std::fs::Metadata) -> bool {
    true
}

fn view_for(conn: &Connection, appid: &str) -> Result<LaunchSetupView, String> {
    if let Some((line, choices, chosen)) = crate::emulators::describe(conn, appid)? {
        let system = moth_core::emulation::system_of(appid).map(|s| s.name());
        return Ok(launch_setup::emulated_view(repo::language(conn), line, choices, chosen, system));
    }
    let via = repo::installed_via(conn, appid).map_err(|e| e.to_string())?;
    let install = launcher::facts(conn, appid).map_err(|e| e.to_string())?;
    let config = load(conn, appid).map_err(|e| e.to_string())?;
    let name = repo::game_name(conn, appid).map_err(|e| e.to_string())?;
    let os = crate::commands::current_os();
    let plan = PlanInput { appid, os, installed_via: via.as_ref(), install: &install, config: config.as_ref(), umu: crate::proton_run::umu().is_some() };
    let editable = moth_core::launch_plan::direct_possible(&plan);
    let files = if editable { install.folder.as_deref().map(|f| walk(Path::new(f))).unwrap_or_default() } else { vec![] };
    let protons = if editable && os == moth_core::launch::Os::Linux { crate::proton_run::protons() } else { vec![] };
    Ok(launch_setup::view(&launch_setup::SetupInput { plan, game_name: &name, files: &files, protons: &protons, lang: repo::language(conn) }))
}

#[tauri::command(async)]
pub fn get_launch_setup(state: State<AppState>, appid: String) -> IpcResult<LaunchSetupView> {
    let conn = state.open_read()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    Ok(view_for(&conn, &appid)?)
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LaunchSetupChange {
    pub view: LaunchSetupView,
    pub toast: String,
    pub undo: String,
}

/// The game's folder, when "How it starts" applies to it. The two refusals are written in the reader's
/// language with their code set here.
fn editable_folder(conn: &Connection, appid: &str) -> IpcResult<String> {
    use moth_core::ipc_error::{written, ErrorCode};
    let via = repo::installed_via(conn, appid).map_err(|e| e.to_string())?;
    let install = launcher::facts(conn, appid).map_err(|e| e.to_string())?;
    let plan = PlanInput { appid, os: crate::commands::current_os(), installed_via: via.as_ref(), install: &install, config: None, umu: false };
    let lang = repo::language(conn);
    if !moth_core::launch_plan::direct_possible(&plan) {
        return Err(written(ErrorCode::Invalid, moth_core::i18n::tr(lang, "Another launcher starts this game, so there is nothing to choose.")).into());
    }
    install.folder.ok_or_else(|| written(ErrorCode::NotFound, moth_core::i18n::tr(lang, "Moth doesn't know where this game is installed.")).into())
}

/// Saves the program (one inside the game's folder) and its arguments. Choosing it here is the
/// person's yes, so it won't ask again before starting.
pub fn save(conn: &Connection, appid: &str, program: &str, args: &str) -> Result<(String, Option<StoredConfig>), IpcError> {
    let folder = editable_folder(conn, appid)?;
    let lang = repo::language(conn);
    let resolved = launcher::checked_program(lang, &moth_core::launch_plan::Program::bare(program), Some(&folder)).map_err(launcher::ProgramRefusal::ipc)?;
    let path = crate::installed_scan::strip_verbatim(&resolved.to_string_lossy());
    let before = load_stored(conn, appid).map_err(|e| e.to_string())?;
    let args = serde_json::to_string(&split_args(args)).map_err(|e| e.to_string())?;
    // A new program keeps the game's Advanced choices.
    let install_dir = launcher::facts(conn, appid).ok().and_then(|f| f.program).filter(|p| launcher::checked_program(lang, p, Some(&folder)).is_ok_and(|r| crate::installed_scan::strip_verbatim(&r.to_string_lossy()) == path)).and_then(|p| p.working_dir);
    let after = match &before {
        Some(b) => StoredConfig { program: path.clone(), args, working_dir: install_dir, ..b.clone() },
        None => StoredConfig { working_dir: install_dir, ..StoredConfig::new(path.clone(), args) },
    };
    restore(conn, appid, Some(&after)).map_err(|e| e.to_string())?;
    launcher::trust(conn, appid, &path).map_err(|e| e.to_string())?;
    let file = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(path);
    Ok((file, before))
}

#[tauri::command]
pub async fn set_launch_program(app: tauri::AppHandle, appid: String, program: String, args: String) -> IpcResult<LaunchSetupChange> {
    crate::writer::run(&app, "set_launch_program", move |app| Ok(set_launch_program_now(tauri::Manager::state(app), tauri::Manager::state(app), appid, program, args))).await?
}

pub fn set_launch_program_now(state: State<AppState>, undo: State<UndoStore>, appid: String, program: String, args: String) -> IpcResult<LaunchSetupChange> {
    let conn = state.open()?;
    crate::commands::ensure_game_known(&conn, &appid)?;
    let (file, before) = save(&conn, &appid, &program, &args)?;
    let token = undo.push(UndoEntry::LaunchConfig { appid: appid.clone(), before });
    Ok(LaunchSetupChange { view: view_for(&conn, &appid)?, toast: program_toast(repo::language(&conn), &file), undo: token })
}

fn program_toast(lang: moth_core::i18n::Lang, file: &str) -> String {
    moth_core::i18n::tr_with(lang, "Play starts {} now.", &[file])
}

/// Back to what the install says (the launcher record's program, or the best candidate).
#[tauri::command]
pub async fn reset_launch_program(app: tauri::AppHandle, appid: String) -> IpcResult<LaunchSetupChange> {
    crate::writer::run(&app, "reset_launch_program", move |app| reset_launch_program_now(tauri::Manager::state(app), tauri::Manager::state(app), appid)).await
}

pub fn reset_in(conn: &Connection, appid: &str) -> Result<Option<StoredConfig>, String> {
    let before = load_stored(conn, appid).map_err(|e| e.to_string())?;
    let kept = before.as_ref().filter(|b| b.env != "[]" || b.proton.is_some());
    match kept {
        Some(b) => restore(conn, appid, Some(&StoredConfig { program: String::new(), args: "[]".into(), working_dir: None, remembered: false, ..b.clone() })),
        None => restore(conn, appid, None),
    }
    .map_err(|e| e.to_string())?;
    Ok(before)
}

pub fn reset_launch_program_now(state: State<AppState>, undo: State<UndoStore>, appid: String) -> Result<LaunchSetupChange, String> {
    let conn = state.open()?;
    let before = reset_in(&conn, &appid)?;
    let token = undo.push(UndoEntry::LaunchConfig { appid: appid.clone(), before });
    Ok(LaunchSetupChange { view: view_for(&conn, &appid)?, toast: moth_core::i18n::tr(repo::language(&conn), "Play starts it the way Moth found it."), undo: token })
}

/// The program Moth starts now (the saved one, else the install's own, else the best candidate).
fn current_program(conn: &Connection, appid: &str) -> IpcResult<String> {
    use moth_core::ipc_error::{written, ErrorCode};
    view_for(conn, appid)?.program.ok_or_else(|| written(ErrorCode::Invalid, moth_core::i18n::tr(repo::language(conn), "Choose the game's program first.")).into())
}

/// Advanced (Linux, Windows games): environment variables and another Proton. Undoable like any
/// other change to how a game starts.
pub fn save_advanced(conn: &Connection, appid: &str, env: &str, proton: Option<String>, found: &[moth_core::proton::ProtonChoice]) -> IpcResult<Option<StoredConfig>> {
    editable_folder(conn, appid)?;
    let env = moth_core::proton::parse_env_lines(repo::language(conn), env)?;
    if let Some(p) = &proton {
        if !found.iter().any(|f| &f.path == p) {
            let text = moth_core::i18n::tr(repo::language(conn), "That Proton is no longer on this computer.");
            return Err(moth_core::ipc_error::written(moth_core::ipc_error::ErrorCode::NotFound, text).into());
        }
    }
    let before = load_stored(conn, appid).map_err(|e| e.to_string())?;
    let base = match &before {
        Some(b) => b.clone(),
        None => {
            current_program(conn, appid)?;
            StoredConfig::new(String::new(), "[]".into())
        }
    };
    let after = StoredConfig { env: serde_json::to_string(&env).map_err(|e| e.to_string())?, remembered: base.remembered && base.proton == proton, proton, ..base };
    restore(conn, appid, Some(&after)).map_err(|e| e.to_string())?;
    Ok(before)
}

#[tauri::command]
pub async fn set_launch_advanced(app: tauri::AppHandle, appid: String, env: String, proton: Option<String>, confirmed: Option<bool>) -> IpcResult<LaunchSetupChange> {
    crate::writer::run(&app, "set_launch_advanced", move |app| Ok(set_launch_advanced_now(tauri::Manager::state(app), tauri::Manager::state(app), appid, env, proton, confirmed == Some(true)))).await?
}

#[tauri::command(async)]
pub fn check_launch_env(state: State<AppState>, env: String) -> IpcResult<Option<String>> {
    env_check(&state.open_read()?, &env)
}

/// The confirmation the Advanced lines need before they are saved, in the reader's language.
pub fn env_check(conn: &Connection, env: &str) -> IpcResult<Option<String>> {
    let lang = repo::language(conn);
    Ok(moth_core::proton::env_warning(lang, &moth_core::proton::parse_env_lines(lang, env)?))
}

pub fn set_launch_advanced_now(state: State<AppState>, undo: State<UndoStore>, appid: String, env: String, proton: Option<String>, confirmed: bool) -> IpcResult<LaunchSetupChange> {
    let conn = state.open()?;
    if !confirmed {
        if let Some(warning) = env_check(&conn, &env)? {
            return Err(moth_core::ipc_error::written(moth_core::ipc_error::ErrorCode::Invalid, warning).into());
        }
    }
    crate::commands::ensure_game_known(&conn, &appid)?;
    let before = save_advanced(&conn, &appid, &env, proton, &crate::proton_run::protons())?;
    let token = undo.push(UndoEntry::LaunchConfig { appid: appid.clone(), before });
    Ok(LaunchSetupChange { view: view_for(&conn, &appid)?, toast: moth_core::i18n::tr(repo::language(&conn), "Saved. Play uses it from the next start."), undo: token })
}

pub fn stored_now(conn: &Connection, appid: &str) -> Option<StoredConfig> {
    load_stored(conn, appid).ok().flatten()
}

/// A Proton that made the game start ("Try another Proton") is kept for it, and the card says so.
pub fn remember_proton(db_path: &Path, appid: &str, proton: &str, seen_at_start: Option<StoredConfig>) {
    let result = (|| -> Result<(), String> {
        let conn = crate::db::open(db_path).map_err(|e| e.to_string())?;
        if seen_at_start.is_none() {
            current_program(&conn, appid).map_err(|_| "no program is chosen yet".to_string())?;
        }
        crate::db::write_msg(&conn, |tx| {
            let current = load_stored(tx, appid).map_err(|e| e.to_string())?;
            if current != seen_at_start {
                return crate::choice_proton::settle(tx, appid, proton).map_err(|e| e.to_string());
            }
            let base = current.unwrap_or_else(|| StoredConfig::new(String::new(), "[]".into()));
            restore(tx, appid, Some(&StoredConfig { proton: Some(proton.to_string()), remembered: true, ..base })).map_err(|e| e.to_string())
        })
    })();
    if let Err(e) = result {
        log::warn!("could not keep the Proton that worked for {appid}: {e}");
    }
}

/// "Choose another…": the native file dialog, opened in the game's folder. The program must be inside
/// that folder; `None` when the dialog was closed.
#[tauri::command]
pub async fn pick_launch_program(app: AppHandle, state: State<'_, AppState>, appid: String) -> IpcResult<Option<ProgramChoice>> {
    let folder = editable_folder(&state.open()?, &appid)?;
    let Some(picked) = app.dialog().file().set_directory(&folder).blocking_pick_file() else { return Ok(None) };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    let resolved = launcher::checked_program(crate::change_cover::lang_of(&state), &moth_core::launch_plan::Program::bare(path.to_string_lossy()), Some(&folder)).map_err(launcher::ProgramRefusal::ipc)?;
    let shown = crate::installed_scan::strip_verbatim(&resolved.to_string_lossy());
    let root = std::fs::canonicalize(&folder).map_err(|e| e.to_string())?;
    let label = resolved.strip_prefix(&root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| shown.clone());
    Ok(Some(ProgramChoice { path: shown, label, recommended: false }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-launch-setup-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        PathBuf::from(crate::installed_scan::strip_verbatim(&std::fs::canonicalize(&dir).unwrap().to_string_lossy()))
    }

    fn hand_added(conn: &Connection, dir: &Path) {
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:celeste', 'Celeste')", []).ok();
        crate::installed_store::mark_manual(conn, "local:celeste", Some(&dir.to_string_lossy()), "2026-10-16").unwrap();
    }

    #[test]
    fn the_walk_finds_files_skips_hidden_folders_and_stops_at_its_depth() {
        let dir = temp("walk");
        std::fs::create_dir_all(dir.join("bin/x64/deep/deeper")).unwrap();
        std::fs::create_dir_all(dir.join(".cache")).unwrap();
        for f in ["Celeste", "bin/x64/Celeste.bin", "bin/x64/deep/deeper/too-deep", ".cache/hidden"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let mut rels: Vec<String> = walk(&dir).into_iter().map(|f| f.rel).collect();
        rels.sort();
        assert_eq!(rels, ["Celeste", "bin/x64/Celeste.bin"]);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_choice_inside_the_folder_saves_with_its_arguments_and_undoes() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = temp("save");
        std::fs::write(dir.join("Celeste"), b"x").unwrap();
        std::fs::write(dir.join("other"), b"x").unwrap();
        hand_added(&conn, &dir);
        let program = dir.join("Celeste").to_string_lossy().into_owned();
        let (file, before) = save(&conn, "local:celeste", &program, r#"-windowed "--name Mira""#).unwrap();
        assert_eq!((file.as_str(), before), ("Celeste", None));
        let cfg = load(&conn, "local:celeste").unwrap().unwrap();
        assert_eq!(cfg.args, ["-windowed", "--name Mira"]);
        assert!(launcher::trusted(&conn, "local:celeste", &cfg.program).unwrap(), "choosing it here is the yes");
        let outside = temp("outside").join("x");
        std::fs::write(&outside, b"x").unwrap();
        assert!(save(&conn, "local:celeste", &outside.to_string_lossy(), "").unwrap_err().message.contains("inside the game's folder"));
        restore(&conn, "local:celeste", None).unwrap();
        assert!(load(&conn, "local:celeste").unwrap().is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_program_outside_the_folder_is_refused_in_the_readers_language() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        repo::set_settings_value(&conn, &repo::current_user(&conn).unwrap(), "language", "de").unwrap();
        let dir = temp("german");
        hand_added(&conn, &dir);
        let elsewhere = temp("german-outside");
        let outside = elsewhere.join("outside");
        std::fs::write(&outside, b"x").unwrap();
        let err = save(&conn, "local:celeste", &outside.to_string_lossy(), "").unwrap_err();
        assert_eq!(err.message, moth_core::i18n::tr_with(moth_core::i18n::Lang::German, "{} is no longer inside the game's folder.", &["outside"]));
        assert_ne!(err.message, "outside is no longer inside the game's folder.");
        std::fs::remove_dir_all(dir).ok();
        std::fs::remove_dir_all(elsewhere).ok();
    }

    #[test]
    fn the_new_program_toast_is_in_the_readers_language() {
        assert_eq!(program_toast(moth_core::i18n::Lang::English, "Game.exe"), "Play starts Game.exe now.");
        let german = program_toast(moth_core::i18n::Lang::German, "Game.exe");
        assert!(german.contains("Game.exe"), "{german}");
        assert_ne!(german, "Play starts Game.exe now.");
    }

    #[test]
    fn starting_over_keeps_the_advanced_choices_and_drops_the_program() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = temp("reset");
        std::fs::write(dir.join("Celeste"), b"x").unwrap();
        hand_added(&conn, &dir);
        let program = dir.join("Celeste").to_string_lossy().into_owned();
        save(&conn, "local:celeste", &program, "-w").unwrap();
        let env = r#"[["DXVK_HUD","fps"]]"#;
        restore(&conn, "local:celeste", Some(&StoredConfig { env: env.into(), proton: Some("/p/GE".into()), ..load_stored(&conn, "local:celeste").unwrap().unwrap() })).unwrap();
        let before = reset_in(&conn, "local:celeste").unwrap().unwrap();
        assert_eq!(before.program, program);
        let after = load_stored(&conn, "local:celeste").unwrap().unwrap();
        assert_eq!((after.program.as_str(), after.args.as_str(), after.env.as_str(), after.proton.as_deref()), ("", "[]", env, Some("/p/GE")));
        restore(&conn, "local:celeste", Some(&StoredConfig { env: "[]".into(), proton: None, ..after })).unwrap();
        reset_in(&conn, "local:celeste").unwrap();
        assert!(load_stored(&conn, "local:celeste").unwrap().is_none(), "nothing Advanced to keep: no row");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_first_advanced_choice_leaves_the_program_to_the_install_so_its_own_arguments_stay() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = temp("advanced-first");
        std::fs::write(dir.join("Celeste"), b"x").unwrap();
        let exe = dir.join("Celeste").to_string_lossy().into_owned();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:celeste', 'Celeste')", []).unwrap();
        crate::installed_store::mark_manual(&conn, "local:celeste", Some(&exe), "2026-10-16").unwrap();
        repo::set_exe_path(&conn, "local:celeste", &exe).unwrap();
        save_advanced(&conn, "local:celeste", "DXVK_HUD=fps", None, &[]).unwrap();
        let stored = load_stored(&conn, "local:celeste").unwrap().unwrap();
        assert_eq!((stored.program.as_str(), stored.args.as_str()), ("", "[]"));
        assert!(stored.env.contains("DXVK_HUD"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_proton_that_made_the_game_start_is_kept_only_if_nothing_was_saved_since_the_start() {
        let dir = temp("remember");
        let db = dir.join("moth.db");
        let conn = crate::db::open(&db).unwrap();
        let exe = dir.join("Celeste").to_string_lossy().into_owned();
        std::fs::write(&exe, b"x").unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:celeste', 'Celeste')", []).unwrap();
        crate::installed_store::mark_manual(&conn, "local:celeste", Some(&exe), "2026-10-16").unwrap();
        repo::set_exe_path(&conn, "local:celeste", &exe).unwrap();
        let seen = stored_now(&conn, "local:celeste");
        assert!(seen.is_none());
        save_advanced(&conn, "local:celeste", "DXVK_HUD=fps", None, &[]).unwrap();
        remember_proton(&db, "local:celeste", "/p/GE", seen);
        let stored = load_stored(&conn, "local:celeste").unwrap().unwrap();
        assert_eq!((stored.proton, stored.remembered), (None, false), "a save made in the meantime is not overwritten");
        let seen = stored_now(&conn, "local:celeste");
        remember_proton(&db, "local:celeste", "/p/GE", seen);
        let stored = load_stored(&conn, "local:celeste").unwrap().unwrap();
        assert_eq!((stored.program.as_str(), stored.args.as_str(), stored.proton.as_deref(), stored.remembered), ("", "[]", Some("/p/GE"), true));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn saving_the_installs_own_program_keeps_the_installs_working_folder() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = temp("gog-wd");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("bin/Game"), b"x").unwrap();
        std::fs::write(dir.join("goggame-123.info"), r#"{"playTasks":[{"isPrimary":true,"path":"bin/Game","workingDir":"data"}]}"#).unwrap();
        conn.execute("INSERT INTO installed_games (appid, source, path, detected_at, last_seen) VALUES ('gog:123', 'folder', ?1, 'd', 'd')", [dir.to_string_lossy()]).unwrap();
        save(&conn, "gog:123", &dir.join("bin/Game").to_string_lossy(), "-windowed").unwrap();
        let stored = load_stored(&conn, "gog:123").unwrap().unwrap();
        assert!(stored.working_dir.as_deref().is_some_and(|w| w.ends_with("data")), "{:?}", stored.working_dir);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_game_another_launcher_starts_has_nothing_to_choose() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = temp("steam");
        conn.execute("INSERT INTO installed_games (appid, source, path, detected_at, last_seen) VALUES ('1145360', 'steam', ?1, 'd', 'd')", [dir.to_string_lossy()]).unwrap();
        let err = editable_folder(&conn, "1145360").unwrap_err();
        assert!(err.message.contains("Another launcher"), "{}", err.message);
        assert_eq!(err.code, moth_core::ipc_error::ErrorCode::Invalid);
        repo::set_settings_value(&conn, &repo::current_user(&conn).unwrap(), "language", "de").unwrap();
        let german = editable_folder(&conn, "1145360").unwrap_err();
        assert_eq!(german.message, moth_core::i18n::tr(moth_core::i18n::Lang::German, "Another launcher starts this game, so there is nothing to choose."));
        assert_ne!(german.message, err.message);
        assert_eq!(german.code, moth_core::ipc_error::ErrorCode::Invalid);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_advanced_refusals_leave_in_the_readers_language() {
        use moth_core::i18n::{tr, tr_with, Lang};
        use moth_core::ipc_error::ErrorCode;
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let dir = temp("advanced-de");
        hand_added(&conn, &dir);
        repo::set_settings_value(&conn, &repo::current_user(&conn).unwrap(), "language", "de").unwrap();
        let gone = save_advanced(&conn, "local:celeste", "", Some("/nowhere/proton".into()), &[]).unwrap_err();
        assert_eq!((gone.code, gone.message.as_str()), (ErrorCode::NotFound, tr(Lang::German, "That Proton is no longer on this computer.").as_str()));
        assert_ne!(gone.message, "That Proton is no longer on this computer.");
        let none = save_advanced(&conn, "local:celeste", "", None, &[]).unwrap_err();
        assert_eq!((none.code, none.message.as_str()), (ErrorCode::Invalid, tr(Lang::German, "Choose the game's program first.").as_str()));
        assert_ne!(none.message, "Choose the game's program first.");
        for (env, key, arg) in [("NOVALUE", "\"{}\" needs a name, = and a value.", "NOVALUE"), ("lower=1", "\"{}\" isn't a variable name: use capital letters, digits and _.", "lower"), ("WINEPREFIX=/x", "Moth sets {} itself.", "WINEPREFIX")] {
            let err = save_advanced(&conn, "local:celeste", env, None, &[]).unwrap_err();
            assert_eq!((err.code, err.message.as_str()), (ErrorCode::Invalid, tr_with(Lang::German, key, &[arg]).as_str()));
            assert_ne!(err.message, tr_with(Lang::English, key, &[arg]));
            assert_eq!(env_check(&conn, env).unwrap_err().message, err.message);
        }
        let key = "{} can make the game start other programs or load other code. Save only if you wrote this line yourself.";
        let warned = env_check(&conn, "LD_PRELOAD=/tmp/x.so").unwrap().unwrap();
        assert_eq!(warned, tr_with(Lang::German, key, &["LD_PRELOAD"]));
        assert_ne!(warned, tr_with(Lang::English, key, &["LD_PRELOAD"]));
        assert_eq!(env_check(&conn, "DXVK_HUD=fps").unwrap(), None);
        std::fs::remove_dir_all(dir).ok();
    }
}
