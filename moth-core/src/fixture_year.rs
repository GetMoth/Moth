//! Writes the Year scenes the dev fixture serves (app/src/api/fixtures/year).
//! Same sample world as `fixture_scenes` and `fixture_library`: the handoff's
//! Saturday night, 26 Sep 2026, with a full sample year behind it, plus a
//! thin two-week history that exercises the honest-data rules.

use std::fs;
use std::path::PathBuf;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};

use crate::placement::{delta_id, group_key};
use crate::year_view::{build, Acquired, UntrackedIn, UntrackedState, YearGame, YearInput, YearQuery, YearSession, YearWindow};

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as f64 / (1u64 << 31) as f64
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next() * items.len() as f64) as usize % items.len()]
    }
}

const SILKSONG: &str = "1030300";
const ZZZ: &str = "local:zzz";

/// appid, name, genres, endless, finished on, set aside, dropped, hours from before Moth.
type Spec = (&'static str, &'static str, &'static [&'static str], bool, Option<(u32, u32)>, bool, bool, f64);

const GAMES: [Spec; 17] = [
    ("1145360", "Hades", &["Roguelike", "Action"], false, Some((2, 22)), false, false, 0.0),
    ("588650", "Dead Cells", &["Roguelike", "Action"], false, None, false, true, 0.0),
    ("1092790", "Inscryption", &["Card Game", "Puzzle"], false, Some((4, 30)), false, false, 0.0),
    ("753640", "Outer Wilds", &["Adventure", "Indie"], false, None, false, false, 0.0),
    ("1868140", "Dave the Diver", &["Adventure", "Simulation"], false, None, true, false, 0.0),
    ("413150", "Stardew Valley", &["Simulation", "Indie"], true, None, false, false, 120.0),
    (ZZZ, "Zenless Zone Zero", &["Action", "RPG"], true, None, false, false, 0.0),
    (SILKSONG, "Hollow Knight: Silksong", &["Platformer", "Action"], false, None, false, false, 0.0),
    ("292030", "The Witcher 3: Wild Hunt", &["RPG"], false, None, false, false, 40.0),
    ("653530", "Return of the Obra Dinn", &["Puzzle", "Adventure"], false, Some((6, 21)), false, false, 0.0),
    ("548430", "Deep Rock Galactic", &["Action", "Co-op"], true, None, false, false, 60.0),
    ("2379780", "Balatro", &["Roguelike", "Card Game"], true, None, false, false, 20.0),
    ("367520", "Hollow Knight", &["Platformer", "Action"], false, Some((3, 28)), false, false, 0.0),
    ("1497440", "Cocoon", &["Adventure", "Puzzle"], false, Some((4, 10)), false, false, 0.0),
    ("813230", "Animal Well", &["Adventure", "Puzzle"], false, Some((5, 18)), false, false, 0.0),
    ("504230", "Celeste", &["Platformer", "Indie"], false, None, true, false, 30.0),
    ("553420", "Tunic", &["Adventure", "Indie"], false, Some((9, 19)), false, false, 0.0),
];

const MONTH_MAIN: [&str; 9] = ["1145360", "1145360", "588650", "1092790", "753640", "1868140", "413150", ZZZ, SILKSONG];
const OLDER: [&str; 5] = ["413150", "548430", "292030", "2379780", "504230"];

struct Builder {
    rng: Rng,
    next_id: i64,
    sessions: Vec<YearSession>,
}

impl Builder {
    fn add(&mut self, appid: &str, start: NaiveDateTime, minutes: f64, kind: &str, device: &str) {
        self.next_id += 1;
        let end = start + Duration::seconds((minutes * 60.0) as i64);
        self.sessions.push(YearSession {
            id: self.next_id,
            appid: appid.into(),
            start,
            end: Some(end),
            minutes: (minutes * 10.0).round() / 10.0,
            kind: kind.into(),
            source: (kind != "auto").then(|| kind.to_string()),
            device: device.into(),
            store: store_for(appid).into(),
            edited: false,
            recovered: false,
            clock_off: None,
        });
    }

    fn evening(&mut self, day: NaiveDate, appid: &str, last: Option<NaiveDateTime>) {
        let hour = if self.rng.next() < 0.78 { 19 + (self.rng.next() * 4.0) as u32 } else { 13 + (self.rng.next() * 5.0) as u32 };
        let minutes = 40.0 + self.rng.next().powf(1.1) * 170.0;
        let mut start = day.and_hms_opt(hour, (self.rng.next() * 59.0) as u32, 0).unwrap();
        if let Some(limit) = last {
            if start + Duration::minutes(minutes as i64) > limit {
                start = limit - Duration::minutes(minutes as i64 + 5);
            }
        }
        self.add(appid, start, minutes, "auto", "PC");
    }

