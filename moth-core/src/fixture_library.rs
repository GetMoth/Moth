//! Writes the Library, game-card and dialog scenes the dev fixture serves
//! (app/src/api/fixtures/{library,cards,dialogs}). Same sample world as
//! `fixture_scenes`: the handoff's Saturday night, 26 Sep 2026, and the games
//! Tonight shows (same ids, hours and Up next order).

use std::fs;
use std::path::PathBuf;

use chrono::{Duration, NaiveDate};
use serde::Serialize;

use crate::achievements::Achievement;
use crate::estimate::Estimate;
use crate::game_card::{build as build_card, CardAchievements, CardCopy, CardDetails, CardGame, CardInput, CardInstall, CardKind, CardLive, CardSession, GameCardView, ReleaseCandidate, ReleaseInput};
use crate::same_game::{candidates as same_game_candidates, CandidateGame, SameGameCandidates};
use crate::library_dialogs::{add_game_view, log_session_view, swap_view, AddCandidate, LastLogIn, LogGame, LogInput, SwapGame};
use crate::library_view::{build as build_library, LibraryGame, LibraryInput};
use crate::i18n::Lang;
use crate::plan::{plan, Plan, PlanGame};
use crate::stats::WeekStart;
use crate::status::Status;

const SILKSONG: &str = "1030300";
const PENTIMENT: &str = "1205520";
const HADES: &str = "1145360";
const HADES_GOG: &str = "gog:1207658924";
const BALATRO: &str = "2379780";
const DEAD_CELLS: &str = "588650";
const HADES_II: &str = "1145350";

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, 26).unwrap()
}

fn est(total: f64, played: f64) -> Estimate {
    Estimate { total, left: (total - played).max(0.0), low: total * 0.85, high: total * 1.2, basis: "HowLongToBeat main story".into(), step: None, length: Default::default(), source: Default::default() }
}

struct Spec {
    appid: &'static str,
    name: &'static str,
    status: Status,
    played: f64,
    total: Option<f64>,
    quiet: Option<i64>,
    genres: &'static [&'static str],
    stores: &'static [&'static str],
    queue: Option<usize>,
    shelves: &'static [&'static str],
}

const fn s(appid: &'static str, name: &'static str, status: Status, played: f64, total: Option<f64>, quiet: Option<i64>, genres: &'static [&'static str]) -> Spec {
    Spec { appid, name, status, played, total, quiet, genres, stores: &["Steam"], queue: None, shelves: &[] }
}

