//! Writes the first-run scenes the dev fixture serves
//! (app/src/api/fixtures/first_run), one per Case plus the fixed screens.
//! Every library here is synthetic: placeholder titles and a deterministic
//! filler, never anyone's real data.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use chrono::NaiveDate;
use serde_json::{json, Value};

use crate::i18n::Lang;
use crate::first_run::{self, CardIn, FirstRunInput, FolderIn, NearbyIn, SourceIn, SourcesIn, StoreIn, StoreState};

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

const GENRES: [&str; 6] = ["Action", "Adventure", "Puzzle", "Platformer", "Simulation", "Roguelike"];

fn mix(i: usize) -> usize {
    ((i as u64).wrapping_mul(2_654_435_761) >> 7) as usize % 10_000
}

/// `segments` is (store name, id prefix, games).
fn filler(segments: &[(&str, &str, usize)], scale: f64) -> Vec<CardIn> {
    let mut out = vec![];
    let mut i = 0;
    for (store, prefix, count) in segments {
        for _ in 0..*count {
            let dark = i % 4 == 0;
            let hours = if dark { 0.0 } else { ((0.5 + mix(i) as f64 / 10_000.0 * 8.0 * scale) * 10.0).round() / 10.0 };
            let installed = (dark && i % 48 == 0) || (!dark && i % 9 == 1);
            let mut genres = vec![GENRES[i % GENRES.len()].to_string()];
            if i % 5 == 0 {
                genres.push(GENRES[(i / 5) % GENRES.len()].to_string());
            }
            genres.dedup();
            out.push(CardIn {
                id: format!("{prefix}{}", 900_000 + i),
                name: format!("Sample game {i:04}"),
                store: (*store).into(),
                played_hours: hours,
                store_hours: hours,
                started: !dark,
                installed,
                installed_on: installed.then(|| date(2026, 9, 1 + (i % 25) as u32)),
                last_played: (!dark).then(|| date(2026, 1 + (i % 8) as u32, 1 + (i % 27) as u32)),
                genres,
                target_hours: if !dark && i % 30 == 1 { Some((hours * 1.5 + 2.0).round()) } else if dark && i % 11 == 0 { Some((5 + mix(i) % 30) as f64) } else { None },
                copies: if i % 34 == 0 { 2 } else { 1 },
                settled: false,
                cover_stored: i % 3 == 0,
            });
            i += 1;
        }
    }
    out
}

struct Hero<'a> {
    at: usize,
    id: &'a str,
    name: &'a str,
    played: f64,
    target: Option<f64>,
    installed: bool,
    last: Option<NaiveDate>,
    genres: &'a [&'a str],
}

fn place(cards: &mut [CardIn], heroes: &[Hero]) {
    for h in heroes {
        let c = &mut cards[h.at];
        c.id = h.id.into();
        c.name = h.name.into();
        c.played_hours = h.played;
        c.store_hours = h.played;
        c.started = h.played >= 0.5;
        c.target_hours = h.target;
        c.installed = h.installed;
        c.installed_on = h.installed.then(|| date(2026, 9, 26));
        c.last_played = h.last;
        c.genres = h.genres.iter().map(|g| (*g).to_string()).collect();
        c.copies = 1;
        c.cover_stored = true;
    }
}

const STARDEW: &str = "413150";

fn heroes() -> Vec<Hero<'static>> {
    vec![
        Hero { at: 1, id: STARDEW, name: "Stardew Valley", played: 160.7, target: Some(53.0), installed: true, last: Some(date(2026, 9, 20)), genres: &["Simulation", "Indie"] },
        Hero { at: 2, id: "653530", name: "Return of the Obra Dinn", played: 7.2, target: Some(8.8), installed: false, last: Some(date(2026, 3, 14)), genres: &["Puzzle", "Adventure"] },
        Hero { at: 3, id: "504230", name: "Celeste", played: 38.0, target: Some(47.7), installed: false, last: Some(date(2026, 5, 2)), genres: &["Platformer", "Indie"] },
        Hero { at: 5, id: "1135690", name: "Unpacking", played: 0.0, target: Some(4.0), installed: true, last: None, genres: &["Puzzle", "Simulation"] },
        Hero { at: 7, id: "1145360", name: "Hades", played: 0.0, target: Some(22.0), installed: false, last: None, genres: &["Action", "Roguelike"] },
    ]
}

