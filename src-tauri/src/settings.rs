//! The Settings screen's backend: loads what `moth_core::settings_view` needs
//! (switches, prefs, the account, store connections and counts) and applies
//! one `(key, value)` change at a time. Every change is undoable and answers
//! with the fresh view and Rust's toast. Rationale in src-tauri/README.md,
//! "Settings, profile, support, onboarding (Phase 10 views)".

use crate::ipc::IpcResult;
use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use moth_core::permission::PermissionState;
use moth_core::stores::Store;
use moth_core::settings_view::{self, DisplayPrefs, SettingsInput, SettingsView, StoreIn, WEEKLY_GOAL_KEY, WEEK_START_KEY};

use crate::commands::AppState;
use crate::library::World;
use crate::repo;
use crate::undo::{UndoEntry, UndoStore};

/// Multi-choice settings the screen may write; `notif_permission` is Rust's own.
pub(crate) const WRITABLE_VALUES: [&str; 7] = ["idle_minutes", "screen", "theme", "text_scale", "effects", "button_prompts", "language"];

/// A Settings change: the fresh view, the toast and the token that undoes it.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct SettingsChange {
    pub view: SettingsView,
    pub toast: String,
    pub undo: Option<String>,
}

/// What the shell needs before it draws: the restyling settings and whether onboarding is due.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ShellPrefs {
    pub display: DisplayPrefs,
    pub onboarding_done: bool,
    /// First run should open: an empty library that has not finished it, or a run in progress.
    pub first_run_due: bool,
    /// The language code the screens are shown in.
    pub language: String,
    pub rtl: bool,
}

pub struct Connections {
    pub steam: bool,
    /// Steam is linked without a key while the key is the only way to connect it (`steam_setup::needs_key`).
    pub steam_needs_key: bool,
    pub gog: bool,
    pub epic: bool,
    pub itch: bool,
    pub xbox: bool,
    /// Stores that read as not connected only because the keychain is locked.
    pub locked: Vec<&'static str>,
}

pub fn connections(repo_root: &Path, data_dir: &Path) -> Connections {
    let steam = crate::steam_setup::steam_key(repo_root, data_dir).is_some() || crate::steam_setup::keyless_steam_id(data_dir).is_some() || crate::steam_qr::signed_in(data_dir);
    let mut c = Connections {
        steam,
        steam_needs_key: !steam && crate::steam_setup::needs_key(repo_root, data_dir),
        gog: crate::secrets::exists(&data_dir.join("gog_auth.json")),
        epic: crate::secrets::exists(&data_dir.join("epic_auth.json")),
        itch: crate::key_connector::is_connected(data_dir, Store::Itch),
        xbox: crate::key_connector::is_connected(data_dir, Store::Xbox),
        locked: vec![],
    };
    let kept = [
        ("steam", c.steam, crate::steam_setup::key_path(data_dir)),
        ("steam", c.steam, crate::steam_qr::session_path(data_dir)),
        ("gog", c.gog, data_dir.join("gog_auth.json")),
        ("epic", c.epic, data_dir.join("epic_auth.json")),
        ("itch", c.itch, crate::key_connector::auth_path(data_dir, Store::Itch)),
        ("xbox", c.xbox, crate::key_connector::auth_path(data_dir, Store::Xbox)),
    ];
    c.locked = kept.into_iter().filter(|(_, connected, path)| !connected && crate::secrets::is_locked(path)).map(|(id, ..)| id).collect();
    c
}

fn store_prefix(appid: &str) -> &'static str {
    match Store::of(appid) {
        Store::Local => "hoyoverse",
        Store::Other => "other",
        store => store.id(),
    }
}

/// Per-store sync facts for the chip and the "synced 4 min ago" line. Steam falls back to its newest
/// library snapshot until the first sync that records a time.
struct SyncFacts {
    synced: Option<String>,
    days: Option<i64>,
    secs: Option<i64>,
    error: Option<String>,
}

