//! A library sync: the steps in order, for every store or for one, with progress and Cancel.
//! `run` is plain Rust (tests drive it against a local stub server); the Tauri commands at the
//! bottom put it on a worker thread and turn progress into `sync-progress` events.
//! See src-tauri/README.md "Background sync".

use crate::ipc::IpcResult;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use moth_core::i18n::Lang;
use moth_core::stores::Store;
use moth_core::sync::{progress, summary, SyncCounts, SyncOutcome, SyncPhase, SyncProgress, SyncSummary};
use rusqlite::Connection;
use tauri::{Emitter, State};

use crate::commands::AppState;
use crate::fetch;
use crate::key_http::ConnectorNet;
use crate::library_update::{connected_key_stores, is_steam_bucket, login_moved, stores_in, update_key_store, update_library, LibraryEnv, LibraryUpdate};
use crate::repo::{self, OwnedGame};
use crate::steam_stats::{fetch_steam_stats, StatsRun, SteamNet};
use crate::sync_control::{Gate, Stop, SyncControl};
use crate::wiping::Wiping;


pub struct SyncEnv<'a> {
    pub repo_root: &'a Path,
    pub data_dir: &'a Path,
    pub net: &'a SteamNet,
    pub connectors: &'a ConnectorNet,
    pub gate: &'a Gate,
    /// A Steam linked without a key is read from its public profile: `moth_core::steam_openid::STEAM_PROFILE_SHIPPED`
    /// in the app; with it off such a Steam is not read at all (it needs a key).
    pub keyless_steam: bool,
    /// Steam's and Heroic's own files on this PC are read; tests turn it off so they never see the machine they run on.
    pub read_this_pc: bool,
}

struct Config {
    /// The Steam credential: an access token from the Steam app sign-in, else the Web API key.
    key: Option<String>,
    /// A Steam app sign-in is saved.
    signed_in: bool,
    /// Why the saved Steam app sign-in gave no access token this time (expired, or Steam did not answer).
    session_failure: Option<String>,
    steam_id: Option<String>,
    linked: bool,
    /// The SteamID of a Steam connected without a key.
    public_id: Option<String>,
    lookup: Option<usize>,
    genres: Option<usize>,
    achievements: Option<usize>,
    art: Option<usize>,
    epic_art: Option<usize>,
}

fn read_config(repo_root: &Path, data_dir: &Path, conn: &Connection) -> Result<Config, String> {
    let doc = crate::json_io::read_json(&crate::paths::config_path(repo_root)).map_err(|e| e.to_string())?;
    let text = |k: &str| doc.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
    let limit = |k: &str| doc.get(k).and_then(|v| v.as_u64()).map(|n| n as usize);
    let lookup = limit("lookup_limit_per_run");
    let linked = crate::repo::linked_steam_id(conn).map_err(|e| e.to_string())?;
    Ok(Config {
        key: crate::steam_setup::steam_key(repo_root, data_dir),
        signed_in: false,
        session_failure: None,
        linked: linked.is_some(),
        steam_id: linked.or_else(|| text("steam_id")),
        public_id: crate::steam_setup::public_steam_id(data_dir),
        lookup,
        genres: limit("genre_limit_per_run").or(lookup),
        achievements: limit("achievements_limit_per_run").or(lookup),
        art: limit("art_limit_per_run").or(lookup),
        epic_art: limit("art_limit_per_run"),
    })
}

/// The lengths-only run after a failed HowLongToBeat read, once its wait is over: no store is contacted, and the
/// stored problem is replaced or cleared by what this run finds.
pub(crate) fn retry_lengths(repo_root: &Path, data_dir: &Path, conn: &Connection, gate: &Gate, now: chrono::DateTime<chrono::Utc>) -> Result<(), String> {
    let Some(status) = crate::hltb_status::load(data_dir) else { return Ok(()) };
    if !moth_core::hltb_problem::retry_due(&status, now) {
        return Ok(());
    }
    let config = read_config(repo_root, data_dir, conn)?;
    let account = config.steam_id.as_deref().unwrap_or(repo::CLOUD_BUCKET);
    let games = repo::load_owned_games(conn, account).map_err(|e| e.to_string())?;
    let uuid = repo::current_user(conn).map_err(|e| e.to_string())?;
    let finished = repo::load_prefs(conn, &uuid).map_err(|e| e.to_string())?.completed.into_keys().collect();
    let run = crate::hltb::FillRun { endpoints: &crate::hltb::HltbEndpoints::production(), gate, finished: &finished, limit: config.lookup };
    let from_gog = crate::hltb::fill_from_gog(conn, &games, &run, now).map_err(|e| e.to_string())?;
    let summary = crate::hltb::fill_times(conn, &games, &run).map_err(|e| e.to_string())?;
    if summary.looked_up > 0 || summary.problem.is_some() {
        crate::store_playtime::append_line(&repo_root.join("logs"), &summary.log_line());
        crate::hltb_status::record_paused(data_dir, summary.problem, now, summary.pause_secs);
    } else if summary.problem.is_none() && gate.check().is_ok() {
        crate::hltb_status::record(data_dir, None, now);
    }
    if summary.found + from_gog > 0 {
        crate::data_changed::announce(vec![moth_core::data_changed::DataArea::Library]);
    }
    Ok(())
}

