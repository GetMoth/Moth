//! The library step of a sync, split by store so a full sync and a per-store "Sync now" share one
//! code path. Each store function returns that store's games; `update_library` merges them into
//! `owned_games` without touching the stores that were not fetched (or that failed). See
//! src-tauri/README.md "Background sync".

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{anyhow, Result};
use moth_core::game_kind::StoreMeta;
use moth_core::store_playtime::{Playtime, PlaytimeReport};
use moth_core::stores::Store;
use moth_core::unofficial::{key_library_apply, KeyLibraryApply};
use serde_json::Value;

use crate::key_connector::{read_auth, KeyAuth};
use crate::key_http::ConnectorNet;
use crate::repo::SnapshotRow;
use crate::repo::OwnedGame;
use crate::steam_stats::SteamNet;
use crate::sync_control::{Gate, Stop};

/// Everything the store fetchers need that is not the database.
pub struct LibraryEnv<'a> {
    pub repo_root: &'a Path,
    pub data_dir: &'a Path,
    pub net: &'a SteamNet,
    pub connectors: &'a ConnectorNet,
    /// Web API key and SteamID, when Steam is connected.
    pub steam: Option<(&'a str, &'a str)>,
    /// The SteamID of a Steam connected without a key; its library is read from the public profile.
    pub steam_public: Option<&'a str>,
    /// What Steam's own files on this PC hold for the linked account (empty when Steam is not here or not readable).
    pub steam_local: &'a [moth_core::installed::steam_local::LocalGame],
    pub steam_local_partial: bool,
    /// What Heroic's own caches hold; stands in for a GOG or Epic that has no sign-in.
    pub heroic: &'a crate::heroic_library::HeroicLibrary,
    /// True for an explicit single-store manual retry, which tries a store even when marked unreadable in this version.
    pub retry_unreadable: bool,
    pub gate: &'a Gate,
}

pub struct StoreLibrary {
    pub store: Store,
    pub games: HashMap<String, OwnedGame>,
    /// GOG/Epic tokens after the refresh, so the achievements and art steps reuse them (Epic's rotate).
    pub auth: Option<Value>,
    /// What the store said each entry is, for telling games from soundtracks and tools.
    pub meta: HashMap<String, StoreMeta>,
    /// Epic only: what to do with the stored state token once the games are saved.
    pub token: crate::epic_sync::TokenChange,
    /// GOG/Epic: the disconnect generation the refreshed sign-in was read under (0 for stores without one).
    pub generation: u64,
    /// The games the snapshot books as measured: those whose minutes this read carried, and listed games without hours that have no saved minutes and no recorded play, which count as a measured 0 (keyless Steam: any such game beside games with hours; Xbox: only a title answered with an explicit `minutesPlayed: 0`). Any other game listed without minutes keeps its saved minutes and is snapshotted as listed but not measured.
    pub measured: HashSet<String>,
    /// The games the answer itself contained; a partial public list is laid over the saved rows, which are not listed.
    pub listed: HashSet<String>,
    /// Steam only: the games found in Steam's files on this PC that the key's list does not hold (family-shared).
    pub family: HashSet<String>,
}

#[derive(Default)]
pub struct LibraryUpdate {
    pub fetched: Vec<Store>,
    /// Games per store after the merge.
    pub counts: HashMap<Store, usize>,
    pub total_hours: f64,
    pub games_added: usize,
    pub auths: HashMap<Store, Value>,
    /// The disconnect generation each entry of `auths` was read under.
    pub auth_generations: HashMap<Store, u64>,
    /// One entry per store that was connected but could not be read: (store, short reason).
    pub failures: Vec<(Store, String)>,
    /// The stores among `failures` whose answer could not be read (`UnreadableAnswer`).
    pub unreadable: Vec<Store>,
    pub stop: Option<Stop>,
    /// Achievement entries a key-connected store wrote (Xbox).
    pub achievements_written: u32,
    /// Store metadata received by this update, by appid.
    pub metas: HashMap<String, StoreMeta>,
}

fn steam_library(env: &LibraryEnv, conn: &rusqlite::Connection, store_account: &str) -> Result<Option<StoreLibrary>> {
    let Some((key, id)) = env.steam else {
        if env.steam_public.is_none() && !env.steam_local.is_empty() {
            return local_steam_library(env, conn, store_account).map(Some);
        }
        return public_steam_library(env, conn, store_account);
    };
    let url = format!("{}/IPlayerService/GetOwnedGames/v1/", env.net.base);
    let mut games: HashMap<String, OwnedGame> = crate::fetch::fetch_owned_games_from(&url, key, id)?
        .into_iter()
        .map(|g| (g.appid.to_string(), OwnedGame { name: g.name, playtime_minutes: g.playtime_forever, installed: None }))
        .collect();
    let saved = crate::repo::load_owned_games(conn, store_account)?;
    believe_answer(Store::Steam, games.len(), &saved)?;
    let measured: HashSet<String> = games.keys().cloned().collect();
    let listed = measured.clone();
    let remembered = if env.steam_local.is_empty() || env.steam_local_partial { crate::repo::load_family_shared(conn, store_account)? } else { HashSet::new() };
    let family = crate::steam_local_read::family_shared(env.steam_local, &remembered, &saved, &mut games);
    Ok(Some(StoreLibrary { store: Store::Steam, games, auth: None, meta: HashMap::new(), token: Default::default(), generation: 0, measured, listed, family }))
}

