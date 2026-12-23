use crate::ipc::IpcResult;
use moth_core::phone_usage::{suggest, InstalledApp};
use moth_core::phone_match::{found_apps, found_count, hours_by_package, FoundInput, LibraryIndex, LibraryName, PhoneFoundApp};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use tauri::{Manager, State};

use crate::commands::AppState;

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PhoneApp {
    pub package: String,
    pub label: String,
    pub game: bool,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PhoneGame {
    pub package: String,
    pub label: String,
    pub appid: String,
    pub name: String,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PhoneLibraryGame {
    pub appid: String,
    pub name: String,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PhoneGamesView {
    pub available: bool,
    pub usage_access: bool,
    pub mapped: Vec<PhoneGame>,
    pub suggestions: Vec<PhoneGame>,
    pub apps: Vec<PhoneApp>,
    pub games: Vec<PhoneLibraryGame>,
}

/// The Library's "Found on this phone" row and sheet.
#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PhoneFoundView {
    pub available: bool,
    pub usage_access: bool,
    /// Apps that look like games and are neither added nor dismissed: the row's number.
    pub count: u32,
    /// "Found on this phone · 3".
    pub count_label: String,
    /// Every app the sheet lists, games first; non-games come unticked (`ticked: false`).
    pub apps: Vec<PhoneFoundApp>,
    /// Apps taken off the list with "Not games"; `restore_phone_apps` brings them back.
    pub dismissed: Vec<PhoneApp>,
}

/// What to do with one ticked app.
#[derive(Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PhoneChoice {
    /// Phone play counts for this existing library game, next to its PC hours.
    SameGame { appid: String },
    /// A new local game is created and the app is paired with it.
    NewGame,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PhoneAddItem {
    pub package: String,
    pub label: String,
    pub choice: PhoneChoice,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PhoneAddResult {
    pub joined: u32,
    pub created: u32,
    /// Packages that could not be added, each with the reason.
    pub failed: Vec<PhoneAddFailure>,
    /// "Added 3 games".
    pub toast: String,
    pub found: PhoneFoundView,
    pub library: moth_core::library_view::LibraryView,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PhoneAddFailure {
    pub package: String,
    pub reason: String,
}

#[cfg(target_os = "android")]
mod platform {
    use super::InstalledApp;
    use crate::android_bridge as bridge;

    pub const AVAILABLE: bool = true;
    pub fn usage_access() -> bool {
        bridge::has_usage_access().unwrap_or(false)
    }
    pub fn installed() -> Vec<InstalledApp> {
        bridge::installed_apps().unwrap_or_default()
    }
    pub fn open_settings() -> anyhow::Result<()> {
        bridge::open_usage_settings()
    }
    pub fn provider(packages: Vec<String>) -> Box<dyn crate::phone_usage::UsageProvider> {
        Box::new(bridge::AndroidUsage { packages })
    }
    pub fn watch(packages: &[String]) {
        let _ = bridge::watch_packages(packages);
    }
    pub fn forget() {
        let _ = bridge::forget_usage();
    }
    pub fn icon(package: &str) -> Option<Vec<u8>> {
        bridge::app_icon(package)
    }
}

#[cfg(not(target_os = "android"))]
mod platform {
    use super::InstalledApp;

    pub const AVAILABLE: bool = false;
    pub fn usage_access() -> bool {
        false
    }
    pub fn installed() -> Vec<InstalledApp> {
        Vec::new()
    }
    pub fn open_settings() -> anyhow::Result<()> {
        anyhow::bail!("this device does not track phone play")
    }
    pub fn watch(_: &[String]) {}
    pub fn forget() {}
    pub fn icon(_: &str) -> Option<Vec<u8>> {
        None
    }
    pub fn provider(_: Vec<String>) -> Box<dyn crate::phone_usage::UsageProvider> {
        struct Nothing;
        impl crate::phone_usage::UsageProvider for Nothing {
            fn events(&self, _: i64, _: i64) -> anyhow::Result<Vec<moth_core::phone_usage::UsageEvent>> {
                Ok(Vec::new())
            }
        }
        Box::new(Nothing)
    }
}

fn labels(apps: &[InstalledApp], package: &str) -> String {
    apps.iter().find(|a| a.package == package).map_or_else(|| package.to_string(), |a| a.label.clone())
}

pub(crate) fn build_view(conn: &rusqlite::Connection) -> anyhow::Result<PhoneGamesView> {
    let apps = if platform::AVAILABLE { platform::installed() } else { Vec::new() };
    let games: Vec<(String, String)> = crate::backup::all_games(conn)?.into_iter().map(|g| (g.appid, g.name)).collect();
    let name_of = |appid: &str| games.iter().find(|(a, _)| a == appid).map(|(_, n)| n.clone()).unwrap_or_default();
    let mapped_now = crate::phone_usage::mapped_packages(conn)?;
    let mapped = mapped_now.iter().map(|(package, appid)| PhoneGame { package: package.clone(), label: labels(&apps, package), appid: appid.clone(), name: name_of(appid) }).collect();
    let mut open: Vec<InstalledApp> = apps.iter().filter(|a| !mapped_now.contains_key(&a.package)).cloned().collect();
    open.sort_by(|a, b| b.game.cmp(&a.game).then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase())));
    let suggestions = suggest(&open, &games).into_iter().map(|s| PhoneGame { name: name_of(&s.appid), package: s.package, label: s.label, appid: s.appid }).collect();
    Ok(PhoneGamesView {
        available: platform::AVAILABLE,
        usage_access: platform::AVAILABLE && platform::usage_access(),
        mapped,
        suggestions,
        apps: open.into_iter().map(|a| PhoneApp { package: a.package, label: a.label, game: a.game }).collect(),
        games: if platform::AVAILABLE { games.into_iter().map(|(appid, name)| PhoneLibraryGame { appid, name }).collect() } else { Vec::new() },
    })
}

const WEEK_MS: i64 = 7 * 24 * 3_600_000;

pub(crate) fn dismissed_packages(conn: &rusqlite::Connection) -> anyhow::Result<BTreeSet<String>> {
    let mut stmt = conn.prepare("SELECT package FROM phone_dismissed")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn dismiss(conn: &rusqlite::Connection, packages: &[String]) -> anyhow::Result<()> {
    for p in packages {
        conn.execute("INSERT OR IGNORE INTO phone_dismissed (package) VALUES (?1)", [p])?;
    }
    Ok(())
}

pub(crate) fn restore(conn: &rusqlite::Connection, packages: &[String]) -> anyhow::Result<()> {
    for p in packages {
        conn.execute("DELETE FROM phone_dismissed WHERE package = ?1", [p])?;
    }
    Ok(())
}

/// The library's names, the preferred copy of a game first (a merged game's canonical copy, then by appid).
fn library_index(conn: &rusqlite::Connection) -> anyhow::Result<LibraryIndex> {
    let identities = crate::repo::load_identities(conn)?;
    let mut games = crate::backup::all_games(conn)?;
    games.sort_by_cached_key(|g| (identities.get(&g.appid).is_some_and(|c| *c != g.appid), g.appid.clone()));
    Ok(LibraryIndex::new(games.into_iter().map(|g| LibraryName { appid: g.appid, name: g.name }).collect()))
}

/// The sheet from what the phone has installed and this week's opened hours; the platform is read by the caller.
pub(crate) fn found_view(conn: &rusqlite::Connection, available: bool, usage_access: bool, installed: Vec<InstalledApp>, hours: &BTreeMap<String, f64>) -> anyhow::Result<PhoneFoundView> {
    let mapped = crate::phone_usage::mapped_packages(conn)?;
    let dismissed = dismissed_packages(conn)?;
    let index = library_index(conn)?;
    let (mut open, mut hidden) = (Vec::new(), Vec::new());
    for a in moth_core::phone_usage::dedupe_apps(installed) {
        if mapped.contains_key(&a.package) {
            continue;
        }
        if dismissed.contains(&a.package) {
            hidden.push(PhoneApp { package: a.package, label: a.label, game: a.game });
        } else {
            open.push(FoundInput { hours_week: if a.game { hours.get(&a.package).copied().or(Some(0.0)) } else { None }, package: a.package, label: a.label, is_game: a.game });
        }
    }
    hidden.sort_by_key(|a| a.label.to_lowercase());
    let apps = found_apps(crate::repo::language(conn), open, &index);
    let count = found_count(&apps);
    Ok(PhoneFoundView { available, usage_access, count, count_label: moth_core::i18n::tr_with(crate::repo::language(conn), "Found on this phone · {}", &[&count.to_string()]), apps, dismissed: hidden })
}

/// Opened hours in the last week of the apps guessed to be games, read in memory and never stored; other apps are not asked about.
fn week_hours(installed: &[InstalledApp], now_ms: i64) -> BTreeMap<String, f64> {
    let packages: Vec<String> = installed.iter().filter(|a| a.game).map(|a| a.package.clone()).collect();
    if !platform::AVAILABLE || !platform::usage_access() || packages.is_empty() {
        return BTreeMap::new();
    }
    let asked: BTreeSet<&str> = packages.iter().map(String::as_str).collect();
    let Ok(events) = platform::provider(packages.clone()).events(now_ms - WEEK_MS, now_ms) else { return BTreeMap::new() };
    let folded = moth_core::phone_usage::fold(&events, &|p| asked.contains(p), now_ms);
    hours_by_package(&folded.sessions)
}

pub(crate) fn build_found(conn: &rusqlite::Connection) -> anyhow::Result<PhoneFoundView> {
    let installed = if platform::AVAILABLE { platform::installed() } else { Vec::new() };
    let hours = week_hours(&installed, chrono::Utc::now().timestamp_millis());
    found_view(conn, platform::AVAILABLE, platform::AVAILABLE && platform::usage_access(), installed, &hours)
}

/// Pairs each ticked app: with an existing game, or with a new local game made from its label. Each app is
/// its own write, so one that fails leaves the others added.
pub(crate) fn add_items(conn: &mut rusqlite::Connection, items: Vec<PhoneAddItem>, now: &str) -> (u32, u32, Vec<PhoneAddFailure>) {
    let (mut joined, mut created, mut failed) = (0, 0, Vec::new());
    for item in items {
        let one = (|| -> Result<bool, String> {
            if !crate::phone_usage::valid_package(&item.package) {
                return Err("not an Android package name".to_string());
            }
            let (appid, is_new) = match &item.choice {
                PhoneChoice::SameGame { appid } => (appid.clone(), false),
                PhoneChoice::NewGame => {
                    let name = moth_core::installed::copy::manual_name(moth_core::i18n::Lang::English, &item.label)?;
                    let known = crate::commands::local_appid_for(conn, &name).map_err(|e| e.to_string())?;
                    if crate::repo::load_local_games(conn).map_err(|e| e.to_string())?.contains_key(&known) {
                        (known, false)
                    } else {
                        (crate::manual_game::add_game(conn, &name, None, now)?.0, true)
                    }
                }
            };
            if let Err(e) = crate::phone_usage::map_package(conn, &item.package, &appid) {
                if is_new {
                    let _ = crate::repo::remove_local_games(conn, std::slice::from_ref(&appid));
                }
                return Err(e.to_string());
            }
            Ok(is_new)
        })();
        match (one, &item.choice) {
            (Ok(true), _) => created += 1,
            (Ok(false), _) => joined += 1,
            (Err(reason), _) => failed.push(PhoneAddFailure { package: item.package, reason }),
        }
    }
    (joined, created, failed)
}

#[tauri::command(async)]
pub fn get_phone_games(state: State<AppState>) -> IpcResult<PhoneGamesView> {
    Ok(build_view(&*state.open_read()?).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn set_phone_game(state: State<AppState>, package: String, appid: String) -> IpcResult<PhoneGamesView> {
    let conn = state.open()?;
    crate::phone_usage::map_package(&conn, &package, &appid).map_err(|e| e.to_string())?;
    schedule_background(&conn);
    Ok(build_view(&conn).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn remove_phone_game(state: State<AppState>, package: String) -> IpcResult<PhoneGamesView> {
    let conn = state.open()?;
    crate::phone_usage::unmap_package(&conn, &package).map_err(|e| e.to_string())?;
    schedule_background(&conn);
    Ok(build_view(&conn).map_err(|e| e.to_string())?)
}

/// The Library row and sheet: what Moth found on this phone that is not added or dismissed.
#[tauri::command(async)]
pub fn get_phone_found(state: State<AppState>) -> IpcResult<PhoneFoundView> {
    Ok(build_found(&*state.open_read()?).map_err(|e| e.to_string())?)
}

/// Adds the ticked apps in one call, each as `same_game` (phone play lands on that library game, next to its
/// PC hours) or `new_game`. Answers the refreshed sheet and the Library.
#[tauri::command(async)]
pub fn add_phone_games(state: State<AppState>, wiping: State<crate::wiping::Wiping>, items: Vec<PhoneAddItem>) -> IpcResult<PhoneAddResult> {
    wiping.check()?;
    let mut conn = state.open()?;
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let (joined, created, failed) = add_items(&mut conn, items, &now);
    schedule_background(&conn);
    let w = crate::library::World::shared(&conn, &state.data_dir).map_err(|e| e.to_string())?;
    let n = joined + created;
    let lang = w.lang();
    let toast = match (n, failed.len()) {
        (0, 0) => moth_core::i18n::tr(lang, "Nothing to add."),
        (n, 0) => moth_core::i18n::tr_plural(lang, n as i64, "Added 1 game.", "Added {} games."),
        (0, f) => moth_core::i18n::tr_plural(lang, f as i64, "Could not add 1 app.", "Could not add {} apps."),
        (n, f) => moth_core::i18n::tr_with(lang, "{} {}", &[&moth_core::i18n::tr_plural(lang, n as i64, "Added 1 game.", "Added {} games."), &moth_core::i18n::tr_plural(lang, f as i64, "1 could not be added.", "{} could not be added.")]),
    };
    Ok(PhoneAddResult { joined, created, failed, toast, found: build_found(&conn).map_err(|e| e.to_string())?, library: crate::library::library_view(&w) })
}

/// "Not games": the apps stop showing in the sheet and the count. Kept on this device only.
#[tauri::command(async)]
pub fn dismiss_phone_apps(state: State<AppState>, packages: Vec<String>) -> IpcResult<PhoneFoundView> {
    let conn = state.open()?;
    crate::db::write_msg(&conn, |c| dismiss(c, &packages).map_err(|e| e.to_string()))?;
    Ok(build_found(&conn).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn restore_phone_apps(state: State<AppState>, packages: Vec<String>) -> IpcResult<PhoneFoundView> {
    let conn = state.open()?;
    crate::db::write_msg(&conn, |c| restore(c, &packages).map_err(|e| e.to_string()))?;
    Ok(build_found(&conn).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn open_usage_settings() -> IpcResult<()> {
    Ok(platform::open_settings().map_err(|e| e.to_string())?)
}

/// Delete all: stops the background read and removes the phone's usage outbox and settings.
pub(crate) fn forget_usage() {
    platform::forget();
}

/// Tells the background job which packages to keep reading while Moth is closed; with none mapped the
/// job stops. See src-tauri/README.md "Android background usage".
pub(crate) fn schedule_background(conn: &rusqlite::Connection) {
    if !platform::AVAILABLE {
        return;
    }
    if let Ok(packages) = crate::phone_usage::mapped_packages(conn) {
        log::info!("usage background scheduled mapped={}", packages.len());
        platform::watch(&packages.into_keys().collect::<Vec<_>>());
    }
}

/// Reads the phone's recent play and records it; returns how many sessions were added.
pub(crate) fn sync(conn: &rusqlite::Connection) -> anyhow::Result<usize> {
    static ROUND: std::sync::Mutex<()> = std::sync::Mutex::new(());
    if !platform::AVAILABLE {
        return Ok(0);
    }
    if !platform::usage_access() {
        log::info!("usage import skipped reason=no_usage_access");
        return Ok(0);
    }
    let _one_at_a_time = ROUND.lock().unwrap_or_else(|e| e.into_inner());
    schedule_background(conn);
    let now = chrono::Utc::now().timestamp_millis();
    crate::phone_usage::run_import(conn, &platform::provider, now, &crate::phone_usage::SystemZone)
}

/// Gives games played on this phone their app icon as art when no real cover exists, and drops an icon once real art is there.
pub(crate) fn refresh_icons(app: &tauri::AppHandle) {
    if !platform::AVAILABLE {
        return;
    }
    let (Some(state), Some(wiping)) = (app.try_state::<AppState>(), app.try_state::<crate::wiping::Wiping>()) else { return };
    if wiping.active() {
        return;
    }
    let Ok(conn) = state.open() else { return };
    let Ok(mapped) = crate::phone_usage::mapped_packages(&conn) else { return };
    drop(conn);
    let done = crate::phone_art::fill_icons(&state.data_dir.join("art"), &mapped, &platform::icon);
    log::info!("phone app icons stored={} replaced_by_real_art={}", done.stored, done.pruned);
    if done.stored + done.pruned > 0 {
        use tauri::Emitter;
        app.emit(crate::events::COVERS_CHANGED, ()).ok();
    }
}

#[tauri::command(async)]
pub fn sync_phone_usage(state: State<AppState>) -> IpcResult<usize> {
    Ok(sync(&state.open()?).map_err(|e| e.to_string())?)
}

const EVERY: std::time::Duration = std::time::Duration::from_secs(15 * 60);
const FIRST_AFTER: std::time::Duration = std::time::Duration::from_secs(5);

fn round(app: &tauri::AppHandle) {
    if let (Some(state), Some(wiping)) = (app.try_state::<AppState>(), app.try_state::<crate::wiping::Wiping>()) {
        if wiping.active() {
            log::info!("usage round skipped reason=wiping");
            return;
        }
        log::info!("usage round started usage_access={}", platform::usage_access());
        match state.open().map_err(|e| anyhow::anyhow!(e)).and_then(|conn| sync(&conn)) {
            Ok(n) => {
                log::info!("usage round finished sessions_added={n}");
                if n > 0 {
                    crate::data_changed::announce(vec![moth_core::data_changed::DataArea::Sessions]);
                    crate::lan_sync::nudge(app);
                    crate::phone_glance::nudge(app);
                }
            }
            Err(e) => log::warn!("usage round failed reason={}", moth_core::diag_log::value(&format!("{e:#}"))),
        }
        refresh_icons(app);
    }
}

/// The app came back to the front: read what the background job and Android kept meanwhile, now.
pub fn on_resume(app: &tauri::AppHandle) {
    if !platform::AVAILABLE {
        return;
    }
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let app = app.clone();
    tasks.spawn_job("phone_resume", move |_| round(&app));
}

/// Reads the phone's usage soon after start and then every quarter hour while Moth is alive. Android
/// keeps the usage history itself, so a closed app loses nothing: the next round reads from the cursor.
pub fn start(app: &tauri::AppHandle) {
    if !platform::AVAILABLE {
        return;
    }
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let app = app.clone();
    tasks.spawn_loop("phone_usage", FIRST_AFTER, EVERY, move |_| round(&app));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_the_phone_the_view_is_empty_and_unavailable() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let view = build_view(&conn).unwrap();
        assert!(!view.available && !view.usage_access && view.mapped.is_empty() && view.apps.is_empty());
    }

    #[test]
    fn a_mapped_game_shows_its_library_name() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'Alpha')", []).unwrap();
        crate::phone_usage::map_package(&conn, "game.alpha", "local:a").unwrap();
        let view = build_view(&conn).unwrap();
        assert_eq!((view.mapped[0].name.as_str(), view.mapped[0].label.as_str()), ("Alpha", "game.alpha"));
    }

    fn app(package: &str, label: &str, game: bool) -> InstalledApp {
        InstalledApp { package: package.to_string(), label: label.to_string(), game }
    }

    #[test]
    fn found_view_matches_dismisses_and_skips_mapped_apps() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'Alpha Quest')", []).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:m', 'Mapped')", []).unwrap();
        crate::phone_usage::map_package(&conn, "game.mapped", "local:m").unwrap();
        dismiss(&conn, &["tool.calc".to_string()]).unwrap();
        let installed = vec![
            app("game.alpha", "Alpha Quest Mobile", true),
            app("game.new", "Brand New", true),
            app("game.mapped", "Mapped", true),
            app("tool.calc", "Calc", false),
            app("tool.notes", "Notes", false),
        ];
        let hours = BTreeMap::from([("game.alpha".to_string(), 2.5)]);
        let view = found_view(&conn, true, true, installed, &hours).unwrap();
        assert_eq!(view.count, 2);
        assert_eq!(view.count_label, "Found on this phone \u{b7} 2");
        let alpha = view.apps.iter().find(|a| a.package == "game.alpha").unwrap();
        assert_eq!(alpha.matched.as_ref().map(|m| m.appid.as_str()), Some("local:a"));
        assert!(view.apps.iter().find(|a| a.package == "game.new").unwrap().matched.is_none());
        assert!(view.apps.iter().any(|a| a.package == "tool.notes" && !a.is_game && !a.ticked));
        assert!(!view.apps.iter().any(|a| a.package == "game.mapped" || a.package == "tool.calc"));
        assert_eq!(view.dismissed.iter().map(|d| d.package.as_str()).collect::<Vec<_>>(), ["tool.calc"]);
        restore(&conn, &["tool.calc".to_string()]).unwrap();
        assert!(dismissed_packages(&conn).unwrap().is_empty());
    }

    #[test]
    fn adding_same_game_maps_the_package_and_new_game_creates_a_local_game() {
        let mut conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'Alpha')", []).unwrap();
        let item = |package: &str, label: &str, choice| PhoneAddItem { package: package.to_string(), label: label.to_string(), choice };
        let items = vec![
            item("game.alpha", "Alpha", PhoneChoice::SameGame { appid: "local:a".to_string() }),
            item("game.fresh", "Fresh Game", PhoneChoice::NewGame),
            item("bad package", "Nope", PhoneChoice::NewGame),
            item("game.ghost", "Ghost", PhoneChoice::SameGame { appid: "local:missing".to_string() }),
        ];
        let (joined, created, failed) = add_items(&mut conn, items, "2026-11-05T10:00:00Z");
        assert_eq!((joined, created), (1, 1));
        assert_eq!(failed.iter().map(|f| f.package.as_str()).collect::<Vec<_>>(), ["bad package", "game.ghost"]);
        let mapped = crate::phone_usage::mapped_packages(&conn).unwrap();
        assert_eq!(mapped.get("game.alpha").map(String::as_str), Some("local:a"));
        let fresh = mapped.get("game.fresh").unwrap();
        let name: String = conn.query_row("SELECT name FROM local_games WHERE appid = ?1", [fresh], |r| r.get(0)).unwrap();
        assert_eq!(name, "Fresh Game");
    }
}
