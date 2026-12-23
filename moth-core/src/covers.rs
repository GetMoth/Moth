//! Which cover art the cache should fetch this run, and which of a game's files wins. Plain data
//! in, plain data out: file ages are measured by the caller (src-tauri/src/covers.rs), never read
//! here, and so is whether the person allows online lookups.
//!
//! Resolution order, highest first: a picture the person chose (`Custom`), art the account sync
//! saved (`Portrait`), the store's own cover (`Cover`: Steam or GOG), a SteamGridDB cover when the person added a key (`SteamGridDb`), a Lutris.net cover (`Lutris`),
//! a wide banner cropped to fit (`Wide`), the picture a store connector's own answer named
//! (`Connector`: PlayStation, Xbox, itch.io, Nintendo; see `connector_art`), a phone app's icon (`Icon`),
//! then the generated placeholder.

use crate::stores::{CoverSource, Store};

/// A cached cover older than this is fetched again, after the missing ones.
pub const REFRESH_AFTER_DAYS: u32 = 90;
/// A 404 or an unusable image is not tried again for this long.
pub const RETRY_MISS_AFTER_DAYS: u32 = 30;
const MAX_STEAM_ID_LEN: usize = 12;
const MAX_GOG_ID_LEN: usize = 16;

/// One kind of art file kept for a game, named `{key}_{suffix}.{ext}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtKind {
    Custom,
    Portrait,
    Cover,
    SteamGridDb,
    Lutris,
    Wide,
    /// The picture a store connector's own answer named (`connector_art`): the last real picture.
    Connector,
    /// An installed phone app's own launcher icon on a dark tile; the last resort, below every real picture.
    Icon,
}

impl ArtKind {
    /// Highest priority first.
    pub const BY_PRIORITY: [ArtKind; 8] = [ArtKind::Custom, ArtKind::Portrait, ArtKind::Cover, ArtKind::SteamGridDb, ArtKind::Lutris, ArtKind::Wide, ArtKind::Connector, ArtKind::Icon];

    pub fn suffix(self) -> &'static str {
        match self {
            ArtKind::Custom => "custom",
            ArtKind::Portrait => "portrait",
            ArtKind::Cover => "cover",
            ArtKind::SteamGridDb => "sgdb",
            ArtKind::Lutris => "lutris",
            ArtKind::Wide => "wide",
            ArtKind::Connector => "store",
            ArtKind::Icon => "icon",
        }
    }

    pub fn from_suffix(suffix: &str) -> Option<ArtKind> {
        ArtKind::BY_PRIORITY.into_iter().find(|k| k.suffix() == suffix)
    }

    /// Wide art is cropped to fit a tall tile.
    pub fn is_wide(self) -> bool {
        self == ArtKind::Wide
    }
}

/// The winning kind among those a game has.
pub fn resolve(present: &[ArtKind]) -> Option<ArtKind> {
    ArtKind::BY_PRIORITY.into_iter().find(|k| present.contains(k))
}