fn sync_facts(conn: &Connection, today: chrono::NaiveDate, states: &HashMap<String, crate::sync_state::StoreSync>, id: &str) -> Result<SyncFacts> {
    let state = states.get(id);
    let error = state.and_then(|s| s.last_error.clone());
    let secs = state.and_then(|s| s.last_sync_at.as_deref()).and_then(|at| crate::sync_state::seconds_since(at, chrono::Utc::now()));
    if let Some(secs) = secs {
        return Ok(SyncFacts { synced: Some(moth_core::self_check::ago(repo::language(conn), secs.saturating_mul(1000))), days: Some(secs / 86_400), secs: Some(secs), error });
    }
    if id != "steam" {
        return Ok(SyncFacts { synced: None, days: None, secs: None, error });
    }
    let Some(account) = repo::linked_steam_id(conn)? else { return Ok(SyncFacts { synced: None, days: None, secs: None, error }) };
    let last = repo::last_snapshot_day(conn, &account)?;
    let days = last.map(|at| (today - at).num_days());
    Ok(SyncFacts { synced: days.map(|d| moth_core::format::ago_text(Some(d))), days, secs: days.map(|d| d.max(0) * 86_400), error })
}

/// Distinct games whose store hours still differ, and the count per store id.
fn review_counts(conn: &Connection, world: &World) -> Result<(u32, HashMap<String, u32>)> {
    let pending: Vec<_> = crate::placement::Loaded::load_rows_pending(conn, &world.sessions, &chrono::Local, chrono::Utc::now())?.1.into_iter().filter(|d| world.counts_as_game(&d.appid)).collect();
    let games: std::collections::HashSet<&str> = pending.iter().map(|d| d.appid.as_str()).collect();
    let mut by_store: HashMap<String, std::collections::HashSet<&str>> = HashMap::new();
    for d in &pending {
        by_store.entry(d.store.to_lowercase()).or_default().insert(d.appid.as_str());
    }
    Ok((games.len() as u32, by_store.into_iter().map(|(k, v)| (k, v.len() as u32)).collect()))
}

pub fn store_inputs(conn: &Connection, world: &World, repo_root: &Path, data_dir: &Path) -> Result<(Vec<StoreIn>, u32)> {
    let c = connections(repo_root, data_dir);
    let states = crate::sync_state::load(conn)?;
    let (differing, review) = review_counts(conn, world)?;
    let mut counts: HashMap<&str, u32> = HashMap::new();
    for card in world.cards.iter().filter(|c| c.ownership != "wishlist" && !c.not_game) {
        *counts.entry(store_prefix(&card.appid)).or_default() += 1;
    }
    let mut with_hours: HashMap<&str, u32> = HashMap::new();
    for card in world.cards.iter().filter(|c| c.ownership != "wishlist" && !c.not_game && c.store_minutes > 0) {
        *with_hours.entry(store_prefix(&card.appid)).or_default() += 1;
    }
    let count = |id: &str| counts.get(id).copied().unwrap_or(0);
    let microsoft_offered = crate::xbox_live::available()
        && crate::unofficial_connectors::switch_on(conn)
        && !crate::unofficial_connectors::load_row(conn, moth_core::unofficial::Connector::XboxLive).map(|r| r.connected).unwrap_or(false);
    let cloud = |id: &str, connected: bool| -> Result<StoreIn> {
        let facts = sync_facts(conn, world.today(), &states, id)?;
        Ok(StoreIn {
            id: id.into(),
            connected,
            games: count(id),
            synced: facts.synced,
            review: review.get(id).copied().unwrap_or(0),
            days_since_sync: facts.days,
            last_error: facts.error,
            games_with_hours: with_hours.get(id).copied().unwrap_or(0),
            locked: c.locked.contains(&id),
            off: crate::repo::connector_off_by_user(conn, id),
            off_remote: crate::updates::remote_off(id),
            last_sync_secs: facts.secs,
            account: None,
            profile_name_lookup: false,
            key_saved: id == "steam" && crate::steam_setup::steam_key(repo_root, data_dir).is_some(),
            signed_in: id == "steam" && crate::steam_qr::signed_in(data_dir),
            needs_key: id == "steam" && c.steam_needs_key,
            microsoft_sign_in: id == "xbox" && !connected && microsoft_offered,
            changed_until_update: crate::store_unreadable::marked_now(data_dir, id),
        })
    };
    let local = StoreIn { id: "hoyoverse".into(), connected: count("hoyoverse") > 0, games: count("hoyoverse"), ..Default::default() };
    Ok((vec![cloud("steam", c.steam)?, cloud("gog", c.gog)?, cloud("epic", c.epic)?, cloud("itch", c.itch)?, cloud("xbox", c.xbox)?, local], differing))
}

