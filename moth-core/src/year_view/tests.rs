use chrono::{Duration, NaiveDate, NaiveDateTime};

use super::*;

fn day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn at(s: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").unwrap()
}

fn session(id: i64, appid: &str, start: &str, minutes: f64) -> YearSession {
    let start = at(start);
    YearSession { id, appid: appid.into(), start, end: Some(start + Duration::seconds((minutes * 60.0) as i64)), minutes, kind: "auto".into(), source: None, device: "PC".into(), store: "Steam".into(), edited: false, recovered: false, clock_off: None }
}

fn game(appid: &str, name: &str) -> YearGame {
    YearGame { appid: appid.into(), name: name.into(), genres: vec!["Action".into()], ..Default::default() }
}

fn input(today: &str, sessions: Vec<YearSession>, games: Vec<YearGame>) -> YearInput {
    YearInput {
        lang: crate::i18n::Lang::English,
        today: day(today),
        query: YearQuery::default(),
        week_starts_sunday: false,
        goals_on: false,
        goal_hours: 14.0,
        display_name: None,
        avatar_url: None,
        tracking_since: None,
        sessions,
        games,
        untracked: vec![],
        live: None,
    }
}

fn thin() -> YearInput {
    let sessions = vec![
        session(1, "1", "2026-08-13T20:00", 60.0),
        session(2, "1", "2026-08-14T21:30", 90.0),
        session(3, "2", "2026-08-20T22:00", 30.0),
        session(4, "1", "2026-08-26T19:00", 45.0),
    ];
    input("2026-08-26", sessions, vec![game("1", "Silksong"), game("2", "Balatro")])
}

#[test]
fn the_recording_start_reads_as_a_date_in_its_sentence() {
    use crate::i18n::Lang;
    let note = |lang| {
        let mut i = thin();
        i.lang = lang;
        let v = build(&i);
        (v.watching_note.unwrap_or_default(), v.card.stats[0].sub.clone())
    };
    assert_eq!(note(Lang::German), ("Moth zeichnet seit dem 13. Aug auf.".to_string(), "von 14 seit dem 13. Aug".to_string()));
    assert_eq!(note(Lang::Estonian).0, "Moth on salvestanud 13. augustist.");
    assert_eq!(note(Lang::Latvian).0, "Moth ieraksta kop\u{161} 13. augusta.");
    assert_eq!(note(Lang::Italian).1, "su 14 dal 13 ago");
}

#[test]
fn the_heat_chart_note_says_since_the_recording_start_with_each_languages_own_preposition() {
    use crate::i18n::Lang;
    let note = |lang| {
        let mut i = thin();
        i.lang = lang;
        build(&i).time.heat.unwrap().note
    };
    assert!(note(Lang::German).contains("seit dem 13. Aug"), "{}", note(Lang::German));
    assert!(note(Lang::Polish).contains("od 13 sie"), "{}", note(Lang::Polish));
    assert!(note(Lang::English).contains("since 13 Aug"), "{}", note(Lang::English));
    assert!(note(Lang::Italian).contains("dal 13 ago"), "{}", note(Lang::Italian));
    assert!(note(Lang::Swedish).contains("sedan 13 aug"), "{}", note(Lang::Swedish));
}

#[test]
fn the_biggest_month_sentence_starts_with_a_capital_in_every_language() {
    use crate::i18n::Lang;
    let mut sessions = vec![];
    for (i, m) in ["2026-03-10T20:00", "2026-04-10T20:00"].iter().enumerate() {
        sessions.push(session(i as i64 + 1, "1", m, 120.0 * (i as f64 + 1.0)));
    }
    for lang in [Lang::Czech, Lang::Danish, Lang::Finnish] {
        let mut i = input("2026-08-26", sessions.clone(), vec![game("1", "Silksong")]);
        i.lang = lang;
        let note = build(&i).time.months.unwrap().note;
        let first = note.chars().next().unwrap();
        assert!(first.is_uppercase(), "{lang:?}: {note}");
    }
}