    fn phone(&mut self, day: NaiveDate) {
        let start = day.and_hms_opt(8, 5 + (self.rng.next() * 30.0) as u32, 0).unwrap();
        let minutes = 12.0 + self.rng.next() * 14.0;
        self.add(ZZZ, start, minutes, "auto", "Phone");
    }
}

fn year_2026(b: &mut Builder, until: NaiveDateTime) {
    let mut day = date(2026, 1, 1);
    while day <= until.date() {
        let main = MONTH_MAIN[(day.month0() as usize).min(8)];
        if b.rng.next() < 0.69 {
            for _ in 0..(1 + (b.rng.next() * 1.6) as usize) {
                let game = if b.rng.next() < 0.6 { main } else { b.rng.pick(&GAMES).0 };
                let limit = (day == until.date()).then_some(until);
                b.evening(day, game, limit);
            }
        }
        if day.month() >= 6 && b.rng.next() < 0.45 && day < until.date() {
            b.phone(day);
        }
        day += Duration::days(1);
    }
}

fn year_2025(b: &mut Builder) {
    let mut day = date(2025, 1, 1);
    while day <= date(2025, 12, 31) {
        if b.rng.next() < 0.62 {
            let game = *b.rng.pick(&OLDER);
            b.evening(day, game, None);
        }
        day += Duration::days(1);
    }
}

/// Games nobody has opened yet: they feed Taste's backlog and Collection's shelf.
type Unopened = (&'static str, &'static str, &'static [&'static str], f64, i32, (u32, u32));

const BACKLOG: [Unopened; 6] = [
    ("1245620", "Elden Ring", &["Action", "RPG"], 60.0, 2022, (2, 14)),
    ("1627720", "Lies of P", &["Action", "RPG"], 28.0, 2023, (3, 30)),
    ("1091500", "Cyberpunk 2077", &["RPG", "Action"], 26.0, 2020, (6, 11)),
    ("814380", "Sekiro: Shadows Die Twice", &["Action", "Adventure"], 30.0, 2019, (8, 2)),
    ("1205520", "Pentiment", &["Adventure", "RPG"], 15.0, 2022, (9, 5)),
    ("632470", "Disco Elysium", &["RPG"], 24.0, 2019, (9, 10)),
];

fn store_for(appid: &str) -> &'static str {
    match appid {
        "292030" | "504230" | "813230" => "GOG",
        "1868140" => "Epic",
        ZZZ => "Local",
        _ => "Steam",
    }
}

/// HowLongToBeat main hours, Steam release year and the day a later sync first saw the game.
type Extra = (Option<f64>, Option<i32>, Option<(u32, u32)>);

fn extra(appid: &str) -> Extra {
    match appid {
        "1145360" => (Some(22.0), Some(2020), None),
        "588650" => (Some(25.0), Some(2018), None),
        "1092790" => (Some(12.0), Some(2021), Some((2, 1))),
        "753640" => (Some(14.0), Some(2019), Some((6, 3))),
        "1868140" => (Some(13.0), Some(2023), Some((7, 9))),
        "413150" => (None, Some(2016), None),
        SILKSONG => (Some(27.0), Some(2025), Some((9, 4))),
        "292030" => (Some(51.0), Some(2015), None),
        "653530" => (Some(9.0), Some(2018), Some((5, 20))),
        "548430" => (None, Some(2020), None),
        "2379780" => (None, Some(2024), None),
        "367520" => (Some(27.0), Some(2017), None),
        "1497440" => (Some(5.5), Some(2023), Some((4, 5))),
        "813230" => (Some(6.0), Some(2024), Some((4, 2))),
        "504230" => (Some(8.0), Some(2018), None),
        "553420" => (Some(14.0), Some(2022), Some((3, 14))),
        _ => (None, None, None),
    }
}

/// How far past (or under) HowLongToBeat's main time each 2026 finish ran.
fn finish_pace(appid: &str) -> Option<f64> {
    match appid {
        "1145360" => Some(0.08),
        "1092790" => Some(-0.06),
        "653530" => Some(0.31),
        "367520" => Some(-0.02),
        "1497440" => Some(0.12),
        "813230" => Some(-0.22),
        "553420" => Some(0.05),
        _ => None,
    }
}

fn tags_of(appid: &str) -> Vec<String> {
    let t: &[&str] = match appid {
        "1145360" | "588650" | "367520" | "504230" => &["Hand-drawn", "Metroidvania"],
        "1092790" | "653530" | "1497440" => &["Short and dense", "Mystery"],
        "548430" => &["Co-op nights"],
        _ => &[],
    };
    t.iter().map(|x| x.to_string()).collect()
}