fn devices_in(conn: &Connection, data_dir: &Path) -> settings_view::DevicesIn {
    let roster = crate::sync_peers::roster(conn, chrono::Utc::now().timestamp()).ok();
    let floor = crate::updates::sync_floor(data_dir);
    let this_name = roster.as_ref().map(|r| r.this_name.clone()).unwrap_or_else(|| std::env::var("HOSTNAME").or_else(|_| std::env::var("COMPUTERNAME")).unwrap_or_default());
    let peers = roster
        .map(|r| {
            r.peers
                .into_iter()
                .map(|p| settings_view::PeerIn {
                    compat: moth_core::sync_compat::judge(moth_core::sync_compat::SyncLevel::THIS_BUILD, floor, &crate::sync_peers::peer_sync(conn, &p.id, &p.name)),
                    icon: p.kind.icon().into(),
                    platform: p.kind.platform().into(),
                    last_sync_secs: p.last_seen_secs,
                    clock_ahead_secs: p.clock_ahead_secs,
                    name: p.name,
                })
                .collect()
        })
        .unwrap_or_default();
    settings_view::DevicesIn { this_name, last_sync_secs: crate::device_sync::last_ok_secs(), peers, decisions: crate::session_twins::count(conn) as u32 }
}

pub fn load_input(conn: &Connection, data_dir: &Path, repo_root: &Path, permission: PermissionState) -> Result<SettingsInput> {
    let user = repo::current_user(conn)?;
    let world = World::shared(conn, data_dir)?;
    let (stores, differing_games) = store_inputs(conn, &world, repo_root, data_dir)?;
    Ok(SettingsInput {
        lang: repo::language(conn),
        toggles: repo::load_settings_toggles(conn, &user)?,
        values: with_applied_theme(conn, repo::load_settings_values(conn, &user)?),
        hours_per_week: world.prefs.hours_per_week,
        week_start: world.prefs.week_start.clone(),
        stores,
        differing_games,
        profile: crate::profile::profile_in(conn, data_dir)?,
        permission,
        session_count: world.sessions.iter().filter(|s| s.minutes.unwrap_or(0.0) > 0.0).count() as u32,
        about: crate::build_info::about_in(),
        game_count: world.cards.iter().filter(|c| c.ownership != "wishlist" && !c.not_game).count() as u32,
        watcher: crate::watch_health::current(),
        problems_recent: crate::problems::recent_count(&crate::problems::logs_dir_for(repo_root)),
        keychain_missing: crate::secrets::keychain_missing(data_dir),
        devices: devices_in(conn, data_dir),
        themes: moth_core::settings_view::ThemeAccessIn { licences: crate::licences::held_here(conn), today: Some(chrono::Local::now().date_naive()), store_rules: cfg!(target_os = "android") },
    })
}

pub fn build_view(conn: &Connection, data_dir: &Path, repo_root: &Path, permission: PermissionState) -> Result<SettingsView> {
    Ok(for_this_device(repo::language(conn), settings_view::build(&load_input(conn, data_dir, repo_root, permission)?)))
}

fn for_this_device(lang: moth_core::i18n::Lang, mut view: SettingsView) -> SettingsView {
    if cfg!(target_os = "android") {
        view = settings_view::for_phone(lang, view);
    } else if !cfg!(target_os = "linux") {
        view.data.without_linux_imports();
    }
    view
}

/// What the setting holds now, as the text an Undo entry stores: "true"/"false" for a switch.
fn current_setting(conn: &Connection, uuid: &str, key: &str) -> Result<Option<String>> {
    if repo::is_settings_toggle(key) {
        let stored = repo::load_settings_toggles(conn, uuid)?.get(key).copied();
        Ok(stored.or_else(|| repo::toggle_default(key)).map(|b| b.to_string()))
    } else {
        let stored = repo::load_settings_values(conn, uuid)?.get(key).cloned();
        Ok(stored.or_else(|| repo::value_default(key).map(String::from)))
    }
}

