use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;

use crate::estimate::Estimate;
use crate::glow::PullStatus;

use super::*;

fn est(total: f64, played: f64) -> Estimate {
    Estimate { total, left: (total - played).max(0.0), low: total, high: total, basis: "HowLongToBeat main story".into(), step: None, length: Default::default(), source: Default::default() }
}

fn game(id: &str, played: f64, total: f64) -> ViewGame {
    ViewGame { appid: id.into(), name: id.to_uppercase(), store: "Steam".into(), played_hours: played, estimate: Some(est(total, played)), days_quiet: Some(2), status: PullStatus::Other, pick_candidate: true, ..Default::default() }
}

fn input() -> TonightInput {
    TonightInput {
        lang: crate::i18n::Lang::English,
        dlc: Vec::new(),
        today: NaiveDate::from_ymd_opt(2026, 9, 26).unwrap(),
        hour: 21,
        minute: 14,
        goals_on: true,
        goal_hours: 14.0,
        lanes: 2,
        week_starts_sunday: false,
        games: vec![game("a", 30.0, 40.0), game("b", 0.0, 20.0), game("c", 5.0, 30.0)],
        queue: vec!["a".into(), "b".into(), "c".into()],
        live: None,
        elsewhere_appid: None,
        elsewhere_raw_appid: None,
        day_hours: BTreeMap::new(),
        day_games: BTreeMap::new(),
        total_session_hours: 14.0,
        session_count: 10,
        last_played_appid: Some("c".into()),
        reminders: HashMap::new(),
        chosen_label: None,
        goals: Vec::new(),
        recent_hours_per_week: 0.0,
    }
}

fn d(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, day).unwrap()
}

#[test]
fn night_label_follows_the_hour() {
    assert_eq!(night_title(Lang::English, d(26), 21), "Saturday");
    assert_eq!(night_title(Lang::English, d(26), 2), "Saturday");
    assert_eq!(night_title(Lang::English, d(26), 13), "Saturday");
    assert_eq!(night_title(Lang::English, d(26), 8), "Saturday");
}

#[test]
fn idle_hero_shows_the_last_played_game_with_the_plan_date() {
    let v = build(&input());
    assert_eq!(v.now.state, NowState::Idle);
    let g = v.now.game.unwrap();
    assert_eq!(g.appid, "c");
    assert_eq!(v.now.last_played_ago.as_deref(), Some("2 days ago"));
    assert_eq!(g.percent, Some(17));
    assert!(g.estimate.in_plan);
    assert_eq!(g.estimate.weekly_hours, 7.0);
}

#[test]
fn recording_hero_uses_live_hours_and_lane_zero() {
    let mut inp = input();
    inp.live = Some(LiveIn { appid: "a".into(), paused: false, started_clock: "20:14".into(), source_label: "Steam".into(), played_secs: 3600.0 });
    let v = build(&inp);
    assert_eq!(v.now.state, NowState::Recording);
    assert_eq!(v.now.since.as_deref(), Some("20:14"));
    let g = v.now.game.unwrap();
    assert_eq!(g.played_label, "31h played");
    assert_eq!(v.now.played_label.as_deref(), Some("1h"));
    assert_eq!(g.estimate.left_hours, Some(9.0));
    assert_eq!(v.plan.lane_rows[0].bars[0].appid, "a");
    assert!(v.plan.lane_rows[0].bars[0].live);
}

#[test]
fn past_every_estimate_and_endless_have_their_own_kinds() {
    let mut inp = input();
    inp.games[0].estimate = Some(est(30.0, 30.0));
    inp.last_played_appid = Some("a".into());
    assert_eq!(build(&inp).now.game.unwrap().estimate.kind, EstimateKind::PastEstimate);
    inp.games[0].endless = true;
    let g = build(&inp).now.game.unwrap();
    assert_eq!((g.estimate.kind, g.percent), (EstimateKind::Endless, None));
}

