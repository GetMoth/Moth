use chrono::{Duration, NaiveDate, NaiveDateTime};

use super::*;

fn day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn at(s: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").unwrap()
}

fn play(id: i64, appid: &str, start: &str, minutes: f64) -> YearSession {
    let start = at(start);
    YearSession { id, appid: appid.into(), start, end: Some(start + Duration::seconds((minutes * 60.0) as i64)), minutes, kind: "auto".into(), source: None, device: "PC".into(), store: "Steam".into(), edited: false, recovered: false, clock_off: None }
}

fn game(appid: &str, name: &str, genres: &[&str]) -> YearGame {
    YearGame { appid: appid.into(), name: name.into(), genres: genres.iter().map(|g| g.to_string()).collect(), stores: vec!["Steam".into()], ..Default::default() }
}

fn world(sessions: Vec<YearSession>, games: Vec<YearGame>) -> YearView {
    build(&YearInput {
        lang: crate::i18n::Lang::English,
        today: day("2026-09-26"),
        query: YearQuery::default(),
        week_starts_sunday: false,
        goals_on: true,
        goal_hours: 14.0,
        display_name: None,
        avatar_url: None,
        tracking_since: Some(day("2026-08-14")),
        sessions,
        games,
        untracked: vec![],
        live: None,
    })
}

fn streak_world() -> YearView {
    let mut s = vec![];
    for (i, d) in ["2026-09-01", "2026-09-02", "2026-09-03", "2026-09-05"].iter().enumerate() {
        s.push(play(i as i64, "1", &format!("{d}T21:00"), 60.0));
    }
    s.push(play(9, "1", "2026-09-04T21:00", 20.0));
    world(s, vec![game("1", "Hades", &["Action"])])
}

#[test]
fn the_longest_streak_needs_thirty_minutes_a_day() {
    let v = streak_world();
    let card = v.games.records.unwrap().cards.into_iter().find(|c| c.key == "longest_streak").unwrap();
    assert_eq!(card.value, "3 days", "the 20 minute day on the 4th breaks the run");
    assert_eq!(card.sub, "1 Sep – 3 Sep");
}

#[test]
fn comebacks_need_a_gap_of_thirty_days() {
    let s = vec![play(1, "1", "2026-03-01T20:00", 60.0), play(2, "1", "2026-03-20T20:00", 60.0), play(3, "2", "2026-03-01T20:00", 60.0), play(4, "2", "2026-05-02T20:00", 60.0)];
    let v = world(s, vec![game("1", "Hades", &[]), game("2", "Balatro", &[])]);
    let items = v.games.comebacks.unwrap().items;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].game.name, "Balatro");
    assert_eq!(items[0].gap_label, "Away for 62 days");
    assert_eq!(items[0].back_label, "Back on 2 May");
}

#[test]
fn treemap_tiles_cover_the_box_in_proportion_to_hours() {
    let hours = [300.0, 180.0, 120.0, 60.0, 60.0];
    let s: Vec<YearSession> = hours.iter().enumerate().map(|(i, m)| play(i as i64, &i.to_string(), "2026-09-01T10:00", *m)).collect();
    let games = (0..5).map(|i| game(&i.to_string(), &format!("G{i}"), &[])).collect();
    let tiles = world(s, games).games.treemap.unwrap().tiles;
    let area: f64 = tiles.iter().map(|t| t.w * t.h).sum();
    assert!((area - 1.0).abs() < 1e-9);
    let total: f64 = hours.iter().sum();
    for (t, h) in tiles.iter().zip(hours) {
        assert!((t.w * t.h - h / total).abs() < 1e-9, "{} should take its share", t.game.name);
        assert!(t.x >= 0.0 && t.y >= 0.0 && t.x + t.w <= 1.0 + 1e-9 && t.y + t.h <= 1.0 + 1e-9);
    }
}

fn finished(appid: &str, name: &str, on: &str, hours: f64, main: f64) -> YearGame {
    YearGame { finished_on: Some(day(on)), lifetime_hours: hours, hltb_main: Some(main), ..game(appid, name, &[]) }
}

#[test]
fn you_vs_howlongtobeat_skips_setup_finishes_and_flags_within_fifteen_percent() {
    let games = vec![finished("1", "Hades", "2026-09-01", 12.4, 11.5), finished("2", "Celeste", "2026-09-02", 5.0, 10.0), finished("3", "Old", "2026-08-13", 9.0, 9.0)];
    let h = world(vec![play(1, "1", "2026-09-01T10:00", 60.0)], games).games.hltb.unwrap();
    assert_eq!(h.rows.len(), 2, "the 13 Aug finish is setup");
    assert_eq!(h.rows[0].label, "12.4h · +8%");
    assert!(h.rows[0].within && !h.rows[0].faster);
    assert!(!h.rows[1].within && h.rows[1].faster);
    assert_eq!(h.key.value, "1/2");
}

#[test]
fn a_finish_from_before_moth_stays_out_of_the_howlongtobeat_rows_and_the_length_rates() {
    let mut old = finished("3", "Old", "2026-09-03", 9.0, 9.0);
    old.finished_before_moth = true;
    let games = vec![finished("1", "Hades", "2026-09-01", 12.4, 11.5), old];
    let s = vec![play(1, "1", "2026-09-01T10:00", 60.0), play(2, "3", "2026-09-03T10:00", 60.0)];
    let v = world(s, games);
    assert_eq!(v.games.hltb.unwrap().rows.len(), 1);
    let lengths = v.collection.lengths.unwrap();
    let counted: Vec<_> = lengths.groups.iter().map(|g| (g.key.as_str(), g.count, g.finished)).filter(|g| g.1 > 0).collect();
    assert_eq!(counted, [("short", 1, 1)], "the 9h game finished before Moth is not part of any group");
}

#[test]
fn the_finish_rate_ignores_games_finished_before_moth() {
    let mk = |id: &str, finished: bool, before: bool| YearGame { finished_on: finished.then(|| day("2026-09-01")), finished_before_moth: before, lifetime_hours: 5.0, ..game(id, id, &[]) };
    let games = vec![mk("1", true, true), mk("2", true, false), mk("3", false, false), mk("4", false, false)];
    let lib = world(vec![play(1, "2", "2026-09-01T10:00", 60.0)], games).platforms.library.unwrap();
    assert_eq!(lib.key.value, "33%");
    assert_eq!(lib.rows[0].segments[0].count, 2, "both still read as finished");
}