/// Puts a setting back to what `before` holds (Undo).
pub fn restore_setting(conn: &Connection, uuid: &str, key: &str, before: &str) -> Result<()> {
    if repo::is_settings_toggle(key) {
        repo::set_settings_toggle(conn, uuid, key, before == "true")
    } else {
        repo::set_settings_value(conn, uuid, key, before)
    }
}

/// Undo of a setting, then whatever the setting does outside the database: the login entry follows the switch.
pub fn restore_setting_with(conn: &Connection, uuid: &str, key: &str, before: &str, after: &str, reconcile: &dyn Fn(&Connection)) -> Result<()> {
    if current_setting(conn, uuid, key)?.as_deref() != Some(after) {
        return Err(crate::undo::NothingToUndo.into());
    }
    restore_setting(conn, uuid, key, before)?;
    if key == crate::desktop::START_AT_LOGIN_KEY {
        reconcile(conn);
    }
    Ok(())
}

fn change_prefs(conn: &mut Connection, undo: &UndoStore, edit: impl FnOnce(&mut crate::prefs::Prefs)) -> Result<String, String> {
    let (user, before, prefs) = crate::db::write_msg(conn, |c| {
        let user = repo::current_user(c).map_err(|e| e.to_string())?;
        let mut prefs = repo::load_prefs(c, &user).map_err(|e| e.to_string())?;
        let before = prefs.clone();
        edit(&mut prefs);
        repo::save_prefs(c, &user, &prefs).map_err(|e| e.to_string())?;
        Ok((user, before, prefs))
    })?;
    Ok(undo.push(UndoEntry::Prefs { uuid: user, before: Box::new(before), after: Box::new(prefs) }))
}

fn change_toggle(conn: &Connection, undo: &UndoStore, key: &str, value: &str) -> Result<String, String> {
    let enabled = match value {
        "on" => true,
        "off" => false,
        _ => return Err(format!("{key} is on or off.")),
    };
    let user = repo::current_user(conn).map_err(|e| e.to_string())?;
    let stored = repo::load_settings_toggles(conn, &user).map_err(|e| e.to_string())?.get(key).copied();
    let before = stored.or_else(|| repo::toggle_default(key)).ok_or_else(|| format!("unknown setting: {key}"))?;
    repo::set_settings_toggle(conn, &user, key, enabled).map_err(|e| e.to_string())?;
    if key == "detect_games" && enabled && !before {
        crate::choice_exit::detect_turned_on(conn, &crate::launcher::running_now()).map_err(|e| e.to_string())?;
    }
    Ok(undo.push(UndoEntry::Setting { uuid: user, key: key.into(), before: before.to_string(), after: enabled.to_string() }))
}

fn theme_is_usable(conn: &Connection, theme: &str) -> bool {
    moth_core::licence::theme_usable(&crate::licences::held_here(conn), theme, chrono::Local::now().date_naive())
}

/// The saved values with a paid theme that no licence covers replaced by Night, so the screen and the shell never show it. The saved value stays.
fn with_applied_theme(conn: &Connection, mut values: HashMap<String, String>) -> HashMap<String, String> {
    if let Some(saved) = values.get("theme") {
        let applied = moth_core::licence::applied_theme(&crate::licences::held_here(conn), saved, chrono::Local::now().date_naive()).to_string();
        values.insert("theme".into(), applied);
    }
    values
}

fn change_value(conn: &Connection, undo: &UndoStore, key: &str, value: &str) -> Result<String, String> {
    if key == "theme" && !theme_is_usable(conn, value) {
        return Err(moth_core::i18n::tr(repo::language(conn), "That theme is locked. Add a theme key to use it."));
    }
    let user = repo::current_user(conn).map_err(|e| e.to_string())?;
    let stored = repo::load_settings_values(conn, &user).map_err(|e| e.to_string())?.get(key).cloned();
    let before = stored.or_else(|| repo::value_default(key).map(String::from)).ok_or_else(|| format!("unknown setting: {key}"))?;
    repo::set_settings_value(conn, &user, key, value).map_err(|e| e.to_string())?;
    Ok(undo.push(UndoEntry::Setting { uuid: user, key: key.into(), before, after: value.to_string() }))
}

