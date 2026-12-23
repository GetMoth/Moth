//! Emulated games (Phase 14e): the person's game folders per system, the emulators found on this
//! computer, starting a game in one, and libretro box art. The words and presets are
//! `moth_core::emulation`'s; this reads folders, finds programs and keeps the tables. See
//! src-tauri/README.md "Emulated games".

use crate::ipc::IpcResult;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use moth_core::emulation::{self, Emulator, EmulationView, FolderIn, System, SystemIn};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::AppState;
use crate::repo;

/// How deep and how wide a folder scan looks: enough for `Disc sets/Game/Game (Disc 1).cue`,
/// bounded for a huge collection.
const SCAN_DEPTH: usize = 3;
pub const SCAN_FILES: usize = 100_000;

/// How an emulator is run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Run {
    Program(PathBuf),
    /// `flatpak run <id>`.
    Flatpak { flatpak: PathBuf, id: &'static str },
}

impl Run {
    /// The program and the arguments that come before the emulator's own.
    pub fn command(&self) -> (String, Vec<String>) {
        match self {
            Run::Program(p) => (p.to_string_lossy().into_owned(), vec![]),
            Run::Flatpak { flatpak, id } => (flatpak.to_string_lossy().into_owned(), vec!["run".into(), (*id).to_string()]),
        }
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).filter(|h| !h.is_empty()).map(PathBuf::from)
}

fn flatpak_installed(id: &str) -> bool {
    let user = home().map(|h| h.join(".local/share/flatpak/app").join(id));
    [Some(PathBuf::from("/var/lib/flatpak/app").join(id)), user].into_iter().flatten().any(|p| crate::flatpak::is_dir(&p))
}

/// Where this emulator is: on PATH, at its Windows installer's default place, or as a Flatpak.
pub fn find(emulator: Emulator) -> Option<Run> {
    if let Some(p) = emulator.programs().iter().find_map(|name| crate::proton_run::find_program(name)) {
        return Some(Run::Program(p));
    }
    if cfg!(windows) {
        if let Some(p) = emulator.windows_paths().iter().map(PathBuf::from).find(|p| p.is_file()) {
            return Some(Run::Program(p));
        }
    }
    if cfg!(target_os = "linux") && flatpak_installed(emulator.flatpak()) {
        let flatpak = crate::proton_run::find_program("flatpak")?;
        return Some(Run::Flatpak { flatpak, id: emulator.flatpak() });
    }
    None
}

/// RetroArch's installed cores: its own `cores` folder, the Flatpak's, and the distribution's.
pub fn retroarch_cores(run: &Run) -> Vec<String> {
    let mut dirs: Vec<PathBuf> = vec![];
    if let Some(h) = home() {
        dirs.push(h.join(".config/retroarch/cores"));
        dirs.push(h.join(".var/app/org.libretro.RetroArch/config/retroarch/cores"));
        dirs.push(h.join("AppData/Roaming/RetroArch/cores"));
    }
    if let Run::Program(p) = run {
        if let Some(parent) = p.parent() {
            dirs.push(parent.join("cores"));
        }
    }
    dirs.extend(["/usr/lib/libretro", "/usr/lib64/libretro", "/usr/lib/x86_64-linux-gnu/libretro", "/usr/local/lib/libretro"].map(PathBuf::from));
    dirs.iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|e| e.flatten())
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().contains("_libretro.")))
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

pub fn load_folders(conn: &Connection) -> rusqlite::Result<Vec<(String, System)>> {
    let mut stmt = conn.prepare("SELECT path, system FROM emu_folders ORDER BY added_at, path")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().filter_map(|(p, s)| System::from_id(&s).map(|s| (p, s))).collect())
}

fn chosen(conn: &Connection, system: System) -> rusqlite::Result<Option<Emulator>> {
    let id: Option<String> = conn.query_row("SELECT emulator FROM emu_choice WHERE system = ?1", [system.id()], |r| r.get(0)).optional()?;
    Ok(id.and_then(|i| Emulator::from_id(&i)))
}

/// What this computer has for a system: the emulators found, the person's choice, RetroArch's core.
pub fn system_in(conn: &Connection, system: System) -> rusqlite::Result<(SystemIn, Vec<(Emulator, Run)>)> {
    let found: Vec<(Emulator, Run)> = system.emulators().iter().filter_map(|e| find(*e).map(|r| (*e, r))).collect();
    let mut s = SystemIn { system, found: found.iter().map(|(e, _)| *e).collect(), chosen: chosen(conn, system)?, core: None };
    if s.used() == Some(Emulator::RetroArch) {
        let run = &found.iter().find(|(e, _)| *e == Emulator::RetroArch).map(|(_, r)| r.clone()).unwrap_or(Run::Program(PathBuf::new()));
        s.core = emulation::pick_core(system, &retroarch_cores(run)).cloned();
    }
    Ok((s, found))
}

fn games_per_folder(conn: &Connection, folder: &str) -> u32 {
    conn.query_row("SELECT COUNT(*) FROM emu_games WHERE folder = ?1", [folder], |r| r.get::<_, i64>(0)).unwrap_or(0) as u32
}

pub fn view(conn: &Connection) -> Result<EmulationView, String> {
    let folders = load_folders(conn).map_err(|e| e.to_string())?;
    let rows: Vec<FolderIn> = folders.iter().map(|(p, s)| FolderIn { path: p.clone(), system: *s, games: games_per_folder(conn, p) }).collect();
    let mut systems: Vec<System> = folders.iter().map(|(_, s)| *s).collect();
    systems.sort();
    systems.dedup();
    let systems: Vec<SystemIn> = systems.into_iter().map(|s| system_in(conn, s).map(|(si, _)| si)).collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())?;
    Ok(emulation::view(crate::repo::language(conn), &rows, &systems))
}

/// Whether the folder is a mount point: on another device than the folder holding it. An unmounted
/// drive's mount point is an ordinary empty directory on its parent's device.
#[cfg(unix)]
fn is_mount(root: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let (Ok(own), Some(Ok(parent))) = (std::fs::metadata(root), root.parent().map(std::fs::metadata)) else { return false };
    own.dev() != parent.dev()
}

#[cfg(not(unix))]
fn is_mount(_root: &Path) -> bool {
    false
}

/// What a walk saw of a folder.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Walked {
    /// The files, relative and `/`-separated, in a fixed order (hidden folders skipped).
    pub files: Vec<String>,
    /// Everything under the folder was seen. False when a folder couldn't be read or the file limit
    /// was reached, so a game missing from `files` may still be there.
    pub complete: bool,
    pub hit_limit: bool,
}

/// Walks a folder depth-first in name order, so the same folder always gives the same files even
/// when the limit cuts it short.
pub fn walk(root: &Path) -> Walked {
    walk_limited(root, SCAN_FILES)
}

fn walk_limited(root: &Path, limit: usize) -> Walked {
    let mut out = Walked { complete: true, ..Default::default() };
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            out.complete = false;
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        let mut dirs = Vec::new();
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if depth + 1 < SCAN_DEPTH && !name.starts_with('.') {
                    dirs.push((path, depth + 1));
                }
            } else if kind.is_file() {
                if out.files.len() >= limit {
                    out.complete = false;
                    out.hit_limit = true;
                    return out;
                }
                out.files.push(path.strip_prefix(root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or(name));
            }
        }
        stack.extend(dirs.into_iter().rev());
    }
    out
}

/// What a scan did, for the toast.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub games: u32,
    pub read: u32,
    /// Folders that weren't there, or looked empty although they held games before (an unplugged
    /// drive): their games were kept.
    pub unavailable: Vec<String>,
    /// Folders too big to read in full or partly unreadable: games found were added, none removed.
    pub partial: Vec<String>,
}

impl ScanReport {
    /// Words about folders the scan couldn't trust, appended to the usual toast.
    pub fn note(&self, lang: moth_core::i18n::Lang) -> Option<String> {
        let name = |p: &String| Path::new(p).file_name().map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned());
        let mut parts = Vec::new();
        if !self.unavailable.is_empty() {
            let names: Vec<String> = self.unavailable.iter().map(name).collect();
            parts.push(moth_core::i18n::tr_with(lang, "{} not available right now, so its games were kept.", &[&names.join(", ")]));
        }
        if !self.partial.is_empty() {
            let names: Vec<String> = self.partial.iter().map(name).collect();
            parts.push(moth_core::i18n::tr_with(lang, "{} has more than Moth reads at once ({} files), so nothing was removed from it.", &[&names.join(", "), &moth_core::i18n::group(lang, SCAN_FILES as i64)]));
        }
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

/// Reads every folder and records its games: each one a Library game (`emu:` appid) and a row in
/// `emu_games`. A game whose file is gone from a folder that was read in full is dropped from
/// `emu_games`; its sessions stay. A folder that is missing, unreadable, cut short by the file limit,
/// or empty because the drive under it is no longer mounted is never used to drop games; a folder
/// that lists fine and is empty (the person deleted the files) is.
pub fn scan_report(conn: &Connection) -> Result<ScanReport, String> {
    scan_with_limit(conn, SCAN_FILES)
}

fn scan_with_limit(conn: &Connection, limit: usize) -> Result<ScanReport, String> {
    scan_with(conn, limit, is_mount)
}

fn scan_with(conn: &Connection, limit: usize, mount_check: fn(&Path) -> bool) -> Result<ScanReport, String> {
    crate::db::write_msg(conn, |tx| {
    let folders = load_folders(tx).map_err(|e| e.to_string())?;
    let mut report = ScanReport::default();
    for (folder, system) in &folders {
        let root = Path::new(folder);
        let before: Vec<(String, String)> = {
            let mut stmt = tx.prepare("SELECT appid, file FROM emu_games WHERE folder = ?1").map_err(|e| e.to_string())?;
            let rows = stmt.query_map([folder], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())?;
            rows
        };
        if !root.is_dir() || std::fs::read_dir(root).is_err() {
            report.unavailable.push(folder.clone());
            continue;
        }
        report.read += 1;
        let walked = walk_limited(root, limit);
        let mut found = emulation::games_in(*system, &walked.files);
        for g in &mut found {
            let file = root.join(&g.file).to_string_lossy().into_owned();
            if let Some((appid, _)) = before.iter().find(|(_, f)| *f == file) {
                g.appid = appid.clone();
            }
        }
        let mut claimed: std::collections::HashSet<String> = found.iter().map(|g| g.appid.clone()).collect();
        for g in &mut found {
            let tail = g.region.as_deref().map(|r| format!(" {r}")).unwrap_or_default();
            let old = emulation::appid(*system, &emulation::legacy_slug(&format!("{}{tail}", g.name), 60, false));
            if old == g.appid || claimed.contains(&old) {
                continue;
            }
            let stored: Option<String> = tx.query_row("SELECT name FROM local_games WHERE appid = ?1", [&old], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
            if stored.is_some_and(|n| emulation::name_key(&n) == emulation::name_key(&g.name)) {
                claimed.remove(&g.appid);
                claimed.insert(old.clone());
                g.appid = old;
            }
        }
        let was_mount: bool = tx.query_row("SELECT was_mount FROM emu_folders WHERE path = ?1", [folder], |r| r.get(0)).unwrap_or(false);
        let mounted_now = mount_check(root);
        let emptied = found.is_empty() && !before.is_empty() && was_mount && !mounted_now;
        if !emptied {
            tx.execute("UPDATE emu_folders SET was_mount = ?2 WHERE path = ?1", params![folder, mounted_now]).map_err(|e| e.to_string())?;
        }
        if emptied {
            report.unavailable.push(folder.clone());
        } else if !walked.complete {
            report.partial.push(folder.clone());
        }
        if walked.complete && !emptied {
            let kept: std::collections::HashSet<&str> = found.iter().map(|g| g.appid.as_str()).collect();
            for (gone, _) in before.iter().filter(|(a, _)| !kept.contains(a.as_str())) {
                tx.execute("DELETE FROM emu_games WHERE appid = ?1", [gone]).map_err(|e| e.to_string())?;
            }
        }
        for g in &found {
            let file = root.join(&g.file).to_string_lossy().into_owned();
            repo::insert_local_game(tx, &g.appid, &g.name).map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO emu_games (appid, system, folder, file, original, region, discs) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(appid) DO UPDATE SET system = excluded.system, folder = excluded.folder, file = excluded.file, original = excluded.original, region = excluded.region, discs = excluded.discs",
                params![g.appid, g.system.id(), folder, file, g.original, g.region, g.discs],
            )
            .map_err(|e| e.to_string())?;
            report.games += 1;
        }
    }
    Ok(report)
    })
}

/// `scan_report` as (games, folders read).
pub fn scan(conn: &Connection) -> Result<(u32, u32), String> {
    scan_report(conn).map(|r| (r.games, r.read))
}

/// One emulated game as recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmuGameRow {
    pub system: System,
    pub folder: String,
    pub file: String,
    pub original: String,
    pub emulator: Option<Emulator>,
}