#[test]
fn the_overview_lead_starts_with_a_capital_where_the_month_opens_the_sentence() {
    use crate::i18n::Lang;
    let two = vec![session(1, "1", "2026-03-10T20:00", 120.0), session(2, "1", "2026-04-10T20:00", 240.0)];
    let one = vec![session(1, "1", "2026-03-10T20:00", 120.0)];
    for lang in [Lang::Danish, Lang::Russian, Lang::Hungarian, Lang::Finnish, Lang::Norwegian, Lang::Swedish, Lang::Ukrainian] {
        for sessions in [&two, &one] {
            let mut i = input("2026-08-26", sessions.clone(), vec![game("1", "Silksong")]);
            i.lang = lang;
            let lead = build(&i).overview.lead;
            assert!(lead.chars().next().unwrap().is_uppercase(), "{lang:?}: {lead}");
        }
    }
}

#[test]
fn a_single_finish_takes_the_singular_on_the_year_card() {
    use crate::i18n::Lang;
    let sentence = |lang| {
        let mut i = thin();
        i.lang = lang;
        i.games[0].finished_on = Some(day("2026-08-14"));
        build(&i).card.sentence
    };
    assert!(sentence(Lang::German).contains("1 durchgespielt"), "{}", sentence(Lang::German));
    assert!(sentence(Lang::Swedish).contains("1 avklarat"), "{}", sentence(Lang::Swedish));
    assert!(sentence(Lang::French).contains("1 termin\u{e9}") && !sentence(Lang::French).contains("termin\u{e9}(s)"), "{}", sentence(Lang::French));
}

#[test]
fn a_thin_history_says_when_watching_began_and_hides_comparisons() {
    let v = build(&thin());
    assert_eq!(v.watching_note.as_deref(), Some("Moth has been recording since 13 Aug."));
    assert!(v.card.delta.is_none());
    assert_eq!(v.overview.months.iter().filter(|m| !m.empty).count(), 1);
    assert!(v.time.running.as_ref().unwrap().last_year.is_none());
    assert!(v.time.months.as_ref().unwrap().bars.iter().all(|b| b.last_year.is_none()));
    assert_eq!(v.card.stats[0].sub, "of 14 since 13 Aug");
}

#[test]
fn the_heat_grid_starts_at_the_first_recorded_day() {
    let heat = build(&thin()).time.heat.unwrap();
    let first_week = &heat.weeks[0];
    assert_eq!(first_week.cells.iter().filter(|c| c.blank).count(), 3, "Mon-Wed before Thu 13 Aug are blank");
    assert_eq!(heat.key.value, "4 of 14");
    assert!(heat.weeks.last().unwrap().cells.iter().any(|c| c.today));
}

#[test]
fn imported_rows_are_undated_and_leave_every_chart() {
    let mut i = thin();
    let mut imported = session(9, "2", "2026-08-26T21:00", 600.0);
    imported.source = Some("imported".into());
    i.sessions.push(imported);
    let v = build(&i);
    assert_eq!(v.card.stats[1].value, "4");
    assert_eq!(v.sessions.days.iter().map(|d| d.items.len()).sum::<usize>(), 1, "only Wed 26 Aug is in this week");
}

#[test]
fn finishes_on_or_before_tracking_since_are_setup_not_year_finishes() {
    let mut i = thin();
    i.tracking_since = Some(day("2026-08-14"));
    i.games[0].finished_on = Some(day("2026-08-14"));
    i.games[1].finished_on = Some(day("2026-08-20"));
    let v = build(&i);
    assert_eq!(v.card.stats[3].value, "1");
    assert!(super::title_badges(&Ctx::new(&i)).iter().all(|b| b.key != "finisher"));
}

#[test]
fn a_finish_from_before_moth_is_not_a_year_finish_but_still_reads_as_finished() {
    let mut i = thin();
    i.games[0].finished_on = Some(day("2026-08-20"));
    i.games[1].finished_on = Some(day("2026-08-21"));
    let both = build(&i);
    assert_eq!(both.card.stats[3].value, "2");
    assert_eq!(both.games.records.as_ref().unwrap().cards.iter().find(|c| c.key == "first_finish").unwrap().sub.split(" · ").next(), Some("Silksong"));

    i.games[0].finished_before_moth = true;
    let v = build(&i);
    assert_eq!(v.card.stats[3].value, "1");
    let first = v.games.records.as_ref().unwrap().cards.iter().find(|c| c.key == "first_finish").unwrap().sub.clone();
    assert!(first.starts_with("Balatro"), "{first}");
    assert_eq!(shared::status_of(&i.games[0]), crate::status::Status::Finished);
    let facts = Ctx::new(&i).finished_in(Span { from: NaiveDate::MIN, to: day("2026-12-31") });
    assert_eq!(facts.iter().map(|g| g.appid.as_str()).collect::<Vec<_>>(), ["2"]);
}

