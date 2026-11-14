//! Rewind v4: the new chapters, their skip rules and the invariants between them.

use std::collections::{BTreeSet, HashMap};

use super::tests::{at, chapter, d, game, ids, rewind, session, small_world, year_input};
use super::*;
use crate::domain::Snapshot;
use crate::fixture_year::{full_year, thin_year};
use crate::year_view::{acquisitions, combine_acquired, Acquired, Decision, YearGame, YearQuery};

fn full() -> RewindInput {
    crate::fixture_rewind::input(&full_year(YearQuery::default()), RewindScope::Year { year: 2026 })
}

fn strings(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(a) => a.iter().for_each(|v| strings(v, out)),
        serde_json::Value::Object(o) => o.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}

fn copy_of(v: &RewindView) -> Vec<String> {
    let mut out = vec![];
    strings(&serde_json::to_value(&v.chapters).unwrap(), &mut out);
    out
}

#[test]
fn the_opening_counts_what_there_is_and_leaves_out_what_there_is_not() {
    let mut input = rewind(small_world());
    input.handle = Some("@mira.plays".into());
    input.display_name = Some("Mira".into());
    let v = build(&input);
    let ch = chapter(&v, 1).unwrap();
    assert_eq!(ch.kicker, "@mira.plays · your 2026");
    let ChapterBody::Opening { unit, stats, .. } = &ch.body else { panic!("opening") };
    assert_eq!(unit, "hours of play, Mira.");
    assert_eq!(stats.iter().map(|s| (s.key.as_str(), s.value)).collect::<Vec<_>>(), [("games", 2), ("nights", 3), ("platforms", 1)], "nothing finished, so no finished block");
    let empty = build(&rewind(year_input(d(2026, 10, 14), vec![], vec![])));
    let ChapterBody::Opening { stats, .. } = &chapter(&empty, 1).unwrap().body else { panic!("opening") };
    assert!(stats.is_empty());
    let month = build(&RewindInput { scope: RewindScope::Month { year: 2026, month: 9 }, ..input });
    assert_eq!(chapter(&month, 1).unwrap().label, "Your month");
}

#[test]
fn your_number_one_is_the_most_played_game_and_needs_a_game() {
    let v = build(&rewind(small_world()));
    let ChapterBody::NumberOne { game, hours_label, share_label } = &chapter(&v, 2).unwrap().body else { panic!("number one") };
    assert_eq!((game.name.as_str(), hours_label.as_str(), share_label.as_str()), ("Hades", "3.5h", "78% of your year"));
    assert!(chapter(&build(&rewind(year_input(d(2026, 10, 14), vec![], vec![]))), 2).is_none());
}

#[test]
fn each_month_shows_its_own_most_played_game_and_the_best_month_is_lit() {
    let v = build(&full());
    let ChapterBody::Months { cards, .. } = &chapter(&v, 4).unwrap().body else { panic!("months") };
    let covers: BTreeSet<&str> = cards.iter().filter_map(|c| c.cover.as_ref()).map(|c| c.appid.as_str()).collect();
    assert!(covers.len() >= 4, "a different game leads different months: {covers:?}");
    assert_eq!(cards.iter().filter(|c| c.best).count(), 1);
    assert!(cards.iter().all(|c| (0.0..=1.0).contains(&c.fraction)) && cards.iter().any(|c| c.fraction == 1.0));
    let single = year_input(d(2026, 10, 14), vec![session(1, "1", at(2026, 9, 1, 21), 90.0, "PC"), session(2, "1", at(2026, 9, 2, 21), 90.0, "PC")], vec![game("1", "Hades", &[])]);
    assert!(chapter(&build(&rewind(single)), 4).is_none(), "one month is not a year of months");
}

fn owned(appid: &str, name: &str, acquired: Acquired) -> YearGame {
    YearGame { acquired, ..game(appid, name, &[]) }
}

