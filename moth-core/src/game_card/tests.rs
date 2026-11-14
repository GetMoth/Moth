
use chrono::{Datelike, Duration, NaiveDate};

use crate::achievements::Achievement;
use crate::estimate::{Estimate, EstimateGame};
use crate::plan::Plan;
use crate::recon::Mismatch;
use crate::stats::WeekStart;
use crate::status::Status;
use crate::tonight_view::TextPart;

use super::*;
use crate::plan::{plan, PlanGame};

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, 26).unwrap()
}

fn est(total: f64) -> Estimate {
    Estimate { total, left: 0.0, low: total * 0.85, high: total * 1.2, basis: "HowLongToBeat main story".into(), step: None }
}

fn plan_of(games: &[(&str, f64, Option<f64>)]) -> Plan {
    let pg: Vec<PlanGame> = games.iter().map(|(id, left, due)| PlanGame { appid: id.to_string(), left_hours: Some(*left), due_day: *due, ..Default::default() }).collect();
    plan(&pg, 2, 14.0)
}

fn input() -> CardInput {
    CardInput {
        lang: crate::i18n::Lang::English,
        goal: None,
        week_start: WeekStart::Monday,
        today: today(),
        game: CardGame {
            appid: "1".into(),
            name: "Hollow Knight: Silksong".into(),
            status: Some(Status::Playing),
            played_hours: 27.0,
            tracked_hours: 27.0,
            estimate: Some(est(39.0)),
            hltb: [Some(32.0), Some(45.0), Some(62.0)],
            up_next: Some(0),
            days_quiet: Some(0),
            ownership: "digital".into(),
            ..Default::default()
        },
        copies: vec![CardCopy { appid: "1".into(), store: "Steam".into(), hours: 27.0, ..Default::default() }],
        sessions: (0..7).map(|i| CardSession { day: today() - Duration::days(i), clock: "21:14".into(), minutes: 90.0, device: "PC".into(), ..Default::default() }).collect(),
        live: Some(CardLive { paused: false, elapsed_hours: 1.5, copy: None }),
        other_live: false,
        plan: plan_of(&[("1", 11.0, None), ("2", 20.0, None)]),
        store_check: vec![],
        achievements: None,
        achievements_on: true,
        release: Default::default(),
        details: CardDetails { developer: Some("Team Cherry".into()), release_date: NaiveDate::from_ymd_opt(2025, 9, 4), genres: vec!["Platformer".into()], from_hltb: true, ..Default::default() },
    }
}

#[test]
fn the_card_says_when_the_game_is_hidden() {
    let mut inp = input();
    assert!(!build(&inp).actions.hidden);
    inp.game.hidden = true;
    assert!(build(&inp).actions.hidden);
}

#[test]
fn header_and_actions_for_a_recording_game() {
    let v = build(&input());
    assert_eq!((v.header.status_label.as_str(), v.header.meta.as_str()), ("Recording now", "Team Cherry · 2025"));
    assert!(v.header.copies.is_none());
    assert_eq!(v.actions.play.as_ref().map(|p| p.kind), Some(PlayKind::Pause));
    assert!(v.actions.up_next.as_ref().is_some_and(|u| u.on));
    assert!(matches!(v.actions.extra, ExtraAction::LogTime { .. }));
    assert_eq!(v.actions.status_options.len(), 6);
    assert!(v.actions.status_options.iter().all(|o| o.enabled == (o.status != Status::Never)));
    assert_eq!(v.header.glow.pull, 1.0);
}

#[test]
fn overview_stats_bar_and_sentence() {
    let v = build(&input());
    let o = &v.overview;
    assert_eq!((o.stats[0].value.as_str(), o.stats[1].value.as_str()), ("28.5h", "~3.5h"));
    assert_eq!(o.stats[2].label, "Done around");
    let bar = o.bar.as_ref().unwrap();
    assert_eq!(bar.marks.iter().map(|m| m.hours_label.as_str()).collect::<Vec<_>>(), ["32h", "45h", "62h"]);
    assert!((bar.segments[0].width - 28.5 / (62.0 * 1.06)).abs() < 1e-9);
    assert_eq!(bar.segments.len(), 1);
    let text: String = o.sentence.iter().map(|p| p.text.as_str()).collect();
    assert!(text.starts_with("Expect 28.8h–38.4h in total, going by HowLongToBeat's main story."), "{text}");
    assert!(text.ends_with("The date assumes 7h a week on this game, its share of your plan."), "{text}");
}

#[test]
fn a_game_waiting_its_turn_says_when_it_starts() {
    let mut inp = input();
    inp.live = None;
    inp.game.appid = "2".into();
    inp.game.up_next = Some(2);
    inp.copies[0].appid = "2".into();
    inp.plan = plan_of(&[("1", 11.0, None), ("3", 20.0, None), ("2", 20.0, None)]);
    let v = build(&inp);
    let text: String = v.overview.sentence.iter().map(|p| p.text.as_str()).collect();
    assert!(text.contains(" in your plan, after the game ahead of it in its slot, at 7h a week."), "{text}");
}

