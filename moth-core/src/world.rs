//! The Library and the game card built over a `WorldData`: everything the views need, already
//! loaded. No storage, no clock, no time zone: the loader hands in `now` and each session's local
//! day and clock. See src-tauri/README.md "Layering (P14)".

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, NaiveDate, NaiveDateTime, Timelike, Utc};
use serde_json::Value;

use crate::copies::{group_copies, CopyGroup, CopyIn};
use crate::devices::store_default_device;
use crate::estimate::{pred_for, predict_wishlist, Estimate};
use crate::game_card::{self, CardAchievements, CardCopy, CardDetails, CardGame, CardInput, CardInstall, CardKind, CardLive, CardSession, ReleaseCandidate, ReleaseInput, GameCardView, SessionKind};
use crate::game_rows::{GameCard, ReleaseDateEntry, StoreDetails};
use crate::installed::Source;
use crate::library_dialogs::{self, AddCandidate, AddGameView, LastLogIn, LogGame, LogInput, LogSessionView, SwapGame, SwapView};
use crate::library_shelves::{self, LibraryShelves};
use crate::library_view::{self, LibraryGame, LibraryInput, LibraryView};
use crate::plan::{plan, PlanGame};
use crate::prefs::{Prefs, MAX_PLAN_LANES};
use crate::recon::{mismatches, Mismatch, StoreHours};
use crate::stats::WeekStart;
use crate::status::{derive, Status, StatusFlags};
use crate::stores::store_of;

const MIN_PLAN_LEFT_HOURS: f64 = 0.5;
const RECENT_DAYS: i64 = 14;

/// A session as the views read it: its local day and clock are worked out by the loader.
#[derive(Debug, Clone)]
pub struct WorldSession {
    pub id: i64,
    pub appid: String,
    pub edited: bool,
    pub recovered: bool,
    pub clock_off: Option<crate::events::ClockOff>,
    pub minutes: f64,
    pub device: Option<String>,
    pub kind: SessionKind,
    pub day: NaiveDate,
    pub hour: u32,
    pub minute: u32,
}

/// The minutes a store gave when a game was first read, and the day and (when known) the local moment of that read.
#[derive(Debug, Clone)]
pub struct FirstListing {
    pub day: NaiveDate,
    pub at: Option<NaiveDateTime>,
    pub minutes: i64,
}

/// The day and (when known) the local moment of the store's latest measured read of a game.
#[derive(Debug, Clone)]
pub struct LastRead {
    pub day: NaiveDate,
    pub at: Option<NaiveDateTime>,
}

pub struct WorldParts {
    pub prefs: Prefs,
    pub cards: Vec<GameCard>,
    pub sessions: Vec<WorldSession>,
    pub groups: Vec<CopyGroup>,
    pub live: Option<crate::live::Live>,
    pub now: NaiveDateTime,
    pub now_utc: DateTime<Utc>,
    pub toggles: HashMap<String, bool>,
    pub release: HashMap<String, ReleaseDateEntry>,
    pub store_details: HashMap<String, StoreDetails>,
    pub game_tags: HashMap<String, crate::game_tags::GamesDbTags>,
    /// Each game's first measured snapshot listing.
    pub first_listings: HashMap<String, FirstListing>,
    pub last_reads: HashMap<String, LastRead>,
    /// The games Needs-you has open questions about.
    pub pending_placements: HashSet<String>,
    /// Live sessions the person removed: the store still counted their hours, so the store-hours check counts them like recorded play.
    pub removed_play: Vec<WorldSession>,
    /// Minutes the person answered "Not played" to in Needs-you, by game: the store counted them, Moth must not offer to add them.
    pub left_out_minutes: HashMap<String, f64>,
    /// Games a phone app on this device is paired with.
    pub phone_paired: HashSet<String>,
    /// Finish-by dates that followed a release to a new day and have not been seen yet.
    pub date_moved: Vec<crate::finish_release::DateMoved>,
    /// DLC of owned games with a release date, for the card's "Before a release" choice.
    pub dlc_releases: Vec<crate::finish_release::DlcRelease>,
    /// The last read of Game Pass's "Leaving soon" lists, for the card's "Leaves Game Pass on …" note.
    pub game_pass_leaving: Option<crate::game_pass::LeavingList>,
    /// Why the last run couldn't read HowLongToBeat, while that holds.
    pub hltb_problem: Option<crate::hltb_problem::Problem>,
    pub lang: crate::i18n::Lang,
    /// This device's idle stop in minutes; `None` where nothing stops a session on idleness (a phone).
    pub idle_minutes: Option<u32>,
}

/// Everything loaded once per view build. Groups are games across stores.
pub struct WorldData {
    pub prefs: Prefs,
    pub cards: Vec<GameCard>,
    pub sessions: Vec<WorldSession>,
    pub groups: Vec<CopyGroup>,
    pub live: Option<crate::live::Live>,
    pub now: NaiveDateTime,
    pub now_utc: DateTime<Utc>,
    pub toggles: HashMap<String, bool>,
    pub release: HashMap<String, ReleaseDateEntry>,
    pub store_details: HashMap<String, StoreDetails>,
    pub game_tags: HashMap<String, crate::game_tags::GamesDbTags>,
    /// Each game's first measured snapshot listing.
    pub first_listings: HashMap<String, FirstListing>,
    pub last_reads: HashMap<String, LastRead>,
    /// The games Needs-you has open questions about.
    pub pending_placements: HashSet<String>,
    pub removed_play: Vec<WorldSession>,
    pub left_out_minutes: HashMap<String, f64>,
    pub phone_paired: HashSet<String>,
    pub date_moved: Vec<crate::finish_release::DateMoved>,
    pub dlc_releases: Vec<crate::finish_release::DlcRelease>,
    pub game_pass_leaving: Option<crate::game_pass::LeavingList>,
    pub hltb_problem: Option<crate::hltb_problem::Problem>,
    lang: crate::i18n::Lang,
    idle_minutes: Option<u32>,
    card_index: HashMap<String, usize>,
    group_index: HashMap<String, usize>,
    session_index: HashMap<String, Vec<usize>>,
}

