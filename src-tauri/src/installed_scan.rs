//! Finds installed games by reading each launcher's own install records. Read-only: nothing here
//! writes to a launcher's files, opens the network or follows a symlink out of a game folder, and a
//! location that is missing, unreadable or malformed is skipped. The environment (home folder,
//! variables, the Windows registry, the OS) is passed in, so every OS is testable on any machine.
//! See src-tauri/README.md "Installed games".

use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use moth_core::installed::locations::{locations, Locations, PathEnv};
use moth_core::installed::{epic, folders, itch as itch_core, registry, vdf, xbox as xbox_core};
use moth_core::installed::{Found, Source};
use moth_core::launch::Os;
use moth_core::stores::Store;
use rusqlite::{Connection, OpenFlags};

use crate::launchers::DiscoveredGame;

/// A launcher file bigger than this is not read: real manifests are a few KB.
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 5000;

/// The Windows registry, as far as the scanner needs it: `reg query <key> <args>`'s text.
pub trait Registry: Send + Sync {
    fn query(&self, key: &str, args: &[&str]) -> Option<String>;
}

pub struct NoRegistry;

impl Registry for NoRegistry {
    fn query(&self, _key: &str, _args: &[&str]) -> Option<String> {
        None
    }
}

#[cfg(windows)]
pub struct RegExe;

#[cfg(windows)]
impl Registry for RegExe {
    fn query(&self, key: &str, args: &[&str]) -> Option<String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("reg").arg("query").arg(key).args(args).creation_flags(CREATE_NO_WINDOW).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

pub struct Env {
    pub paths: PathEnv,
    pub registry: Box<dyn Registry>,
    /// The wine prefix the Epic launcher runs in (Linux), if Moth was told one.
    pub epic_wine_prefix: Option<String>,
    /// Folders added in Settings, already validated.
    pub folders: Vec<String>,
    /// Heroic's and Lutris's switches and chosen folders (Settings → Stores, Phase 14a2).
    pub launchers: crate::launcher_places::LauncherPrefs,
}

fn current_os() -> Os {
    if cfg!(target_os = "windows") {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::Mac
    } else {
        Os::Linux
    }
}

#[cfg(windows)]
fn system_registry() -> Box<dyn Registry> {
    Box::new(RegExe)
}

#[cfg(not(windows))]
fn system_registry() -> Box<dyn Registry> {
    Box::new(NoRegistry)
}

impl Env {
    pub fn from_process(epic_wine_prefix: Option<String>, folders: Vec<String>) -> Env {
        let os = current_os();
        let home_var = if os == Os::Windows { "USERPROFILE" } else { "HOME" };
        let vars: BTreeMap<String, String> = PathEnv::VARS.iter().filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v))).collect();
        let home = std::env::var(home_var).ok().filter(|h| !h.is_empty());
        Env { paths: PathEnv { os, home, vars }, registry: system_registry(), epic_wine_prefix, folders, launchers: Default::default() }
    }
}

#[derive(Default)]
pub struct Scan {
    pub found: Vec<Found>,
    /// How many locations existed and were read; zero means the scan learned nothing.
    pub readable: usize,
    /// The sources with at least one location read.
    pub read: HashSet<Source>,
    /// The sources with a location that exists but could not be read (or only part of it could): what they showed before stays.
    pub failed: HashSet<Source>,
    /// Folders a launcher lists that are not there now (an unplugged drive): installs under them stay.
    pub unreachable: Vec<String>,
    /// Sources whose full list of places is unknown: only installs under these folders may be taken back.
    pub confined: Vec<(Source, Vec<String>)>,
}

impl Scan {
    fn read_ok(&mut self, source: Source) {
        self.readable += 1;
        self.read.insert(source);
    }

    fn read_failed(&mut self, source: Source) {
        self.failed.insert(source);
    }

    /// What this scan may take back: only a source it read whole removes its own installs.
    pub fn removable(&self) -> crate::installed_store::Removable {
        crate::installed_store::Removable::Sources { sources: self.read.difference(&self.failed).copied().collect(), keep_under: self.unreachable.clone(), confined: self.confined.clone() }
    }
}