fn specs() -> Vec<Spec> {
    use Status::*;
    let mut v = vec![
        Spec { queue: Some(0), shelves: &["Short evenings"], ..s(SILKSONG, "Hollow Knight: Silksong", Playing, 27.3, Some(39.0), Some(0), &["Platformer", "Action"]) },
        Spec { queue: Some(1), ..s(PENTIMENT, "Pentiment", Playing, 3.2, Some(15.0), Some(9), &["Adventure", "RPG"]) },
        Spec { queue: Some(2), ..s("632470", "Disco Elysium", Never, 0.0, Some(24.0), None, &["RPG"]) },
        Spec { queue: Some(3), ..s("753640", "Outer Wilds", Playing, 9.5, Some(18.0), Some(3), &["Adventure", "Indie"]) },
        Spec { queue: Some(4), ..s("1086940", "Baldur's Gate 3", Playing, 61.0, Some(110.0), Some(27), &["RPG", "Strategy"]) },
        s(BALATRO, "Balatro", Endless, 14.0, None, Some(1), &["Roguelike", "Card Game"]),
        Spec { stores: &["Steam", "GOG"], shelves: &["Couch co-op"], ..s(HADES, "Hades", Finished, 31.9, Some(28.0), Some(40), &["Roguelike", "Action"]) },
        s(DEAD_CELLS, "Dead Cells", Dropped, 12.0, Some(30.0), Some(120), &["Roguelike", "Action"]),
        s("413150", "Stardew Valley", Endless, 160.7, None, Some(14), &["Simulation", "Indie"]),
        Spec { shelves: &["Couch co-op"], ..s("646570", "Slay the Spire", Endless, 210.0, None, Some(11), &["Roguelike", "Card Game"]) },
        s("504230", "Celeste", Aside, 8.0, Some(9.0), Some(70), &["Platformer", "Indie"]),
        s("367520", "Hollow Knight", Finished, 41.0, Some(40.0), Some(90), &["Platformer", "Action"]),
        s("1245620", "Elden Ring", Never, 0.0, Some(60.0), None, &["Action", "RPG"]),
        s("1091500", "Cyberpunk 2077", Never, 0.0, Some(51.0), None, &["Action", "RPG"]),
        s("814380", "Sekiro: Shadows Die Twice", Never, 0.0, Some(32.0), None, &["Action"]),
        s("1244090", "Sea of Stars", Never, 0.0, Some(30.0), None, &["RPG", "Indie"]),
        s("1627720", "Lies of P", Never, 0.0, Some(35.0), None, &["Action", "RPG"]),
        s("553420", "Tunic", Playing, 12.1, Some(14.0), Some(20), &["Adventure", "Indie"]),
        s("1497440", "Cocoon", Finished, 5.4, Some(6.0), Some(60), &["Adventure", "Puzzle"]),
        s("813230", "Animal Well", Finished, 7.5, Some(8.0), Some(80), &["Adventure", "Puzzle"]),
        Spec { stores: &["Steam", "Local"], ..s("1868140", "Dave the Diver", Aside, 14.0, Some(20.0), Some(55), &["Adventure", "Simulation"]) },
        s("1809540", "Nine Sols", Playing, 15.0, Some(32.0), Some(30), &["Action", "Platformer"]),
        s("292030", "The Witcher 3: Wild Hunt", Playing, 44.9, Some(150.0), Some(18), &["RPG"]),
        s("548430", "Deep Rock Galactic", Endless, 142.5, None, Some(25), &["Action", "Co-op"]),
        s("653530", "Return of the Obra Dinn", Finished, 8.2, Some(8.0), Some(100), &["Puzzle", "Adventure"]),
        Spec { stores: &["Local"], ..s("local:zenless-zone-zero", "Zenless Zone Zero", Endless, 120.0, None, Some(2), &["Action", "Gacha"]) },
    ];
    v.push(Spec { stores: &["Steam"], ..s("1092790", "Inscryption", Finished, 14.0, Some(14.0), Some(75), &["Roguelike", "Card Game"]) });
    v.push(s("1677770", "The Case of the Golden Idol", Finished, 9.8, Some(10.0), Some(85), &["Puzzle", "Adventure"]));
    v.extend([
        s(HADES_II, "Hades II", Wishlist, 0.0, Some(26.0), None, &["Roguelike", "Action"]),
        s("2769570", "Fable", Wishlist, 0.0, None, None, &["RPG", "Action"]),
        s("1663850", "Replaced", Wishlist, 0.0, Some(8.0), None, &["Platformer", "Action"]),
    ]);
    v
}

/// The sample world's installed games: where each was found and its folder.
fn install_of(appid: &str) -> Option<(&'static str, &'static str)> {
    match appid {
        SILKSONG => Some(("Steam", "Hollow Knight Silksong")),
        PENTIMENT => Some(("Steam", "Pentiment")),
        BALATRO => Some(("Steam", "Balatro")),
        HADES | HADES_GOG => Some(("GOG", "Hades")),
        "753640" => Some(("Steam", "Outer Wilds")),
        "413150" => Some(("Steam", "Stardew Valley")),
        "553420" => Some(("Heroic", "Tunic")),
        "local:zenless-zone-zero" => Some(("Added by hand", "ZenlessZoneZero")),
        _ => None,
    }
}

/// What Steam's appdetails would say: platform keys and category numbers. Steam ids only.
fn store_details_of(appid: &str) -> (&'static [&'static str], &'static [u32]) {
    match appid {
        SILKSONG | "646570" => (&["windows", "mac", "linux"], &[2, 28]),
        HADES | DEAD_CELLS => (&["windows", "mac"], &[2, 28, 22]),
        "632470" => (&["windows", "mac"], &[2, 22]),
        "548430" => (&["windows"], &[2, 1, 9, 38, 28, 30]),
        "413150" => (&["windows", "mac", "linux"], &[2, 1, 9, 38, 39, 24, 28, 44]),
        id if id.bytes().all(|b| b.is_ascii_digit()) => (&["windows"], &[2]),
        _ => (&[], &[]),
    }
}