impl WorldData {
    pub fn lang(&self) -> crate::i18n::Lang {
        self.lang
    }

    pub fn new(p: WorldParts) -> WorldData {
        let card_index = p.cards.iter().enumerate().map(|(i, c)| (c.appid.clone(), i)).collect();
        let group_index = p.groups.iter().enumerate().flat_map(|(i, g)| g.members.iter().map(move |m| (m.clone(), i))).collect();
        let mut session_index: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, s) in p.sessions.iter().enumerate() {
            session_index.entry(s.appid.clone()).or_default().push(i);
        }
        WorldData {
            prefs: p.prefs,
            cards: p.cards,
            sessions: p.sessions,
            groups: p.groups,
            live: p.live,
            now: p.now,
            now_utc: p.now_utc,
            toggles: p.toggles,
            release: p.release,
            store_details: p.store_details,
            game_tags: p.game_tags,
            first_listings: p.first_listings,
            last_reads: p.last_reads,
            pending_placements: p.pending_placements,
            removed_play: p.removed_play,
            left_out_minutes: p.left_out_minutes,
            phone_paired: p.phone_paired,
            date_moved: p.date_moved,
            dlc_releases: p.dlc_releases,
            game_pass_leaving: p.game_pass_leaving,
            hltb_problem: p.hltb_problem,
            lang: p.lang,
            idle_minutes: p.idle_minutes,
            card_index,
            group_index,
            session_index,
        }
    }

    /// Positions in `sessions` of these copies' sessions, in the order `sessions` holds them.
    pub fn session_positions(&self, ids: &[String]) -> Vec<usize> {
        let mut at: Vec<usize> = ids.iter().filter_map(|id| self.session_index.get(id)).flatten().copied().collect();
        if ids.len() > 1 {
            at.sort_unstable();
        }
        at
    }

    pub fn sessions_of<'a>(&'a self, ids: &'a [String]) -> impl Iterator<Item = &'a WorldSession> {
        self.session_positions(ids).into_iter().map(|i| &self.sessions[i])
    }

    pub fn today(&self) -> NaiveDate {
        self.now.date()
    }

    pub fn card(&self, appid: &str) -> Option<&GameCard> {
        self.card_index.get(appid).map(|&i| &self.cards[i])
    }

    /// False for a soundtrack, DLC or tool the Library keeps out of its games (and out of Year).
    /// Decided for the whole group: it is left out only when every copy is a not-game.
    pub fn counts_as_game(&self, appid: &str) -> bool {
        match self.group_of(appid) {
            Some(g) => group_counts(g.members.iter().filter_map(|m| self.card(m))),
            None => self.card(appid).is_none_or(|c| !c.not_game),
        }
    }

    pub fn group_of(&self, appid: &str) -> Option<&CopyGroup> {
        self.group_index.get(appid).map(|&i| &self.groups[i])
    }

    /// The game's copies, first copy first; just `appid` for an id nothing knows.
    pub fn members(&self, appid: &str) -> Vec<String> {
        self.group_of(appid).map_or_else(|| vec![appid.to_string()], |g| g.members.clone())
    }

    fn setting(&self, key: &str) -> bool {
        self.toggles.get(key).copied().unwrap_or(false)
    }
}

/// A game's copies as a group count as a game unless every one is a not-game.
pub fn group_counts<'a>(cards: impl IntoIterator<Item = &'a GameCard>) -> bool {
    crate::game_kind::group_has_visible_copy(cards.into_iter().map(|c| c.not_game))
}

pub fn build_groups(cards: &[GameCard], identities: &HashMap<String, String>) -> Vec<CopyGroup> {
    let (wish, owned): (Vec<&GameCard>, Vec<&GameCard>) = cards.iter().partition(|c| c.ownership == "wishlist");
    let copies: Vec<CopyIn> = owned.iter().map(|c| CopyIn { appid: c.appid.clone(), name: c.name.clone(), identity: identities.contains_key(&c.appid).then(|| crate::same_game::identity_root(identities, &c.appid).unwrap_or_else(|| c.appid.clone())) }).collect();
    let mut groups = group_copies(&copies);
    groups.extend(wish.iter().map(|c| CopyGroup { primary: c.appid.clone(), members: vec![c.appid.clone()] }));
    groups
}

/// One game: its copies' cards with the first copy first.
pub struct Game<'a> {
    members: Vec<&'a GameCard>,
    ids: Vec<String>,
    status: Status,
    hidden: bool,
    /// Every copy is a not-game (a soundtrack, DLC, tool...).
    pub not_game: bool,
    kind_label: Option<String>,
    played: f64,
    estimate: Option<Estimate>,
    days_quiet: Option<i64>,
    hours_14: f64,
    live: bool,
}