static SKIPPED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Missing locations are the normal case (most people use one launcher); say so once, at debug.
fn skipped_once(what: &str, path: &Path) {
    let key = format!("{what}:{}", path.display());
    let mut seen = SKIPPED.lock().unwrap_or_else(|e| e.into_inner());
    if seen.get_or_insert_with(HashSet::new).insert(key) {
        log::debug!("installed scan: {what} not readable at {}", path.display());
    }
}

/// Checked before opening: opening a FIFO or a device would block the scan, and `metadata` follows
/// a link so a link to one is refused as well.
fn is_regular_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file())
}

/// A launcher file as text; `None` if it is missing, not a regular file, or over the cap.
pub fn read_capped(path: &Path) -> Option<String> {
    if !is_regular_file(path) {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_FILE_BYTES).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

/// The last `max` bytes of a launcher's append-only log as text (the newest lines); `None` if it
/// is missing or not a regular file. A partial first line is the parser's to drop.
pub fn read_tail(path: &Path, max: u64) -> Option<String> {
    use std::io::{Seek, SeekFrom};
    if !is_regular_file(path) {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok().filter(|m| m.is_file())?.len();
    if len > max {
        file.seek(SeekFrom::Start(len - max)).ok()?;
    }
    let mut bytes = Vec::new();
    file.take(max).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The directories directly inside `dir`, by name. Symlinks are not followed, so a link cannot lead
/// the scan out of the folder.
pub fn child_dirs(dir: &Path) -> Option<Vec<(String, PathBuf)>> {
    let mut out: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .take(MAX_ENTRIES)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    out.sort();
    Some(out)
}

fn files_named(dir: &Path, wanted: impl Fn(&str) -> bool) -> Option<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .take(MAX_ENTRIES)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()) && wanted(&e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect();
    out.sort();
    Some(out)
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn unique_dirs(candidates: impl IntoIterator<Item = String>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    candidates.into_iter().map(PathBuf::from).filter(|p| p.is_dir()).filter(|p| seen.insert(std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()))).collect()
}

/// A folder name inside `steamapps/common`: one normal component, never an absolute path or `..`.
fn is_plain_folder_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!((parts.next(), parts.next()), (Some(std::path::Component::Normal(_)), None)) && !name.contains(['/', '\\'])
}

fn steam_app(manifest: &str, steamapps: &Path) -> Option<Found> {
    let app = vdf::app_manifest(manifest)?;
    if !is_plain_folder_name(&app.installdir) {
        return None;
    }
    let dir = steamapps.join("common").join(&app.installdir);
    (app.fully_installed() && !app.is_tool() && dir.is_dir()).then(|| Found::with_id(Source::Steam, Store::Steam, app.appid, app.name, Some(text(&dir))))
}

/// The installs in one library, or `None` when its manifests could not all be read.
fn steam_library(lib: &Path) -> Option<Vec<Found>> {
    let steamapps = lib.join("steamapps");
    let Some(manifests) = files_named(&steamapps, |n| n.starts_with("appmanifest_") && n.ends_with(".acf")) else {
        skipped_once("steam library", lib);
        return None;
    };
    let texts: Vec<Option<String>> = manifests.iter().map(|m| read_capped(m)).collect();
    let complete = texts.iter().all(Option::is_some);
    let found = texts.iter().flatten().filter_map(|t| steam_app(t, &steamapps)).collect();
    complete.then_some(found)
}

pub(crate) fn steam_roots(env: &Env, loc: &Locations) -> Vec<PathBuf> {
    let from_registry = env.registry.query(r"HKCU\Software\Valve\Steam", &["/v", "SteamPath"]).and_then(|t| registry::single_value(&t, "SteamPath"));
    unique_dirs(loc.steam_roots.iter().cloned().chain(from_registry))
}

/// Distinct installed app manifests across the roots and every library folder they list.
pub(crate) fn steam_manifest_count(roots: &[PathBuf]) -> u32 {
    let listed = roots.iter().filter_map(|r| read_capped(&r.join("steamapps").join("libraryfolders.vdf"))).flat_map(|t| vdf::library_paths(&t));
    let libraries = unique_dirs(roots.iter().map(|r| text(r)).chain(listed));
    let manifests: HashSet<std::ffi::OsString> = libraries.iter().filter_map(|l| files_named(&l.join("steamapps"), |n| n.starts_with("appmanifest_") && n.ends_with(".acf"))).flatten().filter_map(|m| m.file_name().map(ToOwned::to_owned)).collect();
    manifests.len().try_into().unwrap_or(u32::MAX)
}

/// Steam is on this computer: one of the roots the scan reads holds `steamapps/`.
pub fn steam_found(env: &Env) -> bool {
    steam_roots(env, &locations(&env.paths)).iter().any(|root| root.join("steamapps").is_dir())
}

fn steam(env: &Env, loc: &Locations, scan: &mut Scan) {
    let mut libraries: Vec<String> = Vec::new();
    let mut listed: Vec<String> = Vec::new();
    let mut listing_known = true;
    for root in steam_roots(env, loc) {
        scan.read_ok(Source::Steam);
        libraries.push(text(&root));
        let list_text = read_capped(&root.join("steamapps").join("libraryfolders.vdf")).filter(|t| vdf::parse(t).get("libraryfolders").is_some());
        listing_known &= list_text.is_some();
        let list = vdf::library_paths(&list_text.unwrap_or_default());
        listed.extend(list.iter().cloned());
        libraries.extend(list);
    }
    scan.unreachable.extend(listed.into_iter().filter(|l| !Path::new(l).is_dir()));
    if !listing_known {
        scan.confined.push((Source::Steam, libraries.clone()));
    }
    let mut seen = HashSet::new();
    for lib in unique_dirs(libraries) {
        if seen.insert(std::fs::canonicalize(&lib).unwrap_or_else(|_| lib.clone())) {
            match steam_library(&lib) {
                Some(found) => scan.found.extend(found),
                None => scan.read_failed(Source::Steam),
            }
        }
    }
}

/// The installs in a manifests folder, or `None` when the folder or one of its manifests could not be read.
fn epic_manifests(dir: &Path) -> Option<Vec<Found>> {
    let Some(items) = files_named(dir, |n| n.ends_with(".item")) else {
        skipped_once("epic manifests", dir);
        return None;
    };
    let texts: Vec<Option<String>> = items.iter().map(|p| read_capped(p)).collect();
    let complete = texts.iter().all(Option::is_some);
    let found = texts.iter().flatten().filter_map(|t| epic::item(t)).filter(|f| f.path.as_deref().is_some_and(|p| Path::new(p).is_dir())).collect();
    complete.then_some(found)
}

/// The installs Epic's manifest in a Wine prefix lists, or `None` when the manifest is over its cap, unreadable or not JSON.
fn epic_wine(prefix: &str) -> Option<Vec<Found>> {
    let dirs = crate::fetch::epic_installed_dirs_read(Some(prefix))?;
    Some(
        dirs.into_iter()
            .map(|(id, dir)| {
                let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| id.clone());
                Found::with_id(Source::Epic, Store::Epic, id, name, Some(text(&dir)))
            })
            .collect(),
    )
}