#[test]
fn hero_sentence_comes_as_text_and_mono_parts() {
    let v = build(&input());
    let parts = v.now.game.unwrap().estimate.parts;
    let text: String = parts.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(text, "About 25h left. At 7h a week you'll finish around 31 Oct.");
    assert_eq!(parts.iter().filter(|p| p.mono).map(|p| p.text.as_str()).collect::<Vec<_>>(), ["25h", "7h", "31 Oct"]);
    let mut inp = input();
    inp.games[2].estimate = Some(Estimate { step: Some("main story".into()), ..est(30.0, 5.0) });
    let text: String = build(&inp).now.game.unwrap().estimate.parts.iter().map(|p| p.text.as_str()).collect();
    assert!(text.contains("left (main story). At"));
}

#[test]
fn hero_progress_labels() {
    let mut inp = input();
    inp.games[2].session_count = 1;
    inp.last_played_appid = Some("c".into());
    let g = build(&inp).now.game.unwrap();
    assert_eq!((g.played_label.as_str(), g.percent_label.as_str()), ("5h played over 1 session", "17% done"));
    inp.games[2].session_count = 6;
    assert_eq!(build(&inp).now.game.unwrap().played_label, "5h played over 6 sessions");
    inp.games[2].endless = true;
    assert_eq!(build(&inp).now.game.unwrap().percent_label, "No ending");
}

#[test]
fn the_chip_picked_this_evening_comes_back_as_the_chosen_slot() {
    let mut i = input();
    assert_eq!(build(&i).picks.chosen, None);
    let label = build(&i).picks.slots[2].label.clone();
    i.chosen_label = Some(label);
    assert_eq!(build(&i).picks.chosen, Some(2));
    i.chosen_label = Some("a length that is gone".into());
    assert_eq!(build(&i).picks.chosen, None);
}

#[test]
fn all_four_slots_carry_up_to_three_picks() {
    let v = build(&input());
    assert_eq!(v.picks.slots.len(), 4);
    assert!(v.picks.slots.iter().all(|s| s.picks.len() <= 3 && !s.picks.is_empty()));
    assert_eq!(v.picks.usual_label, "1.4h");
}

#[test]
fn a_queue_that_fits_in_one_week_says_week_not_weeks() {
    let mut i = input();
    i.goal_hours = 100.0;
    let v = build(&i);
    assert!(v.up_next.summary.contains("Roughly 1 week at 100h a week."), "{}", v.up_next.summary);
}