fn taste() -> HashMap<String, f64> {
    [("Action", 1450.0), ("Roguelike", 620.0), ("Platformer", 540.0), ("Puzzle", 300.0), ("Simulation", 420.0), ("Adventure", 380.0)].into_iter().map(|(g, h)| (g.to_string(), h)).collect()
}

fn store(id: &str, name: &str, state: StoreState, count: u32, reports_hours: bool) -> StoreIn {
    StoreIn { id: id.into(), name: name.into(), state, count, reports_hours, retry_minutes: None }
}

fn base(cards: Vec<CardIn>, stores: Vec<StoreIn>) -> FirstRunInput {
    FirstRunInput { cards, stores, hours_per_week: 8.0, week_start: "monday".into(), today: date(2026, 9, 26), genre_hours: taste(), lengths_pending: false, covers_filling: true, desktop: true }
}

fn idle_stores() -> Vec<StoreIn> {
    vec![store("steam", "Steam", StoreState::Idle, 0, true), store("gog", "GOG", StoreState::Idle, 0, true), store("epic", "Epic", StoreState::Idle, 0, true), store("xbox", "Xbox", StoreState::Idle, 0, true), store("itch", "itch.io", StoreState::Idle, 0, false)]
}

fn usual() -> FirstRunInput {
    let mut cards = filler(&[("Steam", "", 780), ("GOG", "gog:", 290), ("Epic", "epic:", 180)], 1.0);
    place(&mut cards, &heroes());
    let mut stores = idle_stores();
    stores[0] = store("steam", "Steam", StoreState::Done, 812, true);
    stores[1] = store("gog", "GOG", StoreState::Done, 296, true);
    stores[2] = store("epic", "Epic", StoreState::Done, 179, true);
    base(cards, stores)
}

fn huge() -> FirstRunInput {
    let mut cards = filler(&[("Steam", "", 3400), ("GOG", "gog:", 800), ("Epic", "epic:", 500), ("Xbox", "xbox:", 200), ("itch.io", "itch:", 60), ("Humble", "humble:", 52)], 1.5);
    place(&mut cards, &heroes());
    place(&mut cards, &[Hero { at: 9, id: "1245620", name: "Elden Ring", played: 412.0, target: Some(60.0), installed: true, last: Some(date(2026, 9, 1)), genres: &["Action", "Adventure"] }]);
    let stores = vec![
        store("steam", "Steam", StoreState::Done, 3400, true),
        store("gog", "GOG", StoreState::Done, 800, true),
        store("epic", "Epic", StoreState::Done, 500, true),
        store("xbox", "Xbox", StoreState::Done, 200, true),
        store("itch", "itch.io", StoreState::Done, 60, false),
        store("humble", "Humble", StoreState::Done, 52, true),
    ];
    base(cards, stores)
}

fn tiny() -> FirstRunInput {
    let shelf = [("1145360", "Hades", 96.0, Some(130.0), &["Action", "Roguelike"][..]), (STARDEW, "Stardew Valley", 52.0, Some(70.0), &["Simulation", "Indie"][..]), ("504230", "Celeste", 41.0, Some(47.7), &["Platformer", "Indie"][..]), ("588650", "Dead Cells", 23.0, Some(40.0), &["Action", "Roguelike"][..]), ("553420", "Tunic", 0.0, Some(14.0), &["Adventure", "Indie"][..])];
    let cards = shelf
        .iter()
        .map(|(id, name, hours, target, genres)| CardIn {
            id: (*id).into(),
            name: (*name).into(),
            store: "Steam".into(),
            played_hours: *hours,
            store_hours: *hours,
            started: *hours > 0.0,
            installed: *name == "Tunic",
            installed_on: (*name == "Tunic").then(|| date(2026, 9, 10)),
            last_played: (*hours > 0.0).then(|| date(2026, 8, 2)),
            genres: genres.iter().map(|g| (*g).to_string()).collect(),
            target_hours: *target,
            copies: 1,
            settled: false,
            cover_stored: *name != "Tunic",
        })
        .collect();
    let mut stores = idle_stores();
    stores[0] = store("steam", "Steam", StoreState::Done, 5, true);
    base(cards, stores)
}