#[test]
fn plan_section_reports_slot_pin_and_lateness() {
    let mut inp = input();
    inp.plan = plan_of(&[("9", 30.0, None), ("1", 30.0, Some(10.0))]);
    inp.game.up_next = Some(1);
    inp.game.due = NaiveDate::from_ymd_opt(2026, 10, 6);
    inp.game.pinned_lane = Some(1);
    let p = build(&inp).overview.plan.unwrap();
    assert!(p.status_label.starts_with("Late by"), "{}", p.status_label);
    assert_eq!(p.tone, Tone::Late);
    assert_eq!(p.slots.iter().map(|s| (s.label.as_str(), s.on)).collect::<Vec<_>>(), [("Auto", false), ("1", false), ("2", true)]);
    let late = p.late.unwrap();
    assert!(late.can_move_to_front && late.text.contains("days after 6 Oct. Move it up or play more of it."), "{}", late.text);
    assert_eq!(p.finish_by.as_deref(), Some("2026-10-06"));
}

#[test]
fn the_finish_by_weeks_end_where_the_week_start_says() {
    let mut inp = input();
    inp.plan = plan_of(&[("1", 7.0, Some(30.0))]);
    let first = |inp: &CardInput| build(inp).overview.plan.unwrap().finish_by_chips[0].date.clone();
    let monday = first(&inp);
    inp.week_start = WeekStart::Sunday;
    let sunday = first(&inp);
    assert_eq!(NaiveDate::parse_from_str(&monday, "%Y-%m-%d").unwrap().weekday(), chrono::Weekday::Sun);
    assert_eq!(NaiveDate::parse_from_str(&sunday, "%Y-%m-%d").unwrap().weekday(), chrono::Weekday::Sat);
}

#[test]
fn on_track_games_show_days_to_spare() {
    let mut inp = input();
    inp.plan = plan_of(&[("1", 7.0, Some(30.0))]);
    let p = build(&inp).overview.plan.unwrap();
    assert_eq!(p.tone, Tone::Good);
    assert!(p.status_label.starts_with("On track · "));
    assert!(p.late.is_none());
}

#[test]
fn two_copies_split_hours_by_store_and_before_moth_device() {
    let mut inp = input();
    inp.live = None;
    inp.game.played_hours = 31.9;
    inp.copies = vec![CardCopy { appid: "1".into(), store: "Steam".into(), hours: 22.9, ..Default::default() }, CardCopy { appid: "gog:1".into(), store: "GOG".into(), hours: 9.0, ..Default::default() }];
    let v = build(&inp);
    assert_eq!(v.header.copies.as_ref().unwrap().label, "2 copies · Steam, GOG");
    let w = v.overview.where_hours.unwrap();
    assert_eq!(w.rows[0].label, "Stores");
    assert_eq!(w.rows[0].parts[0].role.as_deref(), Some("Main copy"));
    assert_eq!(w.rows[0].parts[1].share_label, "28%");
    assert!(w.note.unwrap().starts_with("Includes "));
}

#[test]
fn sessions_tab_has_twelve_months_five_rows_and_the_earlier_count() {
    let s = build(&input()).sessions.unwrap();
    assert_eq!((s.count, s.count_label.as_str()), (7, "7 sessions"));
    assert_eq!(s.months.len(), 12);
    assert_eq!(s.busiest_month, Some(11));
    assert_eq!(s.months.last().unwrap().tier, MonthTier::Top);
    assert_eq!(s.months.first().unwrap().tier, MonthTier::Empty);
    assert_eq!(s.recent.len(), 5);
    assert_eq!(s.recent[0].day_label, "Today");
    assert_eq!(s.recent[0].length_label, "1h 30m");
    assert_eq!(s.earlier_label.as_deref(), Some("2 earlier sessions"));
    assert_eq!(s.last_line, "Playing now");
    assert!(s.fix.note.contains("Includes 1h 30m recording now."));
}

#[test]
fn fix_hours_note_says_what_changed() {
    let mut inp = input();
    inp.live = None;
    inp.game.played_hours = 27.5;
    inp.game.tracked_hours = 27.0;
    let f = build(&inp).sessions.unwrap().fix;
    assert!(f.has_adjustment);
    assert_eq!(f.note, "Moth tracked 27h, you added 30m.");
}