#[test]
fn a_first_sync_alone_adds_nothing_and_says_so() {
    let mut g = game("1", "Hades", &["Action"]);
    g.acquired = Acquired::AlreadyHad;
    let v = world(vec![play(1, "1", "2026-09-01T10:00", 60.0)], vec![g]);
    let summary = v.collection.summary.unwrap();
    assert_eq!(summary.stats[0].value, "0");
    assert!(summary.limits.starts_with("1 game was in your library"));
    assert!(v.collection.shelf.is_none());
    assert!(v.collection.flow.is_none() || v.collection.flow.unwrap().note.contains("No games were added"));
}

#[test]
fn added_games_split_by_release_and_unknown_years_show_as_a_dash() {
    let mut a = game("1", "New", &[]);
    (a.acquired, a.release_year) = (Acquired::Added(day("2026-09-02")), Some(2026));
    let mut b = game("2", "Old", &[]);
    (b.acquired, b.release_year) = (Acquired::Added(day("2026-09-03")), Some(2010));
    let mut c = game("3", "Mystery", &[]);
    (c.acquired, c.release_year) = (Acquired::Added(day("2026-09-04")), None);
    let s = vec![play(1, "1", "2026-09-05T10:00", 60.0), play(2, "3", "2026-09-06T10:00", 120.0)];
    let col = world(s, vec![a, b, c]).collection;
    let flow = col.flow.unwrap();
    assert_eq!((flow.months[0].added, flow.months[0].new_release, flow.months[0].older), (3, 1, 2));
    let era = col.era.unwrap();
    assert_eq!(era.columns.last().unwrap().label, "—");
    assert_eq!(era.columns.last().unwrap().cover.as_ref().unwrap().name, "Mystery");
    let shelf = col.shelf.unwrap();
    assert_eq!(shelf.rows.iter().filter(|r| r.wait_days.is_none()).count(), 1, "Old was never opened");
}

#[test]
fn short_and_long_groups_leave_endless_games_out() {
    let mut s1 = finished("1", "Short", "2026-09-01", 5.0, 5.0);
    s1.lifetime_hours = 5.0;
    let mut endless = game("2", "Forever", &[]);
    (endless.endless, endless.hltb_main) = (true, Some(5.0));
    let long = YearGame { hltb_main: Some(40.0), ..game("3", "Long", &[]) };
    let s = vec![play(1, "1", "2026-09-01T10:00", 60.0), play(2, "2", "2026-09-01T12:00", 60.0), play(3, "3", "2026-09-01T14:00", 60.0)];
    let l = world(s, vec![s1, endless, long]).collection.lengths.unwrap();
    assert_eq!((l.groups[0].count, l.groups[0].finished), (1, 1));
    assert_eq!((l.groups[2].count, l.groups[2].finished), (1, 0));
}

