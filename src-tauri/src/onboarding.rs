//! First run's backend: builds the view from real stores, prefs and library counts, and
//! writes `prefs.onboarding_done` (Finish, Skip) or clears it (Replay setup).

use crate::ipc::IpcResult;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use anyhow::Result;
use chrono::NaiveDate;
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use moth_core::first_run::{self, CardIn, EveningsView as FirstRunEvenings, FirstRunCopy, FirstRunInput, FirstRunView, FolderIn, NearbyIn, SourceIn, SourcesIn, StoreIn, StoreState};
use moth_core::stores::Store;

use crate::profile::IdentitySnapshot;
use crate::commands::AppState;
use crate::first_run_state::{self, FirstRunResume};
use crate::library::World;
use crate::prefs::Prefs;
use crate::repo;
use crate::set_events::PrefStamp;
use crate::sync_control::SyncControl;
use crate::sync_state::StoreSync;
use crate::tonight::PlayResult;
use crate::undo::{UndoEntry, UndoStore};
use crate::wiping::Wiping;

/// Hours and week start still at the defaults, with no chosen value yet, go in as seeds, so another device's real values win when the two pair. Once a chosen row exists (own or received) every save is real.
fn save_first_run_prefs(conn: &Connection, user: &str, prefs: &Prefs) -> Result<()> {
    if prefs.hours_per_week == f64::from(first_run::DEFAULT_HOURS) && prefs.week_start == WEEK_STARTS[0] && !crate::set_events::prefs_chosen(conn)? {
        repo::save_prefs_unchosen(conn, user, prefs)
    } else {
        repo::save_prefs(conn, user, prefs)
    }
}

fn set_done(conn: &Connection, done: bool) -> Result<()> {
    crate::db::write(conn, |tx| {
        let user = repo::current_user(tx)?;
        let mut prefs = repo::load_prefs(tx, &user)?;
        prefs.onboarding_done = done;
        repo::save_prefs(tx, &user, &prefs)
    })
}

/// Replay setup: onboarding shows again, from Hello, and the weekly hours stay as they are.
/// Nothing else is touched.
#[tauri::command]
pub async fn replay_setup(app: tauri::AppHandle) -> IpcResult<()> {
    crate::writer::run(&app, "replay_setup", move |app| replay_setup_now(tauri::Manager::state(app), tauri::Manager::state(app))).await
}

pub fn replay_setup_now(state: State<AppState>, draft: State<FirstRunDraft>) -> Result<(), String> {
    replay(&mut state.open()?, &draft).map_err(|e| e.to_string())
}

pub fn replay(conn: &mut Connection, draft: &FirstRunDraft) -> Result<()> {
    crate::db::write(conn, |tx| {
        set_done(tx, false)?;
        let user = repo::current_user(tx)?;
        crate::set_events::forget_step_marks(tx)?;
        first_run_state::forget_baseline(tx, &user)?;
        first_run_state::start_replay(tx, &user, &now_text())
    })?;
    draft.clear();
    Ok(())
}


const PICKS_MAX: usize = first_run::picks::PICKS_MAX;
const HOURS_RANGE: std::ops::RangeInclusive<u32> = moth_core::onboarding::GOAL_MIN..=moth_core::onboarding::GOAL_MAX;
const WEEK_STARTS: [&str; 2] = ["monday", "sunday"];
const FIRST_THREE_STEP: u8 = 6;
const FIRST_RUN_STORES: [Store; 5] = [Store::Steam, Store::Gog, Store::Epic, Store::Xbox, Store::Itch];