impl Game<'_> {
    fn primary(&self) -> &GameCard {
        self.members[0]
    }
}

/// The copy whose lengths a game shows: the first that has a main time, else the first.
fn timed<'a>(members: &[&'a GameCard]) -> &'a GameCard {
    members.iter().copied().find(|c| c.hltb_main.is_some()).unwrap_or(members[0])
}

/// Set aside holds for a game until any of its copies has a session after the newest set-aside date.
pub fn group_set_aside(members: &[&GameCard]) -> bool {
    let since = members.iter().filter_map(|c| c.set_aside_since.as_deref().and_then(crate::dateutil::try_parse_date)).max();
    let last = members.iter().filter_map(|c| c.last_played.as_deref().and_then(crate::dateutil::try_parse_date)).max();
    since.is_some_and(|since| last.is_none_or(|lp| lp <= since))
}

fn group_status(members: &[&GameCard], played: f64) -> Status {
    derive(StatusFlags {
        wishlist: members[0].ownership == "wishlist",
        dropped: members.iter().any(|c| c.dropped),
        finished: members.iter().any(|c| c.completed_at.is_some()),
        endless: members.iter().any(|c| c.endless),
        set_aside: group_set_aside(members),
        started: crate::planner::is_started(played),
    })
}

fn group_estimate(members: &[&GameCard], status: Status, played: f64) -> Option<Estimate> {
    let p = timed(members);
    let lengths = crate::estimate::EstimateGame { hltb_main: p.hltb_main, hltb_extra: p.hltb_extra, hltb_completionist: p.hltb_completionist, length: Default::default() }.counting(members[0].length_choice, p.time_source);
    let estimate = match status {
        Status::Endless => None,
        Status::Wishlist => predict_wishlist(&lengths, 0.0),
        _ => pred_for(&lengths, played),
    };
    crate::estimate::with_source(estimate, p.time_source)
}

pub fn merged_progress(members: &[&GameCard]) -> (f64, Option<Estimate>) {
    let played = crate::game_rows::group_played_hours(members);
    (played, group_estimate(members, group_status(members, played), played))
}

pub fn lengths_of(members: &[&GameCard]) -> [Option<f64>; 3] {
    let p = timed(members);
    [p.hltb_main, p.hltb_extra, p.hltb_completionist]
}

pub fn goal_lengths(members: &[&GameCard]) -> [Option<f64>; 3] {
    let [main, extra, full] = lengths_of(members);
    let fetched = |band: usize| timed(members).goal_bands[band].or_else(|| members.iter().find_map(|c| c.goal_bands[band]));
    let longer = |band: usize, than: Option<f64>| fetched(band).filter(|h| than.is_none_or(|t| *h > t));
    let extra = extra.or_else(|| longer(0, main));
    [main, extra, full.or_else(|| longer(1, extra.or(main)))]
}

pub fn days_quiet(members: &[&GameCard], today: NaiveDate) -> Option<i64> {
    members.iter().filter_map(|c| c.last_played.as_deref()).map(|d| (today - crate::dateutil::parse_date(d)).num_days()).min()
}

fn recent_hours(w: &WorldData, ids: &[String], today: NaiveDate) -> f64 {
    w.sessions_of(ids).filter(|s| (today - s.day).num_days() < RECENT_DAYS).map(|s| s.minutes / 60.0).sum()
}

pub fn build_games<'a>(w: &'a WorldData) -> Vec<Game<'a>> {
    let today = w.today();
    let live_id = w.live.as_ref().map(|l| l.appid.as_str());
    let mut games: Vec<Game<'a>> = w
        .groups
        .iter()
        .filter_map(|g| {
            let members: Vec<&GameCard> = g.members.iter().filter_map(|m| w.card(m)).collect();
            if members.is_empty() {
                return None;
            }
            let played: f64 = crate::game_rows::group_played_hours(&members);
            let status = group_status(&members, played);
            let days_quiet = days_quiet(&members, today);
            Some(Game {
                hidden: members.iter().any(|c| c.hidden),
                not_game: !group_counts(members.iter().copied()),
                kind_label: Some(members[0].kind_label.clone()).filter(|l| !l.is_empty()),
                estimate: group_estimate(&members, status, played),
                hours_14: recent_hours(w, &g.members, today),
                live: live_id.is_some_and(|l| g.members.iter().any(|m| m == l)),
                ids: g.members.clone(),
                members,
                status,
                played,
                days_quiet,
            })
        })
        .collect();
    games.sort_by(|a, b| a.ids[0].cmp(&b.ids[0]));
    games
}

/// Up next as groups, in order, without games that can't be shown there: wishlist games are not owned, so they are never in the queue.
fn shown_queue(w: &WorldData) -> Vec<usize> {
    queued_games(&w.prefs.selected, &w.groups, &w.cards).into_iter().map(|(g, _)| g).collect()
}

pub fn queued_games(selected: &[String], groups: &[CopyGroup], cards: &[GameCard]) -> Vec<(usize, String)> {
    let by_id: HashMap<&str, &GameCard> = cards.iter().map(|c| (c.appid.as_str(), c)).collect();
    let group_of: HashMap<&str, usize> = groups.iter().enumerate().flat_map(|(i, g)| g.members.iter().map(move |m| (m.as_str(), i))).collect();
    let mut seen = HashSet::new();
    selected
        .iter()
        .filter_map(|a| group_of.get(a.as_str()).map(|&g| (g, a.clone())))
        .filter(|(g, _)| seen.insert(*g))
        .filter(|(g, _)| {
            let members: Vec<&GameCard> = groups[*g].members.iter().filter_map(|m| by_id.get(m.as_str()).copied()).collect();
            !members.is_empty() && group_counts(members.iter().copied()) && !members.iter().any(|c| c.hidden || c.completed_at.is_some() || c.dropped || c.ownership == "wishlist") && !group_set_aside(&members)
        })
        .collect()
}

