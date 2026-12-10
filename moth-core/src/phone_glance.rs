//! What the phone shows outside Moth (G2): the home-screen widget's snapshot and the ongoing "Playing"
//! line while a game played on the phone is in front. Plain data in, plain data out. The lines for games
//! another device records ride in the same plan (`playing_elsewhere`).
//!
//! Rust writes the snapshot (`Glance`) as JSON into the data folder whenever the phone records play or
//! syncs (`src-tauri/src/phone_glance.rs`); the Kotlin widget only reads and shows it. The background job
//! has no Rust app running, so it asks the Rust library through one JNI call (`note`) what the line says.
//! See src-tauri/README.md "Phone widget and playing line".

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::format::fh;
use crate::i18n::{tr, tr_with, Lang};
use crate::phone_usage::{merge_events, UsageEvent, UsageKind, MERGE_GAP_MS};
use crate::tonight_view::{week_hours, TonightInput, TonightView};

/// The snapshot's file name in the data folder.
pub const FILE: &str = "phone_glance.json";
/// Bumped when the shape changes; Kotlin shows "Open Moth" for a version it does not know.
pub const VERSION: u32 = 1;
/// The line's notification id; the timer's lines are `phone_timer::ONGOING_ID` and `QUESTION_ID`.
pub const NOTE_ID: i32 = 7103;
/// The line's notification channel, low importance (no sound, no pop-up).
pub const CHANNEL_ID: &str = "playing_on_phone";
/// A game in front for longer than this without a pause is not believed (a pause Android never logged).
pub const ONGOING_MAX_MS: i64 = 6 * 3_600_000;
/// While a game is in front the background job looks again after this long, so the line goes soon after play stops.
pub const RECHECK_MS: i64 = 2 * 60_000;
/// How far back the background job reads usage events for the line.
pub const LOOK_BACK_MS: i64 = ONGOING_MAX_MS;
/// A snapshot older than this is made again by the periodic job, so the week and the pick follow the clock.
pub const REFRESH_AFTER_MS: i64 = 60 * 60_000;
/// The slot Tonight opens on when nothing was picked this evening ("1 hour"), as `Picks.tsx` does.
const DEFAULT_SLOT: usize = 1;

/// The widget's words and numbers, already translated. Kotlin reads every field as it is.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Glance {
    pub version: u32,
    pub made_at_ms: i64,
    /// The local day it was made for (ISO), so a snapshot from yesterday is made again.
    pub day: String,
    /// "Tonight"
    pub tonight: String,
    /// Tonight's pick; `None` when there is nothing to pick.
    pub game: Option<String>,
    /// "About 1h today · Keep going", or why there is no pick.
    pub line: String,
    /// "This week"
    pub week: String,
    /// "9.5h"
    pub week_hours: String,
    /// "of 14h played", or "played · 2 nights left" with goals off, as on Tonight.
    pub week_of: String,
    /// The week's hours against the weekly goal, 0-100; `None` with goals off.
    pub week_percent: Option<u32>,
    pub playing: Playing,
}

/// What the background job needs for the "Playing" line.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Playing {
    /// The "Recording note" switch (`notify_recording`, on out of the box).
    pub on: bool,
    pub channel_name: String,
    pub channel_description: String,
    /// The line's second row.
    pub text: String,
    /// Mapped package -> the line's title ("Playing Genshin Impact").
    pub titles: BTreeMap<String, String>,
    pub look_back_ms: i64,
    /// What the last look kept, so the next one reads only from `read_from_ms`; absent before the first look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_look: Option<LastLook>,
}

/// The events the next look still needs from before its read, and where that read starts.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct LastLook {
    /// Kotlin reads usage events from the later of this and `look_back_ms` ago.
    pub read_from_ms: i64,
    /// The mapped games' events that can still change a later look, oldest first.
    pub kept: Vec<KeptEvent>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct KeptEvent {
    pub package: String,
    pub at_ms: i64,
    pub resumed: bool,
}

/// The phone-side facts that are not in Tonight's view.
pub struct PlayingIn<'a> {
    pub on: bool,
    /// `(package, game name)` for every app paired with a library game.
    pub games: &'a [(String, String)],
}

/// The snapshot for Tonight's input and the view built from it.
pub fn glance(inp: &TonightInput, view: &TonightView, playing: &PlayingIn, made_at_ms: i64) -> Glance {
    let lang = inp.lang;
    let slots = &view.picks.slots;
    let slot = view.picks.chosen.map(|c| c as usize).and_then(|c| slots.get(c)).or_else(|| slots.get(DEFAULT_SLOT)).or_else(|| slots.first());
    let pick = slot.and_then(|s| s.picks.first().map(|p| (s, p)));
    let (game, line) = match pick {
        Some((s, p)) => (Some(p.name.clone()), format!("{} · {}", tr_with(lang, "About {} today", &[&fh(s.hours)]), p.tag)),
        None => (None, view.picks.empty_note.clone().unwrap_or_else(|| tr(lang, "Nothing to pick from yet. Put a game in the queue or start one."))),
    };
    let hours = week_hours(inp);
    let week_percent = (inp.goals_on && inp.goal_hours > 0.0).then(|| ((hours / inp.goal_hours) * 100.0).round().clamp(0.0, 100.0) as u32);
    Glance {
        version: VERSION,
        made_at_ms,
        day: inp.today.to_string(),
        tonight: tr(lang, "Today"),
        game,
        line,
        week: tr(lang, "This week"),
        week_hours: view.week.total_label.clone(),
        week_of: view.week.of_label.clone(),
        week_percent,
        playing: playing_copy(lang, playing),
    }
}