/// The store whose CDN can supply this game's cover with no account, and the id to ask it for.
/// Only sane-length digit ids qualify, because the id becomes part of a URL and a file name.
pub fn store_art_id(appid: &str) -> Option<(CoverSource, &str)> {
    let store = Store::of(appid);
    let source = store.facts().cover_source;
    let id = crate::stores::external_id(appid);
    let limit = match source {
        CoverSource::Steam => MAX_STEAM_ID_LEN,
        CoverSource::Gog => MAX_GOG_ID_LEN,
        CoverSource::AccountSync | CoverSource::None => return None,
    };
    (id.len() <= limit && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some((source, id))
}

pub fn is_cacheable_appid(appid: &str) -> bool {
    store_art_id(appid).is_some()
}

/// The file-name stem for an appid: `:` becomes `_`, and nothing but letters, digits, `_` and `-`
/// may remain, so a stem can never name a path. `None` for anything else.
pub fn sanitize_art_key(appid: &str) -> Option<String> {
    let key = appid.replace(':', "_");
    (!key.is_empty() && key.len() <= 80 && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')).then_some(key)
}

/// The 2x tall store cover, then the 1x cover and the wide header some old titles have instead.
pub fn steam_cover_urls(appid: &str) -> [String; 3] {
    let base = format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}");
    [format!("{base}/library_600x900_2x.jpg"), format!("{base}/library_600x900.jpg"), format!("{base}/header.jpg")]
}

/// What is on disk for one game, in whole days.
#[derive(Debug, Clone, PartialEq)]
pub struct CoverState {
    pub appid: String,
    pub name: String,
    pub playtime_minutes: i64,
    /// Higher fills first among missing covers (2 = Tonight/queued/pinned, 1 = installed, 0 = rest).
    pub priority: u8,
    /// A chosen or account-synced picture exists: it wins, and nothing else is fetched.
    pub has_own_cover: bool,
    /// Age of the store cover on disk.
    pub cached_age_days: Option<u32>,
    /// Age of the last failed store attempt, if any.
    pub miss_age_days: Option<u32>,
    pub lutris_age_days: Option<u32>,
    pub lutris_miss_age_days: Option<u32>,
    pub sgdb_age_days: Option<u32>,
    pub sgdb_miss_age_days: Option<u32>,
    /// A wide banner is on disk.
    pub has_wide: bool,
    /// A store connector named a picture for this game (`connector_art`).
    pub has_connector_url: bool,
    pub connector_age_days: Option<u32>,
    pub connector_miss_age_days: Option<u32>,
}

/// What one run does, in order: store covers first, then SteamGridDB (only with the person's key), then
/// Lutris.net lookups, then the pictures store connectors named for games still without one.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Plan {
    pub store: Vec<String>,
    pub sgdb: Vec<String>,
    pub lutris: Vec<String>,
    pub connector: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_store: usize,
    pub max_lutris: usize,
    /// How many SteamGridDB lookups a run may make; 0 when the person has no key or has it switched off.
    pub max_sgdb: usize,
    /// The person allows asking Lutris.net and SteamGridDB by game name (the `art_lookup` switch).
    pub lookup: bool,
    /// The SteamGridDB phase of this run has ended (finished, stopped or gave up), so Lutris no longer waits for it.
    pub sgdb_done: bool,
    /// The SteamGridDB and Lutris phases of this run have ended, so a connector's picture no longer waits for them.
    pub names_done: bool,
}

fn recent(age: Option<u32>) -> bool {
    age.is_some_and(|d| d < RETRY_MISS_AFTER_DAYS)
}

fn most_played_first(a: &CoverState, b: &CoverState) -> std::cmp::Ordering {
    b.priority.cmp(&a.priority).then_with(|| b.playtime_minutes.cmp(&a.playtime_minutes)).then_with(|| a.appid.cmp(&b.appid))
}

/// Store covers: games with none first (most played first), then covers past their refresh age.
fn store_jobs(states: &[CoverState], max: usize) -> Vec<String> {
    let (mut missing, mut stale) = (Vec::new(), Vec::new());
    for s in states.iter().filter(|s| is_cacheable_appid(&s.appid) && !s.has_own_cover && !recent(s.miss_age_days)) {
        match s.cached_age_days {
            None => missing.push(s),
            Some(age) if age >= REFRESH_AFTER_DAYS => stale.push(s),
            Some(_) => {}
        }
    }
    missing.sort_by(|a, b| most_played_first(a, b));
    stale.sort_by(|a, b| b.cached_age_days.cmp(&a.cached_age_days).then_with(|| a.appid.cmp(&b.appid)));
    missing.into_iter().chain(stale).take(max).map(|s| s.appid.clone()).collect()
}

/// A game is asked about by name (SteamGridDB, then Lutris.net) only when nothing better is on its way:
/// no chosen or synced picture, no store cover, and the store has no keyless source or already failed recently.
fn nameable(s: &CoverState) -> bool {
    let store_settled = !is_cacheable_appid(&s.appid) || recent(s.miss_age_days);
    store_settled && !s.has_own_cover && s.cached_age_days.is_none() && s.name.trim().chars().filter(|c| c.is_alphanumeric()).count() >= 2
}