pub fn game(conn: &Connection, appid: &str) -> rusqlite::Result<Option<EmuGameRow>> {
    let row: Option<(String, String, String, String, Option<String>)> =
        conn.query_row("SELECT system, folder, file, original, emulator FROM emu_games WHERE appid = ?1", [appid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).optional()?;
    Ok(row.and_then(|(s, folder, file, original, emulator)| Some(EmuGameRow { system: System::from_id(&s)?, folder, file, original, emulator: emulator.and_then(|e| Emulator::from_id(&e)) })))
}

/// Every emulated game's file, for the watcher: an emulator whose command line names one is that game.
pub fn files(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare("SELECT appid, file FROM emu_games")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect();
    rows
}

/// What Play needs to start an emulated game: the emulator command with `{file}` where the game's
/// file goes (filled in after the file is checked inside its folder), and how it's described.
#[derive(Debug, Clone)]
pub struct EmuStart {
    pub program: String,
    pub args: Vec<String>,
    pub file: String,
    pub folder: String,
    pub emulator: Emulator,
}

pub fn start_for(conn: &Connection, appid: &str) -> Result<Option<EmuStart>, String> {
    let Some(g) = game(conn, appid).map_err(|e| e.to_string())? else { return Ok(None) };
    let (mut si, found) = system_in(conn, g.system).map_err(|e| e.to_string())?;
    if let Some(own) = g.emulator.filter(|e| si.found.contains(e)) {
        si.chosen = Some(own);
        if own == Emulator::RetroArch && si.core.is_none() {
            si.core = found.iter().find(|(e, _)| *e == Emulator::RetroArch).and_then(|(_, r)| emulation::pick_core(g.system, &retroarch_cores(r)).cloned());
        }
    }
    let Some(emulator) = si.used() else { return Ok(None) };
    let Some((_, run)) = found.iter().find(|(e, _)| *e == emulator) else { return Ok(None) };
    let Some(own_args) = emulation::arguments(emulator, si.core.as_deref(), "{file}") else { return Ok(None) };
    let (program, mut args) = run.command();
    args.extend(own_args);
    Ok(Some(EmuStart { program, args, file: g.file, folder: g.folder, emulator }))
}

/// The card's line, the emulators the game may choose from, and its own choice.
pub type EmuDescription = (String, Vec<emulation::EmuChoice>, Option<String>);

/// The card's "How it starts" for an emulated game, and the emulators it may choose from.
pub fn describe(conn: &Connection, appid: &str) -> Result<Option<EmuDescription>, String> {
    let Some(g) = game(conn, appid).map_err(|e| e.to_string())? else { return Ok(None) };
    let (mut si, _) = system_in(conn, g.system).map_err(|e| e.to_string())?;
    if let Some(own) = g.emulator.filter(|e| si.found.contains(e)) {
        si.chosen = Some(own);
    }
    let choices = si.found.iter().map(|e| emulation::EmuChoice { id: e.id().into(), label: e.name().into() }).collect();
    Ok(Some((emulation::system_line(crate::repo::language(conn), &si), choices, g.emulator.map(|e| e.id().to_string()))))
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct EmulationChange {
    pub view: EmulationView,
    pub toast: Option<String>,
}

/// Where RetroArch keeps its runtime logs (`playlists/logs`): its own config folder, the Flatpak's, and on Windows
/// `%APPDATA%` and beside the program.
fn retroarch_log_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("retroarch")).into_iter().collect();
    if let Some(h) = home() {
        dirs.extend([h.join(".config/retroarch"), h.join(".var/app/org.libretro.RetroArch/config/retroarch")]);
    }
    if cfg!(windows) {
        dirs.extend(std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("RetroArch")));
        dirs.extend(Emulator::RetroArch.windows_paths().iter().filter_map(|p| Path::new(p).parent().map(Path::to_path_buf)));
    }
    dirs.into_iter().map(|d| d.join("playlists").join("logs")).collect()
}

/// Where Dolphin keeps `TimePlayed.ini` (its `Config` user folder): XDG, the old `~/.dolphin-emu`, the Flatpak's,
/// and on Windows `%APPDATA%` and `Documents`.
fn dolphin_config_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("dolphin-emu")).into_iter().collect();
    if let Some(h) = home() {
        dirs.extend([h.join(".config/dolphin-emu"), h.join(".dolphin-emu/Config"), h.join(".var/app/org.DolphinEmu.dolphin-emu/config/dolphin-emu")]);
        if cfg!(windows) {
            dirs.push(h.join("Documents/Dolphin Emulator/Config"));
        }
    }
    if cfg!(windows) {
        dirs.extend(std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Dolphin Emulator").join("Config")));
    }
    dirs
}

/// PCSX2's data folders, whose `inis/playtime.dat` holds its play time: XDG, the Flatpak's, and on Windows
/// `Documents` and beside the program (a portable install).
fn pcsx2_data_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("PCSX2")).into_iter().collect();
    if let Some(h) = home() {
        dirs.extend([h.join(".config/PCSX2"), h.join(".var/app/net.pcsx2.PCSX2/config/PCSX2")]);
        if cfg!(windows) {
            dirs.push(h.join("Documents/PCSX2"));
        }
    }
    if cfg!(windows) {
        dirs.extend(Emulator::Pcsx2.windows_paths().iter().filter_map(|p| Path::new(p).parent().map(Path::to_path_buf)));
    }
    dirs
}

/// PPSSPP's data folders, whose `PSP/SYSTEM/ppsspp.ini` holds its play time: XDG, the Flatpak's, and on Windows
/// `memstick` beside the program and `Documents\PPSSPP`.
fn ppsspp_data_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("ppsspp")).into_iter().collect();
    if let Some(h) = home() {
        dirs.extend([h.join(".config/ppsspp"), h.join(".var/app/org.ppsspp.PPSSPP/config/ppsspp")]);
        if cfg!(windows) {
            dirs.push(h.join("Documents/PPSSPP"));
        }
    }
    if cfg!(windows) {
        dirs.extend(Emulator::Ppsspp.windows_paths().iter().filter_map(|p| Path::new(p).parent().map(|d| d.join("memstick"))));
    }
    dirs
}

/// DuckStation's user folders, whose `playtime.dat` holds its play time: XDG data/config, the Flatpak's, and on
/// Windows `Documents\DuckStation`, `%APPDATA%\DuckStation`, or portable beside the executable.
fn duckstation_data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for var in ["XDG_DATA_HOME", "XDG_CONFIG_HOME"] {
        if let Some(d) = std::env::var_os(var).filter(|d| !d.is_empty()) {
            dirs.push(PathBuf::from(d).join("duckstation"));
        }
    }
    if let Some(h) = home() {
        dirs.extend([
            h.join(".local/share/duckstation"),
            h.join(".config/duckstation"),
            h.join(".var/app/org.duckstation.DuckStation/data/duckstation"),
            h.join(".var/app/org.duckstation.DuckStation/config/duckstation"),
        ]);
        if cfg!(windows) {
            dirs.push(h.join("Documents/DuckStation"));
        }
    }
    if cfg!(windows) {
        if let Some(d) = std::env::var_os("APPDATA").filter(|d| !d.is_empty()) {
            dirs.push(PathBuf::from(d).join("DuckStation"));
        }
        if let Some(Run::Program(p)) = find(Emulator::DuckStation) {
            if let Some(parent) = p.parent() {
                dirs.push(parent.to_path_buf());
            }
        }
    }
    dirs
}

/// RPCS3's config folders, whose `GuiConfigs/persistent_settings.dat` holds its play time: XDG and the Flatpak's on
/// Linux, and on Windows `%APPDATA%\rpcs3`, `%LOCALAPPDATA%\rpcs3`, `Documents\RPCS3`, common install folders, and
/// portable beside `rpcs3.exe`.
fn rpcs3_config_dirs() -> Vec<PathBuf> {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()).map(PathBuf::from);
    let h = home();
    let appdata = std::env::var_os("APPDATA").filter(|d| !d.is_empty()).map(PathBuf::from);
    let local_appdata = std::env::var_os("LOCALAPPDATA").filter(|d| !d.is_empty()).map(PathBuf::from);
    let program = if cfg!(windows) {
        match find(Emulator::Rpcs3) {
            Some(Run::Program(p)) => p.parent().map(Path::to_path_buf),
            _ => None,
        }
    } else {
        None
    };
    rpcs3_config_dirs_for(cfg!(windows), xdg.as_deref(), h.as_deref(), appdata.as_deref(), local_appdata.as_deref(), program.as_deref())
}

fn rpcs3_config_dirs_for(windows: bool, xdg_config: Option<&Path>, home: Option<&Path>, appdata: Option<&Path>, local_appdata: Option<&Path>, program_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = xdg_config.map(|d| d.join("rpcs3")).into_iter().collect();
    if let Some(h) = home {
        dirs.extend([h.join(".config/rpcs3"), h.join(".var/app/net.rpcs3.RPCS3/config/rpcs3")]);
        if windows {
            dirs.push(h.join("Documents/RPCS3"));
        }
    }
    if windows {
        if let Some(d) = appdata {
            dirs.push(d.join("rpcs3"));
        }
        if let Some(d) = local_appdata {
            dirs.push(d.join("rpcs3"));
        }
        if let Some(d) = program_dir {
            dirs.push(d.to_path_buf());
        }
        dirs.extend([PathBuf::from(r"C:\Program Files\RPCS3"), PathBuf::from(r"C:\RPCS3")]);
    }
    dirs
}

/// `PARAM.SFO` text `key` of a plain `.iso`, from the image's ISO 9660 `folder`.
fn param_sfo_of(file: &Path, folder: &str, key: &str) -> Option<String> {
    use crate::bounded::read_at;
    if !file.extension()?.eq_ignore_ascii_case("iso") {
        return None;
    }
    let root = emulation::iso_root(&read_at(file, emulation::ISO_PVD_AT, emulation::ISO_SECTOR).ok()?)?;
    let dir = read_at(file, root.at, u64::from(root.len.min(emulation::PS2_DIR_CAP))).ok()?;
    let sub = emulation::iso_find_folder(&dir, folder)?;
    let dir = read_at(file, sub.at, u64::from(sub.len.min(emulation::PS2_DIR_CAP))).ok()?;
    let sfo = emulation::iso_find(&dir, "PARAM.SFO")?;
    emulation::sfo_text(&read_at(file, sfo.at, u64::from(sfo.len.min(emulation::SFO_CAP))).ok()?, key)
}

/// Reads an ISO 9660 extent (bounded by `cap`) from a cooked `.iso` or raw 2352-byte CD-ROM `.bin` image.
fn read_iso_extent(file: &Path, layout: emulation::IsoLayout, extent: emulation::IsoExtent, cap: u32) -> Option<Vec<u8>> {
    use crate::bounded::read_at;
    let want = usize::try_from(extent.len.min(cap)).ok()?;
    if want == 0 {
        return Some(Vec::new());
    }
    if layout.sector == emulation::ISO_SECTOR && layout.offset == 0 {
        return read_at(file, extent.at, want as u64).ok();
    }
    let start_lba = extent.at / emulation::ISO_SECTOR;
    let sector_bytes = emulation::ISO_SECTOR as usize;
    let sectors = want.div_ceil(sector_bytes);
    let mut out = Vec::with_capacity(want);
    for i in 0..sectors {
        let at = emulation::iso_sector_at(layout, start_lba.checked_add(i as u64)?)?;
        let chunk = read_at(file, at, emulation::ISO_SECTOR).ok()?;
        let take = (want - out.len()).min(chunk.len());
        out.extend_from_slice(&chunk[..take]);
        if chunk.len() < sector_bytes {
            break;
        }
    }
    Some(out)
}