#[test]
fn up_next_lists_position_meta_and_summary() {
    let v = build(&input());
    let items = &v.up_next.items;
    assert_eq!(items.iter().map(|i| i.position).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(items[0].meta, "~10h left");
    assert_eq!(items[1].line, "~20h left · not started");
    assert!(v.up_next.summary.starts_with("3 games, about 55h left. Roughly 4 weeks at 14h a week."));
    assert_eq!(items[1].done_label.as_deref(), Some("done ~6 Oct"));
}

#[test]
fn install_data_labels_up_next_and_picks_but_never_touches_the_plan() {
    let plain = build(&input());
    assert!(plain.up_next.items.iter().all(|i| i.install_note.is_none()), "nothing scanned: nothing labelled");
    let mut inp = input();
    inp.games[0].installed = Some(true);
    inp.games[1].installed = Some(false);
    inp.games[2].installed = Some(false);
    inp.games[2].wishlist = true;
    let v = build(&inp);
    let notes: Vec<Option<&str>> = v.up_next.items.iter().map(|i| i.install_note.as_deref()).collect();
    assert_eq!(notes, [None, Some("Not installed"), None], "installed and wishlist games carry no chip");
    let one_hour = &v.picks.slots[1].picks;
    assert!(one_hour.iter().any(|p| p.appid == "b" && p.why.ends_with("Not installed.")));
    assert!(one_hour.iter().filter(|p| p.appid == "b").all(|p| p.not_installed), "a not-installed pick says so, so the screen has no Play for it");
    assert!(one_hour.iter().filter(|p| p.appid == "a").all(|p| !p.not_installed));
    assert_eq!(serde_json::to_string(&v.plan).unwrap(), serde_json::to_string(&plain.plan).unwrap(), "the plan is unchanged");
}

#[test]
fn a_queued_game_with_no_length_is_left_off_the_timeline_with_a_way_forward_not_given_a_guessed_date() {
    let mut inp = input();
    inp.games[0].estimate = None;
    let v = build(&inp);
    assert_eq!(v.plan.games_planned, 2);
    assert!(v.plan.lane_rows.iter().flat_map(|l| &l.bars).all(|b| b.appid != "a"), "no bar, so no invented dates");
    let note = v.plan.no_length.expect("the plan says why a game is missing");
    assert_eq!(note, "1 game has no length yet, so it isn't on the timeline.");
    assert_eq!(v.plan.no_length_games.len(), 1);
    let missing = &v.plan.no_length_games[0];
    assert_eq!((missing.appid.as_str(), missing.name.as_str()), ("a", inp.games[0].name.as_str()));
    assert_eq!(missing.sub, format!("No length yet · {}", inp.games[0].store));
    assert!(build(&input()).plan.no_length_games.is_empty());
    assert!(v.up_next.summary.ends_with("1 game has no length yet and isn't counted."), "{}", v.up_next.summary);
    assert!(build(&input()).plan.no_length.is_none());
}

#[test]
fn the_now_card_says_what_to_do_when_the_live_game_has_no_length() {
    let mut inp = input();
    inp.games[0].estimate = None;
    let sentence = estimate_sentence(Lang::English, &inp.games[0], 1.0, &plan(&plan_games(&inp, &inp.games.iter().map(|g| (g.appid.as_str(), g)).collect(), 0.0), inp.lanes, inp.goal_hours), inp.today);
    assert!(!sentence.parts.is_empty(), "never a blank line");
}

#[test]
fn plan_flags_late_deadlines_and_reports_the_note_numbers() {
    let mut inp = input();
    inp.games[1].due = Some(d(30));
    let v = build(&inp);
    assert_eq!(v.plan.lanes, 2);
    assert_eq!(v.plan.games_planned, 3);
    assert_eq!(v.plan.late_count, 1);
    assert_eq!(v.plan.late_label.as_deref(), Some("1 game misses its goal"));
    let flag = &v.plan.lane_rows.iter().flat_map(|l| &l.deadlines).next().unwrap();
    assert!(flag.late && flag.at > 0.0 && flag.at < 1.0);
    assert!(v.plan.note.starts_with("Your 14h a week, split across 2 games: about 7h each."));
    assert_eq!(v.plan.footer, "3 games planned");
    assert!(v.plan.done_line.starts_with("Everything done by ") && v.plan.done_line.ends_with(" at 14h a week, 2 games side by side"), "{}", v.plan.done_line);
    let bar = &v.plan.lane_rows[0].bars[0];
    assert!(bar.start_at < bar.end_at);
}

#[test]
fn the_plan_carries_the_pace_sliders_range_and_marks() {
    let mut inp = input();
    let plain = build(&inp).plan;
    assert_eq!((plain.min_hours, plain.max_hours), (GOAL_MIN_HOURS, GOAL_MAX_HOURS));
    assert_eq!(plain.on_time_hours, None, "nothing has a date");
    inp.games[1].due = Some(inp.today + chrono::Duration::days(14));
    let late = build(&inp).plan;
    let need = late.on_time_hours.expect("a pace that makes the date");
    assert!(need > 14.0 && need <= GOAL_MAX_HOURS, "{need}");
    inp.goal_hours = need;
    assert_eq!(build(&inp).plan.late_count, 0);
    inp.goal_hours = need - 1.0;
    assert_eq!(build(&inp).plan.late_count, 1);
    inp.games[1].due = Some(inp.today);
    assert_eq!(build(&inp).plan.on_time_hours, None, "no pace in range makes a date that is today");
    inp.day_hours = (1..=40).map(|i| (inp.today - chrono::Duration::days(i), 6.0 / 7.0)).collect();
    assert_eq!(build(&inp).plan.recent_hours, Some(6.0));
    inp.day_hours = (1..=20).map(|i| (inp.today - chrono::Duration::days(i), 6.0 / 7.0)).collect();
    assert_eq!(build(&inp).plan.recent_hours, None, "under four weeks of history");
}

#[test]
fn week_tiles_honour_week_start_and_show_totals() {
    let mut inp = input();
    inp.day_hours.insert(d(22), 2.0);
    inp.day_hours.insert(d(26), 1.0);
    inp.day_games.insert(d(22), vec![("a".into(), 2.0)]);
    inp.day_hours.insert(d(17), 1.0);
    let v = build(&inp).week;
    assert_eq!(v.tiles[0].date, "2026-09-21");
    assert_eq!(v.tiles[1].state, TileState::Played);
    assert_eq!(v.tiles[0].state, TileState::Empty);
    assert!(v.tiles[5].today);
    assert_eq!(v.tiles[5].state, TileState::Planned);
    assert_eq!(v.total_label, "3h");
    assert_eq!(v.tiles[1].hours_label, "2h");
    assert_eq!(v.tiles[0].hours_label, "–");
    assert_eq!(v.tiles[5].hours_label, "A");
    assert_eq!(v.vs_last_label, "+2h vs last week");
    assert_eq!(v.of_label, "of 14h played");
    assert_eq!(v.note, "11h to go, 2 days left.");
    assert_eq!(v.goal.unwrap().label, "14h");
    inp.week_starts_sunday = true;
    assert_eq!(build(&inp).week.tiles[0].date, "2026-09-20");
}

#[test]
fn week_without_goals_has_no_goal_and_counts_nights() {
    let mut inp = input();
    inp.goals_on = false;
    let w = build(&inp).week;
    assert!(w.goal.is_none());
    assert_eq!(w.of_label, "played · 1 day left");
    assert_eq!(w.note, "2 days left this week.");
}

#[test]
fn planned_nights_know_their_reminder() {
    let mut inp = input();
    let planned = build(&inp).week.tiles[6].game.clone().unwrap();
    inp.reminders.insert("2026-09-27".into(), planned.appid);
    let t = &build(&inp).week.tiles[6];
    assert!(t.can_remind && t.reminder);
}

#[test]
fn streak_needs_goals_and_two_nights() {
    let mut inp = input();
    inp.day_hours.insert(d(25), 1.0);
    assert!(build(&inp).header.streak.is_none());
    inp.day_hours.insert(d(24), 1.0);
    assert_eq!(build(&inp).header.streak.unwrap().label, "2 days in a row");
    inp.goals_on = false;
    assert!(build(&inp).header.streak.is_none());
}

#[test]
fn radar_orders_by_release_and_marks_queue_and_alerts() {
    let mut inp = input();
    let wish = |id: &str, days: i64| ViewGame { wishlist: true, release_in_days: Some(days), hltb_main: Some(12.0), pick_candidate: false, ..game(id, 0.0, 12.0) };
    inp.games.extend([wish("w1", 21), wish("w2", -1), wish("w3", -60), wish("w4", 1)]);
    inp.games.last_mut().unwrap().has_alert = true;
    inp.queue.push("w2".into());
    let r = build(&inp).radar;
    let names: Vec<_> = r.items.iter().map(|i| (i.appid.as_str(), i.when.as_str())).collect();
    assert_eq!(names, [("w2", "Out yesterday"), ("w3", "Out now"), ("w4", "Tomorrow"), ("w1", "In 21 days")]);
    assert!(r.items[0].in_up_next && r.items[2].alert);
    assert_eq!(r.items[0].line, "~12h");
        assert_eq!(r.total, 4);
    assert_eq!(r.subtitle, "4 wishlisted games and DLC; next out is W4 in 1 day.");
}

#[test]
fn a_long_released_wishlist_game_stays_on_the_radar_after_the_upcoming_ones_but_old_dlc_does_not() {
    let mut inp = input();
    let wish = |id: &str, days: i64| ViewGame { wishlist: true, release_in_days: Some(days), pick_candidate: false, ..game(id, 0.0, 12.0) };
    inp.games.extend([wish("old", -595), wish("older", -700), wish("soon", 4)]);
    inp.dlc = vec![DlcIn { appid: "d".into(), name: "Old pack".into(), parent_appid: "p".into(), parent_name: "Parent".into(), release_in_days: -90 }];
    let r = build(&inp).radar;
    assert_eq!(r.items.iter().map(|i| (i.appid.as_str(), i.out)).collect::<Vec<_>>(), [("old", true), ("older", true), ("soon", false)]);
    assert_eq!(r.items[0].when, "Out now");
    assert_eq!(r.total, 3);
}

#[test]
fn radar_mixes_dlc_of_owned_games_in_by_date_and_names_the_game_it_belongs_to() {
    let mut inp = input();
    let wish = |id: &str, days: i64| ViewGame { wishlist: true, release_in_days: Some(days), pick_candidate: false, ..game(id, 0.0, 12.0) };
    inp.games.push(wish("w1", 10));
    inp.dlc = vec![
        DlcIn { appid: "d1".into(), name: "Expansion".into(), parent_appid: "p1".into(), parent_name: "Parent".into(), release_in_days: 3 },
        DlcIn { appid: "d2".into(), name: "Old pack".into(), parent_appid: "p1".into(), parent_name: "Parent".into(), release_in_days: -90 },
    ];
    let r = build(&inp).radar;
    let ids: Vec<_> = r.items.iter().map(|i| i.appid.as_str()).collect();
    assert_eq!(ids, ["d1", "w1"]);
    let dlc = r.items[0].dlc_of.as_ref().unwrap();
    assert_eq!((dlc.appid.as_str(), dlc.name.as_str()), ("p1", "Parent"));
    assert!(!r.items[0].alert && !r.items[0].in_up_next && r.items[1].dlc_of.is_none());
    assert!(r.subtitle.contains("Expansion in 3 days"));
    assert_eq!(r.total, 2);
}

#[test]
fn reorder_keeps_hidden_entries_in_place() {
    let selected: Vec<String> = ["a", "x", "b", "c"].iter().map(|s| s.to_string()).collect();
    let shown = |a: &str| a != "x";
    assert_eq!(reorder_queue(&selected, shown, "c", 0), ["c", "x", "a", "b"]);
    assert_eq!(reorder_queue(&selected, shown, "a", 99), ["b", "x", "c", "a"]);
    assert_eq!(reorder_queue(&selected, shown, "zzz", 0), selected);
}

#[test]
fn the_plan_offers_real_weekly_hours_only_when_they_are_far_off() {
    let today = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
    let days = |per_day: f64, n: i64| -> BTreeMap<NaiveDate, f64> { (1..=n).map(|i| (today - chrono::Duration::days(i), per_day)).collect() };
    let check = reality_check(Lang::English, &days(6.0 / 7.0, 40), today, 14.0).expect("6h against 14h");
    assert_eq!((check.text.as_str(), check.action.as_str(), check.hours), ("Planned: 14h a week. The last 4 weeks averaged 6h.", "Use 6h", 6));
    assert!(reality_check(Lang::English, &days(12.0 / 7.0, 40), today, 14.0).is_none(), "12h is close enough to 14h");
    assert!(reality_check(Lang::English, &days(6.0 / 7.0, 20), today, 14.0).is_none(), "under four weeks of history");
    assert!(reality_check(Lang::English, &BTreeMap::new(), today, 14.0).is_none());
}

#[test]
fn the_wishlist_lists_every_game_with_three_orders_stores_and_the_added_day() {
    let mut inp = input();
    let day = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok();
    let wish = |id: &str, days: Option<i64>, added: Option<&str>| ViewGame { wishlist: true, release_in_days: days, wishlist_added: added.and_then(day), stores: vec!["Steam".into(), "GOG".into()], ..game(id, 0.0, 10.0) };
    inp.games = vec![wish("b", Some(5), Some("2026-01-02")), wish("a", Some(-60), None), wish("d", None, Some("2025-11-02")), wish("c", Some(0), Some("2026-03-04"))];
    inp.games.extend([ViewGame { hours_last_14_days: 3.5, ..game("p1", 9.0, 20.0) }, ViewGame { hours_last_14_days: 6.0, ..game("p2", 9.0, 20.0) }, game("p3", 9.0, 20.0)]);
    let v = build(&inp);
    assert_eq!(v.radar.orders.release, ["c", "a", "b", "d"]);
    assert_eq!(v.radar.items.len(), 4);
    assert!(v.radar.more.is_empty());
    assert_eq!(v.radar.orders.name, ["a", "b", "c", "d"]);
    assert_eq!(v.radar.orders.added, ["c", "b", "d", "a"]);
    let d = v.radar.items.iter().find(|i| i.appid == "d").unwrap();
    assert_eq!((d.when.as_str(), d.stores.clone(), d.added_text.as_str()), ("Date not announced", vec!["Steam".to_string(), "GOG".to_string()], "Added 2 Nov 2025"));
    assert_eq!(v.radar.items.iter().find(|i| i.appid == "a").unwrap().added_text, "");
    let lately: Vec<(&str, &str)> = v.lately.iter().map(|l| (l.appid.as_str(), l.hours_label.as_str())).collect();
    assert_eq!(lately, [("p2", "6h in 2 weeks"), ("p1", "3.5h in 2 weeks")]);
}

#[test]
fn lately_skips_games_already_played_this_week_and_empty_states_have_lines() {
    let mut inp = input();
    inp.games = vec![ViewGame { hours_last_14_days: 5.0, ..game("a", 9.0, 20.0) }, ViewGame { hours_last_14_days: 2.0, ..game("b", 9.0, 20.0) }];
    inp.day_games.insert(d(26), vec![("A".to_string(), 1.0)]);
    let v = build(&inp);
    assert_eq!(v.lately.iter().map(|l| l.appid.as_str()).collect::<Vec<_>>(), ["b"]);
    assert_eq!(v.radar.subtitle, "No wishlisted games yet.");
    assert!(v.picks.empty_note.is_none());
    inp.games.clear();
    inp.queue.clear();
    assert!(build(&inp).picks.empty_note.is_some());
}

#[test]
fn a_live_app_with_no_card_adds_its_hours_to_no_other_game() {
    let mut inp = input();
    let before = build(&inp).now.game.unwrap().played_label;
    inp.live = Some(LiveIn { appid: "nocard".into(), paused: false, started_clock: "20:14".into(), source_label: "Steam".into(), played_secs: 7200.0 });
    let now = build(&inp).now;
    assert_eq!(now.game.unwrap().played_label, before);
}

fn note_ids(inp: &TonightInput) -> Vec<(String, NoteKind)> {
    build(inp).notes.into_iter().map(|n| (n.appid, n.kind)).collect()
}

#[test]
fn notes_cover_just_out_near_the_end_going_dark_and_gone_quiet() {
    let mut inp = input();
    let wish = |id: &str, days: i64| ViewGame { wishlist: true, release_in_days: Some(days), hltb_main: Some(12.0), pick_candidate: false, ..game(id, 0.0, 12.0) };
    inp.games = vec![
        ViewGame { days_quiet: Some(5), ..game("near", 18.5, 20.0) },
        ViewGame { days_quiet: Some(25), ..game("dark", 5.0, 40.0) },
        ViewGame { days_quiet: Some(60), ..game("quiet", 5.0, 40.0) },
        ViewGame { days_quiet: Some(60), ..game("unqueued", 5.0, 40.0) },
        wish("w1", -1),
        wish("w2", -10),
        wish("w3", 2),
    ];
    inp.queue = vec!["dark".into(), "quiet".into()];
    let v = build(&inp);
    let ids: Vec<_> = v.notes.iter().map(|n| (n.appid.as_str(), n.kind)).collect();
    assert_eq!(ids, [("w1", NoteKind::JustOut), ("near", NoteKind::NearEnd), ("dark", NoteKind::GoingDark), ("quiet", NoteKind::GoneQuiet)]);
    assert_eq!(v.notes[0].title, "W1 is out");
    let text = |n: &NoteItem| n.line.iter().map(|p| p.text.as_str()).collect::<String>();
    assert_eq!(text(&v.notes[0]), "Released yesterday. About 12h to beat.");
    assert_eq!(v.notes[1].title, "NEAR is 1.5h from the end");
    assert_eq!(text(&v.notes[2]), "25 days since you played, 5h in all. Play it again or set it aside.");
    assert_eq!(v.notes[3].title, "QUIET hasn't been played in 60 days");
    assert_eq!(text(&v.notes[3]), "Still in your queue, about 35h left. Keep it or set it aside.");
    assert!(v.notes[2].line[0].mono && !v.notes[2].line[1].mono);
}

#[test]
fn notes_skip_live_queued_wishlist_finished_and_played_today() {
    let mut inp = input();
    inp.games = vec![
        ViewGame { days_quiet: Some(30), ..game("live", 5.0, 40.0) },
        ViewGame { days_quiet: Some(30), played_today: true, ..game("today", 5.0, 40.0) },
        ViewGame { days_quiet: Some(30), status: PullStatus::SetAside, ..game("aside", 5.0, 40.0) },
        ViewGame { wishlist: true, release_in_days: Some(0), pick_candidate: false, ..game("queued", 0.0, 10.0) },
    ];
    inp.queue = vec!["live".into(), "today".into(), "aside".into(), "queued".into()];
    inp.live = Some(LiveIn { appid: "live".into(), paused: false, started_clock: "20:00".into(), source_label: "Steam".into(), played_secs: 60.0 });
    assert!(note_ids(&inp).is_empty());
}

#[test]
fn notes_are_capped_and_one_per_game() {
    let mut inp = input();
    inp.games = (0..20).map(|i| ViewGame { days_quiet: Some(45), ..game(&format!("g{i}"), 5.0, 40.0) }).collect();
    inp.queue = inp.games.iter().map(|g| g.appid.clone()).collect();
    assert_eq!(build(&inp).notes.len(), 12);
    inp.games = vec![ViewGame { days_quiet: Some(25), ..game("a", 19.0, 20.0) }];
    inp.queue = vec!["a".into()];
    assert_eq!(note_ids(&inp), [("a".to_string(), NoteKind::NearEnd)]);
}

#[test]
fn a_game_recorded_on_another_device_gets_its_own_progress_unless_this_device_records_it() {
    let mut inp = input();
    inp.elsewhere_appid = Some("a".into());
    let v = build(&inp);
    let e = v.now.elsewhere.expect("shown");
    assert_eq!(e.appid, "a");
    assert!(e.percent.is_some());
    let flags: Vec<(bool, bool)> = v.up_next.items.iter().map(|i| (i.live, i.elsewhere)).collect();
    assert_eq!(flags, [(false, true), (false, false), (false, false)]);
    inp.live = Some(LiveIn { appid: "a".into(), paused: false, started_clock: "20:00".into(), source_label: "Steam".into(), played_secs: 60.0 });
    assert!(build(&inp).now.elsewhere.is_none());
    assert_eq!((build(&inp).up_next.items[0].live, build(&inp).up_next.items[0].elsewhere), (true, false));
    inp.live = None;
    inp.elsewhere_raw_appid = Some("gog:a".into());
    let merged = build(&inp).now.elsewhere.expect("shown");
    assert_eq!(merged.appid, "gog:a");
    assert!(merged.percent.is_some());
    inp.elsewhere_appid = Some("gone".into());
    assert!(build(&inp).now.elsewhere.is_none());
}

#[test]
fn coming_up_groups_by_month_then_later_then_undated_and_counts_the_filters() {
    let mut inp = input();
    let wish = |id: &str, days: Option<i64>| ViewGame { wishlist: true, release_in_days: days, pick_candidate: false, ..game(id, 0.0, 12.0) };
    inp.games.push(wish("w1", Some(2)));
    inp.games.push(wish("w2", Some(400)));
    inp.games.push(wish("w3", None));
    inp.dlc = vec![DlcIn { appid: "d1".into(), name: "Expansion".into(), parent_appid: "p1".into(), parent_name: "Parent".into(), release_in_days: 3 }];
    let v = coming_up_view(&inp);
    let shape: Vec<(String, Vec<&str>)> = v.months.iter().map(|m| (m.label.clone(), m.items.iter().map(|i| i.appid.as_str()).collect())).collect();
    assert_eq!(shape.first().unwrap().1, ["w1", "d1"]);
    assert!(shape.iter().any(|(l, ids)| l.starts_with("Later in") && ids == &["w2"]));
    assert_eq!(shape.last().unwrap(), &("No date yet".to_string(), vec!["w3"]));
    let labels: Vec<&str> = v.filters.iter().map(|f| f.label.as_str()).collect();
    assert_eq!(labels, ["All 4", "Wishlist 3", "DLC 1"]);
}

#[test]
fn coming_up_is_chronological_with_released_games() {
    let mut inp = input();
    let wish = |id: &str, days: i64| ViewGame { wishlist: true, release_in_days: Some(days), pick_candidate: false, ..game(id, 0.0, 12.0) };
    inp.games.extend([wish("soon", 4), wish("old", -534), wish("older", -700)]);
    let v = coming_up_view(&inp);
    assert_eq!(v.months.iter().flat_map(|m| m.items.iter().map(|i| i.appid.as_str())).collect::<Vec<_>>(), ["older", "old", "soon"]);
    assert_eq!(v.filters.len(), 3);
    assert_eq!(v.title, "Wishlist");
}

fn kind(inp: &TonightInput, kind: PickKind) -> Vec<(String, String)> {
    let v = build(inp);
    v.picks.kinds.into_iter().find(|k| k.kind == kind).unwrap().picks.into_iter().map(|p| (p.appid, p.why)).collect()
}

fn only(games: Vec<ViewGame>) -> TonightInput {
    let games = std::iter::once(game("hero", 0.0, 0.0)).chain(games).collect();
    TonightInput { games, queue: Vec::new(), last_played_appid: Some("hero".into()), ..input() }
}

#[test]
fn the_game_on_the_now_card_is_left_out_of_every_kind() {
    let quiet = ViewGame { days_quiet: Some(70), ..game("same", 30.0, 38.0) };
    let mut inp = only(vec![quiet.clone(), game("other", 2.0, 8.0)]);
    inp.last_played_appid = Some("same".into());
    assert_eq!(kind(&inp, PickKind::Short).into_iter().map(|p| p.0).collect::<Vec<_>>(), ["other"]);
    assert!(kind(&inp, PickKind::Stopped).is_empty());
    inp.last_played_appid = Some("hero".into());
    assert_eq!(kind(&inp, PickKind::Stopped).into_iter().map(|p| p.0).collect::<Vec<_>>(), ["same"]);
}

#[test]
fn short_games_list_the_least_left_first_and_leave_out_the_ones_being_played() {
    let inp = only(vec![game("two", 8.0, 10.0), game("six", 4.0, 10.0), game("long", 1.0, 40.0), ViewGame { playing: true, ..game("now", 9.0, 10.0) }]);
    assert_eq!(kind(&inp, PickKind::Short), [("two".into(), "About 2h left. About 2 evenings.".into()), ("six".into(), "About 6h left. About 5 evenings.".into())]);
}

#[test]
fn stopped_games_list_the_most_hours_in_first_and_skip_finished_and_set_aside() {
    let quiet = |id: &str, played: f64, days: i64| ViewGame { days_quiet: Some(days), ..game(id, played, 80.0) };
    let inp = only(vec![
        quiet("small", 12.0, 70),
        quiet("big", 61.0, 63),
        quiet("recent", 90.0, 10),
        ViewGame { status: PullStatus::SetAside, ..quiet("aside", 70.0, 200) },
        ViewGame { status: PullStatus::Finished, ..quiet("done", 80.0, 200) },
    ]);
    assert_eq!(kind(&inp, PickKind::Stopped), [("big".into(), "Played 9 weeks ago. 61h in.".into()), ("small".into(), "Played 10 weeks ago. 12h in.".into())]);
}

#[test]
fn hidden_gems_list_the_longest_owned_first_and_skip_played_and_recent_games() {
    let owned = |id: &str, played: f64, quiet: Option<i64>, y, m, before| ViewGame {
        days_quiet: quiet,
        owned_since: Some(crate::year_view::OwnedSince { date: NaiveDate::from_ymd_opt(y, m, 3).unwrap(), before }),
        ..game(id, played, 20.0)
    };
    let inp = only(vec![
        owned("late", 0.0, None, 2026, 3, false),
        owned("old", 0.0, None, 2025, 3, false),
        owned("base", 0.0, None, 2025, 11, true),
        owned("once", 0.5, Some(300), 2024, 1, false),
        owned("new", 0.0, None, 2026, 9, false),
    ]);
    assert_eq!(
        kind(&inp, PickKind::Gems),
        [("old".into(), "Owned since March 2025.".into()), ("base".into(), "Owned since before November 2025.".into()), ("late".into(), "Owned since March 2026.".into())]
    );
}