/// Applies one `(key, value)` from the screen and returns the undo token.
pub fn apply(conn: &mut Connection, undo: &UndoStore, key: &str, value: &str) -> Result<String, String> {
    match key {
        WEEKLY_GOAL_KEY => {
            let hours = settings_view::parse_weekly_goal(repo::language(conn), value)?;
            change_prefs(conn, undo, |p| p.hours_per_week = hours)
        }
        WEEK_START_KEY => {
            let start = settings_view::parse_week_start(repo::language(conn), value)?;
            change_prefs(conn, undo, |p| p.week_start = start.to_string())
        }
        k if WRITABLE_VALUES.contains(&k) => change_value(conn, undo, k, value),
        k if repo::is_settings_toggle(k) => change_toggle(conn, undo, k, value),
        _ => Err(format!("unknown setting: {key}")),
    }
}

pub fn change(conn: &mut Connection, undo: &UndoStore, data_dir: &Path, repo_root: &Path, permission: PermissionState, key: &str, value: &str) -> Result<SettingsChange, String> {
    let token = apply(conn, undo, key, value)?;
    let input = load_input(conn, data_dir, repo_root, permission).map_err(|e| e.to_string())?;
    Ok(SettingsChange { toast: settings_view::change_toast(&input, key), view: for_this_device(input.lang, settings_view::build(&input)), undo: Some(token) })
}

pub fn shell_prefs(conn: &Connection) -> Result<ShellPrefs> {
    let user = repo::current_user(conn)?;
    let prefs = repo::load_prefs(conn, &user)?;
    let values = with_applied_theme(conn, repo::load_settings_values(conn, &user)?);
    let lang = repo::resolve_language(values.get("language").map_or("en", String::as_str));
    let (language, rtl) = (lang.code().to_string(), lang.rtl());
    Ok(ShellPrefs { display: settings_view::display_prefs(&repo::load_settings_toggles(conn, &user)?, &values), language, rtl, onboarding_done: prefs.onboarding_done, first_run_due: crate::onboarding::first_run_due(conn, &user, prefs.onboarding_done)? })
}

#[tauri::command(async)]
pub fn get_settings_view(app: tauri::AppHandle, state: State<AppState>) -> IpcResult<SettingsView> {
    let conn = state.open()?;
    let permission = crate::notify_permission::current(&app, &conn).map_err(|e| e.to_string())?;
    Ok(build_view(&conn, &state.data_dir, &state.repo_root, permission).map_err(|e| e.to_string())?)
}

#[tauri::command(async)]
pub fn ui_copy(state: State<AppState>) -> IpcResult<std::collections::BTreeMap<String, String>> {
    let conn = state.open_read()?;
    let user = repo::current_user(&conn).map_err(|e| e.to_string())?;
    let values = repo::load_settings_values(&conn, &user).map_err(|e| e.to_string())?;
    let lang = repo::resolve_language(values.get("language").map_or("en", String::as_str));
    crate::ipc::set_reader_language(lang);
    Ok(moth_core::i18n::ui_copy(lang))
}

pub(crate) fn refresh_tray(app: &tauri::AppHandle) {
    let Ok(conn) = tauri::Manager::state::<AppState>(app).open_read() else { return };
    if let Ok(live) = crate::live::read_state(&conn) {
        crate::platform::tray_refresh(app, &live);
    }
}

#[tauri::command(async)]
pub fn set_device_locale(app: tauri::AppHandle, locale: String) {
    repo::set_device_language(&locale);
    refresh_tray(&app);
}

#[tauri::command]
pub async fn set_setting(app: tauri::AppHandle, key: String, value: String) -> IpcResult<SettingsChange> {
    crate::writer::run(&app, "set_setting", move |app| set_setting_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app), key, value)).await
}