/// What the GamesDB would add: themes and finer genres in its own words.
fn gamesdb_words_of(appid: &str) -> &'static [&'static str] {
    match appid {
        SILKSONG => &["Fantasy", "Metroidvania"],
        PENTIMENT => &["Historical", "Mystery", "Point-and-click"],
        HADES | HADES_GOG => &["Fantasy", "Hack and slash/Beat 'em up"],
        "632470" => &["Mystery", "Drama"],
        "753640" => &["Science fiction", "Exploration", "Space"],
        "548430" => &["Science fiction", "Shooter"],
        "413150" => &["Sandbox", "Simulator"],
        "646570" => &["Fantasy", "Turn-based strategy (TBS)"],
        _ => &[],
    }
}

fn library_game(sp: &Spec) -> LibraryGame {
    let (platforms, categories) = store_details_of(sp.appid);
    let words: Vec<String> = sp.genres.iter().chain(gamesdb_words_of(sp.appid)).map(|w| w.to_string()).collect();
    let wishlist = sp.status == Status::Wishlist;
    LibraryGame {
        family_shared: false,
        appid: sp.appid.into(),
        name: sp.name.into(),
        status_set: Some(sp.status),
        played_hours: sp.played,
        estimate: sp.total.filter(|_| !wishlist && sp.status != Status::Endless).map(|t| est(t, sp.played)),
        hltb_main: sp.total,
        days_quiet: sp.quiet,
        hours_last_14_days: if sp.quiet.is_some_and(|q| q < 14) { sp.played.min(8.0) } else { 0.0 },
        up_next: sp.queue,
        stores: sp.stores.iter().map(|x| x.to_string()).collect(),
        copies: sp.stores.len(),
        genres: crate::game_tags::genres(&words),
        features: crate::store_details::features(categories),
        platforms: crate::store_details::platforms(&platforms.iter().map(|p| p.to_string()).collect::<Vec<_>>()),
        shelves: sp.shelves.iter().map(|x| x.to_string()).collect(),
        live: sp.appid == SILKSONG,
        devices: if sp.appid == "local:zenless-zone-zero" { vec!["Phone".into(), "PC".into()] } else { vec![] },
        phone_play: sp.appid == "local:zenless-zone-zero",
        release_date: wishlist.then(|| match sp.appid {
            HADES_II => today() - Duration::days(1),
            "2769570" => today() + Duration::days(150),
            _ => today() + Duration::days(34),
        }),
        match_pct: wishlist.then_some(82.0),
        installed: install_of(sp.appid).is_some(),
        installed_source: install_of(sp.appid).map(|(source, _)| source.to_string()),
        ..Default::default()
    }
}

fn library_input(hidden: bool) -> LibraryInput {
    let mut games: Vec<LibraryGame> = specs().iter().map(library_game).collect();
    if hidden {
        games.push(LibraryGame { hidden: true, ..library_game(&s("1250410", "Microsoft Flight Simulator", Status::Never, 0.0, None, None, &["Simulation"])) });
        games.push(LibraryGame { not_game: true, kind_label: Some("Soundtrack".into()), ..library_game(&s("1145361", "Hades Soundtrack", Status::Never, 0.0, None, None, &[])) });
    }
    LibraryInput { today: today(), games, shelves: vec!["Couch co-op".into(), "Short evenings".into(), "Someday".into()] }
}

fn queue_plan() -> Plan {
    let live_hours = 1.43;
    let games: Vec<PlanGame> = specs()
        .iter()
        .filter(|sp| sp.queue.is_some())
        .map(|sp| {
            let live = sp.appid == SILKSONG;
            let played = sp.played + if live { live_hours } else { 0.0 };
            PlanGame { appid: sp.appid.into(), left_hours: sp.total.map(|t| f64::max(0.5, t - played)), live, ..Default::default() }
        })
        .collect();
    plan(&games, 2, 14.0)
}

fn sessions(count: i64, per_month: &[(u32, u32)], devices: &[&str]) -> Vec<CardSession> {
    let mut out = vec![];
    let mut i = 0;
    for &(month, n) in per_month {
        for k in 0..n {
            let day = NaiveDate::from_ymd_opt(2026, month, (3 + k * 3).min(26)).unwrap();
            out.push(CardSession { day, clock: format!("{:02}:{:02}", 20 + (i % 3), (i * 7) % 60), minutes: 60.0 + (i % 4) as f64 * 35.0, device: devices[i as usize % devices.len()].into(), ..Default::default() });
            i += 1;
        }
    }
    out.truncate(count as usize);
    out
}