fn now_text() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// First run should open: an empty library that has not finished it, or a run already under way
/// (its library fills up while the person is still setting up).
pub fn first_run_due(conn: &Connection, uuid: &str, onboarding_done: bool) -> Result<bool> {
    let (games, sessions): (i64, i64) = conn.query_row(
        "SELECT (SELECT count(*) FROM owned_games) + (SELECT count(*) FROM local_games) + (SELECT count(*) FROM shared_games WHERE appid NOT IN (SELECT appid FROM owned_games)), (SELECT count(*) FROM sessions)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let row = first_run_state::load(conn, uuid)?;
    let open = first_run_state::is_open(row.as_ref());
    if open && row.is_some_and(|r| first_run_state::shown_here(conn, uuid, &r.started_at).unwrap_or(false)) {
        return Ok(true);
    }
    Ok(!onboarding_done && (first_run::is_due(onboarding_done, games as usize, sessions as usize) || open))
}

/// A store's state on the Stores and Lighting screens. A sync that is running reads as importing;
/// a connected store that has never answered and is not running yet also reads as importing.
fn store_state(connected: bool, running: bool, sync: Option<&StoreSync>, count: u32) -> StoreState {
    if !connected {
        StoreState::Idle
    } else if running {
        StoreState::Importing
    } else if sync.is_some_and(|s| s.last_error.is_some()) {
        StoreState::Failed
    } else if sync.is_some_and(|s| s.last_sync_at.is_some()) || count > 0 {
        StoreState::Done
    } else {
        StoreState::Importing
    }
}

/// What both first-run builders read, loaded once per request.
struct Loaded {
    world: std::sync::Arc<World>,
    connections: crate::settings::Connections,
    states: HashMap<String, StoreSync>,
    counts: HashMap<&'static str, u32>,
    art: crate::cover_files::ArtIndex,
}

impl Loaded {
    fn load(conn: &Connection, data_dir: &Path, repo_root: &Path) -> Result<Loaded> {
        let world = World::shared(conn, data_dir)?;
        let connections = crate::settings::connections(repo_root, data_dir);
        let states = crate::sync_state::load(conn)?;
        let mut counts: HashMap<&'static str, u32> = HashMap::new();
        for card in world.cards.iter().filter(|c| counts_as_owned(c)) {
            *counts.entry(Store::of(&card.appid).id()).or_default() += 1;
        }
        Ok(Loaded { world, connections, states, counts, art: crate::cover_files::ArtIndex::scan(&data_dir.join("art")) })
    }
}

fn store_ins(loaded: &Loaded, running: Option<&str>) -> Vec<StoreIn> {
    let Loaded { connections, states, counts, .. } = loaded;
    FIRST_RUN_STORES
        .iter()
        .map(|store| {
            let id = store.id();
            let connected = match store {
                Store::Steam => connections.steam,
                Store::Gog => connections.gog,
                Store::Epic => connections.epic,
                Store::Xbox => connections.xbox,
                _ => connections.itch,
            };
            let count = counts.get(id).copied().unwrap_or(0);
            let is_running = running.is_some_and(|scope| scope == "all" || scope == id);
            StoreIn { id: id.into(), name: store.name().into(), state: store_state(connected, is_running, states.get(id), count), count, reports_hours: store.facts().reports_lifetime_playtime, retry_minutes: None }
        })
        .collect()
}

fn counts_as_owned(c: &crate::views::GameCard) -> bool {
    c.ownership != "wishlist" && !c.not_game && !c.hidden
}

fn install_dates(conn: &Connection) -> Result<HashMap<String, NaiveDate>> {
    let mut stmt = conn.prepare("SELECT appid, detected_at FROM installed_games")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().filter_map(|(id, at)| Some((id, NaiveDate::parse_from_str(at.get(..10)?, "%Y-%m-%d").ok()?))).collect())
}

/// One entry per game across its copies: merged identities count once, with the number of copies
/// kept. Not-games, wishlist entries and hidden games are left out; finished, dropped, endless and set-aside games stay in but are marked `settled`, so they count but are never picked.
fn card_ins(world: &World, installs: &HashMap<String, NaiveDate>, art: &crate::cover_files::ArtIndex) -> Vec<CardIn> {
    world
        .groups
        .iter()
        .filter_map(|g| {
            let all: Vec<&crate::views::GameCard> = g.members.iter().filter_map(|m| world.card(m)).collect();
            if all.iter().any(|c| c.hidden) {
                return None;
            }
            let settled = all.iter().any(|c| c.completed_at.is_some() || c.dropped || c.endless) || moth_core::world::group_set_aside(&all);
            let members: Vec<&crate::views::GameCard> = all.into_iter().filter(|c| counts_as_owned(c)).collect();
            let primary = *members.first()?;
            let played_hours = crate::views::group_played_hours(&members);
            let store_hours = members.iter().map(|c| c.store_minutes as f64 / 60.0).sum();
            let hours = f64::max(played_hours, store_hours);
            Some(CardIn {
                id: primary.appid.clone(),
                name: primary.name.clone(),
                store: Store::of(&primary.appid).name().to_string(),
                played_hours,
                store_hours,
                started: crate::planner::is_started(hours),
                installed: members.iter().any(|c| c.installed),
                installed_on: members.iter().filter_map(|c| installs.get(&c.appid)).min().copied(),
                last_played: members.iter().filter_map(|c| c.last_played.as_deref()).map(crate::dateutil::parse_date).max(),
                genres: primary.genres.clone(),
                target_hours: primary.target_hours.or(primary.hltb_main),
                copies: members.len() as u32,
                settled,
                cover_stored: members.iter().any(|c| crate::cover_files::key_of(&c.appid).is_some_and(|k| art.best(&k).is_some())),
            })
        })
        .collect()
}

