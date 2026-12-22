//! Programs the watcher saw running under a games folder but could not match to a game (Phase 12).
//! Pure: sightings in, the next sighting and the Needs-you wording out.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use crate::format::fhm_l;
use crate::i18n::{tr, tr_plural_with, tr_with, Lang};

/// A program seen again within this long continues its run; after a longer gap (Moth was closed, the game quit) a new run starts.
pub const RUN_GAP_SECONDS: i64 = 90;
/// Less than this in total is a flicker, not a question worth asking.
pub const MIN_ASK_MINUTES: f64 = 5.0;
/// The Needs-you inbox shows at most this many, longest-running first.
pub const MAX_ASKED: usize = 8;
pub const NAME_CAP: usize = 120;
pub const HIT_LIMIT: usize = 8;
/// Cap on distinct runs kept per unmatched program, keeping the newest.
pub const MAX_RUNS: usize = 200;
const MIN_RETAINED_RUN_MINUTES: f64 = 1.0;

/// One unbroken run of an unmatched program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub minutes: f64,
}

/// Everything Moth remembers about one unmatched program. `run_*` is its latest unbroken run; `runs` holds every run.
#[derive(Debug, Clone, PartialEq)]
pub struct Sighting {
    pub key: String,
    pub name: String,
    pub example_cmdline: String,
    pub first_seen: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
    pub minutes_seen: f64,
    pub run_start: DateTime<Utc>,
    pub run_end: DateTime<Utc>,
    pub run_minutes: f64,
    pub runs: Vec<Run>,
}

/// What a watcher poll at `now` adds: another `poll_minutes` of the same run, or the first minutes of a new one.
pub fn advance(prev: Option<&Sighting>, key: &str, cmdline: &str, now: DateTime<Utc>, poll_minutes: f64) -> Sighting {
    let poll_end = now + Duration::milliseconds((poll_minutes * 60_000.0).round() as i64);
    let Some(p) = prev else {
        return Sighting {
            key: key.to_string(),
            name: display_name(key),
            example_cmdline: cmdline.to_string(),
            first_seen: now,
            last_seen: now,
            minutes_seen: poll_minutes,
            run_start: now,
            run_end: poll_end,
            run_minutes: poll_minutes,
            runs: vec![Run { start: now, end: poll_end, minutes: poll_minutes }],
        };
    };
    let continues = now >= p.last_seen && (now - p.last_seen).num_seconds() <= RUN_GAP_SECONDS;
    let mut runs = p.runs.clone();
    if runs.is_empty() && p.run_minutes > 0.0 {
        runs.push(Run { start: p.run_start, end: p.run_end, minutes: p.run_minutes });
    }
    let run_end = if continues { p.run_end.max(poll_end) } else { poll_end };
    if continues {
        if let Some(active) = runs.iter_mut().rfind(|r| r.start == p.run_start) {
            active.end = active.end.max(poll_end);
            active.minutes += poll_minutes;
        } else {
            runs.push(Run { start: p.run_start, end: run_end, minutes: p.run_minutes + poll_minutes });
        }
    } else {
        runs.retain(|r| r.minutes + 1e-6 >= MIN_RETAINED_RUN_MINUTES && r.end > r.start);
        runs.push(Run { start: now, end: poll_end, minutes: poll_minutes });
        if runs.len() > MAX_RUNS {
            let excess = runs.len() - MAX_RUNS;
            runs.drain(..excess);
        }
    }
    Sighting {
        last_seen: now,
        minutes_seen: p.minutes_seen + poll_minutes,
        run_start: if continues { p.run_start } else { now },
        run_end,
        run_minutes: if continues { p.run_minutes + poll_minutes } else { poll_minutes },
        runs,
        ..p.clone()
    }
}

/// The folder's own name: `/games/Heroic/Cool Game` is "Cool Game".
pub fn display_name(key: &str) -> String {
    let last = key.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("").trim();
    let name = if last.is_empty() { key.trim() } else { last };
    name.chars().take(NAME_CAP).collect()
}

