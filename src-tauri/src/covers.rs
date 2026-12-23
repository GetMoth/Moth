//! The cover cache: fills `data_dir/art/` with store covers (Steam, GOG) and, for games no store
//! covers, a SteamGridDB lookup by name (only with the person's key), then a Lutris.net lookup;
//! answers `get_cover_urls` with the best file per game.
//! Which games to fetch comes from `moth_core::covers::plan`; the file naming is `cover_files`;
//! every request goes through `art_net`. See src-tauri/README.md "Art for every game".

use crate::ipc::IpcResult;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use moth_core::covers::{plan, resolve, store_art_id, ArtKind, CoverState, Limits, Plan};
use moth_core::stores::CoverSource;

pub use crate::art_net::{Fetcher, HttpFetcher};
use crate::art_fetch::{self, Endpoints, Found, Net};
use crate::cover_files::{self as files, days_since, key_of, ArtIndex, MissKind};

const MAX_STORE_PER_RUN: usize = usize::MAX;
const MAX_LUTRIS_PER_RUN: usize = usize::MAX;
const MAX_SGDB_PER_RUN: usize = usize::MAX;
const WORKERS: usize = 3;
const STORE_PACE: Duration = Duration::from_millis(100);
const LUTRIS_PACE: Duration = Duration::from_millis(400);
pub(crate) const SGDB_PACE: Duration = Duration::from_millis(400);
const GIVE_UP_AFTER_TRANSIENT: usize = 3;
const STALE_TRY_SECS: u64 = 3600;
const LOOKUP_RECHECK: Duration = Duration::from_secs(30);
/// How often a running fill tells the webview it stored more covers, so first run's bar and wall fill as they arrive.
const PROGRESS_EVERY: Duration = Duration::from_millis(1500);

/// One game the cache may fetch art for.
#[derive(Debug, Clone, PartialEq)]
pub struct ArtGame {
    pub appid: String,
    pub name: String,
    pub playtime_minutes: i64,
    /// Higher fills first among missing covers (2 = Tonight/queued/pinned, 1 = installed, 0 = rest).
    pub priority: u8,
}

#[derive(Clone, Copy)]
pub struct FillOptions {
    pub max_store: usize,
    pub max_lutris: usize,
    /// 0 unless the person has saved a SteamGridDB key.
    pub max_sgdb: usize,
    /// The `art_lookup` switch: may Moth send game names to SteamGridDB and lutris.net?
    pub lookup: bool,
    pub store_pace: Duration,
    pub lutris_pace: Duration,
    pub sgdb_pace: Duration,
}

fn sgdb_budget(has_sgdb_key: bool) -> usize {
    if has_sgdb_key { MAX_SGDB_PER_RUN } else { 0 }
}

impl FillOptions {
    pub fn production(lookup: bool, has_sgdb_key: bool) -> Self {
        FillOptions {
            max_store: MAX_STORE_PER_RUN,
            max_lutris: MAX_LUTRIS_PER_RUN,
            max_sgdb: sgdb_budget(has_sgdb_key),
            lookup,
            store_pace: STORE_PACE,
            lutris_pace: LUTRIS_PACE,
            sgdb_pace: SGDB_PACE,
        }
    }
}

fn state_of(index: &ArtIndex, game: &ArtGame, now: SystemTime, connector_urls: &HashMap<String, String>) -> CoverState {
    let key = key_of(&game.appid).unwrap_or_default();
    let age = |kind| index.file(&key, kind).map(|f| days_since(f.modified, now));
    CoverState {
        appid: game.appid.clone(),
        name: game.name.clone(),
        playtime_minutes: game.playtime_minutes,
        priority: game.priority,
        has_own_cover: index.file(&key, ArtKind::Custom).is_some() || index.file(&key, ArtKind::Portrait).is_some(),
        cached_age_days: age(ArtKind::Cover),
        miss_age_days: index.miss(&key, MissKind::Store).map(|t| days_since(t, now)),
        lutris_age_days: age(ArtKind::Lutris),
        lutris_miss_age_days: index.miss(&key, MissKind::Lutris).map(|t| days_since(t, now)),
        sgdb_age_days: age(ArtKind::SteamGridDb),
        sgdb_miss_age_days: index.miss(&key, MissKind::Sgdb).map(|t| days_since(t, now)),
        has_wide: index.file(&key, ArtKind::Wide).is_some(),
        has_connector_url: connector_urls.contains_key(&game.appid),
        connector_age_days: age(ArtKind::Connector),
        connector_miss_age_days: index.miss(&key, MissKind::Connector).map(|t| days_since(t, now)),
    }
}

/// A synced store portrait makes the lower-priority copies pointless; they are deleted. Says whether any was there.
fn prune_shadowed(art_dir: &Path, index: &ArtIndex, key: &str) -> bool {
    const SHADOWED: [ArtKind; 5] = [ArtKind::Cover, ArtKind::SteamGridDb, ArtKind::Lutris, ArtKind::Wide, ArtKind::Connector];
    if index.file(key, ArtKind::Portrait).is_none() {
        return false;
    }
    for kind in SHADOWED {
        files::remove_kind(art_dir, key, kind);
    }
    SHADOWED.iter().any(|k| index.file(key, *k).is_some())
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Stored,
    Missing,
    /// SteamGridDB found no game by that name, so the grids call was never made.
    Unmatched,
    Transient,
    /// SteamGridDB answered 401 to the key: nothing is remembered and the phase stops for this run.
    Rejected,
}

/// Wide art goes in the one wide slot and leaves a miss marker (a tall cover is still wanted);
/// a Lutris banner never replaces a wide image that is already there (`wide_taken`, from the index the
/// Lutris phase was planned on: each game is one job, so nothing else fills its wide slot meanwhile).
fn store_result(art_dir: &Path, key: &str, found: Found, miss: MissKind, kind: ArtKind, wide_taken: bool) -> Outcome {
    if found.wide {
        if kind == ArtKind::Lutris && wide_taken {
            return Outcome::Missing;
        }
        if !files::store_kind(art_dir, key, ArtKind::Wide, found.ext, &found.bytes) {
            return Outcome::Transient;
        }
        files::mark_miss(art_dir, key, miss);
        return Outcome::Stored;
    }
    if !files::store_kind(art_dir, key, kind, found.ext, &found.bytes) {
        return Outcome::Transient;
    }
    files::clear_miss(art_dir, key, miss);
    Outcome::Stored
}

fn settle(art_dir: &Path, key: &str, miss: MissKind, net: Net<Found>, kind: ArtKind) -> Outcome {
    settle_with(art_dir, key, miss, net, kind, false)
}

fn settle_with(art_dir: &Path, key: &str, miss: MissKind, net: Net<Found>, kind: ArtKind, wide_taken: bool) -> Outcome {
    match net {
        Net::Transient => Outcome::Transient,
        Net::Nothing => Outcome::Missing,
        Net::Got(found) => store_result(art_dir, key, found, miss, kind, wide_taken),
    }
}

fn fetch_store(ctx: &Ctx, appid: &str, key: &str) -> Outcome {
    let Some((source, id)) = store_art_id(appid) else { return Outcome::Missing };
    let net = match source {
        CoverSource::Steam => art_fetch::steam_art(ctx.fetcher, id, ctx.stop),
        CoverSource::Gog => art_fetch::gog_art(ctx.fetcher, ctx.endpoints, id, ctx.options.store_pace, ctx.stop),
        CoverSource::AccountSync | CoverSource::None => Net::Nothing,
    };
    settle(ctx.art_dir, key, MissKind::Store, net, ArtKind::Cover)
}

fn fetch_sgdb(ctx: &Ctx, name: &str, key: &str) -> Outcome {
    let (net, reached_grids) = art_fetch::sgdb_lookup(ctx.fetcher, ctx.endpoints, name, ctx.options.sgdb_pace, ctx.stop);
    if !matches!(net, Net::Got(_)) && ctx.fetcher.key_rejected() {
        return Outcome::Rejected;
    }
    match settle(ctx.art_dir, key, MissKind::Sgdb, net, ArtKind::SteamGridDb) {
        Outcome::Missing if !reached_grids => Outcome::Unmatched,
        outcome => outcome,
    }
}

/// The picture the store connector named, kept whatever its shape (a wide one is not cropped into the
/// wide slot: it is the game's own last-resort picture).
fn fetch_connector(ctx: &Ctx, appid: &str, key: &str) -> Outcome {
    let Some(url) = ctx.connector_urls.get(appid) else { return Outcome::Missing };
    let net = art_fetch::get_image(ctx.fetcher, url);
    let net = match net {
        Net::Got(found) => Net::Got(Found { wide: false, ..found }),
        other => other,
    };
    settle(ctx.art_dir, key, MissKind::Connector, net, ArtKind::Connector)
}

/// The matched game's genres in the same answer are kept as the fallback for a game the GamesDB has no
/// record of (`game_tags::remember_lutris`); no request is made for them.
fn fetch_lutris(ctx: &Ctx, appid: &str, name: &str, key: &str, index: &ArtIndex) -> Outcome {
    let (net, genres) = art_fetch::lutris_art_and_genres(ctx.fetcher, ctx.endpoints, name, ctx.options.lutris_pace, ctx.stop);
    if let Some(data_dir) = ctx.art_dir.parent() {
        crate::game_tags::remember_lutris(data_dir, appid, &genres);
    }
    settle_with(ctx.art_dir, key, MissKind::Lutris, net, ArtKind::Lutris, index.file(key, ArtKind::Wide).is_some())
}

#[derive(Debug, Default, PartialEq)]
pub struct FillSummary {
    pub planned: usize,
    pub stored: usize,
    pub missing: usize,
    pub transient: usize,
}

struct Ctx<'a> {
    art_dir: &'a Path,
    fetcher: &'a dyn Fetcher,
    endpoints: &'a Endpoints,
    options: FillOptions,
    stop: &'a (dyn Fn() -> bool + Sync),
    stored: &'a (dyn Fn() + Sync),
    /// The pictures the store connectors named, by appid (`connector_art`).
    connector_urls: &'a HashMap<String, String>,
}

struct Queue {
    todo: VecDeque<(String, String)>,
    consecutive_transient: usize,
    summary: FillSummary,
}

fn next_job(queue: &Mutex<Queue>) -> Option<(String, String)> {
    let mut q = queue.lock().ok()?;
    if q.consecutive_transient >= GIVE_UP_AFTER_TRANSIENT {
        return None;
    }
    q.todo.pop_front()
}

fn record(queue: &Mutex<Queue>, outcome: &Outcome) {
    let Ok(mut q) = queue.lock() else { return };
    match outcome {
        Outcome::Stored => {
            q.summary.stored += 1;
            q.consecutive_transient = 0;
        }
        Outcome::Missing => {
            q.summary.missing += 1;
            q.consecutive_transient = 0;
        }
        Outcome::Unmatched => q.summary.missing += 1,
        Outcome::Transient => {
            q.summary.transient += 1;
            q.consecutive_transient += 1;
        }
        Outcome::Rejected => {
            q.summary.transient += 1;
            q.consecutive_transient = GIVE_UP_AFTER_TRANSIENT;
        }
    }
}

