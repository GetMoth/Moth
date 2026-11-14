//! The reveal ("Your backlog, honestly"): which numbers appear, in the order
//! of design frame 1u, and the words around them.

use serde::Serialize;

use super::cases::{contributing, failed_note, has_hours, Case};
use super::{duration_text, genre_games, join_and, number_word, plural, thousands, CardIn, FirstRunInput, StoreIn, TINY_MAX};
use crate::format::fh;
use crate::i18n::{tr, tr_with, Lang};

pub const HOURS_MIN: f64 = 5.0;
pub const LIT_MIN_HOURS: f64 = 10.0;
pub const DARK_SHARE_MIN_PERCENT: usize = 10;
pub const DUPES_MIN: usize = 5;
pub const GRID_MAX: usize = 4;
pub const GRID_MAX_TINY: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunStatKind"))]
#[serde(rename_all = "snake_case")]
pub enum StatKind {
    Hours,
    NearlyDone,
    Dark,
    Installed,
    Genre,
    Estimating,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunStatTone"))]
#[serde(rename_all = "snake_case")]
pub enum StatTone {
    Plain,
    Teal,
    Muted,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunStat"))]
pub struct RevealStat {
    pub kind: StatKind,
    pub value: String,
    pub label: String,
    pub source: String,
    pub tone: StatTone,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunLit"))]
pub struct LitCover {
    pub appid: String,
    pub name: String,
    /// "Most played · from Steam" or "Installed, never started".
    pub kicker: String,
    pub hours: Option<f64>,
    pub hours_label: Option<String>,
    /// The one "huh, that's true" line.
    pub line: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunReveal"))]
pub struct Reveal {
    pub case: Case,
    pub title: String,
    /// "1,250 games"
    pub big: String,
    pub big_number: String,
    pub big_unit: String,
    pub sub: String,
    pub stats: Vec<RevealStat>,
    pub lit: Option<LitCover>,
    pub pace: String,
    pub note: Option<String>,
    pub primary: String,
    pub save_label: String,
    pub share: RevealShare,
}

/// What "Save as image" needs: the numbers each shape carries and the words of its small sheet.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunRevealShare"))]
pub struct RevealShare {
    pub title: String,
    pub portrait: Vec<ShareStat>,
    pub landscape: Vec<ShareStat>,
    pub portrait_label: String,
    pub landscape_label: String,
    pub portrait_size: String,
    pub landscape_size: String,
    pub show_name_label: String,
    pub save_label: String,
    pub footer: String,
    pub saved: String,
    pub failed: String,
}

fn sorted_by_hours(cards: &[CardIn]) -> Vec<&CardIn> {
    let mut by: Vec<&CardIn> = cards.iter().collect();
    by.sort_by(|a, b| b.store_hours.total_cmp(&a.store_hours).then_with(|| a.id.cmp(&b.id)));
    by
}

pub(crate) fn hours_source(lang: Lang, stores: &[StoreIn]) -> String {
    let names: Vec<String> = stores.iter().filter(|s| s.has_data() && s.reports_hours).map(|s| s.name.clone()).collect();
    if (1..=2).contains(&names.len()) {
        join_and(lang, &names)
    } else {
        tr(lang, "your stores")
    }
}

pub(crate) fn total_store_hours(cards: &[CardIn]) -> f64 {
    cards.iter().map(|c| c.store_hours).sum()
}

pub(crate) fn dupes(cards: &[CardIn]) -> usize {
    cards.iter().filter(|c| c.copies >= 2).count()
}

fn sub_line(lang: Lang, input: &FirstRunInput, case: Case) -> String {
    let have = contributing(&input.stores);
    let names: Vec<String> = have.iter().map(|s| s.name.clone()).collect();
    let partial = input.stores.iter().any(|s| s.state != super::StoreState::Done && s.state != super::StoreState::Idle);
    if case == Case::Tiny {
        let n = input.cards.len();
        let from = match names.as_slice() {
            [one] => match n {
                1 => tr_with(lang, "Just the one, from {}.", &[one]),
                2 => tr_with(lang, "Both from {}.", &[one]),
                _ => tr_with(lang, "All {} from {}.", &[&number_word(lang, n), one]),
            },
            [] => tr(lang, "Counted once."),
            _ => tr_with(lang, "Counted once across {}.", &[&join_and(lang, &names)]),
        };
        return tr_with(lang, "A small shelf you know well. {}", &[&from]);
    }
    let mut line = if names.is_empty() {
        tr(lang, "Counted once.")
    } else if partial {
        tr_with(lang, "From {} so far.", &[&join_and(lang, &names)])
    } else if names.len() == 1 {
        tr_with(lang, "From {}, counted once.", &[&names[0]])
    } else if names.len() > 3 {
        tr_with(lang, "Counted once across {} stores.", &[&names.len().to_string()])
    } else {
        tr_with(lang, "Counted once across {}.", &[&join_and(lang, &names)])
    };
    let twice = dupes(&input.cards);
    if twice >= DUPES_MIN {
        line.push(' ');
        line.push_str(&tr_with(lang, "{} you own twice.", &[&thousands(lang, twice as i64)]));
    }
    line
}

fn names_of(cards: &[&CardIn]) -> Vec<String> {
    cards.iter().map(|c| c.name.clone()).collect()
}

fn stats(lang: Lang, input: &FirstRunInput, case: Case, hours: bool) -> Vec<RevealStat> {
    let cards = &input.cards;
    let tiny = case == Case::Tiny;
    let mut out = vec![];
    let total = total_store_hours(cards);
    if hours && total >= HOURS_MIN {
        out.push(RevealStat {
            kind: StatKind::Hours,
            value: tr_with(lang, "{}h", &[&thousands(lang, total.round() as i64)]),
            label: tr(lang, "played"),
            source: tr_with(lang, "From {}, before Moth", &[&hours_source(lang, &input.stores)]),
            tone: StatTone::Plain,
        });
    }
    let nearly: Vec<&CardIn> = cards.iter().filter(|c| !c.settled && c.progress().is_some_and(super::picks::is_nearly_done)).collect();
    if !nearly.is_empty() {
        let source = match nearly.as_slice() {
            [one] => tr_with(lang, "{}, {}% of the way", &[&one.name, &((one.progress().unwrap_or(0.0) * 100.0 + 1e-9).floor() as i64).to_string()]),
            _ if tiny => tr_with(lang, "{}, over 80% of the way", &[&join_and(lang, &names_of(&nearly))]),
            _ => tr(lang, "Over 80% of the way to the credits"),
        };
        out.push(RevealStat { kind: StatKind::NearlyDone, value: thousands(lang, nearly.len() as i64), label: tr(lang, "nearly done"), source, tone: StatTone::Teal });
    }
    let dark: Vec<&CardIn> = cards.iter().filter(|c| !c.started).collect();
    if hours && !dark.is_empty() && dark.len() * 100 >= cards.len() * DARK_SHARE_MIN_PERCENT {
        let (label, source) = if tiny {
            let names = join_and(lang, &names_of(&dark));
            let source = if dark.len() == 1 {
                tr_with(lang, "{}, never started. Good company for tonight.", &[&names])
            } else {
                tr_with(lang, "{}, never started. No hurry.", &[&names])
            };
            (tr(lang, "waiting"), source)
        } else if case == Case::Huge {
            (tr(lang, "in the dark"), tr(lang, "Waiting. Plenty to choose from."))
        } else {
            (tr(lang, "in the dark"), tr(lang, "Never started. No hurry."))
        };
        out.push(RevealStat { kind: StatKind::Dark, value: thousands(lang, dark.len() as i64), label, source, tone: StatTone::Muted });
    }
    let ready = cards.iter().filter(|c| c.installed && !c.started).count();
    if ready > 0 {
        out.push(RevealStat { kind: StatKind::Installed, value: thousands(lang, ready as i64), label: tr(lang, "installed and ready"), source: tr(lang, "On this computer, never started"), tone: StatTone::Plain });
    }
    if !hours {
        out.extend(genre_stats(lang, cards));
        if input.lengths_pending && cards.iter().any(|c| c.length().is_none()) {
            out.push(RevealStat { kind: StatKind::Estimating, value: tr(lang, "Estimating…"), label: String::new(), source: tr(lang, "Lengths from HowLongToBeat, arriving now"), tone: StatTone::Muted });
        }
    }
    out.truncate(if tiny { GRID_MAX_TINY } else { GRID_MAX });
    out
}

fn genre_stats(lang: Lang, cards: &[CardIn]) -> Vec<RevealStat> {
    let mut counts: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for g in cards.iter().flat_map(|c| c.genres.iter()) {
        *counts.entry(g.as_str()).or_default() += 1;
    }
    let mut ranked: Vec<(&str, usize)> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    ranked
        .into_iter()
        .take(2)
        .enumerate()
        .map(|(i, (genre, n))| RevealStat {
            kind: StatKind::Genre,
            value: thousands(lang, n as i64),
            label: genre_games(lang, genre),
            source: tr(lang, if i == 0 { "Your biggest genre" } else { "Next after that" }),
            tone: StatTone::Plain,
        })
        .collect()
}

fn lit_cover(lang: Lang, cards: &[CardIn], hours: bool) -> Option<LitCover> {
    if hours {
        let by = sorted_by_hours(cards);
        let top = *by.first()?;
        if top.store_hours < LIT_MIN_HOURS {
            return None;
        }
        let total = total_store_hours(cards);
        let mut run = 0.0;
        let mut next = 0;
        for c in &by[1..] {
            if c.store_hours > 0.0 && run + c.store_hours < top.store_hours {
                run += c.store_hours;
                next += 1;
            } else {
                break;
            }
        }
        let line = if next >= 2 {
            Some(tr_with(lang, "More than your next {} games put together.", &[&number_word(lang, next)]))
        } else {
            let pct = (top.store_hours / total * 100.0).round() as i64;
            (pct < 100).then(|| tr_with(lang, "{}% of all your hours.", &[&pct.to_string()]))
        };
        return Some(LitCover {
            appid: top.id.clone(),
            name: top.name.clone(),
            kicker: tr_with(lang, "Most played · from {}", &[&top.store]),
            hours: Some(top.store_hours),
            hours_label: Some(fh(top.store_hours)),
            line,
        });
    }
    let mut ready: Vec<&CardIn> = cards.iter().filter(|c| c.installed && !c.started && !c.settled).collect();
    ready.sort_by(|a, b| b.installed_on.cmp(&a.installed_on).then_with(|| a.id.cmp(&b.id)));
    let pick = *ready.first()?;
    let line = if ready.len() == 1 { tr(lang, "Ready to play tonight.") } else { tr_with(lang, "One of {} ready to play tonight.", &[&ready.len().to_string()]) };
    Some(LitCover { appid: pick.id.clone(), name: pick.name.clone(), kicker: tr(lang, "Installed, never started"), hours: None, hours_label: None, line: Some(line) })
}

fn pace(lang: Lang, input: &FirstRunInput, case: Case, hours: bool) -> String {
    let per_week = input.hours_per_week.max(1.0);
    let started: Vec<&CardIn> = input.cards.iter().filter(|c| c.started && !c.settled).collect();
    let timed: Vec<&&CardIn> = started.iter().filter(|c| c.length().is_some()).collect();
    if timed.is_empty() {
        if !hours {
            let names: Vec<String> = input.stores.iter().filter(|s| s.has_data() && !s.reports_hours).map(|s| s.name.clone()).collect();
            let text = if names.is_empty() {
                "Your stores don't share play time, so Moth starts counting from your first session tonight and learns your pace after a few. Here's where to start."
            } else if names.len() == 1 {
                return tr_with(lang, "{} doesn't share play time, so Moth starts counting from your first session tonight and learns your pace after a few. Here's where to start.", &[&names[0]]);
            } else {
                return tr_with(lang, "{} don't share play time, so Moth starts counting from your first session tonight and learns your pace after a few. Here's where to start.", &[&join_and(lang, &names)]);
            };
            return tr(lang, text);
        }
        return tr(lang, "Moth learns how long games take you after a few sessions. Here's where to start.");
    }
    let left: f64 = timed.iter().filter_map(|c| c.hours_left()).sum();
    let n = timed.len();
    let subject = if case == Case::Tiny && started.len() == n && n <= TINY_MAX {
        tr_with(lang, "The {} you've started", &[&number_word(lang, n)])
    } else if started.len() > n {
        tr_with(lang, "Of the games you've started, the {} with a length", &[&if n == 1 { tr(lang, "one") } else { thousands(lang, n as i64) }])
    } else if n == 1 {
        tr(lang, "The game you've started")
    } else {
        tr_with(lang, "The {} games you've started", &[&thousands(lang, n as i64)])
    };
    let take = tr_with(lang, "{} would take about {} at {} a week.", &[&subject, &duration_text(lang, left / per_week * 7.0), &fh(per_week)]);
    let calm = match case {
        Case::Tiny => String::new(),
        Case::Huge => tr(lang, "Nobody finishes a library like this, and you don't need to."),
        _ => tr(lang, "You never need to finish them all."),
    };
    let start = tr(lang, "Here's where to start.");
    if calm.is_empty() {
        format!("{take} {start}")
    } else {
        format!("{take} {calm} {start}")
    }
}

/// `None` when nothing came in: that case skips the reveal.
pub fn build_reveal(lang: Lang, input: &FirstRunInput, case: Case) -> Option<Reveal> {
    if matches!(case, Case::NoStores | Case::Importing) {
        return None;
    }
    let hours = has_hours(&input.stores);
    let n = input.cards.len();
    let number = thousands(lang, n as i64);
    let unit = tr(lang, if n == 1 { "game" } else { "games" });
    let mut reveal = Reveal {
        case,
        title: tr(lang, "Your backlog, honestly"),
        big: plural(lang, n as u32, "{} game", "{} games"),
        big_number: number,
        big_unit: unit,
        sub: sub_line(lang, input, case),
        stats: stats(lang, input, case, hours),
        lit: lit_cover(lang, &input.cards, hours),
        pace: pace(lang, input, case, hours),
        note: failed_note(lang, &input.stores),
        primary: tr(lang, "Show me where to start"),
        save_label: tr(lang, "Save as image"),
        share: RevealShare {
            title: tr(lang, "Save as image"),
            portrait: vec![],
            landscape: vec![],
            portrait_label: tr(lang, "Portrait"),
            landscape_label: tr(lang, "Landscape"),
            portrait_size: "1080×1350".into(),
            landscape_size: "1920×1080".into(),
            show_name_label: tr(lang, "Show my name"),
            save_label: tr(lang, "Save"),
            footer: tr(lang, "Nothing is posted. The image is saved on this computer."),
            saved: tr(lang, "Image saved."),
            failed: tr(lang, "Moth couldn't draw the image. Try again."),
        },
    };
    reveal.share.portrait = share_stats(lang, &reveal, ShareShape::Portrait);
    reveal.share.landscape = share_stats(lang, &reveal, ShareShape::Landscape);
    Some(reveal)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunShareShape"))]
#[serde(rename_all = "snake_case")]
pub enum ShareShape {
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunShareLine"))]
pub struct ShareStat {
    pub value: String,
    pub label: String,
}

/// Portrait carries up to four numbers, landscape three: "nearly done" drops
/// first, then the list is cut. Only numbers the reveal already earned.
pub fn share_stats(lang: Lang, reveal: &Reveal, shape: ShareShape) -> Vec<ShareStat> {
    let portrait = shape == ShareShape::Portrait;
    let find = |kind: StatKind| reveal.stats.iter().find(|s| s.kind == kind);
    let line = |value: &str, label: &str| ShareStat { value: value.to_string(), label: tr(lang, label) };
    let mut out = vec![];
    if let Some(s) = find(StatKind::Hours) {
        out.push(line(&s.value, if portrait { "played, from my stores" } else { "played" }));
    }
    if let Some(l) = reveal.lit.as_ref().filter(|l| l.hours.is_some()) {
        out.push(ShareStat { value: l.hours_label.clone().unwrap_or_default(), label: tr_with(lang, "in {}", &[&l.name]) });
    }
    if portrait {
        if let Some(s) = find(StatKind::NearlyDone) {
            out.push(line(&s.value, "nearly done"));
        }
    }
    if let Some(s) = find(StatKind::Dark) {
        out.push(line(&s.value, if portrait { "waiting in the dark" } else { "in the dark" }));
    }
    if let Some(s) = find(StatKind::Installed) {
        out.push(line(&s.value, "installed and ready"));
    }
    out.truncate(if portrait { 4 } else { 3 });
    out
}

#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::super::{CardIn, StoreState};
    use crate::i18n::Lang;
    use super::*;

    fn reveal_of(cards: Vec<CardIn>, stores: Vec<StoreIn>) -> Reveal {
        let i = input(cards, stores);
        build_reveal(Lang::English, &i, super::super::classify(&i)).unwrap()
    }

    fn usual(n: usize) -> Vec<CardIn> {
        let mut c = lib(n);
        for g in &mut c {
            g.store_hours = 0.0;
            g.played_hours = 0.0;
            g.started = true;
        }
        c
    }

    fn kinds(r: &Reveal) -> Vec<StatKind> {
        r.stats.iter().map(|s| s.kind).collect()
    }

    #[test]
    fn games_are_counted_once_and_double_ownership_shows_from_five() {
        let mut cards = lib(1250);
        for c in cards.iter_mut().take(4) {
            c.copies = 2;
        }
        let stores = vec![steam(800), store("GOG", StoreState::Done, 300, true), store("Epic", StoreState::Done, 150, true)];
        let r = reveal_of(cards.clone(), stores.clone());
        assert_eq!((r.big.as_str(), r.sub.as_str()), ("1,250 games", "Counted once across Steam, GOG and Epic."));
        cards[4].copies = 2;
        let r = reveal_of(cards, stores);
        assert_eq!(r.sub, "Counted once across Steam, GOG and Epic. 5 you own twice.");
    }

    #[test]
    fn hours_need_five_and_always_say_before_moth() {
        let mut cards = usual(10);
        cards[0].store_hours = 4.9;
        let r = reveal_of(cards.clone(), vec![steam(10)]);
        assert!(!kinds(&r).contains(&StatKind::Hours));
        cards[0].store_hours = 5.0;
        let r = reveal_of(cards, vec![steam(10)]);
        let s = &r.stats[0];
        assert_eq!((s.kind, s.value.as_str(), s.label.as_str()), (StatKind::Hours, "5h", "played"));
        assert_eq!(s.source, "From Steam, before Moth");
    }

    #[test]
    fn hours_name_up_to_two_stores_then_say_your_stores() {
        let mut cards = usual(10);
        cards[0].store_hours = 50.0;
        let two = vec![steam(5), store("GOG", StoreState::Done, 5, true)];
        assert_eq!(reveal_of(cards.clone(), two).stats[0].source, "From Steam and GOG, before Moth");
        let three = vec![steam(4), store("GOG", StoreState::Done, 3, true), store("Epic", StoreState::Done, 3, true)];
        assert_eq!(reveal_of(cards, three).stats[0].source, "From your stores, before Moth");
    }

    #[test]
    fn the_lit_cover_needs_ten_hours() {
        let mut cards = usual(10);
        cards[0].store_hours = 9.9;
        assert!(reveal_of(cards.clone(), vec![steam(10)]).lit.is_none());
        cards[0].store_hours = 10.0;
        let lit = reveal_of(cards, vec![steam(10)]).lit.unwrap();
        assert_eq!((lit.appid.as_str(), lit.kicker.as_str()), ("g0000", "Most played · from Steam"));
        assert!(lit.line.is_none());
    }

    #[test]
    fn the_huh_line_counts_the_next_games_that_fit_under_the_top() {
        let mut cards = usual(10);
        cards[0].store_hours = 100.0;
        cards[1].store_hours = 30.0;
        cards[2].store_hours = 30.0;
        cards[3].store_hours = 30.0;
        let lit = reveal_of(cards.clone(), vec![steam(10)]).lit.unwrap();
        assert_eq!(lit.line.as_deref(), Some("More than your next three games put together."));
        cards[3].store_hours = 40.0;
        cards[2].store_hours = 50.0;
        cards[1].store_hours = 60.0;
        let lit = reveal_of(cards.clone(), vec![steam(10)]).lit.unwrap();
        assert_eq!(lit.line.as_deref(), Some("40% of all your hours."));
        cards[1].store_hours = 20.0;
        cards[2].store_hours = 20.0;
        cards[3].store_hours = 0.0;
        let lit = reveal_of(cards, vec![steam(10)]).lit.unwrap();
        assert_eq!(lit.line.as_deref(), Some("More than your next two games put together."));
    }

    #[test]
    fn without_hours_the_lit_cover_is_the_newest_install() {
        let mut cards: Vec<CardIn> = (0..8).map(|i| CardIn { store_hours: 0.0, played_hours: 0.0, started: false, ..card(&format!("i{i}"), 0.0) }).collect();
        for (i, c) in cards.iter_mut().enumerate().take(3) {
            c.installed = true;
            c.installed_on = Some(day(2026, 9, 1 + i as u32));
        }
        let lit = reveal_of(cards, vec![store("itch.io", StoreState::Done, 8, false)]).lit.unwrap();
        assert_eq!((lit.appid.as_str(), lit.kicker.as_str(), lit.line.as_deref()), ("i2", "Installed, never started", Some("One of 3 ready to play tonight.")));
        assert!(lit.hours.is_none());
    }

    #[test]
    fn settled_games_are_left_out_of_nearly_done_the_pace_and_the_lit_cover() {
        let mut cards = usual(10);
        cards[0].target_hours = Some(100.0);
        cards[0].played_hours = 90.0;
        cards[0].store_hours = 90.0;
        cards[0].settled = true;
        assert!(!kinds(&reveal_of(cards.clone(), vec![steam(10)])).contains(&StatKind::NearlyDone), "a finished game is not nearly done");
        cards[0].settled = false;
        cards[0].target_hours = None;
        let mut idle: Vec<CardIn> = (0..8).map(|i| CardIn { store_hours: 0.0, played_hours: 0.0, started: false, ..card(&format!("i{i}"), 0.0) }).collect();
        idle[0].installed = true;
        idle[0].installed_on = Some(day(2026, 9, 1));
        idle[0].settled = true;
        assert!(reveal_of(idle.clone(), vec![store("itch.io", StoreState::Done, 8, false)]).lit.is_none(), "a settled install is not offered as never started");
        idle[1].installed = true;
        idle[1].installed_on = Some(day(2026, 9, 2));
        let lit = reveal_of(idle, vec![store("itch.io", StoreState::Done, 8, false)]).lit.unwrap();
        assert_eq!((lit.appid.as_str(), lit.line.as_deref()), ("i1", Some("Ready to play tonight.")));
    }

    #[test]
    fn a_small_library_with_no_store_to_name_never_says_counted_across_nothing() {
        let r = reveal_of(lib(3), vec![]);
        assert!(!r.sub.contains("across ."), "{}", r.sub);
        assert_eq!(r.sub, "A small shelf you know well. Counted once.");
        let lit = crate::first_run::lighting_view(Lang::English, &input(lib(3), vec![]), Case::Tiny).unwrap();
        assert_eq!(lit.counters[0], "3 games");
    }

    #[test]
    fn nearly_done_is_over_eighty_percent_with_a_known_length_and_named_when_alone() {
        let mut cards = usual(10);
        cards[0].target_hours = Some(100.0);
        cards[0].played_hours = 80.0;
        cards[0].store_hours = 80.0;
        assert!(!kinds(&reveal_of(cards.clone(), vec![steam(10)])).contains(&StatKind::NearlyDone));
        cards[0].played_hours = 81.0;
        cards[0].store_hours = 81.0;
        let r = reveal_of(cards.clone(), vec![steam(10)]);
        let s = r.stats.iter().find(|s| s.kind == StatKind::NearlyDone).unwrap();
        assert_eq!((s.value.as_str(), s.label.as_str(), s.source.as_str(), s.tone), ("1", "nearly done", "Game g0000, 81% of the way", StatTone::Teal));
        cards[1].target_hours = Some(10.0);
        cards[1].store_hours = 9.0;
        cards[1].played_hours = 9.0;
        let r = reveal_of(cards.clone(), vec![steam(10)]);
        let s = r.stats.iter().find(|s| s.kind == StatKind::NearlyDone).unwrap();
        assert_eq!((s.value.as_str(), s.source.as_str()), ("2", "Over 80% of the way to the credits"));
        cards[0].target_hours = None;
        cards[1].played_hours = 12.0;
        cards[1].store_hours = 12.0;
        assert!(!kinds(&reveal_of(cards, vec![steam(10)])).contains(&StatKind::NearlyDone));
    }

    #[test]
    fn in_the_dark_needs_ten_percent_and_is_followed_by_no_hurry() {
        let mut cards = usual(20);
        cards[0].store_hours = 6.0;
        cards[0].played_hours = 6.0;
        cards[0].started = true;
        cards[1].started = false;
        assert!(!kinds(&reveal_of(cards.clone(), vec![steam(20)])).contains(&StatKind::Dark));
        cards[2].started = false;
        let r = reveal_of(cards, vec![steam(20)]);
        let s = r.stats.iter().find(|s| s.kind == StatKind::Dark).unwrap();
        assert_eq!((s.value.as_str(), s.label.as_str(), s.source.as_str()), ("2", "in the dark", "Never started. No hurry."));
    }

    #[test]
    fn installed_and_ready_counts_installed_games_never_started() {
        let mut cards = usual(10);
        cards[0].store_hours = 6.0;
        cards[0].played_hours = 6.0;
        assert!(!kinds(&reveal_of(cards.clone(), vec![steam(10)])).contains(&StatKind::Installed));
        for c in cards.iter_mut().skip(1).take(2) {
            c.started = false;
            c.installed = true;
        }
        let r = reveal_of(cards, vec![steam(10)]);
        let s = r.stats.iter().find(|s| s.kind == StatKind::Installed).unwrap();
        assert_eq!((s.value.as_str(), s.label.as_str()), ("2", "installed and ready"));
    }

    #[test]
    fn the_grid_follows_the_priority_order_and_stops_at_four() {
        let mut cards = usual(30);
        cards[0].store_hours = 40.0;
        cards[1].target_hours = Some(10.0);
        cards[1].played_hours = 9.0;
        cards[1].store_hours = 9.0;
        for c in cards.iter_mut().skip(2).take(6) {
            c.started = false;
            c.installed = true;
            c.genres = vec!["Puzzle".into()];
        }
        let r = reveal_of(cards, vec![steam(30)]);
        assert_eq!(kinds(&r), [StatKind::Hours, StatKind::NearlyDone, StatKind::Dark, StatKind::Installed]);
        assert!(r.stats.iter().all(|s| s.kind != StatKind::Genre));
    }

    #[test]
    fn genres_appear_only_when_there_are_no_hours() {
        let mut cards: Vec<CardIn> = (0..8).map(|i| CardIn { started: false, store_hours: 0.0, played_hours: 0.0, ..card(&format!("i{i}"), 0.0) }).collect();
        for (i, c) in cards.iter_mut().enumerate() {
            c.genres = if i < 5 { vec!["Puzzle".into()] } else { vec!["Platformer".into(), "Indie".into()] };
        }
        let mut i = input(cards, vec![store("itch.io", StoreState::Done, 8, false)]);
        i.lengths_pending = true;
        let r = build_reveal(Lang::English, &i, Case::NoHours).unwrap();
        let g: Vec<(&str, &str, &str)> = r.stats.iter().filter(|s| s.kind == StatKind::Genre).map(|s| (s.value.as_str(), s.label.as_str(), s.source.as_str())).collect();
        assert_eq!(g, [("5", "puzzle games", "Your biggest genre"), ("3", "indie games", "Next after that")]);
        assert!(r.stats.iter().any(|s| s.kind == StatKind::Estimating && s.value == "Estimating…"));
        assert!(!kinds(&r).iter().any(|k| matches!(k, StatKind::Hours | StatKind::Dark | StatKind::NearlyDone)));
        assert!(r.pace.starts_with("itch.io doesn't share play time, so Moth starts counting from your first session tonight"));
    }

    #[test]
    fn the_pace_sentence_says_about_and_ends_on_the_start() {
        let mut cards = usual(10);
        for c in cards.iter_mut().take(4) {
            c.target_hours = Some(20.0);
            c.played_hours = 4.0;
            c.store_hours = 4.0;
        }
        let r = reveal_of(cards.clone(), vec![steam(10)]);
        assert!(r.pace.contains("would take about 8 weeks at 8h a week."), "{}", r.pace);
        assert!(r.pace.starts_with("Of the games you've started, the 4 with a length"));
        assert!(r.pace.ends_with("You never need to finish them all. Here's where to start."));
        for c in cards.iter_mut().skip(4) {
            c.started = false;
        }
        assert!(reveal_of(cards.clone(), vec![steam(10)]).pace.starts_with("The 4 games you've started would take about 8 weeks"));
        for c in &mut cards {
            c.target_hours = None;
        }
        assert_eq!(reveal_of(cards, vec![steam(10)]).pace, "Moth learns how long games take you after a few sessions. Here's where to start.");
    }

    #[test]
    fn a_tiny_library_gets_three_stats_and_names() {
        let mut cards: Vec<CardIn> = ["Hades", "Stardew Valley", "Celeste", "Dead Cells", "Tunic"].iter().enumerate().map(|(i, n)| CardIn { name: (*n).into(), ..card(&format!("t{i}"), [96.0, 52.0, 41.0, 23.0, 0.0][i]) }).collect();
        for (c, t) in cards.iter_mut().zip([130.0, 70.0, 47.7, 40.0]) {
            c.target_hours = Some(t);
        }
        cards[4].installed = true;
        let r = reveal_of(cards, vec![steam(5)]);
        assert_eq!(r.case, Case::Tiny);
        assert_eq!((r.big.as_str(), r.sub.as_str()), ("5 games", "A small shelf you know well. All five from Steam."));
        assert_eq!(r.stats.len(), 3);
        assert_eq!(r.stats[1].source, "Celeste, 85% of the way");
        assert_eq!((r.stats[2].label.as_str(), r.stats[2].source.as_str()), ("waiting", "Tunic, never started. Good company for tonight."));
        assert_eq!(r.lit.unwrap().line.as_deref(), Some("More than your next two games put together."));
        assert_eq!(r.pace, "The four you've started would take about 2 months at 8h a week. Here's where to start.");
    }

    #[test]
    fn a_huge_library_is_reassured_and_a_failed_store_is_noted() {
        let mut cards = usual(2100);
        cards[0].store_hours = 30.0;
        for c in cards.iter_mut().skip(1).take(300) {
            c.started = false;
        }
        let mut s = vec![steam(600), store("Epic", StoreState::Failed, 0, true)];
        s[1].retry_minutes = Some(2);
        let i = input(cards, s);
        let r = build_reveal(Lang::English, &i, super::super::classify(&i)).unwrap();
        assert_eq!(r.case, Case::Huge);
        assert_eq!(r.sub, "From Steam so far.");
        assert_eq!(r.note.as_deref(), Some("Epic didn't answer. Moth shows what arrived and adds Epic's games when it's back, about 2 minutes from now."));
        let dark = r.stats.iter().find(|s| s.kind == StatKind::Dark).unwrap();
        assert_eq!(dark.source, "Waiting. Plenty to choose from.");
        assert!(r.stats.iter().all(|s| s.kind != StatKind::Estimating));
    }

    #[test]
    fn share_stats_fit_the_shape() {
        let mut cards = usual(20);
        cards[0].store_hours = 160.7;
        cards[0].name = "Stardew Valley".into();
        cards[1].target_hours = Some(10.0);
        cards[1].played_hours = 9.0;
        cards[1].store_hours = 9.0;
        for c in cards.iter_mut().skip(2).take(5) {
            c.started = false;
        }
        let r = reveal_of(cards, vec![steam(20)]);
        let p: Vec<String> = share_stats(Lang::English, &r, ShareShape::Portrait).iter().map(|s| format!("{} {}", s.value, s.label)).collect();
        assert_eq!(p, ["170h played, from my stores", "160.7h in Stardew Valley", "1 nearly done", "5 waiting in the dark"]);
        let l: Vec<String> = share_stats(Lang::English, &r, ShareShape::Landscape).iter().map(|s| format!("{} {}", s.value, s.label)).collect();
        assert_eq!(l, ["170h played", "160.7h in Stardew Valley", "5 in the dark"]);
        assert_eq!(r.share.portrait, share_stats(Lang::English, &r, ShareShape::Portrait));
        assert_eq!(r.share.landscape, share_stats(Lang::English, &r, ShareShape::Landscape));
    }
}