#[test]
fn only_finish_from_before_moth_leaves_no_first_finish_record_and_no_finish_stat() {
    let mut i = thin();
    i.games[0].finished_on = Some(day("2026-08-20"));
    i.games[0].finished_before_moth = true;
    let v = build(&i);
    assert_eq!(v.card.stats[3].value, "0");
    assert!(v.games.records.as_ref().is_none_or(|r| r.cards.iter().all(|c| c.key != "first_finish")));
    assert!(super::title_badges(&Ctx::new(&i)).iter().all(|b| b.key != "finisher"));
}

#[test]
fn the_delta_chip_needs_last_year_and_reads_ahead_or_behind() {
    let mut i = thin();
    i.sessions.push(session(10, "1", "2025-08-10T20:00", 600.0));
    let v = build(&i);
    let chip = v.card.delta.unwrap();
    assert!(!chip.ahead);
    assert_eq!(chip.note, "behind this point in 2025");
    assert!(v.time.running.unwrap().last_year.is_some());
}

#[test]
fn the_month_strip_and_chapter_follow_the_months_played() {
    let sessions = vec![session(1, "1", "2026-07-30T20:00", 120.0), session(2, "2", "2026-08-05T20:00", 60.0), session(3, "1", "2026-08-06T20:00", 240.0)];
    let mut i = input("2026-08-26", sessions, vec![game("1", "Silksong"), game("2", "Balatro")]);
    i.games[0].finished_on = Some(day("2026-08-06"));
    let v = build(&i);
    assert_eq!(v.overview.months.iter().filter(|m| !m.empty).map(|m| m.label.as_str()).collect::<Vec<_>>(), ["Jul", "Aug"]);
    assert_eq!(v.overview.lead, "August was your biggest month, at 5h. Pick a month to open it.");
    let ch = v.overview.chapter.unwrap();
    assert_eq!((ch.kicker.as_str(), ch.title.as_str()), ("August", "Top game: Silksong"));
    assert_eq!(ch.prev.unwrap().label, "Jul");
    assert!(ch.next.is_none());
    assert_eq!(ch.finished.len(), 1);
    assert_eq!(ch.games[0].share_label, "80%");
}

#[test]
fn a_chosen_chapter_wins_and_an_unknown_one_falls_back() {
    let mut i = thin();
    i.query.chapter = Some(3);
    assert_eq!(build(&i).overview.chapter.unwrap().month, 8);
    i.query.chapter = Some(8);
    assert_eq!(build(&i).overview.chapter.unwrap().month, 8);
}

#[test]
fn the_week_pages_back_and_stats_compare_against_the_week_before_only_when_it_was_watched() {
    let mut i = thin();
    let v = build(&i);
    assert_eq!(v.sessions.week.title, "This week");
    assert!(!v.sessions.week.show_stats);
    assert!(v.sessions.week.stats.iter().any(|s| s.label == "Against last week"));
    i.query.week = 1;
    let v = build(&i);
    assert!(v.sessions.week.stats.iter().all(|s| s.label != "Against last week"), "the week before began before Moth did");
    assert_eq!(v.sessions.week.title, "Last week");
    assert_eq!(v.sessions.week.range, "17 Aug – 23 Aug");
    assert!(v.sessions.week.has_next);
    assert!(v.sessions.week.has_prev);
    i.query.week = 2;
    assert!(!build(&i).sessions.week.has_prev, "nothing before the week Moth began");
    assert_eq!(v.sessions.days.len(), 1);
    assert_eq!(v.sessions.days[0].label, "Thu 20 Aug");
}