fn up_next_of(queue: &[usize], group: usize) -> Option<usize> {
    queue.iter().position(|g| *g == group)
}

fn session_device(s: &WorldSession) -> String {
    s.device.clone().unwrap_or_else(|| store_default_device(store_of(&s.appid)).to_string())
}

fn devices_by_hours(w: &WorldData, ids: &[String]) -> Vec<String> {
    let mut by: BTreeMap<String, f64> = BTreeMap::new();
    for s in w.sessions_of(ids) {
        *by.entry(session_device(s)).or_default() += s.minutes;
    }
    let mut v: Vec<(String, f64)> = by.into_iter().collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.into_iter().map(|(d, _)| d).collect()
}

fn release_of(w: &WorldData, appid: &str) -> (Option<NaiveDate>, Option<String>) {
    let Some(e) = w.release.get(appid) else { return (None, None) };
    match crate::planner::parse_steam_release_date(&e.date) {
        Some(d) => (Some(d), None),
        None => (None, Some(e.date.clone()).filter(|t| !t.is_empty())),
    }
}

fn shelves_of(w: &WorldData, ids: &[String]) -> Vec<String> {
    w.prefs.shelves.iter().filter(|s| ids.iter().any(|m| w.prefs.tags.get(m).is_some_and(|t| t.contains(s)))).cloned().collect()
}

fn stores_of(ids: &[String]) -> Vec<String> {
    let mut stores: Vec<String> = vec![];
    for id in ids {
        let s = store_of(id).to_string();
        if !stores.contains(&s) {
            stores.push(s);
        }
    }
    stores
}

/// A game's store segments plus Google Play when any of its copies has a phone app linked to it.
fn library_stores_of(w: &WorldData, ids: &[String]) -> Vec<String> {
    let mut stores = stores_of(ids);
    if ids.iter().any(|id| w.phone_paired.contains(id)) && !stores.iter().any(|s| s == crate::stores::GOOGLE_PLAY) {
        stores.push(crate::stores::GOOGLE_PLAY.to_string());
    }
    stores
}

/// The toast for adding a game to Up next: plain, or with the gentle note when the scan has found
/// installs and none of this game's copies is one of them.
pub fn up_next_toast(w: &WorldData, appid: &str, name: &str) -> String {
    let installs_known = w.cards.iter().any(|c| c.installed);
    let installed = w.members(appid).iter().filter_map(|m| w.card(m)).any(|c| c.installed);
    if !installs_known || installed {
        return crate::toasts::up_next_set(w.lang(), name, true);
    }
    crate::toasts::up_next_not_installed(w.lang(), name, store_of(appid))
}

/// Where a game is installed: the first copy the scan found, with the store's display name.
fn install_of(g: &Game) -> Option<(String, Option<String>, String)> {
    let card = g.members.iter().find(|c| c.installed)?;
    let id = card.installed_source.as_deref().unwrap_or_default();
    let label = Source::from_id(id).map_or_else(|| id.to_string(), |s| s.label().to_string());
    Some((label, card.installed_folder.clone(), store_of(&card.appid).to_string()))
}

/// A game's genres, features and platforms across its copies: Steam's own genres, categories and
/// platforms, then what the GamesDB says, folded into the filter's labels.
fn tags_of(w: &WorldData, g: &Game) -> (Vec<String>, Vec<String>, Vec<String>) {
    let details: Vec<&crate::game_rows::StoreDetails> = g.ids.iter().filter_map(|id| w.store_details.get(id)).collect();
    let tags: Vec<&crate::game_tags::GamesDbTags> = g.ids.iter().filter_map(|id| w.game_tags.get(id)).collect();
    let categories: Vec<u32> = details.iter().flat_map(|d| d.categories.iter().copied()).collect();
    let modes: Vec<String> = tags.iter().flat_map(|t| t.modes.iter().cloned()).collect();
    let mut platforms: Vec<String> = details.iter().flat_map(|d| d.platforms.iter().cloned()).collect();
    platforms.extend(tags.iter().flat_map(|t| crate::game_tags::os_platform_keys(&t.os)));
    let steam_genres = g.members.iter().flat_map(|c| c.genres.iter());
    let words: Vec<&String> = steam_genres.chain(tags.iter().flat_map(|t| t.genres.iter().chain(t.themes.iter()))).collect();
    let genres = crate::game_tags::genres(words);
    (genres, crate::store_details::with_modes(&categories, &modes), crate::store_details::platforms(&platforms))
}

fn phone_play_of(w: &WorldData, g: &Game) -> bool {
    g.ids.iter().any(|id| w.phone_paired.contains(id) || store_default_device(store_of(id)) == "Phone") || w.sessions_of(&g.ids).any(|s| session_device(s) == "Phone")
}