fn epic_native(file: &Path) -> Option<Vec<Found>> {
    let installs = epic::native_installations(&read_tail(file, epic::NATIVE_MAX_BYTES as u64)?);
    Some(installs.iter().map(epic::NativeInstall::found).filter(|f| f.path.as_deref().is_some_and(|p| Path::new(p).is_dir())).collect())
}

fn epic(env: &Env, loc: &Locations, scan: &mut Scan) {
    let mut seen = HashSet::new();
    for file in loc.epic_native.iter().filter(|f| seen.insert(f.as_str())).map(PathBuf::from) {
        match epic_native(&file) {
            Some(found) => {
                scan.read_ok(Source::Epic);
                scan.found.extend(found);
            }
            None => {
                skipped_once("epic launcher installations", &file);
                if file.exists() {
                    scan.read_failed(Source::Epic);
                }
            }
        }
    }
    for dir in unique_dirs(loc.epic_manifests.iter().cloned()) {
        match epic_manifests(&dir) {
            Some(found) => {
                scan.read_ok(Source::Epic);
                scan.found.extend(found);
            }
            None => scan.read_failed(Source::Epic),
        }
    }
    if let Some(prefix) = env.epic_wine_prefix.as_deref().filter(|p| Path::new(p).is_dir()) {
        match epic_wine(prefix) {
            Some(found) => {
                scan.read_ok(Source::Epic);
                scan.found.extend(found);
            }
            None => scan.read_failed(Source::Epic),
        }
    }
}