fn no_hours() -> FirstRunInput {
    let mut cards = filler(&[("itch.io", "itch:", 84)], 1.0);
    for (i, c) in cards.iter_mut().enumerate() {
        c.played_hours = 0.0;
        c.store_hours = 0.0;
        c.started = false;
        c.last_played = None;
        c.copies = 1;
        c.installed = i % 7 == 0;
        c.installed_on = c.installed.then(|| date(2026, 9, 1 + (i % 20) as u32));
        c.genres = vec![if i < 31 { "Puzzle" } else if i < 49 { "Platformer" } else if i < 67 { "Adventure" } else { "Action" }.to_string()];
        c.target_hours = None;
    }
    place(&mut cards, &[Hero { at: 14, id: "itch:animal-well", name: "Animal Well", played: 0.0, target: None, installed: true, last: None, genres: &["Puzzle", "Adventure"] }]);
    cards[14].installed_on = Some(date(2026, 9, 25));
    let mut stores = idle_stores();
    stores[4] = store("itch", "itch.io", StoreState::Done, 84, false);
    let mut i = base(cards, stores);
    i.genre_hours = HashMap::new();
    i.lengths_pending = true;
    i
}

fn no_stores() -> FirstRunInput {
    base(vec![], idle_stores())
}

fn store_failed() -> FirstRunInput {
    let mut cards = filler(&[("Steam", "", 812), ("GOG", "gog:", 259)], 1.0);
    place(&mut cards, &heroes());
    let mut stores = idle_stores();
    stores[0] = store("steam", "Steam", StoreState::Done, 812, true);
    stores[1] = store("gog", "GOG", StoreState::Done, 259, true);
    stores[2] = StoreIn { retry_minutes: Some(2), ..store("epic", "Epic", StoreState::Failed, 0, true) };
    base(cards, stores)
}

fn estimates_loading() -> FirstRunInput {
    let mut i = usual();
    for c in i.cards.iter_mut().filter(|c| !c.started && c.id != "1135690") {
        c.target_hours = None;
    }
    i.lengths_pending = true;
    i
}

/// A 60-game library on the lighting step: the stores still sending games, its covers being stored, then all of it in.
fn wall(state: first_run::ImportState) -> FirstRunInput {
    let mut cards = filler(&[("Steam", "", 40), ("GOG", "gog:", 12), ("Epic", "epic:", 8)], 1.0);
    place(&mut cards, &heroes());
    let reading = state == first_run::ImportState::Reading;
    let mut stores = idle_stores();
    stores[0] = store("steam", "Steam", StoreState::Done, 40, true);
    stores[1] = store("gog", "GOG", if reading { StoreState::Importing } else { StoreState::Done }, 12, true);
    stores[2] = store("epic", "Epic", if reading { StoreState::Importing } else { StoreState::Done }, 8, true);
    for (i, c) in cards.iter_mut().enumerate() {
        c.cover_stored = state == first_run::ImportState::Done || i % 11 < 4;
    }
    let mut input = base(cards, stores);
    input.covers_filling = state != first_run::ImportState::Done;
    input
}

fn scenes() -> Vec<(&'static str, FirstRunInput)> {
    use first_run::ImportState;
    vec![
        ("usual", usual()),
        ("huge", huge()),
        ("tiny", tiny()),
        ("no_hours", no_hours()),
        ("no_stores", no_stores()),
        ("store_failed", store_failed()),
        ("estimates_loading", estimates_loading()),
        ("wall_reading", wall(ImportState::Reading)),
        ("wall_covers", wall(ImportState::Covers)),
        ("wall_done", wall(ImportState::Done)),
    ]
}

/// The sources a scene's stores imply: connected where the store answered.
fn sources_for(input: &FirstRunInput) -> SourcesIn {
    let sources = input.stores.iter().map(|s| SourceIn { id: s.id.clone(), name: s.name.clone(), connected: s.has_data(), games: s.count, library_games: s.count, ..SourceIn::default() }).collect();
    SourcesIn { sources, folder_allowed: true, ..SourcesIn::default() }
}

fn src(id: &str) -> SourceIn {
    SourceIn { id: id.into(), ..SourceIn::default() }
}

fn up(id: &str, games: u32) -> SourceIn {
    SourceIn { id: id.into(), connected: true, games, ..SourceIn::default() }
}