fn library_game(w: &WorldData, queue: &[usize], g: &Game, group: usize) -> LibraryGame {
    let (genres, features, platforms) = tags_of(w, g);
    let p = g.primary();
    let (release_date, release_text) = release_of(w, &p.appid);
    let open = w.live.as_ref().filter(|l| g.ids.contains(&l.appid)).map_or(0.0, |l| l.played_secs(w.now_utc) / 3600.0);
    let played = g.played + open;
    let estimate = if open > 0.0 { group_estimate(&g.members, g.status, played) } else { g.estimate.clone() };
    LibraryGame {
        family_shared: g.members.iter().all(|c| c.family_shared),
        appid: p.appid.clone(),
        name: p.name.clone(),
        status_set: Some(g.status),
        hidden: g.hidden,
        not_game: g.not_game,
        kind_label: g.kind_label.clone(),
        played_hours: played,
        estimate,
        hltb_main: timed(&g.members).hltb_main,
        days_quiet: g.days_quiet,
        hours_last_14_days: g.hours_14,
        up_next: up_next_of(queue, group),
        stores: library_stores_of(w, &g.ids),
        copies: g.ids.len(),
        genres,
        features,
        platforms,
        shelves: shelves_of(w, &g.ids),
        developer: None,
        live: g.live,
        devices: devices_by_hours(w, &g.ids),
        release_date,
        release_text,
        match_pct: p.wishlist_match_pct,
        installed: g.members.iter().any(|c| c.installed),
        installed_source: install_of(g).map(|(source, _, _)| source),
        phone_play: phone_play_of(w, g),
    }
}

pub fn library_view(w: &WorldData) -> LibraryView {
    let games = build_games(w);
    let queue = shown_queue(w);
    let group_of: HashMap<&str, usize> = w.groups.iter().enumerate().map(|(i, g)| (g.primary.as_str(), i)).collect();
    let input = LibraryInput {
        today: w.today(),
        games: games.iter().map(|g| library_game(w, &queue, g, group_of[g.primary().appid.as_str()])).collect(),
        shelves: w.prefs.shelves.clone(),
    };
    library_view::build(w.lang(), &input)
}

pub fn library_shelves(w: &WorldData) -> LibraryShelves {
    library_shelves::shelves(w.lang(), &library_view(w).tiles, &w.prefs.shelves)
}

fn card_sessions(w: &WorldData, ids: &[String]) -> Vec<CardSession> {
    w.sessions_of(ids).map(|s| CardSession { id: s.id, day: s.day, clock: format!("{:02}:{:02}", s.hour, s.minute), minutes: s.minutes, device: session_device(s), kind: s.kind, edited: s.edited, recovered: s.recovered, clock_off: s.clock_off.clone() }).collect()
}

pub fn achievement_points(v: &Value) -> Vec<(NaiveDate, i64)> {
    v.get("history")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|p| Some((NaiveDate::parse_from_str(p.get("at")?.as_str()?, "%Y-%m-%d").ok()?, p.get("unlocked")?.as_i64()?))).collect())
        .unwrap_or_default()
}

/// The last day the unlocked count went up (or the first sighting, if it never changed).
pub fn last_unlocked(points: &[(NaiveDate, i64)]) -> Option<NaiveDate> {
    let mut last = None;
    let mut prev = 0;
    for &(at, n) in points {
        if n > prev {
            last = Some(at);
        }
        prev = n;
    }
    last
}

/// The per-achievement list a sync stored (with global percentages when fetched); empty for count-only entries.
pub fn achievement_list(v: &serde_json::Value) -> Vec<crate::achievements::Achievement> {
    crate::achievements::from_stored(&crate::achievements::parse_list(v))
}

fn card_achievements(g: &Game) -> Option<CardAchievements> {
    let (c, v) = g.members.iter().find_map(|c| c.achievements.as_ref().map(|v| (*c, v)))?;
    let total = v.get("total")?.as_i64()?.max(0) as usize;
    let unlocked = v.get("unlocked")?.as_i64()?.max(0) as usize;
    Some(CardAchievements { total, unlocked, last_unlocked: last_unlocked(&achievement_points(v)), list: achievement_list(v), source: store_of(&c.appid).to_string() })
}

fn play_spans_last_read(w: &WorldData, c: &GameCard) -> bool {
    if w.live.as_ref().is_some_and(|l| l.appid == c.appid) {
        return true;
    }
    let Some(LastRead { at: Some(read), .. }) = w.last_reads.get(&c.appid) else { return false };
    w.sessions_of(std::slice::from_ref(&c.appid)).any(|s| {
        s.day.and_hms_opt(s.hour, s.minute, 0).is_some_and(|start| start <= *read && start + chrono::Duration::seconds((s.minutes.max(0.0) * 60.0) as i64) > *read)
    })
}