/// Resolves a relative file reference inside a `.cue` or `.m3u` without letting it escape the parent folder.
fn resolve_sibling(base: &Path, relative: &str) -> Option<PathBuf> {
    let parent = base.parent()?;
    let normalized = relative.replace('\\', "/");
    let rel = Path::new(&normalized);
    if rel.is_absolute() || normalized.starts_with('/') || normalized.as_bytes().get(1) == Some(&b':') {
        return None;
    }
    let mut out = parent.to_path_buf();
    for comp in rel.components() {
        match comp {
            std::path::Component::Normal(part) => out.push(part),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    (out != parent).then_some(out)
}

/// The serial PCSX2 keys a plain PS2 `.iso` by: `SYSTEM.CNF` from the image's ISO 9660 root folder.
fn ps2_serial_of(file: &Path) -> Option<String> {
    use crate::bounded::read_at;
    if !file.extension()?.eq_ignore_ascii_case("iso") {
        return None;
    }
    let root = emulation::iso_root(&read_at(file, emulation::ISO_PVD_AT, emulation::ISO_SECTOR).ok()?)?;
    let dir = read_at(file, root.at, u64::from(root.len.min(emulation::PS2_DIR_CAP))).ok()?;
    let cnf = emulation::iso_find(&dir, "SYSTEM.CNF")?;
    let text = read_at(file, cnf.at, u64::from(cnf.len.min(emulation::PS2_CNF_CAP))).ok()?;
    emulation::ps2_serial(&String::from_utf8_lossy(&text))
}

fn ps1_disc_serial(disc: &Path) -> Option<String> {
    use crate::bounded::{read_at, read_file_text, LAUNCHER_FILE};
    let ext = disc.extension()?.to_str()?;
    let target = if ext.eq_ignore_ascii_case("cue") {
        let cue = read_file_text(disc, LAUNCHER_FILE).ok()?;
        resolve_sibling(disc, emulation::cue_first_file(&cue)?)?
    } else if ext.eq_ignore_ascii_case("bin") || ext.eq_ignore_ascii_case("iso") {
        disc.to_path_buf()
    } else {
        return None;
    };
    let (layout, root) = emulation::ISO_LAYOUTS.iter().copied().find_map(|layout| {
        let pvd_at = emulation::iso_sector_at(layout, emulation::ISO_PVD_LBA)?;
        let pvd = read_at(&target, pvd_at, emulation::ISO_SECTOR).ok()?;
        Some((layout, emulation::iso_root(&pvd)?))
    })?;
    let dir = read_iso_extent(&target, layout, root, emulation::PS2_DIR_CAP)?;
    let cnf = emulation::iso_find(&dir, "SYSTEM.CNF")?;
    let text = read_iso_extent(&target, layout, cnf, emulation::PS2_CNF_CAP)?;
    emulation::ps2_serial(&String::from_utf8_lossy(&text))
}

/// Every unique serial DuckStation keys a PS1 game by: follows `.m3u` across all discs -> `.cue` -> `.bin`/`.iso`,
/// detects cooked 2048 or raw 2352 CD-ROM sectors from the primary volume descriptor at LBA 16, and reads `BOOT` from `SYSTEM.CNF`.
fn ps1_serials_of(file: &Path) -> Vec<String> {
    use crate::bounded::{read_file_text, LAUNCHER_FILE};
    let Some(ext) = file.extension().and_then(|e| e.to_str()) else {
        return Vec::new();
    };
    if ext.eq_ignore_ascii_case("m3u") {
        let Ok(text) = read_file_text(file, LAUNCHER_FILE) else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for entry in emulation::m3u_discs(&text) {
            if let Some(serial) = resolve_sibling(file, entry).and_then(|disc| ps1_disc_serial(&disc)) {
                if seen.insert(serial.clone()) {
                    out.push(serial);
                }
            }
        }
        return out;
    }
    ps1_disc_serial(file).into_iter().collect()
}

#[cfg(test)]
fn ps1_serial_of(file: &Path) -> Option<String> {
    ps1_serials_of(file).into_iter().next()
}

/// The minutes in one `.lrtl` log, when its name is one of `stems`.
fn lrtl_minutes(path: &Path, stems: &HashSet<&str>) -> Option<(String, f64)> {
    if path.extension()? != "lrtl" {
        return None;
    }
    let stem = path.file_stem()?.to_str().filter(|s| stems.contains(s))?;
    let text = crate::bounded::read_file_text(path, crate::bounded::LAUNCHER_FILE).ok()?;
    Some((stem.to_string(), emulation::retroarch_minutes(&text)?))
}

/// What one RetroArch log folder counted per content name in `stems`: the aggregate log in the folder itself or the
/// per-core logs in its subfolders added up, whichever is larger.
fn retroarch_played_in(dir: &Path, stems: &HashSet<&str>) -> HashMap<String, f64> {
    let mut aggregate: HashMap<String, f64> = HashMap::new();
    let mut per_core: HashMap<String, f64> = HashMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return aggregate };
    for entry in entries.flatten().take(SCAN_FILES) {
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            let Ok(core) = std::fs::read_dir(entry.path()) else { continue };
            for (stem, minutes) in core.flatten().take(SCAN_FILES).filter_map(|e| lrtl_minutes(&e.path(), stems)) {
                *per_core.entry(stem).or_default() += minutes;
            }
        } else if let Some((stem, minutes)) = lrtl_minutes(&entry.path(), stems) {
            aggregate.insert(stem, minutes);
        }
    }
    for (stem, minutes) in per_core {
        let have = aggregate.entry(stem).or_default();
        *have = have.max(minutes);
    }
    aggregate
}

/// Where each emulator keeps its play time.
struct PlayDirs {
    retroarch: Vec<PathBuf>,
    dolphin: Vec<PathBuf>,
    duckstation: Vec<PathBuf>,
    pcsx2: Vec<PathBuf>,
    ppsspp: Vec<PathBuf>,
    rpcs3: Vec<PathBuf>,
}

/// What RetroArch, Dolphin, DuckStation, PCSX2, PPSSPP and RPCS3 counted for the emulated games that have no before-Moth
/// number yet, in minutes. The programs count different play, so their minutes add up; one program's several folders
/// give the larger. A log name, game ID or serial two games share counts for neither.
fn played_before(conn: &Connection, dirs: &PlayDirs) -> anyhow::Result<HashMap<String, f64>> {
    let uuid = repo::current_user(conn)?;
    let have = crate::imported_hours::load_by_appid(conn, &uuid)?;
    let games: Vec<(String, String)> = files(conn)?.into_iter().filter(|(appid, _)| !have.contains_key(appid)).collect();
    let mut played: HashMap<String, f64> = HashMap::new();
    if games.is_empty() {
        return Ok(played);
    }
    let by_stem = emulation::unique_keys(games.iter().map(|(appid, file)| (emulation::retroarch_log_stem(file).to_string(), appid.clone())));
    let stems: HashSet<&str> = by_stem.keys().map(String::as_str).collect();
    let mut retroarch: HashMap<String, f64> = HashMap::new();
    for (stem, minutes) in dirs.retroarch.iter().flat_map(|d| retroarch_played_in(d, &stems)) {
        let have = retroarch.entry(stem).or_default();
        *have = have.max(minutes);
    }
    for (stem, minutes) in retroarch {
        *played.entry(by_stem[&stem].clone()).or_default() += minutes;
    }
    let mut dolphin: HashMap<String, f64> = HashMap::new();
    for dir in &dirs.dolphin {
        let Ok(text) = crate::bounded::read_file_text(&dir.join("TimePlayed.ini"), crate::bounded::LAUNCHER_FILE) else { continue };
        for (id, minutes) in emulation::dolphin_minutes(&text) {
            let have = dolphin.entry(id).or_default();
            *have = have.max(minutes);
        }
    }
    if !dolphin.is_empty() {
        let ids = games.iter().filter(|(appid, _)| emulation::system_of(appid) == Some(System::Gc)).filter_map(|(appid, file)| {
            let head = crate::bounded::read_head(Path::new(file), emulation::DOLPHIN_HEAD).ok()?;
            Some((emulation::dolphin_game_id(&head)?, appid.clone()))
        });
        for (id, appid) in emulation::unique_keys(ids) {
            if let Some(minutes) = dolphin.get(&id) {
                *played.entry(appid).or_default() += minutes;
            }
        }
    }
    let mut duckstation: HashMap<String, f64> = HashMap::new();
    for dir in &dirs.duckstation {
        let Ok(text) = crate::bounded::read_file_text(&dir.join("playtime.dat"), crate::bounded::LAUNCHER_FILE) else { continue };
        for (serial, minutes) in emulation::pcsx2_minutes(&text) {
            let have = duckstation.entry(serial).or_default();
            *have = have.max(minutes);
        }
    }
    if !duckstation.is_empty() {
        let serials = games
            .iter()
            .filter(|(appid, _)| emulation::system_of(appid) == Some(System::Ps1))
            .flat_map(|(appid, file)| ps1_serials_of(Path::new(file)).into_iter().map(move |serial| (serial, appid.clone())));
        for (serial, appid) in emulation::unique_keys(serials) {
            if let Some(minutes) = duckstation.get(&serial) {
                *played.entry(appid).or_default() += minutes;
            }
        }
    }
    let mut pcsx2: HashMap<String, f64> = HashMap::new();
    for dir in &dirs.pcsx2 {
        let Ok(text) = crate::bounded::read_file_text(&dir.join("inis").join("playtime.dat"), crate::bounded::LAUNCHER_FILE) else { continue };
        for (serial, minutes) in emulation::pcsx2_minutes(&text) {
            let have = pcsx2.entry(serial).or_default();
            *have = have.max(minutes);
        }
    }
    if !pcsx2.is_empty() {
        let serials = games.iter().filter(|(appid, _)| emulation::system_of(appid) == Some(System::Ps2)).filter_map(|(appid, file)| Some((ps2_serial_of(Path::new(file))?, appid.clone())));
        for (serial, appid) in emulation::unique_keys(serials) {
            if let Some(minutes) = pcsx2.get(&serial) {
                *played.entry(appid).or_default() += minutes;
            }
        }
    }
    let ppsspp = (System::Psp, "PSP_GAME", "DISC_ID", "PSP/SYSTEM/ppsspp.ini");
    let rpcs3 = (System::Ps3, "PS3_GAME", "TITLE_ID", "GuiConfigs/persistent_settings.dat");
    for (appid, minutes) in disc_id_played(&games, ppsspp, &dirs.ppsspp, emulation::ppsspp_minutes).chain(disc_id_played(&games, rpcs3, &dirs.rpcs3, emulation::rpcs3_minutes)) {
        *played.entry(appid).or_default() += minutes;
    }
    Ok(played)
}

/// What a disc-ID emulator (`system`, the image `folder` and SFO `key` that give the ID, the `file` in each of `dirs`)
/// counted for the games with no number yet: the larger of its folders per ID, and nothing for an ID two images share.
fn disc_id_played(games: &[(String, String)], (system, folder, key, file): (System, &str, &str, &str), dirs: &[PathBuf], read: fn(&str) -> HashMap<String, f64>) -> std::vec::IntoIter<(String, f64)> {
    let mut minutes: HashMap<String, f64> = HashMap::new();
    for dir in dirs {
        let Ok(text) = crate::bounded::read_file_text(&dir.join(file), crate::bounded::LAUNCHER_FILE) else { continue };
        for (id, m) in read(&text) {
            let have = minutes.entry(id).or_default();
            *have = have.max(m);
        }
    }
    let mut found = Vec::new();
    if !minutes.is_empty() {
        let ids = games.iter().filter(|(appid, _)| emulation::system_of(appid) == Some(system)).filter_map(|(appid, f)| Some((param_sfo_of(Path::new(f), folder, key)?, appid.clone())));
        found.extend(emulation::unique_keys(ids).into_iter().filter_map(|(id, appid)| Some((appid, *minutes.get(&id)?))));
    }
    found.into_iter()
}

