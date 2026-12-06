//! "Your first three": a nearly finished game, a short installed one and one
//! close to what the player loves, each with a one-line reason.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

use super::cases::Case;
use super::{number_word, thousands, CardIn, FirstRunInput};
use crate::format::fh;
use crate::i18n::{day_phrase, tr, tr_with, DatePrep, Lang};
use crate::plan::{plan, PlanGame, DEFAULT_LANES};
use crate::planner::wishlist_taste_match_pct;

/// Nearly done means over 80% of the way and not yet finished, here and in the reveal.
pub const NEARLY_DONE_ABOVE: f64 = 0.8;

pub(crate) fn is_nearly_done(progress: f64) -> bool {
    progress > NEARLY_DONE_ABOVE && progress < 1.0
}
pub const ALTERNATES: usize = 3;
pub const PICKS_MAX: usize = 3;
const FINISH_TONIGHT_HOURS: f64 = 2.0;
const EVENINGS_PER_WEEK: f64 = 4.0;
const MIN_LEFT_LABEL_HOURS: f64 = 0.1;
const ESTIMATING: &str = "Estimating…";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunSlot"))]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    NearlyDone,
    ShortAndInstalled,
    ClosestToWhatYouLove,
    /// Fills the remaining places when no store gave any play time.
    InstalledAndWaiting,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunPick"))]
pub struct Pick {
    pub appid: String,
    pub name: String,
    pub slot: Slot,
    pub tag: String,
    pub left_hours: Option<f64>,
    /// "~1.6h left", "~4h" or "Estimating…".
    pub left_label: String,
    pub source_line: String,
    pub why: String,
    /// Swap candidates for this slot, best first, each with its own time, source line and reason.
    pub alternates: Vec<Candidate>,
}

/// A game Swap can bring into a slot: a pick without the list of further candidates.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunCandidate"))]
pub struct Candidate {
    pub appid: String,
    pub name: String,
    pub left_hours: Option<f64>,
    pub left_label: String,
    pub source_line: String,
    pub why: String,
}

fn candidate(lang: Lang, slot: Slot, c: &CardIn, genre_hours: &HashMap<String, f64>, hours_per_week: f64, today: NaiveDate) -> Candidate {
    let left = c.hours_left();
    Candidate {
        appid: c.id.clone(),
        name: c.name.clone(),
        left_hours: left,
        left_label: match (left, slot) {
            (None, _) => tr(lang, ESTIMATING),
            (Some(h), Slot::NearlyDone) => tr_with(lang, "~{} left", &[&fh(h.max(MIN_LEFT_LABEL_HOURS))]),
            (Some(h), _) => format!("~{}", fh(h.max(MIN_LEFT_LABEL_HOURS))),
        },
        source_line: source_line(lang, slot, c, today),
        why: why(lang, slot, c, genre_hours, hours_per_week),
    }
}

fn by_id<'a>(a: &&'a CardIn, b: &&'a CardIn) -> std::cmp::Ordering {
    a.id.cmp(&b.id)
}

fn nearly_done(cards: &[CardIn]) -> Vec<&CardIn> {
    let mut v: Vec<&CardIn> = cards.iter().filter(|c| c.progress().is_some_and(is_nearly_done)).collect();
    v.sort_by(|a, b| b.progress().partial_cmp(&a.progress()).unwrap_or(std::cmp::Ordering::Equal).then_with(|| by_id(a, b)));
    v
}

fn short_installed(cards: &[CardIn]) -> Vec<&CardIn> {
    let mut known: Vec<&CardIn> = cards.iter().filter(|c| c.installed && !c.started && c.length().is_some()).collect();
    known.sort_by(|a, b| a.hours_left().partial_cmp(&b.hours_left()).unwrap_or(std::cmp::Ordering::Equal).then_with(|| by_id(a, b)));
    known
}

fn closest<'a>(cards: &'a [CardIn], genre_hours: &HashMap<String, f64>) -> Vec<&'a CardIn> {
    let mut scored: Vec<(f64, &CardIn)> = cards.iter().filter(|c| !c.started).filter_map(|c| wishlist_taste_match_pct(genre_hours, &c.genres).filter(|p| *p > 0.0).map(|p| (p, c))).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.installed.cmp(&a.1.installed)).then_with(|| by_id(&a.1, &b.1)));
    scored.into_iter().map(|(_, c)| c).collect()
}