/// Hours per genre from recorded sessions; a library that has only store hours (nothing recorded
/// yet) takes them from the games' own hours instead.
fn taste_hours(world: &World, cards: &[CardIn]) -> HashMap<String, f64> {
    let genres: HashMap<String, Vec<String>> = world.cards.iter().map(|c| (c.appid.clone(), c.genres.clone())).collect();
    let sessions: Vec<crate::domain::Session> = world.sessions.iter().filter_map(crate::repo::SessionRow::try_domain).collect();
    if let Some(mix) = crate::stats::genre_mix(&sessions, &genres, crate::stats::GENRE_MIX_MIN_HOURS).filter(|m| !m.is_empty()) {
        return mix;
    }
    let mut out: HashMap<String, f64> = HashMap::new();
    for card in cards.iter().filter(|c| c.hours() > 0.0) {
        for genre in &card.genres {
            *out.entry(genre.clone()).or_default() += card.hours();
        }
    }
    out
}

/// Steam's own files can be on this machine: the first-run Steam library step is in the flow everywhere but Android.
const DESKTOP: bool = !cfg!(target_os = "android");

/// `running` is the scope of a sync or import still reading (`all` or a store id).
pub fn build_input(conn: &Connection, data_dir: &Path, repo_root: &Path, running: Option<&str>) -> Result<FirstRunInput> {
    input_from(conn, &Loaded::load(conn, data_dir, repo_root)?, running)
}

fn input_from(conn: &Connection, loaded: &Loaded, running: Option<&str>) -> Result<FirstRunInput> {
    let world = &loaded.world;
    let user = repo::current_user(conn)?;
    let row = first_run_state::load(conn, &user)?;
    let stored = row.as_ref().is_some_and(|r| r.hours_set) || crate::set_events::prefs_chosen(conn)?;
    let hours_per_week = if stored { world.prefs.hours_per_week } else { f64::from(first_run::DEFAULT_HOURS) };
    let cards = card_ins(world, &install_dates(conn)?, &loaded.art);
    let genre_hours = taste_hours(world, &cards);
    Ok(FirstRunInput {
        stores: store_ins(loaded, running),
        lengths_pending: running.is_some(),
        covers_filling: crate::covers::filling(),
        hours_per_week,
        week_start: world.prefs.week_start.clone(),
        today: world.today(),
        genre_hours,
        cards,
        desktop: DESKTOP,
    })
}

pub fn build_first_run_view(conn: &Connection, data_dir: &Path, repo_root: &Path, running: Option<&str>) -> Result<FirstRunView, String> {
    let loaded = Loaded::load(conn, data_dir, repo_root).map_err(|e| e.to_string())?;
    let input = input_from(conn, &loaded, running).map_err(|e| e.to_string())?;
    let sources = sources_from(conn, data_dir, &loaded, running, &crate::pair_discovery::LanNearby).map_err(|e| e.to_string())?;
    Ok(first_run::build(repo::language(conn), &input, &sources))
}

/// Devices found on the same network or by Bluetooth, for the "A device nearby" suggestion. Nothing
/// finds them yet; the interface is here so the screen and its fixture scene are real.
pub trait NearbyProvider {
    fn nearby(&self) -> Vec<NearbyIn>;
}

pub struct NoNearby;

impl NearbyProvider for NoNearby {
    fn nearby(&self) -> Vec<NearbyIn> {
        vec![]
    }
}

const SOURCE_IDS: [&str; 7] = ["steam", "epic", "gog", "itch", "xbox", "playstation", "nintendo"];

fn display_name(id: &str) -> &'static str {
    match id {
        "steam" => "Steam",
        "epic" => "Epic Games",
        "gog" => "GOG",
        "itch" => "itch.io",
        "xbox" => "Xbox",
        "playstation" => "PlayStation",
        _ => "Nintendo",
    }
}

fn source_in(conn: &Connection, id: &str, connections: &crate::settings::Connections, running: Option<&str>, states: &HashMap<String, StoreSync>, counts: &HashMap<&str, u32>) -> Result<SourceIn> {
    let experimental_row = moth_core::unofficial::Connector::from_id(id).map(|c| crate::unofficial_connectors::load_row(conn, c)).transpose()?;
    let connected = match id {
        "steam" => connections.steam,
        "gog" => connections.gog,
        "epic" => connections.epic,
        "itch" => connections.itch,
        "xbox" => connections.xbox,
        _ => experimental_row.as_ref().is_some_and(|r| r.connected),
    };
    let sync = states.get(id);
    let (games, last_error, importing, account) = match (&experimental_row, moth_core::unofficial::Connector::from_id(id)) {
        (Some(row), Some(c)) => {
            let games = row.account.as_deref().map_or(0, |a| repo::load_owned_games(conn, &crate::unofficial_connectors::bucket(c, a)).map(|g| g.len()).unwrap_or(0)) as u32;
            (games, row.last_error.clone(), connected && row.last_sync.is_none() && row.last_error.is_none(), row.account.clone())
        }
        _ => {
            let games = counts.get(id).copied().unwrap_or(0);
            let running = running.is_some_and(|scope| scope == "all" || scope == id);
            let state = store_state(connected, running, sync, games);
            (games, sync.and_then(|s| s.last_error.clone()), state == StoreState::Importing, None)
        }
    };
    let last_error = last_error.filter(|_| !(id == "steam" && connections.steam_needs_key));
    let private_games = id == "steam" && last_error.as_deref() == Some(moth_core::steam_public::PRIVATE_ERROR);
    Ok(SourceIn {
        id: id.into(),
        name: display_name(id).into(),
        connected,
        connecting: false,
        importing: importing && !private_games,
        games,
        found_here: if connected || !matches!(id, "steam" | "gog" | "epic") { 0 } else { games },
        last_error: if private_games { None } else { last_error },
        locked: connections.locked.contains(&id),
        private_games,
        off_by_user: repo::connector_off_by_user(conn, id),
        off_by_moth: crate::updates::remote_off(id),
        account,
        library_games: counts.get(library_store(id)).copied().unwrap_or(0),
    })
}