#[test]
fn week_columns_stack_by_game_and_mark_today_and_the_best_day() {
    let sessions = vec![session(1, "1", "2026-08-24T20:00", 120.0), session(2, "2", "2026-08-24T22:30", 60.0), session(3, "1", "2026-08-26T19:00", 30.0)];
    let v = build(&input("2026-08-26", sessions, vec![game("1", "A"), game("2", "B")]));
    let cols = &v.sessions.week.columns;
    assert_eq!(cols[0].label, "Mon");
    assert_eq!(cols[0].hours_label, "3h");
    assert!(cols[0].best && !cols[0].today);
    assert!(cols[2].today);
    assert_eq!(cols[0].parts.iter().map(|p| p.slot).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(cols[1].hours_label, "–");
    assert_eq!(v.sessions.week.palette.len(), 2);
}

#[test]
fn every_session_in_the_timeline_carries_its_id_and_editable_times() {
    let v = build(&thin());
    let item = &v.sessions.days[0].items[0];
    assert_eq!((item.id, item.start.as_str(), item.end.as_str()), (4, "2026-08-26T19:00", "2026-08-26T19:45"));
    assert_eq!(item.length_label, "45m");
    assert_eq!(v.sessions.days[0].label, "Today");
    assert!(v.sessions.untracked.is_empty());
}

#[test]
fn details_say_where_a_session_came_from() {
    let mut i = thin();
    i.sessions[3].kind = "manual".into();
    i.sessions[2].device = "Phone".into();
    i.sessions[2].start = at("2026-08-25T08:00");
    let v = build(&i);
    let items: Vec<_> = v.sessions.days.iter().flat_map(|d| d.items.iter()).collect();
    assert_eq!(items[0].detail, "Steam · added by you");
    assert_eq!((items[1].detail.as_str(), items[1].device_icon.as_str()), ("Phone", "device-mobile"));
}

#[test]
fn hour_of_day_spreads_a_sitting_across_the_hours_it_covered() {
    let sessions = vec![session(1, "1", "2026-08-20T21:30", 120.0)];
    let hours = build(&input("2026-08-26", sessions, vec![game("1", "A")])).time.hours.unwrap();
    let by: Vec<f64> = hours.hours.iter().map(|h| h.fraction).collect();
    assert_eq!((by[21], by[22], by[23]), (0.5, 1.0, 0.5), "21:30 for 2h is half of 21, all of 22, half of 23");
    assert_eq!(hours.key.label, "after 21:00");
    assert_eq!(hours.key.value, "100%");
}

#[test]
fn your_week_sizes_circles_by_the_readme_formula() {
    let sessions = vec![session(1, "1", "2026-08-21T20:00", 240.0), session(2, "1", "2026-08-22T20:00", 60.0)];
    let w = build(&input("2026-08-26", sessions, vec![game("1", "A")])).time.week.unwrap();
    let fri = &w.circles[4];
    assert!(fri.best);
    assert_eq!(fri.size_px, 112);
    let sat = &w.circles[5];
    assert!(sat.weekend);
    assert_eq!(sat.size_px, (28.0 + (0.25f64).sqrt() * 84.0).round() as u32);
    assert_eq!(w.key.value, "Fri");
}

#[test]
fn your_week_bars_are_as_tall_as_the_average_against_the_best_day() {
    let sessions = vec![session(1, "1", "2026-08-21T20:00", 240.0), session(2, "1", "2026-08-22T20:00", 60.0)];
    let w = build(&input("2026-08-26", sessions, vec![game("1", "A")])).time.week.unwrap();
    assert_eq!((w.circles[4].fraction, w.circles[5].fraction, w.circles[0].fraction), (1.0, 0.25, 0.0));
}

#[test]
fn session_lengths_fall_into_five_buckets_with_the_most_common_marked() {
    let sessions = vec![
        session(1, "1", "2026-08-20T20:00", 20.0),
        session(2, "1", "2026-08-21T20:00", 90.0),
        session(3, "1", "2026-08-22T20:00", 100.0),
        session(4, "1", "2026-08-23T20:00", 200.0),
    ];
    let l = build(&input("2026-08-26", sessions, vec![game("1", "A")])).time.lengths.unwrap();
    assert_eq!(l.buckets.iter().map(|b| b.count).collect::<Vec<_>>(), [1, 0, 2, 0, 1]);
    assert!(l.buckets[2].most_common);
    assert_eq!(l.buckets[2].share_label, "50%");
    assert_eq!(l.buckets[1].share_label, "");
    assert_eq!(l.key.value, "1–2h");
}

#[test]
fn heat_tiers_follow_the_six_thresholds() {
    let hours = [0.0, 0.3, 0.7, 1.5, 3.0, 4.0];
    let tiers: Vec<u8> = hours.iter().map(|h| time::tier(*h)).collect();
    assert_eq!(tiers, [0, 1, 2, 3, 4, 5]);
}

#[test]
fn the_month_window_and_its_offset_pick_the_month_for_the_card() {
    let sessions = vec![session(1, "1", "2026-07-10T20:00", 120.0), session(2, "1", "2026-08-10T20:00", 60.0)];
    let mut i = input("2026-08-26", sessions, vec![game("1", "A")]);
    i.query = YearQuery { window: YearWindow::Month, month: -1, ..Default::default() };
    let v = build(&i);
    assert_eq!(v.card.kicker, "Month card");
    assert_eq!(v.card.hours_label, "2h");
    assert_eq!(v.card.range_label, "July · 1 – 31 Jul");
    assert_eq!(v.overview.chapter.unwrap().month, 7);
    assert!(!v.window.prev_month_available);
}

#[test]
fn the_card_is_neutral_with_no_handle_and_empty_data_still_builds() {
    let v = build(&input("2026-08-26", vec![], vec![]));
    assert_eq!((v.card.identity.name.as_str(), v.card.identity.initial.as_str()), ("You", "Y"));
    assert!(v.card.identity.handle.is_none() && !v.card.identity.can_share);
    assert!(v.card.identity.avatar_url.is_none());
    assert!(!v.window.has_data && v.overview.months.is_empty() && v.time.heat.is_none() && v.sessions.empty_note.is_some());
}

#[test]
fn the_strip_shows_all_twelve_months_and_only_a_finished_month_with_play_is_lit() {
    let sessions = vec![session(1, "1", "2026-06-10T20:00", 60.0), session(2, "1", "2026-10-10T20:00", 120.0)];
    let v = build(&input("2026-10-14", sessions, vec![game("1", "A")]));
    let m = &v.overview.months;
    assert_eq!(m.len(), 12);
    assert_eq!(m.iter().filter(|c| c.lit).map(|c| c.month).collect::<Vec<_>>(), [6]);
    assert!(m[5].top.is_some() && !m[5].empty);
    assert!(m[9].top.is_none() && !m[9].lit && !m[9].empty, "October is still running: played, not lit");
    assert!(m[0].empty && m[0].top.is_none() && m[11].empty);
}

#[test]
fn months_without_play_are_left_out_of_the_strip_the_chapters_and_the_chart() {
    let sessions = vec![session(1, "1", "2026-06-10T20:00", 60.0), session(2, "1", "2026-08-10T20:00", 120.0)];
    let v = build(&input("2026-10-14", sessions, vec![game("1", "A")]));
    assert_eq!(v.overview.months.iter().filter(|m| !m.empty).map(|m| m.label.as_str()).collect::<Vec<_>>(), ["Jun", "Aug"]);
    let ch = v.overview.chapter.unwrap();
    assert_eq!((ch.month, ch.prev.unwrap().label), (8, "Jun".to_string()));
    assert_eq!(v.time.months.unwrap().bars.len(), 2);
}

#[test]
fn the_running_session_counts_in_the_week_and_the_timeline_but_cannot_be_edited() {
    let mut i = thin();
    i.live = Some(LiveSession { appid: "2".into(), start: at("2026-08-26T20:00"), elapsed_minutes: 90.0, device: "PC".into(), store: "Steam".into() });
    let before = build(&thin());
    let v = build(&i);
    let today = &v.sessions.week.columns[2];
    assert_eq!(today.parts.iter().map(|p| p.hours).sum::<f64>(), 45.0 / 60.0 + 1.5);
    assert_eq!(before.sessions.week.columns[2].parts.iter().map(|p| p.hours).sum::<f64>(), 0.75);
    let live: Vec<_> = v.sessions.days[0].items.iter().filter(|s| s.live).collect();
    assert_eq!(live.len(), 1);
    assert_eq!((live[0].id, live[0].time_label.as_str(), live[0].detail.as_str()), (LIVE_ID, "20:00 – now", "Steam · playing now"));
    assert!(v.sessions.days[0].items.iter().filter(|s| !s.live).all(|s| s.id > 0));
    assert!(build(&thin()).sessions.days[0].items.iter().all(|s| !s.live));
}

#[test]
fn the_running_session_adds_to_the_year_card() {
    let mut i = thin();
    i.live = Some(LiveSession { appid: "1".into(), start: at("2026-08-26T20:00"), elapsed_minutes: 60.0, device: "PC".into(), store: "Steam".into() });
    assert_eq!(build(&thin()).card.stats[1].value, "4");
    assert_eq!(build(&i).card.stats[1].value, "5");
}

fn waiting(id: &str, appid: &str, to: &str, state: UntrackedState) -> UntrackedIn {
    UntrackedIn { id: id.into(), group: format!("acct|2026-08-14|{to}"), appid: appid.into(), store: "Steam".into(), minutes: 360.0, from: day("2026-08-14"), to: day(to), state }
}

#[test]
fn untracked_rows_carry_their_group_and_say_what_the_user_can_do() {
    let mut i = thin();
    i.untracked = vec![waiting("acct|1|2026-08-14|2026-08-26", "1", "2026-08-26", UntrackedState::Pending), waiting("acct|2|2026-08-14|2026-08-25", "2", "2026-08-25", UntrackedState::Placed(3))];
    let rows = build(&i).sessions.untracked;
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].status, rows[0].group.as_str(), rows[0].action.as_deref()), (UntrackedStatus::Pending, "acct|2026-08-14|2026-08-26", Some("Choose the days")));
    assert_eq!(rows[0].title, "Steam says 6h of Silksong between 14 and 26 Aug that Moth didn't see.");
    assert_eq!(rows[1].line, "6h from Steam placed on 3 days between 14 and 25 Aug");
    assert!(rows[1].action.is_none());
}