/// Steam with no key and no profile link: the library is what Steam's own files on this PC hold. Every game counts as playable and none is tagged, since nothing tells owned from family-shared until a key is added.
/// A read that lists fewer than half the saved games (Steam rebuilding its cache) is laid over the saved rows instead of replacing them, and saved minutes stay when larger.
fn local_steam_library(env: &LibraryEnv, conn: &rusqlite::Connection, store_account: &str) -> Result<StoreLibrary> {
    let saved: HashMap<String, OwnedGame> = crate::repo::load_owned_games(conn, store_account)?.into_iter().filter(|(appid, _)| Store::of(appid) == Store::Steam).collect();
    let mut games = local_rows(env.steam_local, saved.clone());
    let listed: HashSet<String> = if env.steam_local_partial {
        for (appid, game) in saved {
            games.entry(appid).or_insert(game);
        }
        env.steam_local.iter().map(|g| g.appid.to_string()).collect()
    } else {
        games.keys().cloned().collect()
    };
    let mut measured: HashSet<String> = games.iter().filter(|(a, g)| g.playtime_minutes > 0 && listed.contains(*a)).map(|(a, _)| a.clone()).collect();
    let played = crate::repo::appids_with_sessions(conn).unwrap_or_default();
    measured.extend(moth_core::store_playtime::unplayed_unreported(&listed, &measured, |a| played.contains(a)));
    Ok(StoreLibrary { store: Store::Steam, games, auth: None, meta: HashMap::new(), token: Default::default(), generation: 0, measured, listed, family: Default::default() })
}

fn local_over_saved(env: &LibraryEnv, conn: &rusqlite::Connection, store_account: &str) -> Result<StoreLibrary> {
    let mut lib = local_steam_library(env, conn, store_account)?;
    for (appid, game) in crate::repo::load_owned_games(conn, store_account)?.into_iter().filter(|(appid, _)| Store::of(appid) == Store::Steam) {
        lib.games.entry(appid).or_insert(game);
    }
    lib.family = crate::repo::load_family_shared(conn, store_account)?;
    Ok(lib)
}

fn local_rows(local: &[moth_core::installed::steam_local::LocalGame], saved: HashMap<String, OwnedGame>) -> HashMap<String, OwnedGame> {
    let games: HashMap<String, OwnedGame> = local
        .iter()
        .map(|g| {
            let appid = g.appid.to_string();
            let minutes = i64::try_from(g.minutes).unwrap_or(i64::MAX).max(saved.get(&appid).map_or(0, |s| s.playtime_minutes));
            (appid, OwnedGame { name: g.name.clone(), playtime_minutes: minutes, installed: None })
        })
        .collect();
    if !shrunk(games.len(), saved.len()) {
        return games;
    }
    let mut kept = saved;
    kept.extend(games);
    kept
}

fn shrunk(read: usize, saved: usize) -> bool {
    saved >= 4 && read * 2 < saved
}

/// Steam read from the public profile: no key, so hours only where the document carries them.
fn public_steam_library(env: &LibraryEnv, conn: &rusqlite::Connection, store_account: &str) -> Result<Option<StoreLibrary>> {
    use moth_core::steam_public::{Games, PRIVATE_ERROR};
    let Some(id) = env.steam_public else { return Ok(None) };
    let reader = |english: &str| anyhow!(crate::steam_public_fetch::for_reader(crate::repo::language(conn), english).message);
    let list = match crate::steam_public_fetch::games(&env.net.community, id).map_err(|e| reader(&e))? {
        Games::List(list) => list,
        Games::Private => return Err(anyhow!(PRIVATE_ERROR)),
        Games::Unreadable => return Err(reader(crate::steam_public_fetch::STEAM_UNREADABLE)),
    };
    let saved: HashMap<String, OwnedGame> = crate::repo::load_owned_games(conn, store_account)?.into_iter().filter(|(appid, _)| Store::of(appid) == Store::Steam).collect();
    let mut measured: HashSet<String> = list.games.iter().filter(|g| g.playtime_minutes.is_some()).map(|g| g.appid.to_string()).collect();
    let listed: HashSet<String> = list.games.iter().map(|g| g.appid.to_string()).collect();
    let games = public_rows(list, &saved)?;
    let played = crate::repo::appids_with_sessions(conn)?;
    measured.extend(moth_core::store_playtime::unplayed_unreported(&listed, &measured, |a| played.contains(a) || games.get(a).is_some_and(|g| g.playtime_minutes > 0)));
    Ok(Some(StoreLibrary { store: Store::Steam, games, auth: None, meta: HashMap::new(), token: Default::default(), generation: 0, measured, listed, family: Default::default() }))
}