/// The library's store id for a source: the Nintendo connector's games are Switch cards.
fn library_store(id: &str) -> &str {
    if id == "nintendo" {
        Store::Switch.id()
    } else {
        id
    }
}

fn device_kind(kind: moth_core::sync_status::Kind) -> moth_core::pairing::preview::DeviceKind {
    use moth_core::pairing::preview::DeviceKind;
    use moth_core::sync_status::Kind;
    match kind {
        Kind::Android => DeviceKind::Phone,
        Kind::Deck => DeviceKind::Deck,
        Kind::Desktop => DeviceKind::Pc,
    }
}

/// The paired device first run names (`first_run::phone::pick_peer`), whether a sync pass is still running, and which
/// profile fields came over from it. A device paired a moment ago counts before its first event arrives. `None` while
/// this device is paired with nothing.
fn paired_in(conn: &Connection) -> Result<Option<first_run::PairedIn>> {
    let now = chrono::Utc::now().timestamp();
    let roster = crate::sync_peers::roster(conn, now)?;
    let mut peers: Vec<first_run::PeerIn> = roster.peers.iter().map(|p| first_run::PeerIn { name: p.name.clone(), kind: device_kind(p.kind), os: p.os.clone(), last_seen_secs: p.last_seen_secs }).collect();
    let waiting = crate::sync_peers::waiting_peers(conn, now)?;
    peers.extend(waiting.iter().map(|w| first_run::PeerIn { name: w.name.clone(), kind: w.kind.unwrap_or(moth_core::pairing::preview::DeviceKind::Pc), os: String::new(), last_seen_secs: None }));
    let Some(peer) = first_run::phone::pick_peer(&peers).cloned() else {
        return Ok(None);
    };
    let from = |field: &str| -> Result<Option<String>> {
        let writer = crate::set_events::profile_writer(conn, field)?;
        Ok(writer.and_then(|id| roster.peers.iter().find(|p| p.id == id)).map(|p| p.name.clone()))
    };
    Ok(Some(first_run::PairedIn { name_from: from("name")?, avatar_from: from("avatar")?, peer, this_name: roster.this_name.clone(), this_os: crate::sync_peers::this_os().into(), syncing: crate::device_sync::pass_running() }))
}

fn folder_in(conn: &Connection) -> Result<Option<FolderIn>> {
    if cfg!(target_os = "android") {
        return Ok(None);
    }
    if let Some(chosen) = crate::device_sync::chosen_folder(conn)? {
        let name = chosen.file_name().and_then(|n| n.to_str()).map(String::from).unwrap_or_default();
        let provider = moth_core::shared_folder::pick(&[name]).map_or("", |f| f.provider);
        return Ok(Some(FolderIn { provider: provider.into(), path: format!("{}/Moth", crate::sync_screen::tilde(&chosen)), chosen: true }));
    }
    Ok(crate::sync_screen::detected_folder().map(|dir| {
        let name = dir.file_name().and_then(|n| n.to_str()).map(String::from).unwrap_or_default();
        let provider = moth_core::shared_folder::pick(&[name]).map_or("", |f| f.provider);
        FolderIn { provider: provider.into(), path: format!("{}/Moth", crate::sync_screen::tilde(&dir)), chosen: false }
    }))
}

/// What the two connect screens know: each source's state, the shared folder found, and who is nearby.
pub fn build_sources(conn: &Connection, data_dir: &Path, repo_root: &Path, running: Option<&str>, nearby: &dyn NearbyProvider) -> Result<SourcesIn> {
    sources_from(conn, data_dir, &Loaded::load(conn, data_dir, repo_root)?, running, nearby)
}

fn sources_from(conn: &Connection, data_dir: &Path, loaded: &Loaded, running: Option<&str>, nearby: &dyn NearbyProvider) -> Result<SourcesIn> {
    let mut sources = SOURCE_IDS.iter().map(|id| source_in(conn, id, &loaded.connections, running, &loaded.states, &loaded.counts)).collect::<Result<Vec<_>>>()?;
    if let Some(steam) = sources.iter_mut().find(|s| s.id == "steam") {
        steam.account = crate::steam_setup::public_steam_name(data_dir);
    }
    Ok(SourcesIn { sources, folder: folder_in(conn)?, nearby: nearby.nearby(), folder_allowed: !cfg!(target_os = "android"), paired: paired_in(conn)? })
}