#[test]
fn store_check_becomes_an_alert_with_both_actions() {
    let mut inp = input();
    inp.store_check = vec![Mismatch { appid: "1".into(), store: "Steam".into(), store_hours: 12.0, moth_hours: 10.2, diff_hours: 1.8, held: false }];
    let v = build(&inp);
    let CardAlert::StoreHours { text, fix_label, fix_kind, store_minutes, ignore_label, .. } = &v.alerts[0] else { panic!() };
    assert!(text.starts_with("Steam reports 12h."));
    assert_eq!((fix_label.as_deref(), *fix_kind, *store_minutes, ignore_label.as_str()), (Some("Add 1.8h"), Some(FixKind::AddMissed), 720, "Ignore"));
    inp.store_check[0].diff_hours = -1.0;
    let CardAlert::StoreHours { fix_label, ignore_label, .. } = &build(&inp).alerts[0] else { panic!() };
    assert_eq!((fix_label.as_deref(), ignore_label.as_str()), (None, "Keep Moth's"), "Moth counted more: one button, nothing to add");
    inp.store_check[0].diff_hours = 1.8;
    inp.store_check[0].held = true;
    let CardAlert::StoreHours { text, fix_label, ignore_label, .. } = &build(&inp).alerts[0] else { panic!() };
    assert!(fix_label.is_none() && text.contains("Needs you already asks") && ignore_label == "Ignore", "Add is held while Needs-you asks about the hours");
}

#[test]
fn achievements_without_percentages_omit_rarity_honestly() {
    let mut inp = input();
    inp.achievements = Some(CardAchievements { total: 46, unlocked: 23, last_unlocked: Some(today() - Duration::days(3)), list: vec![], source: "Steam".into() });
    let a = build(&inp).achievements.unwrap();
    assert_eq!((a.line.as_str(), a.percent_label.as_str()), ("23 of 46", "50%"));
    assert!(a.bands.is_empty() && a.rarest.is_none() && a.next_easiest.is_none());
    assert_eq!((a.last.as_deref(), a.source.as_str()), (Some("Unlocked 3 days ago"), "From Steam"));
    inp.achievements_on = false;
    assert!(build(&inp).achievements.is_none());
}

#[test]
fn achievements_with_percentages_fill_the_bands() {
    let mut inp = input();
    let list = vec![
        Achievement { unlocked: true, global_percent: Some(80.0), ..Default::default() },
        Achievement { unlocked: true, global_percent: Some(3.2), ..Default::default() },
        Achievement { unlocked: false, global_percent: Some(30.0), ..Default::default() },
    ];
    inp.achievements = Some(CardAchievements { total: 3, unlocked: 2, last_unlocked: None, list, source: "Steam".into() });
    let a = build(&inp).achievements.unwrap();
    assert_eq!(a.bands[0].count_label, "1/1");
    assert_eq!(a.rarest.as_deref(), Some("3.2% of players have it"));
    assert!(a.next_easiest.unwrap().starts_with("1 achievement that"));
}

#[test]
fn details_use_dashes_for_what_is_unknown_and_wishlist_has_no_owner_chips() {
    let mut inp = input();
    inp.details = CardDetails::default();
    inp.game.status = Some(Status::Wishlist);
    inp.game.release_alert = true;
    inp.live = None;
    let v = build(&inp);
    assert_eq!(v.header.meta, "—");
    assert!(v.details.rows.iter().all(|r| r.value == "—"));
    assert!(v.details.ownership.is_empty() && v.sessions.is_none() && v.actions.play.is_none());
    assert!(matches!(&v.actions.extra, ExtraAction::Bell { on: true, .. }));
    assert_eq!(v.tabs.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), ["overview", "details"]);
}

#[test]
fn the_kind_block_offers_the_opposite_choice_and_a_way_back() {
    let block = |kind: Option<CardKind>, wish: bool| {
        let mut inp = input();
        inp.game.kind = kind;
        if wish {
            inp.game.status = Some(Status::Wishlist);
        }
        build(&inp).details.kind
    };
    let game = block(Some(CardKind { label: "Game".into(), ..Default::default() }), false).unwrap();
    assert_eq!((game.note.as_str(), game.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>()), ("Moth counts this as a game.", vec!["Not a game"]));
    let ost = CardKind { label: "Soundtrack".into(), hidden: true, includes: vec![], by_user: false };
    let ost = block(Some(ost), false).unwrap();
    assert_eq!((ost.label.as_str(), ost.actions[0].choice.as_deref()), ("Soundtrack", Some("game")));
    let mine = CardKind { label: "Game".into(), hidden: false, by_user: true, includes: vec!["Content".into(), "Digital Soundtrack".into()] };
    let mine = block(Some(mine), false).unwrap();
    assert_eq!(mine.includes.as_deref(), Some("Includes: Content, Digital Soundtrack"));
    assert_eq!(mine.actions.iter().map(|a| a.choice.clone()).collect::<Vec<_>>(), [Some("not_game".to_string()), None]);
    assert!(block(Some(CardKind::default()), true).is_none(), "wishlist games have no kind block");
    assert!(block(None, false).is_none());
}