#[test]
fn hand_logged_play_is_its_own_store_and_shares_add_up() {
    let mut manual = play(2, "1", "2026-09-02T10:00", 60.0);
    manual.kind = "manual".into();
    let mut gog = play(3, "1", "2026-09-03T10:00", 60.0);
    gog.store = "GOG".into();
    let v = world(vec![play(1, "1", "2026-09-01T10:00", 120.0), manual, gog], vec![game("1", "Hades", &[])]);
    let cards = v.platforms.stores.unwrap().cards;
    assert_eq!(cards.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Steam", "GOG", "Logged by hand"]);
    assert!((cards.iter().map(|c| c.share).sum::<f64>() - 1.0).abs() < 1e-9);
    assert!(cards[0].top);
}

#[test]
fn the_library_by_store_counts_a_two_store_game_under_both() {
    let mut both = YearGame { stores: vec!["Steam".into(), "GOG".into()], finished_on: Some(day("2026-02-01")), lifetime_hours: 10.0, ..game("1", "Hades", &[]) };
    both.hltb_main = None;
    let never = game("2", "Unplayed", &[]);
    let lib = world(vec![], vec![both, never]).platforms.library.unwrap();
    let steam = lib.rows.iter().find(|r| r.name == "Steam").unwrap();
    let gog = lib.rows.iter().find(|r| r.name == "GOG").unwrap();
    assert_eq!((steam.owned, gog.owned), (2, 1));
    assert_eq!(lib.key.value, "100%", "one started game, finished");
}

#[test]
fn a_two_genre_game_gives_each_genre_half_its_hours() {
    let s = vec![play(1, "1", "2026-09-01T10:00", 120.0), play(2, "2", "2026-09-01T14:00", 60.0)];
    let games = vec![game("1", "Dual", &["Action", "RPG"]), game("2", "Solo", &["Puzzle"])];
    let t = world(s, games).taste;
    let tiles = t.genres.unwrap().tiles;
    let hours: Vec<(String, f64)> = tiles.iter().map(|x| (x.genre.clone(), x.hours)).collect();
    assert_eq!(hours, [("Action".to_string(), 1.0), ("Puzzle".to_string(), 1.0), ("RPG".to_string(), 1.0)]);
    assert_eq!(t.hero.unwrap().sentence, "Mostly action and puzzle games, with rpg close behind.");
}

#[test]
fn the_backlog_ranks_unstarted_games_by_genre_fit() {
    let s = vec![play(1, "1", "2026-09-01T10:00", 300.0), play(2, "2", "2026-09-01T14:00", 100.0)];
    let played = |g: YearGame| YearGame { lifetime_hours: 5.0, ..g };
    let mut games = vec![played(game("1", "Hades", &["Action"])), played(game("2", "Obra Dinn", &["Puzzle"]))];
    games.push(game("3", "Sekiro", &["Action"]));
    games.push(game("4", "Tetris", &["Puzzle"]));
    games.push(game("5", "Mystery", &[]));
    let b = world(s, games).taste.backlog.unwrap();
    assert_eq!(b.cards.iter().map(|c| c.game.name.as_str()).collect::<Vec<_>>(), ["Sekiro", "Tetris"]);
    assert_eq!(b.cards[0].match_label, "75% match");
    assert_eq!(b.cards[0].why, "Because you play Action");
}

fn thin_games() -> YearView {
    let s = vec![play(1, "1", "2026-09-01T20:00", 60.0), play(2, "2", "2026-09-02T20:00", 60.0), play(3, "3", "2026-09-03T20:00", 30.0)];
    let started = |g: YearGame, h: f64| YearGame { lifetime_hours: h, ..g };
    let mut mid = started(game("2", "Balatro", &[]), 20.0);
    mid.hltb_main = Some(20.0);
    let mut endless = started(game("3", "Chaos", &[]), 5.0);
    endless.endless = true;
    world(s, vec![started(game("1", "Hades", &[]), 20.0), mid, endless])
}

#[test]
fn zero_finishes_say_none_yet_instead_of_an_empty_sub() {
    let v = thin_games();
    assert_eq!(v.card.stats[3].value, "0");
    assert_eq!(v.card.stats[3].sub, "none yet this year");
}

#[test]
fn length_chart_is_left_out_while_nothing_has_finished() {
    assert!(thin_games().collection.lengths.is_none());
}

#[test]
fn spans_lead_with_what_is_true_and_leave_zero_clauses_out() {
    let spans = thin_games().games.spans.unwrap();
    assert_eq!((spans.key.value.as_str(), spans.key.label.as_str()), ("2", "still going"));
    assert_eq!(spans.note, "2 still going and 1 endless.");
}

#[test]
fn platform_games_note_has_no_zero_clauses_and_counts_one_game_in_the_singular() {
    let note = thin_games().platforms.games.unwrap().note;
    assert_eq!(note, "You played 3 games this year. 2 still going and 1 endless game you return to.");
    let one = world(vec![play(1, "1", "2026-09-01T20:00", 60.0)], vec![YearGame { lifetime_hours: 5.0, ..game("1", "Hades", &[]) }]);
    assert!(one.platforms.games.unwrap().note.starts_with("You played 1 game this year. 1 still going."));
}

#[test]
fn the_collection_lead_does_not_count_zero_finishes_or_say_games_for_one() {
    let v = world(vec![play(1, "1", "2026-09-01T20:00", 60.0)], vec![game("1", "Hades", &[])]);
    let lead = v.collection.summary.unwrap().lead;
    assert!(!lead.contains("0 games") && !lead.contains("1 games") && !lead.contains("finished 0"), "{lead}");
    assert!(lead.contains("haven't finished any"), "{lead}");
}

#[test]
fn a_single_game_has_no_top_three_claim() {
    let t = world(vec![play(1, "1", "2026-09-01T20:00", 60.0)], vec![game("1", "Hades", &[])]).games.treemap.unwrap();
    assert_eq!(t.key.label, "on Hades");
    assert!(!t.note.contains("top three"));
}

#[test]
fn a_finish_rate_between_stores_needs_three_opened_games_each() {
    let v = thin_games();
    let note = v.platforms.library.unwrap().note;
    assert!(!note.contains("highest"), "{note}");
}

#[test]
fn near_equal_weekends_and_weekdays_are_not_called_longer() {
    use super::time::weekend_sentence_for_test as sentence;
    assert_eq!(sentence(&[60.0; 7]), " Weekends and weekdays run about the same.");
}

fn added_on(appid: &str, date: &str) -> YearGame {
    let mut g = game(appid, appid, &[]);
    (g.acquired, g.release_year) = (Acquired::Added(day(date)), Some(2010));
    g
}

#[test]
fn the_collection_flow_keeps_empty_months_between_busy_ones() {
    let v = build(&YearInput {
        lang: crate::i18n::Lang::English,
        today: day("2026-09-26"),
        query: YearQuery::default(),
        week_starts_sunday: false,
        goals_on: true,
        goal_hours: 14.0,
        display_name: None,
        avatar_url: None,
        tracking_since: Some(day("2026-05-01")),
        sessions: vec![play(1, "1", "2026-09-02T10:00", 60.0)],
        games: vec![added_on("1", "2026-05-10"), added_on("2", "2026-08-10")],
        untracked: vec![],
        live: None,
    });
    let months = v.collection.flow.unwrap().months;
    let labels: Vec<_> = months.iter().map(|m| (m.label.as_str(), m.added)).collect();
    assert_eq!(labels, [("May", 1), ("Jun", 0), ("Jul", 0), ("Aug", 1)], "no leading or trailing empties, none skipped in between");
    assert_eq!(months[1].new_fraction + months[1].older_fraction + months[1].finished_fraction, 0.0);
}

#[test]
fn the_flow_note_opens_with_a_capital_unless_the_month_window_wraps_it() {
    use crate::i18n::Lang;
    let note = |lang, window| {
        let query = YearQuery { window, ..YearQuery::default() };
        let v = build(&YearInput {
            lang,
            today: day("2026-09-26"),
            query,
            week_starts_sunday: false,
            goals_on: true,
            goal_hours: 14.0,
            display_name: None,
            avatar_url: None,
            tracking_since: Some(day("2026-05-01")),
            sessions: vec![play(1, "1", "2026-09-02T10:00", 60.0)],
            games: vec![added_on("1", "2026-05-10"), added_on("2", "2026-05-12")],
            untracked: vec![],
            live: None,
        });
        v.collection.flow.unwrap().note
    };
    for lang in [Lang::Hungarian, Lang::Russian, Lang::Ukrainian] {
        let n = note(lang, YearWindow::Year);
        assert!(n.chars().next().unwrap().is_uppercase(), "{lang:?}: {n}");
    }
    let wrapped = note(Lang::Russian, YearWindow::Month);
    let (_, rest) = wrapped.split_once(": ").expect("the Month window wraps the note");
    assert!(rest.chars().next().unwrap().is_lowercase(), "{wrapped}");
}

#[test]
fn the_flow_note_never_panics_without_months() {
    let input = YearInput {
        lang: crate::i18n::Lang::English,
        today: day("2026-09-26"),
        query: YearQuery::default(),
        week_starts_sunday: false,
        goals_on: true,
        goal_hours: 14.0,
        display_name: None,
        avatar_url: None,
        tracking_since: None,
        sessions: vec![],
        games: vec![],
        untracked: vec![],
        live: None,
    };
    let ctx = Ctx::new(&input);
    let g = added_on("1", "2026-09-02");
    assert_eq!(collection::flow_note(&[], &[(&g, day("2026-09-02"))], &ctx), "");
}

fn unit_range(v: f64, what: &str) {
    assert!((0.0..=1.0).contains(&v), "{what} should be 0-1, was {v}");
}

fn assert_collection_is_drawable(c: &CollectionView) {
    if let Some(f) = &c.flow {
        for m in &f.months {
            [m.new_fraction, m.older_fraction, m.finished_fraction].iter().for_each(|x| unit_range(*x, "flow fraction"));
        }
    }
    if let Some(e) = &c.era {
        let labels: std::collections::HashSet<&str> = e.columns.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels.len(), e.columns.len(), "era labels are React keys and must be unique");
        e.columns.iter().for_each(|col| {
            unit_range(col.fraction, "era fraction");
            assert!(col.dots <= 18);
        });
    }
    if let Some(s) = &c.shelf {
        s.rows.iter().for_each(|r| [r.added, r.until].iter().for_each(|x| unit_range(*x, "shelf position")));
    }
    if let Some(p) = &c.people {
        p.groups.iter().for_each(|g| unit_range(g.share, "people share"));
    }
    if let Some(l) = &c.lengths {
        l.groups.iter().for_each(|g| unit_range(g.rate, "length rate"));
    }
}