fn base_card(sp: &Spec) -> CardInput {
    CardInput {
        lang: crate::i18n::Lang::English,
        goal: None,
        idle_minutes: Some(45),
        today: today(),
        week_start: WeekStart::Monday,
        game: CardGame {
            family_shared: false,
            appid: sp.appid.into(),
            name: sp.name.into(),
            status: Some(sp.status),
            played_hours: sp.played,
            tracked_hours: sp.played,
            estimate: sp.total.filter(|_| !matches!(sp.status, Status::Endless | Status::Wishlist)).map(|t| est(t, sp.played)),
            hltb: [sp.total, sp.total.map(|t| t * 1.4), sp.total.map(|t| t * 1.9)],
            goal_hltb: [sp.total, sp.total.map(|t| t * 1.4), sp.total.map(|t| t * 1.9)],
            up_next: sp.queue,
            days_quiet: sp.quiet,
            hours_last_14_days: if sp.quiet.is_some_and(|q| q < 14) { sp.played.min(8.0) } else { 0.0 },
            ownership: "digital".into(),
            kind: Some(CardKind { label: "Game".into(), ..Default::default() }),
            install: install_of(sp.appid).map(|(source, folder)| CardInstall { source: source.into(), store: source.into(), folder: Some(folder.into()) }),
            ..Default::default()
        },
        copies: vec![CardCopy { appid: sp.appid.into(), store: "Steam".into(), hours: sp.played, ..Default::default() }],
        sessions: vec![],
        live: None,
        other_live: false,
        plan: queue_plan(),
        store_check: vec![],
        achievements: None,
        achievements_on: true,
        release: Default::default(),
        details: CardDetails { genres: sp.genres.iter().map(|g| g.to_string()).collect(), from_hltb: sp.total.is_some(), ..Default::default() },
    }
}

fn spec(appid: &str) -> Spec {
    specs().into_iter().find(|s| s.appid == appid).unwrap()
}

fn achievement_list() -> Vec<Achievement> {
    let band = |unlocked: usize, total: usize, pct: f64| (0..total).map(move |i| Achievement { unlocked: i < unlocked, global_percent: Some(pct + i as f64 * 0.1), ..Default::default() });
    band(10, 18, 62.0).chain(band(8, 13, 24.0)).chain(band(4, 10, 8.0)).chain(band(1, 5, 2.0)).collect()
}

fn silksong() -> GameCardView {
    silksong_in(Lang::English)
}

fn silksong_in(lang: Lang) -> GameCardView {
    silksong_card(lang, false)
}

fn silksong_goal() -> GameCardView {
    silksong_card(Lang::English, true)
}

fn silksong_card(lang: Lang, goal: bool) -> GameCardView {
    let sp = spec(SILKSONG);
    let mut inp = base_card(&sp);
    inp.lang = lang;
    if goal {
        let target = NaiveDate::from_ymd_opt(2026, 10, 24);
        inp.game.due = target;
        inp.goal = Some(crate::game_card::CardGoal {
            goal: crate::goal::GameGoal { mode: crate::goal::Mode::FinishRun, length: crate::goal::Length::Main, start_day: NaiveDate::from_ymd_opt(2026, 9, 1).unwrap() },
            target,
            recent_per_week: 7.6,
            waits_for_release: false,
        });
    }
    inp.live = Some(CardLive { paused: false, elapsed_hours: 1.43, copy: None });
    inp.game.played_hours = 27.1;
    inp.game.tracked_hours = 27.1;
    inp.copies[0].hours = 27.1;
    inp.sessions = sessions(13, &[(6, 2), (7, 3), (8, 4), (9, 4)], &["PC", "Steam Deck", "PC"]);
    inp.achievements = Some(CardAchievements { total: 46, unlocked: 23, last_unlocked: Some(today() - Duration::days(2)), list: achievement_list(), source: "Steam".into() });
    inp.details = CardDetails {
        developer: Some("Team Cherry".into()),
        release_date: NaiveDate::from_ymd_opt(2025, 9, 4),
        genres: vec!["Platformer".into(), "Action".into()],
        critics: Some("88 on IGDB".into()),
        latest_update: Some("v1.0.2 · 6 days ago".into()),
        from_hltb: true,
        ..Default::default()
    };
    inp.game.hltb = [Some(32.0), Some(45.0), Some(62.0)];
    inp.game.goal_hltb = inp.game.hltb;
    build_card(&inp)
}