/// Runs the jobs on `workers` threads; a job is (appid, name) and `fetch` does one.
fn run_queue(ctx: &Ctx, jobs: Vec<(String, String)>, workers: usize, pace: Duration, miss: MissKind, fetch: &(dyn Fn(&Ctx, &str, &str, &str) -> Outcome + Sync)) -> FillSummary {
    let planned = jobs.len();
    let queue = Mutex::new(Queue { todo: jobs.into(), consecutive_transient: 0, summary: FillSummary { planned, ..Default::default() } });
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| work(ctx, &queue, pace, miss, fetch));
        }
    });
    queue.into_inner().map(|q| q.summary).unwrap_or_default()
}

fn work(ctx: &Ctx, queue: &Mutex<Queue>, pace: Duration, miss: MissKind, fetch: &(dyn Fn(&Ctx, &str, &str, &str) -> Outcome + Sync)) {
    while !(ctx.stop)() {
        let Some((appid, name)) = next_job(queue) else { return };
        let Some(key) = key_of(&appid) else { continue };
        let outcome = fetch(ctx, &appid, &name, &key);
        record(queue, &outcome);
        if outcome == Outcome::Stored {
            (ctx.stored)();
        }
        if (ctx.stop)() {
            return;
        }
        if matches!(outcome, Outcome::Missing | Outcome::Unmatched) {
            files::mark_miss(ctx.art_dir, &key, miss);
        }
        std::thread::sleep(pace);
    }
}

fn merge(a: FillSummary, b: FillSummary) -> FillSummary {
    FillSummary { planned: a.planned + b.planned, stored: a.stored + b.stored, missing: a.missing + b.missing, transient: a.transient + b.transient }
}

/// What a run would do for `games` given the art folder's contents (shadowed copies are pruned first).
pub fn make_plan(art_dir: &Path, games: &[ArtGame], now: SystemTime, options: FillOptions, sgdb_done: bool) -> Plan {
    make_plan_with(art_dir, games, now, options, (sgdb_done, false), &HashMap::new())
}

/// `make_plan` with the phases already done this run (SteamGridDB, then every name lookup) and the
/// pictures the store connectors named.
fn make_plan_with(art_dir: &Path, games: &[ArtGame], now: SystemTime, options: FillOptions, done: (bool, bool), connector_urls: &HashMap<String, String>) -> Plan {
    plan_and_index(art_dir, games, now, options, done, connector_urls).0
}

/// `make_plan_with` and the folder's index after its pruning, for a phase that goes on to store into it.
fn plan_and_index(art_dir: &Path, games: &[ArtGame], now: SystemTime, options: FillOptions, (sgdb_done, names_done): (bool, bool), connector_urls: &HashMap<String, String>) -> (Plan, ArtIndex) {
    let mut index = ArtIndex::scan(art_dir);
    let known: Vec<&ArtGame> = games.iter().filter(|g| key_of(&g.appid).is_some()).collect();
    let mut pruned = false;
    for g in &known {
        pruned |= prune_shadowed(art_dir, &index, &key_of(&g.appid).unwrap_or_default());
    }
    if pruned {
        index = ArtIndex::scan(art_dir);
    }
    let states: Vec<CoverState> = known.iter().map(|g| state_of(&index, g, now, connector_urls)).collect();
    (plan(&states, Limits { max_store: options.max_store, max_lutris: options.max_lutris, max_sgdb: options.max_sgdb, lookup: options.lookup, sgdb_done, names_done }), index)
}

/// Fetches what `moth_core::covers::plan` picks for `games`: store covers first (a few at a time),
/// then SteamGridDB, then Lutris.net lookups one at a time. Lutris is planned again once the other two
/// have run, so it sees the covers they stored and does not wait on a SteamGridDB phase that gave up;
/// games whose store job just ran wait for the next run.
pub fn fill(art_dir: &Path, games: &[ArtGame], fetcher: &dyn Fetcher, endpoints: &Endpoints, now: SystemTime, options: FillOptions, stop: &(dyn Fn() -> bool + Sync)) -> FillSummary {
    fill_with(art_dir, games, fetcher, endpoints, now, options, Stops { stop, lookup_off: &|| false, stored: &|| () })
}

struct Stops<'a> {
    stop: &'a (dyn Fn() -> bool + Sync),
    lookup_off: &'a (dyn Fn() -> bool + Sync),
    /// Called after each cover stored.
    stored: &'a (dyn Fn() + Sync),
}

/// `fill`, where `lookup_off` also ends the SteamGridDB and Lutris phases.
fn fill_with(art_dir: &Path, games: &[ArtGame], fetcher: &dyn Fetcher, endpoints: &Endpoints, now: SystemTime, options: FillOptions, stops: Stops) -> FillSummary {
    let Stops { stop, lookup_off, stored } = stops;
    if stop() || std::fs::create_dir_all(art_dir).is_err() {
        return FillSummary::default();
    }
    files::clear_parts(art_dir, now);
    files::clear_stale_thumbs(art_dir, now);
    files::clear_tries(art_dir, None, None, STALE_TRY_SECS, now);
    let connector_urls = art_dir.parent().map(crate::connector_art::load).unwrap_or_default();
    let planned = make_plan_with(art_dir, games, now, options, (false, false), &connector_urls);
    let name_of: HashMap<&str, &str> = games.iter().map(|g| (g.appid.as_str(), g.name.as_str())).collect();
    let jobs = |ids: &[String]| ids.iter().map(|a| (a.clone(), name_of.get(a.as_str()).copied().unwrap_or_default().to_string())).collect::<Vec<_>>();
    let ctx = Ctx { art_dir, fetcher, endpoints, options, stop, stored, connector_urls: &connector_urls };
    let store = run_queue(&ctx, jobs(&planned.store), WORKERS, options.store_pace, MissKind::Store, &|c, appid, _name, key| fetch_store(c, appid, key));
    let names_stop = || stop() || lookup_off();
    let names = Ctx { stop: &names_stop, ..ctx };
    let sgdb = run_queue(&names, jobs(&planned.sgdb), 1, options.sgdb_pace, MissKind::Sgdb, &|c, _appid, name, key| fetch_sgdb(c, name, key));
    let (lutris_ids, lutris_index): (Vec<String>, ArtIndex) = if names_stop() {
        (Vec::new(), ArtIndex::default())
    } else {
        let (plan, index) = plan_and_index(art_dir, games, now, options, (true, false), &connector_urls);
        (plan.lutris.into_iter().filter(|a| !planned.store.contains(a)).collect(), index)
    };
    let lutris = run_queue(&names, jobs(&lutris_ids), 1, options.lutris_pace, MissKind::Lutris, &|c, appid, name, key| fetch_lutris(c, appid, name, key, &lutris_index));
    let connector_ids: Vec<String> = if stop() { Vec::new() } else { make_plan_with(art_dir, games, now, options, (true, true), &connector_urls).connector.into_iter().filter(|a| !planned.store.contains(a)).collect() };
    let connector = run_queue(&ctx, jobs(&connector_ids), WORKERS, options.store_pace, MissKind::Connector, &|c, appid, _name, key| fetch_connector(c, appid, key));
    merge(merge(merge(store, sgdb), lutris), connector)
}