/// How the person's profile and prefs looked before first run touched them, so Undo of the whole
/// setup can put them back. Kept in memory for the length of one run; the first screen that
/// asks for it takes it, so it predates any picture or name chosen on a later screen. The weekly
/// hours, week start and their holders are also kept in the database (`first_run_state::keep_baseline`),
/// so a restart mid-run takes them back.
#[derive(Default)]
pub struct FirstRunDraft(Mutex<Option<Baseline>>);

struct Baseline {
    prefs: Prefs,
    /// The sets that held the weekly hours and the week start when the baseline was taken.
    holders: [Option<PrefStamp>; 2],
    identity: IdentitySnapshot,
    avatar: Option<Vec<u8>>,
}

const EVENINGS_COLUMNS: [&str; 2] = ["hours_per_week", "week_start"];

impl FirstRunDraft {
    fn ensure(&self, conn: &Connection, data_dir: &Path) -> Result<()> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            let user = repo::current_user(conn)?;
            let mut prefs = repo::load_prefs(conn, &user)?;
            let run = first_run_state::load(conn, &user)?.filter(|r| r.finished_at.is_none());
            let holders = match run.map(|r| first_run_state::load_baseline(conn, &user, &r.started_at)).transpose()?.flatten() {
                Some(saved) => {
                    prefs.hours_per_week = saved.hours_per_week;
                    prefs.week_start = saved.week_start;
                    saved.holders
                }
                None => [crate::set_events::pref_holder(conn, EVENINGS_COLUMNS[0])?, crate::set_events::pref_holder(conn, EVENINGS_COLUMNS[1])?],
            };
            *slot = Some(Baseline { prefs, holders, identity: crate::profile::snapshot(conn)?, avatar: crate::avatar::current(data_dir) });
        }
        Ok(())
    }

    /// The baseline's weekly hours and week start, and the sets that held them.
    fn evenings(&self) -> Option<(Prefs, [Option<PrefStamp>; 2])> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|b| (b.prefs.clone(), b.holders.clone()))
    }

    fn take(&self) -> Option<Baseline> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    fn clear(&self) {
        drop(self.take());
    }
}

/// Checks whichever of the two was sent.
fn check_given(hours: Option<u32>, week_start: Option<&str>) -> Result<(), String> {
    match (hours, week_start) {
        (Some(h), w) => check_hours_and_week(h, w.unwrap_or(WEEK_STARTS[0])),
        (None, Some(w)) => check_hours_and_week(*HOURS_RANGE.start(), w),
        (None, None) => Ok(()),
    }
}

fn check_hours_and_week(hours: u32, week_start: &str) -> Result<(), String> {
    if !HOURS_RANGE.contains(&hours) {
        return Err(format!("{hours} hours a week is outside {}..={}", HOURS_RANGE.start(), HOURS_RANGE.end()));
    }
    if !WEEK_STARTS.contains(&week_start) {
        return Err(format!("the week starts on one of {WEEK_STARTS:?}"));
    }
    Ok(())
}

/// Records the screen the person is on, and writes the evenings answers when they are given. The
/// default (8h) is written the first time the Evenings screen or a later one is reached.
pub fn set_step(conn: &mut Connection, draft: &FirstRunDraft, data_dir: &Path, step: u8, hours: Option<u32>, week_start: Option<&str>) -> Result<FirstRunResume, String> {
    first_run_state::validate(step)?;
    check_given(hours, week_start)?;
    draft.ensure(conn, data_dir).map_err(|e| e.to_string())?;
    let user = repo::current_user(conn).map_err(|e| e.to_string())?;
    crate::db::write_msg(conn, |conn| {
        let mut row = first_run_state::set_step(conn, &user, step, &now_text()).map_err(|e| e.to_string())?;
        if let Some((base, holders)) = draft.evenings().filter(|_| row.finished_at.is_none()) {
            let saved = first_run_state::SavedBaseline { started_at: row.started_at.clone(), hours_per_week: base.hours_per_week, week_start: base.week_start, holders };
            first_run_state::keep_baseline(conn, &user, &saved).map_err(|e| e.to_string())?;
        }
        let default_due = !row.hours_set && first_run::Step::from_ordinal(step).is_some_and(|s| s.rank() >= first_run::Step::Evenings.rank());
        if hours.is_some() || week_start.is_some() || default_due {
            let mut prefs = repo::load_prefs(conn, &user).map_err(|e| e.to_string())?;
            if let Some(h) = hours {
                prefs.hours_per_week = f64::from(h);
            } else if default_due && !crate::set_events::prefs_chosen(conn).map_err(|e| e.to_string())? {
                prefs.hours_per_week = f64::from(first_run::DEFAULT_HOURS);
            }
            if let Some(w) = week_start {
                prefs.week_start = w.to_string();
            }
            save_first_run_prefs(conn, &user, &prefs).map_err(|e| e.to_string())?;
            if hours.is_some() || default_due {
                row.hours_set = true;
                first_run_state::save(conn, &user, &row).map_err(|e| e.to_string())?;
            }
        }
        Ok(FirstRunResume::from(Some(&row)))
    })
}