fn store_hours_rows(w: &WorldData, g: &Game) -> Vec<StoreHours> {
    let Some(earliest) = w.first_listings.values().map(|l| l.day).min() else { return vec![] };
    g.members
        .iter()
        .filter(|c| crate::recon::is_checked(&c.appid, c.store_minutes) && !play_spans_last_read(w, c))
        .map(|c| {
            let first = w.first_listings.get(&c.appid);
            let base = first.map_or(0, |l| l.minutes);
            let ended_after = |s: &WorldSession, from: NaiveDateTime| s.day.and_hms_opt(s.hour, s.minute, 0).is_some_and(|start| start + chrono::Duration::seconds((s.minutes.max(0.0) * 60.0) as i64) > from);
            let counts = |s: &WorldSession| match first {
                None => s.day >= earliest,
                Some(FirstListing { day, at: None, .. }) => s.day >= *day,
                Some(FirstListing { minutes: 0, at: Some(read), .. }) => ended_after(s, *read - chrono::Duration::days(crate::planner::ZERO_READING_LAG_DAYS)),
                Some(FirstListing { day, at: Some(read), .. }) => s.day > *day || (s.day == *day && ended_after(s, *read)),
            };
            let last = w.last_reads.get(&c.appid);
            let counts = |s: &WorldSession| {
                counts(s)
                    && match last {
                        None => true,
                        Some(LastRead { at: Some(read), .. }) => s.day.and_hms_opt(s.hour, s.minute, 0).is_some_and(|start| start <= *read),
                        Some(LastRead { day, .. }) => s.day <= *day,
                    }
            };
            let kept: f64 = w.sessions_of(std::slice::from_ref(&c.appid)).filter(|s| counts(s) && !crate::devices::is_phone_play(s.device.as_deref(), s.kind == SessionKind::Logged)).map(|s| s.minutes).sum();
            let removed: f64 = w.removed_play.iter().filter(|s| s.appid == c.appid && counts(s)).map(|s| s.minutes).sum();
            let recorded = kept + removed.min((c.store_minutes as f64 - base as f64 - kept).max(0.0));
            let moth = base as f64 + recorded + w.left_out_minutes.get(&c.appid).copied().unwrap_or(0.0);
            StoreHours {
                appid: c.appid.clone(),
                store: store_of(&c.appid).to_string(),
                store_hours: c.store_minutes as f64 / 60.0,
                moth_hours: moth / 60.0,
                ignored_store_hours: w.prefs.recon_ignored.get(&crate::recon::ignore_key(&c.appid, store_of(&c.appid))).map(|m| *m as f64 / 60.0),
                ignored_excess_hours: w.prefs.recon_ignored.get(&crate::recon::excess_ignore_key(&c.appid, store_of(&c.appid))).map(|m| *m as f64 / 60.0),
                held: w.pending_placements.contains(&c.appid),
            }
        })
        .collect()
}

pub fn store_mismatches(w: &WorldData, g_ids: &[String]) -> Vec<Mismatch> {
    if !w.setting("check_store_hours") {
        return vec![];
    }
    let games = build_games(w);
    let Some(g) = games.iter().find(|g| g.ids == g_ids) else { return vec![] };
    mismatches(&store_hours_rows(w, g))
}

fn plan_for(w: &WorldData, games: &[Game]) -> crate::plan::Plan {
    let by_primary: HashMap<usize, &Game> = games.iter().filter_map(|g| w.group_index.get(&g.ids[0]).map(|i| (*i, g))).collect();
    let live_group = w.live.as_ref().and_then(|l| w.group_index.get(&l.appid).copied());
    let live_h = w.live.as_ref().map_or(0.0, |l| l.played_secs(w.now_utc) / 3600.0);
    let order: Vec<usize> = live_group.into_iter().chain(shown_queue(w)).fold(vec![], |mut acc, g| {
        if !acc.contains(&g) {
            acc.push(g);
        }
        acc
    });
    let today = w.today();
    let plan_games: Vec<PlanGame> = order
        .into_iter()
        .filter_map(|gi| by_primary.get(&gi).map(|g| (gi, *g)))
        .map(|(gi, g)| {
            let live = live_group == Some(gi);
            let played = g.played + if live { live_h } else { 0.0 };
            PlanGame {
                appid: g.ids[0].clone(),
                left_hours: g.estimate.as_ref().map(|e| f64::max(MIN_PLAN_LEFT_HOURS, e.total - played)),
                endless: g.status == Status::Endless,
                live,
                release_day: None,
                pinned_lane: crate::library_ops::pin_of(&w.prefs, &g.ids),
                due_day: crate::library_ops::due_of(&w.prefs, &g.ids).map(|d| (d - today).num_days() as f64),
            }
        })
        .collect();
    plan(&plan_games, w.prefs.plan_slots.clamp(1, MAX_PLAN_LANES) as usize, w.prefs.hours_per_week)
}

fn card_game(w: &WorldData, g: &Game, group: usize) -> CardGame {
    let p = g.primary();
    let ownership = w.prefs.ownership.get(&p.appid).cloned().unwrap_or_default();
    let leaves_on = match (ownership.as_str(), &w.game_pass_leaving) {
        ("game_pass", Some(list)) => crate::game_pass::leaves_on(&g.members.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), list, w.today()),
        _ => None,
    };
    CardGame {
        family_shared: g.members.iter().all(|c| c.family_shared),
        appid: p.appid.clone(),
        name: p.name.clone(),
        status: Some(g.status),
        played_hours: g.played,
        tracked_hours: g.members.iter().map(|c| c.played_hours - c.hour_fix).sum(),
        estimate: g.estimate.clone(),
        hltb: lengths_of(&g.members),
        goal_hltb: goal_lengths(&g.members),
        time_source: timed(&g.members).time_source,
        hltb_problem: w.hltb_problem,
        length_choice: p.length_choice,
        up_next: up_next_of(&shown_queue(w), group),
        days_quiet: g.days_quiet,
        hours_last_14_days: g.hours_14,
        release_alert: g.members.iter().any(|c| c.wishlist_alert),
        wishlist_origin: g.ids.iter().find_map(|m| w.prefs.wishlist_origin.get(m)).cloned(),
        pinned_lane: crate::library_ops::pin_of(&w.prefs, &g.ids),
        due: crate::library_ops::due_of(&w.prefs, &g.ids),
        ownership,
        leaves_on,
        kind: Some(card_kind(g)),
        finished_before_moth: g.members.iter().any(|c| c.finished_before_moth),
        hidden: g.hidden,
        install: install_of(g).map(|(source, folder, store)| CardInstall { source, store, folder }),
    }
}