#[test]
fn a_whole_store_added_on_one_day_with_nothing_known_still_draws() {
    let games: Vec<YearGame> = (0..216)
        .map(|i| {
            let mut g = game(&format!("gog:{i}"), &format!("Game {i}"), &[]);
            g.acquired = Acquired::Added(day("2026-09-26"));
            g.stores = vec!["GOG".into()];
            g
        })
        .collect();
    let c = world(vec![play(1, "gog:0", "2026-09-26T10:00", 5.0)], games).collection;
    assert_eq!(c.summary.as_ref().unwrap().stats[0].value, "216");
    assert_collection_is_drawable(&c);
}

#[test]
fn absurd_release_years_are_held_to_a_sane_span_of_columns() {
    let games: Vec<YearGame> = [1, 1970, 2026, 9999].iter().enumerate().map(|(i, y)| {
        let mut g = game(&i.to_string(), &format!("G{i}"), &[]);
        (g.release_year, g.acquired) = (Some(*y), Acquired::Added(day("2026-09-10")));
        g
    }).collect();
    let s: Vec<YearSession> = (0..4).map(|i| play(i, &i.to_string(), "2026-09-12T10:00", 60.0)).collect();
    let c = world(s, games).collection;
    let era = c.era.as_ref().unwrap();
    assert!(era.columns.len() <= 62, "{} columns", era.columns.len());
    assert_collection_is_drawable(&c);
}

fn owned(appid: &str, name: &str, store: &str, genres: &[&str], lifetime: f64) -> YearGame {
    YearGame { stores: vec![store.into()], lifetime_hours: lifetime, ..game(appid, name, genres) }
}

fn stored_play(id: i64, appid: &str, start: &str, minutes: f64, store: &str) -> YearSession {
    YearSession { store: store.into(), ..play(id, appid, start, minutes) }
}

/// 10h + 2h + 3h of dated play, and 5h + 30h + 20h from before Moth: 15h dated, 55h before, 70h in all.
fn mixed(window: YearWindow) -> YearInput {
    let games = vec![
        owned("1", "Hades", "Steam", &["Action"], 15.0),
        owned("gog:2", "Witcher", "GOG", &["RPG"], 30.0),
        owned("epic:3", "Fortnite", "Epic", &["Action"], 22.0),
        owned("4", "Balatro", "Steam", &["Cards"], 3.0),
    ];
    let sessions = vec![
        play(1, "1", "2026-09-01T22:00", 600.0),
        stored_play(2, "epic:3", "2026-09-10T20:00", 120.0, "Epic"),
        play(3, "4", "2026-09-12T20:00", 180.0),
    ];
    YearInput {
        lang: crate::i18n::Lang::English,
        today: day("2026-09-26"),
        query: YearQuery { window, ..Default::default() },
        week_starts_sunday: false,
        goals_on: true,
        goal_hours: 14.0,
        display_name: None,
        avatar_url: None,
        tracking_since: Some(day("2026-08-14")),
        sessions,
        games,
        untracked: vec![],
        live: None,
    }
}

fn sum<T>(items: &[T], f: impl Fn(&T) -> f64) -> f64 {
    items.iter().map(f).sum()
}

#[test]
fn all_time_overview_counts_the_whole_library() {
    let v = build(&mixed(YearWindow::All));
    assert_eq!(v.card.hours_label, "70h");
    assert_eq!(v.overview.lead, "Pick a year to open it.");
    assert_eq!(v.overview.months.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["2026"]);
}

#[test]
fn all_time_time_tab_adds_up_to_the_card_and_names_the_hours_it_cannot_place() {
    let t = build(&mixed(YearWindow::All)).time;
    let before = t.before_moth.unwrap();
    assert_eq!(before.hours_label, "55h");
    let running = t.running.unwrap();
    assert_eq!(running.key.value, "70h");
    assert_eq!(running.this_label, "70h");
    assert!(running.note.contains("55h of it from before Moth"), "{}", running.note);
    assert!(running.points[0].y > 0.7, "the line starts at the hours from before Moth");
    assert!(running.last_year.is_none());
    assert!(running.foot.contains("before Moth"));
    let dated = sum(&t.months.unwrap().bars, |b| b.hours_label.trim_end_matches('h').parse().unwrap());
    assert!((dated - 15.0).abs() < 1e-9, "month bars stay dated: {dated}");
    assert!(t.hours.unwrap().foot.contains("left out"));
}

#[test]
fn all_time_games_tab_ranks_by_every_hour() {
    let g = build(&mixed(YearWindow::All)).games;
    let tiles = g.treemap.unwrap();
    assert!((sum(&tiles.tiles, |t| t.hours) - 70.0).abs() < 1e-9);
    assert_eq!(tiles.tiles[0].game.name, "Witcher", "30h from before Moth outranks 12h dated");
    assert!(tiles.note.contains("55h of the hours came from before Moth"));
    let spans = g.spans.unwrap();
    assert_eq!(spans.rows.len(), 3, "the pre-Moth-only game has no dated line");
    assert!(spans.note.contains("1 game has only hours from before Moth"));
}

