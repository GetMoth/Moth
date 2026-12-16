use chrono::{NaiveDate, NaiveDateTime};

use super::achievements::progress_in;
use super::*;
use crate::fixture_year::{full_year, thin_year};
use crate::year_view::{YearGame, YearQuery, YearSession};

pub(super) fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

pub(super) fn at(y: i32, m: u32, day: u32, hour: u32) -> NaiveDateTime {
    d(y, m, day).and_hms_opt(hour, 0, 0).unwrap()
}

pub(super) fn session(id: i64, appid: &str, start: NaiveDateTime, minutes: f64, device: &str) -> YearSession {
    YearSession {
        id,
        appid: appid.into(),
        start,
        end: Some(start + chrono::Duration::minutes(minutes as i64)),
        minutes,
        kind: "auto".into(),
        source: None,
        device: device.into(),
        store: "Steam".into(),
        edited: false,
        recovered: false,
        clock_off: None,
    }
}

pub(super) fn game(appid: &str, name: &str, genres: &[&str]) -> YearGame {
    YearGame { appid: appid.into(), name: name.into(), genres: genres.iter().map(|g| g.to_string()).collect(), stores: vec!["Steam".into()], ..Default::default() }
}

pub(super) fn year_input(today: NaiveDate, sessions: Vec<YearSession>, games: Vec<YearGame>) -> YearInput {
    YearInput {
        lang: crate::i18n::Lang::English,
        today,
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

pub(super) fn rewind(year: YearInput) -> RewindInput {
    RewindInput {
        scope: RewindScope::Year { year: 2026 },
        year,
        up_next: vec![],
        achievements: vec![],
        share: ShareFlags::default(),
        display_name: None,
        handle: None,
        joined: None,
        support_link: true,
    }
}

pub(super) fn ids(v: &RewindView) -> Vec<u32> {
    v.chapters.iter().map(|c| c.id).collect()
}

pub(super) fn chapter(v: &RewindView, id: u32) -> Option<&RewindChapter> {
    v.chapters.iter().find(|c| c.id == id)
}

pub(super) fn share(v: &RewindView) -> &ShareBody {
    match &chapter(v, 16).unwrap().body {
        ChapterBody::Share(s) => s,
        other => panic!("chapter 16 is {other:?}"),
    }
}

/// Two games on three evenings: enough for a few chapters, none of the optional ones.
pub(super) fn small_world() -> YearInput {
    year_input(
        d(2026, 10, 14),
        vec![
            session(1, "1", at(2026, 9, 1, 21), 90.0, "PC"),
            session(2, "2", at(2026, 9, 2, 22), 60.0, "PC"),
            session(3, "1", at(2026, 9, 3, 21), 120.0, "PC"),
        ],
        vec![game("1", "Hades", &["Action", "Roguelike"]), game("2", "Celeste", &["Platformer", "Indie"])],
    )
}

pub(super) fn content(kind: &str) -> Content {
    Content { kicker: kind.into(), headline: kind.into(), body: ChapterBody::End { covers: vec![], tagline: String::new(), farewell: String::new(), watch_again: String::new(), back: String::new() } }
}

pub(super) fn synthetic(ids: &[usize]) -> RewindView {
    view_of(crate::i18n::Lang::English, RewindScope::Year { year: 2026 }, ids.iter().map(|i| (*i, content("x"))).collect())
}

#[test]
fn the_opening_the_share_card_and_the_end_always_play() {
    let v = build(&rewind(year_input(d(2026, 10, 14), vec![], vec![])));
    assert_eq!(ids(&v), [1, 16, 17]);
    assert!(!v.playable);
    assert_eq!(v.action_label, "Your recap for 2026 fills in as you play");
    assert_eq!(v.content_chapters, 0);
}

#[test]
fn a_rewind_needs_three_content_chapters_besides_the_opening_and_the_share_card() {
    let two = synthetic(&[1, 2, 4, 17]);
    assert_eq!((two.content_chapters, two.playable), (2, false));
    assert_eq!(two.action_label, "Your recap for 2026 fills in as you play");
    let three = synthetic(&[1, 2, 4, 7, 17]);
    assert_eq!((three.content_chapters, three.playable), (3, true));
    assert_eq!(three.action_label, "Play your recap for 2026");
    let month = view_of(crate::i18n::Lang::English, RewindScope::Month { year: 2026, month: 8 }, [1, 2, 4, 7, 17].iter().map(|i| (*i, content("x"))).collect());
    assert_eq!(month.action_label, PLAY_MONTH_LABEL);
    assert_eq!(month.title, "Monthly recap August 2026");
    assert_eq!((recap_hours(52.4), recap_hours(7.46), recap_hours(0.5)), ("52h".to_string(), "7.5h".to_string(), "30m".to_string()));
}

#[test]
fn chapters_are_numbered_by_what_plays_and_keep_their_own_background() {
    let v = synthetic(&[1, 5, 17]);
    assert_eq!(v.chapters[0].label, "This year");
    assert_eq!(v.chapters.iter().map(|c| c.counter.as_str()).collect::<Vec<_>>(), ["1 of 3", "2 of 3", "3 of 3"]);
    let ch5 = &v.chapters[1];
    assert_eq!((ch5.id, ch5.index, ch5.background, ch5.label.as_str()), (5, 2, 5, "Biggest day"));
}

#[test]
fn the_full_sample_year_plays_all_seventeen_chapters_in_order() {
    let v = build(&crate::fixture_rewind::input(&full_year(YearQuery::default()), RewindScope::Year { year: 2026 }));
    assert_eq!(ids(&v), (1..=17).collect::<Vec<_>>());
    assert!(v.playable);
    assert_eq!(v.content_chapters, 14, "everything but the opening, the share card and the end");
    assert_eq!(v.chapters[16].counter, "17 of 17");
    assert_eq!(v.chapters[15].label, "Share");
}

#[test]
fn a_month_rewind_never_plays_month_by_month_year_on_year_or_all_time() {
    let input = crate::fixture_rewind::input(&full_year(YearQuery::default()), RewindScope::Month { year: 2026, month: 8 });
    let v = build(&input);
    assert!([4, 12, 13].iter().all(|id| chapter(&v, *id).is_none()));
    assert!(chapter(&v, 2).is_some(), "your number one stays in a month");
    assert!(chapter(&v, 17).is_some());
    assert!(v.playable);
    assert_eq!(v.period_label, "August 2026");
    let ChapterBody::Opening { hours, .. } = &chapter(&v, 1).unwrap().body else { panic!("opening") };
    let full = build(&crate::fixture_rewind::input(&full_year(YearQuery::default()), RewindScope::Year { year: 2026 }));
    let ChapterBody::Opening { hours: year_hours, .. } = &chapter(&full, 1).unwrap().body else { panic!("opening") };
    assert!(hours < year_hours, "August is a slice of the year");
    assert_eq!(chapter(&v, 1).unwrap().kicker, "@mira.plays · your August");
}

#[test]
fn a_month_only_counts_its_own_play_finishes_and_new_games() {
    let mut input = small_world();
    input.sessions.push(session(9, "1", at(2026, 8, 20, 21), 60.0, "PC"));
    input.games[0].finished_on = Some(d(2026, 8, 25));
    input.games[1].finished_on = Some(d(2026, 9, 2));
    input.games[0].lifetime_hours = 5.5;
    input.games[1].lifetime_hours = 1.0;
    let scoped = scope::month_input(&input, 2026, 9);
    assert_eq!(scoped.sessions.len(), 3);
    assert_eq!(scoped.games[0].finished_on, None, "August finish is not September's");
    assert_eq!(scoped.games[1].finished_on, Some(d(2026, 9, 2)));
    let ctx = Ctx::new(&scoped);
    let started: Vec<&str> = ctx.started_in(scope::month_span(2026, 9)).iter().map(|g| g.appid.as_str()).collect();
    assert_eq!(started, ["2"], "Hades was already being played in August");
}

#[test]
fn the_podium_needs_two_games() {
    let one = year_input(d(2026, 10, 14), vec![session(1, "1", at(2026, 9, 1, 21), 90.0, "PC")], vec![game("1", "Hades", &[])]);
    let alone = build(&rewind(one));
    assert!(chapter(&alone, 3).is_none() && chapter(&alone, 2).is_some(), "one game is a number one, not a podium");
    let v = build(&rewind(small_world()));
    let ch = chapter(&v, 3).unwrap();
    assert_eq!(ch.headline, "The top two");
    let ChapterBody::Podium { games, line } = &ch.body else { panic!("podium") };
    assert_eq!(line, "4.5 hours between them, 100% of the total");
    assert_eq!((games[0].game.name.as_str(), games[0].hours_label.as_str()), ("Hades", "3.5h"));
}

#[test]
fn the_biggest_night_needs_two_days_and_an_hour() {
    let v = build(&rewind(small_world()));
    let ch = chapter(&v, 5).unwrap();
    assert_eq!(ch.headline, "2h in one day");
    let ChapterBody::Night { date_label, duration_label, span_label, main, sessions } = &ch.body else { panic!("night") };
    assert_eq!((date_label.as_str(), duration_label.as_str(), span_label.as_str()), ("Thu 3 Sep", "2h", "21:00 until 23:00"));
    assert_eq!(main.name, "Hades");
    assert_eq!(sessions.iter().map(|s| (s.start.as_str(), s.end.as_str(), s.minutes)).collect::<Vec<_>>(), [("21:00", "23:00", 120.0)]);
    let mut short = small_world();
    short.sessions.iter_mut().for_each(|s| s.minutes = 20.0);
    assert!(chapter(&build(&rewind(short)), 5).is_none());
    let mut one_day = small_world();
    one_day.sessions.truncate(1);
    assert!(chapter(&build(&rewind(one_day)), 5).is_none());
}

#[test]
fn the_main_cover_of_the_night_is_the_game_with_most_minutes_and_sessions_stay_in_order() {
    let mut input = small_world();
    input.sessions = vec![
        session(1, "2", at(2026, 9, 1, 20), 30.0, "PC"),
        session(2, "1", at(2026, 9, 3, 19), 40.0, "PC"),
        session(3, "2", at(2026, 9, 3, 21), 90.0, "PC"),
        session(4, "1", at(2026, 9, 3, 23), 30.0, "PC"),
    ];
    let v = build(&rewind(input));
    let ChapterBody::Night { main, sessions, .. } = &chapter(&v, 5).unwrap().body else { panic!("night") };
    assert_eq!(main.name, "Celeste", "90 minutes against 70");
    assert_eq!(sessions.iter().map(|s| s.cover.name.as_str()).collect::<Vec<_>>(), ["Hades", "Celeste", "Hades"]);
    assert_eq!(sessions.iter().map(|s| s.start.as_str()).collect::<Vec<_>>(), ["19:00", "21:00", "23:00"]);
}

#[test]
fn where_you_played_needs_a_second_device() {
    assert!(chapter(&build(&rewind(small_world())), 8).is_none());
    let mut two = small_world();
    two.sessions[1].device = "Phone".into();
    let v = build(&rewind(two));
    let ch = chapter(&v, 8).unwrap();
    assert_eq!(ch.headline, "3.5h on your PC");
    let ChapterBody::Devices { rows, store_strip, .. } = &ch.body else { panic!("devices") };
    assert_eq!((rows[0].logo.as_str(), rows[1].logo.as_str()), ("pc", "android"));
    assert_eq!(rows[0].top_game.as_ref().unwrap().name, "Hades");
    assert!(rows[0].top_game_hours_label.is_some());
    assert_eq!(rows[0].source_label, "Recorded");
    assert!(store_strip.is_empty(), "one store is not a strip");
}

#[test]
fn rhythm_needs_three_sessions_and_carries_the_week_and_the_streak() {
    let v = build(&rewind(small_world()));
    let ch = chapter(&v, 7).unwrap();
    let ChapterBody::Rhythm { hours, week, top_night, streak, .. } = &ch.body else { panic!("rhythm") };
    assert_eq!(hours.len(), 24);
    assert_eq!(week.len(), 7);
    assert_eq!((top_night.as_str(), week.iter().filter(|w| w.best).count()), ("Thu", 1));
    let text = streak.as_ref().unwrap().iter().map(|p| p.text.as_str()).collect::<String>();
    assert_eq!(text, "Your longest streak was 3 days in a row, 1 Sep to 3 Sep.");
    let mut two_sessions = small_world();
    two_sessions.sessions.pop();
    assert!(chapter(&build(&rewind(two_sessions)), 7).is_none());
}

pub(super) fn ach(appid: &str, total: u32, points: &[(i32, u32, u32, i64)]) -> AchievementIn {
    AchievementIn { appid: appid.into(), name: appid.into(), total, history: points.iter().map(|(y, m, dd, n)| (d(*y, *m, *dd), *n)).collect(), ..Default::default() }
}

fn played(ids: &[&'static str]) -> std::collections::BTreeSet<&'static str> {
    ids.iter().copied().collect()
}

#[test]
fn achievements_unlocked_is_the_newest_snapshot_minus_the_one_before_the_year() {
    let year = Span { from: d(2026, 1, 1), to: d(2026, 10, 14) };
    let a = ach("1", 50, &[(2025, 12, 20, 10), (2026, 3, 1, 22), (2026, 9, 1, 31)]);
    let p = &progress_in(&[a], &played(&["1"]), year)[0];
    assert_eq!((p.gained, p.unlocked_now, p.perfect), (21, 31, false));
}

#[test]
fn without_a_snapshot_before_the_period_the_first_one_inside_it_is_the_baseline() {
    let year = Span { from: d(2026, 1, 1), to: d(2026, 10, 14) };
    let a = ach("1", 50, &[(2026, 3, 1, 22), (2026, 9, 1, 31)]);
    assert_eq!(progress_in(&[a], &played(&["1"]), year)[0].gained, 9);
}

#[test]
fn one_snapshot_gains_nothing_and_snapshots_after_the_period_are_ignored() {
    let year = Span { from: d(2026, 1, 1), to: d(2026, 10, 14) };
    let one = ach("1", 50, &[(2026, 3, 1, 22)]);
    assert_eq!(progress_in(&[one], &played(&["1"]), year)[0].gained, 0);
    let august = Span { from: d(2026, 8, 1), to: d(2026, 8, 31) };
    let later = ach("1", 50, &[(2026, 7, 30, 10), (2026, 8, 20, 18), (2026, 9, 5, 40)]);
    let p = &progress_in(&[later], &played(&["1"]), august)[0];
    assert_eq!((p.gained, p.unlocked_now), (8, 18), "September's snapshot belongs to September");
}

#[test]
fn achievements_only_count_games_played_in_the_period_and_a_full_set_is_a_hundred_percent_game() {
    let year = Span { from: d(2026, 1, 1), to: d(2026, 10, 14) };
    let done = ach("1", 20, &[(2026, 2, 1, 5), (2026, 4, 1, 20)]);
    let other = ach("2", 20, &[(2026, 2, 1, 5), (2026, 4, 1, 12)]);
    let rows = progress_in(&[done, other], &played(&["1"]), year);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].perfect);
    let none = ach("3", 0, &[(2026, 2, 1, 0), (2026, 4, 1, 0)]);
    assert!(progress_in(&[none], &played(&["3"]), year).is_empty(), "no achievements, nothing to count");
}

#[test]
fn chapter_eleven_is_skipped_without_data_and_counts_games_at_a_hundred_percent() {
    assert!(chapter(&build(&rewind(small_world())), 11).is_none());
    let mut input = rewind(small_world());
    input.achievements = vec![ach("1", 20, &[(2026, 9, 1, 5), (2026, 9, 3, 20)]), ach("2", 40, &[(2026, 9, 1, 1), (2026, 9, 3, 11)])];
    let v = build(&input);
    let ch = chapter(&v, 11).unwrap();
    assert_eq!(ch.headline, "25 achievements unlocked");
    let ChapterBody::Achievements { unlocked, perfect, games, line } = &ch.body else { panic!("achievements") };
    assert_eq!((*unlocked, *perfect), (25, 1));
    assert_eq!(games.iter().map(|g| (g.game.name.as_str(), g.tally.as_str())).collect::<Vec<_>>(), [("Hades", "20/20"), ("Celeste", "11/40")]);
    assert_eq!(games[0].line, "15 this year");
    assert!(line.starts_with("1 game at 100%."));
}

#[test]
fn moments_need_three_and_come_in_date_order() {
    let mut two = small_world();
    two.sessions.truncate(1);
    assert!(chapter(&build(&rewind(two)), 6).is_none(), "one session gives one moment");

    let mut input = small_world();
    input.games[0].finished_on = Some(d(2026, 9, 3));
    let v = build(&rewind(input));
    let ch = chapter(&v, 6).unwrap();
    let ChapterBody::Moments { items, .. } = &ch.body else { panic!("moments") };
    assert!(items.len() >= 3);
    assert!(items.windows(2).all(|w| w[0].date <= w[1].date));
    assert!(items.iter().any(|m| m.text == "First finish of the year: Hades."));
    assert!(items.iter().any(|m| m.text == "First session: Hades."), "no older play on record, and Moth began on 1 Sep");
}

#[test]
fn moments_are_capped_and_hour_milestones_are_dated_by_the_day_they_were_crossed() {
    let v = build(&crate::fixture_rewind::input(&full_year(YearQuery::default()), RewindScope::Year { year: 2026 }));
    let ChapterBody::Moments { items, .. } = &chapter(&v, 6).unwrap().body else { panic!("moments") };
    assert!(items.len() <= 8);
    assert!(items.iter().any(|m| m.text == "Passed 500 hours."));
    assert!(!items.iter().any(|m| m.text == "Passed 10 hours."), "only the last few milestones are kept");
}

#[test]
fn year_on_year_needs_last_year() {
    assert!(chapter(&build(&rewind(small_world())), 12).is_none());
    let mut input = small_world();
    input.sessions.push(session(20, "1", at(2025, 9, 1, 21), 60.0, "PC"));
    let v = build(&rewind(input));
    let ch = chapter(&v, 12).unwrap();
    let ChapterBody::YearOnYear { big, line, negative, this_label, last_label, rows, .. } = &ch.body else { panic!("yoy") };
    assert_eq!((big.as_str(), line.as_str(), *negative), ("+3.5h", "more play than 2025", false));
    assert_eq!((this_label.as_str(), last_label.as_str()), ("2026", "2025"));
    assert_eq!(ch.headline, "+3.5h more play than 2025");
    assert_eq!(rows.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["hours", "games", "days", "streak"], "nothing finished either year");
    assert!(rows.iter().all(|r| r.this_fraction == 1.0 && !r.down));
}

#[test]
fn titles_follow_the_year_view_with_one_lit_and_the_rest_listed() {
    let v = build(&crate::fixture_rewind::input(&full_year(YearQuery::default()), RewindScope::Year { year: 2026 }));
    let ch = chapter(&v, 14).unwrap();
    assert_eq!(ch.headline, "You earned 5 titles this year");
    let ChapterBody::Titles { lead, list, .. } = &ch.body else { panic!("titles") };
    assert!(lead.cover.is_some() && lead.figure.is_some());
    assert_eq!(list.len(), 4);
    assert!(!list.iter().any(|t| t.key == lead.key));
    let empty = build(&rewind(year_input(d(2026, 10, 14), vec![], vec![])));
    assert!(chapter(&empty, 14).is_none());
}

#[test]
fn up_next_comes_from_tonight_and_skips_when_the_queue_is_empty() {
    assert!(chapter(&build(&rewind(small_world())), 15).is_none());
    let mut input = rewind(small_world());
    input.up_next = up_next_in(crate::i18n::Lang::English, &crate::fixture_scenes::up_next());
    let v = build(&input);
    let ChapterBody::UpNext { items, cta } = &chapter(&v, 15).unwrap().body else { panic!("up next") };
    assert_eq!((items.len(), cta.as_str()), (4, "Open Plan"));
    assert!(items[0].when.starts_with("You'll likely finish around "));
}

#[test]
fn the_share_card_offers_the_leads_with_their_own_stats() {
    let v = build(&crate::fixture_rewind::input(&full_year(YearQuery::default()), RewindScope::Year { year: 2026 }));
    let s = share(&v);
    assert_eq!(s.leads.iter().map(|l| l.key.as_str()).collect::<Vec<_>>(), ["finished", "hours", "game", "title", "type"], "finishes lead when there are any");
    assert_eq!(s.leads.iter().map(|l| l.label.as_str()).collect::<Vec<_>>(), ["Finishes", "Hours", "Top game", "A title", "Play type"]);
    assert_eq!((s.name.as_str(), s.handle.as_deref(), s.period_label.as_str(), s.default_lead.as_str()), ("Mira", Some("mira.plays"), "2026", "finished"));
    let hours = &s.leads[1];
    assert_eq!(hours.kicker, "hours played");
    assert_eq!(hours.stats.len(), 6);
    assert!(!hours.stats.iter().any(|x| x.label == "played"), "the lead's own figure isn't repeated");
    assert!(s.leads[0].stats.iter().all(|x| x.label != "finished"));
    assert!(s.leads.iter().flat_map(|l| &l.stats).all(|x| x.label != "added"), "added is never on the card");
    assert_eq!(s.mosaic.len(), 9);
    assert!(!s.finished.is_empty() && s.finished.iter().all(|a| s.mosaic.iter().any(|c| &c.appid == a)), "every finish is on the cover strip");
    assert!(s.show_nudge);
    assert_eq!(s.nudge[1].text, "559h");
    assert!(s.nudge[1].mono);
}

#[test]
fn a_month_without_finishes_leads_with_hours() {
    let mut input = rewind(small_world());
    input.scope = RewindScope::Month { year: 2026, month: 9 };
    let s = share(&build(&input)).clone();
    assert!(s.finished.is_empty());
    assert_eq!((s.leads[0].key.as_str(), s.default_lead.as_str()), ("hours", "hours"));
}

#[test]
fn the_share_card_leaves_out_what_settings_does_not_share() {
    let mut input = crate::fixture_rewind::input(&full_year(YearQuery::default()), RewindScope::Year { year: 2026 });
    input.share = ShareFlags { hours: false, top: false, kind: false, genres: false, achievements: false, dropped: false };
    let v = build(&input);
    let s = share(&v);
    assert!(s.leads.iter().all(|l| l.key != "hours" && l.key != "game" && l.key != "type"));
    let finished = s.leads.iter().find(|l| l.key == "finished").unwrap();
    assert!(s.mosaic.is_empty() && s.finished.is_empty() && !s.covers_allowed);
    let labels: Vec<&str> = finished.stats.iter().map(|x| x.label.as_str()).collect();
    assert!(!labels.contains(&"played") && !labels.contains(&"peak hour") && !labels.contains(&"achievements") && !labels.contains(&"set aside"), "{labels:?}");
    assert_eq!(finished.footer, "");
    let title = s.leads.iter().find(|l| l.key == "title").unwrap();
    assert_eq!(title.sub, "", "what earned the title would show hours and the top game");

    input.share = ShareFlags { achievements: true, dropped: true, ..input.share };
    let v = build(&input);
    let labels: Vec<String> = share(&v).leads.iter().find(|l| l.key == "finished").unwrap().stats.iter().map(|x| x.label.clone()).collect();
    assert!(labels.contains(&"achievements".to_string()) || labels.contains(&"set aside".to_string()), "{labels:?}");
}

#[test]
fn the_share_card_falls_back_to_days_and_names_the_period() {
    let mut input = rewind(small_world());
    input.share = ShareFlags { hours: false, top: false, kind: false, genres: false, achievements: false, dropped: false };
    input.scope = RewindScope::Month { year: 2026, month: 9 };
    let v = build(&input);
    let s = share(&v);
    assert_eq!(s.leads.iter().map(|l| l.key.as_str()).collect::<Vec<_>>(), ["title"], "a title can lead whatever Settings shares");
    let mut empty = rewind(year_input(d(2026, 10, 14), vec![], vec![]));
    empty.share = input.share;
    assert_eq!(share(&build(&empty)).leads.iter().map(|l| l.key.as_str()).collect::<Vec<_>>(), ["days"]);
    assert_eq!((s.name.as_str(), s.handle.as_deref(), s.period_label.as_str()), ("You", None, "September 2026"));
    assert_eq!(chapter(&v, 16).unwrap().kicker, "Share your month");
    assert_eq!(chapter(&v, 17).unwrap().headline, "That was your month");
}

#[test]
fn without_a_support_link_there_is_no_nudge_and_the_name_has_no_at_sign() {
    let mut input = rewind(small_world());
    input.support_link = false;
    input.display_name = Some("  Test Person ".into());
    let v = build(&input);
    assert!(!share(&v).show_nudge);
    assert_eq!(share(&v).name, "Test Person");
    assert_eq!(share(&v).handle, None);
    assert_eq!(chapter(&v, 1).unwrap().kicker, "Your 2026", "no handle, no handle part");
}

#[test]
fn building_twice_gives_the_same_json() {
    let input = crate::fixture_rewind::input(&full_year(YearQuery::default()), RewindScope::Year { year: 2026 });
    let first = serde_json::to_string(&build(&input)).unwrap();
    for _ in 0..10 {
        assert_eq!(serde_json::to_string(&build(&input)).unwrap(), first);
    }
    let month = RewindInput { scope: RewindScope::Month { year: 2026, month: 8 }, ..input };
    assert_eq!(serde_json::to_string(&build(&month)).unwrap(), serde_json::to_string(&build(&month)).unwrap());
}

#[test]
fn only_finished_months_with_play_are_listed_newest_first() {
    let mut input = rewind(small_world());
    input.year.sessions.push(session(30, "1", at(2026, 10, 2, 21), 60.0, "PC"));
    input.year.sessions.push(session(31, "1", at(2026, 8, 2, 21), 60.0, "PC"));
    let listed = months(&input);
    assert_eq!(listed.iter().map(|m| (m.year, m.month)).collect::<Vec<_>>(), [(2026, 9), (2026, 8)]);
    assert_eq!(listed[0].label, "September 2026");
    assert!(!listed.iter().any(|m| m.month == 10), "the current month isn't over");
    assert_eq!(listed[1].hours_label, "1h");
    assert!(!listed[1].playable, "a single session isn't a Rewind yet");
}

#[test]
fn a_month_must_be_over_to_be_played() {
    let today = d(2026, 10, 14);
    assert!(!scope_allowed(RewindScope::Year { year: 2026 }, today), "this year isn't over");
    assert!(scope_allowed(RewindScope::Year { year: 2025 }, today));
    assert!(!scope_allowed(RewindScope::Year { year: 2027 }, today));
    assert!(scope_allowed(RewindScope::Year { year: 2026 }, d(2027, 1, 1)));
    assert!(scope_allowed(RewindScope::Month { year: 2026, month: 9 }, today));
    assert!(scope_allowed(RewindScope::Month { year: 2025, month: 12 }, today));
    assert!(!scope_allowed(RewindScope::Month { year: 2026, month: 10 }, today));
    assert!(!scope_allowed(RewindScope::Month { year: 2026, month: 11 }, today));
    assert!(!scope_allowed(RewindScope::Month { year: 2026, month: 13 }, today));
}

#[test]
fn the_year_view_gets_its_rewind_entry_points_and_nothing_else_changes() {
    let year = full_year(YearQuery::default());
    let plain = year_view::build(&year);
    let mut annotated = year_view::build(&year);
    annotate(&mut annotated, &crate::fixture_rewind::input(&year, RewindScope::Year { year: 2026 }));
    assert!(annotated.card.rewind.playable);
    assert_eq!(annotated.card.rewind.label, "Play the August recap");
    assert_eq!(annotated.card.rewind.scope, Some(RewindScope::Month { year: 2026, month: 8 }));
    assert!(annotated.overview.months.iter().filter(|m| m.month < 9).all(|m| m.rewind.as_ref().is_some_and(|r| r.year == 2026 && r.month == m.month && r.label == "Play this month's recap")));
    assert!(annotated.overview.months.iter().find(|m| m.month == 9).unwrap().rewind.is_none(), "September is still running");
    assert_eq!(plain.card.rewind, RewindEntry::locked());

    let mut reset = annotated;
    reset.card.rewind = RewindEntry::locked();
    reset.overview.months.iter_mut().for_each(|m| m.rewind = None);
    assert_eq!(serde_json::to_string(&reset).unwrap(), serde_json::to_string(&plain).unwrap());
}

#[test]
fn a_thin_history_skips_what_it_cannot_say() {
    let v = build(&crate::fixture_rewind::input(&thin_year(YearQuery::default()), RewindScope::Year { year: 2026 }));
    for skipped in [4, 8, 9, 12] {
        assert!(chapter(&v, skipped).is_none(), "chapter {skipped} should be skipped");
    }
    assert!(v.playable);
    assert_eq!(v.chapters.last().unwrap().counter, format!("{n} of {n}", n = v.chapters.len()));
}

fn busy_august() -> RewindInput {
    let mut input = rewind(year_input(d(2026, 9, 12), vec![], vec![game("1", "Hades", &["Action", "Roguelike"]), game("2", "Celeste", &["Platformer", "Indie"])]));
    for (i, day) in [3, 5, 8, 12, 15].iter().enumerate() {
        input.year.sessions.push(session(i as i64 + 1, if i % 2 == 0 { "1" } else { "2" }, at(2026, 8, *day, 21), 90.0, "PC"));
    }
    input
}

#[test]
fn the_month_that_just_ended_gets_one_nudge_until_it_is_dismissed() {
    let input = busy_august();
    let none = std::collections::BTreeSet::new();
    let found = nudges(&input, &none);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].key.as_str(), found[0].title.as_str()), ("rewind:2026-08", "The August recap is ready"));
    assert_eq!(found[0].line, "7.5h across 2 games.");
    let dismissed = std::collections::BTreeSet::from(["rewind:2026-08".to_string()]);
    assert!(nudges(&input, &dismissed).is_empty());
}