/// Every copy of the library games whose upcoming DLC a goal picker offers (`finish_release::into_game`).
pub fn dlc_parents(w: &WorldData) -> HashSet<String> {
    dlc_parents_of(&build_games(w))
}

fn dlc_parents_of(games: &[Game]) -> HashSet<String> {
    games.iter().filter(|g| g.status != Status::Wishlist && crate::finish_release::into_game(g.status, g.played)).flat_map(|g| g.ids.iter().cloned()).collect()
}

/// The listed DLC a goal picker offers (`finish_release::offered_dlc`), the same `dlc_releases` for the card and the
/// upcoming-releases list: of an owned game, not itself in the library or on the wishlist. `own` are the card's game's
/// copies, whose DLC always stay, as does a DLC a goal already waits for.
pub fn offered_dlc(w: &WorldData, parents: &HashSet<String>, own: &[String]) -> Vec<crate::finish_release::DlcRelease> {
    let owned_parent = |p: &str| w.card(p).is_some_and(|c| c.ownership != "wishlist");
    let wished: HashSet<&str> = w.prefs.wishlist.iter().map(String::as_str).collect();
    let waited: HashSet<&str> = w.prefs.plan_due_release.values().map(String::as_str).collect();
    let listed = w.dlc_releases.iter().filter(|d| owned_parent(&d.parent_appid) && w.card(&d.appid).is_none() && !wished.contains(d.appid.as_str())).cloned().collect();
    let keep = |d: &crate::finish_release::DlcRelease| own.contains(&d.parent_appid) || waited.contains(d.appid.as_str());
    crate::finish_release::offered_dlc(listed, w.today(), &|p| parents.contains(p), &keep)
}

fn release_input(w: &WorldData, games: &[Game], g: &Game) -> ReleaseInput {
    let dlc = offered_dlc(w, &dlc_parents_of(games), &g.ids).into_iter().map(|d| ReleaseCandidate { appid: d.appid, name: d.name, day: d.day });
    let mut seen = HashSet::new();
    let wishlist = w
        .prefs
        .wishlist
        .iter()
        .map(|appid| ReleaseCandidate { appid: appid.clone(), name: w.card(appid).map_or_else(|| appid.clone(), |c| c.name.clone()), day: release_of(w, appid).0 })
        .chain(dlc)
        .filter(|c| seen.insert(c.appid.clone()))
        .collect();
    let linked = g.ids.iter().find_map(|m| w.prefs.plan_due_release.get(m)).cloned();
    let moved = w.date_moved.iter().find(|d| g.ids.contains(&d.appid)).map(|d| (d.from, d.to, d.source));
    ReleaseInput { wishlist, linked, moved }
}

fn card_kind(g: &Game) -> CardKind {
    CardKind {
        label: g.kind_label.clone().unwrap_or_else(|| "Game".to_string()),
        hidden: g.not_game,
        by_user: g.members.iter().any(|c| c.kind_by_user),
        includes: g.members.iter().flat_map(|c| c.kind_includes.iter().cloned()).collect(),
    }
}

/// The store that gave the rows the card shows: the first copy with a release date or genres.
fn details_source(w: &WorldData, g: &Game) -> Option<String> {
    g.members.iter().find(|c| w.release.contains_key(&c.appid) || !c.genres.is_empty()).map(|c| store_of(&c.appid).to_string())
}

fn card_details(w: &WorldData, g: &Game) -> CardDetails {
    let p = g.primary();
    let (release_date, release_text) = release_of(w, &p.appid);
    CardDetails {
        developer: None,
        release_date,
        release_text,
        genres: g.members.iter().flat_map(|c| c.genres.iter().cloned()).collect::<std::collections::BTreeSet<_>>().into_iter().collect(),
        critics: None,
        latest_update: None,
        from_hltb: timed(&g.members).hltb_main.is_some(),
        source: details_source(w, g),
    }
}

fn week_start(w: &WorldData) -> WeekStart {
    WeekStart::from_pref(&w.prefs.week_start)
}

/// Opens the card for any copy of a game.
pub fn card_view(w: &WorldData, appid: &str) -> Option<GameCardView> {
    let games = build_games(w);
    let group = *w.group_index.get(appid)?;
    let g = games.iter().find(|g| g.ids == w.groups[group].members)?;
    let live = w.live.as_ref().filter(|l| g.ids.contains(&l.appid)).map(|l| CardLive { paused: l.paused_at.is_some(), elapsed_hours: l.played_secs(w.now_utc) / 3600.0, copy: g.members.iter().position(|c| c.appid == l.appid) });
    let input = CardInput {
        lang: w.lang(),
        today: w.today(),
        week_start: week_start(w),
        game: card_game(w, g, group),
        copies: g.members.iter().map(|c| CardCopy { appid: c.appid.clone(), store: store_of(&c.appid).to_string(), hours: c.played_hours, ownership: w.prefs.ownership.get(&c.appid).cloned().unwrap_or_default() }).collect(),
        sessions: card_sessions(w, &g.ids),
        live,
        other_live: w.live.is_some() && live.is_none(),
        plan: plan_for(w, &games),
        store_check: if w.setting("check_store_hours") { mismatches(&store_hours_rows(w, g)) } else { vec![] },
        achievements: card_achievements(g),
        achievements_on: w.setting("sync_achievements"),
        release: release_input(w, &games, g),
        details: card_details(w, g),
        goal: card_goal(w, &g.ids),
        idle_minutes: w.idle_minutes,
    };
    Some(game_card::build(&input))
}

