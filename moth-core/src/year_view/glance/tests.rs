use chrono::{Duration, NaiveDate, NaiveDateTime};

use super::super::*;

fn day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn play(id: i64, appid: &str, start: &str, minutes: f64, device: &str) -> YearSession {
    let start = NaiveDateTime::parse_from_str(start, "%Y-%m-%dT%H:%M").unwrap();
    YearSession { id, appid: appid.into(), start, end: Some(start + Duration::seconds((minutes * 60.0) as i64)), minutes, kind: "auto".into(), source: None, device: device.into(), store: "Steam".into(), edited: false, recovered: false, clock_off: None }
}

fn game(appid: &str, name: &str, life: f64) -> YearGame {
    YearGame { appid: appid.into(), name: name.into(), lifetime_hours: life, stores: vec!["Steam".into()], ..Default::default() }
}

fn input(window: YearWindow, month: i32, sessions: Vec<YearSession>, games: Vec<YearGame>) -> YearInput {
    YearInput {
        lang: crate::i18n::Lang::English,
        today: day("2026-09-26"),
        query: YearQuery { window, month, ..Default::default() },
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

/// Hades: 4h on the Deck in August, 6h on PC in September (Fri 4th). Balatro: 2h PC, Sun 13 Sep, finished that week.
/// Silksong: 3h PC in March, started and finished then. Hades also has 10h from before Moth in the all-time window.
fn world(window: YearWindow, month: i32) -> YearInput {
    let sessions = vec![
        play(1, "1", "2026-03-04T21:00", 180.0, "PC"),
        play(2, "2", "2026-08-07T21:00", 240.0, "Steam Deck"),
        play(3, "2", "2026-09-04T21:00", 360.0, "PC"),
        play(4, "3", "2026-09-13T20:00", 120.0, "PC"),
    ];
    let mut silksong = game("1", "Silksong", 3.0);
    silksong.finished_on = Some(day("2026-03-05"));
    let hades = game("2", "Hades", 10.0);
    let mut balatro = game("3", "Balatro", 2.0);
    balatro.finished_on = Some(day("2026-09-15"));
    input(window, month, sessions, vec![silksong, hades, balatro])
}

fn card(v: &YearView, key: &str) -> GlanceCard {
    v.overview.glance.iter().find(|c| c.key == key).unwrap_or_else(|| panic!("no {key} card")).clone()
}

#[test]
fn the_four_cards_route_to_their_tabs() {
    let v = build(&world(YearWindow::Year, 0));
    let tabs: Vec<_> = v.overview.glance.iter().map(|c| (c.key.as_str(), c.tab.as_str())).collect();
    assert_eq!(tabs, [("device", "time"), ("top", "games"), ("finishing", "games"), ("night", "time")]);
}

#[test]
fn year_where_you_play_is_the_top_device_share_of_dated_hours() {
    let c = card(&build(&world(YearWindow::Year, 0)), "device");
    assert_eq!((c.big.as_str(), c.device.as_deref()), ("73%", Some("PC")));
    assert_eq!(c.line, "on PC, 11h of 15h");
}

#[test]
fn year_top_game_is_the_most_played_with_its_cover() {
    let c = card(&build(&world(YearWindow::Year, 0)), "top");
    assert_eq!((c.big.as_str(), c.line.as_str()), ("10h", "Hades"));
    assert_eq!(c.cover.unwrap().appid, "2");
}

#[test]
fn year_finishing_is_finished_over_games_played() {
    let c = card(&build(&world(YearWindow::Year, 0)), "finishing");
    assert_eq!(c.big, "67%");
    assert_eq!(c.line, "2 of 3 games you played");
}

#[test]
fn year_your_night_is_the_weekday_with_the_biggest_average() {
    let c = card(&build(&world(YearWindow::Year, 0)), "night");
    assert_eq!(c.big, "Fri");
    assert!(c.line.ends_with("on average, your biggest day of the week"), "{}", c.line);
}

#[test]
fn month_cards_follow_the_month_not_the_year() {
    let v = build(&world(YearWindow::Month, 0));
    assert_eq!(card(&v, "device").line, "on PC, 8h of 8h");
    assert_eq!(card(&v, "top").line, "Hades");
    assert_eq!(card(&v, "top").big, "6h");
    assert_eq!(card(&v, "finishing").line, "1 of 2 games you played");
    assert_eq!(card(&v, "night").big, "Fri");
}

#[test]
fn an_earlier_month_reads_its_own_facts() {
    let v = build(&world(YearWindow::Month, -1));
    assert_eq!(card(&v, "device").device.as_deref(), Some("Steam Deck"));
    assert_eq!(card(&v, "top").big, "4h");
    assert_eq!(card(&v, "finishing").big, "0%");
}

#[test]
fn all_time_counts_hours_from_before_moth_for_games_but_not_for_devices() {
    let mut i = world(YearWindow::All, 0);
    i.games[1].lifetime_hours = 20.0;
    let v = build(&i);
    assert_eq!(card(&v, "top").big, "20h", "Hades has 10h recorded and 10h from before Moth");
    assert_eq!(card(&v, "device").line, "on PC, 11h of 15h");
}

#[test]
fn a_period_with_no_play_has_no_cards_and_no_balance() {
    let v = build(&world(YearWindow::Month, -2));
    assert!(v.overview.glance.is_empty());
    assert!(v.overview.balance.is_none());
}

#[test]
fn shelf_balance_counts_games_started_and_finished_in_the_period() {
    let b = build(&world(YearWindow::Year, 0)).overview.balance.unwrap();
    assert_eq!((b.started, b.finished, b.net, b.net_label.as_str()), (3, 2, -1, "-1"));
    assert_eq!(b.line, "You started 1 more than you finished.");
    assert!((b.started_fraction - 1.0).abs() < 1e-9 && (b.finished_fraction - 2.0 / 3.0).abs() < 1e-9);
}

#[test]
fn shelf_balance_and_the_finishing_line_take_the_plural_form() {
    use crate::i18n::{tr_plural_with, Lang};
    let line = |lang| {
        let mut i = world(YearWindow::Year, 0);
        i.lang = lang;
        build(&i).overview.balance.unwrap().line
    };
    assert_eq!(line(Lang::German), "Du hast 1 mehr angefangen als durchgespielt.");
    assert_eq!(line(Lang::Swedish), "Du b\u{f6}rjade p\u{e5} 1 spel mer \u{e4}n du klarade.");
    assert_eq!(line(Lang::Hebrew), "\u{5d4}\u{5ea}\u{5d7}\u{5dc}\u{5ea} 1 \u{5de}\u{5e9}\u{5d7}\u{5e7} \u{5d9}\u{5d5}\u{5ea}\u{5e8} \u{5de}\u{5de}\u{5d4} \u{5e9}\u{5e1}\u{5d9}\u{5d9}\u{5de}\u{5ea}.");
    let of = |lang, seen| tr_plural_with(lang, seen, "{2} of {1} game you played", "{2} of {1} games you played", &["1"]);
    assert_eq!(of(Lang::German, 1), "1 von 1 Spiel, das du gespielt hast");
    assert_eq!(of(Lang::Latvian, 21), "1 no 21 sp\u{113}les, ko sp\u{113}l\u{113}ji");
    assert_eq!(of(Lang::Russian, 3), "1 \u{438}\u{437} 3 \u{441}\u{44b}\u{433}\u{440}\u{430}\u{43d}\u{43d}\u{44b}\u{445} \u{438}\u{433}\u{440}");
}

#[test]
fn shelf_balance_follows_the_month() {
    let b = build(&world(YearWindow::Month, 0)).overview.balance.unwrap();
    assert_eq!((b.started, b.finished, b.net_label.as_str()), (1, 1, "0"));
    assert_eq!(b.line, "You finished as many as you started. The backlog stayed the same size.");
}

#[test]
fn a_lighter_shelf_gets_a_plus_sign_and_kind_words() {
    let mut i = world(YearWindow::Year, 0);
    i.sessions.retain(|s| s.appid != "1");
    let b = build(&i).overview.balance.unwrap();
    assert_eq!((b.started, b.finished, b.net_label.as_str()), (2, 2, "0"));
    i.games[1].finished_on = Some(day("2026-09-20"));
    let b = build(&i).overview.balance.unwrap();
    assert_eq!((b.started, b.finished, b.net_label.as_str()), (2, 3, "+1"));
    assert_eq!(b.line, "You finished more than you started. The backlog got smaller.");
}

#[test]
fn a_game_with_hours_from_before_moth_was_not_started_in_the_period() {
    let mut i = world(YearWindow::Year, 0);
    i.games[1].lifetime_hours = 20.0;
    assert_eq!(build(&i).overview.balance.unwrap().started, 2);
}