fn acquired(b: &Builder, appid: &str, when: Option<(u32, u32)>, year: i32) -> Acquired {
    let Some((m, d)) = when else { return if appid == ZZZ { Acquired::Unknown } else { Acquired::AlreadyHad } };
    let listed = date(year, m, d);
    let first = b.sessions.iter().filter(|s| s.appid == appid).map(|s| s.start.date()).min();
    Acquired::Added(first.map_or(listed, |f| listed.min(f - Duration::days(3 + (listed.day() as i64) % 5))))
}

fn games(b: &Builder, finished_year: i32) -> Vec<YearGame> {
    let mut out: Vec<YearGame> = GAMES
        .iter()
        .map(|(appid, name, genres, endless, finished, aside, dropped, before)| {
            let recorded: f64 = b.sessions.iter().filter(|s| s.appid == *appid).map(|s| s.minutes / 60.0).sum();
            let (hltb_main, release_year, added) = extra(appid);
            let hltb_main = finish_pace(appid).map_or(hltb_main, |d| Some(((recorded + before) / (1.0 + d) * 2.0).round() / 2.0));
            YearGame {
                appid: appid.to_string(),
                name: name.to_string(),
                genres: genres.iter().map(|g| g.to_string()).collect(),
                endless: *endless,
                finished_on: finished.map(|(m, d)| date(finished_year, m, d)),
                finished_before_moth: false,
                set_aside: *aside,
                dropped: *dropped,
                lifetime_hours: recorded + before,
                hours_left: None,
                playing: matches!(*appid, SILKSONG | "753640"),
                stores: vec![store_for(appid).to_string()],
                hltb_main,
                release_year,
                acquired: acquired(b, appid, added, finished_year),
                tags: tags_of(appid),
            }
        })
        .collect();
    out.extend(BACKLOG.iter().map(|(appid, name, genres, hltb, release, added)| YearGame {
        appid: appid.to_string(),
        name: name.to_string(),
        genres: genres.iter().map(|g| g.to_string()).collect(),
        stores: vec!["Steam".into()],
        hltb_main: Some(*hltb),
        release_year: Some(*release),
        acquired: Acquired::Added(date(finished_year, added.0, added.1)),
        ..Default::default()
    }));
    out
}

pub(crate) fn full_year(query: YearQuery) -> YearInput {
    let mut b = Builder { rng: Rng(7), next_id: 0, sessions: vec![] };
    year_2025(&mut b);
    year_2026(&mut b, date(2026, 9, 26).and_hms_opt(21, 14, 0).unwrap());
    sprinkle(&mut b);
    let games = games(&b, 2026);
    YearInput {
        lang: crate::i18n::Lang::English,
        today: date(2026, 9, 26),
        query,
        week_starts_sunday: false,
        goals_on: true,
        goal_hours: 14.0,
        display_name: None,
        avatar_url: None,
        tracking_since: Some(date(2025, 1, 1)),
        sessions: b.sessions,
        games,
        untracked: store_hours(),
        live: None,
    }
}

/// A sync's worth of store hours: one still to place (it matches `fixtures/placement/pending.json`), one already placed.
fn store_hours() -> Vec<UntrackedIn> {
    let (from, to) = (date(2026, 9, 14), date(2026, 9, 24));
    let mk = |appid: &str, minutes: f64, state: UntrackedState| UntrackedIn {
        id: delta_id("acct", appid, from, to),
        group: group_key("acct", from, to),
        appid: appid.to_string(),
        store: "Steam".to_string(),
        minutes,
        from,
        to,
        state,
    };
    vec![mk(SILKSONG, 360.0, UntrackedState::Pending), mk("548430", 114.0, UntrackedState::Placed(1))]
}

/// One hand-added, one placed from store hours and one edited session in the last week; Tunic's last three mornings
/// before its finish, and Pentiment's two sessions (the Plan scene's 3.2h, last played on the 17th).
fn sprinkle(b: &mut Builder) {
    for (d, minutes) in [(14, 95.0), (17, 80.0), (19, 70.0)] {
        b.add("553420", date(2026, 9, d).and_hms_opt(10, 30, 0).unwrap(), minutes, "auto", "PC");
    }
    for d in [12, 17] {
        b.add("1205520", date(2026, 9, d).and_hms_opt(11, 0, 0).unwrap(), 96.0, "auto", "PC");
    }
    b.add("2379780", date(2026, 9, 24).and_hms_opt(22, 30, 0).unwrap(), 108.0, "manual", "PC");
    b.add("548430", date(2026, 9, 21).and_hms_opt(20, 10, 0).unwrap(), 114.0, "untracked", "PC");
    if let Some(s) = b.sessions.iter_mut().rev().find(|s| s.start.date() == date(2026, 9, 23) && s.kind == "auto") {
        s.edited = true;
    }
}