/// The Steam rows after a public-profile read: the list itself when it is whole, the saved rows with the
/// list laid over them when some entry could not be read, and a refusal for an empty list over a saved
/// library. A game without hours keeps its saved minutes.
fn public_rows(list: moth_core::steam_public::PublicList, saved: &HashMap<String, OwnedGame>) -> Result<HashMap<String, OwnedGame>> {
    let fresh: HashMap<String, OwnedGame> = list
        .games
        .iter()
        .map(|g| {
            let appid = g.appid.to_string();
            let minutes = moth_core::steam_public::minutes_to_store(g, saved.get(&appid).map(|s| s.playtime_minutes));
            (appid, OwnedGame { name: g.name.clone(), playtime_minutes: minutes, installed: None })
        })
        .collect();
    match key_library_apply(list.complete, fresh.len(), saved.len()) {
        KeyLibraryApply::Refuse => Err(anyhow!("Steam answered with an empty games list while {} are saved; nothing changed", saved.len())),
        KeyLibraryApply::Replace => Ok(fresh),
        KeyLibraryApply::Merge => {
            let mut merged = saved.clone();
            merged.extend(fresh);
            Ok(merged)
        }
    }
}

/// A whole GOG or Epic answer replaces the store's saved rows, except an empty one over saved games,
/// which is not believed: the sync fails and the rows stay.
fn believe_answer(store: Store, fetched: usize, saved: &HashMap<String, OwnedGame>) -> Result<()> {
    let stored = saved.keys().filter(|appid| Store::of(appid) == store).count();
    match key_library_apply(true, fetched, stored) {
        KeyLibraryApply::Refuse => Err(anyhow!("{} answered with an empty games list while {stored} are saved; nothing changed", store.name())),
        KeyLibraryApply::Replace | KeyLibraryApply::Merge => Ok(()),
    }
}

/// A store with no sign-in, read from Heroic's caches: its saved minutes stay when they are larger, and nothing counts as measured (Heroic only knows play it ran itself).
fn heroic_fallback(store: Store, from: &HashMap<String, OwnedGame>, conn: &rusqlite::Connection, store_account: &str) -> Result<Option<StoreLibrary>> {
    if from.is_empty() {
        return Ok(None);
    }
    let saved = crate::repo::load_owned_games(conn, store_account)?;
    let mut games: HashMap<String, OwnedGame> = from
        .iter()
        .map(|(appid, g)| (appid.clone(), OwnedGame { name: g.name.clone(), playtime_minutes: g.playtime_minutes.max(saved.get(appid).map_or(0, |s| s.playtime_minutes)), installed: None }))
        .collect();
    let listed: HashSet<String> = games.keys().cloned().collect();
    let held: Vec<_> = saved.into_iter().filter(|(appid, _)| Store::of(appid) == store).collect();
    if shrunk(games.len(), held.len()) {
        for (appid, g) in held {
            games.entry(appid).or_insert(g);
        }
    }
    Ok(Some(StoreLibrary { store, games, auth: None, meta: HashMap::new(), token: Default::default(), generation: 0, measured: HashSet::new(), listed, family: Default::default() }))
}

fn gog_library(env: &LibraryEnv, conn: &rusqlite::Connection, store_account: &str) -> Result<Option<StoreLibrary>> {
    if !crate::secrets::present(&env.data_dir.join("gog_auth.json"))? {
        return heroic_fallback(Store::Gog, &env.heroic.gog, conn, store_account);
    }
    let (auth, generation) = match crate::fetch::gog_refresh_gen(env.data_dir, env.gate.wiping_flag())? {
        crate::fetch::Refresh::Fresh { auth, generation } => (auth, generation),
        crate::fetch::Refresh::Expired => return Err(anyhow!("couldn't refresh the GOG sign-in (it may have expired)")),
        crate::fetch::Refresh::Moved => return Ok(None),
    };
    let fetched = crate::fetch::fetch_gog_library(&auth, env.gate)?;
    let saved = crate::repo::load_owned_games(conn, store_account)?;
    believe_answer(Store::Gog, fetched.len(), &saved)?;
    let meta = fetched.iter().map(|(appid, g)| (appid.clone(), g.meta.clone())).collect();
    let mut games: HashMap<String, OwnedGame> = fetched.into_iter().map(|(appid, g)| (appid, OwnedGame { name: g.name, playtime_minutes: 0, installed: None })).collect();
    let owned: std::collections::HashSet<String> = games.keys().cloned().collect();
    let played = crate::store_playtime::gog(&crate::store_playtime::GogEndpoints::production(), &auth, &owned, env.gate);
    let measured = crate::store_playtime::settle(Store::Gog, played, &mut games, &saved, &env.repo_root.join("logs"));
    let listed = games.keys().cloned().collect();
    Ok(Some(StoreLibrary { store: Store::Gog, games, auth: Some(auth), meta, token: Default::default(), generation, measured, listed, family: Default::default() }))
}