#[test]
fn answered_rows_show_with_their_week_while_pending_ones_always_show() {
    let mut i = thin();
    i.untracked = vec![waiting("a", "1", "2026-08-12", UntrackedState::NotPlay), waiting("b", "2", "2026-08-12", UntrackedState::Pending)];
    let rows = build(&i).sessions.untracked;
    assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["b"]);
    i.query.week = 2;
    assert_eq!(build(&i).sessions.untracked.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
}

#[test]
fn chart_footnotes_come_from_the_view_and_mention_last_year_only_when_it_has_data() {
    let thin = build(&thin()).time;
    assert_eq!(thin.running.as_ref().unwrap().foot, "The line adds up every hour you played this year.");
    assert!(!thin.months.as_ref().unwrap().foot.contains("last year"));
    assert!(thin.hours.as_ref().unwrap().foot.contains("time of day"));
    assert!(thin.week.as_ref().unwrap().foot.contains("Bigger marks mean more hours"));
    assert!(thin.lengths.as_ref().unwrap().foot.contains("short on the left"));

    let mut i = thin_with_last_year();
    i.today = day("2026-08-26");
    let full = build(&i).time;
    assert!(full.running.as_ref().unwrap().foot.ends_with("The dashed line is last year at the same date."));
    assert!(full.months.as_ref().unwrap().foot.contains("Lines are the same month last year"));
}