#[test]
fn all_time_platforms_place_pre_moth_hours_by_store_and_unknown_device() {
    let p = build(&mixed(YearWindow::All)).platforms;
    let stores = p.stores.unwrap();
    assert!((sum(&stores.cards, |c| c.hours) - 70.0).abs() < 1e-9);
    let by = |n: &str| stores.cards.iter().find(|c| c.name == n).unwrap();
    assert_eq!(by("GOG").hours_label, "30h");
    assert_eq!(by("GOG").before_label.as_deref(), Some("30h before Moth"));
    assert_eq!(by("GOG").sitting_label, "–", "no session to average");
    assert_eq!(by("Epic").hours_label, "22h");
    assert_eq!(by("Epic").before_label.as_deref(), Some("20h before Moth"));
    assert_eq!(by("Steam").before_label.as_deref(), Some("5h before Moth"));
    let shares: f64 = sum(&stores.cards, |c| c.share);
    assert!((shares - 1.0).abs() < 1e-9);
    let devices = p.devices.unwrap();
    assert!((sum(&devices.rows, |d| d.hours) - 70.0).abs() < 1e-9);
    let unknown = devices.rows.iter().find(|d| d.name == "Unknown device").unwrap();
    assert_eq!((unknown.hours_label.as_str(), unknown.sessions_label.as_str()), ("55h", "from before Moth"));
    assert!(devices.note.starts_with("PC") || !devices.note.starts_with("Unknown"), "{}", devices.note);
    assert_eq!(p.games.unwrap().key.value, "4");
}

#[test]
fn all_time_taste_weighs_every_hour() {
    let t = build(&mixed(YearWindow::All)).taste;
    let genres = t.genres.unwrap();
    assert!((sum(&genres.tiles, |g| g.hours) - 70.0).abs() < 1e-9);
    assert_eq!(genres.tiles[0].genre, "Action", "Hades and Fortnite: 15h + 22h");
    assert_eq!(t.hero.unwrap().kicker, "Genres, all time");
}

#[test]
fn all_time_collection_counts_old_friends_from_pre_moth_hours() {
    let c = build(&mixed(YearWindow::All)).collection;
    let people = c.people.unwrap();
    let group = |k: &str| people.groups.iter().find(|g| g.key == k).unwrap();
    assert!((sum(&people.groups, |g| g.share) - 1.0).abs() < 1e-9, "the groups cover all 70h");
    assert!(group("back").hours_label.starts_with("67h"), "{}", group("back").hours_label);
    assert!(group("dig").hours_label.starts_with("3h"), "{}", group("dig").hours_label);
    assert_eq!(group("back").sub, "Games with hours from before Moth");
    assert!(c.lengths.is_none() || c.lengths.unwrap().caption.starts_with("Games you played,"));
}

#[test]
fn all_time_standing_uses_the_whole_library() {
    let mut i = mixed(YearWindow::All);
    i.games[1].finished_on = Some(day("2026-09-20"));
    let all = build(&i);
    assert!(all.card.top.iter().map(|t| t.appid.as_str()).eq(["gog:2", "epic:3", "1"]));
    let year = build(&YearInput { query: YearQuery::default(), ..i });
    assert!(year.card.top.iter().all(|t| t.appid != "gog:2"));
}

#[test]
fn year_and_month_ignore_pre_moth_hours_entirely() {
    for window in [YearWindow::Year, YearWindow::Month] {
        let v = build(&mixed(window));
        let json = serde_json::to_string(&v).unwrap();
        for needle in ["before_moth", "before_label", "Unknown device", "In all", "One game added since Moth", "with those from before Moth"] {
            assert!(!json.contains(needle), "{window:?} mentions {needle}");
        }
        assert_eq!(v.card.hours_label, "15h");
    }
}

#[test]
fn the_month_window_scopes_the_tabs_and_keeps_the_month_charts_on_the_year() {
    let v = build(&two_years(YearWindow::Month, None));
    let y = build(&two_years(YearWindow::Year, None));
    let run = v.time.running.as_ref().unwrap();
    assert_eq!(run.this_name.as_deref(), Some("This month"));
    assert!(run.foot.contains("this month"));
    assert!(!run.axis.is_empty() && run.axis[0].x == 0.0);
    assert_ne!(run.this_label, y.time.running.as_ref().unwrap().this_label);
    assert_eq!(v.time.months.as_ref().unwrap().bars.len(), y.time.months.as_ref().unwrap().bars.len());
    assert!(v.time.months.as_ref().unwrap().note.starts_with("This year: "));
    if let Some(r) = &v.games.records {
        assert!(r.lead.ends_with("this month."));
    }
    let json = serde_json::to_string(&(&v.games, &v.taste, &v.collection.summary)).unwrap();
    assert!(!json.contains("this year"), "{json}");
}

#[test]
fn a_library_with_only_pre_moth_hours_still_adds_up_in_all_time() {
    let mut i = mixed(YearWindow::All);
    i.sessions.clear();
    let v = build(&i);
    assert_eq!(v.card.hours_label, "70h");
    let stores = v.platforms.stores.unwrap();
    assert!((sum(&stores.cards, |c| c.hours) - 70.0).abs() < 1e-9);
    assert!(stores.cards.iter().all(|c| c.sitting_label == "–"));
    assert_eq!(v.time.before_moth.unwrap().hours_label, "70h");
}

/// Play in 2025 and 2026, plus a game with hours from before Moth only.
fn two_years(window: YearWindow, chapter: Option<(u32, Option<i32>)>) -> YearInput {
    let mut i = mixed(window);
    i.today = day("2026-09-26");
    i.sessions = vec![
        play(1, "1", "2025-03-05T21:00", 120.0),
        play(2, "4", "2025-03-06T21:00", 60.0),
        play(3, "1", "2025-11-02T21:00", 300.0),
        play(4, "1", "2026-03-04T21:00", 60.0),
        play(5, "4", "2026-09-12T20:00", 180.0),
    ];
    i.games = vec![owned("1", "Hades", "Steam", &["Action"], 10.0), owned("4", "Balatro", "Steam", &["Cards"], 4.0), owned("gog:2", "Witcher", "GOG", &["RPG"], 30.0)];
    i.games[0].finished_on = Some(day("2025-11-10"));
    i.games[1].finished_on = Some(day("2026-09-15"));
    i.tracking_since = Some(day("2025-01-01"));
    if let Some((c, y)) = chapter {
        (i.query.chapter, i.query.chapter_year) = (Some(c), y);
    }
    i
}