#[test]
fn the_details_tab_says_where_a_game_is_installed_by_folder_name_and_never_the_path() {
    let line = |install: Option<CardInstall>, wish: bool| {
        let mut inp = input();
        inp.game.install = install;
        if wish {
            inp.game.status = Some(Status::Wishlist);
        }
        build(&inp).details.install_line
    };
    assert_eq!(line(None, false).as_deref(), Some("Not installed"));
    assert_eq!(line(Some(CardInstall { source: "Steam".into(), folder: Some("Hades".into()), ..Default::default() }), false).as_deref(), Some("Installed · Steam · Hades"));
    assert_eq!(line(Some(CardInstall { source: "Added by hand".into(), folder: None, ..Default::default() }), false).as_deref(), Some("Installed · Added by hand"));
    assert_eq!(line(None, true), None, "a wishlist game has no install line");
}

#[test]
fn subscription_leaving_soon_is_urgent_and_compares_with_the_finish_date() {
    let leaves = today() + Duration::days(10);
    let n = subscription_note(crate::i18n::Lang::English, "game_pass", Some(leaves), Some(today() + Duration::days(30)), today()).unwrap();
    assert_eq!(n.text, "Leaves Game Pass on 6 Oct. At your pace you'd finish after that.");
    assert!(n.urgent);
    let n = subscription_note(crate::i18n::Lang::English, "ps_plus", Some(today() + Duration::days(40)), Some(today() + Duration::days(30)), today()).unwrap();
    assert!(n.text.ends_with("You'll finish before then.") && !n.urgent);
    assert!(subscription_note(crate::i18n::Lang::English, "digital", Some(leaves), None, today()).is_none());
}

#[test]
fn a_finished_game_has_nothing_left_and_unrecorded_play_is_not_never() {
    let mut inp = input();
    inp.live = None;
    inp.sessions.clear();
    inp.game.days_quiet = None;
    inp.game.status = Some(Status::Finished);
    let v = build(&inp);
    assert_eq!((v.overview.stats[1].value.as_str(), v.overview.stats[2].value.as_str()), ("Done", "Unknown"));
    assert_eq!(v.overview.sentence.len(), 5);
    let s = v.sessions.unwrap();
    assert_eq!(s.last_line, "No sessions recorded by Moth yet");
    assert_eq!(s.months[0].tip, "Oct · 0h");
    assert_eq!(s.months[0].height, 0.0);
}

#[test]
fn endless_games_explain_themselves() {
    let mut inp = input();
    inp.game.status = Some(Status::Endless);
    inp.game.estimate = None;
    let v = build(&inp);
    assert_eq!(v.overview.stats[1].label, "Type");
    assert_eq!(v.overview.stats[1].value, "Endless");
    assert_eq!(v.overview.sentence[0].text, "Endless, so there's no finish line to estimate.");
}

fn text_of(parts: &[TextPart]) -> String {
    parts.iter().map(|p| p.text.as_str()).collect()
}

fn live_input(hltb: [Option<f64>; 3], played: f64, live: f64) -> CardInput {
    let mut inp = input();
    inp.game.hltb = hltb;
    inp.game.played_hours = played;
    inp.game.tracked_hours = played;
    inp.game.estimate = crate::estimate::pred_for(&EstimateGame { hltb_main: hltb[0], hltb_extra: hltb[1], hltb_completionist: hltb[2] }, played);
    inp.copies[0].hours = played;
    inp.live = Some(CardLive { paused: false, elapsed_hours: live, copy: None });
    inp
}

#[test]
fn open_session_time_is_counted_once_and_can_step_the_estimate_up() {
    let inp = live_input([Some(10.0), Some(15.0), Some(20.0)], 9.8, 0.5);
    let o = build(&inp).overview;
    assert_eq!((o.stats[0].value.as_str(), o.stats[1].value.as_str()), ("10.3h", "~4.7h"), "stepped up to extras, not 'Done'");
    assert!(text_of(&o.sentence).starts_with("Expect about 15h in total, going by HowLongToBeat's main story plus extras."), "{}", text_of(&o.sentence));
    let near = live_input([Some(10.0), Some(15.0), Some(20.0)], 8.0, 0.5);
    assert_eq!(build(&near).overview.stats[1].value, "~1.5h");
}

#[test]
fn the_sentence_names_the_tier_it_used_and_never_states_less_than_was_played() {
    let extras = live_input([Some(9.0), Some(15.0), Some(20.0)], 12.0, 0.0);
    let t = text_of(&build(&extras).overview.sentence);
    assert!(t.starts_with("Expect about 15h in total, going by HowLongToBeat's main story plus extras."), "{t}");
    let full = live_input([Some(9.0), Some(12.0), Some(20.0)], 14.0, 0.0);
    assert!(text_of(&build(&full).overview.sentence).contains("time to do everything"));
    let past = live_input([Some(9.0), Some(11.0), Some(12.0)], 25.0, 0.0);
    let t = text_of(&build(&past).overview.sentence);
    assert!(t.contains("past every HowLongToBeat time") && !t.contains("9h"), "{t}");
    assert_eq!(build(&past).overview.stats[1].value, "Done");
}