fn shelf_world() -> RewindInput {
    let mut input = rewind(small_world());
    let games = &mut input.year.games;
    games[0].acquired = Acquired::Added(d(2026, 9, 1));
    games[1].acquired = Acquired::Added(d(2026, 9, 2));
    games[1].finished_on = Some(d(2026, 9, 3));
    games.push(YearGame { release_year: Some(2019), finished_on: Some(d(2026, 9, 2)), ..owned("3", "Old Favourite", Acquired::AlreadyHad) });
    games.push(owned("4", "Long Playing", Acquired::AlreadyHad));
    games.push(owned("5", "Fresh Arrival", Acquired::Added(d(2026, 9, 20))));
    games.push(owned("6", "No Verdict", Acquired::Unknown));
    games.push(owned("7", "Untouched Shelf", Acquired::AlreadyHad));
    games.push(owned("8", "Last Year's", Acquired::Added(d(2025, 12, 1))));
    input.year.sessions.push(session(10, "4", at(2026, 9, 4, 21), 60.0, "PC"));
    input.year.sessions.push(session(11, "6", at(2026, 9, 5, 21), 60.0, "PC"));
    input
}

type Cells<'a> = Vec<(&'a str, &'a str, &'a ShelfCell)>;

fn cells(rows: &[ShelfStage]) -> Cells<'_> {
    rows.iter().flat_map(|r| [(r.key.as_str(), "added", &r.added), (r.key.as_str(), "owned", &r.owned)]).collect()
}

#[test]
fn the_shelf_places_every_game_once_and_leaves_out_unknown_acquisitions() {
    let v = build(&shelf_world());
    let ChapterBody::Shelf { added_label, owned_label, rows, note, .. } = &chapter(&v, 9).unwrap().body else { panic!("shelf") };
    assert_eq!((added_label.as_str(), owned_label.as_str()), ("Added in 2026", "Already owned"));
    assert_eq!(rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["going", "finished", "not_started"]);
    let by: HashMap<(&str, &str), Vec<&str>> = cells(rows).into_iter().map(|(r, c, cell)| ((r, c), cell.covers.iter().map(|x| x.cover.name.as_str()).collect())).collect();
    assert_eq!(by[&("going", "added")], ["Hades"]);
    assert_eq!(by[&("finished", "added")], ["Celeste"]);
    assert_eq!(by[&("not_started", "added")], ["Fresh Arrival"]);
    assert_eq!(by[&("going", "owned")], ["Long Playing"]);
    assert_eq!(by[&("finished", "owned")], ["Old Favourite"]);
    assert_eq!(by[&("not_started", "owned")], ["Untouched Shelf"]);
    let shown: Vec<&str> = by.values().flatten().copied().collect();
    assert_eq!(shown.len(), shown.iter().collect::<BTreeSet<_>>().len(), "no game appears twice");
    assert!(!shown.contains(&"No Verdict") && !shown.contains(&"Last Year's"), "unknown and out-of-year arrivals stay out");
    assert!(note.contains("store sync"));
}

#[test]
fn the_lit_shelf_cell_labels_long_owned_finishes_with_the_release_year_never_a_purchase_year() {
    let v = build(&shelf_world());
    let ch = chapter(&v, 9).unwrap();
    assert_eq!(ch.headline, "1 finish from a game you already owned");
    let ChapterBody::Shelf { rows, line, .. } = &ch.body else { panic!("shelf") };
    let finished = rows.iter().find(|r| r.key == "finished").unwrap();
    assert!(finished.owned.lit && !finished.added.lit);
    assert_eq!(rows.iter().filter(|r| r.owned.lit).count(), 1);
    assert_eq!(finished.owned.covers[0].note.as_deref(), Some("released 2019"));
    assert!(finished.added.covers.iter().all(|c| c.note.is_none()));
    let text = format!("{:?} {line}", ch.body).to_lowercase();
    assert!(!text.contains("bought") && !text.contains("purchase"), "purchase dates are not stored: {text}");
}

#[test]
fn an_empty_shelf_cell_is_never_lit() {
    let mut input = shelf_world();
    input.year.games.retain(|g| g.name != "Old Favourite");
    let v = build(&input);
    let ChapterBody::Shelf { rows, .. } = &chapter(&v, 9).unwrap().body else { panic!("shelf") };
    let finished = rows.iter().find(|r| r.key == "finished").unwrap();
    assert_eq!(finished.owned.count, 0);
    assert!(!finished.owned.lit, "nothing to highlight in an empty cell");
}