pub struct FinishArgs<'a> {
    pub picks: &'a [String],
    pub start_first: bool,
    /// `None` (the phone's Finish): the stored hours stay when somebody chose them or the run set them, else the default.
    pub hours_per_week: Option<u32>,
    /// `None`: the stored week start stays.
    pub week_start: Option<&'a str>,
}

fn check_finish(conn: &Connection, args: &FinishArgs) -> Result<(), String> {
    check_given(args.hours_per_week, args.week_start)?;
    if args.picks.len() > PICKS_MAX {
        return Err(format!("first run starts with at most {PICKS_MAX} games, not {}", args.picks.len()));
    }
    for (i, appid) in args.picks.iter().enumerate() {
        if args.picks[..i].contains(appid) {
            return Err(format!("{appid} was picked twice"));
        }
        crate::commands::ensure_game_known(conn, appid)?;
    }
    if args.start_first && args.picks.is_empty() {
        return Err("there is no game to start".to_string());
    }
    Ok(())
}

#[derive(Debug)]
pub struct Finished {
    pub toast: String,
    pub undo: String,
    /// The game to start now, when asked for.
    pub start: Option<String>,
}

/// Up next takes the picks (ahead of anything already queued), the weekly hours and week start are
/// set and onboarding is done, all or nothing. One undo entry puts back Up next, the hours and week
/// start (or what a paired device chose for them during the run, `undo_evenings`), the profile and picture, and reopens first run.
pub fn finish(conn: &mut Connection, draft: &FirstRunDraft, undo: &UndoStore, data_dir: &Path, args: &FinishArgs) -> Result<Finished, String> {
    check_finish(conn, args)?;
    draft.ensure(conn, data_dir).map_err(|e| e.to_string())?;
    let user = repo::current_user(conn).map_err(|e| e.to_string())?;
    let evenings = draft.evenings();
    let (before_row, before_prefs, after_prefs) = crate::db::write_msg(conn, |conn| {
        let msg = |e: anyhow::Error| e.to_string();
        let before = repo::load_prefs(conn, &user).map_err(msg)?;
        let mut prefs = before.clone();
        for appid in args.picks {
            crate::tonight::queue_add(&mut prefs, appid);
        }
        let mut selected = args.picks.to_vec();
        selected.extend(prefs.selected.iter().filter(|a| !args.picks.contains(a)).cloned());
        prefs.selected = selected;
        let saved = first_run_state::load(conn, &user).map_err(msg)?;
        match args.hours_per_week {
            Some(h) => prefs.hours_per_week = f64::from(h),
            None if !saved.as_ref().is_some_and(|r| r.hours_set) && !crate::set_events::prefs_chosen(conn).map_err(msg)? => prefs.hours_per_week = f64::from(first_run::DEFAULT_HOURS),
            None => {}
        }
        if let Some(w) = args.week_start {
            prefs.week_start = w.to_string();
        }
        prefs.onboarding_done = true;
        let mut undo_to = before.clone();
        if let Some((base, holders)) = &evenings {
            undo_evenings(conn, &mut undo_to, base, holders).map_err(msg)?;
        }
        let open = saved.unwrap_or(first_run_state::Row { step: FIRST_THREE_STEP, hours_set: true, started_at: now_text(), finished_at: None });
        crate::set_events::mark_open_run_seeds(conn).map_err(msg)?;
        save_first_run_prefs(conn, &user, &prefs).map_err(msg)?;
        first_run_state::mark_finished(conn, &user, &now_text()).map_err(msg)?;
        first_run_state::forget_baseline(conn, &user).map_err(msg)?;
        Ok((open, undo_to, prefs))
    })?;
    let baseline = draft.take();
    let mut entries = vec![UndoEntry::Prefs { uuid: user.clone(), before: Box::new(before_prefs), after: Box::new(after_prefs) }];
    if let Some(b) = baseline {
        entries.push(UndoEntry::Identity { before: Box::new(b.identity), first_run: true });
        entries.push(UndoEntry::Avatar { data_dir: data_dir.to_path_buf(), before: b.avatar, first_run: true });
    }
    entries.push(UndoEntry::FirstRun { uuid: user, before: Some(first_run_state::Row { finished_at: None, ..before_row }) });
    Ok(Finished { toast: first_run::landing_toast(repo::language(conn)), undo: undo.push(UndoEntry::Many(entries)), start: args.start_first.then(|| args.picks[0].clone()) })
}