#[test]
fn no_nudge_for_an_older_month_a_quiet_month_or_one_that_is_not_a_rewind_yet() {
    let mut later = busy_august();
    later.year.today = d(2026, 10, 3);
    assert!(nudges(&later, &Default::default()).is_empty(), "September had no play, and August is no longer the latest month");

    let mut thin = busy_august();
    thin.year.sessions.truncate(1);
    assert!(nudges(&thin, &Default::default()).is_empty(), "a single session isn't a Rewind");

    let mut january = busy_august();
    january.year.today = d(2027, 1, 4);
    january.year.sessions.iter_mut().for_each(|s| s.start = s.start.date().with_month(12).unwrap().and_hms_opt(21, 0, 0).unwrap());
    let found = nudges(&january, &Default::default());
    assert_eq!(found.iter().map(|n| (n.year, n.month)).collect::<Vec<_>>(), [(2026, 12), (2026, 0)], "December looks back from January, and so does the year");
    assert_eq!((found[1].key.as_str(), found[1].title.as_str()), ("rewind:2026", "The 2026 recap is ready"));
    assert_eq!((found[1].action_label.as_str(), found[1].kind_label.as_str()), ("Play your recap for 2026", "Recap for 2026"));
    assert_eq!(found[1].scope, RewindScope::Year { year: 2026 });
    let year_dismissed = std::collections::BTreeSet::from(["rewind:2026".to_string()]);
    assert_eq!(nudges(&january, &year_dismissed).len(), 1, "the year has its own dismissal key");
    january.year.today = d(2027, 2, 4);
    assert!(nudges(&january, &Default::default()).is_empty(), "the year nudge is for January only");
}