#[test]
fn a_month_window_of_an_earlier_year_shows_no_chapter_from_this_year() {
    let mut i = two_years(YearWindow::Month, None);
    i.query.month = -18;
    assert!(build(&i).overview.chapter.is_none());
    i.query.month = -6;
    assert_eq!(build(&i).overview.chapter.map(|c| c.month), Some(3));
}

#[test]
fn all_time_strip_has_one_cell_per_year_with_play() {
    let o = build(&two_years(YearWindow::All, None)).overview;
    let cells: Vec<_> = o.months.iter().map(|m| (m.year, m.month, m.label.as_str(), m.hours_label.as_str())).collect();
    assert_eq!(cells, [(Some(2025), 0, "2025", "8h"), (Some(2026), 0, "2026", "4h")]);
    assert_eq!(o.months.iter().filter(|m| m.selected).count(), 1);
    assert!(o.months[1].selected, "opens on the latest year");
    assert!(o.months[0].best && o.months[0].fraction == 1.0 && o.months[1].fraction == 0.5);
    assert!(o.months[0].lit && !o.months[1].lit, "2026 is still running");
    assert!(o.months.iter().all(|m| m.rewind.is_none() && !m.empty));
    assert_eq!(o.months[0].aria, "2025, 8h, mostly Hades");
    assert_eq!(o.lead, "Pick a year to open it.");
    let c = o.chapter.unwrap();
    assert_eq!((c.year, c.month, c.kicker.as_str(), c.stats[0].value.as_str()), (Some(2026), 0, "2026", "4h"));
    assert_eq!(c.prev.map(|p| (p.year, p.month, p.label)), Some((Some(2025), 0, "2025".to_string())));
    assert!(c.next.is_none());
}

#[test]
fn all_time_chapters_are_found_by_year() {
    let in_2025 = build(&two_years(YearWindow::All, Some((0, Some(2025))))).overview;
    let c = in_2025.chapter.unwrap();
    assert_eq!((c.year, c.month, c.stats[0].value.as_str()), (Some(2025), 0, "8h"));
    assert!(in_2025.months[0].selected);
    assert_eq!(c.next.unwrap().year, Some(2026));
    let unknown = build(&two_years(YearWindow::All, Some((0, Some(2024))))).overview.chapter.unwrap();
    assert_eq!(unknown.year, Some(2026), "an unknown chapter falls back to the latest");
    let stale_month = build(&two_years(YearWindow::All, Some((3, Some(2026))))).overview.chapter.unwrap();
    assert_eq!(stale_month.year, Some(2026));
}

#[test]
fn a_year_without_play_leaves_a_gap_in_the_strip() {
    let mut i = two_years(YearWindow::All, None);
    i.today = day("2027-09-26");
    i.sessions.retain(|s| s.start.date() < day("2026-01-01"));
    i.sessions.push(play(9, "1", "2027-02-02T21:00", 60.0));
    let o = build(&i).overview;
    assert_eq!(o.months.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["2025", "2026", "2027"]);
    assert_eq!(o.months.iter().map(|m| m.empty).collect::<Vec<_>>(), [false, true, false], "the year with no play is a dim cell");
    assert_eq!(o.chapter.unwrap().prev.map(|p| p.label), Some("2025".to_string()));
}

#[test]
fn a_single_year_is_one_cell_and_an_empty_history_has_none() {
    let mut i = two_years(YearWindow::All, None);
    i.sessions.retain(|s| s.start.date() > day("2026-01-01"));
    let o = build(&i).overview;
    assert_eq!(o.months.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), ["2026"]);
    assert!(o.months[0].best && o.months[0].selected);
    assert_eq!(o.lead, "Pick a year to open it.");
    let c = o.chapter.unwrap();
    assert!(c.prev.is_none() && c.next.is_none());
    i.sessions.clear();
    let o = build(&i).overview;
    assert!(o.months.is_empty() && o.chapter.is_none() && o.lead.is_empty());
}

#[test]
fn year_and_month_keep_their_chapters_and_name_no_year() {
    let v = build(&two_years(YearWindow::Year, None));
    assert!(v.overview.months.iter().all(|m| m.year.is_none() && m.kind == CellKind::Month && !m.label.contains('\'')));
    assert_eq!(v.overview.months.iter().filter(|m| !m.empty).map(|m| m.month).collect::<Vec<_>>(), [3, 9]);
    assert_eq!(v.overview.heading, "Week by week · 2026");
    let c = v.overview.chapter.unwrap();
    assert!(c.year.is_none() && c.kicker == "September", "{}", c.kicker);
    let m = build(&two_years(YearWindow::Month, None)).overview;
    assert!(m.months.iter().all(|c| c.year.is_none() && c.kind == CellKind::Week && !c.selected));
    assert_eq!(m.heading, "Day by day · September");
    let c = m.chapter.unwrap();
    assert!(c.year.is_none() && c.kicker == "September", "{}", c.kicker);
    let year = serde_json::to_value(build(&two_years(YearWindow::Year, None)).overview.months).unwrap();
    assert!(year[0].get("year").is_none());
}

#[test]
fn a_week_cell_writes_its_day_range_in_the_language_s_order() {
    let range = |lang| {
        let mut i = two_years(YearWindow::Month, None);
        (i.lang, i.week_starts_sunday) = (lang, false);
        build(&i).overview.months[1].range_label.clone()
    };
    assert_eq!(range(crate::i18n::Lang::German), "7.\u{2013}13. Sep");
    assert_eq!(range(crate::i18n::Lang::Latvian), "7.\u{2013}13. sept");
    assert_eq!(range(crate::i18n::Lang::Japanese), "9\u{6708}7\u{301c}13\u{65e5}");
    assert_eq!(range(crate::i18n::Lang::Hungarian), "szept. 7\u{2013}13.");
}