/// Loads up to `limit` newest sessions grouped by day for any copy of a game.
pub fn card_sessions_page(w: &WorldData, appid: &str, limit: usize) -> Option<game_card::SessionsPage> {
    let group = *w.group_index.get(appid)?;
    let ids = &w.groups[group].members;
    let sessions = card_sessions(w, ids);
    Some(game_card::sessions_page(w.lang(), w.today(), &sessions, limit))
}

/// Hours a week over the four weeks before today, all games.
fn recent_hours_per_week(w: &WorldData) -> f64 {
    let from = w.today() - chrono::Duration::days(27);
    w.sessions.iter().filter(|s| s.day >= from && s.day <= w.today()).map(|s| s.minutes / 60.0).sum::<f64>() / 4.0
}

fn card_goal(w: &WorldData, ids: &[String]) -> Option<game_card::CardGoal> {
    let goal = crate::goal::goal_of(&w.prefs, ids, w.today())?;
    let target = crate::library_ops::due_of(&w.prefs, ids);
    let waits_for_release = target.is_none() && crate::library_ops::held(&w.prefs.plan_due_release, ids).is_some();
    Some(game_card::CardGoal { goal, target, recent_per_week: recent_hours_per_week(w), waits_for_release })
}

pub fn swap_view(w: &WorldData) -> SwapView {
    let games = build_games(w);
    let live = w.live.as_ref().and_then(|l| w.card(&l.appid).map(|c| (l.appid.clone(), c.name.clone(), l.paused_at.is_some())));
    let candidates: Vec<SwapGame> = games
        .iter()
        .filter(|g| !g.hidden && !g.not_game && g.status != Status::Wishlist)
        .map(|g| SwapGame { appid: g.ids[0].clone(), name: g.primary().name.clone(), store: store_of(&g.ids[0]).to_string(), days_quiet: g.days_quiet })
        .collect();
    let current_group = w.live.as_ref().and_then(|l| w.group_of(&l.appid)).map(|g| g.primary.clone());
    let current = live.as_ref().map(|(a, n, p)| (current_group.as_deref().unwrap_or(a.as_str()), n.as_str(), *p));
    library_dialogs::swap_view(w.lang(), current, &candidates)
}

pub fn log_session_view(w: &WorldData) -> LogSessionView {
    let games = build_games(w);
    let mut stores = stores_of(&w.cards.iter().filter(|c| c.ownership != "wishlist" && !c.not_game).map(|c| c.appid.clone()).collect::<Vec<_>>());
    stores.sort();
    let last = games.iter().filter(|g| g.status != Status::Wishlist && !g.not_game).filter_map(|g| g.days_quiet.map(|d| (d, &g.ids[0]))).min().map(|(_, a)| a.clone());
    let live = w.live.as_ref().map(|l| w.group_of(&l.appid).map_or(l.appid.clone(), |g| g.primary.clone()));
    let primary = |appid: &str| w.group_of(appid).map_or(appid.to_string(), |g| g.primary.clone());
    let mut by_time: Vec<&WorldSession> = w.sessions.iter().collect();
    by_time.sort_by_key(|s| std::cmp::Reverse((s.day, s.hour, s.minute)));
    let mut recent: Vec<String> = Vec::new();
    for s in &by_time {
        let id = primary(&s.appid);
        if !recent.contains(&id) {
            recent.push(id);
        }
    }
    let mut device_counts: HashMap<String, HashMap<String, u32>> = HashMap::new();
    for s in &w.sessions {
        if let Some(d) = &s.device {
            *device_counts.entry(primary(&s.appid)).or_default().entry(d.clone()).or_default() += 1;
        }
    }
    let played_devices = device_counts
        .into_iter()
        .map(|(id, counts)| {
            let mut v: Vec<(String, u32)> = counts.into_iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            (id, v.into_iter().map(|(d, _)| d).collect())
        })
        .collect();
    let last_log = by_time.first().map(|s| LastLogIn { appid: primary(&s.appid), device: s.device.clone(), minutes: s.minutes.round() as u32, day: s.day, from: format!("{:02}:{:02}", s.hour, s.minute) });
    library_dialogs::log_session_view(w.lang(), &LogInput {
        today: w.today(),
        week_start: week_start(w),
        hour: w.now.hour(),
        minute: w.now.minute(),
        games: games.iter().filter(|g| g.status != Status::Wishlist && !g.not_game).map(|g| LogGame { appid: g.ids[0].clone(), name: g.primary().name.clone() }).collect(),
        default_appid: live.or(last),
        stores,
        recent,
        last_log,
        played_devices,
    })
}

pub fn add_game_view(w: &WorldData, query: &str) -> AddGameView {
    let games = build_games(w);
    let wish: Vec<AddCandidate> = games.iter().filter(|g| g.status == Status::Wishlist).map(|g| AddCandidate { appid: g.ids[0].clone(), name: g.primary().name.clone() }).collect();
    let names: Vec<String> = games.iter().filter(|g| g.status != Status::Wishlist).map(|g| g.primary().name.clone()).collect();
    library_dialogs::add_game_view(w.lang(), query, &wish, &names)
}
