use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;

use chrono::NaiveDate;

use crate::estimate::Estimate;
use crate::glow::PullStatus;
use crate::goal::{GameGoal, Length, Mode, Play};
use crate::tonight_view::{build, GoalIn, LiveIn, TonightInput, ViewGame};
use crate::year_view::OwnedSince;

const SILKSONG: &str = "1030300";
const PENTIMENT: &str = "1205520";

fn est(total: f64, played: f64) -> Estimate {
    Estimate { total, left: (total - played).max(0.0), low: total * 0.85, high: total * 1.2, basis: "HowLongToBeat main story".into(), step: None, length: Default::default(), source: Default::default() }
}

fn game(appid: &str, name: &str, played: f64, sessions: u32, total: Option<f64>, quiet: i64) -> ViewGame {
    ViewGame {
        appid: appid.into(),
        name: name.into(),
        store: "Steam".into(),
        played_hours: played,
        session_count: sessions,
        estimate: total.map(|t| est(t, played)),
        days_quiet: Some(quiet),
        hours_last_14_days: if quiet < 14 { played.min(8.0) } else { 0.0 },
        status: PullStatus::Other,
        usual_session_hours: Some(1.4),
        pick_candidate: true,
        ..Default::default()
    }
}

fn wish(appid: &str, name: &str, release_in: i64, main: Option<f64>) -> ViewGame {
    let stores = if release_in % 2 == 0 { vec!["Steam".to_string(), "GOG".to_string()] } else { vec!["Steam".to_string()] };
    ViewGame { wishlist: true, stores, wishlist_added: Some(date(8, 1 + release_in.rem_euclid(27) as u32)), release_in_days: Some(release_in), hltb_main: main, pick_candidate: false, ..game(appid, name, 0.0, 0, main, 0) }
}

fn date(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, m, d).unwrap()
}

/// The handoff's Saturday night (26 Sep 2026, 21:14). Every scene starts here;
/// only the knobs passed to `scene` differ.
fn base() -> TonightInput {
    let mut games = vec![
        ViewGame { playing: true, ..game(SILKSONG, "Hollow Knight: Silksong", 27.3, 13, Some(39.0), 0) },
        game(PENTIMENT, "Pentiment", 3.2, 2, Some(15.0), 9),
        game("632470", "Disco Elysium", 0.0, 0, Some(24.0), 40),
        game("753640", "Outer Wilds", 9.5, 6, Some(18.0), 3),
        game("1086940", "Baldur's Gate 3", 61.0, 28, Some(110.0), 27),
        ViewGame { endless: true, ..game("2379780", "Balatro", 14.0, 12, None, 1) },
        ViewGame { pick_candidate: false, ..game("1283400", "Tunic", 6.5, 5, Some(10.0), 12) },
        ViewGame { pick_candidate: false, ..game("1092790", "Inscryption", 6.0, 4, Some(12.0), 20) },
        ViewGame { pick_candidate: false, ..game("1145360", "Hades", 2.0, 2, Some(22.0), 8) },
        ViewGame { pick_candidate: false, ..game("367520", "Hollow Knight", 31.0, 14, Some(65.0), 71) },
        ViewGame { pick_candidate: false, ..game("1245620", "Elden Ring", 48.0, 20, Some(100.0), 95) },
        ViewGame { pick_candidate: false, owned_since: Some(OwnedSince { date: date(3, 3), before: true }), ..game("1593500", "God of War", 0.0, 0, Some(20.0), 0) },
        ViewGame { pick_candidate: false, owned_since: Some(OwnedSince { date: date(5, 20), before: false }), ..game("1091500", "Cyberpunk 2077", 0.0, 0, Some(26.0), 0) },
        ViewGame { pick_candidate: false, owned_since: Some(OwnedSince { date: date(6, 9), before: false }), ..game("1868140", "Dave the Diver", 0.0, 0, Some(14.0), 0) },
    ];
    games.iter_mut().filter(|g| g.owned_since.is_some()).for_each(|g| g.days_quiet = None);
    let installed = [SILKSONG, PENTIMENT, "753640", "2379780", "1283400", "1092790", "367520", "1593500"];
    games.iter_mut().for_each(|g| g.installed = Some(installed.contains(&g.appid.as_str())));
    games.extend([wish("1145350", "Hades II", -1, Some(26.0)), wish("2769570", "Fable", 150, None), wish("1663850", "Replaced", 34, Some(8.0)), wish("1569580", "Blue Prince", -534, Some(40.0)), wish("1903340", "Clair Obscur: Expedition 33", -520, Some(33.0)), wish("2592160", "Dispatch", -339, Some(9.0))]);
    let day_hours: BTreeMap<_, _> = (15..=20).map(|d| (d, 1.0)).chain([(21, 2.1), (22, 0.6), (23, 3.4), (24, 1.2), (25, 2.6), (26, 0.3)]).map(|(d, h)| (date(9, d), h)).chain((29..=31).map(|d| (date(8, d), 1.25))).chain((1..=13).map(|d| (date(9, d), 1.25))).collect();
    let day_games: BTreeMap<_, _> = [(21, "753640", 2.1), (22, "753640", 0.6), (23, SILKSONG, 3.4), (24, "2379780", 1.2), (25, SILKSONG, 2.6), (26, SILKSONG, 0.3)]
        .into_iter()
        .map(|(d, id, h)| (date(9, d), vec![(id.to_string(), h)]))
        .collect();
    TonightInput {
        lang: crate::i18n::Lang::English,
        dlc: Vec::new(),
        today: date(9, 26),
        hour: 21,
        minute: 14,
        goals_on: true,
        goal_hours: 14.0,
        lanes: 2,
        week_starts_sunday: false,
        games,
        queue: [SILKSONG, PENTIMENT, "632470", "753640", "1086940"].map(String::from).to_vec(),
        live: Some(LiveIn { appid: SILKSONG.into(), paused: false, started_clock: "20:14".into(), source_label: "Steam".into(), played_secs: 5168.0 }),
        elsewhere_appid: None,
        elsewhere_raw_appid: None,
        day_hours,
        day_games,
        total_session_hours: 120.0,
        session_count: 60,
        last_played_appid: Some(SILKSONG.into()),
        reminders: HashMap::new(),
        chosen_label: None,
        goals: Vec::new(),
        recent_hours_per_week: 8.0,
    }
}