fn playing_copy(lang: Lang, p: &PlayingIn) -> Playing {
    Playing {
        on: p.on,
        channel_name: tr(lang, "Game on this phone"),
        channel_description: tr(lang, "Shown while a game you play on this phone is open."),
        text: tr(lang, "Recorded from this phone's app use."),
        titles: p.games.iter().map(|(package, name)| (package.clone(), tr_with(lang, "Playing {}", &[name]))).collect(),
        look_back_ms: LOOK_BACK_MS,
        last_look: None,
    }
}

/// Whether the periodic job should make the snapshot again: none yet, another version, another day, or old.
pub fn needs_refresh(g: Option<&Glance>, now_ms: i64, today: &str) -> bool {
    g.is_none_or(|g| g.version != VERSION || g.day != today || now_ms - g.made_at_ms >= REFRESH_AFTER_MS || now_ms < g.made_at_ms)
}

/// A game in front now: its package and when this stretch of play began.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct InFront {
    pub package: String,
    pub since_ms: i64,
}

/// The game in front at `now_ms` among `events`, if any: a resume with no pause after it. A pause and a
/// resume less than `MERGE_GAP_MS` apart (an ad, a dialog) keep the earlier start, as the session fold does.
/// When two look open, the one resumed last is in front.
pub fn in_front(events: &[UsageEvent], now_ms: i64) -> Option<InFront> {
    struct Track {
        open: Option<i64>,
        resumed_at: i64,
        closed: Option<(i64, i64)>,
    }
    let mut by_package: BTreeMap<&str, Track> = BTreeMap::new();
    let ordered = merge_events(events.iter().filter(|e| e.at_ms <= now_ms).cloned().collect());
    for e in &ordered {
        let t = by_package.entry(e.package.as_str()).or_insert(Track { open: None, resumed_at: 0, closed: None });
        match e.kind {
            UsageKind::Resumed => {
                if t.open.is_none() {
                    t.open = Some(match t.closed {
                        Some((start, end)) if e.at_ms - end <= MERGE_GAP_MS => start,
                        _ => e.at_ms,
                    });
                }
                t.resumed_at = e.at_ms;
            }
            UsageKind::Paused => {
                if let Some(start) = t.open.take() {
                    t.closed = Some((start, e.at_ms));
                }
            }
        }
    }
    by_package
        .into_iter()
        .filter_map(|(package, t)| t.open.filter(|_| now_ms - t.resumed_at <= ONGOING_MAX_MS).map(|since| (t.resumed_at, InFront { package: package.to_string(), since_ms: since })))
        .max_by_key(|(resumed, f)| (*resumed, f.package.clone()))
        .map(|(_, f)| f)
}

/// One line as Android shows it: title, text and the chronometer's start.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: i32,
    pub title: String,
    pub text: String,
    pub since_ms: i64,
    /// Android removes the line when it is not shown again within this long; `None` keeps it until removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
}

/// What the background job does with the line.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct NotePlan {
    /// The line to show; `None` removes it.
    pub show: Option<Note>,
    pub channel_id: String,
    pub channel_name: String,
    pub channel_description: String,
    /// Look again after this long; `None` leaves it to the periodic job.
    pub recheck_ms: Option<i64>,
    /// The lines for games another of the person's devices is recording (`playing_elsewhere`); `None`
    /// leaves whatever is shown alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<crate::playing_elsewhere::ElsewherePlan>,
}

/// The line for the latest snapshot and the phone's recent usage events. No snapshot, the switch off or
/// a package Moth does not pair with a game: no line.
pub fn note(glance: Option<&Glance>, events: &[UsageEvent], now_ms: i64) -> NotePlan {
    let playing = glance.map(|g| g.playing.clone()).unwrap_or_default();
    let games: Vec<UsageEvent> = if playing.on { events.iter().filter(|e| playing.titles.contains_key(&e.package)).cloned().collect() } else { Vec::new() };
    let show = in_front(&games, now_ms).and_then(|f| Some(Note { id: NOTE_ID, title: playing.titles.get(&f.package)?.clone(), text: playing.text.clone(), since_ms: f.since_ms, timeout_ms: None }));
    NotePlan {
        recheck_ms: show.as_ref().map(|_| RECHECK_MS),
        show,
        channel_id: CHANNEL_ID.to_string(),
        channel_name: playing.channel_name,
        channel_description: playing.channel_description,
        elsewhere: None,
    }
}