fn epic_library(env: &LibraryEnv, conn: &rusqlite::Connection, store_account: &str) -> Result<Option<StoreLibrary>> {
    if !crate::secrets::present(&env.data_dir.join("epic_auth.json"))? {
        return heroic_fallback(Store::Epic, &env.heroic.epic, conn, store_account);
    }
    let wine_prefix = crate::bridge::read_epic_wine_prefix(env.repo_root)?;
    let (auth, generation) = match crate::fetch::epic_refresh_gen(env.data_dir, env.gate.wiping_flag())? {
        crate::fetch::Refresh::Fresh { auth, generation } => (auth, generation),
        crate::fetch::Refresh::Expired => return Err(anyhow!("couldn't refresh the Epic sign-in (it may have expired)")),
        crate::fetch::Refresh::Moved => return Ok(None),
    };
    let ep = crate::fetch::EpicEndpoints::production();
    let mut read = crate::epic_sync::read(conn, store_account, &auth, wine_prefix.as_deref(), &ep, chrono::Utc::now(), env.gate)?;
    let app_names = match read.app_names.take() {
        Some(names) => Ok(names),
        None => crate::fetch::fetch_epic_app_names(&ep, &auth, env.gate).map_err(|e| e.to_string()),
    };
    let saved = crate::repo::load_owned_games(conn, store_account)?;
    believe_answer(Store::Epic, read.games.len(), &saved)?;
    let played = app_names.and_then(|names| crate::store_playtime::epic(&ep, &auth, &names));
    let measured = crate::store_playtime::settle(Store::Epic, played, &mut read.games, &saved, &env.repo_root.join("logs"));
    let listed = read.games.keys().cloned().collect();
    Ok(Some(StoreLibrary { store: Store::Epic, games: read.games, auth: Some(auth), meta: read.meta, token: read.token, generation, measured, listed, family: Default::default() }))
}

/// `Ok(None)` when the store is not connected. Local has no cloud library to read.
pub fn fetch_store_library(env: &LibraryEnv, conn: &rusqlite::Connection, store_account: &str, store: Store) -> Result<Option<StoreLibrary>> {
    if crate::repo::connector_off(conn, store.id()) || (!env.retry_unreadable && crate::store_unreadable::marked_now(env.data_dir, store.id())) {
        return Ok(None);
    }
    match store {
        Store::Steam => steam_library(env, conn, store_account),
        Store::Gog => gog_library(env, conn, store_account),
        Store::Epic => epic_library(env, conn, store_account),
        Store::Itch | Store::Xbox | Store::Emulated | Store::PlayStation | Store::Switch | Store::Ea | Store::Other | Store::Local => Ok(None),
    }
}

/// The stores a scope reads: one, or every cloud store.
pub fn stores_in(scope: Option<Store>) -> Vec<Store> {
    scope.map_or_else(|| vec![Store::Steam, Store::Gog, Store::Epic, Store::Itch, Store::Xbox], |s| vec![s])
}

/// Steam, GOG and Epic share one `owned_games` bucket (the SteamID's).
pub fn is_steam_bucket(store: Store) -> bool {
    matches!(store, Store::Steam | Store::Gog | Store::Epic)
}

/// The key-connected stores (itch.io, Xbox) a scope reads and that have a saved key.
pub fn connected_key_stores(data_dir: &Path, scope: Option<Store>) -> Vec<Store> {
    stores_in(scope).into_iter().filter(|s| matches!(s, Store::Itch | Store::Xbox) && read_auth(data_dir, *s).is_some()).collect()
}

impl LibraryUpdate {
    /// Adds another store's result: what was fetched, counted and went wrong.
    pub fn absorb(&mut self, other: LibraryUpdate) {
        self.fetched.extend(other.fetched);
        self.counts.extend(other.counts);
        self.total_hours += other.total_hours;
        self.games_added += other.games_added;
        self.auths.extend(other.auths);
        self.auth_generations.extend(other.auth_generations);
        self.failures.extend(other.failures);
        self.unreadable.extend(other.unreadable);
        self.achievements_written += other.achievements_written;
        self.metas.extend(other.metas);
        self.stop = self.stop.or(other.stop);
    }
}

fn merge(existing: HashMap<String, OwnedGame>, fetched: Vec<StoreLibrary>) -> HashMap<String, OwnedGame> {
    let mut merged = existing;
    for lib in fetched {
        merged.retain(|appid, _| Store::of(appid) != lib.store);
        merged.extend(lib.games);
    }
    merged
}

/// Whether a GOG or Epic login was removed or replaced since `seen`, the generation a refresh captured.
pub(crate) fn login_moved(data_dir: &Path, store: Store, seen: u64) -> bool {
    match store {
        Store::Gog => crate::disconnect::generation(data_dir, "gog") != seen,
        Store::Epic => crate::disconnect::generation(data_dir, "epic") != seen,
        _ => false,
    }
}

/// A GOG or Epic read whose login was removed while it ran (the store's disconnect generation moved past the one
/// its own refresh captured) is dropped, with its token change, so a running sync cannot undo a Disconnect or
/// apply an old account's data.
fn drop_disconnected(fetched: &mut Vec<StoreLibrary>, data_dir: &Path) {
    fetched.retain(|lib| lib.auth.is_none() || !login_moved(data_dir, lib.store, lib.generation));
}

fn count_by_store(games: &HashMap<String, OwnedGame>) -> HashMap<Store, usize> {
    let mut counts = HashMap::new();
    for appid in games.keys() {
        *counts.entry(Store::of(appid)).or_default() += 1;
    }
    counts
}