#[test]
fn each_finished_month_carries_its_exact_rewind_scope() {
    let year = full_year(YearQuery::default());
    let mut view = year_view::build(&year);
    annotate(&mut view, &crate::fixture_rewind::input(&year, RewindScope::Year { year: 2026 }));
    let refs: Vec<_> = view.overview.months.iter().filter_map(|m| m.rewind.as_ref().map(|r| (r.year, r.month))).collect();
    assert!(!refs.is_empty());
    assert!(refs.iter().all(|(y, m)| *y == 2026 && *m < 9), "{refs:?}");
    let running = view.overview.months.iter().find(|m| m.month == 9).unwrap();
    assert!(running.rewind.is_none());
}

#[test]
fn the_counter_reads_n_of_total_like_the_markup() {
    let v = synthetic(&[1, 2, 3, 17]);
    assert_eq!(v.chapters.iter().map(|c| c.counter.as_str()).collect::<Vec<_>>(), ["1 of 4", "2 of 4", "3 of 4", "4 of 4"]);
}

#[test]
fn the_fixed_words_come_from_the_view() {
    let v = synthetic(&[1, 17]);
    assert_eq!(v.copy.scroll_cue, "Scroll to begin");
    assert_eq!(v.copy.hours_axis, ["00:00", "06:00", "12:00", "18:00", "24:00"]);
    assert_eq!(v.copy.share.looks.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), ["dusk", "ember", "aurora"]);
    assert_eq!(v.copy.share.shapes.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Story", "Square", "Wide"]);
}