fn sgdb_settled(s: &CoverState) -> bool {
    s.sgdb_age_days.is_some() || recent(s.sgdb_miss_age_days)
}

fn wants_sgdb(s: &CoverState) -> bool {
    nameable(s) && !sgdb_settled(s)
}

/// Lutris waits for SteamGridDB when that is on, so the better-ordered source gets the first try, until
/// that phase has ended for this run. A game SteamGridDB already covers is never asked.
fn wants_lutris(s: &CoverState, sgdb_on: bool, sgdb_done: bool) -> bool {
    let asked_recently = s.lutris_age_days.is_some() || recent(s.lutris_miss_age_days);
    nameable(s) && !asked_recently && s.sgdb_age_days.is_none() && (!sgdb_on || sgdb_done || sgdb_settled(s))
}

fn most_played(mut picked: Vec<&CoverState>, max: usize) -> Vec<String> {
    picked.sort_by(|a, b| most_played_first(a, b));
    picked.into_iter().take(max).map(|s| s.appid.clone()).collect()
}

/// The connector's picture is the last real one: asked for only when the game has no picture at all
/// and none is on its way from the store, and once (a miss waits `RETRY_MISS_AFTER_DAYS`). It sends no
/// game name, only fetches the address the store gave, so the `art_lookup` switch does not govern it.
/// While name lookups are on, it waits for Lutris.net to have been asked this run (`names_done`) or
/// recently.
fn wants_connector(s: &CoverState, limits: Limits) -> bool {
    let store_settled = !is_cacheable_appid(&s.appid) || recent(s.miss_age_days);
    let names_settled = !limits.lookup || limits.names_done || !nameable(s) || recent(s.lutris_miss_age_days);
    let has_picture = s.has_own_cover || s.cached_age_days.is_some() || s.sgdb_age_days.is_some() || s.lutris_age_days.is_some() || s.has_wide;
    s.has_connector_url && store_settled && names_settled && !has_picture && s.connector_age_days.is_none() && !recent(s.connector_miss_age_days)
}