fn read_stores(env: &LibraryEnv, conn: &rusqlite::Connection, store_account: &str, scope: Option<Store>, update: &mut LibraryUpdate) -> Vec<StoreLibrary> {
    let mut fetched = vec![];
    for store in stores_in(scope).into_iter().filter(|s| is_steam_bucket(*s)) {
        if let Err(stop) = env.gate.check() {
            update.stop = Some(stop);
            break;
        }
        match fetch_store_library(env, conn, store_account, store) {
            Ok(Some(lib)) => fetched.push(lib),
            Ok(None) => {}
            Err(e) => {
                if crate::store_unreadable::is_unreadable(&e) {
                    update.unreadable.push(store);
                }
                update.failures.push((store, moth_core::sync::short_reason(&crate::bounded::reason_in(crate::repo::language(conn), &e))));
                if store == Store::Steam && env.steam.is_some() && !env.steam_local.is_empty() {
                    match local_over_saved(env, conn, store_account) {
                        Ok(lib) => fetched.push(lib),
                        Err(e) => log::warn!("Steam's files not applied reason={}", moth_core::diag_log::value(&e.to_string())),
                    }
                }
            }
        }
    }
    fetched
}

/// Reads `scope` (None is every cloud store) and writes the result into `owned_games` plus a
/// same-day merged snapshot of the games the stores named (each marked measured or not), both keyed by `store_account` (the SteamID: all stores share one bucket,
/// told apart by their appid namespace). A store that fails keeps its existing rows.
pub fn update_library(conn: &mut rusqlite::Connection, env: &LibraryEnv, store_account: &str, scope: Option<Store>, linked_before: Option<String>) -> Result<LibraryUpdate> {
    let mut update = LibraryUpdate::default();
    let mut fetched = read_stores(env, conn, store_account, scope, &mut update);
    if update.stop.is_some() {
        return Ok(update);
    }
    let _disconnecting = crate::disconnect::guard();
    if crate::repo::linked_steam_id(conn)? != linked_before {
        log::info!("library read dropped: the Steam account changed while it ran");
        return Ok(update);
    }
    drop_disconnected(&mut fetched, env.data_dir);
    let existing = crate::repo::load_owned_games(conn, store_account)?;
    update.games_added = fetched.iter().flat_map(|l| l.games.keys()).filter(|a| !existing.contains_key(*a)).count();
    update.fetched = fetched.iter().map(|l| l.store).collect();
    let tokens: Vec<crate::epic_sync::TokenChange> = fetched.iter().filter(|l| l.store == Store::Epic).map(|l| l.token.clone()).collect();
    for lib in &mut fetched {
        if let Some(auth) = lib.auth.take() {
            update.auths.insert(lib.store, auth);
            update.auth_generations.insert(lib.store, lib.generation);
        }
        update.metas.extend(std::mem::take(&mut lib.meta));
    }
    let measured: HashSet<String> = fetched.iter().flat_map(|l| l.measured.iter().cloned()).collect();
    let listed: HashSet<String> = fetched.iter().flat_map(|l| l.listed.iter().cloned()).collect();
    let fetched_steam_family: Option<HashSet<String>> = fetched.iter().find(|l| l.store == Store::Steam).map(|l| l.family.clone());
    let merged = merge(existing, fetched);
    let total_minutes = total_of(merged.values());
    let per_game: HashMap<String, SnapshotRow> = merged.iter().filter(|(appid, _)| listed.contains(*appid)).map(|(appid, g)| (appid.clone(), SnapshotRow { minutes: g.playtime_minutes, measured: measured.contains(appid) })).collect();
    if let Err(stop) = env.gate.check() {
        update.stop = Some(stop);
        return Ok(update);
    }
    let family: HashSet<String> = match fetched_steam_family {
        Some(family) => family,
        None => crate::repo::load_family_shared(conn, store_account)?,
    };
    crate::db::write(conn, |_| {
        crate::repo::replace_owned_games(conn, store_account, &merged)?;
        crate::repo::set_family_shared(conn, store_account, &family)
    })?;
    for change in &tokens {
        crate::epic_sync::apply(conn, store_account, change, chrono::Utc::now())?;
    }
    crate::repo::record_snapshot_read(conn, store_account, &chrono::Local::now().date_naive().to_string(), &per_game, chrono::Utc::now())?;
    crate::lost_play::settle_or_warn(conn, chrono::Utc::now());
    update.counts = count_by_store(&merged);
    update.total_hours = total_minutes as f64 / 60.0;
    Ok(update)
}

struct KeyRead {
    games: HashMap<String, OwnedGame>,
    meta: HashMap<String, StoreMeta>,
    /// Xbox only: titles with achievement counts, written to `achievements.json` with the library.
    xbox_titles: Vec<moth_core::xbox::XboxTitle>,
    /// Appids the store listed but whose entry could not be read: never removed by this sync.
    unreadable: Vec<String>,
    /// Xbox only: the minutes OpenXBL reported, settled against the saved rows like Epic's and GOG's.
    reported: Option<Playtime>,
    /// Xbox only: titles OpenXBL answered with an explicit `minutesPlayed: 0`; the only Xbox titles that count as a measured 0.
    explicit_zero: HashSet<String>,
    /// The read ended the way a finished one does (see `itch::ItchRead`).
    complete: bool,
}

fn read_key_store(lang: moth_core::i18n::Lang, env: &LibraryEnv, store: Store, auth: &KeyAuth) -> Result<Option<KeyRead>> {
    if store == Store::Xbox {
        let Some(list) = crate::xbox::read_titles(lang, env.connectors, auth, env.gate).map_err(|e| anyhow::anyhow!(e))? else { return Ok(None) };
        crate::connector_art::remember(env.data_dir, &list.images);
        return Ok(Some(xbox_read(list)));
    }
    let Some(read) = crate::itch::read_library(lang, env.connectors, auth, env.gate)? else { return Ok(None) };
    crate::connector_art::remember(env.data_dir, &read.images);
    let games = read.games.iter().map(|g| (moth_core::itch::appid(g), OwnedGame { name: g.title.clone(), playtime_minutes: 0, installed: None })).collect();
    let meta = read.games.iter().map(|g| (moth_core::itch::appid(g), g.meta.clone())).collect();
    Ok(Some(KeyRead { games, meta, xbox_titles: vec![], unreadable: read.unreadable, reported: None, explicit_zero: HashSet::new(), complete: read.complete }))
}

