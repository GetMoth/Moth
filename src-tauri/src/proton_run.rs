//! Windows games on Linux (Phase 14c): finds `umu-run`, GameMode and the Proton builds on this
//! computer, keeps one prefix per game under `<data>/prefixes/`, looks up the game's umu id once,
//! and answers the support check. The command itself is `moth_core::proton::command`; starting it
//! is `launcher::start`. See src-tauri/README.md "Windows games on Linux".

use crate::ipc::IpcResult;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use moth_core::launch_plan::LaunchConfig;
use moth_core::proton::{self, Diagnosis, DiagnosisIn, ProtonChoice, ProtonRun, ProtonStatus, UmuHelp};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::commands::AppState;
use crate::undo::{UndoEntry, UndoStore};

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// A program on `PATH`, or in `~/.local/bin` (where umu-launcher's user install puts it).
pub fn find_program(name: &str) -> Option<PathBuf> {
    if crate::flatpak::sandboxed() {
        return crate::flatpak::host_program(name);
    }
    find_in(&std::env::var_os("PATH").unwrap_or_default(), home().map(|h| h.join(".local/bin")), name)
}

/// An empty or relative `PATH` entry means the current directory to a shell; here it is skipped, so a
/// program planted in whatever folder Moth was started from is never found.
fn find_in(path: &std::ffi::OsStr, extra: Option<PathBuf>, name: &str) -> Option<PathBuf> {
    search_dirs(path, extra).into_iter().map(|dir| dir.join(name)).find(|p| is_runnable(p))
}

fn search_dirs(path: &std::ffi::OsStr, extra: Option<PathBuf>) -> Vec<PathBuf> {
    std::env::split_paths(path).chain(extra).filter(|dir| dir.is_absolute()).collect()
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

pub fn umu() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    find_program("umu-run")
}

pub fn gamemode() -> Option<PathBuf> {
    find_program("gamemoderun")
}

/// Where Proton builds live: Steam's `compatibilitytools.d` (GE-Proton and the like, native, Flatpak
/// and Snap Steam, and the system-wide folder) and Steam's own Proton in `steamapps/common`.
const HOST_PROTON_ROOT: &str = "/usr/share/steam/compatibilitytools.d";

fn proton_roots(home: Option<&Path>) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = vec![PathBuf::from(HOST_PROTON_ROOT)];
    if let Some(h) = home {
        for steam in [".steam/steam", ".steam/root", ".local/share/Steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam", "snap/steam/common/.local/share/Steam"] {
            roots.push(h.join(steam).join("compatibilitytools.d"));
            roots.push(h.join(steam).join("steamapps/common"));
        }
    }
    roots
}