fn hades() -> GameCardView {
    let sp = spec(HADES);
    let mut inp = base_card(&sp);
    inp.game.up_next = None;
    inp.game.hltb = [Some(22.0), Some(48.0), Some(95.0)];
    inp.game.goal_hltb = inp.game.hltb;
    inp.copies = vec![CardCopy { appid: HADES.into(), store: "Steam".into(), hours: 22.9, ..Default::default() }, CardCopy { appid: HADES_GOG.into(), store: "GOG".into(), hours: 9.0, ..Default::default() }];
    inp.sessions = sessions(12, &[(6, 3), (7, 4), (8, 5)], &["PC", "Steam Deck"]);
    inp.details = CardDetails { developer: Some("Supergiant Games".into()), release_date: NaiveDate::from_ymd_opt(2020, 9, 17), genres: vec!["Roguelike".into(), "Action".into()], critics: Some("93 on IGDB".into()), from_hltb: true, ..Default::default() };
    inp.achievements = Some(CardAchievements { total: 49, unlocked: 49, last_unlocked: Some(today() - Duration::days(41)), list: vec![], source: "Steam".into() });
    inp.game.ownership = "digital".into();
    build_card(&inp)
}

fn release_card(due_in: f64, wishlist_day: Option<i64>, moved: bool) -> GameCardView {
    let mut inp = base_card(&spec(PENTIMENT));
    let games: Vec<PlanGame> = specs()
        .iter()
        .filter(|sp| sp.queue.is_some())
        .map(|sp| PlanGame {
            appid: sp.appid.into(),
            left_hours: sp.total.map(|t| f64::max(0.5, t - sp.played - if sp.appid == SILKSONG { 1.43 } else { 0.0 })),
            live: sp.appid == SILKSONG,
            due_day: (sp.appid == PENTIMENT).then_some(due_in),
            ..Default::default()
        })
        .collect();
    inp.plan = plan(&games, 2, 14.0);
    let day = |d: i64| today() + Duration::days(d);
    inp.release = ReleaseInput {
        wishlist: vec![
            ReleaseCandidate { appid: "2769570".into(), name: "Fable".into(), day: wishlist_day.map(day) },
            ReleaseCandidate { appid: "4124760".into(), name: "Frostpunk 2: The Surge".into(), day: Some(day(79)) },
            ReleaseCandidate { appid: "gog:1179418179".into(), name: "The Witcher 3: Wild Hunt — Songs of the Past".into(), day: None },
        ],
        linked: Some("2769570".into()),
        moved: moved.then(|| (day(18), day(due_in as i64), crate::stores::Store::Steam)),
    };
    build_card(&inp)
}

fn release_pick_card() -> GameCardView {
    let mut v = release_card(40.0, Some(40), false);
    v.overview.plan.as_mut().unwrap().release.as_mut().unwrap().chosen = None;
    v
}

/// Pentiment while HowLongToBeat refuses Moth: no length from any source, so the card shows its "No length yet" box.
fn pentiment_no_length() -> GameCardView {
    let mut inp = base_card(&Spec { total: None, ..spec(PENTIMENT) });
    inp.game.hltb = [None, None, None];
    inp.game.goal_hltb = inp.game.hltb;
    inp.game.hltb_problem = Some(crate::hltb_problem::Problem::Blocked);
    inp.details = CardDetails { developer: Some("Obsidian Entertainment".into()), release_date: NaiveDate::from_ymd_opt(2022, 11, 15), genres: vec!["Adventure".into(), "RPG".into()], ..Default::default() };
    build_card(&inp)
}

fn pentiment() -> GameCardView {
    let mut inp = base_card(&spec(PENTIMENT));
    inp.game.due = NaiveDate::from_ymd_opt(2026, 10, 3);
    inp.goal = Some(crate::game_card::CardGoal {
        goal: crate::goal::GameGoal { mode: crate::goal::Mode::FinishRun, length: crate::goal::Length::Main, start_day: NaiveDate::from_ymd_opt(2026, 9, 1).unwrap() },
        target: NaiveDate::from_ymd_opt(2026, 10, 3),
        recent_per_week: 8.0,
        waits_for_release: false,
    });
    let games: Vec<PlanGame> = specs()
        .iter()
        .filter(|sp| sp.queue.is_some())
        .map(|sp| PlanGame {
            appid: sp.appid.into(),
            left_hours: sp.total.map(|t| f64::max(0.5, t - sp.played - if sp.appid == SILKSONG { 1.43 } else { 0.0 })),
            live: sp.appid == SILKSONG,
            due_day: (sp.appid == PENTIMENT).then_some(7.0),
            ..Default::default()
        })
        .collect();
    inp.plan = plan(&games, 2, 14.0);
    inp.sessions = sessions(2, &[(9, 2)], &["PC"]);
    inp.details = CardDetails { developer: Some("Obsidian Entertainment".into()), release_date: NaiveDate::from_ymd_opt(2022, 11, 15), genres: vec!["Adventure".into(), "RPG".into()], critics: Some("86 on IGDB".into()), from_hltb: true, ..Default::default() };
    build_card(&inp)
}