/// What the view needs of one sighting.
#[derive(Debug, Clone, PartialEq)]
pub struct Unmatched {
    pub id: String,
    pub name: String,
    pub minutes_seen: f64,
    pub saved_minutes: f64,
    pub runs: usize,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UnmatchedItem {
    pub id: String,
    pub name: String,
    /// "Moth saw Cool Game running for 2h. Which game is it?"
    pub title: String,
    /// Where it was found.
    pub sub: String,
    pub add_label: String,
    pub ignore_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UnmatchedView {
    pub items: Vec<UnmatchedItem>,
}

pub fn view(lang: Lang, found: &[Unmatched]) -> UnmatchedView {
    let mut asked: Vec<&Unmatched> = found.iter().filter(|u| u.minutes_seen >= MIN_ASK_MINUTES).collect();
    asked.sort_by(|a, b| b.minutes_seen.total_cmp(&a.minutes_seen).then_with(|| a.id.cmp(&b.id)));
    let items = asked.into_iter().take(MAX_ASKED).map(|u| item(lang, u)).collect();
    UnmatchedView { items }
}

fn item(lang: Lang, u: &Unmatched) -> UnmatchedItem {
    UnmatchedItem {
        id: u.id.clone(),
        name: u.name.clone(),
        title: tr_with(lang, "Moth saw {} running for {}. Which game is it?", &[&u.name, &fhm_l(lang, u.minutes_seen / 60.0)]),
        sub: sub_line(lang, u),
        add_label: tr(lang, "Add"),
        ignore_label: tr(lang, "Ignore"),
    }
}

fn sub_line(lang: Lang, u: &Unmatched) -> String {
    if u.saved_minutes >= 1.0 && u.minutes_seen - u.saved_minutes >= 1.0 {
        tr_with(lang, "Found in {} · adding saves {}", &[&u.id, &fhm_l(lang, u.saved_minutes / 60.0)])
    } else if u.runs > 1 {
        tr_plural_with(lang, u.runs as i64, "Found in {2} · adding saves 1 session", "Found in {2} · adding saves {1} sessions", &[&u.id])
    } else {
        tr_with(lang, "Found in {}", &[&u.id])
    }
}

/// The answer: an existing game, or a new one by name.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UnmatchedGame {
    ExistingGame { appid: String },
    NewGame { name: String },
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UnmatchedHit {
    pub appid: String,
    pub name: String,
    /// Said when choosing this game replaces the folder Moth already watches for it.
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct UnmatchedPicker {
    pub title: String,
    pub body: String,
    pub placeholder: String,
    pub query: String,
    pub hits: Vec<UnmatchedHit>,
    /// The typed name as a new game; `None` when nothing is typed.
    pub new_game_name: Option<String>,
    pub new_game_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub appid: String,
    pub name: String,
    pub has_folder: bool,
}

pub fn picker(lang: Lang, name: &str, query: &str, hits: &[Candidate]) -> UnmatchedPicker {
    let typed: String = query.trim().chars().take(NAME_CAP).collect();
    UnmatchedPicker {
        title: tr_with(lang, "Which game is {}?", &[name]),
        body: tr(lang, "Moth will record it whenever it runs from now on, and keeps the time it already saw."),
        placeholder: tr(lang, "Search your games"),
        query: query.to_string(),
        hits: hits
            .iter()
            .take(HIT_LIMIT)
            .map(|c| UnmatchedHit {
                appid: c.appid.clone(),
                name: c.name.clone(),
                note: c.has_folder.then(|| tr(lang, "Moth already uses another folder for this game; this replaces it")),
            })
            .collect(),
        new_game_label: (!typed.is_empty()).then(|| tr_with(lang, "Add as new game: {}", &[&typed])),
        new_game_name: (!typed.is_empty()).then_some(typed),
    }
}

pub fn added_toast(lang: Lang, game: &str, saved_minutes: Option<f64>) -> String {
    match saved_minutes {
        Some(m) => tr_with(lang, "Added {} and saved {} of play.", &[game, &fhm_l(lang, m / 60.0)]),
        None => tr_with(lang, "Added {}. Moth will record it from now on.", &[game]),
    }
}

pub fn ignored_toast(lang: Lang, name: &str) -> String {
    tr_with(lang, "Ignoring {}.", &[name])
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLL: f64 = 10.0 / 60.0;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    #[test]
    fn a_run_keeps_its_real_start_and_ends_one_poll_after_the_last_sighting() {
        let t0 = at("2026-10-14T20:00:00Z");
        let mut s = advance(None, "/g/Cool Game", "cool.exe", t0, POLL);
        for i in 1..6 {
            s = advance(Some(&s), "/g/Cool Game", "cool.exe", t0 + Duration::seconds(10 * i), POLL);
        }
        assert_eq!((s.run_start, s.run_end), (t0, t0 + Duration::seconds(60)));
        assert!((s.run_minutes - 1.0).abs() < 1e-9 && (s.minutes_seen - 1.0).abs() < 1e-9);
        assert_eq!(s.runs.len(), 1);
        assert_eq!((s.runs[0].start, s.runs[0].end), (t0, t0 + Duration::seconds(60)));
        assert_eq!((s.first_seen, s.last_seen, s.name.as_str()), (t0, t0 + Duration::seconds(50), "Cool Game"));
    }

    #[test]
    fn a_long_gap_starts_a_new_run_and_keeps_every_run() {
        let t0 = at("2026-10-14T20:00:00Z");
        let mut first = advance(None, "/g/x", "x", t0, POLL);
        for i in 1..6 {
            first = advance(Some(&first), "/g/x", "x", t0 + Duration::seconds(10 * i), POLL);
        }
        let later = t0 + Duration::hours(3);
        let s = advance(Some(&first), "/g/x", "other", later, POLL);
        assert_eq!((s.run_start, s.first_seen, s.example_cmdline.as_str()), (later, t0, "x"));
        assert!((s.run_minutes - POLL).abs() < 1e-9 && (s.minutes_seen - (1.0 + POLL)).abs() < 1e-9);
        assert_eq!(s.runs.len(), 2);
        assert_eq!((s.runs[0].start, s.runs[1].start), (t0, later));
    }

    #[test]
    fn names_come_from_the_last_folder_and_are_capped() {
        assert_eq!(display_name("/games/Heroic/Cool Game/"), "Cool Game");
        assert_eq!(display_name("S:\\games\\Thing"), "Thing");
        assert_eq!(display_name("loose"), "loose");
        assert_eq!(display_name(&"x".repeat(500)).chars().count(), NAME_CAP);
    }

    #[test]
    fn the_inbox_asks_about_real_programs_longest_first_and_skips_flickers() {
        let u = |id: &str, m: f64| Unmatched { id: id.into(), name: display_name(id), minutes_seen: m, saved_minutes: m, runs: 1 };
        let v = view(Lang::English, &[u("/g/Brief", 1.0), u("/g/Short", 20.0), u("/g/Long", 125.0)]);
        let titles: Vec<&str> = v.items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Moth saw Long running for 2h 5m. Which game is it?", "Moth saw Short running for 20m. Which game is it?"]);
        assert_eq!((v.items[0].add_label.as_str(), v.items[0].ignore_label.as_str(), v.items[0].sub.as_str()), ("Add", "Ignore", "Found in /g/Long"));
        let many: Vec<Unmatched> = (0..20).map(|i| u(&format!("/g/G{i}"), 10.0 + i as f64)).collect();
        assert_eq!(view(Lang::English, &many).items.len(), MAX_ASKED);
        let multi = view(Lang::English, &[Unmatched { id: "/g/Two".into(), name: "Two".into(), minutes_seen: 90.0, saved_minutes: 90.0, runs: 3 }]);
        assert_eq!(multi.items[0].sub, "Found in /g/Two · adding saves 3 sessions");
        let legacy = view(Lang::English, &[Unmatched { id: "/g/Old".into(), name: "Old".into(), minutes_seen: 90.0, saved_minutes: 30.0, runs: 1 }]);
        assert_eq!(legacy.items[0].sub, "Found in /g/Old · adding saves 30m");
    }

    #[test]
    fn the_picker_offers_the_typed_name_as_a_new_game_and_warns_about_replacing_a_folder() {
        let hits = [Candidate { appid: "7".into(), name: "Hades".into(), has_folder: true }, Candidate { appid: "8".into(), name: "Hades II".into(), has_folder: false }];
        let p = picker(Lang::English, "hades", "  Hades ", &hits);
        assert_eq!((p.new_game_name.as_deref(), p.new_game_label.as_deref()), (Some("Hades"), Some("Add as new game: Hades")));
        assert!(p.hits[0].note.is_some() && p.hits[1].note.is_none());
        assert!(picker(Lang::English, "x", "   ", &[]).new_game_name.is_none());
    }

    #[test]
    fn the_answer_deserializes_by_kind() {
        let g: UnmatchedGame = serde_json::from_str(r#"{"kind":"existing_game","appid":"10"}"#).unwrap();
        assert_eq!(g, UnmatchedGame::ExistingGame { appid: "10".into() });
        let g: UnmatchedGame = serde_json::from_str(r#"{"kind":"new_game","name":"Hades"}"#).unwrap();
        assert_eq!(g, UnmatchedGame::NewGame { name: "Hades".into() });
        assert!(serde_json::from_str::<UnmatchedGame>(r#"{"kind":"other"}"#).is_err());
    }

    #[test]
    fn toasts_say_what_was_saved() {
        assert_eq!(added_toast(Lang::English, "Hades", Some(90.0)), "Added Hades and saved 1h 30m of play.");
        assert_eq!(added_toast(Lang::English, "Hades", None), "Added Hades. Moth will record it from now on.");
        assert_eq!(ignored_toast(Lang::English, "Hades"), "Ignoring Hades.");
    }

    #[test]
    fn advance_guards_backward_clock_jumps_prunes_short_runs_and_caps_run_count() {
        let t0 = DateTime::parse_from_rfc3339("2026-10-15T12:00:00Z").unwrap().with_timezone(&Utc);
        let s1 = advance(None, "/g/Game", "game.exe", t0, 0.2);
        // A backward clock jump starts a new run rather than pulling last.end backward, and prunes the 0.2m prior flicker.
        let s2 = advance(Some(&s1), "/g/Game", "game.exe", t0 - Duration::seconds(30), 2.0);
        assert_eq!(s2.runs.len(), 1);
        assert!(s2.runs[0].end > s2.runs[0].start);
        let mut s = s2;
        for i in 1..=(MAX_RUNS + 10) {
            let t = t0 + Duration::minutes((i as i64) * 10);
            s = advance(Some(&s), "/g/Game", "game.exe", t, 2.0);
        }
        assert_eq!(s.runs.len(), MAX_RUNS);
    }

    #[test]
    fn write_unmatched_fixture() {
        let u = |id: &str, seen: f64, saved: f64, runs: usize| Unmatched { id: id.into(), name: display_name(id), minutes_seen: seen, saved_minutes: saved, runs };
        let v = view(Lang::English, &[u("/home/mira/Games/Heroic/Tunic", 125.0, 125.0, 1), u("/home/mira/Games/Itch/Unpacking", 35.0, 35.0, 1)]);
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/unmatched");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("view.json"), serde_json::to_string_pretty(&v).unwrap() + "\n").unwrap();
        for code in crate::fixture_library::scene_langs() {
            let v = view(Lang::from_code(code).unwrap(), &[u("/home/mira/Games/Heroic/Tunic", 125.0, 125.0, 1), u("/home/mira/Games/Itch/Unpacking", 35.0, 35.0, 1)]);
            let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/i18n").join(code);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("unmatched.json"), serde_json::to_string_pretty(&v).unwrap() + "\n").unwrap();
        }
    }
}