#[test]
fn chapter_eleven_names_the_rarest_unlock_only_when_percentages_exist() {
    let mut input = rewind(small_world());
    input.achievements = vec![ach("1", 20, &[(2026, 9, 1, 5), (2026, 9, 3, 20)])];
    let plain = format!("{:?}", chapter(&build(&input), 11).unwrap().body);
    assert!(!plain.contains("Your rarest"));
    input.achievements[0].list = vec![crate::achievements::Achievement { unlocked: true, global_percent: Some(3.24), ..Default::default() }, crate::achievements::Achievement { unlocked: true, global_percent: Some(50.0), ..Default::default() }];
    let rare = format!("{:?}", chapter(&build(&input), 11).unwrap().body);
    assert!(rare.contains("Rarest: 3.2% of players."), "{rare}");
}

fn two_years() -> RewindInput {
    let mut input = busy_august();
    input.year.today = d(2027, 3, 10);
    for (i, day) in [4, 9, 20].iter().enumerate() {
        input.year.sessions.push(session(50 + i as i64, "1", at(2027, 1, *day, 21), 60.0, "PC"));
    }
    input
}

#[test]
fn a_year_rewind_covers_that_calendar_year_as_of_its_last_day() {
    let input = two_years();
    let v = build_scope(&input, RewindScope::Year { year: 2026 });
    assert_eq!((v.title.as_str(), v.period_label.as_str()), ("Recap for 2026", "2026"));
    assert_eq!(v.action_label, "Play your recap for 2026");
    let opening = chapter(&v, 1).unwrap();
    assert_eq!(opening.label, "This year");
    match &opening.body {
        ChapterBody::Opening { hours_label, .. } => assert_eq!(hours_label, "8h", "2027 play stays out (10.5h with it)"),
        _ => panic!("chapter 1 is the opening"),
    }
    let end = chapter(&v, 17).unwrap();
    match &end.body {
        ChapterBody::End { farewell, .. } => assert_eq!(farewell, "Next recap in 2027."),
        _ => panic!("chapter 17 is the end"),
    }
}