#[test]
fn the_month_window_is_a_strip_of_weeks_cut_at_the_month_edges() {
    let mut i = two_years(YearWindow::Month, None);
    i.week_starts_sunday = false;
    i.sessions.push(play(6, "1", "2026-09-23T21:00", 30.0));
    let cells = build(&i).overview.months;
    let labels: Vec<_> = cells.iter().map(|c| (c.label.as_str(), c.partial, c.empty, c.running)).collect();
    assert_eq!(labels, [("1–6", true, true, false), ("7–13", false, false, false), ("14–20", false, true, false), ("21–27", false, false, true), ("28–30", true, true, false)]);
    assert!(cells[1].best && cells[1].lit && cells[1].fraction == 1.0, "the biggest week is lit");
    assert_eq!((cells[1].games, cells[1].sessions, cells[1].range_label.as_str()), (1, 1, "7–13 Sep"));
    assert!(!cells[3].lit && cells[3].top.is_none() && cells[3].fraction < 1.0, "the running week has hours but is not lit");
    assert_eq!(cells[1].peak_label, "Sat 12 Sep · 3h");
    assert!(cells[4].aria.ends_with("still to come"));
    i.week_starts_sunday = true;
    assert_eq!(build(&i).overview.months[0].label, "1–5");
}

#[test]
fn all_time_cells_carry_the_year_facts() {
    let o = build(&two_years(YearWindow::All, None)).overview;
    assert_eq!(o.heading, "Month by month");
    assert!(o.months.iter().all(|c| c.kind == CellKind::Year));
    let y2025 = &o.months[0];
    assert_eq!((y2025.games, y2025.sessions, y2025.top3.len(), y2025.range_label.as_str()), (2, 3, 2, "2025"));
    assert_eq!(y2025.top3[0].name, "Hades");
}

#[test]
fn the_progress_strip_draws_days_of_the_month_up_to_today_grouped_by_week() {
    let mut i = two_years(YearWindow::Month, None);
    i.week_starts_sunday = false;
    let p = build(&i).overview.progress.unwrap();
    assert_eq!(p.kind, ProgressKind::Days);
    let units: usize = p.groups.iter().map(|g| g.units.len()).sum();
    assert_eq!(units, 26, "1 to 26 September, nothing after today");
    assert_eq!(p.groups.iter().map(|g| g.label.as_str()).collect::<Vec<_>>(), ["1–6 Sep", "7–13 Sep", "14–20 Sep", "21–27 Sep"]);
    assert!(p.groups.iter().all(|g| !g.pickable));
    assert_eq!(p.step_label, "Day 26 of 30");
    assert_eq!(p.stats[0].label, "on pace");
    let sat = &p.groups[1].units[5];
    assert_eq!((sat.label.as_str(), sat.hours_label.as_str(), sat.best), ("Sat 12", "3h", true));
    assert_eq!(sat.top.as_ref().unwrap().name, "Balatro");
    assert!(p.groups[3].units.last().unwrap().now);
    assert_eq!(p.groups[1].top.as_ref().unwrap().name, "Balatro");
    assert_eq!(p.stats[1].label, "biggest · Sat 12");
    assert!(p.zoom.is_none());
}

#[test]
fn the_progress_strip_draws_weeks_of_the_year_and_months_of_all_time() {
    let v = build(&two_years(YearWindow::Year, None)).overview;
    let p = v.progress.unwrap();
    assert_eq!(p.kind, ProgressKind::Weeks);
    assert_eq!(p.groups.first().unwrap().label, "Jan");
    assert_eq!(p.groups.last().unwrap().label, "Sep");
    assert!(p.groups.last().unwrap().selected && p.groups.last().unwrap().pickable, "the chapter's month is picked");
    assert_eq!(p.list_title, "Each month\u{2019}s top game");
    assert!(p.step_label.starts_with("Week 39 of "), "{}", p.step_label);
    let a = build(&two_years(YearWindow::All, None)).overview.progress.unwrap();
    assert_eq!(a.kind, ProgressKind::Months);
    assert_eq!(a.groups.iter().map(|g| g.label.as_str()).collect::<Vec<_>>(), ["2025", "2026"]);
    assert_eq!(a.groups[0].units.first().unwrap().label, "Mar", "starts at the first month played");
    assert!(a.progress.is_none() && a.stats[0].label == "with Moth");
    assert_eq!(a.groups[1].year, Some(2026));
}

#[test]
fn a_single_unit_zooms_one_level_down() {
    let mut i = two_years(YearWindow::Month, None);
    i.today = day("2026-09-01");
    i.sessions.push(play(9, "1", "2026-09-01T20:00", 120.0));
    let p = build(&i).overview.progress.unwrap();
    let z = p.zoom.unwrap();
    assert_eq!(z.ticks, ["12:00", "16:00", "20:00", "00:00", "04:00"]);
    assert_eq!(z.spans.len(), 1);
    assert!((z.spans[0].from - 0.5).abs() < 1e-9 && (z.spans[0].width - 0.125).abs() < 1e-9);
    assert!(p.stats.iter().all(|s| !s.label.starts_with("brightest")), "one unit has no brightest");
}

#[test]
fn the_progress_step_counts_from_the_start_of_the_period_not_the_first_session() {
    let mut i = two_years(YearWindow::Month, None);
    i.sessions = vec![play(1, "1", "2026-09-10T21:00", 60.0)];
    let p = build(&i).overview.progress.unwrap();
    assert_eq!(p.step_label, "Day 26 of 30");
    assert!((p.progress.unwrap() - 26.0 / 30.0).abs() < 1e-9);
    i.query.window = YearWindow::Year;
    let p = build(&i).overview.progress.unwrap();
    assert!(p.step_label.starts_with("Week 39 of "), "{}", p.step_label);
}

#[test]
fn the_day_zoom_shifts_sessions_after_midnight_and_drops_those_before_noon() {
    let mut i = two_years(YearWindow::Month, None);
    i.today = day("2026-09-01");
    i.sessions = vec![play(1, "1", "2026-09-01T09:00", 120.0), play(2, "1", "2026-09-01T11:00", 120.0), play(3, "1", "2026-09-01T00:30", 90.0)];
    let z = build(&i).overview.progress.unwrap().zoom.unwrap();
    let spans: Vec<(f64, f64)> = z.spans.iter().map(|s| ((s.from * 16.0 * 10.0).round() / 10.0, (s.width * 16.0 * 10.0).round() / 10.0)).collect();
    assert_eq!(spans, [(0.0, 1.0), (12.5, 1.5)], "11:00-13:00 shows from 12:00, 00:30-02:00 sits after midnight, 09:00-11:00 is off the axis");
}