fn xbox_read(list: moth_core::xbox::XboxList) -> KeyRead {
    let games = list.titles.iter().map(|t| (moth_core::xbox::appid(t), OwnedGame { name: t.name.clone(), playtime_minutes: 0, installed: None })).collect();
    let minutes: HashMap<String, i64> = list.titles.iter().filter_map(|t| Some((moth_core::xbox::appid(t), t.minutes.filter(|m| *m > 0)?))).collect();
    let explicit_zero = list.titles.iter().filter(|t| t.minutes == Some(0)).map(moth_core::xbox::appid).collect();
    let reported = Playtime { report: PlaytimeReport { received: list.titles.len(), mapped: minutes.len(), ..Default::default() }, minutes };
    KeyRead { games, meta: HashMap::new(), xbox_titles: list.titles, unreadable: list.unreadable, reported: Some(reported), explicit_zero, complete: list.skipped == 0 }
}

/// The saved rows after a key store's read: the list itself when it is whole, the saved rows with the
/// list laid over them when it may be cut short, with unreadable entries kept either way. `None`
/// when the answer is an empty list over a saved library, which is not believed.
fn key_rows(read: &mut KeyRead, existing: &HashMap<String, OwnedGame>) -> Option<HashMap<String, OwnedGame>> {
    let mut games = std::mem::take(&mut read.games);
    match key_library_apply(read.complete, games.len(), existing.len()) {
        KeyLibraryApply::Refuse => None,
        KeyLibraryApply::Replace => {
            for id in &read.unreadable {
                if let Some(saved) = existing.get(id) {
                    games.entry(id.clone()).or_insert_with(|| saved.clone());
                }
            }
            Some(games)
        }
        KeyLibraryApply::Merge => {
            let mut merged = existing.clone();
            merged.extend(games);
            Some(merged)
        }
    }
}

/// Reads one key-connected store into its own `owned_games` bucket (`itch:<id>`, `xbox:<xuid>`),
/// and records its snapshot. A whole, non-empty list replaces that store's rows; a list that may be
/// cut short only adds and updates; an empty answer over saved games, or one of an unknown shape,
/// is a failure that leaves the rows and the snapshot alone. Not connected is a quiet no-op; a
/// failed or stopped read leaves the existing rows alone.
pub fn update_key_store(conn: &mut rusqlite::Connection, env: &LibraryEnv, store: Store) -> Result<LibraryUpdate> {
    let mut update = LibraryUpdate::default();
    if crate::repo::connector_off(conn, store.id()) || (!env.retry_unreadable && crate::store_unreadable::marked_now(env.data_dir, store.id())) {
        return Ok(update);
    }
    if !crate::secrets::present(&crate::key_connector::auth_path(env.data_dir, store))? {
        return Ok(update);
    }
    let Some(auth) = read_auth(env.data_dir, store) else { return Ok(update) };
    if let Err(stop) = env.gate.check() {
        update.stop = Some(stop);
        return Ok(update);
    }
    let mut read = match read_key_store(crate::repo::language(conn), env, store, &auth) {
        Ok(Some(read)) => read,
        Ok(None) => {
            update.stop = env.gate.check().err();
            return Ok(update);
        }
        Err(why) => {
            if crate::store_unreadable::is_unreadable(&why) {
                update.unreadable.push(store);
            }
            update.failures.push((store, moth_core::sync::short_reason(&crate::bounded::reason_in(crate::repo::language(conn), &why))));
            return Ok(update);
        }
    };
    let bucket = auth.bucket(store);
    let existing = crate::repo::load_owned_games(conn, &bucket)?;
    let logs = env.repo_root.join("logs");
    let read_ids: Vec<String> = read.games.keys().cloned().collect();
    let read_set: HashSet<String> = read_ids.iter().cloned().collect();
    let mut measured = read_set.clone();
    if let Some(reported) = read.reported.take() {
        measured = crate::store_playtime::settle(store, Ok(reported), &mut read.games, &existing, &logs);
    }
    update.games_added = read.games.keys().filter(|a| !existing.contains_key(*a)).count();
    let listed = read.games.len();
    let played = crate::repo::appids_with_sessions(conn)?;
    let has_play = |a: &str| played.contains(a) || read.games.get(a).is_some_and(|g| g.playtime_minutes > 0);
    let unplayed: HashSet<String> = if store == Store::Xbox {
        read.explicit_zero.iter().filter(|a| !measured.contains(*a) && !has_play(a)).cloned().collect()
    } else {
        moth_core::store_playtime::unplayed_unreported(&read_set, &measured, has_play)
    };
    measured.extend(unplayed);
    let Some(rows) = key_rows(&mut read, &existing) else {
        crate::store_playtime::append_line(&logs, &format!("{}: library: the answer listed no games while {} are saved; nothing changed", store.id(), existing.len()));
        update.games_added = 0;
        update.failures.push((store, crate::key_http::Failure::Unreadable.sentence(crate::repo::language(conn), store)));
        return Ok(update);
    };
    if !read.complete {
        crate::store_playtime::append_line(&logs, &format!("{}: library: partial read ({listed} games), nothing removed", store.id()));
    }
    if let Err(stop) = env.gate.check() {
        update.stop = Some(stop);
        return Ok(update);
    }
    let today = chrono::Local::now().date_naive().to_string();
    let total_minutes = total_of(rows.values());
    let per_game: HashMap<String, SnapshotRow> = read_ids.iter().filter_map(|appid| rows.get(appid).map(|g| (appid.clone(), SnapshotRow { minutes: g.playtime_minutes, measured: measured.contains(appid) }))).collect();
    crate::repo::replace_owned_games(conn, &bucket, &rows)?;
    crate::repo::record_snapshot_read(conn, &bucket, &today, &per_game, chrono::Utc::now())?;
    crate::lost_play::settle_or_warn(conn, chrono::Utc::now());
    if !read.xbox_titles.is_empty() && !env.gate.wiping() {
        update.achievements_written = crate::xbox::save_achievements(env.data_dir, &read.xbox_titles, &today)? as u32;
        crate::xbox::fetch_title_lists(env.connectors, &auth, env.data_dir, &read.xbox_titles, &today, env.gate);
    }
    update.metas.extend(read.meta);
    update.fetched.push(store);
    update.counts.insert(store, rows.len());
    update.total_hours = total_minutes as f64 / 60.0;
    Ok(update)
}