#[test]
fn open_session_time_goes_to_the_copy_being_played_and_shares_add_up() {
    let mut inp = input();
    inp.game.played_hours = 10.0;
    inp.copies = vec![CardCopy { appid: "1".into(), store: "Steam".into(), hours: 6.0, ..Default::default() }, CardCopy { appid: "gog:1".into(), store: "GOG".into(), hours: 4.0, ..Default::default() }];
    inp.live = Some(CardLive { paused: false, elapsed_hours: 2.0, copy: Some(1) });
    let v = build(&inp);
    let w = v.overview.where_hours.unwrap();
    let shares: Vec<&str> = w.rows[0].parts.iter().map(|p| p.share_label.as_str()).collect();
    assert_eq!(shares, ["50%", "50%"]);
    assert_eq!(w.rows[0].parts[1].hours_label, "6h");
    let bar = v.overview.bar.unwrap();
    assert!(bar.segments[1].width > bar.segments[0].width * 0.99 && bar.segments[0].width < bar.segments[1].width * 1.01);
}

#[test]
fn open_session_time_is_not_labelled_as_from_before_moth() {
    let mut inp = input();
    inp.game.played_hours = 10.0;
    inp.copies[0].hours = 10.0;
    inp.sessions = vec![
        CardSession { day: today(), clock: "20:00".into(), minutes: 240.0, device: "Steam Deck".into(), ..Default::default() },
        CardSession { day: today() - Duration::days(1), clock: "20:00".into(), minutes: 360.0, device: "PC".into(), ..Default::default() },
    ];
    inp.live = Some(CardLive { paused: false, elapsed_hours: 1.0, copy: None });
    let w = build(&inp).overview.where_hours.unwrap();
    assert!(!w.note.unwrap().contains("before Moth"));
    let devices = &w.rows[0].parts;
    assert_eq!((devices[0].label.as_str(), devices[0].hours_label.as_str()), ("PC", "7h"));
}

#[test]
fn a_game_that_is_not_late_never_shows_negative_spare_days() {
    let mut inp = input();
    inp.live = None;
    let it = inp.plan.items.iter_mut().find(|i| i.appid == "1").unwrap();
    it.due_day = Some(3.0);
    it.slack_days = Some(-2);
    it.late = false;
    let label = build(&inp).overview.plan.unwrap().status_label;
    assert_eq!(label, "On track · 0 days to spare");
}

#[test]
fn a_month_with_a_few_minutes_is_still_the_top_month() {
    let mut inp = input();
    inp.sessions = vec![CardSession { day: today(), clock: "21:00".into(), minutes: 3.0, device: "PC".into(), ..Default::default() }];
    let bars = build(&inp).sessions.unwrap().months;
    let last = bars.last().unwrap();
    assert_eq!((last.tier, last.height), (MonthTier::Top, 100.0));
}

#[test]
fn achievements_one_short_of_complete_never_read_one_hundred_percent() {
    let mut inp = input();
    inp.achievements = Some(CardAchievements { total: 200, unlocked: 199, ..Default::default() });
    assert_eq!(build(&inp).achievements.unwrap().percent_label, "99%");
    inp.achievements = Some(CardAchievements { total: 200, unlocked: 200, ..Default::default() });
    assert_eq!(build(&inp).achievements.unwrap().percent_label, "100%");
}

#[test]
fn fix_hours_offers_before_moth_or_a_missed_session() {
    let modes = fix_modes(crate::i18n::Lang::English);
    assert_eq!(modes.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["before", "session"]);
    assert!(modes[0].note.contains("not to any month") && modes[1].note.contains("counts toward that day's month"));
}


fn sess(days_ago: i64, clock: &str, minutes: f64, device: &str, kind: SessionKind) -> CardSession {
    CardSession { day: today() - Duration::days(days_ago), clock: clock.into(), minutes, device: device.into(), kind }
}

#[test]
fn up_next_carries_its_position_and_the_wishlist_flag() {
    let mut inp = input();
    inp.game.up_next = Some(1);
    let v = build(&inp);
    let u = v.actions.up_next.unwrap();
    assert_eq!((u.position, u.label.as_str()), (Some(2), "Up next · 2"));
    assert!(!v.actions.is_wishlist);
    inp.game.up_next = None;
    let u = build(&inp).actions.up_next.unwrap();
    assert_eq!((u.position, u.label.as_str()), (None, "Up next"));
    inp.game.status = Some(Status::Wishlist);
    assert!(build(&inp).actions.is_wishlist);
}