/// How far before a look the next look starts reading again, so events Android logs a little late are still seen.
pub const LOOK_OVERLAP_MS: i64 = 5 * 60_000;

/// The `read_from_ms` that makes the next look read the whole `look_back_ms` (Kotlin reads from the later of the two).
pub const READ_ALL: i64 = 0;

/// One look at the line when Kotlin read the events from `read_from_ms` (the later of `Playing::last_look`'s
/// `read_from_ms` in the snapshot it read and `look_back_ms` ago) up to now: the plan `note` gives for every event
/// of the last `LOOK_BACK_MS`, and what the next look keeps. `None` to keep: no snapshot. The read is whole when it
/// covers `LOOK_BACK_MS` or starts no later than the `read_from_ms` of the `last_look` found here; otherwise a
/// rewrite or another look changed the snapshot after Kotlin read it, and the next look reads from `READ_ALL`.
pub fn note_since_last_look(glance: Option<&Glance>, read: &[UsageEvent], read_from_ms: i64, now_ms: i64) -> (NotePlan, Option<LastLook>) {
    let Some(g) = glance else { return (note(None, read, now_ms), None) };
    let from = now_ms - LOOK_BACK_MS;
    let titles = &g.playing.titles;
    let kept = g.playing.last_look.iter().flat_map(|l| &l.kept).map(|k| UsageEvent { package: k.package.clone(), at_ms: k.at_ms, kind: if k.resumed { UsageKind::Resumed } else { UsageKind::Paused } });
    let window = merge_events(kept.chain(read.iter().cloned()).filter(|e| e.at_ms >= from && e.at_ms <= now_ms && titles.contains_key(&e.package)).collect());
    let plan = note(glance, &window, now_ms);
    let whole = read_from_ms <= from || g.playing.last_look.as_ref().is_some_and(|l| read_from_ms <= l.read_from_ms);
    let next_from = if whole { now_ms - LOOK_OVERLAP_MS } else { READ_ALL };
    (plan, Some(LastLook { read_from_ms: next_from, kept: still_needed(&window, now_ms - LOOK_OVERLAP_MS) }))
}