fn dropbox() -> FolderIn {
    FolderIn { provider: "Dropbox".into(), path: "~/Dropbox/Moth".into(), chosen: false }
}

/// The two source screens, one scene per frame of requests 01 and 02. The page adds the states the
/// machine cannot see (offline, the Deck, the profile-name field) on top of these.
fn source_scenes() -> Vec<(&'static str, SourcesIn)> {
    let scene = |sources: Vec<SourceIn>| SourcesIn { sources, folder_allowed: true, ..SourcesIn::default() };
    let steam_up = SourceIn { account: Some("Mira".into()), ..up("steam", 1032) };
    let mut with_folder = scene(vec![]);
    with_folder.folder = Some(dropbox());
    let mut chosen = with_folder.clone();
    chosen.folder = Some(FolderIn { chosen: true, ..dropbox() });
    let mut nearby = scene(vec![up("steam", 1032)]);
    nearby.nearby = vec![NearbyIn { name: "Mira's phone".into() }];
    vec![
        ("idle", scene(vec![])),
        ("waiting", scene(vec![SourceIn { connecting: true, ..src("steam") }])),
        ("connected", scene(vec![steam_up.clone(), up("epic", 214), up("gog", 296)])),
        ("importing", scene(vec![SourceIn { importing: true, ..up("steam", 412) }])),
        ("failed", scene(vec![SourceIn { last_error: Some("The sign-in did not finish".into()), ..src("epic") }])),
        ("locked", scene(vec![SourceIn { locked: true, ..src("epic") }])),
        ("private", scene(vec![SourceIn { private_games: true, ..up("steam", 0) }])),
        ("other_connected", scene(vec![steam_up, up("itch", 84), up("xbox", 120), up("playstation", 64), up("nintendo", 18)])),
        ("other_off", scene(vec![SourceIn { off_by_user: true, ..up("playstation", 64) }])),
        ("other_moth_off", scene(vec![SourceIn { off_by_moth: true, ..up("playstation", 64) }])),
        ("other_folder", with_folder),
        ("other_folder_chosen", chosen),
        ("other_nearby", nearby),
    ]
}

/// The words every screen shares; `desktop` adds the Steam library step to the dot rows (the phone fixture takes `shared_phone`).
fn shared(lang: Lang, desktop: bool) -> Value {
    serde_json::to_value(first_run::shared_copy(lang, desktop)).unwrap()
}

/// The phone's paired scenes: a phone whose library comes over from Mira's PC (Steam, Epic, GOG and PlayStation there,
/// nothing connected on the phone), just paired, while games arrive, and once done. The Sync step and the stores step read them.
fn phone_scenes() -> Vec<(&'static str, FirstRunInput, SourcesIn)> {
    use first_run::{PairedIn, PeerIn};
    use crate::pairing::preview::DeviceKind;
    let at = |syncing: bool, last_seen: Option<i64>, name_from: bool| PairedIn {
        peer: PeerIn { name: "Mira's PC".into(), kind: DeviceKind::Pc, os: "Linux".into(), last_seen_secs: last_seen },
        this_name: "Mira's phone".into(),
        this_os: "Android".into(),
        syncing,
        name_from: name_from.then(|| "Mira's PC".into()),
        avatar_from: name_from.then(|| "Mira's PC".into()),
    };
    let library = |n: usize| {
        let mut cards = filler(&[("Steam", "", n * 812 / 1287), ("GOG", "gog:", n * 296 / 1287), ("Epic", "epic:", n * 179 / 1287)], 1.0);
        if cards.len() > 8 {
            place(&mut cards, &heroes());
        }
        cards
    };
    let synced = |cards: &[CardIn], paired: PairedIn| {
        let count = |store: &str| cards.iter().filter(|c| c.store == store).count() as u32;
        let s = |id: &str, n: u32| SourceIn { id: id.into(), library_games: n, ..SourceIn::default() };
        let ps = if cards.is_empty() { 0 } else { 64 };
        SourcesIn { sources: vec![s("steam", count("Steam")), s("epic", count("Epic")), s("gog", count("GOG")), s("itch", 0), s("xbox", 0), s("playstation", ps), s("nintendo", 0)], paired: Some(paired), ..SourcesIn::default() }
    };
    let scene = |n: usize, paired: PairedIn| {
        let cards = library(n);
        let sources = synced(&cards, paired);
        let mut input = base(cards, vec![]);
        input.hours_per_week = if n == 0 { 8.0 } else { 12.0 };
        (input, sources)
    };
    let (a, b) = scene(0, at(true, Some(1), false));
    let (c, d) = scene(412, at(true, Some(1), false));
    let (e, f) = scene(1287, at(false, Some(3), true));
    vec![("phone_paired", a, b), ("phone_syncing", c, d), ("phone_synced", e, f)]
}

