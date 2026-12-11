//! Delete all data. Writes a safety backup first, then wipes only what Moth owns:
//! everything inside the data folder plus `files/config.json`. Nothing else is ever touched.
//! See src-tauri/README.md "Import, export and delete".

use crate::ipc::{IpcError, IpcResult};
use moth_core::ipc_error::ErrorCode;
use std::path::{Component, Path, PathBuf};

use anyhow::{bail, Context, Result};
use moth_core::data_copy::{delete_done, DeleteDone, SavesKept};
use moth_core::data_io::delete_confirmed;
use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::undo::UndoStore;
use crate::{backup, paths};

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct DeleteResult {
    /// The folder holding the safety backup.
    pub backup_dir: String,
    pub backup_json: String,
    pub backup_db: String,
    pub removed: u32,
    /// Names in the data folder that are not Moth's; they were left where they were.
    pub left_alone: Vec<String>,
    /// Names of saved sign-ins Moth could not remove from the system keychain; they have to be removed there by hand.
    pub keychain_left: Vec<String>,
    /// Where the Proton prefixes (and the game saves in them) were moved to, not deleted.
    pub prefixes_kept: Option<String>,
    /// Moth must restart to begin onboarding again; the background watcher is already stopped.
    pub restart_needed: bool,
    /// The words of the "your data is gone" screen.
    pub done: DeleteDone,
}

pub struct SafetyBackup {
    pub dir: PathBuf,
    pub json: PathBuf,
    pub db: PathBuf,
}

/// Owner-only access on unix: the safety backup holds all of someone's play history.
fn private(path: &Path, mode: u32) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).with_context(|| format!("restricting {}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
    Ok(())
}

/// The Full backup JSON and a SQLite copy, in a new folder. Both must exist and be non-empty
/// before anything is wiped.
pub fn write_safety_backup(conn: &Connection, dir: &Path, now: &str) -> Result<SafetyBackup> {
    if dir.exists() {
        bail!("{} already exists; refusing to write a backup over it", dir.display());
    }
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    private(dir, 0o700)?;
    let json = dir.join("moth-backup.json");
    let db = dir.join("moth.sqlite3");
    let text = backup::to_json(&backup::build(conn, now)?)?;
    if text.len() > crate::data_io::MAX_EXPORT_BYTES {
        log::warn!("the safety backup JSON is {} bytes, more than an import reads; the database copy beside it is complete", text.len());
    }
    std::fs::write(&json, text).with_context(|| format!("writing {}", json.display()))?;
    conn.execute("VACUUM INTO ?1", params![db.to_str().context("backup path is not valid UTF-8")?]).context("copying the database")?;
    Connection::open(&db)
        .and_then(|copy| {
            copy.pragma_update(None, "secure_delete", true)?;
            copy.execute("DELETE FROM epic_state", [])
        })
        .context("clearing Epic's saved state from the copy")?;
    for f in [&json, &db] {
        private(f, 0o600)?;
        if std::fs::metadata(f).map(|m| m.len() == 0).unwrap_or(true) {
            bail!("the safety backup file {} is missing or empty", f.display());
        }
        std::fs::OpenOptions::new().write(true).open(f).and_then(|file| file.sync_all()).with_context(|| format!("flushing {} to disk", f.display()))?;
    }
    #[cfg(unix)]
    std::fs::File::open(dir).and_then(|folder| folder.sync_all()).with_context(|| format!("flushing {} to disk", dir.display()))?;
    Ok(SafetyBackup { dir: dir.to_path_buf(), json, db })
}

fn lexically_clean(p: &Path) -> bool {
    p.is_absolute()
        && !p.components().any(|c| match c {
            Component::ParentDir | Component::CurDir => true,
            Component::Normal(n) => n == ".." || n == ".",
            _ => false,
        })
}

struct Roots<'a> {
    data_dir: &'a Path,
    config_path: &'a Path,
    backup_dir: &'a Path,
}

/// One reason to refuse: a predicate over the three folders and the message when it holds.
struct Refusal {
    applies: fn(&Roots) -> bool,
    message: fn(&Roots) -> String,
}

fn data_dir_is_unsafe(r: &Roots) -> bool {
    !lexically_clean(r.data_dir) || r.data_dir.components().count() < 4 || r.data_dir.file_name().is_none()
}

fn config_is_not_moths(r: &Roots) -> bool {
    r.config_path.file_name().and_then(|n| n.to_str()) != Some("config.json") || !lexically_clean(r.config_path)
}

fn backup_overlaps_data(r: &Roots) -> bool {
    r.backup_dir.starts_with(r.data_dir) || r.data_dir.starts_with(r.backup_dir)
}

fn data_dir_is_linked(r: &Roots) -> bool {
    std::fs::symlink_metadata(r.data_dir).map(|m| m.file_type().is_symlink()).unwrap_or(true)
}

fn database_is_missing(r: &Roots) -> bool {
    !r.data_dir.join("moth.sqlite3").is_file()
}

/// Checked in this order; the first that applies refuses.
const REFUSALS: [Refusal; 5] = [
    Refusal { applies: data_dir_is_unsafe, message: |r| format!("refusing to wipe {}: not a Moth data folder", r.data_dir.display()) },
    Refusal { applies: config_is_not_moths, message: |r| format!("refusing to delete {}: not Moth's config.json", r.config_path.display()) },
    Refusal { applies: backup_overlaps_data, message: |_| "the safety backup must sit outside the data folder".to_string() },
    Refusal { applies: data_dir_is_linked, message: |r| format!("refusing to wipe {}: it is a symbolic link", r.data_dir.display()) },
    Refusal { applies: database_is_missing, message: |r| format!("refusing to wipe {}: there is no Moth database in it", r.data_dir.display()) },
];

/// Refuses a data folder that is too close to the root, one that is itself a symlink, one that
/// is not Moth's (no database in it), and a backup folder that overlaps it.
fn check_roots(data_dir: &Path, config_path: &Path, backup_dir: &Path) -> Result<()> {
    let roots = Roots { data_dir, config_path, backup_dir };
    match REFUSALS.iter().find(|rule| (rule.applies)(&roots)) {
        Some(rule) => bail!((rule.message)(&roots)),
        None => Ok(()),
    }
}