/// The events up to `settled` (older ones are all logged by now) that a later look can still need: per game,
/// those from its last resume that starts a new stretch (no stretch open, and none paused within
/// `MERGE_GAP_MS`), since nothing before such a resume changes `in_front` after it; none for a game whose
/// last stretch ended more than `MERGE_GAP_MS` before `settled`, since its next resume starts afresh.
fn still_needed(window: &[UsageEvent], settled: i64) -> Vec<KeptEvent> {
    let mut by_package: BTreeMap<&str, Vec<&UsageEvent>> = BTreeMap::new();
    for e in window.iter().filter(|e| e.at_ms <= settled) {
        by_package.entry(e.package.as_str()).or_default().push(e);
    }
    let mut out: Vec<KeptEvent> = Vec::new();
    for events in by_package.into_values() {
        let (mut open, mut closed_end, mut cut) = (false, None::<i64>, 0);
        for (i, e) in events.iter().enumerate() {
            match e.kind {
                UsageKind::Resumed if !open => {
                    if closed_end.is_none_or(|end| e.at_ms - end > MERGE_GAP_MS) {
                        cut = i;
                    }
                    open = true;
                }
                UsageKind::Resumed => {}
                UsageKind::Paused if open => {
                    open = false;
                    closed_end = Some(e.at_ms);
                }
                UsageKind::Paused => {}
            }
        }
        if !open && closed_end.is_none_or(|end| end <= settled - MERGE_GAP_MS) {
            continue;
        }
        out.extend(events[cut..].iter().map(|e| KeptEvent { package: e.package.clone(), at_ms: e.at_ms, resumed: e.kind == UsageKind::Resumed }));
    }
    out.sort_by(|a, b| (a.at_ms, &a.package).cmp(&(b.at_ms, &b.package)));
    out
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use chrono::NaiveDate;

    use super::*;
    use crate::estimate::Estimate;
    use crate::glow::PullStatus;
    use crate::tonight_view::{build, ViewGame};

    fn game(id: &str, played: f64, total: f64) -> ViewGame {
        let estimate = Estimate { total, left: (total - played).max(0.0), low: total, high: total, basis: "HowLongToBeat main story".into(), step: None, length: Default::default(), source: Default::default() };
        ViewGame { appid: id.into(), name: id.to_uppercase(), store: "Steam".into(), played_hours: played, estimate: Some(estimate), days_quiet: Some(2), status: PullStatus::Other, pick_candidate: true, ..Default::default() }
    }

    fn input(lang: Lang) -> TonightInput {
        let today = NaiveDate::from_ymd_opt(2026, 9, 26).unwrap();
        TonightInput {
            lang,
            dlc: Vec::new(),
            today,
            hour: 21,
            minute: 14,
            goals_on: true,
            goal_hours: 14.0,
            lanes: 2,
            week_starts_sunday: false,
            games: vec![game("a", 30.0, 40.0), game("b", 0.0, 20.0)],
            queue: vec!["a".into(), "b".into()],
            live: None,
            elsewhere_appid: None,
            elsewhere_raw_appid: None,
            day_hours: BTreeMap::from([(today, 2.0), (today - chrono::Duration::days(1), 1.5), (today - chrono::Duration::days(9), 4.0)]),
            day_games: BTreeMap::new(),
            total_session_hours: 14.0,
            session_count: 10,
            last_played_appid: Some("a".into()),
            reminders: HashMap::new(),
            chosen_label: None,
            goals: Vec::new(),
            recent_hours_per_week: 0.0,
        }
    }

    fn games() -> Vec<(String, String)> {
        vec![("com.example.genshin".into(), "Genshin Impact".into())]
    }

    fn snapshot(inp: &TonightInput) -> Glance {
        glance(inp, &build(inp), &PlayingIn { on: true, games: &games() }, 1_000)
    }

    #[test]
    fn the_widget_shows_the_pick_tonight_opens_on_and_the_week_against_the_goal() {
        let inp = input(Lang::English);
        let view = build(&inp);
        let g = snapshot(&inp);
        let slot = &view.picks.slots[1];
        assert_eq!(g.game.as_deref(), Some(slot.picks[0].name.as_str()));
        assert_eq!(g.line, format!("About 1h today · {}", slot.picks[0].tag));
        assert_eq!((g.tonight.as_str(), g.week.as_str(), g.week_hours.as_str(), g.week_of.as_str()), ("Today", "This week", "3.5h", "of 14h played"));
        assert_eq!(g.week_percent, Some(25));
        assert_eq!((g.day.as_str(), g.version, g.made_at_ms), ("2026-09-26", VERSION, 1_000));
        assert_eq!(g.playing.titles["com.example.genshin"], "Playing Genshin Impact");
    }

    #[test]
    fn a_slot_picked_this_evening_wins_and_goals_off_hides_the_bar() {
        let mut inp = input(Lang::English);
        inp.chosen_label = Some("3+ hours".into());
        inp.goals_on = false;
        let g = snapshot(&inp);
        assert!(g.line.starts_with("About 3.5h today · "), "{}", g.line);
        assert_eq!(g.week_percent, None);
        assert!(g.week_of.starts_with("played · "), "{}", g.week_of);
    }

    #[test]
    fn nothing_to_pick_says_so_and_a_full_week_stops_at_one_hundred() {
        let mut inp = input(Lang::English);
        inp.games.clear();
        inp.queue.clear();
        inp.goal_hours = 2.0;
        let g = snapshot(&inp);
        assert_eq!(g.game, None);
        assert_eq!(g.line, "Nothing to pick from yet. Put a game in the queue or start one.");
        assert_eq!(g.week_percent, Some(100));
    }

    #[test]
    fn the_words_follow_the_language() {
        let g = snapshot(&input(Lang::German));
        assert_eq!((g.tonight.as_str(), g.week.as_str()), ("Heute", "Diese Woche"));
        assert_ne!(g.playing.channel_name, "Game on this phone");
        assert!(!g.line.starts_with("About"), "{}", g.line);
    }

    #[test]
    fn the_snapshot_is_made_again_when_missing_old_or_from_another_day() {
        let g = snapshot(&input(Lang::English));
        assert!(needs_refresh(None, 5_000, "2026-09-26"));
        assert!(!needs_refresh(Some(&g), 1_000 + REFRESH_AFTER_MS - 1, "2026-09-26"));
        assert!(needs_refresh(Some(&g), 1_000 + REFRESH_AFTER_MS, "2026-09-26"));
        assert!(needs_refresh(Some(&g), 2_000, "2026-09-27"));
        assert!(needs_refresh(Some(&g), 500, "2026-09-26"), "a clock set back");
        assert!(needs_refresh(Some(&Glance { version: VERSION + 1, ..g }), 2_000, "2026-09-26"));
    }

    #[test]
    fn the_snapshot_reads_back_as_written() {
        let g = snapshot(&input(Lang::English));
        let back: Glance = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(back, g);
    }

    fn ev(package: &str, at_ms: i64, kind: UsageKind) -> UsageEvent {
        UsageEvent { package: package.into(), at_ms, kind }
    }

    const MIN: i64 = 60_000;

    #[test]
    fn a_resume_with_no_pause_after_it_is_in_front() {
        let events = [ev("g", 10 * MIN, UsageKind::Resumed)];
        assert_eq!(in_front(&events, 52 * MIN), Some(InFront { package: "g".into(), since_ms: 10 * MIN }));
        let stopped = [ev("g", 10 * MIN, UsageKind::Resumed), ev("g", 50 * MIN, UsageKind::Paused)];
        assert_eq!(in_front(&stopped, 52 * MIN), None);
        assert_eq!(in_front(&[], 52 * MIN), None);
    }

    #[test]
    fn a_short_break_keeps_the_start_and_a_long_one_starts_again() {
        let short = [ev("g", 0, UsageKind::Resumed), ev("g", 30 * MIN, UsageKind::Paused), ev("g", 30 * MIN + 20_000, UsageKind::Resumed)];
        assert_eq!(in_front(&short, 40 * MIN).unwrap().since_ms, 0);
        let long = [ev("g", 0, UsageKind::Resumed), ev("g", 30 * MIN, UsageKind::Paused), ev("g", 35 * MIN, UsageKind::Resumed)];
        assert_eq!(in_front(&long, 40 * MIN).unwrap().since_ms, 35 * MIN);
    }

    #[test]
    fn a_resume_never_paused_for_hours_is_not_believed_and_future_events_are_ignored() {
        let events = [ev("g", 0, UsageKind::Resumed)];
        assert!(in_front(&events, ONGOING_MAX_MS).is_some());
        assert_eq!(in_front(&events, ONGOING_MAX_MS + 1), None);
        let later = [ev("g", 10 * MIN, UsageKind::Resumed), ev("g", 20 * MIN, UsageKind::Paused)];
        assert_eq!(in_front(&later, 15 * MIN).unwrap().since_ms, 10 * MIN, "the pause has not happened yet");
    }

    #[test]
    fn of_two_open_games_the_last_resumed_is_in_front() {
        let events = [ev("a", 0, UsageKind::Resumed), ev("b", 5 * MIN, UsageKind::Resumed)];
        assert_eq!(in_front(&events, 6 * MIN).unwrap().package, "b");
    }

    #[test]
    fn the_line_names_the_game_counts_from_its_start_and_asks_to_look_again() {
        let g = snapshot(&input(Lang::English));
        let events = [ev("com.example.genshin", 10 * MIN, UsageKind::Resumed), ev("com.other.app", 11 * MIN, UsageKind::Resumed)];
        let plan = note(Some(&g), &events, 52 * MIN);
        let show = plan.show.expect("a line");
        assert_eq!((show.id, show.title.as_str(), show.since_ms), (NOTE_ID, "Playing Genshin Impact", 10 * MIN));
        assert_eq!(show.text, "Recorded from this phone's app use.");
        assert_eq!((plan.channel_id.as_str(), plan.channel_name.as_str(), plan.recheck_ms), (CHANNEL_ID, "Game on this phone", Some(RECHECK_MS)));
    }

    #[test]
    fn no_line_with_the_switch_off_no_snapshot_or_play_stopped() {
        let mut g = snapshot(&input(Lang::English));
        let events = [ev("com.example.genshin", 10 * MIN, UsageKind::Resumed)];
        assert!(note(None, &events, 52 * MIN).show.is_none());
        let stopped = [ev("com.example.genshin", 10 * MIN, UsageKind::Resumed), ev("com.example.genshin", 50 * MIN, UsageKind::Paused)];
        let plan = note(Some(&g), &stopped, 52 * MIN);
        assert_eq!((plan.show, plan.recheck_ms), (None, None));
        g.playing.on = false;
        assert!(note(Some(&g), &events, 52 * MIN).show.is_none());
    }

    const G: &str = "com.example.genshin";
    const S: &str = "com.example.starrail";
    const OTHER: &str = "com.other.app";
    const H: i64 = 60 * MIN;
    const SEC: i64 = 1_000;

    fn two_games() -> Glance {
        let inp = input(Lang::English);
        let games = vec![(G.to_string(), "Genshin Impact".to_string()), (S.to_string(), "Star Rail".to_string())];
        glance(&inp, &build(&inp), &PlayingIn { on: true, games: &games }, 0)
    }

    /// Where Kotlin reads from: the later of `look_back_ms` ago and the last look's `read_from_ms`.
    fn kotlin_from(g: &Glance, now: i64) -> i64 {
        g.playing.last_look.as_ref().map_or(now - g.playing.look_back_ms, |l| l.read_from_ms.max(now - g.playing.look_back_ms))
    }

    /// What Kotlin reads: from `kotlin_from` up to now (exclusive).
    fn kotlin_read(timeline: &[UsageEvent], g: &Glance, now: i64) -> Vec<UsageEvent> {
        let from = kotlin_from(g, now);
        timeline.iter().filter(|e| e.at_ms >= from && e.at_ms < now).cloned().collect()
    }

    /// One look: the line's `(since, title)`, the events read, the events a full read would have read.
    type LookSeen = (Option<(i64, String)>, usize, usize);

    /// Runs the looks one after another as the phone would, checks each against a full `LOOK_BACK_MS` read, and
    /// answers each look's `(since, title)` and how many events it read against the full read.
    fn looks_match_a_full_read(timeline: &[UsageEvent], looks: &[i64]) -> Vec<LookSeen> {
        let base = two_games();
        let mut g = base.clone();
        let mut out = Vec::new();
        for &now in looks {
            let read = kotlin_read(timeline, &g, now);
            let full: Vec<UsageEvent> = timeline.iter().filter(|e| e.at_ms >= now - LOOK_BACK_MS && e.at_ms < now).cloned().collect();
            let (plan, keep) = note_since_last_look(Some(&g), &read, kotlin_from(&g, now), now);
            assert_eq!(plan, note(Some(&base), &full, now), "look at {now} ms");
            out.push((plan.show.map(|s| (s.since_ms, s.title)), read.len(), full.len()));
            let back: Glance = serde_json::from_str(&serde_json::to_string(&Glance { playing: Playing { last_look: keep, ..g.playing.clone() }, ..g.clone() }).unwrap()).unwrap();
            g = back;
        }
        out
    }

    fn every(from: i64, to: i64, step: i64) -> Vec<i64> {
        (0..).map(|i| from + i * step).take_while(|t| *t <= to).collect()
    }

    #[test]
    fn a_stretch_started_before_the_last_look_keeps_its_start_while_rechecks_read_minutes_not_hours() {
        let timeline = [ev(G, 10 * MIN, UsageKind::Resumed), ev(OTHER, 11 * MIN, UsageKind::Resumed)];
        let looks = looks_match_a_full_read(&timeline, &every(12 * MIN, 3 * H, RECHECK_MS));
        assert!(looks.iter().all(|(show, _, _)| *show == Some((10 * MIN, "Playing Genshin Impact".to_string()))));
        // From the look that comes more than `LOOK_OVERLAP_MS` after both events, a look reads none of them again.
        assert!(looks.iter().skip(4).all(|(_, read, _)| *read == 0), "later looks read only since the last one: {looks:?}");
        assert!(looks.iter().all(|(_, _, full)| *full == 2));
    }

    #[test]
    fn a_pause_and_resume_within_the_merge_gap_before_the_last_look_keeps_the_first_start() {
        let timeline = [
            ev(G, 0, UsageKind::Resumed),
            ev(G, 14 * MIN, UsageKind::Paused),
            ev(G, 14 * MIN + 40 * SEC, UsageKind::Resumed),
            ev(G, 31 * MIN, UsageKind::Paused),
            ev(G, 31 * MIN + 30 * SEC, UsageKind::Resumed),
        ];
        let looks = looks_match_a_full_read(&timeline, &[10 * MIN, 20 * MIN, 30 * MIN, 32 * MIN, 34 * MIN, 50 * MIN]);
        assert!(looks.iter().all(|(show, _, _)| show.as_ref().map(|s| s.0) == Some(0)), "{looks:?}");
    }

    #[test]
    fn a_pause_longer_than_the_merge_gap_starts_again_and_stopping_hides_the_line() {
        let timeline = [ev(G, 0, UsageKind::Resumed), ev(G, 14 * MIN, UsageKind::Paused), ev(G, 16 * MIN, UsageKind::Resumed), ev(G, 40 * MIN, UsageKind::Paused)];
        let looks = looks_match_a_full_read(&timeline, &every(2 * MIN, 50 * MIN, RECHECK_MS));
        let since: Vec<Option<i64>> = looks.iter().map(|(show, _, _)| show.as_ref().map(|s| s.0)).collect();
        assert_eq!(since[5], Some(0));
        assert_eq!(since[8], Some(16 * MIN));
        assert_eq!(since[20], None);
    }

    #[test]
    fn an_app_switch_names_the_game_in_front_and_a_quick_switch_back_keeps_the_start() {
        let timeline = [
            ev(G, 0, UsageKind::Resumed),
            ev(G, 6 * MIN, UsageKind::Paused),
            ev(S, 6 * MIN, UsageKind::Resumed),
            ev(S, 20 * MIN, UsageKind::Paused),
            ev(G, 20 * MIN + 10 * SEC, UsageKind::Resumed),
            ev(G, 30 * MIN, UsageKind::Paused),
            ev(OTHER, 30 * MIN, UsageKind::Resumed),
            ev(OTHER, 30 * MIN + 30 * SEC, UsageKind::Paused),
            ev(G, 30 * MIN + 30 * SEC, UsageKind::Resumed),
        ];
        let looks = looks_match_a_full_read(&timeline, &every(MIN, 40 * MIN, RECHECK_MS));
        let shown = |at: usize| looks[at].0.clone();
        assert_eq!(shown(0), Some((0, "Playing Genshin Impact".into())));
        assert_eq!(shown(5), Some((6 * MIN, "Playing Star Rail".into())));
        assert_eq!(shown(12), Some((20 * MIN + 10 * SEC, "Playing Genshin Impact".into())));
        assert_eq!(shown(18), Some((20 * MIN + 10 * SEC, "Playing Genshin Impact".into())), "a 30 s visit to another app keeps the start");
    }

    #[test]
    fn a_late_look_and_a_marathon_past_the_look_back_still_match_the_full_read() {
        let mut timeline = vec![ev(G, 0, UsageKind::Resumed)];
        for k in 1..10 {
            timeline.push(ev(G, k * 50 * MIN, UsageKind::Paused));
            timeline.push(ev(G, k * 50 * MIN + 20 * SEC, UsageKind::Resumed));
        }
        let mut looks = every(2 * MIN, 9 * H, RECHECK_MS);
        looks.extend([10 * H, 17 * H]);
        let out = looks_match_a_full_read(&timeline, &looks);
        assert!(out.iter().any(|(show, _, _)| show.as_ref().is_some_and(|s| s.0 > 0)), "the full read loses the start after 6 h, and so does this");
        let late = looks_match_a_full_read(&timeline, &[10 * MIN, 3 * H, 3 * H + 2 * MIN]);
        assert_eq!(late[1].0.as_ref().map(|s| s.0), Some(0));
    }

    #[test]
    fn random_play_gives_the_same_line_as_the_full_read_at_every_look() {
        let mut seed: u64 = 0x5eed;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..300 {
            let mut timeline = Vec::new();
            let mut t = 0;
            for _ in 0..(5 + next(40)) {
                t += [10 * SEC, 40 * SEC, 70 * SEC, 5 * MIN, 40 * MIN, 3 * H][next(6) as usize] + next(20) as i64 * SEC;
                let package = [G, S, OTHER][next(3) as usize];
                timeline.push(ev(package, t, if next(2) == 0 { UsageKind::Resumed } else { UsageKind::Paused }));
            }
            let mut looks = Vec::new();
            let mut at = next(10) as i64 * MIN;
            while at < t + 8 * H {
                at += [30 * SEC, RECHECK_MS, RECHECK_MS, 15 * MIN, 2 * H][next(5) as usize];
                looks.push(at);
            }
            looks_match_a_full_read(&timeline, &looks);
        }
    }

    #[test]
    fn a_snapshot_without_a_last_look_reads_as_before_and_one_with_it_reads_back() {
        let g = two_games();
        let mut text: serde_json::Value = serde_json::to_value(&g).unwrap();
        assert!(text["playing"].get("last_look").is_none(), "nothing is written before the first look");
        text["playing"].as_object_mut().unwrap().remove("last_look");
        assert_eq!(serde_json::from_value::<Glance>(text).unwrap().playing.last_look, None);
        let resumed = [ev(G, 10 * MIN, UsageKind::Resumed)];
        let (_, keep) = note_since_last_look(Some(&g), &resumed, 20 * MIN - LOOK_BACK_MS, 20 * MIN);
        let keep = keep.expect("kept");
        assert_eq!(keep.read_from_ms, 20 * MIN - LOOK_OVERLAP_MS, "a 6 h read on a snapshot without last_look is whole");
        assert_eq!(keep.kept, vec![KeptEvent { package: G.into(), at_ms: 10 * MIN, resumed: true }]);
        let (_, short) = note_since_last_look(Some(&g), &[], 15 * MIN, 20 * MIN);
        assert_eq!(short.expect("kept").read_from_ms, READ_ALL, "a short read on a snapshot without last_look has the next one read 6 h");
        let g = Glance { playing: Playing { last_look: Some(keep), ..g.playing.clone() }, ..g };
        let (_, keep) = note_since_last_look(Some(&g), &[], 20 * MIN - LOOK_OVERLAP_MS, 22 * MIN);
        assert_eq!(keep.expect("kept").read_from_ms, 22 * MIN - LOOK_OVERLAP_MS, "looks read only since the last one");
        assert_eq!(note_since_last_look(None, &[], 0, 20 * MIN).1, None);
    }

    #[test]
    fn a_snapshot_rewritten_between_the_read_and_the_look_brings_the_line_back_at_the_next_look() {
        let timeline = [ev(G, 10 * MIN, UsageKind::Resumed), ev(OTHER, 11 * MIN, UsageKind::Resumed)];
        let mut g = two_games();
        let look = |saw: &Glance, sees: &Glance, now: i64| {
            let read = kotlin_read(&timeline, saw, now);
            let (plan, keep) = note_since_last_look(Some(sees), &read, kotlin_from(saw, now), now);
            let next: Glance = serde_json::from_str(&serde_json::to_string(&Glance { playing: Playing { last_look: keep, ..sees.playing.clone() }, ..sees.clone() }).unwrap()).unwrap();
            (plan, read.len(), next)
        };
        for now in every(12 * MIN, 30 * MIN, RECHECK_MS) {
            let (plan, _, next) = look(&g, &g, now);
            assert_eq!(plan.show.map(|s| s.since_ms), Some(10 * MIN));
            g = next;
        }
        assert!(g.playing.last_look.as_ref().is_some_and(|l| l.read_from_ms == 30 * MIN - LOOK_OVERLAP_MS));
        // Kotlin reads with that `read_from_ms`; before Rust looks, a rename rewrites the snapshot without `last_look`.
        let mut rewritten = Glance { playing: Playing { last_look: None, ..g.playing.clone() }, ..g.clone() };
        rewritten.playing.titles.insert(G.into(), "Playing Genshin".into());
        let (plan, read, next) = look(&g, &rewritten, 32 * MIN);
        assert_eq!((plan.show, read), (None, 0), "this look read only the last minutes and has no kept events");
        assert_eq!(next.playing.last_look.as_ref().map(|l| l.read_from_ms), Some(READ_ALL));
        g = next;
        for (i, now) in every(34 * MIN, 50 * MIN, RECHECK_MS).into_iter().enumerate() {
            let full: Vec<UsageEvent> = timeline.iter().filter(|e| e.at_ms >= now - LOOK_BACK_MS && e.at_ms < now).cloned().collect();
            let (plan, read, next) = look(&g, &g, now);
            assert_eq!(plan, note(Some(&rewritten), &full, now), "look at {now} ms");
            assert_eq!(plan.show.map(|s| (s.since_ms, s.title)), Some((10 * MIN, "Playing Genshin".to_string())));
            assert_eq!(read, if i == 0 { 2 } else { 0 }, "one 6 h read, then short reads again");
            g = next;
        }
    }

    #[test]
    fn two_looks_that_read_before_one_rewrite_leave_the_next_look_a_full_read() {
        let timeline = [ev(G, 10 * MIN, UsageKind::Resumed), ev(OTHER, 11 * MIN, UsageKind::Resumed)];
        let mut g = two_games();
        // One look: Kotlin reads with the snapshot `saw` and passes where it read from; Rust looks at the snapshot `sees`.
        let look = |saw: &Glance, sees: &Glance, now: i64| {
            let read = kotlin_read(&timeline, saw, now);
            let (plan, keep) = note_since_last_look(Some(sees), &read, kotlin_from(saw, now), now);
            let next: Glance = serde_json::from_str(&serde_json::to_string(&Glance { playing: Playing { last_look: keep, ..sees.playing.clone() }, ..sees.clone() }).unwrap()).unwrap();
            (plan, read.len(), next)
        };
        for now in every(12 * MIN, 30 * MIN, RECHECK_MS) {
            g = look(&g, &g, now).2;
        }
        let mut rewritten = Glance { playing: Playing { last_look: None, ..g.playing.clone() }, ..g.clone() };
        rewritten.playing.titles.insert(G.into(), "Playing Genshin".into());
        // The `moth-playing` worker and the periodic job both read `g` (from 25 minutes); a rename then drops `last_look`.
        let (first, _, after_first) = look(&g, &rewritten, 32 * MIN);
        let (second, _, after_both) = look(&g, &after_first, 32 * MIN + 5);
        assert_eq!((first.show, second.show), (None, None), "neither short read has the game's resume");
        assert_eq!(after_first.playing.last_look.as_ref().map(|l| l.read_from_ms), Some(READ_ALL));
        assert_eq!(after_both.playing.last_look.as_ref().map(|l| l.read_from_ms), Some(READ_ALL), "the second look keeps the first one's full-read marker");
        let mut next_g = after_both;
        for (i, now) in every(34 * MIN, 50 * MIN, RECHECK_MS).into_iter().enumerate() {
            let full: Vec<UsageEvent> = timeline.iter().filter(|e| e.at_ms >= now - LOOK_BACK_MS && e.at_ms < now).cloned().collect();
            let (plan, read, next) = look(&next_g, &next_g, now);
            assert_eq!(plan, note(Some(&rewritten), &full, now), "look at {now} ms");
            assert_eq!(plan.show.map(|s| (s.since_ms, s.title)), Some((10 * MIN, "Playing Genshin".to_string())), "look at {now} ms");
            assert_eq!(read, if i == 0 { 2 } else { 0 }, "one 6 h read, then short reads again");
            next_g = next;
        }
        // The other order: a look that read after the rewrite (6 h, no `last_look`) reaches Rust first; the short read
        // from before the rewrite starts before that look's `read_from_ms`, so it is whole and keeps the line.
        let (full_first, read, after_full) = look(&rewritten, &rewritten, 32 * MIN);
        assert_eq!((full_first.show.map(|s| s.since_ms), read), (Some(10 * MIN), 2));
        let (late_short, _, after) = look(&g, &after_full, 32 * MIN + 5);
        assert_eq!(late_short.show.map(|s| s.since_ms), Some(10 * MIN));
        assert_eq!(after.playing.last_look.map(|l| l.read_from_ms), Some(32 * MIN + 5 - LOOK_OVERLAP_MS));
    }
}