/// Every Proton build found, each once, by name.
pub fn protons() -> Vec<ProtonChoice> {
    let mut out = protons_in(proton_roots(home().as_deref()));
    if crate::flatpak::sandboxed() {
        let root = Path::new(HOST_PROTON_ROOT);
        for name in crate::flatpak::host_list(root) {
            let path = root.join(&name);
            if proton::looks_like_proton(&name) && !out.iter().any(|c| c.name == name) && crate::flatpak::host_resolve("-f", &path.join("proton")).is_some() {
                out.push(ProtonChoice { name, path: path.to_string_lossy().into_owned() });
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
    }
    out
}

fn protons_in(roots: Vec<PathBuf>) -> Vec<ProtonChoice> {
    let mut seen = HashSet::new();
    let mut out: Vec<ProtonChoice> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if !proton::looks_like_proton(&name) || !path.join("proton").is_file() {
                continue;
            }
            let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if seen.insert(real) {
                out.push(ProtonChoice { name, path: path.to_string_lossy().into_owned() });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The game's own prefix folder: `<data>/prefixes/<appid, file-safe>`.
pub fn prefix_for(data_dir: &Path, appid: &str) -> PathBuf {
    let safe: String = appid.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    data_dir.join("prefixes").join(safe)
}

/// How long "the database has none" is believed before it is asked again.
const NO_MATCH_FOR: chrono::Duration = chrono::Duration::days(7);

/// The kept answer: a real umu id for good; umu's default only while fresh, so a lookup that came back
/// empty by mistake or a game added to the database later gets another try. Anything that isn't an
/// umu id is ignored.
fn cached_game_id(conn: &Connection, appid: &str, now: chrono::DateTime<chrono::Utc>) -> rusqlite::Result<Option<String>> {
    let row: Option<(String, String)> = conn.query_row("SELECT umu_id, looked_up_at FROM umu_ids WHERE appid = ?1", [appid], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    Ok(row.and_then(|(id, at)| {
        if !id.starts_with("umu-") || id.len() >= 64 {
            return None;
        }
        let fresh = chrono::DateTime::parse_from_rfc3339(&at).is_ok_and(|t| now - t.with_timezone(&chrono::Utc) < NO_MATCH_FOR);
        (id != proton::DEFAULT_GAMEID || fresh).then_some(id)
    }))
}

fn lookup(url: &str) -> Option<Option<String>> {
    let client = reqwest::blocking::Client::builder().user_agent(crate::fetch::USER_AGENT).timeout(Duration::from_secs(4)).build().ok()?;
    let resp = client.get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = crate::bounded::text(resp, crate::bounded::ANSWER).ok()?;
    Some(proton::parse_lookup(&text))
}

/// Games whose lookup failed, and when: not asked again for `MISS_FOR`, so a start offline or on a
/// captive network doesn't wait for the network every time.
#[derive(Default)]
pub struct LookupMisses(std::sync::Mutex<std::collections::HashMap<String, chrono::DateTime<chrono::Utc>>>);

const MISS_FOR: chrono::Duration = chrono::Duration::minutes(10);

impl LookupMisses {
    fn recent(&self, appid: &str, now: chrono::DateTime<chrono::Utc>) -> bool {
        let misses = self.0.lock().unwrap_or_else(|e| e.into_inner());
        misses.get(appid).is_some_and(|at| now - *at < MISS_FOR)
    }

    fn note(&self, appid: &str, now: chrono::DateTime<chrono::Utc>) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(appid.to_string(), now);
    }
}

static MISSES: std::sync::LazyLock<LookupMisses> = std::sync::LazyLock::new(LookupMisses::default);

/// The game's umu id: the umu database's answer for its store and id, looked up once and kept;
/// umu's default when the database has none. A failed lookup (offline) isn't kept, but isn't
/// repeated for ten minutes either.
pub fn game_id(conn: &Connection, appid: &str) -> String {
    game_id_with(conn, appid, chrono::Utc::now(), &MISSES, &lookup)
}

fn game_id_with(conn: &Connection, appid: &str, now: chrono::DateTime<chrono::Utc>, misses: &LookupMisses, fetch: &dyn Fn(&str) -> Option<Option<String>>) -> String {
    if let Ok(Some(id)) = cached_game_id(conn, appid, now) {
        return id;
    }
    let Some(url) = proton::lookup_url(appid) else { return proton::DEFAULT_GAMEID.to_string() };
    if misses.recent(appid, now) {
        return proton::DEFAULT_GAMEID.to_string();
    }
    match fetch(&url) {
        Some(found) => {
            let id = found.unwrap_or_else(|| proton::DEFAULT_GAMEID.to_string());
            let _ = conn.execute(
                "INSERT INTO umu_ids (appid, umu_id, looked_up_at) VALUES (?1, ?2, ?3) ON CONFLICT(appid) DO UPDATE SET umu_id = excluded.umu_id, looked_up_at = excluded.looked_up_at",
                params![appid, id, now.to_rfc3339()],
            );
            id
        }
        None => {
            misses.note(appid, now);
            proton::DEFAULT_GAMEID.to_string()
        }
    }
}

/// Everything a Proton start of this game needs, or `None` without umu-run. `proton` overrides the
/// game's saved choice (the "Try another Proton" fix).
pub fn run_for(conn: &Connection, data_dir: &Path, appid: &str, config: Option<&LaunchConfig>, proton: Option<String>) -> Option<ProtonRun> {
    let umu = umu()?;
    let prefix = prefix_for(data_dir, appid);
    let _ = std::fs::create_dir_all(&prefix);
    Some(ProtonRun {
        umu: umu.to_string_lossy().into_owned(),
        gamemode: gamemode().map(|g| g.to_string_lossy().into_owned()),
        prefix: prefix.to_string_lossy().into_owned(),
        game_id: game_id(conn, appid),
        store: proton::umu_store(appid).to_string(),
        proton: proton.or_else(|| config.and_then(|c| c.proton.clone())),
        env: config.map(|c| c.env.clone()).unwrap_or_default(),
    })
}

fn os_release() -> String {
    std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).unwrap_or_default()
}

/// `umu-run --version`, waited for at most a few seconds; a run that takes longer is killed and reaped.
fn umu_version(umu: &Path) -> Option<String> {
    let mut cmd = std::process::Command::new(umu);
    crate::outer_env::restore(&mut cmd);
    cmd.arg("--version");
    let mut cmd = if crate::flatpak::sandboxed() { crate::flatpak::host_command(&cmd) } else { cmd };
    let mut child = cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    let line = out.lines().next()?.trim();
    let version = line.split_whitespace().find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()))?;
    Some(version.to_string())
}

fn vulkan_drivers() -> u32 {
    ["/usr/share/vulkan/icd.d", "/etc/vulkan/icd.d", "/run/opengl-driver/share/vulkan/icd.d"]
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|e| e.flatten())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
        .count() as u32
}