/// Whether a top-level entry of the data folder is one Moth itself makes. Anything else is not
/// Moth's to delete and is left in place.
fn is_moth_entry(name: &str, is_dir: bool) -> bool {
    // `prefixes`: Windows games' Proton files (Phase 14c), where those games keep their saves.
    // `theme_packs`: imported paid theme packs (`theme_packs.rs`), still sealed.
    const DIRS: [&str; 7] = ["art", "backups", "events", "logs", "prefixes", "theme_packs", "updates"];
    const FILES: [&str; 52] = [
        "update_state.json",
        "stores_unreadable.json",
        "licence_state.json",
        "achievements.json",
        "achievements_steam_id",
        "genres.json",
        "appdetails_failures.json",
        "game_tags.json",
        "release_dates.json",
        "pending_matches.json",
        "watch_status.json",
        "epic_images.json",
        "gog_library.json",
        "legendary_library.json",
        "installed.json",
        "gog_auth.json",
        "epic_auth.json",
        "itch_auth.json",
        "xbox_auth.json",
        "playstation_auth.json",
        "nintendo_auth.json",
        "xboxlive_auth.json",
        "ea_auth.json",
        "prefs.json",
        "settings.json",
        "local_games.json",
        "window.json",
        "tonight_budget.json",
        "avatar.png",
        "steam_api_key",
        "steam_session",
        "sgdb_api_key",
        "igdb_api_key",
        "itad_api_key",
        "sync_key",
        "google_token",
        "keychain_id",
        "steam_profile",
        "sessions.json",
        "library.json",
        "profile.json",
        "prices.json",
        "rates.json",
        "exe_paths.json",
        "derivation_rules.json",
        "times.csv",
        "phone_glance.json",
        "game_pass_leaving.json",
        "save_backups.json",
        "dlc_releases.json",
        "connector_art.json",
        "lutris_genres.json",
    ];
    const PREFIXES: [&str; 5] = ["moth.sqlite3", "removed-features-export-", "prefs.json.", "settings.json.", "pending_matches.json."];
    const SUFFIXES: [&str; 6] = [".log", ".jsonl", ".bak", ".tmp", ".part", ".sealed"];
    if is_dir {
        return DIRS.contains(&name);
    }
    FILES.contains(&name) || crate::itad_commands::FILES.contains(&name) || PREFIXES.iter().any(|p| name.starts_with(p)) || SUFFIXES.iter().any(|s| name.ends_with(s)) || name.starts_with("pre-")
}

fn remove_one(path: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        // A Windows directory link needs remove_dir; either way the target is never touched.
        std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
    } else if meta.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

fn remove_with_retry(path: &Path) -> Result<()> {
    let mut last = None;
    for _ in 0..5 {
        match remove_one(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }
    }
    Err(last.map(anyhow::Error::from).unwrap_or_else(|| anyhow::anyhow!("unknown error"))).with_context(|| format!("removing {}", path.display()))
}