fn balatro() -> GameCardView {
    let mut inp = base_card(&spec(BALATRO));
    inp.sessions = sessions(12, &[(7, 3), (8, 4), (9, 5)], &["PC", "Phone"]);
    inp.game.ownership = "physical".into();
    inp.details = CardDetails { developer: Some("LocalThunk".into()), release_date: NaiveDate::from_ymd_opt(2024, 2, 20), genres: vec!["Roguelike".into(), "Card Game".into()], critics: Some("90 on IGDB".into()), from_hltb: false, ..Default::default() };
    build_card(&inp)
}

/// Balatro from a family member's Steam library: a key is added and does not list it as owned.
fn balatro_shared() -> GameCardView {
    let mut inp = base_card(&spec(BALATRO));
    inp.sessions = sessions(12, &[(7, 3), (8, 4), (9, 5)], &["PC"]);
    inp.game.family_shared = true;
    inp.details = CardDetails { developer: Some("LocalThunk".into()), release_date: NaiveDate::from_ymd_opt(2024, 2, 20), genres: vec!["Roguelike".into(), "Card Game".into()], critics: Some("90 on IGDB".into()), from_hltb: false, ..Default::default() };
    build_card(&inp)
}

/// Steam games a family member shares with the person: in the local library, not in the key's owned list.
const FAMILY_SHARED: [&str; 4] = [BALATRO, "753640", "413150", "646570"];

fn shared_library_input() -> LibraryInput {
    let mut input = library_input(true);
    for g in input.games.iter_mut().filter(|g| FAMILY_SHARED.contains(&g.appid.as_str())) {
        g.family_shared = true;
    }
    input
}

fn dead_cells() -> GameCardView {
    let mut inp = base_card(&spec(DEAD_CELLS));
    inp.sessions = sessions(5, &[(5, 5)], &["PC"]);
    inp.details = CardDetails { developer: Some("Motion Twin".into()), release_date: NaiveDate::from_ymd_opt(2018, 8, 7), genres: vec!["Roguelike".into(), "Action".into()], from_hltb: true, ..Default::default() };
    build_card(&inp)
}

fn hades_ii(alert: bool) -> GameCardView {
    let mut inp = base_card(&spec(HADES_II));
    inp.game.release_alert = alert;
    inp.game.wishlist_origin = Some("steam".into());
    inp.copies = vec![];
    inp.details = CardDetails { developer: Some("Supergiant Games".into()), release_date: Some(today() - Duration::days(1)), genres: vec!["Roguelike".into(), "Action".into()], from_hltb: true, ..Default::default() };
    build_card(&inp)
}

/// A wishlist game not out yet: the card offers a goal to beat before it.
fn replaced() -> GameCardView {
    let mut inp = base_card(&spec("1663850"));
    inp.game.wishlist_origin = Some("steam".into());
    inp.copies = vec![];
    inp.details = CardDetails { developer: Some("Sad Cat Studios".into()), release_date: Some(today() + Duration::days(34)), genres: vec!["Platformer".into(), "Action".into()], from_hltb: true, ..Default::default() };
    build_card(&inp)
}