#[test]
fn a_wishlist_game_not_out_yet_offers_a_goal_to_beat_before_it() {
    let mut inp = input();
    assert_eq!(build(&inp).actions.goal_before, None, "an owned game has its own goal row");
    inp.game.status = Some(Status::Wishlist);
    inp.details.release_date = Some(inp.today + chrono::Duration::days(20));
    assert_eq!(build(&inp).actions.goal_before.as_deref(), Some("Set a goal"));
    inp.details.release_date = None;
    assert_eq!(build(&inp).actions.goal_before.as_deref(), Some("Set a goal"), "no date yet still counts as not out");
    inp.details.release_date = Some(inp.today);
    assert_eq!(build(&inp).actions.goal_before, None, "out today: nothing to race");
}

#[test]
fn the_card_says_why_a_game_is_hidden() {
    let mut inp = input();
    assert_eq!(build(&inp).actions.hide_reason, None);
    inp.game.hidden = true;
    assert_eq!(build(&inp).actions.hide_reason, Some(HideReason::DontWant));
    inp.game.kind = Some(CardKind { label: "Soundtrack".into(), hidden: true, ..Default::default() });
    assert_eq!(build(&inp).actions.hide_reason, Some(HideReason::NotAGame));
    assert_eq!(HideReason::from_key("dont_want"), Some(HideReason::DontWant));
    assert_eq!(HideReason::from_key("remove"), None);
}

#[test]
fn each_copy_lists_its_own_ownership_and_two_copies_can_split() {
    let mut inp = input();
    inp.live = None;
    inp.copies = vec![
        CardCopy { appid: "1".into(), store: "Steam".into(), hours: 20.0, ownership: "physical".into() },
        CardCopy { appid: "gog:1".into(), store: "GOG".into(), hours: 7.0, ownership: String::new() },
        CardCopy { appid: "xbox:1".into(), store: "Xbox".into(), hours: 0.0, ownership: "nonsense".into() },
    ];
    let c = build(&inp).details.sections.copies;
    assert_eq!(c.rows.iter().map(|r| (r.store.as_str(), r.ownership.as_str(), r.ownership_label.as_str())).collect::<Vec<_>>(), [("Steam", "physical", "Physical"), ("GOG", "digital", "Digital"), ("Xbox", "digital", "Digital")]);
    assert_eq!(c.options.iter().map(|o| o.key.as_str()).collect::<Vec<_>>(), ["digital", "physical", "game_pass", "ps_plus", "borrowed"]);
    assert!(c.can_split && c.merged_line.is_some() && c.can_add_copy);
    assert_eq!(c.count_label, "3 copies");
    inp.copies.truncate(1);
    let c = build(&inp).details.sections.copies;
    assert!(!c.can_split && c.merged_line.is_none() && c.can_add_copy);
    inp.game.status = Some(Status::Wishlist);
    assert!(!build(&inp).details.sections.copies.can_add_copy);
}

#[test]
fn sessions_are_grouped_by_day_with_device_logo_and_type() {
    let mut inp = input();
    inp.live = None;
    inp.sessions = vec![
        sess(0, "21:00", 60.0, "PC", SessionKind::Recorded),
        sess(0, "10:00", 30.0, "Steam Deck", SessionKind::Timer),
        sess(1, "20:00", 45.0, "PS5", SessionKind::Logged),
    ];
    let s = build(&inp).sessions.unwrap();
    assert_eq!(s.days.len(), 2);
    assert_eq!((s.days[0].day_label.as_str(), s.days[0].total_label.as_str()), ("Today", "1h 30m"));
    let first: Vec<_> = s.days[0].sessions.iter().map(|e| (e.time.as_str(), e.logo.as_str(), e.kind_label.as_str())).collect();
    assert_eq!(first, [("21:00", "pc", "Recorded"), ("10:00", "steam_deck", "Timer")]);
    let e = &s.days[1].sessions[0];
    assert_eq!((s.days[1].day_label.as_str(), e.logo.as_str(), e.kind, e.length_label.as_str()), ("Yesterday", "playstation", SessionKind::Logged, "45m"));
    assert!(s.more_label.is_none());
}

#[test]
fn the_busiest_month_is_flagged_among_twelve() {
    let mut inp = input();
    inp.live = None;
    inp.sessions = vec![sess(0, "21:00", 30.0, "PC", SessionKind::Recorded), sess(70, "21:00", 300.0, "PC", SessionKind::Recorded)];
    let s = build(&inp).sessions.unwrap();
    assert_eq!(s.months.len(), 12);
    let top = s.busiest_month.unwrap() as usize;
    assert_eq!(s.months[top].tier, MonthTier::Top);
    assert_eq!(s.months.iter().filter(|m| m.tier == MonthTier::Top).count(), 1);
    inp.sessions.clear();
    assert_eq!(build(&inp).sessions.unwrap().busiest_month, None);
}