/// What became of the Proton prefixes, where Windows games keep their saves.
#[derive(Debug, PartialEq)]
pub enum PrefixesKept {
    Nothing,
    Moved(PathBuf),
    /// Could not be moved; they stay where they are, untouched.
    Left(String),
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let to = dst.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(entry.path())?, &to)?;
        } else if kind.is_dir() {
            copy_tree(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// Moves `<data_dir>/prefixes` to `dest` (renamed; copied and then removed when `dest` is on
/// another filesystem). Never deletes anything unless the copy is complete; on any failure the
/// prefixes stay where they were.
pub fn keep_prefixes(data_dir: &Path, dest: &Path) -> PrefixesKept {
    let src = data_dir.join("prefixes");
    if !std::fs::symlink_metadata(&src).map(|m| m.is_dir()).unwrap_or(false) {
        return PrefixesKept::Nothing;
    }
    if std::fs::rename(&src, dest).is_ok() {
        return PrefixesKept::Moved(dest.to_path_buf());
    }
    if dest.exists() {
        return PrefixesKept::Left(format!("{} already exists", dest.display()));
    }
    if let Err(e) = copy_tree(&src, dest) {
        std::fs::remove_dir_all(dest).ok();
        return PrefixesKept::Left(e.to_string());
    }
    match std::fs::remove_dir_all(&src) {
        Ok(()) => PrefixesKept::Moved(dest.to_path_buf()),
        Err(e) => PrefixesKept::Left(format!("copied to {} but the originals could not be removed: {e}", dest.display())),
    }
}

pub struct Wiped {
    pub removed: u32,
    /// Names in the data folder that are not Moth's, left where they were.
    pub left_alone: Vec<String>,
}

/// Removes the entries of `data_dir` that Moth makes (database and its WAL files, settings and
/// prefs files, cover cache, store logins, older `.bak` / `pre-*` backups, logs) and
/// `config_path`. Unknown entries stay and are reported. The data folder itself stays. Symlinks
/// are removed, never followed.
pub fn wipe(data_dir: &Path, config_path: &Path, backup_dir: &Path) -> Result<Wiped> {
    wipe_keeping(data_dir, config_path, backup_dir, &[])
}

/// `wipe`, leaving the named top-level entries in place and not reporting them.
pub fn wipe_keeping(data_dir: &Path, config_path: &Path, backup_dir: &Path, keep: &[&str]) -> Result<Wiped> {
    check_roots(data_dir, config_path, backup_dir)?;
    let (mut removed, mut left_alone) = (0, vec![]);
    for entry in std::fs::read_dir(data_dir).with_context(|| format!("reading {}", data_dir.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if crate::single_instance::RUNTIME_FILES.contains(&name.as_str()) || keep.contains(&name.as_str()) {
            continue;
        }
        let kind = entry.file_type()?;
        let moth_made = if kind.is_symlink() { is_moth_entry(&name, false) || is_moth_entry(&name, true) } else { is_moth_entry(&name, kind.is_dir()) };
        if !moth_made {
            left_alone.push(name);
            continue;
        }
        remove_with_retry(&entry.path())?;
        removed += 1;
    }
    if std::fs::symlink_metadata(config_path).is_ok() {
        remove_with_retry(config_path)?;
        removed += 1;
    }
    left_alone.sort();
    Ok(Wiped { removed, left_alone })
}

/// The keychain id file goes last, so a Delete that stops early still leaves the way to the entries.
fn remove_id_file(data_dir: &Path) -> Result<()> {
    let path = data_dir.join(crate::secrets::ID_FILE);
    if std::fs::symlink_metadata(&path).is_ok() {
        remove_with_retry(&path)?;
    }
    Ok(())
}

/// Whether a file in the logs folder is one Moth writes there: its `.log` files, JSON state
/// (problems, usage, diagnostics, self-check, sent reports and the consent flag) and the panic and
/// Android hand-off files.
fn is_moth_log_file(name: &str) -> bool {
    name.ends_with(".log") || name.ends_with(".json") || name.ends_with(".jsonl") || name.contains(".log.") || is_json_temp(name)
}

/// The leftover of an interrupted atomic write: `.<name>.json.<pid>.<n>.tmp` (`json_io::temp_beside`).
fn is_json_temp(name: &str) -> bool {
    name.starts_with('.') && name.ends_with(".tmp") && name.contains(".json.")
}

/// Clears Moth's files in the logs folder, which sits beside the data folder rather than in it. The
/// live `moth.log` is emptied, not deleted; any other file that cannot be removed is emptied too. Best effort: the data is already gone.
fn clear_logs(logs_dir: &Path) {
    if std::fs::symlink_metadata(logs_dir).map(|m| !m.is_dir()).unwrap_or(true) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(logs_dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !entry.file_type().map(|k| k.is_file()).unwrap_or(false) || !is_moth_log_file(&name) {
            continue;
        }
        let path = entry.path();
        if name == "moth.log" || remove_with_retry(&path).is_err() {
            let _ = std::fs::OpenOptions::new().write(true).truncate(true).open(&path);
        }
    }
}

/// Removes the phone's cache folders Moth fills: shared images (`share`) and downloaded updates
/// (`update`). Answers how many folders were removed; a folder that is missing is not an error.
pub fn wipe_cache_folders(cache_dir: &Path) -> u32 {
    ["share", "update"].iter().filter(|name| std::fs::remove_dir_all(cache_dir.join(name)).is_ok()).count() as u32
}

/// The database for the safety copy. A file made by a newer Moth opens query-only, which
/// `VACUUM INTO` refuses, so that one is opened read-only instead.
fn open_for_backup(db_path: &Path) -> Result<Connection> {
    let conn = crate::db::open(db_path)?;
    if !crate::db::is_newer_file(db_path) {
        return Ok(conn);
    }
    drop(conn);
    let conn = Connection::open_with_flags(db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.busy_timeout(std::time::Duration::from_secs(10))?;
    Ok(conn)
}

fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// How long delete-all waits for background passes to settle before it gives up without deleting.
const QUIET_WITHIN: std::time::Duration = std::time::Duration::from_secs(30);

/// What the page reads when the wipe failed after the backup: a written sentence naming the backup folder, with the raw error kept as the detail.
fn partly_failed(lang: moth_core::i18n::Lang, backup_dir: &Path, saves: Option<&Path>, raw: &str) -> IpcError {
    let backup = backup_dir.display().to_string();
    let message = match saves {
        Some(saves) => moth_core::i18n::tr_with(lang, "Part of your data could not be removed. Your backup is safe in {}. Your game saves were moved to {}. Restart Moth, then delete again.", &[&backup, &saves.display().to_string()]),
        None => moth_core::i18n::tr_with(lang, "Part of your data could not be removed. Your backup is safe in {}. Restart Moth, then delete again.", &[&backup]),
    };
    IpcError::with_detail(ErrorCode::Internal, message, raw)
}

/// What the page reads when the safety backup failed: nothing was deleted, and the raw error stays in the detail.
fn backup_failed(lang: moth_core::i18n::Lang, raw: &str) -> IpcError {
    IpcError::with_detail(ErrorCode::Internal, moth_core::i18n::tr(lang, "Nothing was deleted. The safety backup failed, so Moth stopped. Try again, or free some disk space first."), raw)
}

/// The checks, then `stop_background` (which must have stopped and joined every writer before it
/// returns, or answer why it could not, in which case nothing has been changed), then the backup, then the wipe. `resume` runs when the backup fails and nothing was
/// deleted. Pure of Tauri so tests can run it on a temp tree.
pub fn delete_everything(confirm: &str, data_dir: &Path, repo_root: &Path, stop_background: impl FnOnce() -> Result<(), String>, resume: impl FnOnce()) -> Result<DeleteResult, IpcError> {
    let lang = open_for_backup(&data_dir.join("moth.sqlite3")).map(|c| crate::repo::language(&c)).unwrap_or_default();
    if !delete_confirmed(confirm) {
        return Err(IpcError::localized(lang, "Type DELETE to confirm."));
    }
    let config = paths::config_path(repo_root);
    let stamp = stamp();
    let backup_dir = paths::safety_backup_dir(data_dir, &stamp).ok_or_else(|| IpcError::localized(lang, "Moth could not find a safe place for the backup."))?;
    check_roots(data_dir, &config, &backup_dir).map_err(|e| e.to_string())?;
    stop_background()?;
    let _no_sync_pass = crate::device_sync::block_passes();
    let saved = open_for_backup(&data_dir.join("moth.sqlite3"))
        .map_err(|e| anyhow::anyhow!("Could not open your data to back it up: {e}"))
        .and_then(|conn| write_safety_backup(&conn, &backup_dir, &chrono::Local::now().to_rfc3339()))
        .map_err(|e| {
            resume();
            backup_failed(lang, &format!("{e:#}"))
        })?;
    let _destructive = crate::wiping::enter_destructive();
    crate::db::refuse_opens(&data_dir.join("moth.sqlite3"));
    crate::library::forget_shared();
    let dest = paths::kept_prefixes_dir(data_dir, &stamp).ok_or_else(|| IpcError::localized(lang, "Moth could not find a safe place for the game saves."))?;
    let keychain_id = crate::secrets::held_id(data_dir);
    let kept = keep_prefixes(data_dir, &dest);
    let mut keep = vec![crate::secrets::ID_FILE];
    if matches!(kept, PrefixesKept::Left(_)) {
        keep.push("prefixes");
    }
    let saves_moved = match &kept {
        PrefixesKept::Moved(p) => Some(p.clone()),
        _ => None,
    };
    let keychain_left = crate::secrets::remove_all(data_dir, keychain_id);
    let wiped = wipe_keeping(data_dir, &config, &backup_dir, &keep);
    clear_logs(&crate::problems::logs_dir_for(repo_root));
    let wiped = wiped.and_then(|w| {
        if keychain_left.is_empty() {
            remove_id_file(data_dir)?;
        }
        Ok(w)
    });
    let wiped = wiped.map_err(|e| partly_failed(lang, &saved.dir, saves_moved.as_deref(), &format!("{e:#}")))?;
    let saves = match &kept {
        PrefixesKept::Nothing => SavesKept::Nothing,
        PrefixesKept::Moved(p) => SavesKept::Moved(p.display().to_string()),
        PrefixesKept::Left(why) => SavesKept::Left(why.clone()),
    };
    crate::wiping::mark_wipe_complete();
    Ok(DeleteResult {
        prefixes_kept: match &kept {
            PrefixesKept::Moved(p) => Some(p.display().to_string()),
            _ => None,
        },
        backup_dir: saved.dir.display().to_string(),
        backup_json: saved.json.display().to_string(),
        backup_db: saved.db.display().to_string(),
        removed: wiped.removed,
        left_alone: wiped.left_alone,
        keychain_left,
        restart_needed: true,
        done: delete_done(lang, &saved.dir.display().to_string(), &saves),
    })
}

/// Erases Moth's data after writing a safety backup next to the data folder. The webview sends
/// the typed phrase; Rust checks it again. Runs off the UI thread: it waits for the watcher to
/// stop and copies the database.
#[tauri::command]
pub async fn delete_all_data(app: AppHandle, confirm: String) -> IpcResult<DeleteResult> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _run = crate::wiping::start_delete_run()?;
        let state = app.state::<AppState>();
        let wiping = app.state::<crate::wiping::Wiping>().inner().clone();
        let watch = app.state::<crate::watch::WatchHandle>();
        let google = crate::drive_sync::saved_token(&state.data_dir);
        let tasks = crate::tasks::Tasks::of(&app);
        let cover_app = app.clone();
        let held: std::sync::Mutex<Option<crate::tasks::Pause>> = std::sync::Mutex::new(None);
        let result = delete_everything(
            &confirm,
            &state.data_dir,
            &state.repo_root,
            || {
                wiping.begin();
                if let Some(tasks) = &tasks {
                    match tasks.pause(crate::tasks::Scope::Everything, QUIET_WITHIN) {
                        Ok(pause) => *held.lock().unwrap_or_else(|e| e.into_inner()) = Some(pause),
                        Err(crate::tasks::Stuck(names)) => {
                            wiping.end();
                            crate::covers::spawn_fill(app.clone());
                            log::info!("delete all: still finishing {}", moth_core::diag_log::value(&names.join(",")));
                            return Err(moth_core::background::still_busy_message(false));
                        }
                    }
                } else {
                    watch.stop_and_join();
                }
                crate::unofficial_connectors::wait_for_running_syncs();
                Ok(())
            },
            || {
                wiping.end();
                match held.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    Some(pause) => drop(pause),
                    None => watch.resume(),
                }
                crate::covers::spawn_fill(cover_app);
            },
        );
        if let Some(pause) = held.lock().unwrap_or_else(|e| e.into_inner()).take() {
            pause.keep();
        }
        let held_exit = crate::wiping::take_held_exit();
        if result.is_ok() {
            if let Some(token) = google {
                crate::drive_sync::revoke(&token);
            }
            app.state::<UndoStore>().clear();
            if cfg!(target_os = "android") {
                if let Ok(cache) = app.path().app_cache_dir() {
                    wipe_cache_folders(&cache);
                }
                crate::phone_games::forget_usage();
            }
            if let Some(window) = app.get_webview_window("main") {
                if let Err(e) = window.clear_all_browsing_data() {
                    log::warn!("delete all could not clear the webview storage: {e}");
                }
            }
        }
        if held_exit {
            app.exit(0);
        }
        result
    })
    .await
    .map_err(|e| IpcError::with_detail(ErrorCode::Internal, moth_core::i18n::tr(crate::steam_login_window::app_lang(&handle), "The delete did not finish."), e.to_string()))?
}