/// One sync in flight. Steps add to `counts` and `failures`; `stop` is set when Cancel or a wipe ends it.
struct Run<'a> {
    env: &'a SyncEnv<'a>,
    scope: Option<Store>,
    emit: &'a dyn Fn(SyncProgress),
    config: Config,
    conn: Connection,
    counts: SyncCounts,
    failures: Vec<(Store, String)>,
    /// The stores among `failures` whose answer could not be read: marked until the next app version.
    unreadable: Vec<Store>,
    stop: Option<Stop>,
    update: LibraryUpdate,
    steam_off: bool,
    pc: Option<crate::installed_scan::Env>,
    local_steam: Option<(Vec<moth_core::installed::steam_local::LocalGame>, bool)>,
    heroic: Option<crate::heroic_library::HeroicLibrary>,
}

/// A saved GOG or Epic sign-in (they need no Steam account).
fn cloud_login(data_dir: &Path) -> Result<bool, String> {
    let mut locked = None;
    for file in ["gog_auth.json", "epic_auth.json"] {
        match crate::secrets::present(&data_dir.join(file)) {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(e) => locked = Some(e.to_string()),
        }
    }
    locked.map_or(Ok(false), Err)
}

/// Which `owned_games` bucket the Steam/GOG/Epic step writes to, `None` to skip it. Only a Steam-only sync
/// truly needs a SteamID; GOG and Epic sync under their own bucket until one is linked.
const NOTHING_CONNECTED: &str = moth_core::i18n::i18n_key("Nothing is connected yet. Connect a store in Settings first.");

fn library_account(steam_id: Option<&str>, scope: Option<Store>, cloud_login: bool, key_store: bool) -> Result<Option<String>, String> {
    match (steam_id, scope) {
        (Some(id), _) => Ok(Some(id.to_string())),
        (None, Some(Store::Steam)) => Err(moth_core::i18n::i18n_key("Steam isn't connected yet.").to_string()),
        (None, Some(Store::Gog | Store::Epic)) => Ok(Some(repo::CLOUD_BUCKET.to_string())),
        (None, None) if cloud_login => Ok(Some(repo::CLOUD_BUCKET.to_string())),
        (None, None) if key_store => Ok(None),
        (None, _) => Err(NOTHING_CONNECTED.to_string()),
    }
}

fn in_scope(scope: Option<Store>, store: Store) -> bool {
    scope.is_none_or(|s| s == store)
}

fn scoped(owned: &HashMap<String, OwnedGame>, scope: Option<Store>) -> HashMap<String, OwnedGame> {
    owned.iter().filter(|(a, _)| scope.is_none_or(|s| Store::of(a) == s)).map(|(a, g)| (a.clone(), g.clone())).collect()
}

fn library_env<'e>(env: &'e SyncEnv<'e>, steam: Option<&'e (String, String)>, public: Option<&'e str>, local: &'e [moth_core::installed::steam_local::LocalGame], partial: bool, heroic: &'e crate::heroic_library::HeroicLibrary, retry_unreadable: bool) -> LibraryEnv<'e> {
    LibraryEnv { repo_root: env.repo_root, data_dir: env.data_dir, net: env.net, connectors: env.connectors, steam: steam.map(|(k, i)| (k.as_str(), i.as_str())), steam_public: public, steam_local: local, steam_local_partial: partial, heroic, retry_unreadable, gate: env.gate }
}