/// The summed minutes of some games; a stored value that is absurd saturates instead of wrapping.
fn total_of<'a>(games: impl Iterator<Item = &'a OwnedGame>) -> i64 {
    games.fold(0, |sum, g| sum.saturating_add(g.playtime_minutes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(name: &str, minutes: i64) -> OwnedGame {
        OwnedGame { name: name.into(), playtime_minutes: minutes, installed: None }
    }

    #[test]
    fn an_empty_gog_or_epic_answer_over_saved_rows_is_refused() {
        let saved: HashMap<String, OwnedGame> = [("gog:1".to_string(), game("G", 0)), ("epic:a".to_string(), game("E", 0)), ("10".to_string(), game("S", 0))].into();
        assert!(believe_answer(Store::Gog, 0, &saved).is_err());
        assert!(believe_answer(Store::Epic, 0, &saved).is_err());
        assert!(believe_answer(Store::Gog, 2, &saved).is_ok());
        let steam_saved: HashMap<String, OwnedGame> = [("10".to_string(), game("S", 5))].into();
        assert!(believe_answer(Store::Steam, 0, &steam_saved).is_err());
        assert!(believe_answer(Store::Steam, 1, &steam_saved).is_ok());
        assert!(believe_answer(Store::Epic, 0, &[("gog:1".to_string(), game("G", 0))].into()).is_ok(), "nothing saved for Epic, so an empty list is believed");
    }

    fn local(appid: u32, minutes: u64) -> moth_core::installed::steam_local::LocalGame {
        moth_core::installed::steam_local::LocalGame { appid, name: format!("G{appid}"), minutes, last_played: None }
    }

    #[test]
    fn a_local_read_that_shrinks_to_under_half_is_laid_over_the_saved_rows() {
        let saved: HashMap<String, OwnedGame> = (1..=10).map(|i| (i.to_string(), game("Old", 50))).collect();
        let rows = local_rows(&[local(1, 10), local(2, 90)], saved.clone());
        assert_eq!(rows.len(), 10, "a cache rebuilt to two folders keeps the other eight");
        assert_eq!(rows["1"].playtime_minutes, 50, "saved minutes stay when larger");
        assert_eq!(rows["2"].playtime_minutes, 90);
        let whole: Vec<_> = (1..=6).map(|i| local(i, 5)).collect();
        assert_eq!(local_rows(&whole, saved).len(), 6, "a list of half or more replaces");
    }

    #[test]
    fn a_damaged_local_total_never_goes_negative() {
        let rows = local_rows(&[local(1, u64::MAX)], HashMap::new());
        assert_eq!(rows["1"].playtime_minutes, i64::MAX);
    }

    #[test]
    fn merging_replaces_only_the_fetched_stores() {
        let existing: HashMap<String, OwnedGame> = [("10".to_string(), game("Old Steam", 5)), ("gog:1".to_string(), game("Kept GOG", 0)), ("local:x".to_string(), game("Local", 0))].into();
        let fresh = StoreLibrary { store: Store::Steam, games: [("20".to_string(), game("New Steam", 9))].into(), auth: None, meta: HashMap::new(), token: Default::default(), generation: 0, measured: HashSet::new(), listed: HashSet::new(), family: Default::default() };
        let merged = merge(existing, vec![fresh]);
        let mut ids: Vec<_> = merged.keys().cloned().collect();
        ids.sort();
        assert_eq!(ids, ["20", "gog:1", "local:x"]);
        assert_eq!(count_by_store(&merged)[&Store::Gog], 1);
    }

    #[test]
    fn an_xbox_list_with_a_row_that_has_no_title_id_is_not_a_whole_list() {
        let body = serde_json::json!({"titles": [{"titleId": "1", "name": "A"}, {"name": "No id"}]});
        let mut read = xbox_read(moth_core::xbox::parse_titles(&body).unwrap());
        assert!(!read.complete);
        let existing: HashMap<String, OwnedGame> = [("xbox:1".to_string(), game("A", 0)), ("xbox:2".to_string(), game("Saved", 0))].into();
        let rows = key_rows(&mut read, &existing).unwrap();
        assert!(rows.contains_key("xbox:2"), "the saved row survives a cut-short list");

        let whole = serde_json::json!({"titles": [{"titleId": "1", "name": "A"}]});
        assert!(xbox_read(moth_core::xbox::parse_titles(&whole).unwrap()).complete);
    }

    fn listed(appid: u32, minutes: Option<i64>) -> moth_core::steam_public::PublicGame {
        moth_core::steam_public::PublicGame { appid, name: format!("Game {appid}"), playtime_minutes: minutes }
    }

    fn saved_steam() -> HashMap<String, OwnedGame> {
        [("10".to_string(), game("Old ten", 500)), ("20".to_string(), game("Old twenty", 40))].into()
    }

    #[test]
    fn a_whole_public_list_replaces_the_steam_rows_and_a_game_without_hours_keeps_its_minutes() {
        let list = moth_core::steam_public::PublicList { games: vec![listed(10, None), listed(30, Some(60))], complete: true };
        let rows = public_rows(list, &saved_steam()).unwrap();
        let mut ids: Vec<_> = rows.keys().cloned().collect();
        ids.sort();
        assert_eq!(ids, ["10", "30"], "20 is gone: the list was whole");
        assert_eq!((rows["10"].playtime_minutes, rows["30"].playtime_minutes), (500, 60));
    }

    #[test]
    fn a_public_game_without_hours_beside_games_with_hours_counts_as_unplayed_only_when_it_has_no_saved_minutes() {
        let list = moth_core::steam_public::PublicList { games: vec![listed(10, None), listed(30, Some(60)), listed(40, None)], complete: true };
        let listed_ids: HashSet<String> = list.games.iter().map(|g| g.appid.to_string()).collect();
        let measured: HashSet<String> = ["30".to_string()].into();
        let rows = public_rows(list, &saved_steam()).unwrap();
        let unplayed = moth_core::store_playtime::unplayed_unreported(&listed_ids, &measured, |a| rows.get(a).is_some_and(|g| g.playtime_minutes > 0));
        assert_eq!(unplayed, ["40".to_string()].into());
    }

    #[test]
    fn a_public_list_with_an_unreadable_entry_only_adds_and_updates() {
        let list = moth_core::steam_public::PublicList { games: vec![listed(30, Some(60))], complete: false };
        let rows = public_rows(list, &saved_steam()).unwrap();
        assert_eq!(rows.len(), 3, "the saved games stay");
    }

    #[test]
    fn an_empty_public_list_over_a_saved_library_is_refused_and_over_nothing_is_fine() {
        let empty = || moth_core::steam_public::PublicList { games: vec![], complete: true };
        assert!(public_rows(empty(), &saved_steam()).is_err());
        assert!(public_rows(empty(), &HashMap::new()).unwrap().is_empty());
    }

    #[test]
    fn a_read_whose_store_was_disconnected_meanwhile_is_dropped() {
        let dir = std::env::temp_dir().join(format!("moth-gen-{}", uuid::Uuid::new_v4()));
        crate::disconnect::bump_generation(&dir, "gog");
        let (gog, epic) = (crate::disconnect::generation(&dir, "gog"), crate::disconnect::generation(&dir, "epic"));
        let lib = |store, auth, generation| StoreLibrary { store, games: HashMap::new(), auth, meta: HashMap::new(), token: Default::default(), generation, measured: HashSet::new(), listed: HashSet::new(), family: Default::default() };
        let signed = || Some(serde_json::json!({"token": "x"}));
        let mut fetched = vec![lib(Store::Steam, None, 0), lib(Store::Gog, signed(), gog), lib(Store::Epic, signed(), epic.wrapping_sub(1))];
        drop_disconnected(&mut fetched, &dir);
        let kept: Vec<Store> = fetched.iter().map(|l| l.store).collect();
        assert_eq!(kept, [Store::Steam, Store::Gog], "Epic was disconnected after its read began");
        fetched.push(lib(Store::Epic, signed(), epic));
        drop_disconnected(&mut fetched, &dir);
        assert_eq!(fetched.len(), 3, "a read whose own refresh saw the current generation stays");
        let mut fetched = vec![lib(Store::Gog, signed(), gog.wrapping_sub(1))];
        drop_disconnected(&mut fetched, &dir);
        assert!(fetched.is_empty());
        let mut local_only = vec![lib(Store::Gog, None, 0)];
        drop_disconnected(&mut local_only, &dir);
        assert_eq!(local_only.len(), 1, "a local read without a sign-in survives an earlier Disconnect");
    }

    #[test]
    fn a_scope_names_its_stores() {
        assert_eq!(stores_in(Some(Store::Gog)), vec![Store::Gog]);
        assert_eq!(stores_in(None), vec![Store::Steam, Store::Gog, Store::Epic, Store::Itch, Store::Xbox]);
    }
}