#[test]
fn the_shelf_skips_without_added_games_or_a_long_owned_finish() {
    assert!(chapter(&build(&rewind(small_world())), 9).is_none());
    let mut quiet = rewind(small_world());
    quiet.year.games.iter_mut().for_each(|g| g.acquired = Acquired::AlreadyHad);
    assert!(chapter(&build(&quiet), 9).is_none(), "owned games that nobody finished are not a story");
    quiet.year.games[0].finished_on = Some(d(2026, 9, 3));
    assert!(chapter(&build(&quiet), 9).is_some(), "a long-owned finish is");
}

#[test]
fn the_shelf_follows_the_bought_now_and_had_before_answers() {
    let snap = |at: &str, ids: &[&str]| Snapshot { at: chrono::NaiveDate::parse_from_str(at, "%Y-%m-%d").unwrap(), total_minutes: 0, games: ids.iter().map(|i| (i.to_string(), 0)).collect(), reads: Default::default() };
    let snaps = vec![snap("2026-01-05", &["1"]), snap("2026-09-01", &["1", "2"])];
    let play = |decisions: &HashMap<String, Decision>| {
        let verdicts = acquisitions(&snaps, decisions);
        let mut input = rewind(small_world());
        input.year.games = vec![
            YearGame { acquired: combine_acquired([verdicts["1"]]), ..game("1", "Hades", &[]) },
            YearGame { acquired: combine_acquired([verdicts["2"]]), finished_on: Some(d(2026, 9, 3)), ..game("2", "Celeste", &[]) },
        ];
        let v = build(&input);
        let ChapterBody::Shelf { rows, .. } = &chapter(&v, 9).unwrap().body else { panic!("shelf") };
        let names = |pick: fn(&ShelfStage) -> &ShelfCell| rows.iter().flat_map(|r| pick(r).covers.iter().map(|c| c.cover.name.clone())).collect::<Vec<_>>();
        (names(|r| &r.added), names(|r| &r.owned))
    };
    assert_eq!(play(&HashMap::new()), (vec!["Celeste".to_string()], vec!["Hades".to_string()]), "first seen after the baseline is added");
    let before = HashMap::from([("2".to_string(), Decision::Before)]);
    assert_eq!(play(&before), (vec![], vec!["Hades".to_string(), "Celeste".to_string()]), "had before moves it across");
    let bought = HashMap::from([("2".to_string(), Decision::Bought)]);
    assert_eq!(play(&bought).0, ["Celeste"]);
}

#[test]
fn finished_lists_the_finishes_january_to_december_and_notes_what_was_set_aside() {
    let v = build(&full());
    let ch = chapter(&v, 10).unwrap();
    let ChapterBody::Finished { games, note } = &ch.body else { panic!("finished") };
    assert_eq!(ch.headline, format!("{} games to the credits", games.len()));
    assert_eq!(games[0].date_label, "22 Feb");
    assert!(games.iter().all(|g| g.hours_label.ends_with('h')));
    assert!(note.as_deref().is_some_and(|n| n.starts_with("2 games set aside")), "{note:?}");
    assert!(chapter(&build(&rewind(small_world())), 10).is_none());
    let mut done = small_world();
    done.games[0].finished_on = Some(d(2026, 9, 3));
    let single = build(&rewind(done));
    assert_eq!(chapter(&single, 10).unwrap().headline, "1 game to the credits");
}

#[test]
fn finishes_come_out_in_calendar_order() {
    let v = build(&full());
    let ChapterBody::Finished { games, .. } = &chapter(&v, 10).unwrap().body else { panic!("finished") };
    let input = full();
    let days: Vec<_> = games.iter().map(|g| input.year.games.iter().find(|y| y.appid == g.cover.appid).and_then(|y| y.finished_on).unwrap()).collect();
    assert!(days.len() > 1 && days.windows(2).all(|w| w[0] <= w[1]), "{days:?}");
}

fn hours_of(rows: &[DeviceBar]) -> f64 {
    rows.iter().map(|r| r.hours).sum()
}