fn installed_waiting(cards: &[CardIn]) -> Vec<&CardIn> {
    let mut v: Vec<&CardIn> = cards.iter().filter(|c| c.installed && !c.started).collect();
    v.sort_by(|a, b| b.installed_on.cmp(&a.installed_on).then_with(|| by_id(a, b)));
    v
}

fn tag(lang: Lang, slot: Slot) -> String {
    tr(
        lang,
        match slot {
            Slot::NearlyDone => "Nearly done",
            Slot::ShortAndInstalled => "Short",
            Slot::ClosestToWhatYouLove => "Similar to your top games",
            Slot::InstalledAndWaiting => "Installed and waiting",
        },
    )
}

fn month_label(lang: Lang, date: NaiveDate, today: NaiveDate) -> String {
    let month = tr(lang, &date.format("%B").to_string());
    if date.year() == today.year() {
        month
    } else {
        tr_with(lang, "{} {}", &[&month, &date.year().to_string()])
    }
}

fn source_line(lang: Lang, slot: Slot, c: &CardIn, today: NaiveDate) -> String {
    match slot {
        Slot::NearlyDone => {
            let pct = (c.progress().unwrap_or(0.0) * 100.0 + 1e-9).floor() as i64;
            match c.last_played {
                Some(d) => {
                    let when = crate::i18n::in_month(lang, d.month(), (d.year() != today.year()).then_some(d.year())).unwrap_or_else(|| month_label(lang, d, today));
                    tr_with(lang, "{}% through · last played in {}", &[&pct.to_string(), &when])
                }
                None => tr_with(lang, "{}% through", &[&pct.to_string()]),
            }
        }
        Slot::ClosestToWhatYouLove if c.installed => tr(lang, "never started · installed"),
        Slot::ClosestToWhatYouLove => tr(lang, "never started"),
        Slot::ShortAndInstalled | Slot::InstalledAndWaiting => tr(lang, "installed, never started"),
    }
}

fn top_genre<'a>(c: &'a CardIn, genre_hours: &HashMap<String, f64>) -> Option<&'a str> {
    c.genres.iter().filter(|g| genre_hours.contains_key(*g)).max_by(|a, b| genre_hours[*a].total_cmp(&genre_hours[*b]).then_with(|| b.cmp(a))).map(String::as_str)
}

fn why(lang: Lang, slot: Slot, c: &CardIn, genre_hours: &HashMap<String, f64>, hours_per_week: f64) -> String {
    let evening = (hours_per_week / 4.0).max(2.0);
    match slot {
        Slot::NearlyDone if c.hours_left().is_some_and(|h| h <= evening) => tr(lang, "One more session reaches the ending."),
        Slot::NearlyDone => tr(lang, "Close to the ending."),
        Slot::ShortAndInstalled => match c.hours_left() {
            Some(h) if h <= evening * 2.0 => tr(lang, "One or two sessions, and it's already on this computer."),
            _ => tr(lang, "The shortest of the games installed and waiting."),
        },
        Slot::ClosestToWhatYouLove => match top_genre(c, genre_hours) {
            Some(g) => tr_with(lang, "Closest to your most-played genre, {}.", &[g]),
            None => tr(lang, "Closest to what you've put the most hours into."),
        },
        Slot::InstalledAndWaiting => tr(lang, "Already on this computer."),
    }
}