fn thin_with_last_year() -> YearInput {
    let mut i = thin();
    i.sessions.push(session(9, "1", "2025-08-20T20:00", 120.0));
    i.sessions.push(session(10, "1", "2025-08-21T20:00", 120.0));
    i
}

#[test]
fn all_time_covers_every_recorded_day_without_a_year_on_year_chip() {
    let mut i = thin();
    i.sessions.push(session(10, "1", "2025-08-10T20:00", 600.0));
    let year = build(&i);
    i.query = YearQuery { window: YearWindow::All, ..Default::default() };
    let all = build(&i);
    assert_eq!(all.card.kicker, "All-time card");
    assert_eq!(all.card.range_label, "Whole library · 13.8h since 10 Aug 2025");
    assert!(all.card.delta.is_none(), "nothing to compare all time with");
    assert!(all.card.hours_label != year.card.hours_label, "last year's 10h count in all time");
    assert!(all.card.stats.iter().all(|s| !s.sub.contains("this ")), "{:?}", all.card.stats);
}

fn with_lifetime(mut i: YearInput, lifetimes: &[(&str, f64)]) -> YearInput {
    for g in &mut i.games {
        if let Some((_, h)) = lifetimes.iter().find(|(a, _)| *a == g.appid) {
            g.lifetime_hours = *h;
        }
    }
    i
}

#[test]
fn all_time_adds_hours_from_before_moth_without_double_counting() {
    let mut i = with_lifetime(thin(), &[("1", 100.0), ("2", 0.5)]);
    i.games.push(game("3", "Hades"));
    i.games[2].lifetime_hours = 50.0;
    let year = build(&i);
    i.query = YearQuery { window: YearWindow::All, ..Default::default() };
    let all = build(&i);
    assert_eq!(year.card.hours_label, "3.8h", "year stays on dated play");
    assert_eq!(all.card.hours_label, "151h", "100h + 0.5h (recorded, no pre-Moth) + 50h");
    assert_eq!(all.card.range_label, "Whole library · 146.8h before Moth + 3.8h since 13 Aug 2026");
    assert_eq!(all.card.top[0].appid, "1");
    assert_eq!(all.card.top[0].hours_label, "100h");
    assert_eq!(all.card.top[1].appid, "3");
    assert_eq!(all.card.stats[2].value, "3");
    assert!(all.card.sentence.starts_with("Across 3 games, with play recorded on 4 days."), "{}", all.card.sentence);
}