impl Run<'_> {
    fn scope_id(&self) -> &'static str {
        self.scope.map_or("all", Store::id)
    }

    fn steam_pair(&self) -> Option<(&str, &str)> {
        Some((self.config.key.as_deref()?, self.config.steam_id.as_deref()?))
    }

    fn steam_failed(&self) -> bool {
        self.steam_off || self.failures.iter().any(|(s, _)| *s == Store::Steam)
    }

    fn halted(&mut self) -> bool {
        if self.stop.is_none() {
            self.stop = self.env.gate.check().err();
        }
        self.stop.is_some()
    }

    /// What GOG Galaxy's database and Heroic's caches hold (merged per store), read only when GOG or Epic is in scope and has no sign-in.
    fn heroic(&self) -> crate::heroic_library::HeroicLibrary {
        read_heroic(self.pc.as_ref(), self.env.data_dir, &self.conn, self.scope)
    }

    /// The games Steam's own files on this PC hold for the linked account; nothing when Steam is not in scope, is switched off, is not linked or is not here.
    fn local_steam(&self) -> (Vec<moth_core::installed::steam_local::LocalGame>, bool) {
        read_local_steam(self.pc.as_ref(), self.env.data_dir, &self.config, self.scope, self.steam_off)
    }

    /// Steam, GOG and Epic: one bucket under the SteamID.
    fn steam_bucket_library(&mut self, account: &str) -> Result<(), String> {
        if let Some(why) = self.config.session_failure.clone().filter(|_| in_scope(self.scope, Store::Steam) && !self.steam_off) {
            self.failures.push((Store::Steam, why));
        }
        if self.config.key.is_none() && in_scope(self.scope, Store::Steam) && !self.steam_off {
            if let Err(e) = crate::secrets::present(&crate::steam_setup::key_path(self.env.data_dir)) {
                self.failures.push((Store::Steam, moth_core::sync::short_reason(&e.to_string())));
            }
        }
        let steam = self.steam_pair().map(|(k, i)| (k.to_string(), i.to_string()));
        let public = if steam.is_none() { self.config.public_id.as_deref() } else { None };
        let (local, partial) = self.local_steam.take().unwrap_or_else(|| self.local_steam());
        let heroic = self.heroic.take().unwrap_or_else(|| self.heroic());
        let env = library_env(self.env, steam.as_ref(), public, &local, partial, &heroic, self.scope.is_some());
        let update = update_library(&mut self.conn, &env, account, self.scope, self.config.steam_id.clone().filter(|_| self.config.linked)).map_err(|e| e.to_string())?;
        self.tell_counts(&update);
        self.update.absorb(update);
        self.steam_shortcut_hours();
        Ok(())
    }

    /// The hours Steam kept for the non-Steam shortcuts of the linked account, on the library games they name; read under the same switches as `local_steam`.
    fn steam_shortcut_hours(&self) {
        let Some(pc) = self.pc.as_ref() else { return };
        let Some(id) = self.config.steam_id.as_deref().filter(|_| self.config.linked && in_scope(self.scope, Store::Steam) && !self.steam_off) else { return };
        let shortcuts = crate::steam_local_read::read_shortcuts(pc, Some(id), crate::first_run_steam::remembered_folder(self.env.data_dir).as_deref());
        if shortcuts.is_empty() {
            return;
        }
        match crate::imported_hours::record_steam_shortcuts(&self.conn, &shortcuts, Some(id), &chrono::Local::now().date_naive().to_string()) {
            Ok(n) => log::info!("steam shortcuts read={} hours_written={n}", shortcuts.len()),
            Err(e) => log::warn!("steam shortcuts: the hours were not written: {e:#}"),
        }
    }

    fn tell_counts(&self, update: &LibraryUpdate) {
        for store in &update.fetched {
            (self.emit)(progress(store.id(), SyncPhase::Library, update.counts.get(store).copied().unwrap_or(0) as u32, 0));
        }
    }

    /// itch.io and Xbox: each has its own bucket and is read only when its key is saved.
    fn key_store_libraries(&mut self) -> Result<(), String> {
        for store in connected_key_stores(self.env.data_dir, self.scope) {
            if self.halted() {
                break;
            }
            let no_heroic = crate::heroic_library::HeroicLibrary::default();
            let env = library_env(self.env, None, None, &[], false, &no_heroic, self.scope.is_some());
            let update = update_key_store(&mut self.conn, &env, store).map_err(|e| e.to_string())?;
            self.tell_counts(&update);
            self.update.absorb(update);
        }
        Ok(())
    }

    /// The bucket the Steam, GOG and Epic games live in: the SteamID, or the GOG/Epic bucket while there is none.
    /// A sync with nothing at all connected says so instead of failing on a missing SteamID.
    fn steam_account(&self) -> Result<Option<String>, String> {
        if self.config.steam_id.is_some() {
            return library_account(self.config.steam_id.as_deref(), self.scope, false, false);
        }
        let cloud = cloud_login(self.env.data_dir)?;
        let mut key_store = !connected_key_stores(self.env.data_dir, None).is_empty();
        if !key_store && !cloud {
            for store in [Store::Itch, Store::Xbox].into_iter().filter(|s| in_scope(self.scope, *s)) {
                key_store |= crate::secrets::present(&crate::key_connector::auth_path(self.env.data_dir, store)).map_err(|e| e.to_string())?;
            }
        }
        let found_here = || {
            let read = self.heroic();
            !(read.gog.is_empty() && read.epic.is_empty())
        };
        match library_account(None, self.scope, cloud, key_store) {
            Ok(None) | Err(_) if self.scope.is_none() && found_here() => Ok(Some(repo::CLOUD_BUCKET.to_string())),
            account => account,
        }
    }

    fn check_link(&self) -> Result<(), String> {
        let linked = repo::linked_steam_id(&self.conn).map_err(|e| e.to_string())?;
        let moved = match self.config.steam_id.as_deref() {
            Some(id) => linked.as_deref().is_some_and(|l| l != id) || (linked.is_none() && self.config.linked),
            None => linked.is_some(),
        };
        if moved {
            return Err(moth_core::i18n::i18n_key("The Steam account changed during the refresh; refresh again.").to_string());
        }
        Ok(())
    }

    fn library(&mut self) -> Result<(), String> {
        (self.emit)(progress(self.scope_id(), SyncPhase::Library, 0, 0));
        if self.scope == Some(Store::Local) {
            self.counts.games = repo::load_local_games(&self.conn).map_err(|e| e.to_string())?.len() as u32;
            return Ok(());
        }
        if self.scope.is_none_or(is_steam_bucket) {
            if let Some(account) = self.steam_account()? {
                let _linking = crate::disconnect::guard();
                self.check_link()?;
                if let Some(id) = self.config.steam_id.as_deref() {
                    crate::db::write_msg(&self.conn, |c| repo::adopt_cloud_bucket(c, id).map_err(|e| e.to_string()))?;
                }
                drop(_linking);
                self.steam_bucket_library(&account)?;
                self.check_link()?;
            }
        }
        self.key_store_libraries()?;
        self.classify()?;
        self.stop = self.stop.or(self.update.stop);
        self.failures.extend(self.update.failures.iter().cloned());
        self.unreadable.extend(self.update.unreadable.iter().copied());
        let update = &self.update;
        self.counts.games = stores_in(self.scope).iter().filter(|s| update.fetched.contains(s)).map(|s| update.counts.get(s).copied().unwrap_or(0) as u32).sum();
        self.counts.games_added = update.games_added as u32;
        self.counts.total_hours = update.total_hours;
        self.counts.achievements_checked += update.achievements_written;
        Ok(())
    }

    /// Tells games from soundtracks, DLC and tools; offline apart from the metadata the fetch brought.
    fn classify(&self) -> Result<(), String> {
        crate::game_kinds::reclassify(&self.conn, self.env.data_dir, &self.update.metas).map_err(|e| e.to_string())
    }

    /// Reports the entries newly kept out of the Library and takes them out of the game count.
    fn settle_kinds(&mut self) -> Result<(), String> {
        let user = repo::current_user(&self.conn).map_err(|e| e.to_string())?;
        let prefs = repo::load_prefs(&self.conn, &user).map_err(|e| e.to_string())?;
        self.counts.non_games_hidden = crate::game_kinds::announce(&self.conn, &prefs).map_err(|e| e.to_string())?;
        let hidden = crate::game_kinds::hidden_by_store(&self.conn, &prefs).map_err(|e| e.to_string())?;
        let out: usize = stores_in(self.scope).iter().filter(|s| self.update.fetched.contains(s)).map(|s| hidden.get(s).copied().unwrap_or(0)).sum();
        self.counts.games = self.counts.games.saturating_sub(out as u32);
        Ok(())
    }

    /// Drops the refreshed sign-in of a store whose login was removed or replaced since the sync began, so the
    /// steps after the library read cannot send an old account's token.
    fn forget_disconnected(&mut self) {
        let _held = crate::disconnect::guard();
        for store in [Store::Gog, Store::Epic] {
            if self.update.auth_generations.get(&store).is_some_and(|seen| login_moved(self.env.data_dir, store, *seen)) {
                self.update.auths.remove(&store);
                self.update.auth_generations.remove(&store);
            }
        }
    }

    /// Each connected store's wishlist into Moth's; failures are logged by the step and never reach the sync.
    fn wishlists(&mut self) {
        if self.halted() {
            return;
        }
        self.forget_disconnected();
        let stores: Vec<Store> = moth_core::wishlist_import::STORES.into_iter().filter(|s| in_scope(self.scope, *s)).collect();
        let steam = if self.steam_off { None } else { self.config.key.as_deref().zip(self.config.steam_id.as_deref()) };
        let connected = crate::wishlist_import::Connected { steam, steam_id: self.config.steam_id.as_deref(), auths: &self.update.auths };
        let ep = crate::wishlist_import::Endpoints::following(self.env.net);
        crate::wishlist_import::import_all(&mut self.conn, &ep, &stores, &connected, self.env.gate, &self.env.repo_root.join("logs"), &chrono::Local::now().date_naive().to_string());
    }

    fn itad_prices(&mut self) {
        if self.halted() {
            return;
        }
        if let Some(summary) = crate::itad_commands::refresh_in(&mut self.conn, self.env.data_dir, self.env.gate) {
            crate::store_playtime::append_line(&self.env.repo_root.join("logs"), &summary.log_line());
        }
    }

    fn owned(&self) -> Result<HashMap<String, OwnedGame>, String> {
        let account = self.config.steam_id.as_deref().unwrap_or(repo::CLOUD_BUCKET);
        repo::load_owned_games(&self.conn, account).map_err(|e| e.to_string())
    }

    fn enrich(&mut self, owned: &HashMap<String, OwnedGame>) -> Result<(), String> {
        if self.halted() {
            return Ok(());
        }
        self.hltb(owned)?;
        let elsewhere = self.release_dates_elsewhere();
        if !in_scope(self.scope, Store::Steam) || self.steam_failed() || self.halted() {
            if elsewhere {
                crate::finish_release::follow(&self.conn, self.env.data_dir, chrono::Local::now().date_naive()).map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        let mut targets = scoped(owned, self.scope);
        let parents = targets.clone();
        let uuid = repo::current_user(&self.conn).map_err(|e| e.to_string())?;
        for appid in repo::load_prefs(&self.conn, &uuid).map_err(|e| e.to_string())?.wishlist {
            targets.entry(appid.clone()).or_insert_with(|| OwnedGame { name: appid, playtime_minutes: 0, installed: None });
        }
        fetch::fetch_appdetails_cache(self.env.data_dir, &targets, self.config.genres, self.env.gate).map_err(|e| e.to_string())?;
        if !self.halted() {
            let known = targets.keys().cloned().collect();
            if let Err(e) = crate::dlc_releases::fetch_dlc_releases(self.env.data_dir, &parents, &known, self.config.genres, self.env.gate) {
                log::warn!("DLC release lookup failed: {e}");
            }
        }
        crate::finish_release::follow(&self.conn, self.env.data_dir, chrono::Local::now().date_naive()).map_err(|e| e.to_string())?;
        self.classify()
    }

    /// Release dates of the wishlist items Steam's appdetails pass does not cover (GOG, Epic, hand-added),
    /// on a full sync or a GOG or Epic one. A failure only means no date today, so it is logged and the
    /// sync goes on. True when the step ran.
    fn release_dates_elsewhere(&mut self) -> bool {
        if !matches!(self.scope, None | Some(Store::Gog | Store::Epic)) || self.halted() {
            return false;
        }
        let Ok(uuid) = repo::current_user(&self.conn) else { return false };
        let Ok(prefs) = repo::load_prefs(&self.conn, &uuid) else { return false };
        let items: Vec<(String, String)> = prefs.wishlist.into_iter().filter(|a| Store::of(a) != Store::Steam).map(|a| {
                let name = repo::game_name(&self.conn, &a).unwrap_or_else(|_| a.clone());
                (a, name)
            })
            .collect();
        if items.is_empty() {
            return false;
        }
        match crate::release_check::check_others(self.env.data_dir, &items, self.config.genres, self.env.gate) {
            Ok(s) if s.checked + s.failed > 0 => log::info!("release dates elsewhere checked={} failed={}", s.checked, s.failed),
            Ok(_) => {}
            Err(e) => log::warn!("release date lookup failed: {e}"),
        }
        true
    }

    fn hltb(&mut self, owned: &HashMap<String, OwnedGame>) -> Result<(), String> {
        let uuid = repo::current_user(&self.conn).map_err(|e| e.to_string())?;
        let prefs = repo::load_prefs(&self.conn, &uuid).map_err(|e| e.to_string())?;
        let finished = prefs.completed.into_keys().collect();
        let games = scoped(owned, self.scope);
        let limited = crate::hltb_status::lookups_held(self.env.data_dir, chrono::Utc::now());
        if limited {
            log::info!("hltb: rate limited or refused, lookups wait");
        }
        let endpoints = crate::hltb::HltbEndpoints::production();
        let mut run = crate::hltb::FillRun { endpoints: &endpoints, gate: self.env.gate, finished: &finished, limit: self.config.lookup };
        let from_gog = crate::hltb::fill_from_gog(&self.conn, &games, &run, chrono::Utc::now()).map_err(|e| e.to_string())?;
        if from_gog > 0 {
            crate::store_playtime::append_line(&self.env.repo_root.join("logs"), &format!("hltb: {from_gog} found on GOG"));
        }
        if limited {
            run.limit = Some(0);
        }
        let summary = crate::hltb::fill_times(&self.conn, &games, &run).map_err(|e| e.to_string())?;
        if summary.looked_up > 0 || summary.problem.is_some() {
            crate::store_playtime::append_line(&self.env.repo_root.join("logs"), &summary.log_line());
            crate::hltb_status::record_paused(self.env.data_dir, summary.problem, chrono::Utc::now(), summary.pause_secs);
        }
        self.igdb(&games, &finished, &prefs.manual_times.into_keys().collect());
        Ok(())
    }

    /// IGDB for the games HowLongToBeat left without a main time, with the person's own Twitch key, else
    /// through Moth's relay when it has an address; a failure here only means fewer lengths, so it is
    /// logged and the sync goes on.
    fn igdb(&mut self, games: &HashMap<String, OwnedGame>, finished: &HashSet<String>, typed: &HashSet<String>) {
        if self.halted() {
            return;
        }
        let key = crate::igdb_key::load(self.env.data_dir);
        let run = crate::igdb::FillRun { endpoints: &crate::igdb::IgdbEndpoints::production(), gate: self.env.gate, finished, limit: self.config.lookup, typed };
        match crate::igdb::fill_times(&self.conn, games, key.as_ref(), &run) {
            Ok(summary) if summary.looked_up > 0 => crate::store_playtime::append_line(&self.env.repo_root.join("logs"), &summary.log_line()),
            Ok(_) => {}
            Err(e) => log::warn!("igdb times: {e:#}"),
        }
    }

    /// Genres, themes and modes from GOG's GamesDB for the games in scope; a failure here only means
    /// fewer filters, so it is logged and the sync goes on.
    fn tags(&mut self, owned: &HashMap<String, OwnedGame>) {
        if self.halted() {
            return;
        }
        if let Err(e) = crate::game_tags::fill(self.env.data_dir, &scoped(owned, self.scope), self.config.genres, self.env.gate) {
            log::warn!("game tags: {e:#}");
        }
    }

    /// Game Pass's "Leaving soon" lists, on a full sync, at most daily and only while a copy is marked
    /// Game Pass; a failure only leaves the last read in place.
    fn game_pass(&mut self) {
        if self.scope.is_some() || self.halted() {
            return;
        }
        if let Err(e) = crate::game_pass::refresh(&self.conn, self.env.data_dir, self.env.gate) {
            log::warn!("Game Pass leaving soon: {e:#}");
        }
    }

    fn steam_achievements(&mut self, owned: &HashMap<String, OwnedGame>) -> Result<(), String> {
        let Some((key, steam_id)) = self.steam_pair().map(|(k, i)| (k.to_string(), i.to_string())) else { return Ok(()) };
        let run = StatsRun { net: self.env.net, key: &key, steam_id: &steam_id, gate: self.env.gate, progress: self.emit, today: chrono::Local::now().date_naive(), limit: self.config.achievements, verified: self.update.fetched.contains(&Store::Steam) };
        let out = fetch_steam_stats(&run, self.env.data_dir, owned).map_err(|e| e.to_string())?;
        let c = &mut self.counts;
        (c.achievements_checked, c.achievements_private, c.achievements_none, c.achievements_failed, c.rarity_filled) = (out.checked, out.private, out.none, out.failed, out.rarity_filled);
        self.stop = self.stop.or(out.stop);
        if let Some(why) = out.aborted.as_deref().or(if out.failed > 0 { out.error() } else { None }) {
            self.failures.push((Store::Steam, moth_core::sync::short_reason(why)));
        }
        Ok(())
    }

    fn gog_achievements(&mut self, owned: &HashMap<String, OwnedGame>) -> Result<(), String> {
        self.forget_disconnected();
        let Some(auth) = self.update.auths.get(&Store::Gog) else { return Ok(()) };
        let ids: Vec<String> = owned.keys().filter(|a| Store::of(a) == Store::Gog).cloned().collect();
        let (checked, stop) = fetch::fetch_gog_achievements(self.env.data_dir, auth, &ids, self.config.achievements, self.env.gate, self.emit).map_err(|e| e.to_string())?;
        self.counts.achievements_checked += checked as u32;
        self.stop = self.stop.or(stop);
        Ok(())
    }

    fn achievements(&mut self, owned: &HashMap<String, OwnedGame>) -> Result<(), String> {
        if in_scope(self.scope, Store::Steam) && !self.steam_failed() && !self.halted() {
            self.check_link()?;
            self.steam_achievements(owned)?;
        }
        if in_scope(self.scope, Store::Gog) && !self.halted() {
            self.gog_achievements(owned)?;
        }
        Ok(())
    }

    fn art(&mut self, owned: &HashMap<String, OwnedGame>) -> Result<(), String> {
        if in_scope(self.scope, Store::Steam) && !self.steam_failed() && !self.halted() {
            let art = fetch::fetch_art(self.env.data_dir, owned, self.config.art, self.env.gate, self.emit).map_err(|e| e.to_string())?;
            self.counts.art_checked = art.checked as u32;
            self.stop = self.stop.or(art.stop);
        }
        if in_scope(self.scope, Store::Epic) && !self.halted() && !repo::connector_off(&self.conn, "epic") {
            self.forget_disconnected();
            let epic = self.update.auths.get(&Store::Epic);
            fetch::fetch_epic_art(self.env.data_dir, &fetch::EpicEndpoints::production(), epic, owned, self.config.epic_art, self.env.gate, self.emit).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn profile(&mut self) {
        if !in_scope(self.scope, Store::Steam) || self.halted() || self.steam_failed() {
            return;
        }
        if let Some((key, id)) = self.steam_pair() {
            if let Err(e) = fetch::fetch_profile(&self.conn, &self.env.net.base, key, id) {
                log::warn!("steam profile read failed reason={}", moth_core::diag_log::value(&e.to_string()));
            }
        }
    }

    /// Records each store's outcome for its health chip. A cancelled sync records nothing.
    fn record(&self) {
        let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        for store in stores_in(self.scope).into_iter().chain((self.scope == Some(Store::Local)).then_some(Store::Local)) {
            let failure = self.failures.iter().find(|(s, _)| *s == store);
            let saved = match failure {
                Some((_, why)) => {
                    let detail = format!("{} sync failed: {why}", store.id());
                    if self.unreadable.contains(&store) {
                        let _ = crate::store_unreadable::mark(self.env.data_dir, store.id(), crate::store_unreadable::APP_VERSION);
                        crate::problems::record_catalog(moth_core::problem_report::ProblemKind::Sync, moth_core::error_catalog::CatalogKind::StoreAnswerChanged, Some(&detail));
                    } else {
                        crate::problems::record_classified(moth_core::problem_report::ProblemKind::Sync, &detail, moth_core::error_catalog::Source::Store);
                    }
                    crate::sync_state::record_error(&self.conn, store.id(), why)
                }
                None if self.update.fetched.contains(&store) || store == Store::Local => {
                    let failed = format!("{} sync failed", store.id());
                    crate::problems::mark_fixed(moth_core::error_catalog::CatalogKind::StoreLoginExpired, Some(&failed));
                    crate::problems::mark_fixed(moth_core::error_catalog::CatalogKind::StoreAnswerChanged, Some(&failed));
                    crate::sync_state::record_success(&self.conn, self.env.data_dir, store.id(), &at)
                }
                None => Ok(()),
            };
            if let Err(e) = saved {
                log::warn!("store health not saved store={} reason={}", store.id(), moth_core::diag_log::value(&e.to_string()));
            }
        }
    }
}

fn wipe_message(gate: &Gate) -> String {
    gate.wiping_flag().check().err().unwrap_or_else(|| moth_core::background::Refusal::Wiping.message().to_string())
}

fn fail_lines(failures: &[(Store, String)]) -> Vec<String> {
    failures.iter().map(|(s, why)| format!("{}: {why}", s.name())).collect()
}

fn read_heroic(pc: Option<&crate::installed_scan::Env>, data_dir: &Path, conn: &Connection, scope: Option<Store>) -> crate::heroic_library::HeroicLibrary {
    let Some(pc) = pc else { return Default::default() };
    let signed_in = |file: &str| crate::secrets::present(&data_dir.join(file)).unwrap_or(false);
    let wanted = [(Store::Gog, "gog_auth.json"), (Store::Epic, "epic_auth.json")].into_iter().any(|(s, file)| in_scope(scope, s) && !signed_in(file));
    if !wanted {
        return Default::default();
    }
    let prefs = crate::launcher_places::load(conn).unwrap_or_default();
    crate::galaxy_library::merged(crate::galaxy_library::read(&pc.paths), crate::heroic_library::read(&pc.paths, &prefs)).0
}

fn read_local_steam(pc: Option<&crate::installed_scan::Env>, data_dir: &Path, config: &Config, scope: Option<Store>, steam_off: bool) -> (Vec<moth_core::installed::steam_local::LocalGame>, bool) {
    let Some(pc) = pc else { return Default::default() };
    let Some(id) = config.steam_id.as_deref().filter(|_| config.linked && in_scope(scope, Store::Steam) && !steam_off) else { return Default::default() };
    match crate::steam_local_read::read_with_folder(pc, Some(id), crate::first_run_steam::remembered_folder(data_dir).as_deref()) {
        crate::steam_local_read::LocalRead::Found { chosen, games, accounts } if chosen.steam_id == id => (games, accounts.len() > 1),
        _ => Default::default(),
    }
}

fn open_run<'a>(env: &'a SyncEnv<'a>, pc: Option<crate::installed_scan::Env>, scope: Option<Store>, emit: &'a dyn Fn(SyncProgress)) -> Result<Run<'a>, String> {
    env.gate.check().map_err(|_| wipe_message(env.gate))?;
    let conn = crate::db::open(&env.data_dir.join("moth.sqlite3")).map_err(|e| e.to_string())?;
    let mut config = read_config(env.repo_root, env.data_dir, &conn)?;
    if !env.keyless_steam {
        config.public_id = None;
    }
    if !repo::connector_off(&conn, "steam") && scope.is_none_or(|s| s == Store::Steam) {
        steam_session(&mut config, env);
    }
    let steam_off = repo::connector_off(&conn, "steam");
    if let Some(store @ (Store::Steam | Store::Gog | Store::Epic | Store::Itch | Store::Xbox)) = scope {
        if repo::connector_off(&conn, store.id()) {
            return Err(moth_core::unofficial::turned_off_message(repo::language(&conn), store.name()));
        }
    }
    let mut local_steam = None;
    let mut heroic = None;
    if scope == Some(Store::Steam) && ((config.key.is_none() && config.public_id.is_none() && !config.signed_in) || config.steam_id.is_none()) {
        crate::secrets::present(&crate::steam_setup::key_path(env.data_dir)).map_err(|e| e.to_string())?;
        let found = read_local_steam(pc.as_ref(), env.data_dir, &config, scope, steam_off);
        if found.0.is_empty() {
            return Err(moth_core::i18n::i18n_key("Steam isn't connected yet.").to_string());
        }
        local_steam = Some(found);
    }
    if let Some(store @ (Store::Gog | Store::Epic)) = scope {
        let file = if store == Store::Gog { "gog_auth.json" } else { "epic_auth.json" };
        if config.steam_id.is_none() && !crate::secrets::present(&env.data_dir.join(file)).map_err(|e| e.to_string())? {
            let found = read_heroic(pc.as_ref(), env.data_dir, &conn, scope);
            let present = if store == Store::Gog { !found.gog.is_empty() } else { !found.epic.is_empty() };
            if !present {
                return Err(moth_core::i18n::tr_with(repo::language(&conn), "{} isn't connected yet.", &[store.name()]));
            }
            heroic = Some(found);
        }
    }
    if let Some(store @ (Store::Itch | Store::Xbox)) = scope {
        if connected_key_stores(env.data_dir, scope).is_empty() {
            crate::secrets::present(&crate::key_connector::auth_path(env.data_dir, store)).map_err(|e| e.to_string())?;
            return Err(moth_core::i18n::tr_with(repo::language(&conn), "{} isn't connected yet.", &[store.name()]));
        }
    }
    Ok(Run { env, scope, emit, config, conn, counts: SyncCounts::default(), failures: vec![], unreadable: vec![], stop: None, update: LibraryUpdate::default(), steam_off, pc, local_steam, heroic })
}

/// The Steam app sign-in, when one is saved, gives the sync an access token in place of the key (so a private
/// profile reads). One Steam can no longer take is a failure the Steam row reads as "sign-in expired"; the key,
/// when there is one too, still reads the library meanwhile. While the QR sign-in is off `access_for_sync` deletes
/// a saved sign-in and answers `None`, so the key or the public profile is used as if none were saved.
fn steam_session(config: &mut Config, env: &SyncEnv) {
    apply_session(config, crate::steam_qr::access_for_sync(&crate::steam_qr::Endpoints::following(env.net), env.data_dir, chrono::Utc::now().timestamp()));
}

fn apply_session(config: &mut Config, access: crate::steam_qr::Access) {
    use crate::steam_qr::Access;
    match access {
        Access::None => {}
        Access::Token(token) => {
            config.signed_in = true;
            config.key = Some(token);
        }
        Access::Expired => {
            config.signed_in = true;
            config.session_failure = Some(crate::steam_qr::EXPIRED.to_string());
        }
        Access::Unavailable(why) => {
            config.signed_in = true;
            if config.key.is_none() {
                config.session_failure = Some(moth_core::sync::short_reason(&why));
            }
        }
    }
}

fn finish(mut run: Run) -> Result<SyncSummary, String> {
    let label = run.scope_id();
    if run.stop == Some(Stop::Wiping) {
        return Err(wipe_message(run.env.gate));
    }
    if run.stop == Some(Stop::Cancelled) {
        return Ok(summary(Lang::English, SyncOutcome::Cancelled, label, run.counts, fail_lines(&run.failures)));
    }
    run.record();
    if let Err(e) = run.settle_kinds() {
        log::warn!("hidden-kind count not settled reason={}", moth_core::diag_log::value(&e));
    }
    if run.scope.is_some() && run.update.fetched.is_empty() && !run.failures.is_empty() && run.scope != Some(Store::Local) {
        return Err(run.failures[0].1.clone());
    }
    Ok(summary(Lang::English, SyncOutcome::Done, label, run.counts, fail_lines(&run.failures)))
}

/// Syncs every cloud store (`scope` None) or one store: library, hours and genres, achievements and
/// rarity, art. Errors are only for what stops the whole sync (no Steam ID, a wipe, a refused single store).
pub fn run(env: &SyncEnv, scope: Option<Store>, emit: &dyn Fn(SyncProgress)) -> Result<SyncSummary, String> {
    let pc = env.read_this_pc.then(|| crate::installed_scan::Env::from_process(None, vec![]));
    run_with_pc(env, pc, scope, emit)
}

fn run_with_pc(env: &SyncEnv, pc: Option<crate::installed_scan::Env>, scope: Option<Store>, emit: &dyn Fn(SyncProgress)) -> Result<SyncSummary, String> {
    let mut sync = open_run(env, pc, scope, emit)?;
    if let Err(e) = sync.library() {
        if e == NOTHING_CONNECTED {
            sync.itad_prices();
        }
        return Err(e);
    }
    sync.wishlists();
    sync.itad_prices();
    if matches!(scope, Some(Store::Local | Store::Itch | Store::Xbox)) {
        return finish(sync);
    }
    let owned = sync.owned()?;
    sync.enrich(&owned)?;
    sync.tags(&owned);
    sync.game_pass();
    sync.achievements(&owned)?;
    sync.art(&owned)?;
    sync.profile();
    finish(sync)
}

/// What one sync covers; `hoyoverse` is a legacy alias of `local`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[cfg_attr(test, derive(serde::Serialize, ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SyncScope {
    All,
    Steam,
    Gog,
    Epic,
    Itch,
    Xbox,
    Local,
    Hoyoverse,
}