/// Up to three picks in slot order, never one game twice. A slot with no
/// candidate is dropped, so the answer can be two or one.
pub fn first_three(lang: Lang, all: &[CardIn], genre_hours: &HashMap<String, f64>, hours_per_week: f64, today: NaiveDate) -> Vec<Pick> {
    let open: Vec<CardIn> = all.iter().filter(|c| !c.settled).cloned().collect();
    let cards = open.as_slice();
    let no_hours = cards.iter().all(|c| c.hours() <= 0.0);
    let mut lists: Vec<(Slot, Vec<&CardIn>)> = vec![(Slot::NearlyDone, nearly_done(cards)), (Slot::ShortAndInstalled, short_installed(cards)), (Slot::ClosestToWhatYouLove, closest(cards, genre_hours))];
    if no_hours {
        lists.push((Slot::InstalledAndWaiting, installed_waiting(cards)));
    }
    let mut chosen: Vec<(Slot, &CardIn)> = vec![];
    let mut used: HashSet<&str> = HashSet::new();
    for (slot, list) in &lists {
        let room = if *slot == Slot::InstalledAndWaiting { PICKS_MAX.saturating_sub(chosen.len()) } else { 1 };
        let fresh: Vec<&CardIn> = list.iter().filter(|c| !used.contains(c.id.as_str())).take(room).copied().collect();
        for c in fresh {
            used.insert(c.id.as_str());
            chosen.push((*slot, c));
        }
    }
    chosen
        .into_iter()
        .map(|(slot, c)| {
            let list = &lists.iter().find(|(s, _)| *s == slot).map(|(_, l)| l).expect("slot has a list");
            let c = candidate(lang, slot, c, genre_hours, hours_per_week, today);
            let alternates = list.iter().filter(|a| !used.contains(a.id.as_str())).take(ALTERNATES).map(|a| candidate(lang, slot, a, genre_hours, hours_per_week, today)).collect();
            Pick { appid: c.appid, name: c.name, slot, tag: tag(lang, slot), left_hours: c.left_hours, left_label: c.left_label, source_line: c.source_line, why: c.why, alternates }
        })
        .collect()
}