pub(crate) fn record_played_before(conn: &Connection) {
    let today = chrono::Local::now().date_naive().to_string();
    let recorded = played_before(
        conn,
        &PlayDirs {
            retroarch: retroarch_log_dirs(),
            dolphin: dolphin_config_dirs(),
            duckstation: duckstation_data_dirs(),
            pcsx2: pcsx2_data_dirs(),
            ppsspp: ppsspp_data_dirs(),
            rpcs3: rpcs3_config_dirs(),
        },
    )
    .and_then(|played| crate::imported_hours::record_local(conn, &played, crate::imported_hours::EMULATOR_SOURCE, &today));
    if let Err(e) = recorded {
        log::warn!("emulators' play from before Moth not recorded: {e:#}");
    }
}

fn changed(app: &AppHandle, conn: &mut Connection, toast: Option<String>) -> Result<EmulationChange, String> {
    let report = scan_report(conn)?;
    record_played_before(conn);
    fetch_covers_later(app.clone());
    let _ = app.emit(crate::events::INSTALLED_CHANGED, ());
    let lang = crate::repo::language(conn);
    let toast = toast.or_else(|| Some(emulation::scan_toast(lang, report.games, report.read))).map(|t| match report.note(lang) {
        Some(note) => format!("{t} {note}"),
        None => t,
    });
    Ok(EmulationChange { view: view(conn)?, toast })
}

#[tauri::command(async)]
pub fn get_emulation(state: State<AppState>) -> IpcResult<EmulationView> {
    Ok(view(&*state.open_read()?)?)
}

const DISMISSED_KEY: &str = "emu_auto_dismissed";

fn load_dismissed(conn: &Connection) -> HashSet<String> {
    let text: Option<String> = conn.query_row("SELECT value FROM install WHERE key = ?1", [DISMISSED_KEY], |r| r.get(0)).optional().ok().flatten();
    text.map(|t| t.lines().filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default()
}

fn save_dismissed(conn: &Connection, set: &HashSet<String>) -> rusqlite::Result<()> {
    if set.is_empty() {
        conn.execute("DELETE FROM install WHERE key = ?1", [DISMISSED_KEY])?;
    } else {
        let mut list: Vec<&str> = set.iter().map(String::as_str).collect();
        list.sort_unstable();
        conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", params![DISMISSED_KEY, list.join("\n")])?;
    }
    Ok(())
}

fn dismiss_folder(conn: &Connection, path: &str) {
    let mut set = load_dismissed(conn);
    if set.insert(path.to_string()) {
        let _ = save_dismissed(conn, &set);
    }
}

fn undismiss_folder(conn: &Connection, path: &str) {
    let mut set = load_dismissed(conn);
    let before = set.len();
    set.retain(|p| !same_emu_folder(p, path));
    if set.len() != before {
        let _ = save_dismissed(conn, &set);
    }
}

fn canonical_folder_text(path: &str) -> String {
    std::fs::canonicalize(path)
        .map(|p| crate::installed_scan::strip_verbatim(&p.to_string_lossy()))
        .unwrap_or_else(|_| crate::installed_scan::strip_verbatim(path))
}

fn same_emu_folder(a: &str, b: &str) -> bool {
    moth_core::installed::folders::same_folder(a, b)
        || moth_core::installed::folders::same_folder(&canonical_folder_text(a), &canonical_folder_text(b))
}

fn discover_retroarch_folders(paths: &moth_core::installed::locations::PathEnv) -> Vec<(String, System)> {
    let loc = moth_core::installed::locations::locations(paths);
    let mut out = Vec::new();
    let mut seen_dirs = HashSet::new();
    let mut seen_folders = HashSet::new();
    for dir_str in loc.retroarch_playlists {
        let dir = PathBuf::from(&dir_str);
        if !dir.is_dir() {
            continue;
        }
        let canon_pl = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if !seen_dirs.insert(canon_pl) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("lpl")))
            .collect();
        files.sort();
        for file in files {
            let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let Ok(text) = crate::bounded::read_file_text(&file, crate::bounded::LIBRARY) else { continue };
            for (folder, system) in emulation::retroarch_playlist_folders(stem, &text) {
                let Ok(checked) = crate::installed_scan::check_folder(Path::new(&folder), paths.home.as_deref()) else {
                    continue;
                };
                let canon = PathBuf::from(&checked);
                if seen_folders.insert(canon) {
                    out.push((checked, system));
                }
            }
        }
    }
    out
}

fn discover_rom_root_folders(roots: Vec<PathBuf>, home: Option<&str>, seen_folders: &mut HashSet<PathBuf>, out: &mut Vec<(String, System)>) {
    let mut seen_roots = HashSet::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let canon_root = std::fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        if !seen_roots.insert(canon_root) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        let mut subs: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
            .collect();
        subs.sort();
        for (name, sub) in subs {
            let Some(system) = emulation::system_from_folder_name(&name) else { continue };
            let Ok(checked) = crate::installed_scan::check_folder(&sub, home) else {
                continue;
            };
            let canon = PathBuf::from(&checked);
            if seen_folders.contains(&canon) {
                continue;
            }
            let walked = walk(&canon);
            if emulation::games_in(system, &walked.files).is_empty() {
                continue;
            }
            seen_folders.insert(canon);
            out.push((checked, system));
        }
    }
}

fn discover_emudeck_folders(paths: &moth_core::installed::locations::PathEnv, seen_folders: &mut HashSet<PathBuf>, out: &mut Vec<(String, System)>) {
    let loc = moth_core::installed::locations::locations(paths);
    let mut roots: Vec<PathBuf> = loc.emudeck_roms.into_iter().map(PathBuf::from).collect();
    if paths.os == moth_core::launch::Os::Linux {
        if let Ok(entries) = std::fs::read_dir("/run/media/deck") {
            let mut extra: Vec<PathBuf> = entries
                .flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.path().join("Emulation/roms"))
                .collect();
            extra.sort();
            roots.extend(extra);
        }
    }
    for settings in loc.emudeck_settings {
        let p = Path::new(&settings);
        if let Ok(text) = crate::bounded::read_file_text(p, crate::bounded::LAUNCHER_FILE) {
            if let Some(roms) = emulation::emudeck_roms_path(&text, paths.home.as_deref()) {
                roots.push(PathBuf::from(roms));
            }
        }
    }
    discover_rom_root_folders(roots, paths.home.as_deref(), seen_folders, out);
}

fn discover_es_de_folders(paths: &moth_core::installed::locations::PathEnv, seen_folders: &mut HashSet<PathBuf>, out: &mut Vec<(String, System)>) {
    let loc = moth_core::installed::locations::locations(paths);
    let mut roots: Vec<PathBuf> = loc.es_de_roms.into_iter().map(PathBuf::from).collect();
    for settings in loc.es_de_settings {
        let p = Path::new(&settings);
        if let Ok(text) = crate::bounded::read_file_text(p, crate::bounded::LAUNCHER_FILE) {
            if let Some(roms) = emulation::es_de_rom_directory(&text, paths.home.as_deref()) {
                roots.push(PathBuf::from(roms));
            }
        }
    }
    discover_rom_root_folders(roots, paths.home.as_deref(), seen_folders, out);
}

fn canonical_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn covered_by_parent(candidate: &Path, parents: &[(PathBuf, System)], system: System) -> bool {
    let cand = canonical_path(candidate);
    parents.iter().any(|(parent, sys)| {
        if *sys != system {
            return false;
        }
        let Ok(rel) = cand.strip_prefix(parent) else { return false };
        let mut depth = 0usize;
        for c in rel.components() {
            match c {
                std::path::Component::Normal(seg) if !seg.to_string_lossy().starts_with('.') => depth += 1,
                _ => return false,
            }
        }
        (1..SCAN_DEPTH).contains(&depth)
    })
}

pub fn discover_folders(paths: &moth_core::installed::locations::PathEnv) -> Vec<(String, System)> {
    let mut out = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    discover_emudeck_folders(paths, &mut seen, &mut out);
    discover_es_de_folders(paths, &mut seen, &mut out);
    let mut roots: Vec<(PathBuf, System)> = out.iter().map(|(p, s)| (canonical_path(Path::new(p)), *s)).collect();
    let mut ra = discover_retroarch_folders(paths);
    ra.sort_by_cached_key(|(p, _)| (canonical_path(Path::new(p)).components().count(), p.clone()));
    for (folder, system) in ra {
        let path = PathBuf::from(&folder);
        let canon = canonical_path(&path);
        if seen.contains(&path) || seen.contains(&canon) || covered_by_parent(&canon, &roots, system) {
            continue;
        }
        seen.insert(path);
        roots.push((canon, system));
        out.push((folder, system));
    }
    out
}

pub fn sync_discovered_folders(conn: &Connection, paths: &moth_core::installed::locations::PathEnv) -> Result<usize, String> {
    let existing = load_folders(conn).map_err(|e| e.to_string())?;
    let mut existing_parents: Vec<(PathBuf, System)> = existing
        .iter()
        .map(|(p, s)| (canonical_path(Path::new(p)), *s))
        .collect();
    let dismissed: Vec<String> = load_dismissed(conn).into_iter().collect();
    let now = chrono::Utc::now().to_rfc3339();
    let mut added = 0;
    for (folder, system) in discover_folders(paths) {
        if existing.iter().any(|(p, _)| same_emu_folder(p, &folder))
            || dismissed.iter().any(|p| same_emu_folder(p, &folder))
            || covered_by_parent(Path::new(&folder), &existing_parents, system)
        {
            continue;
        }
        let n = conn
            .execute("INSERT OR IGNORE INTO emu_folders (path, system, added_at) VALUES (?1, ?2, ?3)", params![folder, system.id(), now])
            .map_err(|e| e.to_string())?;
        if n > 0 {
            existing_parents.push((canonical_path(Path::new(&folder)), system));
        }
        added += n;
    }
    Ok(added)
}

pub fn remove_folder_in(conn: &Connection, path: &str) -> Result<(), String> {
    conn.execute("DELETE FROM emu_folders WHERE path = ?1", [path]).map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM emu_games WHERE folder = ?1", [path]).map_err(|e| e.to_string())?;
    dismiss_folder(conn, path);
    Ok(())
}

/// Opens the native folder dialog (the page never supplies a path) and adds it for `system`.
#[tauri::command]
pub async fn add_emu_folder(app: AppHandle, system: String) -> IpcResult<EmulationChange> {
    let system = System::from_id(&system).ok_or_else(|| crate::ipc::IpcError::localized(crate::steam_login_window::app_lang(&app), "Unknown system."))?;
    let state = app.state::<AppState>();
    let mut conn = state.open()?;
    let dialog_app = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || crate::platform::pick_folder(&dialog_app)).await.map_err(|e| e.to_string())?;
    let Some(picked) = picked else { return Ok(EmulationChange { view: view(&conn)?, toast: None }) };
    let home = home().map(|h| h.to_string_lossy().into_owned());
    let path = crate::installed_scan::check_folder(&picked.into_path().map_err(|e| e.to_string())?, home.as_deref()).map_err(|p| p.message_in(crate::repo::language(&conn)))?;
    undismiss_folder(&conn, &path);
    conn.execute(
        "INSERT INTO emu_folders (path, system, added_at) VALUES (?1, ?2, ?3) ON CONFLICT(path) DO UPDATE SET system = excluded.system",
        params![path, system.id(), chrono::Utc::now().to_rfc3339()],
    )
    .map_err(|e| e.to_string())?;
    Ok(changed(&app, &mut conn, None)?)
}

#[tauri::command(async)]
pub fn remove_emu_folder(app: AppHandle, state: State<AppState>, path: String) -> IpcResult<EmulationChange> {
    let mut conn = state.open()?;
    remove_folder_in(&conn, &path)?;
    let toast = moth_core::i18n::tr(crate::repo::language(&conn), "Folder removed. Its games and their play stay in your Library.");
    Ok(changed(&app, &mut conn, Some(toast))?)
}