#[test]
fn device_hours_store_hours_and_the_years_hours_are_the_same_number() {
    let v = build(&full());
    let ChapterBody::Devices { rows, store_strip, .. } = &chapter(&v, 8).unwrap().body else { panic!("devices") };
    let ChapterBody::Opening { hours, .. } = &chapter(&v, 1).unwrap().body else { panic!("opening") };
    let stores: f64 = store_strip.iter().map(|s| s.hours).sum();
    let device_hours = hours_of(rows);
    assert!((device_hours - stores).abs() < 1e-6, "{device_hours} against {stores}");
    assert!((device_hours.round() - hours).abs() < 1e-6, "{device_hours} against the year's {hours}");
    assert!(store_strip.len() >= 2);
    assert!(store_strip.iter().any(|s| s.key == "steam" && s.logo == "steam" && s.owned_games.is_some()));
    assert!(store_strip.iter().any(|s| s.key == "manual" && s.owned_games.is_none()), "hand-logged play is its own bucket");
}

#[test]
fn the_store_strip_hides_under_two_stores_and_devices_skip_under_two() {
    let mut input = rewind(small_world());
    input.year.sessions[1].device = "Phone".into();
    let v = build(&input);
    let ChapterBody::Devices { store_strip, .. } = &chapter(&v, 8).unwrap().body else { panic!("devices") };
    assert!(store_strip.is_empty());
    input.year.sessions[1].store = "GOG".into();
    let v = build(&input);
    let ChapterBody::Devices { store_strip, .. } = &chapter(&v, 8).unwrap().body else { panic!("devices") };
    assert_eq!(store_strip.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["steam", "gog"]);
    assert!(chapter(&build(&rewind(small_world())), 8).is_none());
}

#[test]
fn all_time_adds_before_moth_and_every_year_into_one_total() {
    let input = full();
    let v = build(&input);
    let ch = chapter(&v, 13).unwrap();
    let ChapterBody::AllTime(a) = &ch.body else { panic!("all time") };
    let years: f64 = a.years.iter().map(|y| y.hours).sum();
    assert!((a.before_hours + years - a.total_hours).abs() < 1e-6);
    assert_eq!(a.years.iter().map(|y| y.label.as_str()).collect::<Vec<_>>(), ["2025", "2026"]);
    assert!(a.years.last().unwrap().current && !a.years[0].current);
    assert!(a.before_label.is_some(), "Before Moth is one block");
    let fractions = a.before_fraction + a.years.iter().map(|y| y.fraction).sum::<f64>();
    assert!((fractions - 1.0).abs() < 1e-6);
    assert_eq!(ch.headline, a.total_label);
    assert!(a.line.ends_with("Mira."));
    assert_eq!(a.finished_total, a.finished_by_year.iter().map(|f| f.count).sum::<u32>());
    let most = a.most_played.as_ref().unwrap();
    assert!(most.before_label.is_some());
    assert_eq!(a.library.unwrap(), input.year.games.len() as u32);
    assert!(a.library_at_join.is_some() && a.added_since.is_some());
}

#[test]
fn all_time_counts_nothing_twice_when_a_session_predates_the_join_day() {
    let mut input = full();
    input.joined = Some(d(2026, 1, 1));
    let v = build(&input);
    let ChapterBody::AllTime(a) = &chapter(&v, 13).unwrap().body else { panic!("all time") };
    let years: f64 = a.years.iter().map(|y| y.hours).sum();
    assert!((a.before_hours + years - a.total_hours).abs() < 1e-6);
    assert_eq!(a.years.len(), 2, "2025 play is still counted");
}

#[test]
fn all_time_skips_in_a_month_and_without_before_moth_hours_or_a_second_year() {
    assert!(chapter(&build(&RewindInput { scope: RewindScope::Month { year: 2026, month: 8 }, ..full() }), 13).is_none());
    let one_year = rewind(small_world());
    assert!(chapter(&build(&one_year), 13).is_none());
    let mut with_before = rewind(small_world());
    with_before.year.games[0].lifetime_hours = 43.5;
    let v = build(&with_before);
    let ChapterBody::AllTime(a) = &chapter(&v, 13).unwrap().body else { panic!("all time") };
    assert_eq!(a.before_label.as_deref(), Some("40h"));
    assert_eq!(a.library_at_join, None, "no sync saw these games");
}