fn gog(env: &Env, loc: &Locations, scan: &mut Scan) {
    if let Some(out) = env.registry.query(registry::GOG_KEY, &["/s"]) {
        scan.read_ok(Source::Gog);
        scan.found.extend(registry::gog_games(&registry::parse_reg_query(&out)).into_iter().filter(|f| f.path.as_deref().is_some_and(|p| Path::new(p).is_dir())));
    }
    for dir in unique_dirs(loc.gog_folders.iter().cloned()) {
        let Some(children) = child_dirs(&dir) else {
            scan.read_failed(Source::Gog);
            continue;
        };
        scan.read_ok(Source::Gog);
        for (name, path) in children {
            scan.found.push(Found::named(Source::Gog, moth_core::installed::matcher::folder_game_name(name.trim_end_matches(".app")), Some(text(&path))));
        }
    }
}

/// `file:` URI for a read-only, immutable open: SQLite then never creates a journal or `-shm` file
/// next to the launcher's database.
pub fn sqlite_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file:");
    if !raw.starts_with('/') {
        out.push('/');
    }
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out.push_str("?mode=ro&immutable=1");
    out
}

fn butler_rows(db: &Path) -> Option<Vec<itch_core::CaveRow>> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(sqlite_uri(db), flags).ok()?;
    let mut stmt = conn.prepare(itch_core::CAVES_SQL).ok()?;
    let rows = stmt
        .query_map([], |r| Ok(itch_core::CaveRow { game_id: r.get(0)?, title: r.get(1)?, location: r.get(2)?, folder: r.get(3)? }))
        .ok()?
        .flatten()
        .take(MAX_ENTRIES)
        .collect();
    Some(rows)
}

fn itch(loc: &Locations, scan: &mut Scan) {
    for dir in unique_dirs(loc.itch.iter().cloned()) {
        let db = dir.join("db").join("butler.db");
        match butler_rows(&db) {
            Some(rows) => {
                scan.read_ok(Source::Itch);
                scan.found.extend(itch_core::installs(&rows).into_iter().filter(|f| f.path.as_deref().is_none_or(|p| Path::new(p).is_dir())));
            }
            None => {
                skipped_once("itch database", &db);
                if db.exists() {
                    scan.read_failed(Source::Itch);
                }
            }
        }
    }
}

/// The game in an Xbox folder, or `Err` when its config is there but cut off with no title yet (the
/// Xbox app rewriting it): the folder's own name could miss the game or name another one, so the folder
/// is unknown for this scan.
fn xbox_game(name: &str, path: &Path) -> Result<Option<Found>, ()> {
    let content = path.join("Content");
    let config = ["MicrosoftGame.config", "appxmanifest.xml"].iter().find_map(|f| read_capped(&content.join(f)));
    let found = xbox_core::game(name, &text(path), config.as_deref());
    match config {
        Some(config) if found.is_some() && xbox_core::display_name(&config).is_none() && xbox_core::cut_off(&config) => Err(()),
        _ => Ok(found),
    }
}

/// A folder whose config is mid-rewrite makes the Xbox source read only in part: its installs stay as
/// they were and nothing is added for that folder until a later scan reads it whole.
fn xbox(loc: &Locations, scan: &mut Scan) {
    for root in unique_dirs(loc.xbox.iter().cloned()) {
        let Some(children) = child_dirs(&root) else {
            scan.read_failed(Source::Xbox);
            continue;
        };
        scan.read_ok(Source::Xbox);
        for (name, path) in &children {
            match xbox_game(name, path) {
                Ok(found) => scan.found.extend(found),
                Err(()) => {
                    skipped_once("Xbox game config", path);
                    scan.read_failed(Source::Xbox);
                }
            }
        }
    }
}