/// Free space on the disk that holds `path`: the mount point that is its longest prefix.
pub(crate) fn free_bytes(path: &Path) -> Option<u64> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks.list().iter().filter(|d| path.starts_with(d.mount_point())).max_by_key(|d| d.mount_point().as_os_str().len()).map(|d| d.available_space())
}

pub fn diagnosis(lang: moth_core::i18n::Lang, data_dir: &Path) -> Diagnosis {
    let umu = umu();
    let input = DiagnosisIn { umu: umu.as_deref().and_then(umu_version), umu_found: umu.is_some(), vulkan_drivers: vulkan_drivers(), free_bytes: free_bytes(data_dir), gamemode: gamemode().is_some() };
    proton::diagnosis(lang, &input, &os_release())
}

/// The Tracking status line; `None` off Linux, where nothing about Proton shows.
#[tauri::command(async)]
pub fn get_proton_status(state: State<AppState>) -> Option<ProtonStatus> {
    cfg!(target_os = "linux").then(|| proton::status(crate::change_cover::lang_of(&state), umu().is_some()))
}

#[tauri::command(async)]
pub fn get_windows_support(state: State<AppState>) -> Diagnosis {
    diagnosis(crate::change_cover::lang_of(&state), &state.data_dir)
}

#[tauri::command(async)]
pub fn get_umu_help(state: State<AppState>) -> UmuHelp {
    umu_help_in(crate::change_cover::lang_of(&state))
}