impl SyncScope {
    fn store(self) -> Option<Store> {
        match self {
            SyncScope::All => None,
            SyncScope::Steam => Some(Store::Steam),
            SyncScope::Gog => Some(Store::Gog),
            SyncScope::Epic => Some(Store::Epic),
            SyncScope::Itch => Some(Store::Itch),
            SyncScope::Xbox => Some(Store::Xbox),
            SyncScope::Local | SyncScope::Hoyoverse => Some(Store::Local),
        }
    }
}

/// What a refused second sync gets back instead of an error.
fn already_running(lang: Lang, label: &str) -> SyncSummary {
    summary(lang, SyncOutcome::AlreadyRunning, label, SyncCounts::default(), vec![])
}

async fn start(app: tauri::AppHandle, state: &AppState, control: &SyncControl, wiping: &Wiping, scope: Option<Store>) -> Result<SyncSummary, String> {
    let label = scope.map_or("all", Store::id);
    let lang = state.open_read().map(|c| repo::language(&c)).unwrap_or_default();
    let Some(guard) = control.begin(label) else { return Ok(already_running(lang, label)) };
    let tasks = crate::tasks::Tasks::of(&app);
    let work = match tasks.as_ref().map(|t| t.enter("library_sync")).transpose() {
        Ok(work) => work,
        Err(moth_core::background::Refusal::Wiping) => return Err(wiping.check().err().unwrap_or_default()),
        Err(_) => return Err(moth_core::i18n::i18n_key("Moth is restoring or closing, so this refresh was not started.").to_string()),
    };
    let (repo_root, data_dir, gate, emitter) = (state.repo_root.clone(), state.data_dir.clone(), control.gate(wiping).with_background(tasks), app.clone());
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let _work = work;
        let (net, connectors) = (SteamNet::default(), ConnectorNet::default());
        let env = SyncEnv { repo_root: &repo_root, data_dir: &data_dir, net: &net, connectors: &connectors, gate: &gate, keyless_steam: moth_core::steam_openid::STEAM_PROFILE_SHIPPED, read_this_pc: true };
        let lines = std::sync::Mutex::new(moth_core::sync::ImportLines::default());
        run(&env, scope, &|p| {
            let p = match lines.lock() {
                Ok(mut lines) => lines.fill(lang, p),
                Err(_) => p,
            };
            let _ = emitter.emit(crate::events::SYNC_PROGRESS, p);
        })
    })
    .await
    .map_err(|e| e.to_string());
    crate::covers::spawn_fill(app.clone());
    if !matches!(&result, Ok(Ok(r)) if r.outcome == SyncOutcome::AlreadyRunning) {
        crate::data_changed::announce(vec![moth_core::data_changed::DataArea::Library, moth_core::data_changed::DataArea::Sessions]);
    }
    let result = result??.in_lang(lang);
    if result.outcome == SyncOutcome::Done {
        crate::installed_run::request(&app, crate::installed_run::Trigger::AfterSync);
    }
    Ok(result)
}