/// The Evenings screen for every hours a week the stepper can reach, week starting Monday.
fn evenings_by_hours(lang: Lang) -> Value {
    let all: serde_json::Map<String, Value> = (crate::onboarding::GOAL_MIN..=crate::onboarding::GOAL_MAX).map(|h| (h.to_string(), json!(first_run::evenings(lang, f64::from(h), "monday")))).collect();
    Value::Object(all)
}

fn render(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).unwrap() + "\n"
}

fn all_rendered() -> Vec<(String, String)> {
    rendered_in(Lang::English)
}

fn rendered_in(lang: Lang) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = scenes().iter().map(|(name, input)| ((*name).to_string(), render(&first_run::build(lang, input, &sources_for(input))))).collect();
    for (name, input, sources) in phone_scenes() {
        out.push((name.to_string(), render(&first_run::build(lang, &input, &sources))));
    }
    for (name, sources) in source_scenes() {
        out.push((format!("sources_{name}"), render(&json!({ "stores": first_run::stores_screen(lang, &sources), "sources": first_run::sources_screen(lang, &sources) }))));
    }
    out.push(("shared".into(), render(&shared(lang, true))));
    out.push(("shared_phone".into(), render(&shared(lang, false))));
    out.push(("evenings".into(), render(&evenings_by_hours(lang))));
    out.push(("step_order".into(), render(&first_run::Step::BY_ORDINAL)));
    out
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/first_run")
}

fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => o.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

#[test]
fn write_first_run_language_scenes() {
    for code in crate::fixture_library::scene_langs() {
        let lang = Lang::from_code(code).unwrap();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/i18n").join(code);
        fs::create_dir_all(&dir).unwrap();
        for (name, text) in rendered_in(lang) {
            if name == "usual" || name == "shared" || name == "shared_phone" || name == "evenings" || name.starts_with("sources_") || name.starts_with("phone_") {
                fs::write(dir.join(format!("first_run-{name}.json")), text).unwrap();
            }
        }
    }
}

#[test]
fn write_first_run_scenes() {
    fs::create_dir_all(dir()).unwrap();
    for (name, text) in all_rendered() {
        fs::write(dir().join(format!("{name}.json")), text).unwrap();
    }
}

#[test]
fn the_fixtures_are_byte_stable() {
    assert_eq!(all_rendered(), all_rendered());
}

#[test]
fn no_generated_string_shouts_or_blames() {
    const BLAME: [&str; 8] = ["wasted", "waste of", "shame", "pile", "guilt", "debt", "lazy", "ashamed"];
    for (name, text) in all_rendered() {
        let mut found = vec![];
        strings(&serde_json::from_str::<Value>(&text).unwrap(), &mut found);
        assert!(!found.is_empty(), "{name} has strings");
        for s in found {
            let lower = s.to_lowercase();
            assert!(!s.contains('!'), "{name}: exclamation mark in {s:?}");
            assert!(!BLAME.iter().any(|w| lower.contains(w)), "{name}: blame word in {s:?}");
        }
    }
}

#[test]
fn every_estimate_says_about_a_tilde_or_estimate() {
    for (name, input) in scenes() {
        let v = first_run::build(Lang::English, &input, &sources_for(&input));
        if let Some(r) = &v.reveal {
            let sentences: Vec<&str> = r.pace.split(". ").collect();
            for s in sentences.iter().filter(|s| s.contains("would take")) {
                assert!(s.contains("about"), "{name}: {s}");
            }
        }
        if let Some(t) = &v.first_three {
            for p in &t.picks {
                assert!(p.left_label.starts_with('~') || p.left_label == "Estimating…", "{name}: {}", p.left_label);
            }
            let line = t.plan_line.to_lowercase();
            assert!(line.contains("estimate"), "{name}: {line}");
        }
    }
}