pub fn umu_help_in(lang: moth_core::i18n::Lang) -> UmuHelp {
    proton::umu_help(lang, &os_release())
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FreshStart {
    pub toast: String,
    pub undo: Option<String>,
}

/// "New": the game's prefix is moved aside to `<prefix>.old-<date>`, never deleted, so saves
/// stay recoverable; the next start makes a new one.
pub fn move_aside(data_dir: &Path, appid: &str, stamp: &str) -> Result<Option<(PathBuf, PathBuf)>, String> {
    let prefix = prefix_for(data_dir, appid);
    if !prefix.is_dir() {
        return Ok(None);
    }
    let mut aside = prefix.with_file_name(format!("{}.old-{stamp}", prefix.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    let mut n = 2;
    while aside.exists() {
        aside = prefix.with_file_name(format!("{}.old-{stamp}-{n}", prefix.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        n += 1;
    }
    std::fs::rename(&prefix, &aside).map_err(|e| {
        log::warn!("proton: could not move the prefix aside reason={}", moth_core::diag_log::value(&e.to_string()));
        moth_core::i18n::i18n_key("Moth couldn't move the game's Proton files aside.").to_string()
    })?;
    Ok(Some((prefix, aside)))
}

/// "Put the old one back": the fresh prefix is moved aside in turn (it may hold new saves), then
/// the old one returns. Refused while a game Moth started is using the prefix.
pub fn put_back(prefix: &Path, aside: &Path) -> anyhow::Result<()> {
    if crate::launcher::prefix_in_use(prefix) {
        anyhow::bail!("This game is running. Close it first, then put the old Proton files back.");
    }
    if !aside.is_dir() {
        anyhow::bail!("the old Proton files are no longer at {}", aside.display());
    }
    if prefix.exists() {
        let fresh = prefix.with_file_name(format!("{}.fresh-{}", prefix.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), chrono::Local::now().format("%Y%m%d-%H%M%S")));
        std::fs::rename(prefix, fresh)?;
    }
    std::fs::rename(aside, prefix)?;
    Ok(())
}

/// Moth started this game and still follows it, or a session of it is recording.
pub fn game_in_use(conn: &Connection, appid: &str) -> bool {
    crate::launcher::started_appids().contains_key(appid) || crate::live::read_state(conn).is_ok_and(|s| s.live.is_some_and(|l| l.appid == appid || l.followed() == appid))
}

#[tauri::command]
pub async fn start_fresh(app: tauri::AppHandle, appid: String) -> IpcResult<FreshStart> {
    let lang = crate::steam_login_window::app_lang(&app);
    crate::writer::run(&app, "start_fresh", move |app| start_fresh_now(app.clone(), appid)).await.map_err(|e| e.translated(lang))
}

pub fn start_fresh_now(app: AppHandle, appid: String) -> Result<FreshStart, String> {
    let state = app.state::<AppState>();
    crate::commands::ensure_game_known(&state.open()?, &appid)?;
    if game_in_use(&state.open()?, &appid) {
        return Err(moth_core::i18n::i18n_key("This game is running. Close it first, then start fresh.").into());
    }
    let stamp = chrono::Local::now().format("%Y-%m-%d").to_string();
    match move_aside(&state.data_dir, &appid, &stamp)? {
        Some((prefix, aside)) => {
            let undo = app.state::<UndoStore>().push(UndoEntry::Prefix { prefix, aside });
            Ok(FreshStart { toast: moth_core::i18n::tr(crate::steam_login_window::app_lang(&app), "Moth set this game's Proton files aside and starts it with new ones."), undo: Some(undo) })
        }
        None => Ok(FreshStart { toast: moth_core::i18n::tr(crate::steam_login_window::app_lang(&app), "This game has no Proton files yet; it starts fresh anyway."), undo: None }),
    }
}

/// "Get umu-launcher" on a distribution with no package Moth knows: its releases page.
#[tauri::command(async)]
pub fn open_umu_page() -> IpcResult<()> {
    Ok(crate::outer_env::open_url(proton::UMU_RELEASES)?)
}

/// "See what others did": the game's ProtonDB page, for a Steam id (digits only).
#[tauri::command(async)]
pub fn open_protondb(steam_id: String) -> IpcResult<()> {
    if steam_id.is_empty() || steam_id.len() > 12 || !steam_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("No ProtonDB page for this game.".into());
    }
    Ok(crate::outer_env::open_url(&format!("https://www.protondb.com/app/{steam_id}"))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-proton-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn protons_under_snap_steam_are_offered_like_native_and_flatpak_ones() {
        let home = temp("snap");
        let proton = |steam: &str, name: &str| {
            let dir = home.join(steam).join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("proton"), b"#!/usr/bin/env python3\n").unwrap();
        };
        proton("snap/steam/common/.local/share/Steam/compatibilitytools.d", "GE-Proton9-20");
        proton("snap/steam/common/.local/share/Steam/steamapps/common", "Proton 9.0 (Beta)");
        proton(".var/app/com.valvesoftware.Steam/.local/share/Steam/compatibilitytools.d", "GE-Proton8-32");
        proton(".local/share/Steam/steamapps/common", "Proton - Experimental");
        let mine: Vec<(String, String)> = protons_in(proton_roots(Some(&home)))
            .into_iter()
            .filter(|p| p.path.starts_with(&*home.to_string_lossy()))
            .map(|p| (p.name, p.path.trim_start_matches(&*home.to_string_lossy()).replace('\\', "/")))
            .collect();
        assert_eq!(
            mine,
            [
                ("GE-Proton8-32".to_string(), "/.var/app/com.valvesoftware.Steam/.local/share/Steam/compatibilitytools.d/GE-Proton8-32".to_string()),
                ("GE-Proton9-20".to_string(), "/snap/steam/common/.local/share/Steam/compatibilitytools.d/GE-Proton9-20".to_string()),
                ("Proton - Experimental".to_string(), "/.local/share/Steam/steamapps/common/Proton - Experimental".to_string()),
                ("Proton 9.0 (Beta)".to_string(), "/snap/steam/common/.local/share/Steam/steamapps/common/Proton 9.0 (Beta)".to_string()),
            ]
        );
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn a_lookup_answer_over_2_mb_is_a_failed_lookup_not_an_answer() {
        let stub = crate::stub_http::serve_raw(|_| crate::stub_http::Answer::bytes(vec![b' '; crate::bounded::ANSWER as usize + 1], "application/json"));
        assert_eq!(lookup(&format!("{}/lookup", stub.base)), None);
    }

    #[cfg(unix)]
    #[test]
    fn an_empty_or_relative_path_entry_is_not_the_current_directory() {
        let path = std::env::join_paths(["", ".", "bin", "/usr/bin"]).unwrap();
        assert_eq!(search_dirs(&path, Some(PathBuf::from("/h/.local/bin"))), [PathBuf::from("/usr/bin"), PathBuf::from("/h/.local/bin")]);
        assert_eq!(search_dirs(std::ffi::OsStr::new(""), None), Vec::<PathBuf>::new());
    }

    #[cfg(unix)]
    #[test]
    fn a_runnable_program_is_found_in_an_absolute_entry() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("find");
        let tool = dir.join("umu-run");
        std::fs::write(&tool, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::join_paths(["".into(), dir.clone()]).unwrap();
        assert_eq!(find_in(&path, None, "umu-run"), Some(tool));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn umu_default_is_believed_for_a_week_and_only_real_ids_are_kept_for_good() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let t0 = chrono::Utc::now();
        let put = |id: &str, at: chrono::DateTime<chrono::Utc>| {
            conn.execute("INSERT OR REPLACE INTO umu_ids (appid, umu_id, looked_up_at) VALUES ('gog:1', ?1, ?2)", params![id, at.to_rfc3339()]).unwrap();
        };
        put(proton::DEFAULT_GAMEID, t0);
        assert_eq!(cached_game_id(&conn, "gog:1", t0 + chrono::Duration::days(6)).unwrap().as_deref(), Some(proton::DEFAULT_GAMEID));
        assert_eq!(cached_game_id(&conn, "gog:1", t0 + chrono::Duration::days(8)).unwrap(), None, "asked again after a week");
        put("umu-123", t0);
        assert_eq!(cached_game_id(&conn, "gog:1", t0 + chrono::Duration::days(400)).unwrap().as_deref(), Some("umu-123"));
        put("garbage; rm -rf", t0);
        assert_eq!(cached_game_id(&conn, "gog:1", t0).unwrap(), None, "not an umu id");
    }

    #[test]
    fn a_game_moth_follows_is_in_use_and_its_prefix_is_not_moved() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        assert!(!game_in_use(&conn, "local:never-started"));
    }

    #[test]
    fn a_session_swapped_to_another_game_still_holds_the_one_whose_process_it_follows() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let tag = uuid::Uuid::new_v4().simple().to_string();
        let (a, b, c) = (format!("local:swap-a-{tag}"), format!("local:swap-b-{tag}"), format!("local:swap-c-{tag}"));
        crate::live::with_state(&conn, |s| {
            s.start_launched(&a, chrono::Utc::now(), "s1".into());
            if let Some(l) = s.live.as_mut() {
                l.appid = b.clone();
                l.process_key = Some(a.clone());
            }
        })
        .unwrap();
        assert!(game_in_use(&conn, &a) && game_in_use(&conn, &b) && !game_in_use(&conn, &c));
    }

    #[test]
    fn a_failed_umu_lookup_is_not_repeated_for_ten_minutes_and_a_found_one_is_kept() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let misses = LookupMisses::default();
        let calls = std::cell::Cell::new(0);
        let offline = |_: &str| {
            calls.set(calls.get() + 1);
            None
        };
        let t0 = chrono::Utc::now();
        assert_eq!(game_id_with(&conn, "gog:1207658930", t0, &misses, &offline), proton::DEFAULT_GAMEID);
        assert_eq!(game_id_with(&conn, "gog:1207658930", t0 + chrono::Duration::minutes(9), &misses, &offline), proton::DEFAULT_GAMEID);
        assert_eq!(calls.get(), 1, "no second request inside the window");
        let online = |_: &str| {
            calls.set(calls.get() + 1);
            Some(Some("umu-123".to_string()))
        };
        assert_eq!(game_id_with(&conn, "gog:1207658930", t0 + chrono::Duration::minutes(11), &misses, &online), "umu-123");
        assert_eq!(calls.get(), 2, "asked again after the window");
        assert_eq!(game_id_with(&conn, "gog:1207658930", t0 + chrono::Duration::minutes(12), &misses, &offline), "umu-123");
        assert_eq!(calls.get(), 2, "a found id is kept");
    }

    #[test]
    fn each_game_has_its_own_file_safe_prefix() {
        let d = Path::new("/data");
        assert_eq!(prefix_for(d, "local:hades"), Path::new("/data/prefixes/local_hades"));
        assert_eq!(prefix_for(d, "gog:../x"), Path::new("/data/prefixes/gog____x"));
    }

    #[test]
    fn start_fresh_moves_the_prefix_aside_and_undo_puts_it_back() {
        let data = temp("fresh");
        let prefix = prefix_for(&data, "local:hades");
        std::fs::create_dir_all(prefix.join("drive_c/users")).unwrap();
        std::fs::write(prefix.join("drive_c/users/save.dat"), b"save").unwrap();
        let (from, aside) = move_aside(&data, "local:hades", "2026-10-16").unwrap().unwrap();
        assert_eq!(from, prefix);
        assert!(!prefix.exists() && aside.join("drive_c/users/save.dat").is_file(), "the save is kept aside");
        assert!(aside.to_string_lossy().ends_with("local_hades.old-2026-10-16"));
        std::fs::create_dir_all(prefix.join("drive_c")).unwrap();
        put_back(&prefix, &aside).unwrap();
        assert!(prefix.join("drive_c/users/save.dat").is_file());
        let fresh: Vec<_> = std::fs::read_dir(prefix.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains(".fresh-")).collect();
        assert_eq!(fresh.len(), 1, "the fresh prefix is kept, not deleted");
        assert!(move_aside(&data, "local:never", "x").unwrap().is_none());
        std::fs::remove_dir_all(data).ok();
    }

    #[test]
    fn putting_the_old_files_back_is_refused_while_the_game_runs_in_that_prefix() {
        let data = temp("fresh-busy");
        let prefix = prefix_for(&data, "local:busy");
        std::fs::create_dir_all(prefix.join("drive_c")).unwrap();
        let (_, aside) = move_aside(&data, "local:busy", "2026-10-16").unwrap().unwrap();
        std::fs::create_dir_all(prefix.join("drive_c")).unwrap();
        crate::launcher::test_support::pretend_started("local:busy", &prefix.to_string_lossy());
        let err = put_back(&prefix, &aside).unwrap_err();
        crate::launcher::test_support::forget_prefix(&prefix.to_string_lossy());
        assert!(err.to_string().contains("running") && aside.is_dir() && prefix.is_dir(), "nothing moved");
        put_back(&prefix, &aside).unwrap();
        std::fs::remove_dir_all(data).ok();
    }

    #[test]
    fn a_game_with_no_store_uses_umus_default_without_asking_anyone() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        assert_eq!(game_id(&conn, "local:celeste"), proton::DEFAULT_GAMEID);
        conn.execute("INSERT INTO umu_ids (appid, umu_id, looked_up_at) VALUES ('gog:1', 'umu-1145360', 'x')", []).unwrap();
        assert_eq!(game_id(&conn, "gog:1"), "umu-1145360", "a looked-up id is kept");
    }
}