#[test]
fn where_hours_splits_devices_hand_logged_and_before_moth_in_one_bar() {
    let mut inp = input();
    inp.live = None;
    inp.game.played_hours = 20.0;
    inp.copies[0].hours = 20.0;
    inp.sessions = vec![sess(1, "20:00", 360.0, "PC", SessionKind::Recorded), sess(2, "20:00", 120.0, "Steam Deck", SessionKind::Timer), sess(3, "20:00", 120.0, "PC", SessionKind::Logged)];
    let w = build(&inp).overview.where_hours.unwrap();
    let kinds: Vec<_> = w.bar.iter().map(|p| (p.kind, p.label.as_str(), p.hours_label.as_str())).collect();
    assert_eq!(kinds, [(WherePartKind::BeforeMoth, "Before Moth", "10h"), (WherePartKind::Device, "PC", "6h"), (WherePartKind::Device, "Steam Deck", "2h"), (WherePartKind::HandLogged, "Logged by hand", "2h")]);
    assert_eq!(w.bar[1].logo.as_deref(), Some("pc"));
    assert_eq!(w.bar[2].logo.as_deref(), Some("steam_deck"));
}

#[test]
fn before_moth_hours_are_credited_to_the_store_that_reported_them() {
    let mut inp = input();
    inp.live = None;
    inp.game.played_hours = 50.0;
    inp.copies = vec![CardCopy { appid: "1".into(), store: "Steam".into(), hours: 0.0, ..Default::default() }, CardCopy { appid: "psn:1".into(), store: "PlayStation".into(), hours: 50.0, ..Default::default() }];
    inp.sessions = vec![sess(1, "20:00", 60.0, "PS5", SessionKind::Recorded)];
    let w = build(&inp).overview.where_hours.unwrap();
    let note = w.note.unwrap();
    assert!(note.contains("your PlayStation playtime"), "{note}");
}

#[test]
fn the_main_copy_label_goes_on_the_most_played_copy_not_the_first() {
    let mut inp = input();
    inp.copies = vec![CardCopy { appid: "1".into(), store: "Steam".into(), hours: 1.0, ..Default::default() }, CardCopy { appid: "gog:1".into(), store: "GOG".into(), hours: 9.0, ..Default::default() }];
    let rows = build(&inp).details.sections.copies.rows;
    assert_eq!((rows[0].role_label.as_str(), rows[1].role_label.as_str()), ("", "Main copy"));
}

#[test]
fn phone_play_is_its_own_segment_next_to_the_pc_hours_of_the_same_game() {
    let mut inp = input();
    inp.live = None;
    inp.game.played_hours = 8.0;
    inp.copies[0].hours = 8.0;
    inp.sessions = vec![sess(1, "20:00", 300.0, "PC", SessionKind::Recorded), sess(2, "21:00", 120.0, "Phone", SessionKind::Recorded), sess(3, "09:00", 60.0, "Phone", SessionKind::Recorded)];
    let w = build(&inp).overview.where_hours.unwrap();
    let kinds: Vec<_> = w.bar.iter().map(|p| (p.kind, p.label.as_str(), p.hours_label.as_str(), p.colour_key.as_str(), p.logo.as_deref())).collect();
    assert_eq!(kinds, [(WherePartKind::Device, "PC", "5h", "pc", Some("pc")), (WherePartKind::Device, "Phone", "3h", "phone", Some("android"))]);
    assert_eq!(w.bar[1].icon.as_deref(), Some("device-mobile"));
}

#[test]
fn a_game_with_no_split_to_show_has_no_where_hours() {
    let mut inp = input();
    inp.live = None;
    inp.game.played_hours = 5.0;
    inp.copies[0].hours = 5.0;
    inp.sessions = vec![sess(1, "20:00", 300.0, "PC", SessionKind::Recorded)];
    assert!(build(&inp).overview.where_hours.is_none());
}

fn ach(id: &str, unlocked: bool, pct: f64, on: Option<i64>) -> Achievement {
    Achievement { id: id.into(), name: Some(id.to_uppercase()), unlocked, global_percent: Some(pct), unlocked_on: on.map(|d| today() - Duration::days(d)) }
}

#[test]
fn the_overview_summarises_achievements_and_none_hides_it() {
    let mut inp = input();
    let list = vec![ach("a", true, 80.0, Some(9)), ach("b", true, 2.5, Some(5)), ach("c", true, 40.0, Some(1)), ach("d", true, 60.0, Some(30)), ach("e", true, 70.0, None), ach("f", false, 1.0, None)];
    inp.achievements = Some(CardAchievements { total: 6, unlocked: 5, last_unlocked: None, list, source: "Steam".into() });
    let a = build(&inp).overview.achievements.unwrap();
    assert_eq!((a.earned, a.total, a.line.as_str(), a.see_all_label.as_str()), (5, 6, "5 / 6", "See all 6"));
    assert_eq!(a.latest.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["c", "b", "a"]);
    assert_eq!(a.rarest.as_ref().map(|l| (l.id.as_str(), l.rarest)), Some(("b", true)));
    assert_eq!(a.all.len(), 6);
    assert_eq!(a.all.iter().filter(|l| l.rarest).count(), 1);
    assert_eq!(a.all.last().map(|l| (l.id.as_str(), l.unlocked)), Some(("f", false)));
    inp.achievements = Some(CardAchievements::default());
    assert!(build(&inp).overview.achievements.is_none());
    inp.achievements = None;
    assert!(build(&inp).overview.achievements.is_none());
    inp.achievements = Some(CardAchievements { total: 4, unlocked: 1, ..Default::default() });
    inp.achievements_on = false;
    assert!(build(&inp).overview.achievements.is_none());
}