#[cfg(test)]
pub(crate) fn tonight_base() -> TonightInput {
    base()
}

/// Tonight's Up next in the sample world, for scenes that reuse it (the Rewind).
pub(crate) fn up_next() -> crate::tonight_view::UpNextView {
    build(&base()).up_next
}

/// One full goal and two others for the recording scene, so the goals panel and the Up next flag can be seen.
fn sample_goals() -> Vec<GoalIn> {
    let goal = |appid: &str, name: &str, target: Option<NaiveDate>, hours: f64, played: f64| GoalIn {
        appid: appid.into(),
        name: name.into(),
        goal: GameGoal { mode: Mode::FinishRun, length: Length::Main, start_day: date(9, 1) },
        target,
        release_name: None,
        length_hours: Some(hours),
        plays: vec![Play { day: date(9, 20), hours: played }],
        live_hours: 0.0,
        first_in_queue: appid == SILKSONG,
    };
    vec![
        goal(SILKSONG, "Hollow Knight: Silksong", Some(date(10, 24)), 39.0, 27.3),
        goal(PENTIMENT, "Pentiment", Some(date(11, 20)), 15.0, 3.2),
        goal("632470", "Disco Elysium", Some(date(12, 15)), 24.0, 6.0),
    ]
}

struct Knobs {
    live: Option<bool>,
    lanes: usize,
    goals: bool,
    pentiment_due: Option<NaiveDate>,
    /// Outer Wilds and Baldur's Gate 3 have no length (HowLongToBeat refused), so the plan leaves them out.
    no_length: bool,
    /// The recording scene after Stop and save: the live session is a saved one, so no number goes down.
    saved: bool,
}

fn scene_input(k: &Knobs) -> TonightInput {
    let mut inp = base();
    inp.lanes = k.lanes;
    if k.goals {
        inp.goals = sample_goals();
    }
    if k.saved {
        save_live(&mut inp);
    }
    match (k.live, inp.live.as_mut()) {
        (Some(paused), Some(l)) => l.paused = paused,
        _ => inp.live = None,
    }
    inp.games.iter_mut().find(|g| g.appid == PENTIMENT).unwrap().due = k.pentiment_due;
    if k.no_length {
        for g in inp.games.iter_mut().filter(|g| g.appid == "753640" || g.appid == "1086940") {
            g.estimate = None;
            g.hltb_main = None;
        }
    }
    if k.goals {
        for goal in &inp.goals {
            if let Some(g) = inp.games.iter_mut().find(|g| g.appid == goal.appid) {
                g.due = g.due.or(goal.target);
            }
        }
    }
    inp
}