/// Every game with a name: owned (any store), then hand-registered ones, with minutes played.
pub fn art_games(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<ArtGame>> {
    Ok(art_games_counted(conn)?.0)
}

/// `art_games`, with the number of rows that could not be read.
pub fn art_games_counted(conn: &rusqlite::Connection) -> rusqlite::Result<(Vec<ArtGame>, usize)> {
    let mut stmt = conn.prepare(
        "SELECT g.appid, g.name, MAX(g.minutes),
                CASE
                    WHEN EXISTS (SELECT 1 FROM prefs_queue q WHERE q.appid = g.appid)
                      OR EXISTS (SELECT 1 FROM plan_pins p WHERE p.appid = g.appid) THEN 2
                    WHEN MAX(g.installed) > 0
                      OR EXISTS (SELECT 1 FROM installed_games i WHERE i.appid = g.appid) THEN 1
                    ELSE 0
                END AS priority
         FROM (
             SELECT appid, name, playtime_minutes AS minutes, COALESCE(installed, 0) AS installed FROM owned_games
             UNION ALL
             SELECT appid, name, CAST(COALESCE((SELECT SUM(minutes) FROM sessions s WHERE s.appid = local_games.appid), 0) AS INTEGER), 0 FROM local_games
             UNION ALL
             SELECT appid, name, MAX(shared_games.minutes, CAST(COALESCE((SELECT SUM(minutes) FROM sessions s WHERE s.appid = shared_games.appid), 0) AS INTEGER)), 0 FROM shared_games
         ) g GROUP BY g.appid",
    )?;
    let rows = stmt.query_map([], |r| Ok(ArtGame { appid: r.get(0)?, name: r.get(1)?, playtime_minutes: r.get(2)?, priority: r.get::<_, i64>(3)? as u8 }))?;
    Ok(read_counting(rows, "art games"))
}

/// The rows that read, and how many did not. A row that fails to read is left out of the plan, but
/// never silently: the count is logged (nothing from the rows) and returned for the art report.
fn read_counting<T>(rows: impl Iterator<Item = rusqlite::Result<T>>, what: &str) -> (Vec<T>, usize) {
    let (mut items, mut unreadable) = (Vec::new(), 0);
    for row in rows {
        match row {
            Ok(item) => items.push(item),
            Err(_) => unreadable += 1,
        }
    }
    if unreadable > 0 {
        log::warn!("cover cache: {unreadable} {what} could not be read and were left out");
    }
    (items, unreadable)
}

/// Every appid a screen might ask a cover for.
pub(crate) fn known_appids(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT appid FROM owned_games UNION SELECT appid FROM local_games UNION SELECT appid FROM shared_games UNION SELECT appid FROM sessions UNION SELECT appid FROM prefs_wishlist")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(read_counting(rows, "game ids").0)
}

/// The `art_lookup` switch from the stored toggles (on by default, so the toggles carry it). A
/// read error means "no": a game's name is only sent when the switch is known to be on.
fn lookup_from(toggles: anyhow::Result<std::collections::HashMap<String, bool>>) -> bool {
    toggles.ok().and_then(|t| t.get(moth_core::cover_view::LOOKUP_KEY).copied()).unwrap_or(false)
}

/// Whether the person lets Moth look covers up online. "Choose from search" is a separate, explicit
/// request and does not ask this.
pub fn lookup_allowed(conn: &rusqlite::Connection) -> bool {
    lookup_from(crate::repo::current_user(conn).and_then(|u| crate::repo::load_settings_toggles(conn, &u)))
}

/// The SteamGridDB key for a background fill; the keychain is not read at all while lookup is off or background work is paused.
fn fill_key(lookup: bool, paused: bool, load: impl FnOnce() -> Option<String>) -> Option<String> {
    if lookup && !paused { load() } else { None }
}

static FILLING: AtomicBool = AtomicBool::new(false);
static FILL_AGAIN: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Counts fill requests, so an ending fill or a refused launch clears `ACTIVE` only when nothing was asked for since.
static REQUESTS: AtomicU64 = AtomicU64::new(0);
/// Held while `ACTIVE` is decided, so a request or a starting fill can never land between an ending's check and its clear.
static ACTIVE_LOCK: Mutex<()> = Mutex::new(());

fn active_lock() -> std::sync::MutexGuard<'static, ()> {
    ACTIVE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A fill is asked for: active from now, and the request counted.
fn mark_requested() -> u64 {
    let _held = active_lock();
    ACTIVE.store(true, Ordering::SeqCst);
    FILL_AGAIN.store(true, Ordering::SeqCst);
    REQUESTS.fetch_add(1, Ordering::SeqCst) + 1
}

/// Ends the active state when no request came after `since` and `idle` still holds.
fn end_active_unless_asked(since: u64, idle: impl FnOnce() -> bool) {
    let _held = active_lock();
    if REQUESTS.load(Ordering::SeqCst) == since && idle() {
        ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// A fill is asked for or running: first run's import bar says covers are still being stored.
pub fn filling() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// Held for one `fill_once`: a running fill is active even if a refused launch ended the state just before, and the last fill (none asked
/// for since it started) ends it as it drops.
struct ActiveFill(u64);

impl ActiveFill {
    fn start() -> ActiveFill {
        let _held = active_lock();
        ACTIVE.store(true, Ordering::SeqCst);
        ActiveFill(REQUESTS.load(Ordering::SeqCst))
    }
}

impl Drop for ActiveFill {
    fn drop(&mut self) {
        end_active_unless_asked(self.0, || !FILL_AGAIN.load(Ordering::SeqCst));
    }
}

struct FillGuard;

impl FillGuard {
    /// Takes the fill slot; a winning take clears any "fill again" request.
    fn take() -> Option<FillGuard> {
        FILLING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).ok()?;
        FILL_AGAIN.store(false, Ordering::SeqCst);
        Some(FillGuard)
    }
}

impl Drop for FillGuard {
    fn drop(&mut self) {
        FILLING.store(false, Ordering::SeqCst);
    }
}

/// One fill under the guard; `respawn` runs once if a request was made while it ran.
fn run_fills(run: impl FnOnce(), respawn: impl FnOnce()) {
    let Some(guard) = FillGuard::take() else { return };
    run();
    drop(guard);
    if FILL_AGAIN.load(Ordering::SeqCst) {
        respawn();
    }
}

type FillRun = std::sync::Arc<dyn Fn(&crate::tasks::Work) + Send + Sync>;

fn launch(tasks: &crate::tasks::Tasks, run: FillRun) -> bool {
    let again_tasks = tasks.clone();
    tasks.spawn_job("cover_fill", move |work| {
        let respawn_run = run.clone();
        run_fills(|| run(work), || {
            let since = REQUESTS.load(Ordering::SeqCst);
            if !launch(&again_tasks, respawn_run) {
                end_active_unless_asked(since, || !FILLING.load(Ordering::SeqCst));
            }
        });
    })
}

/// The closure `fill_with` asks "has the lookup switch gone off": `read` runs when `written` says a
/// switch was written in this process since the last read, and at most once per `every` otherwise (a
/// switch synced from another device). A failed read counts as off.
fn lookup_watch(every: Duration, written: impl Fn() -> u64, read: impl Fn() -> bool) -> impl Fn() -> bool {
    let last_check = Mutex::new((std::time::Instant::now(), written(), true));
    move || {
        let Ok(mut last) = last_check.lock() else { return false };
        let now_written = written();
        if now_written != last.1 || last.0.elapsed() >= every {
            *last = (std::time::Instant::now(), now_written, read());
        }
        !last.2
    }
}

/// Fires on the very first stored cover so the first tile paints right away, then at most once per `every`.
fn progress_gate(every: Duration) -> impl Fn() -> bool {
    let last_told: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    move || {
        let Ok(mut at) = last_told.lock() else { return false };
        let due = at.is_none_or(|t| t.elapsed() >= every);
        if due {
            *at = Some(std::time::Instant::now());
        }
        due
    }
}

fn fill_once(app: &tauri::AppHandle, work: &crate::tasks::Work) {
    let active = ActiveFill::start();
    if work.cancelled() {
        return;
    }
    let Some(state) = tauri::Manager::try_state::<crate::commands::AppState>(app) else { return };
    let (db_path, art_dir) = (state.db_path(), state.data_dir.join("art"));
    let (db_path, art_dir) = (db_path.as_path(), art_dir.as_path());
    let conn = match crate::db::open(db_path) {
        Ok(conn) => conn,
        Err(e) => return log::warn!("cover fill skipped: database not opened reason={}", moth_core::diag_log::value(&e.to_string())),
    };
    let games = match art_games(&conn) {
        Ok(games) => games,
        Err(e) => return log::warn!("cover fill skipped: games not read reason={}", moth_core::diag_log::value(&e.to_string())),
    };
    let lookup = lookup_allowed(&conn);
    let sgdb_key = fill_key(lookup, crate::secrets::background_paused(), || crate::sgdb_key::load(&state.data_dir));
    let options = FillOptions::production(lookup, sgdb_key.is_some());
    drop(conn);
    let lookup_off = lookup_watch(LOOKUP_RECHECK, || crate::repo::TOGGLES_WRITTEN.load(Ordering::SeqCst), || crate::db::open(db_path).is_ok_and(|c| lookup_allowed(&c)));
    let cut_short = || work.cancelled();
    let should_tell = progress_gate(PROGRESS_EVERY);
    let stored = || {
        if should_tell() {
            tauri::Emitter::emit(app, crate::events::COVERS_PROGRESS, ()).ok();
        }
    };
    let summary = fill_with(art_dir, &games, &HttpFetcher::new().with_sgdb_key(sgdb_key), &Endpoints::default(), SystemTime::now(), options, Stops { stop: &cut_short, lookup_off: &lookup_off, stored: &stored });
    log::info!("cover cache: {summary:?}");
    drop(active);
    crate::phone_games::refresh_icons(app);
    if summary.planned > 0 {
        tauri::Emitter::emit(app, crate::events::COVERS_CHANGED, ()).ok();
    }
}

/// Runs a fill on its own thread and tells the webview if any cover changed. Returns at once; a fill already running runs once more.
pub fn spawn_fill(app: tauri::AppHandle) {
    let Some(tasks) = crate::tasks::Tasks::of(&app) else { return };
    request_fill(&tasks, std::sync::Arc::new(move |work| fill_once(&app, work)));
}

fn request_fill(tasks: &crate::tasks::Tasks, run: FillRun) -> bool {
    let since = mark_requested();
    let launched = launch(tasks, run);
    if !launched {
        end_active_unless_asked(since, || !FILLING.load(Ordering::SeqCst));
    }
    launched
}

/// `art://` base for the platform's webview: Windows and Android serve custom schemes over http.
pub(crate) fn art_base() -> &'static str {
    if cfg!(any(windows, target_os = "android")) {
        "http://art.localhost"
    } else {
        "art://localhost"
    }
}

fn art_url(file: &files::ArtFile) -> Option<String> {
    let stamp = file.modified.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_millis();
    let fit = if file.kind.is_wide() { "&fit=wide" } else { "" };
    Some(format!("{}/{}?v={stamp}{fit}", art_base(), file.name))
}

/// The best local file as an art URL, else the Steam CDN for a Steam id, else None (placeholder).
pub fn cover_url(index: &ArtIndex, appid: &str) -> Option<String> {
    let key = key_of(appid)?;
    if let Some(file) = index.best(&key) {
        return art_url(file);
    }
    matches!(store_art_id(appid), Some((CoverSource::Steam, _))).then(|| moth_core::covers::steam_cover_urls(appid).into_iter().next()).flatten()
}

pub fn cover_urls(art_dir: &Path, appids: &[String]) -> HashMap<String, String> {
    let index = ArtIndex::scan(art_dir);
    appids.iter().filter_map(|a| cover_url(&index, a).map(|u| (a.clone(), u))).collect()
}

/// Which kind of art a game shows now (None: the placeholder).
pub fn current_kind(index: &ArtIndex, appid: &str) -> Option<ArtKind> {
    resolve(&index.kinds(&key_of(appid)?))
}

#[tauri::command(async)]
pub fn get_cover_urls(state: tauri::State<crate::commands::AppState>) -> IpcResult<HashMap<String, String>> {
    let conn = state.open_read()?;
    let appids = known_appids(&conn).map_err(|e| e.to_string())?;
    Ok(cover_urls(&state.data_dir.join("art"), &appids))
}

/// "Art: N of M games have covers · K use the generated placeholder", for Settings.
#[tauri::command(async)]
pub fn get_art_report(state: tauri::State<crate::commands::AppState>) -> IpcResult<String> {
    let conn = state.open_read()?;
    let (games, unreadable) = art_games_counted(&conn).map_err(|e| e.to_string())?;
    let index = ArtIndex::scan(&state.data_dir.join("art"));
    let with_cover = games.iter().filter(|g| cover_url(&index, &g.appid).is_some()).count();
    let lang = crate::repo::language(&conn);
    Ok(report_with_unreadable(lang, moth_core::cover_view::art_report(lang, with_cover, games.len()), unreadable))
}

fn report_with_unreadable(lang: moth_core::i18n::Lang, report: String, unreadable: usize) -> String {
    match unreadable {
        0 => report,
        n => moth_core::i18n::tr_with(lang, "{} {}", &[&report, &moth_core::i18n::tr_plural(lang, n as i64, "1 game could not be read.", "{} games could not be read.")]),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_request_made_while_a_fill_runs_runs_it_once_more_and_a_refused_respawn_keeps_it() {
        use crate::tasks::{Scope, Tasks};
        use crate::wiping::Wiping;
        let respawns = std::cell::Cell::new(0);
        let respawn = || {
            assert!(!FILLING.load(Ordering::SeqCst), "the guard is released before the respawn");
            respawns.set(respawns.get() + 1);
        };
        assert!(!FILL_AGAIN.load(Ordering::SeqCst));

        run_fills(|| assert!(FillGuard::take().is_none()), respawn);
        assert_eq!(respawns.get(), 0, "a plain run, even met by a plain take, respawns nothing");

        run_fills(|| { FILL_AGAIN.store(true, Ordering::SeqCst); assert!(FillGuard::take().is_none()); assert!(FILL_AGAIN.load(Ordering::SeqCst), "a losing take keeps the request"); }, respawn);
        assert_eq!(respawns.get(), 1, "a request made while the guard is held respawns");
        assert!(FILL_AGAIN.load(Ordering::SeqCst), "the respawn does not consume it, the next take does");
        let respawned = FillGuard::take();
        assert!(respawned.is_some() && !FILL_AGAIN.load(Ordering::SeqCst), "a winning take clears the request");
        drop(respawned);

        FILL_AGAIN.store(true, Ordering::SeqCst);
        run_fills(|| (), respawn);
        assert_eq!(respawns.get(), 1, "a request left set is cleared by a run that finished and respawns nothing");
        assert!(!FILL_AGAIN.load(Ordering::SeqCst));

        let ran = std::sync::Arc::new(AtomicUsize::new(0));
        let counting = |ran: &std::sync::Arc<AtomicUsize>| -> FillRun {
            let ran = ran.clone();
            std::sync::Arc::new(move |_: &crate::tasks::Work| {
                if ran.fetch_add(1, Ordering::SeqCst) == 0 {
                    FILL_AGAIN.store(true, Ordering::SeqCst);
                }
            })
        };
        let tasks = Tasks::new(Wiping::default());
        let pause = tasks.pause(Scope::Passes, Duration::from_secs(5)).unwrap();
        assert!(!request_fill(&tasks, counting(&ran)));
        assert!(FILL_AGAIN.load(Ordering::SeqCst), "a refused spawn keeps the request");
        assert!(!ACTIVE.load(Ordering::SeqCst), "a refused request with no fill running does not leave the import bar storing covers");
        drop(pause);

        assert!(launch(&tasks, counting(&ran)));
        let give_up = std::time::Instant::now() + Duration::from_secs(5);
        while (ran.load(Ordering::SeqCst) < 2 || FILLING.load(Ordering::SeqCst) || !tasks.running().is_empty()) && std::time::Instant::now() < give_up {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(ran.load(Ordering::SeqCst), 2, "the run, whose take cleared the kept request, and the one respawn it asked for while running");
        assert!(!FILL_AGAIN.load(Ordering::SeqCst));

        let wiping = Wiping::default();
        let tasks = Tasks::new(wiping.clone());
        let refusing: FillRun = {
            let wiping = wiping.clone();
            std::sync::Arc::new(move |_: &crate::tasks::Work| {
                FILL_AGAIN.store(true, Ordering::SeqCst);
                wiping.begin();
            })
        };
        assert!(request_fill(&tasks, refusing));
        let give_up = std::time::Instant::now() + Duration::from_secs(5);
        while (FILLING.load(Ordering::SeqCst) || !tasks.running().is_empty() || !tasks.threads().is_empty()) && std::time::Instant::now() < give_up {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(FILL_AGAIN.load(Ordering::SeqCst), "the refused respawn keeps the request for the next fill");
        assert!(!ACTIVE.load(Ordering::SeqCst), "a respawn refused with no fill running does not leave the import bar storing covers");
        wiping.end();
        FILL_AGAIN.store(false, Ordering::SeqCst);

        let refused_at = REQUESTS.load(Ordering::SeqCst);
        let other = mark_requested();
        FILL_AGAIN.store(false, Ordering::SeqCst);
        end_active_unless_asked(refused_at, || true);
        assert!(ACTIVE.load(Ordering::SeqCst), "a refused launch does not end the state when another request came in meanwhile");
        end_active_unless_asked(other, || true);
        assert!(!ACTIVE.load(Ordering::SeqCst));

        let running = ActiveFill::start();
        assert!(ACTIVE.load(Ordering::SeqCst), "a fill that starts after a refused launch ended the state is active again");
        let asked = mark_requested();
        FILL_AGAIN.store(false, Ordering::SeqCst);
        drop(running);
        assert!(ACTIVE.load(Ordering::SeqCst), "a fill asked for after this one started keeps the state, even once its take cleared the request");
        end_active_unless_asked(asked, || true);
        let last = ActiveFill::start();
        drop(last);
        assert!(!ACTIVE.load(Ordering::SeqCst), "the last fill ends it");
    }

    #[test]
    fn turning_the_lookup_switch_on_asks_for_a_cover_fill_even_when_the_answer_cannot_be_built() {
        let set = crate::test_support::body_of(include_str!("settings.rs"), "pub fn set_setting_now(");
        let (changed, spawned) = (set.find("change(&mut conn").expect("set_setting_now must apply the change"), set.find("spawn_fill(").expect("turning the switch on must spawn a cover fill"));
        assert!(changed < spawned, "the fill is spawned only after the change is stored");
        assert!(set.contains("value == \"on\""), "only turning the switch on asks");
        assert!(!set[changed..spawned].contains(")?;"), "a failed answer must not skip the fill");
        let undo = crate::test_support::body_of(include_str!("commands/tonight.rs"), "pub fn undo_change_now(");
        let (applied, spawned) = (undo.find("apply_retryable").expect("undo applies the entry"), undo.find("spawn_fill(").expect("undoing the switch back on asks for a fill"));
        assert!(applied < spawned && undo.contains("restores_lookup()"));
    }

    #[test]
    fn the_active_state_starts_when_a_fill_is_asked_for_and_ends_before_the_last_word() {
        let src = include_str!("covers.rs");
        let spawn = crate::test_support::body_of(src, "fn request_fill(");
        assert!(spawn.find("mark_requested()").unwrap() < spawn.find("launch(").unwrap(), "a fill reads as active from the moment it is asked for");
        let once = crate::test_support::body_of(src, "fn fill_once(");
        assert!(once.find("drop(active)").unwrap() < once.find("COVERS_CHANGED, ()).ok();\n    }").unwrap(), "the last word to the webview comes after the active state ended");
        let ending = crate::test_support::body_of(src, "fn drop(&mut self) {\n        end_active_unless_asked");
        assert!(ending.contains("!FILL_AGAIN.load"), "a fill asked for meanwhile keeps it active");
    }

    #[test]
    fn without_a_key_the_production_options_allow_no_steamgriddb_request() {
        assert_eq!(FillOptions::production(true, false).max_sgdb, 0);
        assert_eq!(FillOptions::production(false, false).max_sgdb, 0);
        assert_eq!(FillOptions::production(true, true).max_sgdb, MAX_SGDB_PER_RUN);
    }

    #[test]
    fn spawn_fill_stores_the_request_before_it_launches_and_fill_once_watches_the_lookup_switch() {
        let src = include_str!("covers.rs");
        let spawn = crate::test_support::body_of(src, "fn request_fill(");
        let (stored, launched) = (spawn.find("mark_requested()").expect("request_fill must store the request"), spawn.find("launch(").expect("request_fill must launch"));
        assert!(crate::test_support::body_of(src, "fn mark_requested(").contains("FILL_AGAIN.store(true"));
        assert!(stored < launched);
        let once = crate::test_support::body_of(src, "fn fill_once(");
        assert!(once.contains("is_ok_and("), "an unreadable switch reads as off");
        assert!(once.contains("stop: &cut_short") && once.contains("let cut_short = || work.cancelled();"), "the fill stops when its Work is cancelled");
        assert!(once.contains("lookup_off: &lookup_off"), "and hand the watch to fill_with");
        assert!(once.contains("lookup_watch(LOOKUP_RECHECK, || crate::repo::TOGGLES_WRITTEN.load("), "the watch reads again when a switch is written here, and slowly otherwise");
    }

    use super::*;
    use crate::art_net::{Reply, Want};
    use crate::stub_http::{serve_raw, Answer, Stub};
    use moth_core::art_image::samples::{jpeg, png, webp_lossless};
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-covers-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Steam's CDN answers from a closure (it cannot be reached by a stub); everything else goes to `net`.
    struct Routed {
        steam_calls: AtomicUsize,
        steam: fn(&str) -> Reply,
        net: HttpFetcher,
    }

    impl Fetcher for Routed {
        fn get(&self, url: &str, want: Want) -> Reply {
            if url.contains("steamstatic.com") || url.contains("steampowered.com") {
                self.steam_calls.fetch_add(1, Ordering::SeqCst);
                return (self.steam)(url);
            }
            self.net.get(url, want)
        }

        fn key_rejected(&self) -> bool {
            self.net.key_rejected()
        }
    }

    fn game(appid: &str, name: &str, play: i64) -> ArtGame {
        ArtGame { appid: appid.into(), name: name.into(), playtime_minutes: play, priority: 0 }
    }

    #[test]
    fn progress_gate_fires_immediately_on_first_cover_then_throttles() {
        let gate = progress_gate(Duration::from_secs(60));
        assert!(gate(), "first cover must notify immediately");
        assert!(!gate(), "subsequent covers within the window are throttled");
        let zero = progress_gate(Duration::ZERO);
        assert!(zero());
        assert!(zero());
    }

    #[test]
    fn art_games_tags_queued_pinned_and_installed_priorities() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes, installed) VALUES ('s', '10', 'Backlog', 500, 0)", []).unwrap();
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes, installed) VALUES ('s', '20', 'Installed', 50, 1)", []).unwrap();
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes, installed) VALUES ('s', '30', 'Queued', 5, 0)", []).unwrap();
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes, installed) VALUES ('s', '40', 'Pinned', 1, 0)", []).unwrap();
        conn.execute("INSERT INTO prefs_queue (uuid, appid, position) VALUES ('u', '30', 0)", []).unwrap();
        conn.execute("INSERT INTO plan_pins (uuid, appid, lane) VALUES ('u', '40', 0)", []).unwrap();
        let games = art_games(&conn).unwrap();
        let prio = |id: &str| games.iter().find(|g| g.appid == id).unwrap().priority;
        assert_eq!((prio("10"), prio("20"), prio("30"), prio("40")), (0, 1, 2, 2));
    }

    fn options(lookup: bool) -> FillOptions {
        FillOptions { max_store: 10, max_lutris: 10, max_sgdb: 0, lookup, store_pace: Duration::ZERO, lutris_pace: Duration::ZERO, sgdb_pace: Duration::ZERO }
    }

    fn nothing_at_steam(u: &str) -> Reply {
        if u.contains("GetItems") { Reply::Body(b"{}".to_vec()) } else { Reply::NotFound }
    }

    fn steam_ok(_: &str) -> Reply {
        Reply::Body(jpeg(600, 900))
    }

    fn run_with(dir: &Path, games: &[ArtGame], stub: &Stub, steam: fn(&str) -> Reply, lookup: bool, now: SystemTime) -> (FillSummary, Arc<Routed>) {
        let routed = Arc::new(Routed { steam_calls: AtomicUsize::new(0), steam, net: HttpFetcher::for_stub(&stub.base) });
        let summary = fill(dir, games, routed.as_ref(), &Endpoints::for_stub(&stub.base), now, options(lookup), &|| false);
        (summary, routed)
    }

    fn quiet() -> Stub {
        serve_raw(|_| Answer::status(404))
    }

    fn run(dir: &Path, games: &[ArtGame], steam: fn(&str) -> Reply) -> FillSummary {
        run_with(dir, games, &quiet(), steam, true, SystemTime::now()).0
    }

    fn no_parts(dir: &Path) -> bool {
        std::fs::read_dir(dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".part"))
    }

    fn url(dir: &Path, appid: &str) -> Option<String> {
        cover_url(&ArtIndex::scan(dir), appid)
    }

    #[test]
    fn the_cache_buster_is_the_modified_time_in_milliseconds() {
        let file = files::ArtFile { kind: ArtKind::Cover, name: "10_cover.jpg".into(), modified: SystemTime::UNIX_EPOCH + Duration::from_millis(1_234_567) };
        assert_eq!(art_url(&file).unwrap(), format!("{}/10_cover.jpg?v=1234567", art_base()));
    }

    #[test]
    fn a_fetched_steam_cover_is_written_atomically_and_served_by_art_url() {
        let dir = scratch("store");
        assert_eq!(run(&dir, &[game("10", "Counter", 5)], steam_ok).stored, 1);
        assert!(dir.join("10_cover.jpg").exists() && no_parts(&dir));
        assert!(url(&dir, "10").unwrap().starts_with(&format!("{}/10_cover.jpg?v=", art_base())));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_non_image_reply_from_an_image_address_is_never_written_and_leaves_a_marker() {
        let dir = scratch("junk");
        let s = run(&dir, &[game("10", "Counter", 5)], |u| if u.contains("steamstatic.com") { Reply::Body(b"<html>captive portal</html>".to_vec()) } else { nothing_at_steam(u) });
        assert_eq!((s.stored, s.missing), (0, 1));
        assert!(!dir.join("10_cover.jpg").exists() && dir.join("10_cover.miss").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_html_reply_from_the_steam_browse_api_leaves_no_marker() {
        let dir = scratch("junk-browse");
        let s = run(&dir, &[game("10", "Counter", 5)], |u| if u.contains("steamstatic.com") { Reply::NotFound } else { Reply::Body(b"<html>captive portal</html>".to_vec()) });
        assert_eq!((s.stored, s.missing), (0, 0));
        assert!(!dir.join("10_cover.miss").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_html_reply_from_the_gog_apis_leaves_no_marker() {
        for only_product in [false, true] {
            let dir = scratch("junk-gog");
            let stub = serve_raw(move |t| {
                if t.starts_with("/api/products/") || (!only_product && t.starts_with("/gamesdb/")) {
                    Answer::json("<html>captive portal</html>")
                } else if t.starts_with("/gamesdb/") {
                    Answer::json(r#"{"game":{}}"#)
                } else {
                    Answer::status(404)
                }
            });
            let (s, _) = run_with(&dir, &[game("gog:9", "Nine", 5)], &stub, steam_ok, false, SystemTime::now());
            assert_eq!((s.stored, s.missing), (0, 0), "{only_product}");
            assert!(!dir.join("gog_9_cover.miss").exists(), "{only_product}");
            if !only_product {
                assert_eq!(stub.count("/api/products/"), 0, "a transient GamesDB answer never reaches the product call");
            }
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn a_steam_browse_reply_with_an_item_but_no_art_leaves_a_marker() {
        let dir = scratch("browse-no-art");
        let (s, _) = run_with(&dir, &[game("10", "Counter", 5)], &quiet(), |u| {
            if u.contains("IStoreBrowseService") { Reply::Body(br#"{"response":{"store_items":[{"success":1}]}}"#.to_vec()) } else { Reply::NotFound }
        }, false, SystemTime::now());
        assert_eq!((s.stored, s.missing), (0, 1));
        assert!(dir.join("10_cover.miss").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_steam_browse_reply_without_store_items_currently_leaves_a_marker() {
        let dir = scratch("browse-no-items");
        let (s, _) = run_with(&dir, &[game("10", "Counter", 5)], &quiet(), |u| {
            if u.contains("IStoreBrowseService") { Reply::Body(br#"{"response":{}}"#.to_vec()) } else { Reply::NotFound }
        }, false, SystemTime::now());
        assert_eq!((s.stored, s.missing), (0, 1));
        assert!(dir.join("10_cover.miss").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn hashed_steam_art_named_by_the_browse_call_is_stored() {
        let dir = scratch("browse-hashed");
        let (s, _) = run_with(&dir, &[game("10", "Counter", 5)], &quiet(), |u| {
            if u.contains("IStoreBrowseService") {
                Reply::Body(br#"{"response":{"store_items":[{"assets":{"asset_url_format":"steam/apps/10/${FILENAME}","library_capsule":"abc123/library_600x900.jpg"}}]}}"#.to_vec())
            } else if u.contains("store_item_assets/steam/apps/10/abc123/library_600x900.jpg") {
                Reply::Body(jpeg(600, 900))
            } else {
                Reply::NotFound
            }
        }, false, SystemTime::now());
        assert_eq!(s.stored, 1);
        assert!(dir.join("10_cover.jpg").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn gog_apis_that_answer_with_no_art_leave_a_marker() {
        let dir = scratch("gog-empty");
        let stub = serve_raw(|t| {
            if t.starts_with("/api/products/") {
                Answer::json(r#"{"images":{}}"#)
            } else if t.starts_with("/gamesdb/") {
                Answer::json(r#"{"game":{}}"#)
            } else {
                Answer::status(404)
            }
        });
        let (s, _) = run_with(&dir, &[game("gog:9", "Nine", 5)], &stub, steam_ok, false, SystemTime::now());
        assert_eq!((s.stored, s.missing), (0, 1));
        assert!(dir.join("gog_9_cover.miss").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_header_is_the_fallback_when_the_tall_cover_is_404_and_counts_as_wide_art() {
        let dir = scratch("fallback");
        let (s, routed) = run_with(&dir, &[game("10", "Counter", 5)], &quiet(), |u| if u.ends_with("header.jpg") { Reply::Body(png(460, 215)) } else { Reply::NotFound }, false, SystemTime::now());
        assert_eq!(s.stored, 1);
        assert_eq!(routed.steam_calls.load(Ordering::SeqCst), 3);
        assert!(dir.join("10_wide.png").exists() && dir.join("10_cover.miss").exists(), "a tall cover is still wanted later");
        assert!(url(&dir, "10").unwrap().contains("10_wide.png") && url(&dir, "10").unwrap().ends_with("&fit=wide"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_404_leaves_a_marker_so_the_next_run_does_not_retry_until_thirty_days() {
        let dir = scratch("miss");
        let games = [game("10", "Counter", 5)];
        let now = SystemTime::now();
        let (first, routed) = run_with(&dir, &games, &quiet(), nothing_at_steam, false, now);
        assert_eq!(first.missing, 1);
        let before = routed.steam_calls.load(Ordering::SeqCst);
        let (second, routed2) = run_with(&dir, &games, &quiet(), nothing_at_steam, false, now + Duration::from_secs(29 * 86_400));
        assert_eq!((second.planned, routed2.steam_calls.load(Ordering::SeqCst)), (0, 0));
        assert!(before > 0);
        let (third, _) = run_with(&dir, &games, &quiet(), steam_ok, false, now + Duration::from_secs(31 * 86_400));
        assert_eq!(third.stored, 1);
        assert!(!dir.join("10_cover.miss").exists(), "a success clears the marker");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_game_with_no_other_picture_gets_the_one_its_store_connector_named_once() {
        struct Connectors(AtomicUsize);
        impl Fetcher for Connectors {
            fn get(&self, url: &str, _: Want) -> Reply {
                if url.starts_with("https://image.api.playstation.com/") {
                    self.0.fetch_add(1, Ordering::SeqCst);
                    return Reply::Body(png(512, 512));
                }
                if url.starts_with("https://img.itch.zone/") {
                    return Reply::Body(b"<html>".to_vec());
                }
                Reply::NotFound
            }
        }
        let root = scratch("connector");
        let art = root.join("art");
        crate::connector_art::remember(&root, &[("ps:ppsa1_00".into(), "https://image.api.playstation.com/vulcan/a.png".into()), ("itch:5".into(), "https://img.itch.zone/a.png".into()), ("local:x".into(), "https://image.api.playstation.com/vulcan/b.png".into())]);
        std::fs::create_dir_all(&art).unwrap();
        assert!(files::store_kind(&art, "local_x", ArtKind::Wide, "jpg", &jpeg(920, 430)));
        let fetcher = Connectors(AtomicUsize::new(0));
        let games = [game("ps:ppsa1_00", "Elden Ring", 5), game("itch:5", "A", 1), game("local:x", "X", 1)];
        let s = fill(&art, &games, &fetcher, &Endpoints::default(), SystemTime::now(), options(false), &|| false);
        assert_eq!(s.stored, 1);
        assert_eq!(current_kind(&ArtIndex::scan(&art), "ps:ppsa1_00"), Some(ArtKind::Connector));
        assert_eq!(current_kind(&ArtIndex::scan(&art), "local:x"), Some(ArtKind::Wide), "a wide banner already there wins; its address is not fetched");
        assert!(ArtIndex::scan(&art).miss("itch_5", MissKind::Connector).is_some(), "a picture that is not an image is not stored and waits");
        fill(&art, &games, &fetcher, &Endpoints::default(), SystemTime::now(), options(false), &|| false);
        assert_eq!(fetcher.0.load(Ordering::SeqCst), 1, "fetched once");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_cover_stored_as_the_stop_arrives_is_still_counted() {
        struct StopsAfterBody(AtomicBool);
        impl Fetcher for StopsAfterBody {
            fn get(&self, _: &str, _: Want) -> Reply {
                self.0.store(true, Ordering::SeqCst);
                Reply::Body(jpeg(600, 900))
            }
        }
        let dir = scratch("stop-after-store");
        let fetcher = StopsAfterBody(AtomicBool::new(false));
        let stop = || fetcher.0.load(Ordering::SeqCst);
        let s = fill(&dir, &[game("10", "Counter", 5)], &fetcher, &Endpoints::default(), SystemTime::now(), options(false), &stop);
        assert!(dir.join("10_cover.jpg").exists());
        assert_eq!(s.stored, 1, "a stored cover is counted so the webview is told");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_network_error_leaves_no_marker_and_a_run_gives_up_after_a_few() {
        let dir = scratch("offline");
        let games: Vec<ArtGame> = (1..=20).map(|i| game(&i.to_string(), "G", i)).collect();
        let s = run(&dir, &games, |_| Reply::Transient);
        assert_eq!(s.stored + s.missing, 0);
        assert!(s.transient < 20);
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_chosen_cover_wins_and_nothing_is_fetched_for_that_game() {
        let dir = scratch("custom");
        std::fs::write(dir.join("10_custom.png"), png(600, 900)).unwrap();
        std::fs::write(dir.join("10_cover.jpg"), jpeg(600, 900)).unwrap();
        let (s, routed) = run_with(&dir, &[game("10", "Counter", 5)], &quiet(), steam_ok, true, SystemTime::now());
        assert_eq!(s.planned, 0);
        assert_eq!(routed.steam_calls.load(Ordering::SeqCst), 0);
        assert!(dir.join("10_cover.jpg").exists(), "store art is kept so removing the custom cover shows it again");
        assert!(url(&dir, "10").unwrap().contains("10_custom.png"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_synced_portrait_wins_over_store_and_lutris_copies_which_are_pruned() {
        let dir = scratch("portrait");
        for name in ["epic_a_portrait.jpg", "epic_a_cover.jpg", "epic_a_lutris.jpg", "epic_a_wide.png"] {
            std::fs::write(dir.join(name), jpeg(600, 900)).unwrap();
        }
        run(&dir, &[game("epic:a", "Game", 1)], steam_ok);
        assert!(url(&dir, "epic:a").unwrap().contains("epic_a_portrait.jpg"));
        assert!(!dir.join("epic_a_cover.jpg").exists() && !dir.join("epic_a_lutris.jpg").exists() && !dir.join("epic_a_wide.png").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_empty_portrait_from_the_sync_step_does_not_count_as_a_cover() {
        let dir = scratch("empty");
        std::fs::write(dir.join("10_portrait.jpg"), []).unwrap();
        assert_eq!(run(&dir, &[game("10", "Counter", 5)], steam_ok).stored, 1);
        assert!(url(&dir, "10").unwrap().contains("10_cover.jpg"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_epic_game_with_an_empty_portrait_is_still_asked_on_lutris_and_has_no_cover() {
        let dir = scratch("epic-empty");
        std::fs::write(dir.join("epic_a_portrait.jpg"), []).unwrap();
        let stub = quiet();
        let (summary, _) = run_with(&dir, &[game("epic:a", "Some Game", 1)], &stub, steam_ok, true, SystemTime::now());
        assert_eq!(summary.planned, 1);
        assert!(stub.count("/api/games") >= 1, "{:?}", stub.requests());
        assert!(url(&dir, "epic:a").is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn stale_covers_refresh_and_fresh_ones_do_not() {
        let dir = scratch("stale");
        std::fs::write(dir.join("10_cover.jpg"), png(600, 900)).unwrap();
        let games = [game("10", "Counter", 5)];
        assert_eq!(run(&dir, &games, steam_ok).planned, 0);
        let later = SystemTime::now() + Duration::from_secs(91 * 86_400);
        assert_eq!(run_with(&dir, &games, &quiet(), steam_ok, true, later).0.stored, 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unsafe_ids_get_no_file_name_and_no_request() {
        let dir = scratch("unsafe");
        let stub = quiet();
        let games = [game("../etc", "X", 1), game("a/b", "Y", 1), game("gog:../1", "Z", 1)];
        let (s, routed) = run_with(&dir, &games, &stub, steam_ok, true, SystemTime::now());
        assert_eq!(s.planned, 0);
        assert!(stub.requests().is_empty() && routed.steam_calls.load(Ordering::SeqCst) == 0);
        assert_eq!((url(&dir, "../etc"), url(&dir, "a/b")), (None, None));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn gog_stub() -> Stub {
        let origin = Arc::new(std::sync::Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            match t {
                t if t.starts_with("/gamesdb/platforms/gog/external_releases/1084933262") => Answer::json(&format!(r#"{{"game":{{"vertical_cover":{{"url_format":"{base}/i/core_{{formatter}}.{{ext}}"}}}}}}"#)),
                t if t.starts_with("/i/core_glx_vertical_cover.jpg") => Answer::image(jpeg(600, 900)),
                t if t.starts_with("/api/products/1495134320") => Answer::json(&format!(r#"{{"images":{{"background":"{base}/i/bg.webp"}}}}"#)),
                "/i/bg.webp" => Answer { content_type: "image/webp", ..Answer::image(webp_lossless(1600, 800)) },
                _ => Answer::status(404),
            }
        });
        *origin.lock().unwrap() = stub.base.clone();
        stub
    }

    #[test]
    fn gog_games_get_their_vertical_cover_or_failing_that_a_wide_background() {
        let dir = scratch("gog");
        let games = [game("gog:1084933262", "Core Keeper", 10), game("gog:1495134320", "Witcher", 5), game("gog:1", "Nothing", 1)];
        let stub = gog_stub();
        let (s, _) = run_with(&dir, &games, &stub, steam_ok, false, SystemTime::now());
        assert_eq!((s.stored, s.missing), (2, 1));
        assert!(dir.join("gog_1084933262_cover.jpg").exists());
        assert!(dir.join("gog_1495134320_wide.webp").exists() && dir.join("gog_1495134320_cover.miss").exists());
        assert!(dir.join("gog_1_cover.miss").exists());
        assert!(url(&dir, "gog:1084933262").unwrap().contains("gog_1084933262_cover.jpg?v="));
        assert!(url(&dir, "gog:1495134320").unwrap().ends_with("&fit=wide"));
        assert_eq!(url(&dir, "gog:1"), None, "the placeholder");
        assert!(no_parts(&dir));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn lutris_stub(hits: &'static [&'static str]) -> Stub {
        let origin = Arc::new(std::sync::Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            if let Some(query) = t.strip_prefix("/api/games?search=") {
                let name = query.replace("%20", " ").replace('+', " ");
                let results: Vec<String> = hits.iter().filter(|h| name.contains(*h)).map(|h| format!(r#"{{"name":"{h}","slug":"{}","coverart":"{base}/media/c.jpg"}}"#, h.to_lowercase().replace(' ', "-"))).collect();
                return Answer::json(&format!(r#"{{"results":[{}]}}"#, results.join(",")));
            }
            if t == "/media/c.jpg" { Answer::image(png(600, 900)) } else { Answer::status(404) }
        });
        *origin.lock().unwrap() = stub.base.clone();
        stub
    }

    #[test]
    fn games_no_store_covers_are_looked_up_by_name_and_cached_once() {
        let dir = scratch("lutris");
        let stub = lutris_stub(&["Zenless Zone Zero", "Soulframe"]);
        let games = [game("local:zenless-zone-zero", "Zenless Zone Zero", 900), game("local:soulframe", "Soulframe", 300), game("local:unknown", "Unknown Thing", 1)];
        let now = SystemTime::now();
        let (s, _) = run_with(&dir, &games, &stub, steam_ok, true, now);
        assert_eq!((s.stored, s.missing), (2, 1));
        assert!(dir.join("local_zenless-zone-zero_lutris.png").exists() && dir.join("local_soulframe_lutris.png").exists());
        assert!(dir.join("local_unknown_lutris.miss").exists());
        let seen = stub.requests().len();
        let (again, _) = run_with(&dir, &games, &stub, steam_ok, true, now + Duration::from_secs(86_400));
        assert_eq!(again.planned, 0);
        assert_eq!(stub.requests().len(), seen, "no retry storm");
        let (retry, _) = run_with(&dir, &games, &stub, steam_ok, true, now + Duration::from_secs(31 * 86_400));
        assert_eq!(retry.planned, 1, "only the miss comes back after the window");
        assert!(url(&dir, "local:soulframe").unwrap().contains("local_soulframe_lutris.png"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_genres_in_a_lutris_answer_are_kept_for_the_game_it_matched() {
        let root = scratch("lutris-genres");
        let art = root.join("art");
        let origin = Arc::new(std::sync::Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            if t.starts_with("/api/games?search=") {
                return Answer::json(&format!(r#"{{"results":[{{"name":"Soulframe","slug":"soulframe","coverart":"{base}/media/c.jpg","genres":[{{"name":"Action"}},{{"name":"Role-playing"}}]}}]}}"#));
            }
            if t == "/media/c.jpg" { Answer::image(png(600, 900)) } else { Answer::status(404) }
        });
        *origin.lock().unwrap() = stub.base.clone();
        let (s, _) = run_with(&art, &[game("local:soulframe", "Soulframe", 300)], &stub, steam_ok, true, SystemTime::now());
        assert_eq!(s.stored, 1);
        assert_eq!(crate::game_tags::read(&root).unwrap()["local:soulframe"].genres, ["Action", "Role-playing"]);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn with_the_lookup_switch_off_nothing_is_sent_to_lutris() {
        let dir = scratch("off");
        let stub = lutris_stub(&["Soulframe"]);
        let (s, _) = run_with(&dir, &[game("local:soulframe", "Soulframe", 300), game("epic:x", "Soulframe", 3)], &stub, steam_ok, false, SystemTime::now());
        assert_eq!(s.planned, 0);
        assert!(stub.requests().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_lookup_switched_off_while_the_steamgriddb_phase_runs_ends_it_and_skips_lutris_but_store_covers_stay() {
        let dir = scratch("lookup_off_mid_run");
        let stub = sgdb_world(200);
        let games = [game("10", "Counter", 9), game("local:z", "Zenless Zone Zero", 20), game("local:s", "Soulframe", 5)];
        let routed = Routed { steam_calls: AtomicUsize::new(0), steam: steam_ok, net: HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into())) };
        let asked = AtomicUsize::new(0);
        let lookup_off = || asked.fetch_add(1, Ordering::SeqCst) >= 1;
        let told = AtomicUsize::new(0);
        let stored = || {
            told.fetch_add(1, Ordering::SeqCst);
        };
        let summary = fill_with(&dir, &games, &routed, &Endpoints::for_stub(&stub.base), SystemTime::now(), sgdb_options(), Stops { stop: &|| false, lookup_off: &lookup_off, stored: &stored });
        assert_eq!(summary.stored, 1);
        assert_eq!(told.load(Ordering::SeqCst), 1, "each stored cover is reported as it lands");
        assert!(current_kind(&ArtIndex::scan(&dir), "10").is_some(), "the store cover is still stored");
        assert_eq!(stub.count("/api/v2/"), 1, "the SteamGridDB phase ended after its first request");
        assert_eq!(stub.count("/api/games"), 0, "Lutris was never asked");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_lookup_watch_reads_once_per_interval_and_fails_closed() {
        let reads = AtomicUsize::new(0);
        let answer = std::cell::Cell::new(true);
        let read = || {
            reads.fetch_add(1, Ordering::SeqCst);
            answer.get()
        };
        let written = std::sync::atomic::AtomicU64::new(0);
        let slow = lookup_watch(Duration::from_secs(3600), || written.load(Ordering::SeqCst), read);
        assert!(!slow() && !slow() && !slow());
        assert_eq!(reads.load(Ordering::SeqCst), 0, "inside the interval nothing is read");
        written.fetch_add(1, Ordering::SeqCst);
        assert!(!slow() && !slow());
        assert_eq!(reads.load(Ordering::SeqCst), 1, "a switch written here is read at once, once");
        reads.store(0, Ordering::SeqCst);

        let watch = lookup_watch(Duration::ZERO, || 0, read);
        assert!(!watch() && !watch());
        assert_eq!(reads.load(Ordering::SeqCst), 2, "every call reads");
        answer.set(false);
        assert!(watch(), "a failed read reports the lookup off");
        assert_eq!(reads.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn lutris_is_only_asked_after_the_store_failed_for_that_game() {
        let dir = scratch("order");
        let stub = lutris_stub(&["Counter"]);
        let (s, routed) = run_with(&dir, &[game("10", "Counter", 5)], &stub, nothing_at_steam, true, SystemTime::now());
        assert_eq!(s.planned, 1, "the store job; Lutris waits for the next run");
        assert!(stub.requests().is_empty() && routed.steam_calls.load(Ordering::SeqCst) == 4, "three plain CDN paths, then the store API");
        let (second, _) = run_with(&dir, &[game("10", "Counter", 5)], &stub, nothing_at_steam, true, SystemTime::now());
        assert_eq!((second.planned, second.stored), (1, 1));
        assert!(url(&dir, "10").unwrap().contains("10_lutris.png"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_cover_map_follows_the_resolution_order() {
        let dir = scratch("order-urls");
        let pick = |dir: &Path| url(dir, "gog:7").map(|u| u.split('?').next().unwrap().rsplit('/').next().unwrap().to_string());
        assert_eq!(pick(&dir), None);
        for (file, expect) in [("gog_7_wide.jpg", "gog_7_wide.jpg"), ("gog_7_lutris.jpg", "gog_7_lutris.jpg"), ("gog_7_cover.jpg", "gog_7_cover.jpg"), ("gog_7_portrait.jpg", "gog_7_portrait.jpg"), ("gog_7_custom.png", "gog_7_custom.png")] {
            std::fs::write(dir.join(file), jpeg(600, 900)).unwrap();
            assert_eq!(pick(&dir).as_deref(), Some(expect));
        }
        std::fs::remove_file(dir.join("gog_7_custom.png")).unwrap();
        assert_eq!(pick(&dir).as_deref(), Some("gog_7_portrait.jpg"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn uncached_steam_games_fall_back_to_the_cdn_and_others_to_the_placeholder() {
        let dir = scratch("cdn");
        assert_eq!(url(&dir, "10").unwrap(), "https://cdn.cloudflare.steamstatic.com/steam/apps/10/library_600x900_2x.jpg");
        assert_eq!((url(&dir, "gog:5"), url(&dir, "local:x")), (None, None));
        let map = cover_urls(&dir, &["10".into(), "local:x".into()]);
        assert_eq!(map.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_wipe_in_progress_stops_the_fill_before_it_fetches_or_writes_anything() {
        let dir = scratch("wiping");
        let stub = quiet();
        let routed = Routed { steam_calls: AtomicUsize::new(0), steam: steam_ok, net: HttpFetcher::for_stub(&stub.base) };
        let s = fill(&dir, &[game("10", "Counter", 600)], &routed, &Endpoints::for_stub(&stub.base), SystemTime::now(), options(true), &|| true);
        assert_eq!(s, FillSummary::default());
        assert_eq!(routed.steam_calls.load(Ordering::SeqCst), 0);
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_games_list_joins_owned_and_hand_registered_games_with_their_minutes() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:z', 'Zenless'), ('gog:1', 'Core')", []).unwrap();
        conn.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('local:z', '2026-10-01T10:00:00', '2026-10-01T11:00:00', 60.0)", []).unwrap();
        let mut games = art_games(&conn).unwrap();
        games.sort_by(|a, b| a.appid.cmp(&b.appid));
        let z = games.iter().find(|g| g.appid == "local:z").unwrap();
        assert_eq!((z.name.as_str(), z.playtime_minutes), ("Zenless", 60));
        assert!(games.iter().any(|g| g.appid == "gog:1"));
        assert!(lookup_allowed(&conn), "on by default");
        let user = crate::repo::current_user(&conn).unwrap();
        let written = crate::repo::TOGGLES_WRITTEN.load(Ordering::SeqCst);
        crate::repo::set_settings_toggle(&conn, &user, "art_lookup", false).unwrap();
        assert!(crate::repo::TOGGLES_WRITTEN.load(Ordering::SeqCst) > written, "a running fill's watch hears of it");
        assert!(!lookup_allowed(&conn));
    }

    #[test]
    fn a_row_that_cannot_be_read_is_counted_not_silently_dropped() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:ok', 'Ok')", []).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:bad', X'ff00')", []).unwrap();
        let (games, unreadable) = art_games_counted(&conn).unwrap();
        assert_eq!((games.len(), unreadable), (1, 1));
        assert_eq!(art_games(&conn).unwrap().len(), 1, "the plan still covers every readable game");
        conn.execute("INSERT INTO local_games (appid, name) VALUES (X'ff00', 'Odd')", []).unwrap();
        assert!(known_appids(&conn).unwrap().contains(&"local:ok".to_string()));
        assert_eq!(report_with_unreadable(moth_core::i18n::Lang::English, "Art: 1 of 1.".into(), 1), "Art: 1 of 1. 1 game could not be read.");
        assert_eq!(report_with_unreadable(moth_core::i18n::Lang::English, "Art: 1 of 1.".into(), 0), "Art: 1 of 1.");
    }

    #[test]
    fn an_unreadable_lookup_switch_means_no_lookup() {
        assert!(!lookup_from(Err(anyhow::anyhow!("database is locked"))));
        assert!(!lookup_from(Ok(std::collections::HashMap::new())));
        assert!(lookup_from(Ok([("art_lookup".to_string(), true)].into())));
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        conn.execute("DROP TABLE settings_toggles", []).unwrap();
        assert!(!lookup_allowed(&conn), "a broken settings table fails closed");
    }

    fn sgdb_options() -> FillOptions {
        FillOptions { max_sgdb: 10, ..options(true) }
    }

    /// SteamGridDB knows only "Zenless"; Lutris knows "Soulframe". `api_status` is the API's answer to every call.
    fn sgdb_world(api_status: u16) -> Stub {
        let origin = Arc::new(std::sync::Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            match t {
                t if t.starts_with("/api/v2/") && api_status != 200 => Answer::status(api_status),
                t if t.starts_with("/api/v2/search/autocomplete/Zenless") => Answer::json(r#"{"success":true,"data":[{"id":7,"name":"Zenless Zone Zero"}]}"#),
                t if t.starts_with("/api/v2/search/") => Answer::json(r#"{"success":true,"data":[]}"#),
                t if t.starts_with("/api/v2/grids/game/7") => Answer::json(&format!(r#"{{"success":true,"data":[{{"id":1,"url":"{base}/grid/a.png","width":600,"height":900,"score":1}}]}}"#)),
                "/grid/a.png" => Answer::image(png(600, 900)),
                t if t.starts_with("/api/games?search=") => Answer::json(&format!(r#"{{"results":[{{"name":"Soulframe","slug":"soulframe","coverart":"{base}/media/c.jpg"}}]}}"#)),
                "/media/c.jpg" => Answer::image(png(600, 900)),
                _ => Answer::status(404),
            }
        });
        *origin.lock().unwrap() = stub.base.clone();
        stub
    }

    fn fill_sgdb(dir: &Path, games: &[ArtGame], stub: &Stub, now: SystemTime) -> FillSummary {
        let routed = Routed { steam_calls: AtomicUsize::new(0), steam: steam_ok, net: HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into())) };
        fill(dir, games, &routed, &Endpoints::for_stub(&stub.base), now, sgdb_options(), &|| false)
    }

    #[test]
    fn a_steamgriddb_cover_is_stored_as_its_own_kind_and_lutris_is_not_asked_for_that_game() {
        let dir = scratch("sgdb-stored");
        let stub = sgdb_world(200);
        let s = fill_sgdb(&dir, &[game("local:z", "Zenless Zone Zero", 9)], &stub, SystemTime::now());
        assert_eq!((s.stored, s.missing), (1, 0));
        assert!(dir.join("local_z_sgdb.png").exists() && !dir.join("local_z_sgdb.miss").exists());
        assert!(url(&dir, "local:z").unwrap().contains("local_z_sgdb.png"));
        assert_eq!(stub.count("/api/games"), 0, "SteamGridDB covered it");
        assert_eq!(current_kind(&ArtIndex::scan(&dir), "local:z"), Some(ArtKind::SteamGridDb));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_steamgriddb_miss_leaves_a_marker_that_lasts_the_window_and_lutris_goes_on_in_the_same_run() {
        let dir = scratch("sgdb-miss");
        let stub = sgdb_world(200);
        let games = [game("local:s", "Soulframe", 9)];
        let now = SystemTime::now();
        let s = fill_sgdb(&dir, &games, &stub, now);
        assert_eq!((s.stored, s.missing), (1, 1), "a SteamGridDB miss, then a Lutris cover");
        assert!(dir.join("local_s_sgdb.miss").exists() && dir.join("local_s_lutris.png").exists());
        assert!(ArtIndex::scan(&dir).miss("local_s", MissKind::Sgdb).is_some());
        let before = stub.count("/api/v2/");
        fill_sgdb(&dir, &games, &stub, now + Duration::from_secs(86_400));
        assert_eq!(stub.count("/api/v2/"), before, "no retry inside the window");
        fill_sgdb(&dir, &games, &stub, now + Duration::from_secs(31 * 86_400));
        assert!(stub.count("/api/v2/") > before, "asked again after it");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_refused_key_stops_the_steamgriddb_phase_and_a_forbidden_or_busy_answer_remembers_nothing() {
        for status in [401u16, 403, 503] {
            let dir = scratch("sgdb-401");
            let stub = sgdb_world(status);
            let games = [game("local:z", "Zenless Zone Zero", 9), game("local:a", "Another Game", 5), game("local:s", "Soulframe", 1)];
            fill_sgdb(&dir, &games, &stub, SystemTime::now());
            let calls = if status == 401 { 1 } else { GIVE_UP_AFTER_TRANSIENT };
            assert_eq!(stub.count("/api/v2/"), calls, "{status}: a 401 stops the phase at once; a 403 or 503 only counts as a failed try");
            assert!(sgdb_markers(&dir).is_empty(), "{status}: {:?}", sgdb_markers(&dir));
            assert!(dir.join("local_s_lutris.png").exists(), "Lutris still ran");
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn a_grids_service_that_refuses_matched_games_is_given_up_on_even_with_unmatched_games_between() {
        let dir = scratch("sgdb-interleaved");
        let stub = serve_raw(|t| match t {
            t if t.starts_with("/api/v2/search/autocomplete/Hit") => {
                let name = t.trim_start_matches("/api/v2/search/autocomplete/");
                Answer::json(&format!(r#"{{"success":true,"data":[{{"id":7,"name":"{name}"}}]}}"#))
            }
            t if t.starts_with("/api/v2/search/") => Answer::json(r#"{"success":true,"data":[]}"#),
            t if t.starts_with("/api/v2/grids/") => Answer::status(403),
            t if t.starts_with("/api/games") => Answer::json(r#"{"results":[]}"#),
            _ => Answer::status(404),
        });
        let games: Vec<ArtGame> = ["Hita", "Missa", "Hitb", "Missb", "Hitc", "Missc", "Hitd", "Missd"].iter().enumerate().map(|(i, n)| game(&format!("local:{n}"), n, 90 - i as i64)).collect();
        let s = fill_sgdb(&dir, &games, &stub, SystemTime::now());
        assert_eq!(stub.count("/api/v2/grids/"), GIVE_UP_AFTER_TRANSIENT);
        assert_eq!(s.transient, GIVE_UP_AFTER_TRANSIENT);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn transient_sgdb_games_with_a_stored_cover_between_them_are_never_given_up_on() {
        let dir = scratch("sgdb-alternating");
        let origin = Arc::new(std::sync::Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            match t {
                t if t.starts_with("/api/v2/search/autocomplete/") => {
                    let name = t.trim_start_matches("/api/v2/search/autocomplete/");
                    let id = if name.starts_with("Bad") { 1 } else { 2 };
                    Answer::json(&format!(r#"{{"success":true,"data":[{{"id":{id},"name":"{name}"}}]}}"#))
                }
                t if t.starts_with("/api/v2/grids/game/1") => Answer::status(403),
                t if t.starts_with("/api/v2/grids/game/2") => Answer::json(&format!(r#"{{"success":true,"data":[{{"id":1,"url":"{base}/grid/a.png","width":600,"height":900,"score":1}}]}}"#)),
                "/grid/a.png" => Answer::image(png(600, 900)),
                t if t.starts_with("/api/games") => Answer::json(r#"{"results":[]}"#),
                _ => Answer::status(404),
            }
        });
        *origin.lock().unwrap() = stub.base.clone();
        let names = ["Bada", "Gooda", "Badb", "Goodb", "Badc", "Goodc", "Badd", "Goodd"];
        let games: Vec<ArtGame> = names.iter().enumerate().map(|(i, n)| game(&format!("local:{n}"), n, 90 - i as i64)).collect();
        let s = fill_sgdb(&dir, &games, &stub, SystemTime::now());
        assert_eq!(stub.count("/api/v2/grids/"), 8, "every game reached grids");
        assert_eq!(s.transient, 4);
        assert_eq!(s.stored, 4);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn matched_games_whose_grids_answer_nothing_reset_the_run_of_transients() {
        for empty in [r#"{"success":true,"data":[]}"#, r#"{"success":true,"data":[{"id":1,"url":"http://x/w.png","width":600,"height":900,"score":1}]}"#] {
            let dir = scratch("sgdb-empty-grids");
            let stub = serve_raw(move |t| match t {
                t if t.starts_with("/api/v2/search/autocomplete/") => {
                    let name = t.trim_start_matches("/api/v2/search/autocomplete/");
                    let id = if name.starts_with("Bad") { 1 } else { 2 };
                    Answer::json(&format!(r#"{{"success":true,"data":[{{"id":{id},"name":"{name}"}}]}}"#))
                }
                t if t.starts_with("/api/v2/grids/game/1") => Answer::status(403),
                t if t.starts_with("/api/v2/grids/game/2") => Answer::json(empty),
                t if t.starts_with("/api/games") => Answer::json(r#"{"results":[]}"#),
                _ => Answer::status(404),
            });
            let names = ["Bada", "Gooda", "Badb", "Goodb", "Badc", "Goodc", "Badd", "Goodd"];
            let games: Vec<ArtGame> = names.iter().enumerate().map(|(i, n)| game(&format!("local:{n}"), n, 90 - i as i64)).collect();
            let s = fill_sgdb(&dir, &games, &stub, SystemTime::now());
            assert_eq!(stub.count("/api/v2/grids/"), 8, "no give-up: every game reached grids");
            assert_eq!(s.transient, 4);
            assert_eq!(s.stored, 0);
            assert_eq!(sgdb_markers(&dir).iter().filter(|n| n.ends_with("_sgdb.miss")).count(), 4);
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    fn odd_steam_app_fails(url: &str) -> Reply {
        let id: usize = url.split("/apps/").nth(1).and_then(|r| r.split('/').next()).and_then(|n| n.parse().ok()).unwrap_or(0);
        if id % 3 == 1 { Reply::Transient } else { Reply::Body(jpeg(600, 900)) }
    }

    #[test]
    fn store_transients_separated_by_successes_never_stop_the_phase() {
        let dir = scratch("store-in-a-row");
        let games: Vec<ArtGame> = (1..=9).map(|i| game(&i.to_string(), "G", 100 - i)).collect();
        let s = run(&dir, &games, odd_steam_app_fails);
        assert_eq!((s.transient, s.stored), (3, 6), "every game was tried");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn lutris_transients_separated_by_successes_never_stop_the_phase() {
        let dir = scratch("lutris-in-a-row");
        let origin = Arc::new(std::sync::Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            match t {
                t if t.starts_with("/api/games?search=Bad") => Answer::status(403),
                t if t.starts_with("/api/games?search=") => {
                    let name = t.trim_start_matches("/api/games?search=").split('&').next().unwrap_or("");
                    Answer::json(&format!(r#"{{"results":[{{"name":"{name}","slug":"{name}","coverart":"{base}/media/c.jpg"}}]}}"#))
                }
                "/media/c.jpg" => Answer::image(png(600, 900)),
                _ => Answer::status(404),
            }
        });
        *origin.lock().unwrap() = stub.base.clone();
        let names = ["Bada", "Gooda", "Badb", "Goodb", "Badc", "Goodc", "Badd", "Goodd"];
        let games: Vec<ArtGame> = names.iter().enumerate().map(|(i, n)| game(&format!("local:{n}"), n, 90 - i as i64)).collect();
        let (s, _) = run_with(&dir, &games, &stub, steam_ok, true, SystemTime::now());
        assert_eq!(stub.count("/api/games"), 8);
        assert_eq!((s.transient, s.stored), (4, 4));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_undoing_the_lookup_switch_back_on_restores_lookup() {
        use crate::undo::UndoEntry;
        let setting = |key: &str, before: &str| UndoEntry::Setting { uuid: "u".into(), key: key.into(), before: before.into(), after: String::new() };
        assert!(setting(moth_core::cover_view::LOOKUP_KEY, "true").restores_lookup());
        assert!(!setting(moth_core::cover_view::LOOKUP_KEY, "false").restores_lookup());
        assert!(!setting("notify_release_alerts", "true").restores_lookup());
    }

    #[test]
    fn a_lutris_service_that_refuses_or_garbles_everything_leaves_no_marker_and_is_given_up_on() {
        let answers: [fn() -> Answer; 4] = [
            || Answer::status(403),
            || Answer::json(r#"{"detail":"x"}"#),
            || Answer::json("<html>maintenance</html>"),
            || Answer { content_type: "application/json", ..Answer::image(vec![0xff, 0xfe, 0x00]) },
        ];
        for api in answers {
            let dir = scratch("lutris-403");
            let stub = serve_raw(move |t| if t.starts_with("/api/games?search=") { api() } else { Answer::status(404) });
            let games = [game("local:a", "Alpha", 9), game("local:b", "Beta", 8), game("local:c", "Gamma", 7), game("local:d", "Delta", 6), game("local:e", "Epsilon", 5)];
            let (s, _) = run_with(&dir, &games, &stub, steam_ok, true, SystemTime::now());
            assert_eq!(s.stored, 0);
            assert_eq!(stub.count("/api/games"), GIVE_UP_AFTER_TRANSIENT);
            assert!(std::fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().contains("_lutris.miss")));
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    fn sgdb_api_world(api: fn() -> Answer) -> Stub {
        serve_raw(move |t| if t.starts_with("/api/v2/") { api() } else if t.starts_with("/api/games?search=") { Answer::json(r#"{"results":[]}"#) } else { Answer::status(404) })
    }

    fn sgdb_markers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.contains("sgdb")).collect()
    }

    #[test]
    fn an_answer_that_is_not_a_success_envelope_leaves_no_marker_and_stops_the_phase_after_three() {
        let junk: [fn() -> Answer; 4] = [
            || Answer::json(r#"{"data":[]}"#),
            || Answer::json("<html>maintenance</html>"),
            || Answer::json(r#"{"success":true,"data":"x"}"#),
            || Answer { content_type: "application/json", ..Answer::image(vec![0xff, 0xfe, 0x00]) },
        ];
        for api in junk {
            let dir = scratch("sgdb-junk");
            let stub = sgdb_api_world(api);
            let games = [game("local:a", "Alpha", 9), game("local:b", "Beta", 8), game("local:c", "Gamma", 7), game("local:d", "Delta", 6), game("local:e", "Epsilon", 5)];
            fill_sgdb(&dir, &games, &stub, SystemTime::now());
            assert_eq!(stub.count("/api/v2/"), GIVE_UP_AFTER_TRANSIENT);
            assert!(sgdb_markers(&dir).is_empty(), "{:?}", sgdb_markers(&dir));
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn a_valid_empty_list_and_a_per_game_refusal_are_remembered_as_no_cover() {
        let answers: [fn() -> Answer; 3] = [|| Answer::json(r#"{"success":true,"data":[]}"#), || Answer::status(404), || Answer::status(400)];
        for api in answers {
            let dir = scratch("sgdb-nothing");
            let stub = sgdb_api_world(api);
            let games = [game("local:a", "Alpha", 9), game("local:b", "Beta", 8), game("local:c", "Gamma", 7), game("local:d", "Delta", 6)];
            fill_sgdb(&dir, &games, &stub, SystemTime::now());
            assert_eq!(stub.count("/api/v2/"), 4, "the phase did not give up");
            assert_eq!(sgdb_markers(&dir).len(), 4);
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn the_keychain_is_read_only_when_lookup_is_on_and_background_work_is_not_paused() {
        let reads = std::cell::Cell::new(0);
        let load = || {
            reads.set(reads.get() + 1);
            Some("k".to_string())
        };
        assert_eq!(fill_key(false, false, load), None);
        assert_eq!(fill_key(true, true, load), None);
        assert_eq!(fill_key(false, true, load), None);
        assert_eq!(reads.get(), 0);
        assert_eq!(fill_key(true, false, load), Some("k".to_string()));
        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn the_steamgriddb_marker_round_trips_and_is_cleared_for_every_game_at_once() {
        let dir = scratch("sgdb-roundtrip");
        files::mark_miss(&dir, "local_a", MissKind::Sgdb);
        files::mark_miss(&dir, "10", MissKind::Sgdb);
        files::mark_miss(&dir, "10", MissKind::Store);
        let index = ArtIndex::scan(&dir);
        assert!(index.miss("local_a", MissKind::Sgdb).is_some() && index.miss("local_a", MissKind::Store).is_none());
        files::clear_all_misses(&dir, MissKind::Sgdb);
        let index = ArtIndex::scan(&dir);
        assert!(index.miss("local_a", MissKind::Sgdb).is_none() && index.miss("10", MissKind::Sgdb).is_none());
        assert!(index.miss("10", MissKind::Store).is_some());
        std::fs::remove_dir_all(&dir).ok();
    }
}