#[tauri::command(async)]
pub fn set_emu_default(state: State<AppState>, system: String, emulator: String) -> IpcResult<EmulationChange> {
    let system = System::from_id(&system).ok_or_else(|| crate::ipc::IpcError::localized(crate::change_cover::lang_of(&state), "Unknown system."))?;
    let emulator = Emulator::from_id(&emulator).filter(|e| system.emulators().contains(e)).ok_or_else(|| crate::ipc::IpcError::localized(crate::change_cover::lang_of(&state), "That emulator doesn't run this system."))?;
    let conn = state.open()?;
    conn.execute("INSERT INTO emu_choice (system, emulator) VALUES (?1, ?2) ON CONFLICT(system) DO UPDATE SET emulator = excluded.emulator", params![system.id(), emulator.id()]).map_err(|e| e.to_string())?;
    Ok(EmulationChange { view: view(&conn)?, toast: Some(moth_core::i18n::tr_with(crate::repo::language(&conn), "{} games start in {} now.", &[system.name(), emulator.name()])) })
}

/// A game's own emulator ("How it starts"); `None` goes back to its system's.
#[tauri::command(async)]
pub fn set_emu_game_emulator(state: State<AppState>, appid: String, emulator: Option<String>) -> IpcResult<String> {
    let conn = state.open()?;
    let g = game(&conn, &appid).map_err(|e| e.to_string())?.ok_or_else(|| crate::ipc::IpcError::localized(crate::change_cover::lang_of(&state), "That isn't an emulated game."))?;
    let chosen = match emulator.as_deref() {
        Some(id) => Some(Emulator::from_id(id).filter(|e| g.system.emulators().contains(e)).ok_or_else(|| crate::ipc::IpcError::localized(crate::change_cover::lang_of(&state), "That emulator doesn't run this system."))?),
        None => None,
    };
    conn.execute("UPDATE emu_games SET emulator = ?2 WHERE appid = ?1", params![appid, chosen.map(Emulator::id)]).map_err(|e| e.to_string())?;
    let lang = crate::repo::language(&conn);
    Ok(match chosen {
        Some(e) => moth_core::i18n::tr_with(lang, "This game starts in {} now.", &[e.name()]),
        None => moth_core::i18n::tr_with(lang, "This game starts like the other {} games.", &[g.system.name()]),
    })
}

#[tauri::command(async)]
pub fn scan_emulated(app: AppHandle, state: State<AppState>) -> IpcResult<EmulationChange> {
    let mut conn = state.open()?;
    let paths = crate::installed_scan::Env::from_process(None, vec![]).paths;
    if let Err(e) = sync_discovered_folders(&conn, &paths) {
        log::warn!("emulator folder discovery failed: {e}");
    }
    Ok(changed(&app, &mut conn, None)?)
}

/// Box art from libretro-thumbnails for emulated games that have none yet, behind the same switch
/// as other lookups that send a game's name off this computer.
fn fetch_covers_later(app: AppHandle) {
    let Some(tasks) = crate::tasks::Tasks::of(&app) else { return };
    tasks.spawn_job("emulator_covers", move |_| {
        let Some(state) = app.try_state::<AppState>() else { return };
        let Ok(conn) = state.open() else { return };
        let art_dir = state.data_dir.join("art");
        if fetch_covers_if_allowed(&conn, &art_dir, &crate::art_net::HttpFetcher::new()) > 0 {
            let _ = app.emit(crate::events::COVERS_CHANGED, ());
        }
    });
}

/// `fetch_covers` behind the lookup switch, which an unreadable database counts as off.
pub fn fetch_covers_if_allowed(conn: &Connection, art_dir: &Path, fetcher: &dyn crate::art_net::Fetcher) -> usize {
    if !crate::covers::lookup_allowed(conn) {
        return 0;
    }
    fetch_covers(conn, art_dir, fetcher)
}