fn view(name: &str) -> first_run::FirstRunView {
    {
        let input = scenes().into_iter().find(|(n, _)| *n == name).unwrap().1;
        first_run::build(Lang::English, &input, &sources_for(&input))
    }
}

#[test]
fn each_case_scene_has_its_own_shape() {
    use first_run::{Case, ImportState};
    let usual = view("usual");
    assert_eq!(usual.case, Case::Usual);
    let r = usual.reveal.as_ref().unwrap();
    assert_eq!(r.big, "1,250 games");
    assert!(r.sub.starts_with("Counted once across Steam, GOG and Epic."));
    assert_eq!(r.stats.len(), 4);
    assert_eq!(r.lit.as_ref().unwrap().name, "Stardew Valley");
    assert_eq!(usual.first_three.as_ref().unwrap().picks.len(), 3);
    assert!(usual.lighting.as_ref().unwrap().shown_note.is_none());

    let huge = view("huge");
    assert_eq!(huge.case, Case::Huge);
    assert_eq!(huge.reveal.as_ref().unwrap().big, "5,012 games");
    assert_eq!(huge.lighting.as_ref().unwrap().shown_note.as_deref(), Some("Showing 600 of 5,012 covers"));
    assert_eq!(huge.lighting.as_ref().unwrap().covers.len(), 600);
    assert!(huge.reveal.as_ref().unwrap().pace.contains("Start here."));

    let tiny = view("tiny");
    assert_eq!(tiny.case, Case::Tiny);
    assert_eq!(tiny.reveal.as_ref().unwrap().stats.len(), 3);

    let nh = view("no_hours");
    assert_eq!(nh.case, Case::NoHours);
    assert!(nh.reveal.as_ref().unwrap().pace.starts_with("itch.io doesn't share play time"));
    assert_eq!(nh.reveal.as_ref().unwrap().lit.as_ref().unwrap().name, "Animal Well");
    assert!(nh.first_three.as_ref().unwrap().picks.iter().all(|p| p.source_line == "installed, never started"));

    let ns = view("no_stores");
    assert_eq!(ns.case, Case::NoStores);
    assert!(ns.reveal.is_none() && ns.lighting.is_none() && ns.first_three.is_none());
    assert_eq!(ns.stores.continue_label, "Continue");
    assert_eq!(ns.no_stores.as_ref().unwrap().action, "Add a game you're playing");

    let sf = view("store_failed");
    assert_eq!(sf.case, Case::StoreFailed);
    assert_eq!(sf.reveal.as_ref().unwrap().note.as_deref(), Some("Epic didn't answer. Epic's games are added when it's back, about 2 minutes from now."));
    assert!(sf.reveal.as_ref().unwrap().sub.starts_with("From Steam and GOG so far."));

    let el = view("estimates_loading");
    assert_eq!(el.case, Case::EstimatesLoading);
    let picks = &el.first_three.as_ref().unwrap().picks;
    assert!(picks.iter().any(|p| p.left_label == "Estimating…"));
    assert!(picks.iter().any(|p| p.left_label.starts_with('~')));
    assert!(el.first_three.as_ref().unwrap().plan_line.contains("still arriving"));

    let bar = |name: &str| view(name).lighting.unwrap().progress;
    let reading = bar("wall_reading");
    assert_eq!((reading.state, reading.label.as_str(), reading.percent_label), (ImportState::Reading, "Reading your games from Steam, GOG and Epic", None));
    let covers = bar("wall_covers");
    assert_eq!((covers.state, covers.stored, covers.total), (ImportState::Covers, covers.stored, 60));
    assert!(covers.stored > 0 && covers.stored < 60);
    assert_eq!(covers.label_parts.concat(), covers.label);
    assert_eq!(view("wall_covers").lighting.unwrap().title, "Your library is loading");
    let done = bar("wall_done");
    assert_eq!((done.state, done.label.as_str(), done.percent_label.as_deref()), (ImportState::Done, "All 60 games and covers are in", Some("100%")));
    assert_eq!(view("wall_done").lighting.unwrap().title, "Your library is ready");
    assert_eq!(bar("usual").state, ImportState::Covers, "the other scenes show covers still arriving");
}