#[test]
fn a_drop_year_on_year_is_neutral_and_flagged() {
    let mut input = rewind(small_world());
    input.year.sessions.push(session(20, "1", at(2025, 9, 1, 21), 600.0, "PC"));
    let v = build(&input);
    let ch = chapter(&v, 12).unwrap();
    let ChapterBody::YearOnYear { big, line, negative, rows, .. } = &ch.body else { panic!("yoy") };
    assert!(*negative);
    assert_eq!((big.as_str(), line.as_str()), ("−5.5h", "a quieter year than 2025"));
    assert_eq!(ch.headline, "A quieter year than 2025");
    assert!(rows[0].down && rows[0].last_fraction == 1.0 && rows[0].this_fraction < 1.0);
    for word in ["lost", "worse", "decline", "fell", "failed"] {
        assert!(!copy_of(&v).iter().any(|c| c.to_lowercase().contains(word)), "{word}");
    }
}

#[test]
fn year_on_year_leads_with_more_finished_and_falls_back_to_hours_when_finishes_are_level() {
    let mut input = rewind(small_world());
    input.year.sessions.push(session(20, "1", at(2025, 9, 1, 21), 60.0, "PC"));
    input.year.games[0].finished_on = Some(d(2026, 9, 3));
    assert_eq!(chapter(&build(&input), 12).unwrap().headline, "+1 more finished than 2025");
    input.year.games[0].finished_on = Some(d(2025, 9, 3));
    input.year.games[1].finished_on = Some(d(2026, 9, 3));
    assert_eq!(chapter(&build(&input), 12).unwrap().headline, "+3.5h more play than 2025", "one finish each year");
}

#[test]
fn year_on_year_skips_in_a_month_with_no_last_year_and_with_no_hours_last_year() {
    assert!(chapter(&build(&RewindInput { scope: RewindScope::Month { year: 2026, month: 8 }, ..full() }), 12).is_none());
    assert!(chapter(&build(&rewind(small_world())), 12).is_none());
    let mut zero = rewind(small_world());
    zero.year.sessions.push(session(20, "1", at(2025, 9, 1, 21), 0.5, "PC"));
    let mut quiet = zero.clone();
    quiet.year.sessions.last_mut().unwrap().minutes = 0.0;
    assert!(chapter(&build(&quiet), 12).is_none());
}

#[test]
fn up_next_never_lists_a_finished_game_and_lights_the_nearest_finish() {
    let mut input = full();
    let queue = &input.up_next;
    assert!(queue.len() >= 2);
    let nearest_expected = queue.iter().filter(|q| q.done_label.is_some()).min_by(|a, b| a.left_hours.unwrap_or(f64::MAX).total_cmp(&b.left_hours.unwrap_or(f64::MAX))).map(|q| q.appid.clone());
    let v = build(&input);
    let ChapterBody::UpNext { items, .. } = &chapter(&v, 15).unwrap().body else { panic!("up next") };
    assert_eq!(items.iter().filter(|i| i.nearest).count(), usize::from(nearest_expected.is_some()));
    assert_eq!(items.iter().find(|i| i.nearest).map(|i| i.game.appid.clone()), nearest_expected);
    assert!(items.iter().filter_map(|i| i.est_date_label.as_deref()).all(|l| l.starts_with('~')));
    assert!(items.iter().filter_map(|i| i.hours_left_label.as_deref()).all(|l| l.starts_with('~') && l.ends_with("left")));
    let first = input.up_next[0].appid.clone();
    input.year.games.iter_mut().filter(|g| g.appid == first).for_each(|g| g.finished_on = Some(d(2026, 3, 1)));
    let v = build(&input);
    let ChapterBody::UpNext { items, .. } = &chapter(&v, 15).unwrap().body else { panic!("up next") };
    assert!(!items.iter().any(|i| i.game.appid == first));
}