/// Restarts Moth so onboarding begins on the empty data.
#[tauri::command]
pub fn restart_app(app: AppHandle) {
    let mut env = app.env();
    env.args_os.retain(|a| a != crate::desktop::HIDDEN_FLAG);
    app.cleanup_before_exit();
    crate::problems::end();
    crate::single_instance::release(&app);
    tauri::process::restart(&env);
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_ways_a_delete_gives_up_before_removing_anything_start_a_cover_fill() {
        let body = crate::test_support::body_of(include_str!("delete_all.rs"), "pub async fn delete_all_data(");
        assert_eq!(body.matches("spawn_fill(").count(), 2, "the pause that would not settle and the failed backup both resume the work");
        let (ended, filled) = (body.find("wiping.end();").unwrap(), body.find("spawn_fill(").unwrap());
        assert!(ended < filled, "the fill starts after the flag is lowered");
    }

    use super::*;

    fn raw(e: &IpcError) -> String {
        e.detail.clone().unwrap_or_else(|| e.message.clone())
    }

    #[test]
    fn a_wipe_that_fails_after_the_backup_tells_the_page_where_the_backup_is_and_to_restart() {
        let e = partly_failed(moth_core::i18n::Lang::English, Path::new("/home/a/moth-backup-1"), None, "permission denied (os error 13)");
        assert_eq!(e.message, "Part of your data could not be removed. Your backup is safe in /home/a/moth-backup-1. Restart Moth, then delete again.");
        assert_eq!(e.detail.as_deref(), Some("permission denied (os error 13)"));
        let json = serde_json::to_string(&e).unwrap();
        assert!(json.contains("Restart Moth") && json.contains("moth-backup-1") && !json.contains("os error"), "{json}");
    }

    #[test]
    fn a_retry_after_the_wipe_began_is_refused_up_front() {
        let t = Tree::new("retry");
        t.seed_db();
        delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        let e = crate::wiping::refuse_if_partly_deleted().unwrap_err();
        assert_eq!((e.code, e.message.as_str()), (ErrorCode::Busy, crate::wiping::WIPE_DONE_MESSAGE));
    }

    #[test]
    fn every_unofficial_connector_is_in_each_list_that_names_connectors() {
        for c in moth_core::unofficial::Connector::all() {
            let auth = format!("{}_auth.json", c.id());
            assert!(moth_core::device_settings::connector_off_key(c.id()).is_some(), "{} has no off switch key", c.id());
            assert!(crate::secrets::KEPT_IN_KEYCHAIN.contains(&auth.as_str()), "{auth} is not in KEPT_IN_KEYCHAIN");
            assert!(is_moth_entry(&auth, false), "{auth} is not in is_moth_entry FILES");
        }
    }

    #[test]
    fn the_deals_files_are_moths_to_delete() {
        for name in crate::itad_commands::FILES {
            assert!(is_moth_entry(name, false), "{name} would survive Delete all");
        }
    }

    #[test]
    fn the_files_and_folders_of_the_2026_11_14_features_are_moths_to_delete() {
        for name in ["game_pass_leaving.json", "save_backups.json", "phone_glance.json", "dlc_releases.json"] {
            assert!(is_moth_entry(name, false), "{name} would survive Delete all");
        }
        assert!(is_moth_entry("theme_packs", true), "imported theme packs would survive Delete all");
        assert!(is_moth_entry(crate::licence_upkeep::STATE_FILE, false), "the licence download and renewal state would survive Delete all");
    }

    #[test]
    fn the_files_older_versions_of_moth_wrote_are_moths_to_delete() {
        for name in ["sessions.json", "library.json", "profile.json", "prices.json", "rates.json", "exe_paths.json", "derivation_rules.json", "times.csv"] {
            assert!(is_moth_entry(name, false), "{name} would survive Delete all");
        }
    }

    #[test]
    fn the_steamgriddb_key_is_kept_in_the_keychain_and_is_moths_to_delete() {
        assert!(crate::secrets::KEPT_IN_KEYCHAIN.contains(&crate::sgdb_key::FIELD));
        assert!(is_moth_entry(crate::sgdb_key::FIELD, false));
    }

    #[test]
    fn the_pictures_the_connectors_named_are_moths_to_delete() {
        assert!(is_moth_entry(crate::connector_art::FILE, false));
        assert!(is_moth_entry(crate::game_tags::LUTRIS_FILE, false), "the genres kept from Lutris.net answers");
    }

    #[test]
    fn the_igdb_key_is_kept_in_the_keychain_and_is_moths_to_delete() {
        assert!(crate::secrets::KEPT_IN_KEYCHAIN.contains(&crate::igdb_key::FIELD));
        assert!(is_moth_entry(crate::igdb_key::FIELD, false));
    }

    #[test]
    fn the_itad_key_is_kept_in_the_keychain_and_is_moths_to_delete() {
        assert!(crate::secrets::KEPT_IN_KEYCHAIN.contains(&crate::itad_key::FIELD));
        assert!(is_moth_entry(crate::itad_key::FIELD, false));
    }

    #[test]
    fn the_keyless_steam_connection_marker_is_moths_to_delete() {
        assert!(is_moth_entry("steam_profile", false));
        assert!(!is_moth_entry("steam_profile", true));
        assert!(!is_moth_entry("steam_profile_notes.txt", false));
    }

    struct Tree {
        root: PathBuf,
    }

    const FAKE_KEY: &str = "PLANTEDKEY0123456789abcdefghij";

    impl Tree {
        fn new(name: &str) -> Tree {
            let root = std::env::temp_dir().join(format!("moth-delete-test-{name}-{}", std::process::id()));
            std::fs::remove_dir_all(&root).ok();
            std::fs::create_dir_all(&root).unwrap();
            let root = std::fs::canonicalize(&root).unwrap();
            let data = root.join("install").join("files").join("data");
            std::fs::create_dir_all(data.join("art")).unwrap();
            std::fs::create_dir_all(root.join("decoy")).unwrap();
            std::fs::write(root.join("decoy").join("precious.txt"), "keep me").unwrap();
            std::fs::write(root.join("install").join("files").join("config.json"), r#"{"steam_api_key":"AAAABBBBCCCCDDDDEEEEFFFF00001111","steam_id":"76561198000000000"}"#).unwrap();
            for f in ["gog_auth.json", "epic_auth.json", "moth.sqlite3.pre-v20-1", "moth.sqlite3.bak", "genres.json", "art/1_cover.jpg", "avatar.png", "avatar.png.part", "steam_api_key", "sync_key", "google_token"] {
                std::fs::write(data.join(f), "x").unwrap();
            }
            for store in ["itch", "xbox"] {
                std::fs::write(data.join(format!("{store}_auth.json")), format!(r#"{{"api_key":"{FAKE_KEY}-{store}","user_id":"1","username":"u"}}"#)).unwrap();
            }
            std::fs::write(root.join("install").join("files").join("app.py"), "# unrelated file next to config.json").unwrap();
            Tree { root }
        }
        fn data(&self) -> PathBuf {
            self.root.join("install").join("files").join("data")
        }
        fn repo(&self) -> PathBuf {
            self.root.join("install")
        }
        fn seed_db(&self) {
            let conn = crate::db::open(&self.data().join("moth.sqlite3")).unwrap();
            crate::repo::insert_local_game(&conn, "local:celeste", "Celeste").unwrap();
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.root).ok();
        }
    }

    fn seed_prefix(t: &Tree) {
        let save = t.data().join("prefixes").join("gog_1").join("drive_c").join("users").join("me").join("save.dat");
        std::fs::create_dir_all(save.parent().unwrap()).unwrap();
        std::fs::write(&save, "my save").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/", t.data().join("prefixes").join("gog_1").join("z")).unwrap();
    }

    #[test]
    fn delete_moves_the_proton_prefixes_aside_instead_of_deleting_their_saves() {
        let t = Tree::new("prefixes");
        t.seed_db();
        seed_prefix(&t);
        let result = delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        assert!(std::fs::read_dir(t.data()).unwrap().next().is_none(), "the data folder ends empty");
        let kept = PathBuf::from(result.prefixes_kept.expect("reported"));
        assert!(!kept.starts_with(t.data()));
        assert_eq!(std::fs::read_to_string(kept.join("gog_1/drive_c/users/me/save.dat")).unwrap(), "my save");
        assert!(result.done.message.contains(&kept.display().to_string()) && result.done.message.contains("not deleted"));
    }

    #[test]
    fn a_prefix_that_cannot_be_moved_is_left_untouched_and_the_wipe_spares_it() {
        let t = Tree::new("prefixes-fail");
        t.seed_db();
        seed_prefix(&t);
        let blocker = t.root.join("decoy").join("precious.txt");
        assert!(matches!(keep_prefixes(&t.data(), &blocker.join("kept")), PrefixesKept::Left(_)));
        assert!(t.data().join("prefixes/gog_1/drive_c/users/me/save.dat").is_file());
        let backup = t.root.join("install").join("files").join("moth-backup-x");
        wipe_keeping(&t.data(), &t.repo().join("files").join("config.json"), &backup, &["prefixes"]).unwrap();
        assert!(t.data().join("prefixes/gog_1/drive_c/users/me/save.dat").is_file());
        assert_eq!(std::fs::read_to_string(&blocker).unwrap(), "keep me");
    }

    #[test]
    fn a_copied_prefix_keeps_its_symlinks_as_links() {
        let t = Tree::new("prefixes-copy");
        seed_prefix(&t);
        let dst = t.root.join("decoy").join("copy");
        copy_tree(&t.data().join("prefixes"), &dst).unwrap();
        assert_eq!(std::fs::read_to_string(dst.join("gog_1/drive_c/users/me/save.dat")).unwrap(), "my save");
        #[cfg(unix)]
        assert!(std::fs::symlink_metadata(dst.join("gog_1/z")).unwrap().file_type().is_symlink());
    }

    #[test]
    fn a_wrong_phrase_refuses_before_touching_anything() {
        let t = Tree::new("refuse");
        t.seed_db();
        for bad in ["", "delete", "DELETE ", "yes"] {
            assert_eq!(delete_everything(bad, &t.data(), &t.repo(), || -> Result<(), String> { panic!("must not stop anything") }, || panic!("must not resume")).unwrap_err().message, "Type DELETE to confirm.");
        }
        assert!(t.data().join("moth.sqlite3").is_file() && t.data().join("gog_auth.json").is_file());
        assert!(t.repo().join("files").join("config.json").is_file());
    }

    #[test]
    fn delete_removes_epics_saved_state_and_keeps_it_out_of_the_safety_copy() {
        let t = Tree::new("epic-state");
        t.seed_db();
        let live = crate::db::open(&t.data().join("moth.sqlite3")).unwrap();
        crate::epic_sync::apply(&live, "acct", &crate::epic_sync::TokenChange::Set("SECRETSTATE".into()), chrono::Utc::now()).unwrap();
        drop(live);
        let result = delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        assert!(!t.data().join("moth.sqlite3").exists());
        let copy = Connection::open(&result.backup_db).unwrap();
        assert_eq!(copy.query_row("SELECT count(*) FROM epic_state", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        drop(copy);
        let bytes = std::fs::read(&result.backup_db).unwrap();
        assert!(!bytes.windows(11).any(|w| w == b"SECRETSTATE"));
    }

    #[test]
    fn delete_removes_the_sent_reports_history_and_its_stored_copies() {
        let t = Tree::new("sent-reports");
        t.seed_db();
        let logs = t.repo().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        let history: Vec<_> = (0..moth_core::report_bundle::MAX_HISTORY).map(|i| format!(r#"{{"sent_at":"2026-10-{:02}T08:00:00Z","fingerprint":"f{i}","kind":"crash","summary":"s","automatic":false,"report_id":null,"issue_number":null,"copy":"{{}}"}}"#, i + 1)).collect();
        std::fs::write(logs.join("auto_report.json"), format!(r#"{{"confirmed":true,"history":[{}]}}"#, history.join(","))).unwrap();
        delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        assert!(!logs.join("auto_report.json").exists());
    }

    #[test]
    fn delete_clears_the_other_logs_and_empties_the_live_one() {
        let t = Tree::new("other-logs");
        t.seed_db();
        let logs = t.repo().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        for f in ["moth_2026-10-01.log", "watcher.log", "login.log", "problems.json", "usage.json", "diagnostics.json", "self-check.json", "panic-pending.jsonl", ".auto_report.json.4242.7.tmp", "notes.txt"] {
            std::fs::write(logs.join(f), "x").unwrap();
        }
        std::fs::write(logs.join("moth.log"), "private lines").unwrap();
        delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(&logs).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["moth.log", "notes.txt"]);
        assert_eq!(std::fs::metadata(logs.join("moth.log")).unwrap().len(), 0);
    }

    #[test]
    fn delete_backs_up_a_database_made_by_a_newer_moth() {
        let t = Tree::new("newer-schema");
        t.seed_db();
        {
            let conn = Connection::open(t.data().join("moth.sqlite3")).unwrap();
            conn.pragma_update(None, "user_version", crate::schema::VERSION + 1).unwrap();
        }
        crate::db::forget_ready(&t.data().join("moth.sqlite3"));
        assert!(crate::db::open(&t.data().join("moth.sqlite3")).is_ok());
        assert!(crate::db::is_newer_file(&t.data().join("moth.sqlite3")));
        let result = delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        assert!(!t.data().join("moth.sqlite3").exists());
        let copy = Connection::open(&result.backup_db).unwrap();
        assert_eq!(copy.query_row("SELECT count(*) FROM local_games", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }

    #[test]
    fn a_secret_that_cannot_be_removed_is_named_in_the_result() {
        let t = Tree::new("keychain-left");
        t.seed_db();
        let before = crate::secrets::remove_all(&t.data(), None);
        assert!(before.is_empty());
        let result = delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        assert!(result.keychain_left.is_empty());
        assert!(!result.done.keychain_left_lead.is_empty());
    }

    #[test]
    fn the_keychain_id_file_is_the_last_thing_removed() {
        let t = Tree::new("id-last");
        t.seed_db();
        let id_file = t.data().join(crate::secrets::ID_FILE);
        std::fs::write(&id_file, "id").unwrap();
        let kept = wipe_keeping(&t.data(), &t.repo().join("files").join("config.json"), &t.root.join("backup"), &[crate::secrets::ID_FILE]).unwrap();
        assert!(id_file.is_file(), "the wipe must leave the id file for the keychain removal");
        assert!(kept.left_alone.is_empty());
        remove_id_file(&t.data()).unwrap();
        remove_id_file(&t.data()).unwrap();
        assert!(!id_file.exists());
        let t = Tree::new("id-last-full");
        t.seed_db();
        std::fs::write(t.data().join(crate::secrets::ID_FILE), "id").unwrap();
        let result = delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        assert!(result.keychain_left.is_empty());
        assert!(std::fs::read_dir(t.data()).unwrap().next().is_none());
    }

    #[test]
    fn delete_writes_a_backup_outside_then_removes_exactly_moths_files_and_spares_the_decoy() {
        let t = Tree::new("wipe");
        t.seed_db();
        let result = delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();

        let entries: Vec<_> = std::fs::read_dir(t.data()).unwrap().collect();
        assert!(entries.is_empty(), "data dir should be empty, has {entries:?}");
        assert!(t.data().is_dir());
        assert!(!t.repo().join("files").join("config.json").exists());
        assert_eq!(std::fs::read_to_string(t.root.join("decoy").join("precious.txt")).unwrap(), "keep me");
        assert!(t.repo().join("files").join("app.py").is_file(), "unrelated sibling of config.json must survive");

        let backup_dir = PathBuf::from(&result.backup_dir);
        assert!(!backup_dir.starts_with(t.data()) && backup_dir.parent() == t.data().parent());
        let json = std::fs::read_to_string(&result.backup_json).unwrap();
        assert!(json.contains("Celeste") && backup::parse(&json).is_ok());
        assert!(!json.contains("AAAABBBBCCCCDDDD") && !json.contains("76561198000000000"));
        for entry in std::fs::read_dir(&backup_dir).unwrap().flatten() {
            let bytes = std::fs::read(entry.path()).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(FAKE_KEY), "{:?} holds an itch.io or Xbox key", entry.path());
        }
        let copy = Connection::open(&result.backup_db).unwrap();
        let n: i64 = copy.query_row("SELECT count(*) FROM local_games", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        assert!(result.removed >= 7 && result.restart_needed);
    }

    #[test]
    fn a_held_instance_lock_does_not_block_the_wipe_and_is_not_reported() {
        let t = Tree::new("instance-lock");
        t.seed_db();
        let lock = crate::single_instance::try_acquire(&t.data(), 1).unwrap().unwrap();
        std::fs::write(t.data().join(crate::single_instance::TAKEOVER_NAME), "2 1").unwrap();
        let result = delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        assert!(result.left_alone.is_empty(), "{:?}", result.left_alone);
        assert!(t.data().join(crate::single_instance::LOCK_NAME).exists());
        drop(lock);
    }

    #[test]
    fn the_next_open_creates_an_empty_database_that_starts_onboarding() {
        let t = Tree::new("fresh");
        t.seed_db();
        delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        assert!(crate::db::open(&t.data().join("moth.sqlite3")).is_err(), "nothing recreates the file until restart");
        crate::db::allow_opens(&t.data().join("moth.sqlite3"));
        let conn = crate::db::open(&t.data().join("moth.sqlite3")).unwrap();
        let user = crate::repo::current_user(&conn).unwrap();
        assert!(!crate::repo::load_prefs(&conn, &user).unwrap().onboarding_done);
        assert!(crate::repo::load_local_games(&conn).unwrap().is_empty());
        assert!(crate::repo::load_sessions(&conn).unwrap().is_empty());
    }

    #[test]
    fn a_symlink_inside_the_data_folder_is_removed_not_followed() {
        #[cfg(unix)]
        {
            let t = Tree::new("symlink");
            t.seed_db();
            std::os::unix::fs::symlink(t.root.join("decoy"), t.data().join("art").join("link")).unwrap();
            std::os::unix::fs::symlink(t.root.join("decoy").join("precious.txt"), t.data().join("file-link")).unwrap();
            delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
            assert_eq!(std::fs::read_to_string(t.root.join("decoy").join("precious.txt")).unwrap(), "keep me");
        }
    }

    #[test]
    fn unsafe_roots_and_overlapping_backups_are_refused() {
        let t = Tree::new("roots");
        let cfg = paths::config_path(&t.repo());
        assert!(wipe(Path::new("/"), &cfg, &t.root.join("b")).is_err());
        assert!(wipe(Path::new("/home"), &cfg, &t.root.join("b")).is_err());
        assert!(wipe(Path::new("relative/data"), &cfg, &t.root.join("b")).is_err());
        assert!(wipe(&t.data().join("..").join("data"), &cfg, &t.root.join("b")).is_err());
        assert!(wipe(&t.data(), &t.root.join("decoy").join("precious.txt"), &t.root.join("b")).is_err());
        assert!(wipe(&t.data(), &cfg, &t.data().join("backup")).is_err());
        assert!(wipe(&t.data(), &cfg, &t.root.join("b")).is_err(), "no database in the folder, so it is not Moth's");
        assert!(t.data().join("gog_auth.json").is_file());
        assert!(t.root.join("decoy").join("precious.txt").is_file());
    }

    #[test]
    fn the_dev_style_data_folder_with_parent_dir_parts_is_deleted_once_normalised() {
        let t = Tree::new("dev");
        t.seed_db();
        std::fs::create_dir_all(t.repo().join("src-tauri")).unwrap();
        let sep = std::path::MAIN_SEPARATOR;
        let plain = t.repo().display().to_string();
        let dev_root = PathBuf::from(format!("{}{sep}src-tauri{sep}..", plain.trim_start_matches(r"\\?\")));
        let raw = dev_root.join("files").join("data");
        assert!(delete_everything("DELETE", &raw, &dev_root, || Ok(()), || {}).is_err(), "a path that still has .. is refused");
        let (root, data) = paths::normalise_app_dirs(&dev_root);
        let result = delete_everything("DELETE", &data, &root, || Ok(()), || {}).unwrap();
        assert!(result.removed >= 7);
        assert!(!root.join("files").join("config.json").exists());
    }

    #[test]
    #[cfg(unix)]
    fn a_symlinked_data_folder_is_refused_and_its_target_untouched() {
        let t = Tree::new("linkroot");
        let real = t.root.join("decoy").join("realdata");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(real.join("moth.sqlite3"), "x").unwrap();
        std::fs::write(real.join("important.docx"), "keep").unwrap();
        let link = t.root.join("install").join("files").join("linked");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let err = delete_everything("DELETE", &link, &t.repo(), || Ok(()), || {}).unwrap_err();
        let err = raw(&err);
        assert!(err.contains("symbolic link"), "{err}");
        assert!(real.join("important.docx").is_file() && real.join("moth.sqlite3").is_file());
    }

    #[test]
    #[cfg(unix)]
    fn a_data_folder_behind_a_symlinked_parent_is_wiped() {
        let t = Tree::new("linkparent");
        t.seed_db();
        let alias = t.root.join("alias");
        std::os::unix::fs::symlink(t.root.join("install"), &alias).unwrap();
        let data = alias.join("files").join("data");
        let out = delete_everything("DELETE", &data, &alias, || Ok(()), || {}).unwrap();
        assert!(out.removed > 0);
        assert!(!t.data().join("moth.sqlite3").exists());
    }

    #[test]
    fn files_that_are_not_moths_are_left_alone_and_reported() {
        let t = Tree::new("unknown");
        t.seed_db();
        std::fs::write(t.data().join("thesis.docx"), "mine").unwrap();
        std::fs::create_dir_all(t.data().join("photos")).unwrap();
        std::fs::write(t.data().join("photos").join("a.jpg"), "mine").unwrap();
        std::fs::create_dir_all(t.data().join("events")).unwrap();
        std::fs::write(t.data().join("events").join("2026-10.jsonl"), "{}").unwrap();
        std::fs::write(t.data().join("removed-features-export-2026-1.json"), "{}").unwrap();
        let result = delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        assert_eq!(result.left_alone, vec!["photos".to_string(), "thesis.docx".to_string()]);
        assert!(t.data().join("thesis.docx").is_file() && t.data().join("photos").join("a.jpg").is_file());
        assert!(!t.data().join("events").exists() && !t.data().join("removed-features-export-2026-1.json").exists() && !t.data().join("moth.sqlite3").exists());
    }

    #[test]
    fn the_background_is_stopped_before_the_backup_and_resumed_if_the_backup_fails() {
        let t = Tree::new("order");
        t.seed_db();
        let backups = |t: &Tree| std::fs::read_dir(t.data().parent().unwrap()).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().starts_with("moth-backup-")).count();
        let seen = std::cell::Cell::new(usize::MAX);
        delete_everything("DELETE", &t.data(), &t.repo(), || { seen.set(backups(&t)); Ok(()) }, || panic!("backup succeeds")).unwrap();
        assert_eq!(seen.get(), 0, "stopped before the safety backup existed");
        assert_eq!(backups(&t), 1);

        let t = Tree::new("order-fail");
        t.seed_db();
        std::fs::write(t.data().join("moth.sqlite3"), "not a database at all").unwrap();
        let (stopped, resumed) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
        let err = delete_everything("DELETE", &t.data(), &t.repo(), || { stopped.set(true); Ok(()) }, || resumed.set(true)).unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        let page = serde_json::to_string(&err).unwrap();
        assert!(page.contains("Nothing was deleted. The safety backup failed") && !page.contains("not a database"), "{page}");
        assert!(raw(&err).contains("not a database") || err.detail.is_some(), "the raw error stays in the log detail");
        assert!(stopped.get() && resumed.get());
        assert!(t.data().join("gog_auth.json").is_file());
    }

    #[test]
    fn a_background_that_will_not_settle_stops_the_delete_before_anything_changes() {
        let t = Tree::new("busy");
        t.seed_db();
        let err = delete_everything("DELETE", &t.data(), &t.repo(), || Err("still busy".to_string()), || panic!("nothing was stopped, so nothing resumes")).unwrap_err();
        assert_eq!(raw(&err), "still busy");
        assert!(t.data().join("moth.sqlite3").is_file() && t.data().join("gog_auth.json").is_file());
        assert_eq!(std::fs::read_dir(t.data().parent().unwrap()).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().starts_with("moth-backup-")).count(), 0, "no half state: no backup either");
    }

    #[test]
    fn delete_all_is_not_stalled_by_a_pass_that_visits_several_peers() {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        use std::sync::Arc;
        use std::time::Duration;
        let t = Tree::new("peers");
        t.seed_db();
        let tasks = crate::tasks::Tasks::new(crate::wiping::Wiping::default());
        let (inside, visited) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let (i, v) = (inside.clone(), visited.clone());
        tasks.spawn_loop("peers_pass", Duration::ZERO, Duration::from_millis(10), move |work| {
            let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
            for _ in 0..2 {
                if work.cancelled() {
                    break;
                }
                let _pass = crate::device_sync::begin(&conn).unwrap();
                i.store(true, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(150));
                v.fetch_add(1, Ordering::SeqCst);
            }
        });
        while !inside.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let held = std::cell::RefCell::new(None);
        let started = std::time::Instant::now();
        let result = delete_everything(
            "DELETE",
            &t.data(),
            &t.repo(),
            || {
                *held.borrow_mut() = Some(tasks.pause(crate::tasks::Scope::Everything, Duration::from_secs(3)).map_err(|e| e.0.join(","))?);
                Ok(())
            },
            || panic!("the backup succeeds"),
        );
        assert!(result.is_ok(), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(2), "the delete did not wait for the second peer");
        assert_eq!(visited.load(Ordering::SeqCst), 1, "the pass stopped between peers once the delete asked");
        held.borrow_mut().take().unwrap().keep();
        assert!(tasks.shutdown(Duration::from_secs(2)).stuck.is_empty());
    }

    #[test]
    fn delete_all_waits_for_a_pass_in_flight_and_no_loop_runs_again_afterwards() {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        use std::sync::Arc;
        use std::time::Duration;
        let t = Tree::new("waits");
        t.seed_db();
        let tasks = crate::tasks::Tasks::new(crate::wiping::Wiping::default());
        let (inside, finished, passes) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let (i, f, p) = (inside.clone(), finished.clone(), passes.clone());
        tasks.spawn_loop("slow_pass", Duration::ZERO, Duration::from_millis(10), move |_| {
            i.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(100));
            p.fetch_add(1, Ordering::SeqCst);
            f.store(true, Ordering::SeqCst);
        });
        while !inside.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let held = std::cell::RefCell::new(None);
        let seen_finished = std::cell::Cell::new(false);
        let result = delete_everything(
            "DELETE",
            &t.data(),
            &t.repo(),
            || {
                *held.borrow_mut() = Some(tasks.pause(crate::tasks::Scope::Everything, Duration::from_secs(5)).map_err(|e| e.0.join(","))?);
                seen_finished.set(finished.load(Ordering::SeqCst));
                Ok(())
            },
            || panic!("the backup succeeds"),
        )
        .unwrap();
        assert!(seen_finished.get(), "the delete began only after the pass in flight ended");
        assert!(result.removed > 0 && !t.data().join("moth.sqlite3").exists());
        held.borrow_mut().take().unwrap().keep();
        let after = passes.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(passes.load(Ordering::SeqCst), after, "the loop stays quiet after the wipe");
        assert!(tasks.shutdown(Duration::from_secs(2)).stuck.is_empty());
    }

    #[test]
    #[cfg(unix)]
    fn the_safety_backup_is_private_to_the_owner() {
        use std::os::unix::fs::PermissionsExt;
        let t = Tree::new("mode");
        t.seed_db();
        let result = delete_everything("DELETE", &t.data(), &t.repo(), || Ok(()), || {}).unwrap();
        let mode = |p: &str| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&result.backup_dir), mode(&result.backup_json), mode(&result.backup_db)), (0o700, 0o600, 0o600));
    }

    #[test]
    fn a_failed_backup_deletes_nothing() {
        let t = Tree::new("nobackup");
        t.seed_db();
        let conn = Connection::open(t.data().join("moth.sqlite3")).unwrap();
        let existing = t.root.join("install").join("files").join("taken");
        std::fs::create_dir_all(&existing).unwrap();
        assert!(write_safety_backup(&conn, &existing, "t").is_err());
        assert!(t.data().join("gog_auth.json").is_file());
    }

    #[test]
    fn the_phones_share_and_update_caches_are_removed_and_other_cache_is_kept() {
        let dir = std::env::temp_dir().join(format!("moth-wipe-cache-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("share")).unwrap();
        std::fs::create_dir_all(dir.join("update")).unwrap();
        std::fs::create_dir_all(dir.join("other")).unwrap();
        std::fs::write(dir.join("share").join("a.png"), b"x").unwrap();
        std::fs::write(dir.join("update").join("moth.apk"), b"x").unwrap();
        assert_eq!(wipe_cache_folders(&dir), 2);
        assert!(!dir.join("share").exists() && !dir.join("update").exists() && dir.join("other").exists());
        assert_eq!(wipe_cache_folders(&dir), 0);
        std::fs::remove_dir_all(&dir).ok();
    }
}