pub(crate) fn thin_year(query: YearQuery) -> YearInput {
    let mut b = Builder { rng: Rng(11), next_id: 0, sessions: vec![] };
    let ids = [SILKSONG, "753640", "2379780", "553420", ZZZ, "1145360"];
    let mut day = date(2026, 8, 14);
    while day <= date(2026, 8, 26) {
        if day == date(2026, 8, 14) || b.rng.next() < 0.85 {
            let game = *b.rng.pick(&ids);
            let limit = (day == date(2026, 8, 26)).then(|| day.and_hms_opt(20, 0, 0).unwrap());
            b.evening(day, game, limit);
        }
        day += Duration::days(1);
    }
    let tracking_since = date(2026, 8, 14);
    let games = games(&b, 2026).into_iter().filter(|g| ids.contains(&g.appid.as_str())).map(|g| YearGame { finished_on: g.finished_on.map(|d| date(2026, 8, 12 + d.month() % 3)), acquired: Acquired::AlreadyHad, ..g }).collect();
    YearInput { lang: crate::i18n::Lang::English, today: date(2026, 8, 26), query, week_starts_sunday: false, goals_on: false, goal_hours: 14.0, display_name: None, avatar_url: None, tracking_since: Some(tracking_since), sessions: b.sessions, games, untracked: vec![], live: None }
}

pub(crate) fn q(window: YearWindow, month: i32, chapter: Option<u32>, week: i64) -> YearQuery {
    YearQuery { window, month, chapter, week, ..Default::default() }
}

fn write(dir: &PathBuf, name: &str, input: &YearInput) -> crate::year_view::YearView {
    let mut view = build(input);
    crate::rewind_view::annotate(&mut view, &crate::fixture_rewind::input(input, crate::rewind_view::RewindScope::Year { year: 2026 }));
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(format!("{name}.json")), serde_json::to_string(&view).unwrap() + "\n").unwrap();
    view
}

#[test]
fn write_year_scenes() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/year");
    let default = write(&dir, "default", &full_year(q(YearWindow::Year, 0, None, 0)));
    write(&dir, "chapter-2", &full_year(q(YearWindow::Year, 0, Some(2), 0)));
    write(&dir, "month", &full_year(q(YearWindow::Month, 0, None, 0)));
    let all = write(&dir, "all", &full_year(q(YearWindow::All, 0, None, 0)));
    write(&dir, "week-1", &full_year(q(YearWindow::Year, 0, None, 1)));
    let thin = write(&dir, "thin", &thin_year(q(YearWindow::Year, 0, None, 0)));
    write(&dir, "empty", &YearInput { sessions: vec![], games: vec![], untracked: vec![], ..full_year(YearQuery::default()) });

    let rows = &default.sessions.untracked;
    assert_eq!(rows.iter().map(|r| r.status).collect::<Vec<_>>(), [crate::year_view::UntrackedStatus::Pending, crate::year_view::UntrackedStatus::Placed]);
    assert_eq!(rows[0].action.as_deref(), Some("Choose the days"));
    assert_eq!(rows[0].group, "acct|2026-09-14|2026-09-24");

    assert!(default.card.delta.is_some(), "a full year has last year to compare with");
    assert_eq!(default.overview.months.len(), 12);
    assert_eq!(default.overview.months.iter().filter(|m| !m.empty).count(), 9);
    assert!(default.time.running.as_ref().unwrap().last_year.is_some());
    assert_eq!(all.overview.lead, "Pick a year to open it.");
    assert!(!all.overview.months.is_empty() && all.overview.months.iter().all(|m| m.month == 0 && m.year.is_some() && m.label == m.year.unwrap().to_string()));
    assert!(all.overview.chapter.as_ref().is_some_and(|c| c.month == 0 && c.year.is_some()));
    assert_eq!(default.card.stats.len(), 4);
    assert!(thin.card.delta.is_none());
    assert!(thin.watching_note.as_deref().unwrap().contains("14 Aug"));
    assert_eq!(thin.overview.months.iter().filter(|m| !m.empty).count(), 1);
    assert_eq!(thin.card.stats[3].value, "0", "setup finishes are not Year finishes");
    assert!(thin.time.running.as_ref().unwrap().last_year.is_none());
}

#[test]
fn year_view_is_deterministic() {
    let first = serde_json::to_string(&build(&full_year(q(YearWindow::Year, 0, None, 0)))).unwrap();
    for _ in 0..20 {
        assert_eq!(serde_json::to_string(&build(&full_year(q(YearWindow::Year, 0, None, 0)))).unwrap(), first);
    }
}