/// Fetches missing covers; answers how many were stored.
pub fn fetch_covers(conn: &Connection, art_dir: &Path, fetcher: &dyn crate::art_net::Fetcher) -> usize {
    use moth_core::covers::ArtKind;
    let Ok(mut stmt) = conn.prepare("SELECT appid, system, original FROM emu_games") else { return 0 };
    let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).and_then(|r| r.collect::<rusqlite::Result<Vec<_>>>()) else { return 0 };
    let index = crate::cover_files::ArtIndex::scan(art_dir);
    let mut stored = 0;
    for (appid, system, original) in rows {
        let (Some(system), Some(key)) = (System::from_id(&system), crate::cover_files::key_of(&appid)) else { continue };
        if [ArtKind::Custom, ArtKind::Cover].iter().any(|k| index.file(&key, *k).is_some()) || index.miss(&key, crate::cover_files::MissKind::Store).is_some() {
            continue;
        }
        let found = emulation::thumbnail_urls(system, &original).iter().find_map(|url| match crate::art_fetch::get_image(fetcher, url) {
            crate::art_fetch::Net::Got(f) => Some(f),
            _ => None,
        });
        match found {
            Some(f) if crate::cover_files::store_kind(art_dir, &key, ArtKind::Cover, f.ext, &f.bytes) => stored += 1,
            Some(_) => {}
            None => crate::cover_files::mark_miss(art_dir, &key, crate::cover_files::MissKind::Store),
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    stored
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-emu-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn ps2_image(system_cnf: &str) -> Vec<u8> {
        let record = |name: &[u8], lba: u32, size: u32, flags: u8| {
            let mut r = vec![0u8; 33];
            r[2..6].copy_from_slice(&lba.to_le_bytes());
            r[10..14].copy_from_slice(&size.to_le_bytes());
            r[25] = flags;
            r[32] = name.len() as u8;
            r.extend(name);
            r.resize(r.len() + r.len() % 2, 0);
            r[0] = r.len() as u8;
            r
        };
        let mut image = vec![0u8; 20 * 2048];
        image[16 * 2048] = 1;
        image[16 * 2048 + 1..16 * 2048 + 6].copy_from_slice(b"CD001");
        image[16 * 2048 + 156..16 * 2048 + 190].copy_from_slice(&record(b"\0", 18, 2048, 2)[..34]);
        let dir = [record(b"\0", 18, 2048, 2), record(b"SYSTEM.CNF;1", 19, system_cnf.len() as u32, 0)].concat();
        image[18 * 2048..18 * 2048 + dir.len()].copy_from_slice(&dir);
        image[19 * 2048..19 * 2048 + system_cnf.len()].copy_from_slice(system_cnf.as_bytes());
        image
    }

    fn sfo_image(folder: &str, key: &str, value: &str) -> Vec<u8> {
        let record = |name: &[u8], lba: u32, size: u32, flags: u8| {
            let mut r = vec![0u8; 33];
            r[2..6].copy_from_slice(&lba.to_le_bytes());
            r[10..14].copy_from_slice(&size.to_le_bytes());
            r[25] = flags;
            r[32] = name.len() as u8;
            r.extend(name);
            r.resize(r.len() + r.len() % 2, 0);
            r[0] = r.len() as u8;
            r
        };
        let mut sfo = b"\0PSF\x01\x01\0\0".to_vec();
        for v in [36u32, 36 + key.len() as u32 + 1, 1] {
            sfo.extend(v.to_le_bytes());
        }
        sfo.extend([0, 0, 4, 2]);
        sfo.extend((value.len() as u32 + 1).to_le_bytes());
        sfo.extend(16u32.to_le_bytes());
        sfo.extend(0u32.to_le_bytes());
        sfo.extend(key.as_bytes());
        sfo.push(0);
        sfo.extend(value.as_bytes());
        sfo.push(0);
        let mut image = vec![0u8; 22 * 2048];
        image[16 * 2048] = 1;
        image[16 * 2048 + 1..16 * 2048 + 6].copy_from_slice(b"CD001");
        image[16 * 2048 + 156..16 * 2048 + 190].copy_from_slice(&record(b"\0", 18, 2048, 2)[..34]);
        let root = [record(b"\0", 18, 2048, 2), record(folder.as_bytes(), 19, 2048, 2)].concat();
        image[18 * 2048..18 * 2048 + root.len()].copy_from_slice(&root);
        let sub = [record(b"\0", 19, 2048, 2), record(b"PARAM.SFO;1", 20, sfo.len() as u32, 0)].concat();
        image[19 * 2048..19 * 2048 + sub.len()].copy_from_slice(&sub);
        image[20 * 2048..20 * 2048 + sfo.len()].copy_from_slice(&sfo);
        image
    }

    #[test]
    fn retroarch_dolphin_pcsx2_ppsspp_and_rpcs3_play_counts_once_on_each_emulated_game() {
        let dir = temp("played");
        let (snes, gc, ps2, psp, ps3) = (dir.join("snes"), dir.join("gc"), dir.join("ps2"), dir.join("psp"), dir.join("ps3"));
        let (logs, dolphin, pcsx2, ppsspp, rpcs3) = (dir.join("logs"), dir.join("dolphin"), dir.join("pcsx2"), dir.join("ppsspp"), dir.join("rpcs3"));
        for d in [&snes, &gc, &ps2, &psp, &ps3, &logs.join("Snes9x"), &logs.join("bsnes"), &logs.join("Dolphin"), &dolphin, &pcsx2.join("inis"), &ppsspp.join("PSP/SYSTEM"), &rpcs3.join("GuiConfigs")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(snes.join("Chrono Trigger (USA).sfc"), b"x").unwrap();
        std::fs::write(snes.join("Unplayed (USA).sfc"), b"x").unwrap();
        let mut melee = vec![0u8; 0x40];
        melee[..6].copy_from_slice(b"GALE01");
        melee[0x1C..0x20].copy_from_slice(&[0xC2, 0x33, 0x9F, 0x3D]);
        std::fs::write(gc.join("Melee.iso"), melee).unwrap();
        std::fs::write(ps2.join("Okami (USA).iso"), ps2_image("BOOT2 = cdrom0:\\SLUS_215.15;1\nVER = 1.00\n")).unwrap();
        std::fs::write(ps2.join("Shadow of the Colossus (USA).chd"), b"compressed").unwrap();
        std::fs::write(pcsx2.join("inis/playtime.dat"), format!("{:<32} {:<20} {:<20}\n", "SLUS-21515", "3600", "1765500000")).unwrap();
        std::fs::write(psp.join("Lumines (USA).iso"), sfo_image("PSP_GAME", "DISC_ID", "ULUS10064")).unwrap();
        std::fs::write(psp.join("Twin A.iso"), sfo_image("PSP_GAME", "DISC_ID", "ULUS10336")).unwrap();
        std::fs::write(psp.join("Twin B.iso"), sfo_image("PSP_GAME", "DISC_ID", "ULUS10336")).unwrap();
        std::fs::write(ppsspp.join("PSP/SYSTEM/ppsspp.ini"), "[PlayTime]\nULUS10064 = 1800,1765500000\nULUS10336 = 600,1765500000\n").unwrap();
        std::fs::write(ps3.join("Demon's Souls (USA).iso"), sfo_image("PS3_GAME", "TITLE_ID", "BLUS30443")).unwrap();
        std::fs::write(ps3.join("Wrong Folder.iso"), sfo_image("PSP_GAME", "TITLE_ID", "BLUS30443")).unwrap();
        std::fs::write(rpcs3.join("GuiConfigs/persistent_settings.dat"), "[Playtime]\nBLUS30443=7200000\n").unwrap();
        let log = |runtime: &str| format!(r#"{{"version": "1.0", "runtime": "{runtime}", "last_played": "2026-01-01 00:00:00"}}"#);
        std::fs::write(logs.join("Snes9x/Chrono Trigger (USA).lrtl"), log("1:00:00")).unwrap();
        std::fs::write(logs.join("bsnes/Chrono Trigger (USA).lrtl"), log("0:30:00")).unwrap();
        std::fs::write(logs.join("Chrono Trigger (USA).lrtl"), log("1:20:00")).unwrap();
        std::fs::write(logs.join("Dolphin/Melee.lrtl"), log("0:30:00")).unwrap();
        std::fs::write(dolphin.join("TimePlayed.ini"), "[TimePlayed]\nGALE01 = 7200000\n").unwrap();
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        for (folder, system) in [(&snes, "snes"), (&gc, "gc"), (&ps2, "ps2"), (&psp, "psp"), (&ps3, "ps3")] {
            conn.execute("INSERT INTO emu_folders (path, system, added_at) VALUES (?1, ?2, 'x')", params![folder.to_string_lossy(), system]).unwrap();
        }
        assert_eq!(scan(&conn).unwrap(), (10, 5));
        let appid = |name: &str| -> String { conn.query_row("SELECT appid FROM emu_games WHERE original LIKE ?1", [format!("{name}%")], |r| r.get(0)).unwrap() };
        let (chrono, melee, okami, lumines, souls) = (appid("Chrono"), appid("Melee"), appid("Okami"), appid("Lumines"), appid("Demon"));
        let session = repo::NewSession { appid: &melee, start: "2026-12-01T20:00:00+00:00", end: "2026-12-01T21:00:00+00:00", minutes: 60.0, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: None };
        repo::append_session(&conn, &session).unwrap();
        let dirs = PlayDirs { retroarch: vec![logs], dolphin: vec![dolphin], duckstation: vec![], pcsx2: vec![pcsx2], ppsspp: vec![ppsspp], rpcs3: vec![rpcs3] };
        let played = played_before(&conn, &dirs).unwrap();
        assert_eq!(played, HashMap::from([(chrono.clone(), 90.0), (melee.clone(), 150.0), (okami.clone(), 60.0), (lumines.clone(), 30.0), (souls.clone(), 120.0)]), "per-core logs add up over a smaller aggregate; RetroArch and Dolphin add up; PCSX2, PPSSPP and RPCS3 by the disc's ID; two images of one ID and a title ID in the wrong folder count for nothing");
        let source = crate::imported_hours::EMULATOR_SOURCE;
        assert_eq!(crate::imported_hours::record_local(&conn, &played, source, "2026-12-12").unwrap(), 5);
        let uuid = repo::current_user(&conn).unwrap();
        let rows = crate::imported_hours::load_by_appid(&conn, &uuid).unwrap();
        assert_eq!((rows[&chrono], rows[&melee]), (1.5, 1.5), "Moth's own hour of Melee is not counted twice");
        assert!(played_before(&conn, &dirs).unwrap().is_empty(), "written once; later play counts through Moth's sessions");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Converts a cooked 2048-byte/sector ISO image into a raw 2352-byte/sector Mode 2/XA Form 1 `.bin` image.
    fn to_raw_mode2(cooked: &[u8]) -> Vec<u8> {
        let mut raw = Vec::new();
        for sector in cooked.chunks(2048) {
            raw.extend_from_slice(&[0u8; 24]);
            raw.extend_from_slice(sector);
            raw.resize(raw.len() + (2352 - 24 - sector.len()), 0);
        }
        raw
    }

    #[test]
    fn duckstation_playtime_is_read_from_cue_and_m3u_discs_and_rpcs3_windows_dirs_are_listed() {
        let dir = temp("duckstation");
        let (ps1, ds) = (dir.join("ps1"), dir.join("duckstation"));
        std::fs::create_dir_all(&ps1).unwrap();
        std::fs::create_dir_all(&ds).unwrap();

        // Single-disc .cue -> raw Mode 2/2352 .bin
        std::fs::write(ps1.join("Castlevania.bin"), to_raw_mode2(&ps2_image("BOOT = cdrom:\\SLUS_000.67;1\r\nTCB = 4\r\n"))).unwrap();
        std::fs::write(ps1.join("Castlevania (USA).cue"), "REM test\r\nFILE \"Castlevania.bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n").unwrap();

        // Multi-disc .m3u -> hidden subfolder .cue -> raw Mode 2/2352 .bin
        let mgs_dir = ps1.join(".discs");
        std::fs::create_dir_all(&mgs_dir).unwrap();
        std::fs::write(mgs_dir.join("MGS1.bin"), to_raw_mode2(&ps2_image("BOOT = cdrom:\\SLUS_005.94;1\r\n"))).unwrap();
        std::fs::write(mgs_dir.join("MGS1.cue"), "FILE \"MGS1.bin\" BINARY\n").unwrap();
        std::fs::write(ps1.join("Metal Gear Solid (USA).m3u"), "# Discs\n.discs/MGS1.cue\n").unwrap();

        // Path traversal in .cue must be refused
        std::fs::write(ps1.join("Escape (USA).cue"), "FILE \"../Castlevania.bin\" BINARY\n").unwrap();

        std::fs::write(
            ds.join("playtime.dat"),
            format!(
                "{:<32} {:<20} {:<20}\r\n{:<32} {:<20} {:<20}\n",
                "SLUS-00067", "2700", "1765500000", "SLUS-00594", "5400", "1765500000"
            ),
        )
        .unwrap();

        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO emu_folders (path, system, added_at) VALUES (?1, 'ps1', 'x')", [ps1.to_string_lossy()]).unwrap();
        scan(&conn).unwrap();
        assert_eq!(ps1_serial_of(&ps1.join("Escape (USA).cue")), None, "parent traversal is refused");

        let appid = |name: &str| -> String { conn.query_row("SELECT appid FROM emu_games WHERE original LIKE ?1", [format!("{name}%")], |r| r.get(0)).unwrap() };
        let (sotn, mgs) = (appid("Castlevania"), appid("Metal Gear"));
        let dirs = PlayDirs { retroarch: vec![], dolphin: vec![], duckstation: vec![ds], pcsx2: vec![], ppsspp: vec![], rpcs3: vec![] };
        let played = played_before(&conn, &dirs).unwrap();
        assert_eq!(played, HashMap::from([(sotn, 45.0), (mgs, 90.0)]));

        let win = rpcs3_config_dirs_for(
            true,
            None,
            Some(Path::new(r"C:\Users\mira")),
            Some(Path::new(r"C:\Users\mira\AppData\Roaming")),
            Some(Path::new(r"C:\Users\mira\AppData\Local")),
            Some(Path::new(r"D:\Emulators\RPCS3")),
        );
        assert!(win.contains(&PathBuf::from(r"C:\Users\mira\AppData\Roaming").join("rpcs3")));
        assert!(win.contains(&PathBuf::from(r"C:\Users\mira\AppData\Local").join("rpcs3")));
        assert!(win.contains(&PathBuf::from(r"D:\Emulators\RPCS3")));
        assert!(win.contains(&PathBuf::from(r"C:\Program Files\RPCS3")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_folder_scan_records_each_game_once_and_drops_files_that_are_gone() {
        let dir = temp("scan");
        std::fs::create_dir_all(dir.join("RPG")).unwrap();
        for f in ["Chrono Trigger (USA).sfc", "RPG/EarthBound (USA).sfc", "Chrono Trigger (USA).srm"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO emu_folders (path, system, added_at) VALUES (?1, 'snes', 'x')", [dir.to_string_lossy()]).unwrap();
        assert_eq!(scan(&conn).unwrap(), (2, 1));
        let g = game(&conn, "emu:snes:chrono-trigger-usa").unwrap().unwrap();
        assert_eq!((g.system, g.original.as_str()), (System::Snes, "Chrono Trigger (USA)"));
        assert!(g.file.ends_with("Chrono Trigger (USA).sfc"));
        assert_eq!(repo::load_local_games(&conn).unwrap().get("emu:snes:earthbound-usa").map(String::as_str), Some("EarthBound"));
        std::fs::remove_file(dir.join("RPG/EarthBound (USA).sfc")).unwrap();
        assert_eq!(scan(&conn).unwrap(), (1, 1));
        assert!(game(&conn, "emu:snes:earthbound-usa").unwrap().is_none());
        assert!(repo::load_local_games(&conn).unwrap().contains_key("emu:snes:earthbound-usa"), "the game and its play stay");
        std::fs::remove_dir_all(dir).ok();
    }

    fn add_folder(conn: &Connection, dir: &Path) {
        conn.execute("INSERT INTO emu_folders (path, system, added_at) VALUES (?1, 'snes', 'x')", [dir.to_string_lossy()]).unwrap();
    }

    fn rows(conn: &Connection) -> Vec<String> {
        let mut stmt = conn.prepare("SELECT appid FROM emu_games ORDER BY appid").unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    }

    #[test]
    fn a_folder_that_is_gone_or_empty_like_an_unplugged_drive_keeps_its_games_and_its_choices() {
        let dir = temp("unmounted");
        std::fs::write(dir.join("Chrono Trigger (USA).sfc"), b"x").unwrap();
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        add_folder(&conn, &dir);
        scan(&conn).unwrap();
        conn.execute("UPDATE emu_games SET emulator = 'retroarch'", []).unwrap();

        std::fs::remove_file(dir.join("Chrono Trigger (USA).sfc")).unwrap();
        conn.execute("UPDATE emu_folders SET was_mount = 1", []).unwrap();
        let report = scan_report(&conn).unwrap();
        assert_eq!(rows(&conn), ["emu:snes:chrono-trigger-usa"], "the mount point is there but empty");
        assert_eq!(report.unavailable, [dir.to_string_lossy().to_string()]);
        assert!(report.note(moth_core::i18n::Lang::English).unwrap().contains("not available right now"));

        let gone = dir.join("missing");
        conn.execute("UPDATE emu_folders SET path = ?1", [gone.to_string_lossy()]).unwrap();
        conn.execute("UPDATE emu_games SET folder = ?1", [gone.to_string_lossy()]).unwrap();
        let report = scan_report(&conn).unwrap();
        assert_eq!((rows(&conn).len(), report.read, report.unavailable.len()), (1, 0, 1), "a folder that isn't there");

        conn.execute("UPDATE emu_folders SET path = ?1", [dir.to_string_lossy()]).unwrap();
        conn.execute("UPDATE emu_games SET folder = ?1", [dir.to_string_lossy()]).unwrap();
        std::fs::write(dir.join("Chrono Trigger (USA).sfc"), b"x").unwrap();
        scan(&conn).unwrap();
        assert_eq!(game(&conn, "emu:snes:chrono-trigger-usa").unwrap().unwrap().emulator, Some(Emulator::RetroArch), "mounted again: the choice is still there");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn deliberately_emptying_a_folder_prunes_it_but_an_emptied_mount_point_does_not() {
        let dir = temp("emptied");
        std::fs::write(dir.join("Chrono Trigger (USA).sfc"), b"x").unwrap();
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        add_folder(&conn, &dir);
        scan_with(&conn, SCAN_FILES, |_| false).unwrap();
        std::fs::remove_file(dir.join("Chrono Trigger (USA).sfc")).unwrap();
        let report = scan_with(&conn, SCAN_FILES, |_| false).unwrap();
        assert!(rows(&conn).is_empty() && report.unavailable.is_empty(), "an ordinary folder the person emptied");

        std::fs::write(dir.join("Chrono Trigger (USA).sfc"), b"x").unwrap();
        scan_with(&conn, SCAN_FILES, |_| true).unwrap();
        std::fs::remove_file(dir.join("Chrono Trigger (USA).sfc")).unwrap();
        let report = scan_with(&conn, SCAN_FILES, |_| false).unwrap();
        assert_eq!((rows(&conn).len(), report.unavailable.len()), (1, 1), "it was a mount and is now a plain empty folder: unplugged");
        let report = scan_with(&conn, SCAN_FILES, |_| true).unwrap();
        assert!(rows(&conn).is_empty() && report.unavailable.is_empty(), "mounted and listing empty: the files were deleted");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn revisions_of_one_game_are_one_row_pointing_at_the_latest_and_counted_once() {
        let dir = temp("revisions");
        for f in ["Chrono Trigger (USA).sfc", "Chrono Trigger (USA) (Rev 1).sfc", "Chrono Trigger (Europe).sfc"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        add_folder(&conn, &dir);
        let report = scan_report(&conn).unwrap();
        assert_eq!(report.games, 2);
        assert_eq!(rows(&conn).len(), 2);
        let usa = game(&conn, "emu:snes:chrono-trigger-usa").unwrap().unwrap();
        assert!(usa.file.ends_with("Chrono Trigger (USA) (Rev 1).sfc"), "{}", usa.file);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_folder_cut_short_by_the_limit_adds_games_but_removes_none() {
        let dir = temp("limit");
        for n in 0..6 {
            std::fs::write(dir.join(format!("Game {n} (USA).sfc")), b"x").unwrap();
        }
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        add_folder(&conn, &dir);
        scan(&conn).unwrap();
        assert_eq!(rows(&conn).len(), 6);
        std::fs::remove_file(dir.join("Game 5 (USA).sfc")).unwrap();
        let report = scan_with_limit(&conn, 3).unwrap();
        assert_eq!(rows(&conn).len(), 6, "games past the limit were not seen, not gone");
        assert_eq!(report.partial.len(), 1);
        assert!(report.note(moth_core::i18n::Lang::English).unwrap().contains("more than Moth reads at once"));
        scan(&conn).unwrap();
        assert_eq!(rows(&conn).len(), 5, "a full read drops the one that is gone");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_walk_cut_short_always_cuts_in_the_same_place() {
        let dir = temp("order");
        std::fs::create_dir_all(dir.join("b")).unwrap();
        std::fs::create_dir_all(dir.join("a")).unwrap();
        for f in ["z.sfc", "a/2.sfc", "a/1.sfc", "b/1.sfc", "m.sfc"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let first = walk_limited(&dir, 4);
        assert!(first.hit_limit && !first.complete);
        assert_eq!(first.files, ["m.sfc", "z.sfc", "a/1.sfc", "a/2.sfc"]);
        assert_eq!(walk_limited(&dir, 4), first);
        let all = walk_limited(&dir, 10);
        assert!(all.complete && all.files.len() == 5);
        std::fs::remove_dir_all(dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_subfolder_that_cannot_be_read_keeps_the_games_it_may_hold() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("unreadable");
        std::fs::create_dir_all(dir.join("RPG")).unwrap();
        std::fs::write(dir.join("RPG/EarthBound (USA).sfc"), b"x").unwrap();
        std::fs::write(dir.join("Chrono Trigger (USA).sfc"), b"x").unwrap();
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        add_folder(&conn, &dir);
        scan(&conn).unwrap();
        std::fs::set_permissions(dir.join("RPG"), std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read_dir(dir.join("RPG")).is_ok() {
            std::fs::set_permissions(dir.join("RPG"), std::fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let report = scan_report(&conn).unwrap();
        std::fs::set_permissions(dir.join("RPG"), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(rows(&conn).len(), 2);
        assert_eq!(report.partial.len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn two_roms_whose_names_have_no_ascii_letters_are_two_games_and_old_ids_stay() {
        let dir = temp("japanese");
        std::fs::write(dir.join("ゲーム A (Japan).sfc"), b"x").unwrap();
        std::fs::write(dir.join("ゲーム B (Japan).sfc"), b"x").unwrap();
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        add_folder(&conn, &dir);
        conn.execute("INSERT INTO emu_games (appid, system, folder, file, original) VALUES ('emu:snes:japan', 'snes', ?1, ?2, 'old')", params![dir.to_string_lossy(), dir.join("ゲーム A (Japan).sfc").to_string_lossy()]).unwrap();
        assert_eq!(scan(&conn).unwrap(), (2, 1));
        let ids = rows(&conn);
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&"emu:snes:japan".to_string()), "the game already stored under the old id keeps it");
        scan(&conn).unwrap();
        assert_eq!(rows(&conn), ids, "idempotent");
        assert_eq!(repo::load_local_games(&conn).unwrap().len(), 2);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn games_scanned_by_an_earlier_moth_keep_their_id_history_and_choice_when_the_slug_rules_grew() {
        for (tag, file) in [("nfc", "Pok\u{e9}mon Emerald (USA).sfc"), ("nfd", "Poke\u{301}mon Emerald (USA).sfc")] {
            let dir = temp(tag);
            std::fs::write(dir.join(file), b"x").unwrap();
            let conn = crate::db::open(Path::new(":memory:")).unwrap();
            let old = emulation::appid(System::Snes, &emulation::legacy_slug("Pok\u{e9}mon Emerald USA", 60, false));
            let old = if tag == "nfd" { emulation::appid(System::Snes, &emulation::legacy_slug("Poke\u{301}mon Emerald USA", 60, false)) } else { old };
            repo::insert_local_game(&conn, &old, if tag == "nfd" { "Poke\u{301}mon Emerald" } else { "Pok\u{e9}mon Emerald" }).unwrap();
            conn.execute("INSERT INTO emu_games (appid, system, folder, file, original, emulator) VALUES (?1, 'snes', ?2, ?3, 'x', 'retroarch')", params![old, dir.to_string_lossy(), dir.join(file).to_string_lossy()]).unwrap();
            add_folder(&conn, &dir);
            scan(&conn).unwrap();
            assert_eq!(rows(&conn), std::slice::from_ref(&old), "{tag}: same id, no duplicate");
            assert_eq!(game(&conn, &old).unwrap().unwrap().emulator, Some(Emulator::RetroArch));
            assert_eq!(repo::load_local_games(&conn).unwrap().len(), 1);
            conn.execute("DELETE FROM emu_games", []).unwrap();
            scan(&conn).unwrap();
            assert_eq!(rows(&conn), std::slice::from_ref(&old), "{tag}: found again by name after its row was lost");
            std::fs::remove_dir_all(dir).ok();
        }
    }

    struct CountingFetcher(std::sync::atomic::AtomicUsize);

    impl crate::art_net::Fetcher for CountingFetcher {
        fn get(&self, _url: &str, _want: crate::art_net::Want) -> crate::art_net::Reply {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            crate::art_net::Reply::NotFound
        }
    }

    #[test]
    fn rom_names_are_sent_only_when_the_lookup_switch_is_known_to_be_on() {
        let art = temp("cover-gate");
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO emu_games (appid, system, folder, file, original) VALUES ('emu:snes:ct', 'snes', '/r', 'ct.sfc', 'Chrono Trigger')", []).unwrap();
        let fetcher = CountingFetcher(Default::default());
        let sent = || fetcher.0.load(std::sync::atomic::Ordering::SeqCst);
        conn.execute("DROP TABLE settings_toggles", []).unwrap();
        assert_eq!(fetch_covers_if_allowed(&conn, &art, &fetcher), 0);
        assert_eq!(sent(), 0, "an unreadable switch sends nothing");
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO emu_games (appid, system, folder, file, original) VALUES ('emu:snes:ct', 'snes', '/r', 'ct.sfc', 'Chrono Trigger')", []).unwrap();
        let user = repo::current_user(&conn).unwrap();
        repo::set_settings_toggle(&conn, &user, "art_lookup", false).unwrap();
        fetch_covers_if_allowed(&conn, &art, &fetcher);
        assert_eq!(sent(), 0, "off sends nothing");
        repo::set_settings_toggle(&conn, &user, "art_lookup", true).unwrap();
        fetch_covers_if_allowed(&conn, &art, &fetcher);
        assert!(sent() > 0, "on sends");
        std::fs::remove_dir_all(art).ok();
    }

    #[test]
    fn a_rescan_keeps_each_games_own_emulator_choice() {
        let dir = temp("keep");
        let other = temp("keep-other");
        std::fs::write(dir.join("Chrono Trigger (USA).sfc"), b"x").unwrap();
        std::fs::write(dir.join("EarthBound (USA).sfc"), b"x").unwrap();
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO emu_folders (path, system, added_at) VALUES (?1, 'snes', 'x')", [dir.to_string_lossy()]).unwrap();
        scan(&conn).unwrap();
        conn.execute("UPDATE emu_games SET emulator = 'retroarch' WHERE appid = 'emu:snes:chrono-trigger-usa'", []).unwrap();
        conn.execute("UPDATE emu_games SET emulator = 'retroarch' WHERE appid = 'emu:snes:earthbound-usa'", []).unwrap();
        let chosen = |conn: &Connection, id: &str| game(conn, id).unwrap().map(|g| g.emulator);
        scan(&conn).unwrap();
        assert_eq!(chosen(&conn, "emu:snes:chrono-trigger-usa"), Some(Some(Emulator::RetroArch)));
        conn.execute("INSERT INTO emu_folders (path, system, added_at) VALUES (?1, 'snes', 'x')", [other.to_string_lossy()]).unwrap();
        scan(&conn).unwrap();
        conn.execute("DELETE FROM emu_folders WHERE path = ?1", [other.to_string_lossy()]).unwrap();
        scan(&conn).unwrap();
        assert_eq!(chosen(&conn, "emu:snes:chrono-trigger-usa"), Some(Some(Emulator::RetroArch)));
        std::fs::remove_file(dir.join("EarthBound (USA).sfc")).unwrap();
        scan(&conn).unwrap();
        assert_eq!(chosen(&conn, "emu:snes:earthbound-usa"), None, "a vanished file is dropped");
        assert_eq!(chosen(&conn, "emu:snes:chrono-trigger-usa"), Some(Some(Emulator::RetroArch)));
        std::fs::remove_dir_all(dir).ok();
        std::fs::remove_dir_all(other).ok();
    }

    #[test]
    fn flatpak_emulators_run_through_flatpak() {
        let run = Run::Flatpak { flatpak: PathBuf::from("/usr/bin/flatpak"), id: "org.DolphinEmu.dolphin-emu" };
        assert_eq!(run.command(), ("/usr/bin/flatpak".to_string(), vec!["run".to_string(), "org.DolphinEmu.dolphin-emu".to_string()]));
    }

    #[test]
    fn retroarch_playlists_discover_game_folders_without_manual_setup() {
        let home = temp("ra-playlists");
        let snes_dir = home.join("ROMs/SNES");
        let gba_dir = home.join("ROMs/GBA");
        std::fs::create_dir_all(&snes_dir).unwrap();
        std::fs::create_dir_all(&gba_dir).unwrap();
        std::fs::write(snes_dir.join("Chrono Trigger (USA).sfc"), b"x").unwrap();
        std::fs::write(gba_dir.join("Metroid Fusion (USA).zip"), b"x").unwrap();

        let native_pl = home.join(".config/retroarch/playlists");
        let flatpak_pl = home.join(".var/app/org.libretro.RetroArch/config/retroarch/playlists");
        std::fs::create_dir_all(&native_pl).unwrap();
        std::fs::create_dir_all(&flatpak_pl).unwrap();

        std::fs::write(
            native_pl.join("Nintendo - Super Nintendo Entertainment System.lpl"),
            serde_json::json!({
                "version": "1.5",
                "items": [{
                    "path": snes_dir.join("Chrono Trigger (USA).sfc").to_string_lossy(),
                    "label": "Chrono Trigger",
                    "core_path": "DETECT",
                    "db_name": "Nintendo - Super Nintendo Entertainment System.lpl"
                }]
            })
            .to_string(),
        )
        .unwrap();

        let legacy = format!(
            "{}#Metroid Fusion (USA).gba\nMetroid Fusion\n/usr/lib/libretro/mgba_libretro.so\nmGBA\nDETECT\nCustom.lpl\n",
            gba_dir.join("Metroid Fusion (USA).zip").display()
        );
        std::fs::write(flatpak_pl.join("Custom.lpl"), legacy).unwrap();

        let mut conn = crate::db::open(Path::new(":memory:")).unwrap();
        let env = crate::installed_scan::Env {
            paths: moth_core::installed::locations::PathEnv {
                os: moth_core::launch::Os::Linux,
                home: Some(home.to_string_lossy().into_owned()),
                vars: Default::default(),
            },
            epic_wine_prefix: None,
            folders: vec![],
            launchers: Default::default(),
            registry: Box::new(crate::installed_scan::NoRegistry),
        };
        let wiping = crate::wiping::Wiping::default();
        crate::installed_run::run_scan(&mut conn, &env, &wiping).unwrap();

        let mut folders = load_folders(&conn).unwrap();
        folders.sort_by(|a, b| a.0.cmp(&b.0));
        let mut expected = vec![
            (canonical_folder_text(&snes_dir.to_string_lossy()), System::Snes),
            (canonical_folder_text(&gba_dir.to_string_lossy()), System::Gba),
        ];
        expected.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(folders, expected);
        assert!(game(&conn, "emu:snes:chrono-trigger-usa").unwrap().is_some());
        assert!(game(&conn, "emu:gba:metroid-fusion-usa").unwrap().is_some());

        remove_folder_in(&conn, &canonical_folder_text(&snes_dir.to_string_lossy())).unwrap();
        crate::installed_run::run_scan(&mut conn, &env, &wiping).unwrap();
        let after = load_folders(&conn).unwrap();
        assert_eq!(after, vec![(canonical_folder_text(&gba_dir.to_string_lossy()), System::Gba)]);

        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn emudeck_finds_non_empty_system_folders_from_default_and_settings_paths() {
        let home = temp("emudeck-auto");
        let snes_dir = home.join("Emulation/roms/snes");
        let empty_ps2 = home.join("Emulation/roms/ps2");
        let sd_gc = home.join("SDCard/Emulation/roms/gc");
        let sd_psx = home.join("SDCard/Emulation/roms/psx");
        std::fs::create_dir_all(&snes_dir).unwrap();
        std::fs::create_dir_all(&empty_ps2).unwrap();
        std::fs::create_dir_all(&sd_gc).unwrap();
        std::fs::create_dir_all(&sd_psx).unwrap();
        std::fs::write(snes_dir.join("Chrono Trigger (USA).sfc"), b"x").unwrap();
        std::fs::write(empty_ps2.join("systeminfo.txt"), b"placeholder").unwrap();
        std::fs::write(sd_gc.join("Melee (USA).rvz"), b"x").unwrap();
        std::fs::write(sd_psx.join("FF7.chd"), b"x").unwrap();

        let cfg_dir = home.join("emudeck");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::write(cfg_dir.join("settings.sh"), "export romsPath=\"$HOME/SDCard/Emulation/roms\"\n").unwrap();

        let mut conn = crate::db::open(Path::new(":memory:")).unwrap();
        let env = crate::installed_scan::Env {
            paths: moth_core::installed::locations::PathEnv {
                os: moth_core::launch::Os::Linux,
                home: Some(home.to_string_lossy().into_owned()),
                vars: Default::default(),
            },
            epic_wine_prefix: None,
            folders: vec![],
            launchers: Default::default(),
            registry: Box::new(crate::installed_scan::NoRegistry),
        };
        let wiping = crate::wiping::Wiping::default();
        crate::installed_run::run_scan(&mut conn, &env, &wiping).unwrap();

        let mut folders = load_folders(&conn).unwrap();
        folders.sort_by(|a, b| a.0.cmp(&b.0));
        let mut expected = vec![
            (canonical_folder_text(&snes_dir.to_string_lossy()), System::Snes),
            (canonical_folder_text(&sd_gc.to_string_lossy()), System::Gc),
            (canonical_folder_text(&sd_psx.to_string_lossy()), System::Ps1),
        ];
        expected.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(folders, expected);
        assert!(game(&conn, "emu:snes:chrono-trigger-usa").unwrap().is_some());
        assert!(game(&conn, "emu:gc:melee-usa").unwrap().is_some());
        assert!(game(&conn, "emu:ps1:ff7").unwrap().is_some());

        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn es_de_finds_non_empty_system_folders_from_xml_settings_and_default_roms() {
        let home = temp("esde-auto");
        let nds_dir = home.join("ROMs/nds");
        let empty_ps3 = home.join("ROMs/ps3");
        let psp_dir = home.join("DeckROMs/psp");
        std::fs::create_dir_all(&nds_dir).unwrap();
        std::fs::create_dir_all(&empty_ps3).unwrap();
        std::fs::create_dir_all(&psp_dir).unwrap();
        std::fs::write(nds_dir.join("Mario Kart DS (USA).nds"), b"x").unwrap();
        std::fs::write(empty_ps3.join("readme.txt"), b"empty").unwrap();
        std::fs::write(psp_dir.join("Lumines (USA).cso"), b"x").unwrap();

        let flatpak_cfg = home.join(".var/app/org.es_de.frontend/config/ES-DE/settings");
        std::fs::create_dir_all(&flatpak_cfg).unwrap();
        std::fs::write(
            flatpak_cfg.join("es_settings.xml"),
            "<?xml version=\"1.0\"?>\n<string name=\"ROMDirectory\" value=\"~/DeckROMs\" />\n",
        )
        .unwrap();

        let mut conn = crate::db::open(Path::new(":memory:")).unwrap();
        let env = crate::installed_scan::Env {
            paths: moth_core::installed::locations::PathEnv {
                os: moth_core::launch::Os::Linux,
                home: Some(home.to_string_lossy().into_owned()),
                vars: Default::default(),
            },
            epic_wine_prefix: None,
            folders: vec![],
            launchers: Default::default(),
            registry: Box::new(crate::installed_scan::NoRegistry),
        };
        let wiping = crate::wiping::Wiping::default();
        crate::installed_run::run_scan(&mut conn, &env, &wiping).unwrap();

        let mut folders = load_folders(&conn).unwrap();
        folders.sort_by(|a, b| a.0.cmp(&b.0));
        let mut expected = vec![
            (canonical_folder_text(&nds_dir.to_string_lossy()), System::Nds),
            (canonical_folder_text(&psp_dir.to_string_lossy()), System::Psp),
        ];
        expected.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(folders, expected);
        assert!(game(&conn, "emu:nds:mario-kart-ds-usa").unwrap().is_some());
        assert!(game(&conn, "emu:psp:lumines-usa").unwrap().is_some());

        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn resolve_sibling_allows_colons_in_unix_names_and_blocks_drive_prefixes() {
        let base = Path::new("/roms/ps1/Castlevania.cue");
        assert_eq!(
            resolve_sibling(base, "Castlevania: Symphony of the Night.bin"),
            Some(PathBuf::from("/roms/ps1/Castlevania: Symphony of the Night.bin"))
        );
        assert_eq!(resolve_sibling(base, r"C:\secret\disc.bin"), None);
        assert_eq!(resolve_sibling(base, "C:disc.bin"), None);
        assert_eq!(resolve_sibling(base, "../escape.bin"), None);
    }

    #[test]
    fn duckstation_sums_multi_disc_m3u_playtime_across_all_discs() {
        let roms = temp("ds-m3u");
        let ds = temp("ds-data");
        let discs = roms.join(".discs");
        std::fs::create_dir_all(&discs).unwrap();
        std::fs::write(discs.join("FF7 (Disc 1).bin"), to_raw_mode2(&ps2_image("BOOT = cdrom:\\SCUS_941.63;1\r\n"))).unwrap();
        std::fs::write(discs.join("FF7 (Disc 2).bin"), to_raw_mode2(&ps2_image("BOOT = cdrom:\\SCUS_941.64;1\r\n"))).unwrap();
        std::fs::write(discs.join("FF7 (Disc 1).cue"), "FILE \"FF7 (Disc 1).bin\" BINARY\n").unwrap();
        std::fs::write(discs.join("FF7 (Disc 2).cue"), "FILE \"FF7 (Disc 2).bin\" BINARY\n").unwrap();
        std::fs::write(roms.join("FF7.m3u"), ".discs/FF7 (Disc 1).cue\n.discs/FF7 (Disc 2).cue\n").unwrap();
        std::fs::write(
            ds.join("playtime.dat"),
            format!("{:<32} {:<20} {:<20}\n{:<32} {:<20} {:<20}\n", "SCUS-94163", "3600", "1765500000", "SCUS-94164", "1800", "1765500000"),
        )
        .unwrap();

        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO emu_folders (path, system, added_at) VALUES (?1, 'ps1', 'x')", [roms.to_string_lossy()]).unwrap();
        scan(&conn).unwrap();
        let dirs = PlayDirs { retroarch: vec![], dolphin: vec![], duckstation: vec![ds.clone()], pcsx2: vec![], ppsspp: vec![], rpcs3: vec![] };
        let played = played_before(&conn, &dirs).unwrap();
        assert_eq!(played.get("emu:ps1:ff7").copied(), Some(90.0), "both Disc 1 (60m) and Disc 2 (30m) should sum");

        std::fs::remove_dir_all(roms).ok();
        std::fs::remove_dir_all(ds).ok();
    }

    #[test]
    fn retroarch_playlist_subfolder_under_emudeck_parent_is_not_registered_twice() {
        let home = temp("ra-emudeck-parent");
        let psx_dir = home.join("Emulation/roms/psx");
        let ff7_sub = psx_dir.join("FF7");
        std::fs::create_dir_all(&ff7_sub).unwrap();
        std::fs::write(ff7_sub.join("FF7 (USA).chd"), b"x").unwrap();

        let pl_dir = home.join(".config/retroarch/playlists");
        std::fs::create_dir_all(&pl_dir).unwrap();
        std::fs::write(
            pl_dir.join("Sony - PlayStation.lpl"),
            serde_json::json!({
                "version": "1.5",
                "items": [{
                    "path": ff7_sub.join("FF7 (USA).chd").to_string_lossy(),
                    "label": "FF7",
                    "core_path": "DETECT",
                    "db_name": "Sony - PlayStation.lpl"
                }]
            })
            .to_string(),
        )
        .unwrap();

        let mut conn = crate::db::open(Path::new(":memory:")).unwrap();
        let env = crate::installed_scan::Env {
            paths: moth_core::installed::locations::PathEnv {
                os: moth_core::launch::Os::Linux,
                home: Some(home.to_string_lossy().into_owned()),
                vars: Default::default(),
            },
            epic_wine_prefix: None,
            folders: vec![],
            launchers: Default::default(),
            registry: Box::new(crate::installed_scan::NoRegistry),
        };
        let wiping = crate::wiping::Wiping::default();
        crate::installed_run::run_scan(&mut conn, &env, &wiping).unwrap();

        let folders = load_folders(&conn).unwrap();
        assert_eq!(folders, vec![(canonical_folder_text(&psx_dir.to_string_lossy()), System::Ps1)]);
        assert!(game(&conn, "emu:ps1:ff7-usa").unwrap().is_some());
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn retroarch_only_playlist_deduplicates_child_folder_under_parent() {
        let home = temp("ra-parent-child");
        let psx_dir = home.join("CustomROMs/psx");
        let ff7_sub = psx_dir.join("FF7");
        std::fs::create_dir_all(&ff7_sub).unwrap();
        std::fs::write(psx_dir.join("Crash (USA).chd"), b"x").unwrap();
        std::fs::write(ff7_sub.join("FF7 (USA).chd"), b"x").unwrap();

        let pl_dir = home.join(".config/retroarch/playlists");
        std::fs::create_dir_all(&pl_dir).unwrap();
        // Put the deeper child entry BEFORE the parent entry to test shallowest-first ordering.
        std::fs::write(
            pl_dir.join("Sony - PlayStation.lpl"),
            serde_json::json!({
                "version": "1.5",
                "items": [
                    {
                        "path": ff7_sub.join("FF7 (USA).chd").to_string_lossy(),
                        "label": "FF7",
                        "core_path": "DETECT",
                        "db_name": "Sony - PlayStation.lpl"
                    },
                    {
                        "path": psx_dir.join("Crash (USA).chd").to_string_lossy(),
                        "label": "Crash",
                        "core_path": "DETECT",
                        "db_name": "Sony - PlayStation.lpl"
                    }
                ]
            })
            .to_string(),
        )
        .unwrap();

        let mut conn = crate::db::open(Path::new(":memory:")).unwrap();
        let env = crate::installed_scan::Env {
            paths: moth_core::installed::locations::PathEnv {
                os: moth_core::launch::Os::Linux,
                home: Some(home.to_string_lossy().into_owned()),
                vars: Default::default(),
            },
            epic_wine_prefix: None,
            folders: vec![],
            launchers: Default::default(),
            registry: Box::new(crate::installed_scan::NoRegistry),
        };
        let wiping = crate::wiping::Wiping::default();
        crate::installed_run::run_scan(&mut conn, &env, &wiping).unwrap();

        let folders = load_folders(&conn).unwrap();
        assert_eq!(folders, vec![(canonical_folder_text(&psx_dir.to_string_lossy()), System::Ps1)]);
        assert!(game(&conn, "emu:ps1:crash-usa").unwrap().is_some());
        assert!(game(&conn, "emu:ps1:ff7-usa").unwrap().is_some());
        std::fs::remove_dir_all(home).ok();
    }
}