/// Sets the weekly hours and week start Undo of Finish goes back to, in `undo_to` (which holds the values at Finish):
/// per column, a choice another device made after the baseline's holder stays when it holds the column, is put back when
/// the run replaced it, and otherwise the baseline is. README "Undo of Finish leaves another device's hours alone".
fn undo_evenings(conn: &Connection, undo_to: &mut Prefs, base: &Prefs, holders: &[Option<PrefStamp>; 2]) -> Result<()> {
    use crate::set_events::{pref_chosen_since, ChosenSince};
    let hours = pref_chosen_since(conn, EVENINGS_COLUMNS[0], holders[0].as_ref(), &serde_json::Value::from(base.hours_per_week))?;
    match hours {
        ChosenSince::Holds => {}
        ChosenSince::Value(v) => undo_to.hours_per_week = v.as_f64().unwrap_or(base.hours_per_week),
        ChosenSince::Nothing => undo_to.hours_per_week = base.hours_per_week,
    }
    let week = pref_chosen_since(conn, EVENINGS_COLUMNS[1], holders[1].as_ref(), &serde_json::Value::from(base.week_start.as_str()))?;
    match week {
        ChosenSince::Holds => {}
        ChosenSince::Value(v) => undo_to.week_start = v.as_str().map_or_else(|| base.week_start.clone(), str::to_string),
        ChosenSince::Nothing => undo_to.week_start = base.week_start.clone(),
    }
    Ok(())
}

/// Skip for now: onboarding is done with the defaults and no picks. Hours already chosen stay.
pub fn skip(conn: &mut Connection, draft: &FirstRunDraft) -> Result<(), String> {
    let user = repo::current_user(conn).map_err(|e| e.to_string())?;
    crate::db::write_msg(conn, |conn| {
        let mut prefs = repo::load_prefs(conn, &user).map_err(|e| e.to_string())?;
        let hours_set = first_run_state::load(conn, &user).map_err(|e| e.to_string())?.is_some_and(|r| r.hours_set);
        if !hours_set && !crate::set_events::prefs_chosen(conn).map_err(|e| e.to_string())? {
            prefs.hours_per_week = f64::from(first_run::DEFAULT_HOURS);
        }
        prefs.onboarding_done = true;
        save_first_run_prefs(conn, &user, &prefs).map_err(|e| e.to_string())?;
        first_run_state::forget_baseline(conn, &user).map_err(|e| e.to_string())?;
        first_run_state::mark_finished(conn, &user, &now_text()).map_err(|e| e.to_string())
    })?;
    draft.clear();
    Ok(())
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FirstRunFinished {
    pub toast: String,
    pub undo: String,
    /// What starting the first pick did, when asked for.
    pub play: Option<PlayResult>,
    pub play_error: Option<String>,
}

/// Words that do not depend on the library (Hello, the dots).
#[tauri::command(async)]
pub fn get_first_run_copy(state: State<AppState>) -> FirstRunCopy {
    first_run::shared_copy(state.open_read().map(|c| repo::language(&c)).unwrap_or_default(), DESKTOP)
}

/// "Open Steam" on the first-run Steam library step: the system hands `steam://open/main` to the Steam client.
#[tauri::command(async)]
pub fn open_steam_client() -> IpcResult<()> {
    Ok(crate::outer_env::open_url("steam://open/main")?)
}

#[tauri::command(async)]
pub fn get_first_run_view(state: State<AppState>, sync: State<SyncControl>, draft: State<FirstRunDraft>) -> IpcResult<FirstRunView> {
    let conn = state.open()?;
    draft.ensure(&conn, &state.data_dir).map_err(|e| e.to_string())?;
    Ok(build_first_run_view(&conn, &state.data_dir, &state.repo_root, sync.running_scope().as_deref())?)
}

#[tauri::command(async)]
pub fn get_first_run_step(state: State<AppState>) -> IpcResult<FirstRunResume> {
    let conn = state.open()?;
    let user = repo::current_user(&conn).map_err(|e| e.to_string())?;
    Ok(FirstRunResume::from(first_run_state::load(&conn, &user).map_err(|e| e.to_string())?.as_ref()))
}

/// `step` is the `FirstRunStep` ordinal (hello 0 to starts_tonight 7, profile 8, the phone's sync 9 and phone games 10, steam_library 11). `hours_per_week` and
/// `week_start` are sent when Evenings is confirmed.
#[tauri::command]
pub async fn set_first_run_step(app: tauri::AppHandle, step: u8, hours_per_week: Option<u32>, week_start: Option<String>) -> IpcResult<FirstRunResume> {
    crate::writer::run(&app, "set_first_run_step", move |app| set_first_run_step_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), step, hours_per_week, week_start)).await
}