#[test]
fn the_finished_years_are_listed_newest_first_and_never_the_running_one() {
    let mut input = two_years();
    input.year.sessions.push(session(60, "2", at(2025, 5, 1, 21), 60.0, "PC"));
    let listed = years(&input);
    assert_eq!(listed.iter().map(|y| y.year).collect::<Vec<_>>(), [2026, 2025]);
    assert_eq!((listed[0].label.as_str(), listed[0].hours_label.as_str(), listed[0].games), ("2026", "7.5h", 2));
    assert!(listed[0].playable && !listed[1].playable);
    assert_eq!(listed[0].action_label, "Play your recap for 2026");
}

#[test]
fn the_entry_plays_the_newest_playable_month_and_locks_with_the_date_the_month_ends() {
    let input = busy_august();
    let e = entry(&input);
    assert!(e.playable);
    assert_eq!((e.label.as_str(), e.scope), ("Play the August recap", Some(RewindScope::Month { year: 2026, month: 8 })));

    let mut early = busy_august();
    early.year.sessions.clear();
    early.year.today = d(2026, 10, 18);
    let e = entry(&early);
    assert!(!e.playable && e.scope.is_none());
    assert_eq!(e.label, "The October recap arrives on 1 Nov");

    early.year.today = d(2026, 12, 3);
    assert_eq!(entry(&early).label, "The December recap arrives on 1 Jan 2027");
}