fn dialogs(lang: Lang) -> (impl Serialize, impl Serialize, impl Serialize, impl Serialize) {
    let games: Vec<SwapGame> = specs().iter().filter(|sp| sp.quiet.is_some() && sp.status != Status::Wishlist).map(|sp| SwapGame { appid: sp.appid.into(), name: sp.name.into(), store: sp.stores[0].into(), days_quiet: sp.quiet }).collect();
    let swap = swap_view(lang, Some((SILKSONG, "Hollow Knight: Silksong", false)), &games);
    let log = log_session_view(lang, &LogInput {
        today: today(),
        week_start: WeekStart::Monday,
        hour: 21,
        minute: 14,
        games: specs().iter().filter(|sp| sp.status != Status::Wishlist).map(|sp| LogGame { appid: sp.appid.into(), name: sp.name.into() }).collect(),
        default_appid: Some(SILKSONG.into()),
        stores: vec!["Steam".into(), "GOG".into(), "Xbox".into(), "PlayStation".into(), "HoYoverse".into()],
        recent: specs().iter().filter(|sp| sp.quiet.is_some() && sp.status != Status::Wishlist).map(|sp| sp.appid.to_string()).take(8).collect(),
        last_log: Some(LastLogIn { appid: SILKSONG.into(), device: Some("Steam Deck".into()), minutes: 90, day: today() - Duration::days(1), from: "20:14".into() }),
        played_devices: std::collections::HashMap::from([(SILKSONG.to_string(), vec!["Steam Deck".to_string(), "PC".to_string()])]),
    });
    let wish: Vec<AddCandidate> = specs().iter().filter(|sp| sp.status == Status::Wishlist).map(|sp| AddCandidate { appid: sp.appid.into(), name: sp.name.into() }).collect();
    let names: Vec<String> = specs().iter().filter(|sp| sp.status != Status::Wishlist).map(|sp| sp.name.to_string()).collect();
    (swap, log, add_game_view(lang, "", &wish, &names), add_game_view(lang, "hades", &wish, &names))
}

fn same_game_dialogs() -> (SameGameCandidates, SameGameCandidates) {
    let games: Vec<CandidateGame> = specs()
        .iter()
        .filter(|sp| sp.status != Status::Wishlist && sp.appid != SILKSONG)
        .map(|sp| CandidateGame { appid: sp.appid.into(), name: sp.name.into(), stores: sp.stores.iter().map(|s| s.to_string()).collect() })
        .collect();
    (same_game_candidates(crate::i18n::Lang::English, "Hollow Knight: Silksong", "", &games), same_game_candidates(crate::i18n::Lang::English, "Hollow Knight: Silksong", "a", &games))
}

fn write(dir: &PathBuf, name: &str, value: &impl Serialize) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(format!("{name}.json")), serde_json::to_string_pretty(value).unwrap() + "\n").unwrap();
}

#[test]
fn write_library_scenes() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures");
    let library = build_library(Lang::English, &library_input(true));
    write(&root.join("library"), "default", &library);
    let home = crate::library_shelves::shelves(crate::i18n::Lang::English, &library.tiles, &library_input(true).shelves);
    write(&root.join("library"), "shelves", &home);
    write(&root.join("library"), "empty", &build_library(Lang::English, &LibraryInput { today: today(), games: vec![], shelves: vec![] }));
    write(&root.join("library"), "empty-shelves", &crate::library_shelves::shelves(crate::i18n::Lang::English, &[], &[]));
    let shared_input = shared_library_input();
    let shared = build_library(Lang::English, &shared_input);
    assert_eq!(shared.tiles.iter().filter(|t| t.family_shared).count(), FAMILY_SHARED.len(), "every shared sample game is in the library");
    write(&root.join("library"), "shared", &shared);
    write(&root.join("library"), "shared-shelves", &crate::library_shelves::shelves(crate::i18n::Lang::English, &shared.tiles, &shared_input.shelves));
    let shared_card = balatro_shared();
    assert_eq!((shared_card.header.shared_tag.as_deref(), shared_card.header.shared_line.as_deref()), (Some("Shared"), Some("From a family member's Steam library")));
    write(&root.join("cards"), "balatro-shared", &shared_card);
    let cards = [("silksong", silksong()), ("hades-finished", hades()), ("pentiment-late", pentiment()), ("balatro-endless", balatro()), ("dead-cells-dropped", dead_cells()), ("hades-ii-wishlist", hades_ii(false)), ("hades-ii-wishlist-alert", hades_ii(true)), ("replaced-wishlist", replaced()), ("release-pick", release_pick_card()), ("release-chosen", release_card(40.0, Some(40), false)), ("release-moved", release_card(40.0, Some(40), true)), ("release-late", release_card(5.0, Some(5), false)), ("release-nodate", release_card(40.0, None, false)), ("silksong-goal", silksong_goal()), ("pentiment-no-length", pentiment_no_length())];
    for (name, card) in &cards {
        write(&root.join("cards"), name, card);
    }
    let (swap, log, add, add_hades) = dialogs(Lang::English);
    write(&root.join("dialogs"), "swap", &swap);
    write(&root.join("dialogs"), "log-session", &log);
    write(&root.join("dialogs"), "add-game", &add);
    write(&root.join("dialogs"), "add-game-search", &add_hades);
    let (same, same_search) = same_game_dialogs();
    write(&root.join("dialogs"), "same-game", &same);
    write(&root.join("dialogs"), "same-game-search", &same_search);

    let shelf_keys: Vec<&str> = home.shelves.iter().map(|x| x.key.as_str()).collect();
    assert_eq!(shelf_keys, ["playing", "queue", "installed", "shelf:Couch co-op", "shelf:Short evenings", "recent", "never"], "Someday is empty");
    assert_eq!(home.all_count, 28);
    assert_eq!(library.total, 28, "the soundtrack and the hidden game are not counted");
    assert_eq!(library.filters.statuses.iter().find(|f| f.key == "notgame").unwrap().count, 1);
    assert_eq!(library.band.iter().find(|b| b.key == "queue").unwrap().count, 5);
    assert_eq!(library.installed.count, 8, "eight sample games are installed");
    assert_eq!(cards[0].1.details.install_line.as_deref(), Some("Installed · Steam · Hollow Knight Silksong"));
    assert_eq!(cards[4].1.details.install_line.as_deref(), Some("Not installed"));
    assert_eq!(cards[0].1.achievements.as_ref().unwrap().line, "23 of 46");
    assert!(cards[2].1.overview.plan.as_ref().unwrap().late.is_some(), "Pentiment should miss its deadline");
    assert_eq!(cards[1].1.header.copies.as_ref().unwrap().label, "2 copies · Steam, GOG");
    let no_length = cards.last().unwrap().1.overview.main_time.as_ref().expect("a box to type the length");
    assert_eq!((no_length.hours, no_length.hint.as_deref()), (None, Some("HowLongToBeat refused the request. Moth tries again by itself.")));
}