fn save_live(inp: &mut TonightInput) {
    let live = inp.live.take().expect("the base scene records Silksong");
    let hours = live.played_secs / 3600.0;
    let game = inp.games.iter_mut().find(|g| g.appid == live.appid).unwrap();
    game.played_hours += hours;
    game.session_count += 1;
    game.hours_last_14_days += hours;
    if let Some(e) = game.estimate.as_mut() {
        *e = est(e.total, game.played_hours);
    }
    *inp.day_hours.entry(inp.today).or_default() += hours;
    inp.day_games.entry(inp.today).or_default().iter_mut().find(|(id, _)| *id == live.appid).unwrap().1 += hours;
    inp.total_session_hours += hours;
    inp.session_count += 1;
    for goal in inp.goals.iter_mut().filter(|g| g.appid == live.appid) {
        goal.plays.push(Play { day: inp.today, hours });
    }
}

fn scene(k: &Knobs) -> String {
    serde_json::to_string_pretty(&build(&scene_input(k))).unwrap() + "\n"
}

/// The recording scene at every pace the slider reaches and every count of games at once, so the dev fixture's
/// plan, credits date and week note follow the slider with the app's own maths.
#[test]
fn write_plan_paces() {
    use crate::tonight_view::{GOAL_MAX_HOURS, GOAL_MIN_HOURS};
    let mut all = serde_json::Map::new();
    for lanes in 1..=crate::plan::MAX_LANES {
        let mut paces = serde_json::Map::new();
        let mut hours = GOAL_MIN_HOURS;
        while hours <= GOAL_MAX_HOURS {
            let mut inp = scene_input(&Knobs { live: Some(false), lanes, goals: true, pentiment_due: None, no_length: false, saved: false });
            inp.goal_hours = hours;
            let view = serde_json::to_value(build(&inp)).unwrap();
            paces.insert((hours as u32).to_string(), serde_json::json!({ "plan": view["plan"], "estimate": view["now"]["game"]["estimate"], "week_note": view["week"]["note"], "week_of": view["week"]["of_label"] }));
            hours += 1.0;
        }
        all.insert(lanes.to_string(), paces.into());
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/plan");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("paces.json"), serde_json::to_string(&all).unwrap() + "\n").unwrap();
    assert!(all["2"]["14"]["plan"]["on_time_hours"].is_number() && all["2"]["14"]["estimate"].is_object());
}

#[test]
fn write_tonight_scenes() {
    let scenes = [
        ("recording", Knobs { live: Some(false), lanes: 2, goals: true, pentiment_due: None, no_length: false, saved: false }),
        ("paused", Knobs { live: Some(true), lanes: 2, goals: false, pentiment_due: None, no_length: false, saved: false }),
        ("idle", Knobs { live: None, lanes: 2, goals: false, pentiment_due: None, no_length: false, saved: false }),
        ("saved", Knobs { live: None, lanes: 2, goals: true, pentiment_due: None, no_length: false, saved: true }),
        ("lanes-1", Knobs { live: Some(false), lanes: 1, goals: false, pentiment_due: None, no_length: false, saved: false }),
        ("lanes-3", Knobs { live: Some(false), lanes: 3, goals: false, pentiment_due: None, no_length: false, saved: false }),
        ("lanes-4", Knobs { live: Some(false), lanes: 4, goals: false, pentiment_due: None, no_length: false, saved: false }),
        ("deadline-late", Knobs { live: Some(false), lanes: 2, goals: false, pentiment_due: Some(date(10, 3)), no_length: false, saved: false }),
        ("no-length", Knobs { live: Some(false), lanes: 2, goals: false, pentiment_due: None, no_length: true, saved: false }),
    ];
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/tonight");
    fs::create_dir_all(&dir).unwrap();
    for (name, knobs) in &scenes {
        fs::write(dir.join(format!("{name}.json")), scene(knobs)).unwrap();
    }
    let coming = serde_json::to_string_pretty(&crate::tonight_view::coming_up_view(&base())).unwrap() + "\n";
    let coming_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/coming_up");
    fs::create_dir_all(&coming_dir).unwrap();
    fs::write(coming_dir.join("view.json"), coming).unwrap();
    let named = |n: &str| -> serde_json::Value { serde_json::from_str(&scene(&scenes.iter().find(|(name, _)| *name == n).unwrap().1)).unwrap() };
    let late = named("deadline-late");
    assert_eq!(late["plan"]["late_count"], 1);
    let missing = named("no-length");
    assert_eq!(missing["plan"]["no_length_games"].as_array().map(Vec::len), Some(2));
}