#[test]
fn only_the_opening_the_share_card_and_the_end_are_not_content() {
    let v = build(&full());
    assert_eq!(v.content_chapters as usize, v.chapters.len() - 3);
    let thin = build(&crate::fixture_rewind::input(&thin_year(YearQuery::default()), RewindScope::Year { year: 2026 }));
    assert_eq!(thin.content_chapters as usize, thin.chapters.iter().filter(|c| ![1, 16, 17].contains(&c.id)).count());
    assert!(thin.playable);
    let bare = synthetic_ids(&[1, 16, 17]);
    assert_eq!((bare.content_chapters, bare.playable), (0, false));
    assert_eq!(ids(&v).last(), Some(&17), "the end never skips");
}

fn synthetic_ids(ids: &[usize]) -> RewindView {
    let c = |k: &str| Content { kicker: k.into(), headline: k.into(), body: ChapterBody::End { covers: vec![], tagline: String::new(), farewell: String::new(), watch_again: String::new(), back: String::new() } };
    view_of(crate::i18n::Lang::English, RewindScope::Year { year: 2026 }, ids.iter().map(|i| (*i, c("x"))).collect())
}

#[test]
fn the_counter_and_the_total_follow_the_chapters_that_play() {
    for v in [build(&full()), build(&crate::fixture_rewind::input(&thin_year(YearQuery::default()), RewindScope::Year { year: 2026 })), build(&rewind(small_world()))] {
        let n = v.chapters.len();
        for (i, c) in v.chapters.iter().enumerate() {
            assert_eq!((c.index as usize, c.counter.as_str()), (i + 1, format!("{} of {n}", i + 1).as_str()));
        }
    }
    let small = build(&rewind(small_world()));
    assert!(small.chapters.len() < 17);
}

#[test]
fn no_generated_copy_has_an_exclamation_mark_or_money() {
    let mut views = vec![build(&full()), build(&crate::fixture_rewind::input(&thin_year(YearQuery::default()), RewindScope::Year { year: 2026 })), build(&shelf_world())];
    views.push(build(&RewindInput { scope: RewindScope::Month { year: 2026, month: 8 }, ..full() }));
    for v in &views {
        for text in copy_of(v) {
            assert!(!text.contains('!'), "{text}");
            assert!(!text.contains('$') && !text.contains('€') && !text.to_lowercase().contains("price"), "{text}");
        }
        let mut fixed = vec![];
        strings(&serde_json::to_value(&v.copy).unwrap(), &mut fixed);
        assert!(fixed.iter().all(|t| !t.contains('!')));
    }
}

#[test]
fn building_the_full_year_twice_gives_the_same_new_chapters() {
    let a = serde_json::to_string(&build(&full())).unwrap();
    assert_eq!(a, serde_json::to_string(&build(&full())).unwrap());
}

fn yoy_world() -> RewindInput {
    let mut input = rewind(small_world());
    input.year.sessions.push(session(20, "1", at(2025, 9, 1, 21), 600.0, "PC"));
    input
}

#[test]
fn year_on_year_rows_carry_a_signed_delta_and_the_credits_line() {
    let v = build(&yoy_world());
    let ChapterBody::YearOnYear { rows, sub_line, .. } = &chapter(&v, 12).unwrap().body else { panic!("yoy") };
    let delta = |k: &str| rows.iter().find(|r| r.key == k).and_then(|r| r.delta_label.clone());
    assert_eq!(delta("hours").as_deref(), Some("−5.5h"));
    assert_eq!(delta("games").as_deref(), Some("+1"));
    assert_eq!(delta("finished"), None, "level rows have no chip");
    assert!(sub_line.is_none(), "nothing finished either year");
    let mut input = yoy_world();
    input.year.games[0].finished_on = Some(d(2026, 9, 3));
    let v = build(&input);
    let ChapterBody::YearOnYear { sub_line, .. } = &chapter(&v, 12).unwrap().body else { panic!("yoy") };
    assert_eq!(sub_line.as_deref(), Some("1 game to the credits this year, 0 last year"));
    let v = build(&full());
    let ChapterBody::YearOnYear { rows, sub_line, .. } = &chapter(&v, 12).unwrap().body else { panic!("yoy") };
    assert!(sub_line.as_deref().is_some_and(|s| s.contains("to the credits this year") && s.ends_with("last year")));
    for r in rows.iter().filter(|r| r.delta_label.is_some()) {
        let sign = r.delta_label.as_deref().unwrap().chars().next().unwrap();
        assert_eq!(sign == '−', r.down, "{}", r.key);
    }
}