pub(crate) fn scene_langs() -> Vec<&'static str> {
    if std::env::var_os("MOTH_ALL_LANG_FIXTURES").is_some() {
        return Lang::ALL.iter().map(|l| l.code()).filter(|c| *c != "en").collect();
    }
    vec!["de", "fi", "ru", "ja", "ar", "hu"]
}

#[test]
fn write_language_scenes() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/i18n");
    for code in crate::fixture_library::scene_langs() {
        let lang = Lang::from_code(code).unwrap();
        let dir = root.join(code);
        let mut tonight = crate::fixture_scenes::tonight_base();
        tonight.lang = lang;
        write(&dir, "tonight", &crate::tonight_view::build(&tonight));
        write(&dir, "coming-up", &crate::tonight_view::coming_up_view(&tonight));
        let mut year = crate::fixture_year::full_year(crate::fixture_year::q(crate::year_view::YearWindow::Year, 0, None, 0));
        year.lang = lang;
        let mut view = crate::year_view::build(&year);
        crate::rewind_view::annotate(&mut view, &crate::fixture_rewind::input(&year, crate::rewind_view::RewindScope::Year { year: 2026 }));
        write(&dir, "year", &view);
        let mut month = crate::fixture_year::full_year(crate::fixture_year::q(crate::year_view::YearWindow::Month, 0, None, 0));
        month.lang = lang;
        let mut month_view = crate::year_view::build(&month);
        crate::rewind_view::annotate(&mut month_view, &crate::fixture_rewind::input(&month, crate::rewind_view::RewindScope::Year { year: 2026 }));
        write(&dir, "year-month", &month_view);
        write(&dir, "rewind", &crate::rewind_view::build(&crate::fixture_rewind::input(&year, crate::rewind_view::RewindScope::Year { year: 2026 })));
        write(&dir, "rewind-month", &crate::rewind_view::build(&crate::fixture_rewind::input(&year, crate::rewind_view::RewindScope::Month { year: 2026, month: 8 })));
        write(&dir, "library", &build_library(lang, &library_input(true)));
        write(&dir, "card", &silksong_in(lang));
        let (swap, log, add, add_hades) = dialogs(lang);
        write(&dir, "swap", &swap);
        write(&dir, "log-session", &log);
        write(&dir, "add-game", &add);
        write(&dir, "add-game-search", &add_hades);
    }
}