pub fn set_first_run_step_now(state: State<AppState>, draft: State<FirstRunDraft>, wiping: State<Wiping>, step: u8, hours_per_week: Option<u32>, week_start: Option<String>) -> Result<FirstRunResume, String> {
    wiping.check()?;
    set_step(&mut state.open()?, &draft, &state.data_dir, step, hours_per_week, week_start.as_deref())
}

/// The Evenings screen for `hours` a week: the number, the worked example and the stepper's limits, so the page keeps no
/// arithmetic of its own while the person steps. Nothing is saved until Continue.
#[tauri::command(async)]
pub fn get_first_run_evenings(state: State<AppState>, hours_per_week: u32, week_start: String) -> IpcResult<FirstRunEvenings> {
    let lang = state.open_read().map(|c| repo::language(&c)).unwrap_or_default();
    evenings_for(lang, hours_per_week, &week_start)
}

pub fn evenings_for(lang: moth_core::i18n::Lang, hours_per_week: u32, week_start: &str) -> IpcResult<FirstRunEvenings> {
    check_hours_and_week(hours_per_week, week_start)?;
    Ok(first_run::evenings(lang, f64::from(hours_per_week), week_start))
}

/// Finish: see `finish`. The phone sends no hours or week start, so what is stored, or the default, stays. Starting the first pick is the same call Tonight's Play makes (the launch plan
/// decides; `launch: false` is TV's, which only records); a launch
/// that fails does not undo the setup.
#[tauri::command(async)]
pub fn finish_first_run(app: tauri::AppHandle, state: State<AppState>, picks: Vec<String>, start_first: bool, hours_per_week: Option<u32>, week_start: Option<String>, launch: Option<bool>) -> IpcResult<FirstRunFinished> {
    use tauri::Manager;
    app.state::<Wiping>().check()?;
    let (draft, undo) = (app.state::<FirstRunDraft>(), app.state::<UndoStore>());
    let done = {
        let mut conn = state.open()?;
        finish(&mut conn, &draft, &undo, &state.data_dir, &FinishArgs { picks: &picks, start_first, hours_per_week, week_start: week_start.as_deref() })?
    };
    let (play, play_error) = match &done.start {
        Some(appid) => match crate::commands::play_with_plan(app.clone(), state, appid.clone(), None, launch) {
            Ok(result) => (Some(result), None),
            Err(e) => (None, Some(e)),
        },
        None => (None, None),
    };
    Ok(FirstRunFinished { toast: done.toast, undo: done.undo, play, play_error })
}

/// Skip for now.
#[tauri::command]
pub async fn skip_first_run(app: tauri::AppHandle) -> IpcResult<()> {
    crate::writer::run(&app, "skip_first_run", move |app| skip_first_run_now(tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app))).await
}

pub fn skip_first_run_now(state: State<AppState>, draft: State<FirstRunDraft>, wiping: State<Wiping>) -> Result<(), String> {
    wiping.check()?;
    skip(&mut state.open()?, &draft)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("moth-onb-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
        (dir, conn)
    }

    fn done(conn: &Connection) -> bool {
        repo::load_prefs(conn, &repo::current_user(conn).unwrap()).unwrap().onboarding_done
    }

    #[test]
    fn finishing_and_replaying_flip_only_the_onboarding_flag() {
        let (dir, conn) = scratch();
        let user = repo::current_user(&conn).unwrap();
        let mut prefs = repo::load_prefs(&conn, &user).unwrap();
        prefs.hours_per_week = 12.0;
        prefs.week_start = "sunday".into();
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        assert!(!done(&conn));
        set_done(&conn, true).unwrap();
        assert!(done(&conn));
        set_done(&conn, false).unwrap();
        let after = repo::load_prefs(&conn, &user).unwrap();
        assert!(!after.onboarding_done && after.hours_per_week == 12.0 && after.week_start == "sunday");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_onboarding_flag_reaches_the_log_without_a_catch_up() {
        let (dir, conn) = scratch();
        let key = moth_core::events::sets::pref_key("prefs_scalar", &["onboarding_done".to_string()]);
        let logged = |conn: &Connection| crate::session_events::present_prefix(conn, &key, |s| s.to_string()).unwrap().get(&key).cloned();
        for flag in [true, false] {
            set_done(&conn, flag).unwrap();
            assert_eq!(logged(&conn), Some(serde_json::Value::from(i64::from(flag))));
            assert!(crate::set_events::drift(&conn).unwrap().iter().all(|(_, keys)| keys.is_empty()));
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn open_steam_hands_the_client_its_fixed_address_and_nothing_else() {
        crate::outer_env::OPENED.with(|o| o.borrow_mut().clear());
        open_steam_client().unwrap();
        assert_eq!(crate::outer_env::OPENED.with(|o| o.borrow().clone()), ["steam://open/main"]);
    }
}

#[cfg(test)]
#[path = "onboarding/first_run_tests.rs"]
mod first_run_tests;