pub fn set_setting_now(app: tauri::AppHandle, state: State<AppState>, undo: State<UndoStore>, key: String, value: String) -> Result<SettingsChange, String> {
    let mut conn = state.open()?;
    let permission = crate::notify_permission::current(&app, &conn).map_err(|e| e.to_string())?;
    let changed = change(&mut conn, &undo, &state.data_dir, &state.repo_root, permission, &key, &value);
    if key == crate::desktop::START_AT_LOGIN_KEY {
        crate::desktop::reconcile(&conn);
    }
    if key == "language" {
        refresh_tray(&app);
    }
    if key == moth_core::playing_elsewhere::SWITCH_KEY {
        // A phone shows or removes the lines soon, and its background job learns whether to keep running for them.
        crate::playing_elsewhere::look_soon();
        crate::phone_glance::nudge(&app);
    }
    if key == moth_core::cover_view::LOOKUP_KEY && value == "on" {
        crate::covers::spawn_fill(app);
    }
    changed
}

/// The display name. Answers like any Settings change.
/// `first_run`: typed on first run's Profile step, recorded as a seed (see `profile::set_name_as`).
#[tauri::command]
pub async fn set_display_name(app: tauri::AppHandle, name: String, first_run: Option<bool>) -> IpcResult<SettingsChange> {
    crate::writer::run(&app, "set_display_name", move |app| set_display_name_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app), name, first_run.unwrap_or(false))).await
}

pub fn set_display_name_now(app: tauri::AppHandle, state: State<AppState>, undo: State<UndoStore>, name: String, first_run: bool) -> Result<SettingsChange, String> {
    let conn = state.open()?;
    let (toast, token) = crate::profile::set_name_as(&conn, &undo, &name, first_run).map_err(|e| e.to_string())?.map_err(|e| e.message)?;
    let permission = crate::notify_permission::current(&app, &conn).map_err(|e| e.to_string())?;
    let view = build_view(&conn, &state.data_dir, &state.repo_root, permission).map_err(|e| e.to_string())?;
    Ok(SettingsChange { view, toast, undo: Some(token) })
}

/// Opens a link the settings view names (Get a key from Steam, the licences): https only, so a stray value never reaches the desktop's handler.
#[tauri::command(async)]
pub fn open_link(url: String) -> IpcResult<()> {
    if !is_https_link(&url) {
        return Err(crate::ipc::IpcError::invalid("Only web links can be opened"));
    }
    crate::outer_env::open_url(&url).map_err(Into::into)
}

fn is_https_link(url: &str) -> bool {
    url.starts_with("https://") && !url.contains(char::is_whitespace)
}

#[tauri::command]
pub async fn set_handle(app: tauri::AppHandle, handle: String) -> IpcResult<SettingsChange> {
    crate::writer::run(&app, "set_handle", move |app| set_handle_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app), handle)).await
}

pub fn set_handle_now(app: tauri::AppHandle, state: State<AppState>, undo: State<UndoStore>, handle: String) -> Result<SettingsChange, String> {
    let conn = state.open()?;
    let (toast, token) = crate::profile::set_handle(&conn, &undo, &handle).map_err(|e| e.to_string())?.map_err(|e| e.message)?;
    let permission = crate::notify_permission::current(&app, &conn).map_err(|e| e.to_string())?;
    let view = build_view(&conn, &state.data_dir, &state.repo_root, permission).map_err(|e| e.to_string())?;
    Ok(SettingsChange { view, toast, undo: Some(token) })
}