#[test]
fn details_name_the_provider_of_the_about_rows_and_hide_empty_ones() {
    let mut inp = input();
    inp.details = CardDetails { genres: vec!["RPG".into()], source: Some("Epic".into()), ..Default::default() };
    inp.copies[0].store = "Epic".into();
    let d = build(&inp).details;
    assert_eq!(d.sections.about.source_label.as_deref(), Some("Details from Epic"));
    assert_eq!(d.sections.about.rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["Genres"]);
    assert_eq!(d.source_line, "Details from Epic.");
    inp.details = CardDetails::default();
    let a = build(&inp).details.sections.about;
    assert!(a.rows.is_empty() && a.source_label.is_none() && a.can_look_up);
    assert_eq!(a.empty_line.as_deref(), Some("Epic doesn't share developer, genres or release date for this game."));
}

#[test]
fn the_computer_section_names_store_launcher_and_folder() {
    let mut inp = input();
    inp.game.install = Some(CardInstall { source: "Heroic".into(), store: "Epic".into(), folder: Some("ZenlessZoneZero".into()) });
    let c = build(&inp).details.sections.computer;
    assert_eq!((c.installed, c.store.as_deref(), c.launcher.as_deref(), c.folder.as_deref()), (true, Some("Epic"), Some("Heroic"), Some("ZenlessZoneZero")));
    assert_eq!(c.summary, "Installed · Heroic · ZenlessZoneZero");
    inp.game.install = None;
    let c = build(&inp).details.sections.computer;
    assert_eq!((c.installed, c.summary.as_str(), c.launcher), (false, "Not installed", None));
}

fn candidate(appid: &str, name: &str, in_days: Option<i64>, today: NaiveDate) -> ReleaseCandidate {
    ReleaseCandidate { appid: appid.into(), name: name.into(), day: in_days.map(|d| today + chrono::Duration::days(d)) }
}

#[test]
fn before_a_release_lists_upcoming_games_soonest_first_with_a_verdict() {
    let mut inp = input();
    inp.plan = plan_of(&[("1", 14.0, None)]);
    let t = inp.today;
    inp.release.wishlist = vec![candidate("b", "Later", Some(60), t), candidate("n", "Nodate", None, t), candidate("a", "Soon", Some(2), t), candidate("p", "Past", Some(-3), t)];
    let r = build(&inp).overview.plan.unwrap().release.unwrap();
    assert_eq!(r.options.iter().map(|o| (o.name.as_str(), o.pickable)).collect::<Vec<_>>(), [("Soon", true), ("Later", true), ("Nodate", false)]);
    assert_eq!(r.options[0].when_label, "In 2 days");
    assert_eq!(r.options[0].verdict.as_ref().unwrap().tone, Tone::Late);
    assert_eq!(r.options[1].verdict.as_ref().unwrap().tone, Tone::Good);
    assert_eq!((r.options[2].date_label.as_str(), r.options[2].when_label.as_str(), r.options[2].verdict.is_none()), ("No date yet", "On your wishlist", true));
    assert!(r.chosen.is_none());
}

#[test]
fn a_chosen_release_has_a_track_a_moved_note_and_loses_its_date_gracefully() {
    let mut inp = input();
    inp.plan = plan_of(&[("1", 14.0, Some(30.0))]);
    let t = inp.today;
    inp.release.wishlist = vec![candidate("w", "Witcher 4", Some(30), t)];
    inp.release.linked = Some("w".into());
    inp.release.moved = Some((t + chrono::Duration::days(10), t + chrono::Duration::days(30)));
    let c = build(&inp).overview.plan.unwrap().release.unwrap().chosen.unwrap();
    assert_eq!((c.title.as_str(), c.sub.as_str(), c.has_date), ("Before Witcher 4", "in 30 days", true));
    let track = c.track.unwrap();
    assert!(!track.late && (track.end_fraction - 1.0).abs() < 1e-9 && track.done_fraction < 1.0, "{track:?}");
    assert!(c.moved.unwrap().text.ends_with(". Finish by moved with it."));
    inp.release.wishlist = vec![candidate("w", "Witcher 4", None, t)];
    let c = build(&inp).overview.plan.unwrap().release.unwrap().chosen.unwrap();
    assert_eq!((c.sub.as_str(), c.has_date, c.track.is_none(), c.moved.is_none()), ("Witcher 4 has no date now", false, true, true));
    assert_eq!(c.title, c.date_label);
}