pub fn plan(states: &[CoverState], limits: Limits) -> Plan {
    let sgdb_on = limits.lookup && limits.max_sgdb > 0;
    let sgdb = if sgdb_on { most_played(states.iter().filter(|s| wants_sgdb(s)).collect(), limits.max_sgdb) } else { Vec::new() };
    let lutris = if limits.lookup { most_played(states.iter().filter(|s| wants_lutris(s, sgdb_on, limits.sgdb_done)).collect(), limits.max_lutris) } else { Vec::new() };
    let connector = most_played(states.iter().filter(|s| wants_connector(s, limits)).collect(), limits.max_store);
    Plan { store: store_jobs(states, limits.max_store), sgdb, lutris, connector }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(appid: &str, play: i64) -> CoverState {
        CoverState {
            appid: appid.into(),
            name: format!("Game {appid}"),
            playtime_minutes: play,
            priority: 0,
            has_own_cover: false,
            cached_age_days: None,
            miss_age_days: None,
            lutris_age_days: None,
            lutris_miss_age_days: None,
            sgdb_age_days: None,
            sgdb_miss_age_days: None,
            has_wide: false,
            has_connector_url: false,
            connector_age_days: None,
            connector_miss_age_days: None,
        }
    }

    const LIMITS: Limits = Limits { max_store: 10, max_lutris: 10, max_sgdb: 0, lookup: true, sgdb_done: false, names_done: false };
    const WITH_SGDB: Limits = Limits { max_sgdb: 10, ..LIMITS };

    fn store(states: &[CoverState], max: usize) -> Vec<String> {
        plan(states, Limits { max_store: max, ..LIMITS }).store
    }

    #[test]
    fn higher_priority_games_fill_before_more_played_background_games() {
        let mut pinned = st("100", 5);
        pinned.priority = 2;
        let mut installed = st("200", 10);
        installed.priority = 1;
        let backlog = st("300", 5000);
        assert_eq!(store(&[backlog, installed, pinned], 10), vec!["100", "200", "300"]);
    }

    #[test]
    fn steam_and_gog_ids_are_cacheable_and_nothing_else() {
        assert_eq!(store_art_id("1145360"), Some((CoverSource::Steam, "1145360")));
        assert_eq!(store_art_id("gog:1207658924"), Some((CoverSource::Gog, "1207658924")));
        for bad in ["", "gog:", "gog:1a", "gog:../1", "epic:x", "local:y", "itch:5", "xbox:1", "12a", "../1", "1234567890123", "gog:12345678901234567"] {
            assert!(!is_cacheable_appid(bad), "{bad}");
        }
    }

    #[test]
    fn art_keys_cannot_name_a_path() {
        assert_eq!(sanitize_art_key("gog:12").as_deref(), Some("gog_12"));
        assert_eq!(sanitize_art_key("local:zenless-zone-zero").as_deref(), Some("local_zenless-zone-zero"));
        for bad in ["", "../etc", "a/b", "a\\b", "a b", "é", "a.b", &"x".repeat(81)] {
            assert_eq!(sanitize_art_key(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_highest_priority_kind_wins() {
        use ArtKind::*;
        assert_eq!(resolve(&[Wide, Lutris, Cover, Portrait, Custom]), Some(Custom));
        assert_eq!(resolve(&[Wide, Lutris, Cover, Portrait]), Some(Portrait));
        assert_eq!(resolve(&[Wide, Lutris, Cover]), Some(Cover));
        assert_eq!(resolve(&[Wide, Lutris]), Some(Lutris));
        assert_eq!(resolve(&[Icon, Wide]), Some(Wide));
        assert_eq!(resolve(&[Icon]), Some(Icon));
        assert_eq!(resolve(&[]), None);
        assert!(ArtKind::BY_PRIORITY.into_iter().all(|k| ArtKind::from_suffix(k.suffix()) == Some(k)));
        assert_eq!(ArtKind::from_suffix("try1"), None);
    }

    #[test]
    fn urls_name_the_cover_then_the_header() {
        let u = steam_cover_urls("10");
        assert!(u[0].ends_with("/apps/10/library_600x900_2x.jpg"));
        assert!(u[1].ends_with("/apps/10/library_600x900.jpg"));
        assert!(u[2].ends_with("/apps/10/header.jpg"));
    }

    #[test]
    fn missing_covers_come_first_most_played_first() {
        let mut fresh = st("3", 9999);
        fresh.cached_age_days = Some(5);
        assert_eq!(store(&[st("1", 10), fresh, st("2", 500), st("4", 500)], 10), ["2", "4", "1"]);
    }

    #[test]
    fn gog_games_get_a_store_job_like_steam_ones() {
        assert_eq!(store(&[st("gog:7", 1), st("5", 2)], 10), ["5", "gog:7"]);
    }

    #[test]
    fn chosen_covers_and_games_without_a_keyless_source_are_not_store_jobs() {
        let mut own = st("1", 100);
        own.has_own_cover = true;
        own.cached_age_days = Some(400);
        assert!(store(&[own, st("epic:5", 1), st("local:x", 1), st("itch:3", 1)], 10).is_empty());
    }

    #[test]
    fn a_recent_miss_blocks_a_retry_until_the_window_passes() {
        let mut s = st("1", 1);
        s.miss_age_days = Some(RETRY_MISS_AFTER_DAYS - 1);
        assert!(store(&[s.clone()], 10).is_empty());
        s.miss_age_days = Some(RETRY_MISS_AFTER_DAYS);
        assert_eq!(store(&[s], 10), ["1"]);
    }

    #[test]
    fn stale_covers_refresh_oldest_first_after_the_missing_ones() {
        let mut a = st("1", 0);
        a.cached_age_days = Some(REFRESH_AFTER_DAYS);
        let mut b = st("2", 0);
        b.cached_age_days = Some(200);
        let mut young = st("3", 0);
        young.cached_age_days = Some(REFRESH_AFTER_DAYS - 1);
        assert_eq!(store(&[a, b, young, st("9", 0)], 10), ["9", "2", "1"]);
    }

    #[test]
    fn the_cap_applies_to_the_whole_run() {
        let states: Vec<CoverState> = (1..=20).map(|i| st(&i.to_string(), i)).collect();
        assert_eq!(store(&states, 3), ["20", "19", "18"]);
        assert!(store(&states, 0).is_empty());
        let lutris: Vec<CoverState> = (1..=20).map(|i| st(&format!("local:g{i}"), i)).collect();
        assert_eq!(plan(&lutris, Limits { max_lutris: 2, ..LIMITS }).lutris, ["local:g20", "local:g19"]);
    }

    #[test]
    fn lutris_is_asked_only_for_games_no_store_covers() {
        let local = st("local:zenless", 5);
        let mut steam_pending = st("10", 5);
        steam_pending.name = "Steam game".into();
        let mut steam_missed = st("11", 5);
        steam_missed.miss_age_days = Some(3);
        let mut steam_has = st("12", 5);
        steam_has.cached_age_days = Some(3);
        let mut synced = st("epic:a", 5);
        synced.has_own_cover = true;
        let epic_without = st("epic:b", 5);
        let p = plan(&[local, steam_pending, steam_missed, steam_has, synced, epic_without], LIMITS);
        let mut got = p.lutris.clone();
        got.sort();
        assert_eq!(got, ["11", "epic:b", "local:zenless"]);
    }

    #[test]
    fn lutris_waits_while_a_store_cover_is_still_to_be_tried() {
        let steam_stale_miss = {
            let mut s = st("10", 1);
            s.miss_age_days = Some(RETRY_MISS_AFTER_DAYS + 1);
            s
        };
        assert!(plan(&[steam_stale_miss], LIMITS).lutris.is_empty(), "the store is retried first");
    }

    #[test]
    fn lutris_failures_and_successes_are_remembered_for_the_retry_window() {
        let mut missed = st("local:a", 1);
        missed.lutris_miss_age_days = Some(RETRY_MISS_AFTER_DAYS - 1);
        let mut found = st("local:b", 1);
        found.lutris_age_days = Some(400);
        assert!(plan(&[missed.clone(), found], LIMITS).lutris.is_empty());
        missed.lutris_miss_age_days = Some(RETRY_MISS_AFTER_DAYS);
        assert_eq!(plan(&[missed], LIMITS).lutris, ["local:a"]);
    }

    #[test]
    fn with_lookup_off_nothing_is_ever_planned_for_lutris() {
        let off = Limits { lookup: false, ..LIMITS };
        let p = plan(&[st("local:a", 1), st("epic:b", 1), st("10", 1)], off);
        assert!(p.lutris.is_empty());
        assert_eq!(p.store, ["10"], "store covers do not depend on the switch");
    }

    #[test]
    fn a_name_with_nothing_to_search_for_is_skipped() {
        let mut blank = st("local:a", 1);
        blank.name = " ? ".into();
        assert!(plan(&[blank], LIMITS).lutris.is_empty());
    }

    #[test]
    fn steamgriddb_is_never_asked_without_a_key_or_with_lookup_off() {
        let g = st("local:a", 5);
        assert!(plan(std::slice::from_ref(&g), LIMITS).sgdb.is_empty());
        assert!(plan(std::slice::from_ref(&g), Limits { lookup: false, ..WITH_SGDB }).sgdb.is_empty());
        assert_eq!(plan(&[g], WITH_SGDB).sgdb, ["local:a"]);
    }

    #[test]
    fn steamgriddb_skips_games_a_store_cover_is_on_its_way_for() {
        let steam = st("1145360", 5);
        assert!(plan(&[steam], WITH_SGDB).sgdb.is_empty());
        let mut owned = st("local:b", 5);
        owned.has_own_cover = true;
        assert!(plan(&[owned], WITH_SGDB).sgdb.is_empty());
    }

    #[test]
    fn lutris_waits_for_steamgriddb_when_it_is_on_and_goes_first_when_off() {
        let g = st("local:a", 5);
        let p = plan(std::slice::from_ref(&g), WITH_SGDB);
        assert_eq!((p.sgdb.as_slice(), p.lutris.len()), (["local:a".to_string()].as_slice(), 0));
        assert_eq!(plan(std::slice::from_ref(&g), LIMITS).lutris, ["local:a"]);
        let mut asked = g;
        asked.sgdb_miss_age_days = Some(1);
        let p = plan(&[asked], WITH_SGDB);
        assert!(p.sgdb.is_empty());
        assert_eq!(p.lutris, ["local:a"]);
    }

    #[test]
    fn lutris_proceeds_once_steamgriddb_gave_up_for_the_run() {
        let g = st("local:a", 5);
        assert!(plan(std::slice::from_ref(&g), WITH_SGDB).lutris.is_empty());
        assert_eq!(plan(&[g], Limits { sgdb_done: true, ..WITH_SGDB }).lutris, ["local:a"], "a transient SteamGridDB failure left no marker");
    }

    #[test]
    fn lutris_is_not_asked_for_a_game_steamgriddb_already_covers() {
        let mut covered = st("local:a", 5);
        covered.sgdb_age_days = Some(3);
        for limits in [LIMITS, WITH_SGDB, Limits { sgdb_done: true, ..WITH_SGDB }] {
            assert!(plan(std::slice::from_ref(&covered), limits).lutris.is_empty());
        }
    }

    #[test]
    fn a_connectors_picture_sits_just_above_the_icon_and_below_every_other_picture() {
        use ArtKind::*;
        assert_eq!(resolve(&[Icon, Connector]), Some(Connector));
        assert_eq!(resolve(&[Connector, Wide]), Some(Wide));
        assert_eq!(resolve(&[Connector, Lutris]), Some(Lutris));
        assert_eq!(ArtKind::from_suffix("store"), Some(Connector));
    }

    #[test]
    fn a_connectors_picture_is_fetched_once_for_a_game_with_no_picture_after_the_name_lookups() {
        let mut g = st("ps:ppsa1_00", 5);
        g.has_connector_url = true;
        assert!(plan(std::slice::from_ref(&g), LIMITS).connector.is_empty(), "Lutris is asked first");
        assert_eq!(plan(std::slice::from_ref(&g), Limits { names_done: true, ..LIMITS }).connector, ["ps:ppsa1_00"]);
        assert_eq!(plan(std::slice::from_ref(&g), Limits { lookup: false, ..LIMITS }).connector, ["ps:ppsa1_00"], "no name is sent, so the switch does not hold it");
        let done = Limits { names_done: true, ..LIMITS };
        for change in [
            (|s: &mut CoverState| s.has_wide = true) as fn(&mut CoverState),
            |s| s.lutris_age_days = Some(1),
            |s| s.sgdb_age_days = Some(1),
            |s| s.has_own_cover = true,
            |s| s.connector_age_days = Some(400),
            |s| s.connector_miss_age_days = Some(RETRY_MISS_AFTER_DAYS - 1),
            |s| s.has_connector_url = false,
        ] {
            let mut s = g.clone();
            change(&mut s);
            assert!(plan(&[s], done).connector.is_empty());
        }
        let mut steam = st("10", 5);
        steam.has_connector_url = true;
        assert!(plan(&[steam], done).connector.is_empty(), "the store cover is still to be tried");
    }

    #[test]
    fn steamgriddb_beats_lutris_but_not_the_store_cover() {
        use ArtKind::*;
        assert_eq!(resolve(&[Wide, Lutris, SteamGridDb]), Some(SteamGridDb));
        assert_eq!(resolve(&[Lutris, SteamGridDb, Cover]), Some(Cover));
        assert_eq!(ArtKind::from_suffix("sgdb"), Some(SteamGridDb));
    }
}