#[tauri::command(async)]
pub fn get_shell_prefs(state: State<AppState>) -> IpcResult<ShellPrefs> {
    Ok(shell_prefs(&state.open_read()?).map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paid_theme_without_a_licence_is_locked_and_shown_as_night() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        assert!(theme_is_usable(&conn, "night"));
        let (_, allowed, _) = repo::SETTINGS_VALUES.iter().find(|(k, _, _)| *k == "theme").unwrap();
        let cards: Vec<&str> = allowed.iter().copied().filter(|id| *id != "night").collect();
        assert!(!cards.is_empty());
        for id in cards.into_iter().chain(["coffee", "not-a-theme"]) {
            assert!(!theme_is_usable(&conn, id), "{id}");
            let values: HashMap<String, String> = [("theme".to_string(), id.to_string())].into();
            assert_eq!(with_applied_theme(&conn, values)["theme"], "night", "{id}");
        }
    }

    #[test]
    fn only_https_links_open() {
        assert!(is_https_link("https://steamcommunity.com/dev/apikey"));
        assert!(!is_https_link("http://example.com"));
        assert!(!is_https_link("file:///etc/passwd"));
        assert!(!is_https_link("https://a.com b"));
    }

    fn scratch() -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("moth-settings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        (dir, conn)
    }

    fn view(conn: &Connection, dir: &Path) -> SettingsView {
        build_view(conn, dir, dir, PermissionState::Unasked).unwrap()
    }

    fn row<'a>(v: &'a SettingsView, key: &str) -> &'a settings_view::OptionRow {
        v.groups.iter().flat_map(|g| &g.rows).find(|r| r.key == key).unwrap()
    }

    fn chosen<'a>(v: &'a SettingsView, key: &str) -> &'a str {
        &row(v, key).options.iter().find(|o| o.on).unwrap().value
    }

    #[test]
    fn a_fresh_install_shows_every_store_and_the_defaults() {
        let (dir, conn) = scratch();
        let v = view(&conn, &dir);
        assert_eq!(v.stores.rows.len(), 16);
        assert!(v.stores.rows.iter().all(|r| !r.connected) && !v.stores.status.ok);
        assert_eq!(chosen(&v, "detect_games"), "on");
        assert_eq!(chosen(&v, "idle_minutes"), "45");
        assert_eq!(chosen(&v, "week_start"), "monday");
        assert_eq!(chosen(&v, "goals_and_streaks"), "off");
        assert!(v.banner.is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_toggle_change_answers_with_the_view_and_a_toast_and_undoes() {
        let (dir, mut conn) = scratch();
        let undo = UndoStore::default();
        let c = change(&mut conn, &undo, &dir, &dir, PermissionState::Unasked, "notify_release_alerts", "off").unwrap();
        assert_eq!(c.toast, "Release alerts turned off.");
        assert_eq!(chosen(&c.view, "notify_release_alerts"), "off");
        crate::undo::apply(&mut conn, undo.take(&c.undo.unwrap()).unwrap()).unwrap();
        assert_eq!(chosen(&view(&conn, &dir), "notify_release_alerts"), "on");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn multi_choice_week_and_goal_changes_persist_and_undo() {
        let (dir, mut conn) = scratch();
        let undo = UndoStore::default();
        let a = change(&mut conn, &undo, &dir, &dir, PermissionState::Unasked, "idle_minutes", "30").unwrap();
        assert_eq!((a.toast.as_str(), chosen(&a.view, "idle_minutes")), ("Idle stop set to 30 minutes.", "30"));
        let b = change(&mut conn, &undo, &dir, &dir, PermissionState::Unasked, "week_start", "sunday").unwrap();
        assert_eq!(chosen(&b.view, "week_start"), "sunday");
        let c = change(&mut conn, &undo, &dir, &dir, PermissionState::Unasked, "weekly_goal", "20").unwrap();
        assert_eq!((c.toast.as_str(), chosen(&c.view, "weekly_goal")), ("Hours a week set to 20h.", "20"));
        let user = repo::current_user(&conn).unwrap();
        assert_eq!(repo::load_prefs(&conn, &user).unwrap().hours_per_week, 20.0);
        crate::undo::apply(&mut conn, undo.take(&c.undo.unwrap()).unwrap()).unwrap();
        crate::undo::apply(&mut conn, undo.take(&a.undo.unwrap()).unwrap()).unwrap();
        let v = view(&conn, &dir);
        assert_eq!((chosen(&v, "weekly_goal"), chosen(&v, "idle_minutes"), chosen(&v, "week_start")), ("4", "45", "sunday"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn turning_detect_games_on_asks_before_lifting_the_stop_and_save_block() {
        let (dir, mut conn) = scratch();
        let undo = UndoStore::default();
        apply(&mut conn, &undo, "detect_games", "off").unwrap();
        crate::live::with_state(&conn, |s| s.exit_blocked.push(("a".into(), 0))).unwrap();
        apply(&mut conn, &undo, "idle_minutes", "15").unwrap();
        assert_eq!(crate::live::read_state(&conn).unwrap().exit_blocked.len(), 1);
        apply(&mut conn, &undo, "detect_games", "on").unwrap();
        assert_eq!(crate::live::read_state(&conn).unwrap().exit_blocked.len(), 1);
        assert_eq!(crate::choice_questions::pending(&conn).unwrap().items.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn undoing_a_first_change_puts_back_the_default_not_a_blank() {
        let (dir, mut conn) = scratch();
        let undo = UndoStore::default();
        let user = repo::current_user(&conn).unwrap();
        let on = |conn: &Connection| repo::load_settings_toggles(conn, &user).unwrap()["detect_games"];
        let token = apply(&mut conn, &undo, "detect_games", "off").unwrap();
        assert!(!on(&conn));
        crate::undo::apply(&mut conn, undo.take(&token).unwrap()).unwrap();
        assert!(on(&conn), "detect_games defaults to on");

        let token = apply(&mut conn, &undo, "idle_minutes", "15").unwrap();
        assert_eq!(repo::load_settings_values(&conn, &user).unwrap()["idle_minutes"], "15");
        crate::undo::apply(&mut conn, undo.take(&token).unwrap()).unwrap();
        assert_eq!(repo::load_settings_values(&conn, &user).unwrap()["idle_minutes"], "45");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn bad_keys_and_values_are_refused_and_rust_owned_keys_are_not_writable() {
        let (dir, mut conn) = scratch();
        let undo = UndoStore::default();
        for (k, v) in [("nope", "on"), ("detect_games", "maybe"), ("idle_minutes", "7"), ("weekly_goal", "0"), ("weekly_goal", "x"), ("week_start", "friday"), ("notif_permission", "granted")] {
            assert!(apply(&mut conn, &undo, k, v).is_err(), "{k}={v}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn display_prefs_and_onboarding_are_readable_at_startup() {
        let (dir, mut conn) = scratch();
        let undo = UndoStore::default();
        apply(&mut conn, &undo, "reduce_motion", "on").unwrap();
        apply(&mut conn, &undo, "text_scale", "1.25").unwrap();
        apply(&mut conn, &undo, "show_covers", "off").unwrap();
        let s = shell_prefs(&conn).unwrap();
        assert!(s.display.reduce_motion && !s.display.show_covers && s.display.text_scale == 1.25);
        assert!(!s.onboarding_done, "a fresh profile still owes onboarding");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn button_prompts_round_trip_and_default_to_auto() {
        let (dir, mut conn) = scratch();
        let undo = UndoStore::default();
        assert_eq!(shell_prefs(&conn).unwrap().display.button_prompts, "auto");
        apply(&mut conn, &undo, "button_prompts", "playstation").unwrap();
        assert_eq!(shell_prefs(&conn).unwrap().display.button_prompts, "playstation");
        assert!(apply(&mut conn, &undo, "button_prompts", "sega").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_connected_stores_come_from_config_and_auth_files() {
        let (dir, conn) = scratch();
        crate::secrets::save(&crate::steam_setup::key_path(&dir), b"abc").unwrap();
        std::fs::write(dir.join("gog_auth.json"), "{}").unwrap();
        let v = view(&conn, &dir);
        let connected: Vec<&str> = v.stores.rows.iter().filter(|r| r.connected).map(|r| r.id.as_str()).collect();
        assert_eq!(connected, ["steam", "gog"]);
        assert_eq!(v.stores.status.sub, "2 stores connected");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_name_is_one_field_in_the_view_and_the_banner_follows_permission() {
        let (dir, conn) = scratch();
        let undo = UndoStore::default();
        crate::profile::set_name(&conn, &undo, "Mira").unwrap().unwrap();
        let v = build_view(&conn, &dir, &dir, PermissionState::Denied).unwrap();
        assert_eq!(v.profile.name.value, "Mira");
        assert!(v.banner.is_some());
        std::fs::remove_dir_all(&dir).ok();
    }
}