#[test]
fn a_game_with_only_pre_moth_hours_tops_all_time_but_not_the_year() {
    let mut i = thin();
    i.games.push(game("9", "Old Favourite"));
    i.games[2].lifetime_hours = 400.0;
    let year = build(&i);
    assert!(year.card.top.iter().all(|t| t.appid != "9"));
    assert_eq!(year.card.stats[2].value, "2");
    i.query = YearQuery { window: YearWindow::All, ..Default::default() };
    let all = build(&i);
    assert_eq!(all.card.top[0].appid, "9");
    assert_eq!(all.card.stats[2].value, "3");
}

#[test]
fn the_card_identity_carries_the_picture_address_only_when_one_is_given() {
    let mut i = thin();
    assert!(build(&i).card.identity.avatar_url.is_none());
    i.avatar_url = Some("art://localhost/avatar?v=1".into());
    let v = build(&i);
    assert_eq!(v.card.identity.avatar_url.as_deref(), Some("art://localhost/avatar?v=1"));
    assert_eq!(v.card.identity.initial, "Y");
}

#[test]
fn a_day_sheet_lists_that_days_sessions_newest_first() {
    let i = thin();
    let d = build_day(&i, day("2026-08-14"));
    assert_eq!((d.date.as_str(), d.total_label.as_str(), d.items.len()), ("2026-08-14", "1.5h", 1));
    let today = build_day(&i, day("2026-08-26"));
    assert_eq!((today.label.as_str(), today.items[0].id), ("Today", 4));
    let quiet = build_day(&i, day("2026-08-15"));
    assert_eq!((quiet.date.as_str(), quiet.total_label.as_str(), quiet.items.len()), ("2026-08-15", "0h", 0));
}

#[test]
fn a_day_sheet_does_not_read_the_store_hours_questions() {
    let plain = thin();
    let mut asked = thin();
    asked.untracked = vec![waiting("q1", "1", "2026-08-14", UntrackedState::Pending), waiting("q2", "1", "2026-08-26", UntrackedState::NotPlay)];
    for d in ["2026-08-14", "2026-08-15", "2026-08-26"] {
        assert_eq!(serde_json::to_string(&build_day(&plain, day(d))).unwrap(), serde_json::to_string(&build_day(&asked, day(d))).unwrap());
    }
}

#[test]
fn only_the_dots_of_a_days_strip_carry_their_date() {
    let mut month = thin();
    month.query.window = YearWindow::Month;
    let strip = build(&month).overview.progress.expect("a month has a days strip");
    let units: Vec<_> = strip.groups.iter().flat_map(|g| g.units.iter()).collect();
    assert_eq!(strip.kind, ProgressKind::Days);
    assert_eq!(units.first().and_then(|u| u.date.as_deref()), Some("2026-08-13"), "the strip starts on the first recorded day");
    assert!(units.iter().all(|u| u.date.is_some()));
    let year = build(&thin()).overview.progress.expect("a year has a weeks strip");
    assert!(year.groups.iter().flat_map(|g| g.units.iter()).all(|u| u.date.is_none()));
    assert!(year.calendar.is_none());
}

#[test]
fn a_days_strip_lays_out_as_a_calendar_in_the_users_week() {
    let mut month = thin();
    month.query.window = YearWindow::Month;
    let cal = build(&month).overview.progress.and_then(|s| s.calendar).expect("a days strip has a calendar");
    assert_eq!(cal.title, "August");
    assert_eq!(cal.weekdays, ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]);
    assert_eq!(cal.lead, 3, "Thu 13 Aug, the first recorded day, sits under Thu");
    month.week_starts_sunday = true;
    let cal = build(&month).overview.progress.and_then(|s| s.calendar).expect("a days strip has a calendar");
    assert_eq!(cal.weekdays.first().map(String::as_str), Some("Sun"));
    assert_eq!(cal.lead, 4);
}