#[test]
fn a_week_across_a_month_edge_counts_each_month_in_its_own_group() {
    let mut i = two_years(YearWindow::Year, None);
    i.week_starts_sunday = false;
    i.today = day("2026-10-02");
    i.sessions = vec![play(1, "1", "2026-09-29T21:00", 120.0), play(2, "4", "2026-10-01T21:00", 60.0)];
    let p = build(&i).overview.progress.unwrap();
    let groups: Vec<_> = p.groups.iter().map(|g| (g.label.as_str(), g.hours_label.as_str())).collect();
    assert_eq!(groups, [("Sep", "3h")], "a first week that starts in September stays there, so September is not lost");
    i.sessions.insert(0, play(9, "1", "2026-09-14T21:00", 60.0));
    let p = build(&i).overview.progress.unwrap();
    let groups: Vec<_> = p.groups.iter().map(|g| (g.label.as_str(), g.hours_label.as_str())).collect();
    assert_eq!(groups, [("Sep", "3h"), ("Oct", "1h")], "with an earlier September week, the running week sits in October and each month counts only its own days");
    assert!(p.groups[1].pickable && p.groups[1].units.last().unwrap().now);
}

#[test]
fn the_day_zoom_clips_a_session_at_four_in_the_morning() {
    let mut i = two_years(YearWindow::Month, None);
    i.today = day("2026-09-01");
    i.sessions = vec![play(1, "1", "2026-09-01T23:00", 420.0)];
    let z = build(&i).overview.progress.unwrap().zoom.unwrap();
    assert!((z.spans[0].from - 11.0 / 16.0).abs() < 1e-9 && (z.spans[0].width - 5.0 / 16.0).abs() < 1e-9);
}


fn on(mut s: YearSession, device: &str, store: &str) -> YearSession {
    s.device = device.into();
    s.store = store.into();
    s
}

#[test]
fn pc_and_phone_sessions_of_one_game_are_one_game_with_two_devices_in_time_and_stores() {
    let s = vec![play(1, "1", "2026-09-01T10:00", 120.0), on(play(2, "1", "2026-09-02T10:00", 60.0), "Phone", "Steam")];
    let v = world(s, vec![game("1", "Hades", &[])]);
    assert_eq!(v.platforms.stores.as_ref().unwrap().cards.iter().map(|c| (c.games, c.sessions)).collect::<Vec<_>>(), [(1, 2)], "one game, not two");
    let d = v.time.devices.expect("Time carries the devices panel");
    assert_eq!(d.title, "Devices");
    assert_eq!(d.rows.iter().map(|r| (r.name.as_str(), r.hours_label.as_str(), r.color.as_str())).collect::<Vec<_>>(), [("PC", "2h", shared::VIOLET), ("Phone", "1h", "#ebe4ff")]);
    assert_eq!(d.rows[1].icon, "device-mobile");
    assert_eq!(d.definition, v.platforms.stores.unwrap().definition);
    assert!(d.definition.starts_with("Devices are Moth installs."));
    assert_eq!(v.platforms.devices.unwrap().rows.len(), 2, "the Stores tab keeps serving the same data");
}

#[test]
fn local_games_are_the_other_card_and_join_games_from_unknown_stores() {
    let mut a = on(play(1, "local:a", "2026-09-01T10:00", 60.0), "PC", "Local");
    let mut b = on(play(2, "?b", "2026-09-02T10:00", 60.0), "PC", "Other");
    a.kind = "auto".into();
    b.kind = "auto".into();
    let ga = YearGame { stores: vec!["Local".into()], lifetime_hours: 5.0, finished_on: Some(day("2026-09-01")), ..game("local:a", "Alpha", &[]) };
    let gb = YearGame { stores: vec!["Other".into()], lifetime_hours: 5.0, ..game("?b", "Beta", &[]) };
    let v = world(vec![a, b], vec![ga, gb]);
    let cards = v.platforms.stores.unwrap().cards;
    assert_eq!(cards.len(), 1);
    assert_eq!((cards[0].name.as_str(), cards[0].games, cards[0].hours_label.as_str()), ("Other", 2, "2h"));
    assert!(cards[0].hint.as_deref().unwrap().contains("without a store"));
    let rows = v.platforms.library.unwrap().rows;
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Other"]);
}

#[test]
fn one_game_that_topped_every_week_replaces_the_rows_with_a_line() {
    let mut i = two_years(YearWindow::Month, None);
    i.week_starts_sunday = false;
    i.sessions = vec![play(1, "4", "2026-09-02T20:00", 60.0), play(2, "4", "2026-09-09T20:00", 120.0), play(3, "4", "2026-09-16T20:00", 60.0), play(4, "4", "2026-09-23T20:00", 60.0), play(5, "1", "2026-09-24T20:00", 30.0)];
    let same = build(&i).overview.progress.unwrap().same_top.unwrap();
    assert_eq!((same.line.as_str(), same.hours_label.as_str(), same.cover.appid.as_str()), ("Balatro topped all 4 weeks", "5h", "4"));
    i.sessions.push(play(6, "1", "2026-09-10T20:00", 240.0));
    assert!(build(&i).overview.progress.unwrap().same_top.is_none(), "another game topped one week");
}

#[test]
fn a_week_with_no_play_or_a_single_group_has_no_same_top_line() {
    let mut i = two_years(YearWindow::Month, None);
    i.week_starts_sunday = false;
    assert!(build(&i).overview.progress.unwrap().same_top.is_none(), "only one of four weeks has play");
    i.sessions = vec![play(1, "4", "2026-09-02T20:00", 60.0)];
    i.today = day("2026-09-04");
    assert!(build(&i).overview.progress.unwrap().same_top.is_none(), "one group is not every group");
}

#[test]
fn the_chapter_hides_its_stats_only_when_it_is_the_month_the_card_totals() {
    let month = build(&two_years(YearWindow::Month, None)).overview.chapter.unwrap();
    assert!(month.stats_repeat_card);
    assert_eq!(month.stats.len(), 4, "the stats are still sent");
    let mut paged = two_years(YearWindow::Month, None);
    paged.query.chapter = Some(3);
    paged.query.chapter_year = Some(2026);
    let paged = build(&paged).overview;
    if let Some(c) = paged.chapter {
        assert!(!c.stats_repeat_card);
    }
    assert!(!build(&two_years(YearWindow::Year, None)).overview.chapter.unwrap().stats_repeat_card);
    assert!(!build(&two_years(YearWindow::All, None)).overview.chapter.unwrap().stats_repeat_card);
}