/// "At 8h a week, 2 at a time: Obra Dinn tonight, Unpacking around 5 Oct.
/// All two dates are estimates." Picks with no length are left out and the
/// line says lengths are still arriving.
pub fn first_three_plan_line(lang: Lang, picks: &[Pick], hours_per_week: f64, today: NaiveDate, lengths: (usize, usize)) -> String {
    let games: Vec<PlanGame> = picks.iter().enumerate().map(|(i, p)| PlanGame { appid: p.appid.clone(), left_hours: p.left_hours.map(|h| h.max(0.5)), live: i == 0 && p.left_hours.is_some(), ..Default::default() }).collect();
    let planned = games.iter().filter(|g| g.left_hours.is_some()).count();
    let waiting = picks.iter().any(|p| p.left_hours.is_none());
    let arriving = tr_with(lang, "Times from HowLongToBeat are still arriving: {} of {} so far.", &[&thousands(lang, lengths.0 as i64), &thousands(lang, lengths.1 as i64)]);
    if planned == 0 {
        return tr_with(lang, "{} Dates are estimates and appear in Plan once known.", &[&arriving]);
    }
    let lanes = planned.min(DEFAULT_LANES);
    let p = plan(&games, lanes, hours_per_week);
    let evening = (p.weekly_hours / EVENINGS_PER_WEEK).min(FINISH_TONIGHT_HOURS);
    let mut tonight_said = false;
    let mut parts: Vec<String> = vec![];
    for item in &p.items {
        let name = &picks.iter().find(|x| x.appid == item.appid).map_or("", |x| x.name.as_str());
        let tonight = !tonight_said && item.start_day == 0.0 && item.left_hours <= evening;
        tonight_said |= tonight;
        parts.push(if tonight {
            tr_with(lang, "{} today", &[name])
        } else {
            tr_with(lang, "{} around {}", &[name, &day_phrase(lang, today + Duration::days(item.end_day.ceil() as i64), today.year(), DatePrep::Around)])
        });
    }
    let list = parts.join(", ");
    let head = if lanes > 1 {
        tr_with(lang, "At {} a week, {} at a time: {}.", &[&fh(p.weekly_hours), &lanes.to_string(), &list])
    } else {
        tr_with(lang, "At {} a week: {}.", &[&fh(p.weekly_hours), &list])
    };
    if waiting {
        return tr_with(lang, "{} {} Dates are estimates and appear in Plan once known.", &[&head, &arriving]);
    }
    let tail = match planned {
        1 => tr(lang, "That date is an estimate."),
        2 => tr(lang, "Both dates are estimates."),
        n => tr_with(lang, "All {} dates are estimates.", &[&number_word(lang, n)]),
    };
    tr_with(lang, "{} {}", &[&head, &tail])
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunFirstThree"))]
pub struct FirstThreeView {
    pub title: String,
    pub body: String,
    pub picks: Vec<Pick>,
    pub plan_line: String,
    /// Shown in place of the plan line once a Swap changes the picks the line was written for.
    pub swapped_line: String,
    /// "Start with Return of the Obra Dinn"
    pub primary: String,
    pub look_label: String,
    pub swap_label: String,
}

fn kinds(lang: Lang, picks: &[Pick]) -> String {
    let mut groups: Vec<(Slot, usize)> = vec![];
    for p in picks {
        match groups.last_mut() {
            Some((slot, n)) if *slot == p.slot => *n += 1,
            _ => groups.push((p.slot, 1)),
        }
    }
    let words: Vec<String> = groups
        .iter()
        .map(|(slot, n)| {
            let what = tr(
                lang,
                match slot {
                    Slot::NearlyDone => "nearly done",
                    Slot::ShortAndInstalled => "short",
                    Slot::ClosestToWhatYouLove => "similar to your top games",
                    Slot::InstalledAndWaiting => "installed and waiting",
                },
            );
            tr_with(lang, "{} {}", &[&number_word(lang, *n), &what])
        })
        .collect();
    let joined = super::join_and(lang, &words);
    let mut cs = joined.chars();
    let text = cs.next().map(|f| f.to_uppercase().chain(cs).collect::<String>()).unwrap_or_default();
    tr_with(lang, "{}.", &[&text])
}

/// `None` when nothing came in or no game qualifies; setup then goes straight on.
pub fn first_three_view(lang: Lang, input: &FirstRunInput, case: Case) -> Option<FirstThreeView> {
    if matches!(case, Case::NoStores | Case::Importing) {
        return None;
    }
    let mut picks = first_three(lang, &input.cards, &input.genre_hours, input.hours_per_week, input.today);
    let first_name = picks.first()?.name.clone();
    let known = input.cards.iter().filter(|c| c.length().is_some()).count();
    let settled_without_length = !input.lengths_pending && picks.iter().any(|p| p.left_hours.is_none());
    let plan_line = if settled_without_length && picks.iter().all(|p| p.left_hours.is_none()) {
        tr(lang, "No lengths yet, so there are no dates. Type a length on a game's card, or add an IGDB key in Settings > Prices & covers.")
    } else {
        first_three_plan_line(lang, &picks, input.hours_per_week, input.today, (known, input.cards.len()))
    };
    if settled_without_length {
        for p in picks.iter_mut().filter(|p| p.left_hours.is_none()) {
            p.left_label = tr(lang, "No length yet");
        }
    }
    Some(FirstThreeView {
        title: tr(
            lang,
            match picks.len() {
                1 => "First suggestion",
                2 => "Your first two",
                _ => "Your first three",
            },
        ),
        body: kinds(lang, &picks),
        plan_line,
        swapped_line: tr(lang, "Dates change as you swap. They're set once you start."),
        primary: tr_with(lang, "Start with {}", &[&first_name]),
        picks,
        look_label: tr(lang, "Look around first"),
        swap_label: tr(lang, "Swap"),
    })
}

#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::*;

    fn game(id: &str, name: &str, played: f64, target: Option<f64>, installed: bool, genres: &[&str]) -> CardIn {
        CardIn { name: name.into(), target_hours: target, installed, genres: genres.iter().map(|g| (*g).to_string()).collect(), started: played >= 0.5, played_hours: played, store_hours: played, ..card(id, played) }
    }

    fn taste() -> HashMap<String, f64> {
        [("Action".to_string(), 100.0), ("Puzzle".to_string(), 10.0)].into_iter().collect()
    }

    fn library() -> Vec<CardIn> {
        let mut obra = game("obra", "Obra Dinn", 8.2, Some(10.0), false, &["Puzzle"]);
        obra.last_played = Some(day(2026, 3, 9));
        vec![
            obra,
            game("near2", "Almost", 8.05, Some(10.0), false, &[]),
            game("unpack", "Unpacking", 0.0, Some(4.0), true, &["Puzzle"]),
            game("longer", "Longer", 0.0, Some(9.0), true, &["Puzzle"]),
            game("hades", "Hades", 0.0, Some(22.0), false, &["Action", "Roguelike"]),
            game("busy", "Busy", 30.0, None, true, &["Action"]),
        ]
    }

    fn names(p: &[Pick]) -> Vec<&str> {
        p.iter().map(|x| x.appid.as_str()).collect()
    }

    #[test]
    fn three_picks_one_per_slot_with_templated_reasons() {
        let picks = first_three(Lang::English, &library(), &taste(), 8.0, day(2026, 9, 26));
        assert_eq!(names(&picks), ["obra", "unpack", "hades"]);
        let slots: Vec<Slot> = picks.iter().map(|p| p.slot).collect();
        assert_eq!(slots, [Slot::NearlyDone, Slot::ShortAndInstalled, Slot::ClosestToWhatYouLove]);
        assert_eq!((picks[0].tag.as_str(), picks[0].left_label.as_str()), ("Nearly done", "~1.8h left"));
        assert_eq!(picks[0].source_line, "82% through · last played in March");
        let line = |lang| first_three(lang, &library(), &taste(), 8.0, day(2026, 9, 26))[0].source_line.clone();
        assert_eq!(line(Lang::German), "82 % geschafft \u{b7} zuletzt gespielt im M\u{e4}rz");
        assert_eq!(line(Lang::Finnish), "82 % l\u{e4}pi \u{b7} pelattu viimeksi maaliskuussa");
        assert_eq!(line(Lang::Hungarian), "82%-n\u{e1}l tart \u{b7} utolj\u{e1}ra j\u{e1}tszva m\u{e1}rciusban");
        assert_eq!(line(Lang::Latvian), "82 % paveikts \u{b7} p\u{113}d\u{113}joreiz sp\u{113}l\u{113}ta mart\u{101}");
        assert_eq!(picks[0].why, "One more session reaches the ending.");
        assert_eq!((picks[1].left_label.as_str(), picks[1].source_line.as_str()), ("~4h", "installed, never started"));
        assert_eq!(picks[1].why, "One or two sessions, and it's already on this computer.");
        assert_eq!((picks[2].left_label.as_str(), picks[2].why.as_str()), ("~22h", "Closest to your most-played genre, Action."));
        assert_eq!(picks[2].source_line, "never started");
    }

    #[test]
    fn a_settled_game_is_never_picked() {
        let mut cards = vec![game("a", "A", 8.6, Some(10.0), false, &[]), game("b", "B", 8.5, Some(10.0), false, &[])];
        cards[0].settled = true;
        let picks = first_three(Lang::English, &cards, &taste(), 8.0, day(2026, 9, 26));
        assert_eq!(names(&picks), ["b"]);
        assert!(picks.iter().all(|p| p.alternates.iter().all(|a| a.appid != "a")));
    }

    #[test]
    fn nearly_done_is_over_eighty_percent_and_stops_short_of_finished() {
        let mut cards = vec![game("a", "A", 8.1, Some(10.0), false, &[]), game("b", "B", 8.0, Some(10.0), false, &[])];
        assert_eq!(names(&first_three(Lang::English, &cards, &taste(), 8.0, day(2026, 9, 26))), ["a"]);
        cards[0].played_hours = 10.0;
        cards[0].store_hours = 10.0;
        assert!(first_three(Lang::English, &cards, &taste(), 8.0, day(2026, 9, 26)).is_empty());
    }

    #[test]
    fn the_highest_progress_wins_and_the_runner_up_is_an_alternate() {
        let picks = first_three(Lang::English, &library(), &taste(), 8.0, day(2026, 9, 26));
        assert_eq!(picks[0].appid, "obra");
        assert_eq!(picks[0].alternates.iter().map(|a| a.appid.as_str()).collect::<Vec<_>>(), ["near2"]);
    }

    #[test]
    fn short_and_installed_takes_the_smallest_time_left_among_unstarted_installed() {
        let picks = first_three(Lang::English, &library(), &taste(), 8.0, day(2026, 9, 26));
        assert_eq!(picks[1].appid, "unpack");
        assert_eq!(picks[1].alternates.iter().map(|a| a.appid.as_str()).collect::<Vec<_>>(), ["longer"]);
    }

    #[test]
    fn no_game_is_picked_twice() {
        let cards = vec![game("both", "Both", 0.0, Some(2.0), true, &["Action"]), game("next", "Next", 0.0, Some(30.0), false, &["Action"])];
        let picks = first_three(Lang::English, &cards, &taste(), 8.0, day(2026, 9, 26));
        assert_eq!(names(&picks), ["both", "next"]);
        let all: HashSet<&str> = picks.iter().map(|p| p.appid.as_str()).collect();
        assert_eq!(all.len(), picks.len());
        assert!(picks.iter().all(|p| p.alternates.iter().all(|a| !all.contains(a.appid.as_str()))));
    }

    #[test]
    fn a_missing_slot_is_dropped_and_the_title_follows() {
        let cards = vec![game("obra", "Obra Dinn", 8.5, Some(10.0), false, &[]), game("hades", "Hades", 0.0, Some(22.0), false, &["Action"])];
        let mut i = input(cards, vec![steam(2)]);
        i.genre_hours = taste();
        let v = first_three_view(Lang::English, &i, Case::Tiny).unwrap();
        assert_eq!((v.title.as_str(), v.body.as_str()), ("Your first two", "One nearly done and one similar to your top games."));
        assert_eq!(v.primary, "Start with Obra Dinn");
        assert!(first_three_view(Lang::English, &input(vec![], vec![]), Case::NoStores).is_none());
        assert!(first_three_view(Lang::English, &input(lib(8), vec![steam(8)]), Case::Usual).is_none());
    }

    #[test]
    fn taste_with_no_overlap_is_not_a_match() {
        let cards = vec![game("p", "P", 0.0, Some(5.0), false, &["Puzzle"]), game("s", "S", 0.0, Some(5.0), false, &["Sports"])];
        let picks = first_three(Lang::English, &cards, &taste(), 8.0, day(2026, 9, 26));
        assert_eq!(names(&picks), ["p"]);
        assert_eq!(picks[0].slot, Slot::ClosestToWhatYouLove);
    }

    #[test]
    fn once_lengths_stop_arriving_a_pick_without_one_says_so_and_the_plan_line_says_what_to_do() {
        let mut input = crate::first_run::testkit::input(vec![game("u", "Unpacking", 0.0, None, true, &["Puzzle"])], vec![steam(3)]);
        input.lengths_pending = false;
        let view = first_three_view(Lang::English, &input, Case::Usual).unwrap();
        assert_eq!(view.picks[0].left_label, "No length yet");
        assert!(view.plan_line.contains("IGDB") && !view.plan_line.contains("still arriving"));
        input.lengths_pending = true;
        let view = first_three_view(Lang::English, &input, Case::Usual).unwrap();
        assert_eq!(view.picks[0].left_label, "Estimating…");
    }

    #[test]
    fn a_pick_without_a_length_says_estimating_and_never_a_number() {
        let cards = vec![game("u", "Unpacking", 0.0, None, true, &["Puzzle"]), game("h", "Hades", 0.0, None, false, &["Action"])];
        let picks = first_three(Lang::English, &cards, &taste(), 8.0, day(2026, 9, 26));
        assert_eq!(names(&picks), ["h", "u"]);
        assert!(picks.iter().all(|p| p.left_label == "Estimating…" && p.left_hours.is_none()));
    }

    #[test]
    fn with_no_hours_at_all_the_picks_favour_installed_games() {
        let mut cards: Vec<CardIn> = (0..6).map(|i| game(&format!("i{i}"), &format!("Itch {i}"), 0.0, None, i >= 2, &[])).collect();
        for (i, c) in cards.iter_mut().enumerate() {
            c.installed_on = Some(day(2026, 9, 1 + i as u32));
        }
        let picks = first_three(Lang::English, &cards, &HashMap::new(), 8.0, day(2026, 9, 26));
        assert_eq!(names(&picks), ["i5", "i4", "i3"]);
        assert!(picks.iter().all(|p| p.slot == Slot::InstalledAndWaiting && p.tag == "Installed and waiting"));
        let mut i = input(cards, vec![store("itch.io", crate::first_run::StoreState::Done, 6, false)]);
        i.genre_hours = HashMap::new();
        assert_eq!(first_three_view(Lang::English, &i, Case::NoHours).unwrap().body, "Three installed and waiting.");
        assert!(picks.iter().all(|p| p.source_line == "installed, never started"));
    }

    fn pick_with(id: &str, name: &str, left: f64) -> Pick {
        Pick { appid: id.into(), name: name.into(), slot: Slot::NearlyDone, tag: String::new(), left_hours: Some(left), left_label: String::new(), source_line: String::new(), why: String::new(), alternates: vec![] }
    }

    #[test]
    fn tonight_needs_a_pace_that_can_finish_it_and_is_said_once() {
        let today = day(2026, 9, 26);
        let slow = first_three_plan_line(Lang::English, &[pick_with("a", "Obra Dinn", 1.8), pick_with("b", "Unpacking", 1.8)], 2.0, today, (2, 2));
        assert!(!slow.contains("today"), "{slow}");
        let two_short = first_three_plan_line(Lang::English, &[pick_with("a", "Obra Dinn", 1.5), pick_with("b", "Unpacking", 1.2)], 14.0, today, (2, 2));
        assert_eq!(two_short.matches("today").count(), 1, "{two_short}");
        assert!(two_short.contains("Obra Dinn today") && two_short.contains("Unpacking around"), "{two_short}");
        let long = first_three_plan_line(Lang::English, &[pick_with("a", "Obra Dinn", 6.0)], 14.0, today, (1, 1));
        assert!(!long.contains("today"), "{long}");
    }

    #[test]
    fn three_kinds_are_joined_with_and() {
        let mut picks = vec![pick_with("a", "A", 1.0), pick_with("b", "B", 1.0), pick_with("c", "C", 1.0)];
        picks[1].slot = Slot::ShortAndInstalled;
        picks[2].slot = Slot::ClosestToWhatYouLove;
        assert_eq!(kinds(Lang::English, &picks), "One nearly done, one short and one similar to your top games.");
    }

    #[test]
    fn a_nearly_finished_pick_never_says_zero_hours_left() {
        let cards = vec![game("a", "A", 99.99, Some(100.0), false, &[])];
        let picks = first_three(Lang::English, &cards, &HashMap::new(), 8.0, day(2026, 9, 26));
        assert_eq!(picks[0].left_label, "~6m left");
    }

    #[test]
    fn the_plan_line_dates_the_picks_with_about_and_estimates() {
        let picks = first_three(Lang::English, &library(), &taste(), 8.0, day(2026, 9, 26));
        assert_eq!(
            first_three_plan_line(Lang::English, &picks, 8.0, day(2026, 9, 26), (6, 6)),
            "At 8h a week, 2 at a time: Obra Dinn today, Unpacking around 3 Oct, Hades around 7 Nov. All three dates are estimates."
        );
    }

    #[test]
    fn the_plan_line_says_what_is_still_arriving() {
        let cards = vec![game("obra", "Obra Dinn", 8.5, Some(10.0), false, &[]), game("u", "Unpacking", 0.0, None, true, &["Action"])];
        let picks = first_three(Lang::English, &cards, &taste(), 8.0, day(2026, 9, 26));
        let line = first_three_plan_line(Lang::English, &picks, 8.0, day(2026, 9, 26), (412, 1250));
        assert_eq!(line, "At 8h a week: Obra Dinn today. Times from HowLongToBeat are still arriving: 412 of 1,250 so far. Dates are estimates and appear in Plan once known.");
        let none = first_three_plan_line(Lang::English, &picks[1..], 8.0, day(2026, 9, 26), (0, 2));
        assert_eq!(none, "Times from HowLongToBeat are still arriving: 0 of 2 so far. Dates are estimates and appear in Plan once known.");
    }

    #[test]
    fn one_or_two_planned_picks_get_matching_estimate_words() {
        let cards = vec![game("hades", "Hades", 0.0, Some(22.0), false, &["Action"])];
        let picks = first_three(Lang::English, &cards, &taste(), 8.0, day(2026, 9, 26));
        let line = first_three_plan_line(Lang::English, &picks, 8.0, day(2026, 9, 26), (1, 1));
        assert_eq!(line, "At 8h a week: Hades around 16 Oct. That date is an estimate.");
    }
}