/// The automatic sync (`routines`): the same full sync, one at a time with any the person starts.
pub async fn start_background(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    let (state, control, wiping) = (app.state::<AppState>(), app.state::<SyncControl>(), app.state::<Wiping>());
    start(app.clone(), &state, &control, &wiping, None).await.map(|_| ())
}

/// Syncs every connected store. Runs on a worker thread; progress arrives as `sync-progress` events.
#[tauri::command]
pub async fn sync_library(app: tauri::AppHandle, state: State<'_, AppState>, control: State<'_, SyncControl>, wiping: State<'_, Wiping>) -> IpcResult<SyncSummary> {
    Ok(start(app, &state, &control, &wiping, None).await?)
}

/// Syncs one store (`steam`, `gog`, `epic`, `itch`, `xbox` or `local`) with the same steps as the full sync.
#[tauri::command]
pub async fn sync_store(app: tauri::AppHandle, state: State<'_, AppState>, control: State<'_, SyncControl>, wiping: State<'_, Wiping>, store: SyncScope) -> IpcResult<SyncSummary> {
    Ok(start(app, &state, &control, &wiping, store.store()).await?)
}

/// Asks the running sync to stop after the call in flight; what it fetched is kept.
#[tauri::command]
pub fn cancel_sync(control: State<'_, SyncControl>) -> bool {
    control.cancel()
}

#[cfg(test)]
mod key_tests;
#[cfg(test)]
mod kind_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod fill_scan {
    #[test]
    fn a_finished_sync_asks_for_a_cover_fill() {
        let src = include_str!("sync.rs");
        let body = crate::test_support::body_of(src, "fn start(");
        let (joined, spawned, propagated) = (body.find(".map_err(|e| e.to_string());").expect("join result kept"), body.find("spawn_fill(").expect("sync's start must spawn a cover fill"), body.find("result??").expect("error propagated"));
        assert!(joined < spawned && spawned < propagated, "a sync that wrote games and then failed or was cancelled still asks for a fill");
        let between = &body[joined..spawned];
        assert!(!between.contains("if ") && !between.contains("match "), "the fill is asked for unconditionally");
    }
}
#[cfg(test)]
mod wishlist_tests;
#[cfg(test)]
mod qr_tests;