#[test]
fn a_minutes_sized_hour_difference_reads_in_minutes() {
    let mut input = rewind(small_world());
    input.year.sessions.push(session(20, "1", at(2025, 9, 1, 21), 4.5 * 60.0 + 23.0, "PC"));
    let v = build(&input);
    let ChapterBody::YearOnYear { rows, .. } = &chapter(&v, 12).unwrap().body else { panic!("yoy") };
    assert_eq!(rows[0].delta_label.as_deref(), Some("−23m"));
}

#[test]
fn all_time_names_the_join_day_the_with_moth_total_and_the_pre_moth_stores() {
    let mut input = full();
    input.joined = Some(d(2025, 9, 28));
    let v = build(&input);
    let ChapterBody::AllTime(a) = &chapter(&v, 13).unwrap().body else { panic!("all time") };
    assert_eq!(a.joined_label.as_deref(), Some("since you joined Moth on 28 Sep 2025"));
    let years: f64 = a.years.iter().map(|y| y.hours).sum();
    assert!((a.with_moth_hours - years).abs() < 1e-6 && (a.with_moth_hours + a.before_hours - a.total_hours).abs() < 1e-6);
    assert!(a.with_moth_label.is_some());
    let note = a.provenance_note.as_deref().unwrap();
    assert!(note.starts_with("From ") && note.ends_with(", counted before Moth"), "{note}");
    input.joined = None;
    let v = build(&input);
    let ChapterBody::AllTime(a) = &chapter(&v, 13).unwrap().body else { panic!("all time") };
    assert!(a.joined_label.is_none(), "no join date, no 'since you joined'");
}

#[test]
fn the_provenance_note_names_only_stores_that_have_pre_moth_hours() {
    let mut input = rewind(small_world());
    input.year.games[0].lifetime_hours = 43.5;
    input.year.games[1].appid = "gog:2".into();
    input.year.sessions.iter_mut().filter(|s| s.appid == "2").for_each(|s| s.appid = "gog:2".into());
    let v = build(&input);
    let ChapterBody::AllTime(a) = &chapter(&v, 13).unwrap().body else { panic!("all time") };
    assert_eq!(a.provenance_note.as_deref(), Some("From Steam, counted before Moth"));
    assert_eq!(a.with_moth_label.is_some(), a.before_label.is_some());
}

#[test]
fn every_title_has_a_category_and_the_lead_counts_from_one() {
    let v = build(&full());
    let ChapterBody::Titles { lead, list, count_label } = &chapter(&v, 14).unwrap().body else { panic!("titles") };
    assert_eq!(*count_label, format!("1 of {}", list.len() + 1));
    for b in std::iter::once(lead).chain(list.iter()) {
        assert!(!b.category.is_empty() && b.category.chars().next().unwrap().is_uppercase(), "{}", b.key);
    }
    let cat = |k: &str| std::iter::once(lead).chain(list.iter()).find(|b| b.key == k).map(|b| b.category.as_str());
    assert_eq!(cat("finisher").unwrap_or("Finishing"), "Finishing");
    assert_eq!(cat("night_owl").unwrap_or("Ritual"), "Ritual");
}

#[test]
fn moments_state_their_own_count_and_the_end_says_see_you_next_year() {
    let v = build(&full());
    let ChapterBody::Moments { items, count_label } = &chapter(&v, 6).unwrap().body else { panic!("moments") };
    assert_eq!(*count_label, format!("{} moments", items.len()));
    let ChapterBody::End { farewell, .. } = &chapter(&v, 17).unwrap().body else { panic!("end") };
    assert_eq!(farewell, "See you in 2027.");
    let month = build(&RewindInput { scope: RewindScope::Month { year: 2026, month: 8 }, ..full() });
    assert!(chapter(&month, 12).is_none() && chapter(&month, 13).is_none(), "month scope has no year-on-year or all-time extras");
}