fn from_launcher(source: Source, g: DiscoveredGame) -> Found {
    if matches!(source, Source::Bottles | Source::Faugus) {
        let exe = g
            .executable
            .as_deref()
            .and_then(|e| Path::new(e).file_name())
            .and_then(|n| n.to_str())
            .map(str::to_string);
        return Found { source, store: None, ids: vec![], name: g.name, path: g.directory, exe };
    }
    let store = Store::of(&g.appid);
    Found { source, store: Some(store), ids: vec![moth_core::stores::external_id(&g.appid).to_string()], name: g.name, path: g.directory, exe: None }
}

fn launchers(env: &Env, scan: &mut Scan) {
    use moth_core::installed::launchers::Launcher;
    let exclude: Vec<String> = env.epic_wine_prefix.iter().cloned().collect();
    for found in crate::launcher_places::discover(&env.paths, &env.launchers, &exclude, false) {
        let source = match found.launcher {
            Launcher::Heroic => Source::Heroic,
            Launcher::Lutris => Source::Lutris,
            Launcher::Bottles => Source::Bottles,
            Launcher::Faugus => Source::Faugus,
        };
        if !found.read_ok {
            skipped_once("launcher records", &found.place);
            scan.read_failed(source);
            continue;
        }
        scan.read_ok(source);
        scan.found.extend(found.games.into_iter().map(|g| from_launcher(source, g)));
    }
}

fn user_folders(env: &Env, scan: &mut Scan) {
    for root in &env.folders {
        let Some(children) = child_dirs(Path::new(root)) else {
            skipped_once("game folder", Path::new(root));
            scan.read_failed(Source::Folder);
            continue;
        };
        scan.read_ok(Source::Folder);
        let names: Vec<String> = children.into_iter().map(|(n, _)| n).collect();
        scan.found.extend(folders::games_in(root, &names));
    }
}

/// Everything installed that the launchers and folders report, most trusted source first.
pub fn scan(env: &Env) -> Scan {
    let loc = locations(&env.paths);
    let mut scan = Scan::default();
    steam(env, &loc, &mut scan);
    epic(env, &loc, &mut scan);
    gog(env, &loc, &mut scan);
    itch(&loc, &mut scan);
    xbox(&loc, &mut scan);
    launchers(env, &mut scan);
    user_folders(env, &mut scan);
    scan
}

/// The text rules for a resolved folder path: the Windows verbatim prefix (`\\?\C:\...`, what
/// `canonicalize` returns there) is dropped first, then system and home folders are refused.
/// Returns the path text to store. Pure, so it is tested with Windows-style text on any OS.
pub(crate) fn check_resolved_text(resolved: &str, home: Option<&str>) -> Result<String, folders::Problem> {
    let shown = strip_verbatim(resolved);
    let home = home.map(strip_verbatim);
    folders::check_text(&shown, home.as_deref())?;
    Ok(shown)
}

/// A folder the person chose, made safe to store: resolved past symlinks and `..`, a real readable
/// directory, and not a system or home folder. Returns the resolved path.
pub fn check_folder(chosen: &Path, home: Option<&str>) -> Result<String, folders::Problem> {
    use folders::Problem;
    let resolved = std::fs::canonicalize(chosen).map_err(|_| Problem::Missing)?;
    if !resolved.is_dir() {
        return Err(Problem::NotAFolder);
    }
    let home = home.map(|h| std::fs::canonicalize(h).map(|p| text(&p)).unwrap_or_else(|_| h.to_string()));
    let shown = check_resolved_text(&text(&resolved), home.as_deref())?;
    std::fs::read_dir(&resolved).map_err(|_| Problem::Unreadable)?;
    Ok(shown)
}

pub(crate) fn strip_verbatim(path: &str) -> String {
    match path.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.to_string(),
        Some(rest) => rest.strip_prefix("UNC\\").map_or_else(|| path.to_string(), |unc| format!(r"\\{unc}")),
        None => path.to_string(),
    }
}

#[cfg(test)]
pub(crate) mod tests;