#[test]
fn a_built_rewind_survives_a_json_round_trip() {
    let v = build_scope(&two_years(), RewindScope::Year { year: 2026 });
    let json = serde_json::to_string(&v).unwrap();
    let back: RewindView = serde_json::from_str(&json).unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), json);
}

#[test]
fn an_out_of_range_scope_is_refused_and_never_panics_the_spans() {
    use super::scope::{month_span, year_span};
    assert!(validate_scope(RewindScope::Year { year: 2026 }).is_ok());
    assert!(validate_scope(RewindScope::Month { year: 2026, month: 12 }).is_ok());
    for bad in [RewindScope::Year { year: i32::MAX }, RewindScope::Year { year: -300_000 }, RewindScope::Month { year: 2026, month: 0 }, RewindScope::Month { year: 2026, month: 13 }, RewindScope::Month { year: i32::MAX, month: 12 }] {
        assert!(validate_scope(bad).is_err());
    }
    for year in [i32::MIN, -300_000, 300_000, i32::MAX] {
        let _ = (year_span(year), month_span(year, 12), month_span(year, 1));
    }
}

#[test]
fn a_saved_rewind_takes_todays_title_and_labels_but_keeps_its_chapters() {
    let mut v = build(&crate::fixture_rewind::input(&full_year(YearQuery::default()), RewindScope::Year { year: 2026 }));
    let chapters = v.chapters.len();
    v.title = "Rewind 2026".into();
    v.action_label = "Play your Rewind".into();
    refresh_chrome(crate::i18n::Lang::English, &mut v);
    assert_eq!(v.title, "Recap for 2026");
    assert_eq!(v.action_label, "Play your recap for 2026");
    assert_eq!(v.chapters.len(), chapters);
}
