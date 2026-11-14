//! Which variant of first run applies, the stores step, the lighting-up
//! screen and the nothing-came-in screen.

use serde::Serialize;

use crate::i18n::{tr, tr_with, Lang};

use super::reveal::{hours_source, total_store_hours, HOURS_MIN};
use super::{join_and, plural, thousands, CardIn, FirstRunInput, StoreIn, StoreState, HUGE_MIN, SAMPLE_COVERS, TINY_MAX};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunCase"))]
#[serde(rename_all = "snake_case")]
pub enum Case {
    Usual,
    Huge,
    Tiny,
    NoHours,
    NoStores,
    /// Nothing is in the library yet, but a store is still importing or waiting for its login.
    Importing,
    StoreFailed,
    EstimatesLoading,
}

pub(crate) fn has_hours(stores: &[StoreIn]) -> bool {
    stores.iter().any(|s| s.has_data() && s.reports_hours)
}

pub(crate) fn contributing(stores: &[StoreIn]) -> Vec<&StoreIn> {
    stores.iter().filter(|s| s.has_data() && s.count > 0).collect()
}

/// One case per run, most specific first. The library decides before the store states: any game
/// in it means first run has something to show, whatever the stores last said. A failed store's note and a pick's
/// "Estimating…" show up in any case; they only name the case when nothing
/// more specific applies.
pub fn classify(input: &FirstRunInput) -> Case {
    let n = input.cards.len();
    if n == 0 && input.stores.iter().any(|s| matches!(s.state, StoreState::Importing | StoreState::Waiting)) {
        Case::Importing
    } else if n == 0 {
        Case::NoStores
    } else if n <= TINY_MAX {
        Case::Tiny
    } else if n >= HUGE_MIN {
        Case::Huge
    } else if !has_hours(&input.stores) {
        Case::NoHours
    } else if input.stores.iter().any(|s| s.state == StoreState::Failed) {
        Case::StoreFailed
    } else if input.lengths_pending && input.cards.iter().any(|c| c.length().is_none()) {
        Case::EstimatesLoading
    } else {
        Case::Usual
    }
}

pub fn retry_text(lang: Lang, minutes: u32) -> String {
    match minutes {
        0 | 1 => tr(lang, "about a minute from now"),
        2..=59 => tr_with(lang, "about {} minutes from now", &[&minutes.to_string()]),
        60..=89 => tr(lang, "about an hour from now"),
        _ => tr_with(lang, "about {} hours from now", &[&((minutes + 30) / 60).to_string()]),
    }
}

pub(crate) fn failed_note(lang: Lang, stores: &[StoreIn]) -> Option<String> {
    let failed: Vec<&StoreIn> = stores.iter().filter(|s| s.state == StoreState::Failed).collect();
    if failed.is_empty() {
        return None;
    }
    let names: Vec<String> = failed.iter().map(|s| s.name.clone()).collect();
    let when = failed.iter().filter_map(|s| s.retry_minutes).min().map(|m| retry_text(lang, m));
    let note = match (names.len(), when) {
        (1, None) => tr_with(lang, "{1} didn't answer. Moth shows what arrived and adds {1}'s games when it's back.", &[&names[0]]),
        (1, Some(w)) => tr_with(lang, "{1} didn't answer. Moth shows what arrived and adds {1}'s games when it's back, {2}.", &[&names[0], &w]),
        (_, None) => tr_with(lang, "{} didn't answer. Moth shows what arrived and adds their games when they're back.", &[&join_and(lang, &names)]),
        (_, Some(w)) => tr_with(lang, "{1} didn't answer. Moth shows what arrived and adds their games when they're back, {2}.", &[&join_and(lang, &names), &w]),
    };
    Some(note)
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunCoverLight"))]
pub struct CoverLight {
    pub appid: String,
    /// The game's name, so a cover with no art can show a placeholder tile named after it.
    pub name: String,
    pub hours: f64,
    pub lit: bool,
    pub brightness: f64,
    /// "96h", or "Not started" under a cover that was never played.
    pub hours_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunStoreProgress"))]
pub struct StoreProgress {
    pub id: String,
    pub name: String,
    pub count: u32,
    pub state: StoreState,
    /// "Steam 812", "Epic 179 so far" or "Epic didn't answer".
    pub label: String,
}

pub fn store_progress(lang: Lang, s: &StoreIn) -> StoreProgress {
    let label = match s.state {
        StoreState::Failed => tr_with(lang, "{} didn't answer", &[&s.name]),
        StoreState::Importing => tr_with(lang, "{} {} so far", &[&s.name, &thousands(lang, i64::from(s.count))]),
        _ => tr_with(lang, "{} {}", &[&s.name, &thousands(lang, i64::from(s.count))]),
    };
    StoreProgress { id: s.id.clone(), name: s.name.clone(), count: s.count, state: s.state, label }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunLighting"))]
pub struct LightingView {
    pub title: String,
    pub counters: Vec<String>,
    pub stores: Vec<StoreProgress>,
    pub covers: Vec<CoverLight>,
    /// "Showing 600 of 5,012 covers"
    pub shown_note: Option<String>,
    pub see_label: String,
    /// One store has finished.
    pub can_see: bool,
}

pub const BRIGHTNESS_FLOOR: f64 = 0.62;

/// A deterministic sample for the cover field: the most played always make
/// it, the rest are spread evenly through the hours order. Fewer cards than
/// `max` come back whole.
pub fn sample_covers(cards: &[CardIn], max: usize) -> Vec<&CardIn> {
    let mut by: Vec<&CardIn> = cards.iter().collect();
    by.sort_by(|a, b| b.store_hours.total_cmp(&a.store_hours).then_with(|| a.id.cmp(&b.id)));
    if by.len() <= max {
        return by;
    }
    let keep = max / 6;
    let rest = by.split_off(keep);
    let need = max - keep;
    by.extend((0..need).map(|k| rest[k * rest.len() / need]));
    by
}

fn brightness(hours: f64, top: f64) -> f64 {
    if hours <= 0.0 || top <= 0.0 {
        return BRIGHTNESS_FLOOR;
    }
    let b = BRIGHTNESS_FLOOR + (1.0 - BRIGHTNESS_FLOOR) * (hours / top).min(1.0);
    (b * 100.0).round() / 100.0
}

fn counters(lang: Lang, input: &FirstRunInput, case: Case) -> Vec<String> {
    let cards = &input.cards;
    let n = cards.len();
    if case == Case::Importing {
        let so_far: u32 = input.stores.iter().map(|s| s.count).sum();
        let mut out = vec![tr(lang, "Your games are still arriving")];
        if so_far > 0 {
            out.push(tr_with(lang, "{} so far", &[&plural(lang, so_far, "{} game", "{} games")]));
        }
        return out;
    }
    let hours = has_hours(&input.stores);
    let total = total_store_hours(cards);
    let hours_h = thousands(lang, total.round() as i64);
    if case == Case::Tiny {
        let names: Vec<String> = contributing(&input.stores).iter().map(|s| s.name.clone()).collect();
        let games = plural(lang, n as u32, "{} game", "{} games");
        let mut out = vec![if names.is_empty() { games } else { tr_with(lang, "{}, from {}", &[&games, &join_and(lang, &names)]) }];
        if hours && total >= HOURS_MIN {
            out.push(tr_with(lang, "{}h played, before Moth", &[&hours_h]));
        }
        return out;
    }
    if !hours {
        let ready = cards.iter().filter(|c| c.installed && !c.started).count();
        let mut out = vec![plural(lang, n as u32, "{} game", "{} games")];
        if ready > 0 {
            out.push(tr_with(lang, "{} installed", &[&thousands(lang, ready as i64)]));
        }
        if input.lengths_pending {
            out.push(tr(lang, "Lengths arriving from HowLongToBeat"));
        }
        return out;
    }
    let mut out = vec![tr_with(lang, "{} games, each counted once", &[&thousands(lang, n as i64)])];
    if total >= HOURS_MIN {
        out.push(tr_with(lang, "{}h played, from {}, before Moth", &[&hours_h, &hours_source(lang, &input.stores)]));
    }
    let dark = cards.iter().filter(|c| !c.started).count();
    if dark > 0 {
        out.push(tr_with(lang, "{} never started, waiting in the dark", &[&thousands(lang, dark as i64)]));
    }
    out
}

/// The full-bleed "Your library is lighting up" screen; `None` when nothing came in.
pub fn lighting_view(lang: Lang, input: &FirstRunInput, case: Case) -> Option<LightingView> {
    if case == Case::NoStores {
        return None;
    }
    let sample = sample_covers(&input.cards, if case == Case::Huge { SAMPLE_COVERS } else { usize::MAX });
    let top = sample.first().map_or(0.0, |c| c.store_hours);
    let covers = sample.iter().map(|c| CoverLight { appid: c.id.clone(), name: c.name.clone(), hours: c.store_hours, lit: c.store_hours > 0.0, brightness: brightness(c.store_hours, top), hours_label: if c.store_hours > 0.0 { crate::format::fh(c.store_hours) } else { tr(lang, "Not started") } }).collect();
    let total = input.cards.len();
    Some(LightingView {
        title: tr(lang, "Your library is lighting up"),
        counters: counters(lang, input, case),
        stores: input.stores.iter().filter(|s| s.state != StoreState::Idle).map(|s| store_progress(lang, s)).collect(),
        covers,
        shown_note: (case == Case::Huge && total > SAMPLE_COVERS).then(|| tr_with(lang, "Showing {} of {} covers", &[&thousands(lang, SAMPLE_COVERS as i64), &thousands(lang, total as i64)])),
        see_label: tr(lang, "See what's in it"),
        can_see: case != Case::Importing
            && (input.stores.iter().any(|s| s.state == StoreState::Done || (s.state == StoreState::Failed && s.count > 0)) || (!input.cards.is_empty() && !input.stores.iter().any(|s| s.state == StoreState::Importing))),
    })
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunNoStores"))]
pub struct NoStoresView {
    pub title: String,
    pub body: String,
    pub things: Vec<String>,
    pub action: String,
    pub look_label: String,
    /// Goes back to the stores step.
    pub connect_label: String,
    /// Inside the empty slot where the first game will go.
    pub slot_label: String,
}

pub fn no_stores_view(lang: Lang, input: &FirstRunInput) -> NoStoresView {
    let tried: Vec<String> = input.stores.iter().filter(|s| s.has_data()).map(|s| s.name.clone()).collect();
    let body = if tried.is_empty() {
        tr(lang, "No stores connected, so there's no history to bring in. From now on Moth keeps it for you.")
    } else {
        tr_with(lang, "Nothing came in from {} yet, so there's no history to bring in. From now on Moth keeps it for you.", &[&join_and(lang, &tried)])
    };
    NoStoresView {
        title: tr(lang, "Moth starts from tonight"),
        body,
        things: vec![
            tr(lang, "It records any game it sees start on this computer."),
            tr(lang, "After a few sessions it knows how long games take you."),
            tr(lang, "Add a game to Up next and it plans your week around it."),
        ],
        action: tr(lang, "Add a game you're playing"),
        look_label: tr(lang, "Look around first"),
        connect_label: tr(lang, "Connect a store after all"),
        slot_label: tr(lang, "Your first game goes here"),
    }
}


#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::*;

    fn case_of(cards: Vec<CardIn>, stores: Vec<StoreIn>) -> Case {
        classify(&input(cards, stores))
    }

    #[test]
    fn each_case_is_picked_by_its_own_rule() {
        let s = vec![steam(10)];
        assert_eq!(case_of(lib(40), s.clone()), Case::Usual);
        assert_eq!(case_of(lib(5), s.clone()), Case::Tiny);
        assert_eq!(case_of(lib(6), s.clone()), Case::Usual);
        assert_eq!(case_of(lib(1999), s.clone()), Case::Usual);
        assert_eq!(case_of(lib(2000), s.clone()), Case::Huge);
        assert_eq!(case_of(lib(40), vec![store("itch.io", StoreState::Done, 40, false)]), Case::NoHours);
        assert_eq!(case_of(lib(40), vec![steam(30), store("Epic", StoreState::Failed, 0, true)]), Case::StoreFailed);
        assert_eq!(case_of(vec![], vec![store("Steam", StoreState::Idle, 0, true)]), Case::NoStores);
        assert_eq!(case_of(vec![], vec![steam(0)]), Case::NoStores);
        assert_eq!(case_of(lib(40), vec![store("Steam", StoreState::Waiting, 0, true)]), Case::NoHours, "games in the library are never 'no stores'");
        assert_eq!(case_of(lib(40), vec![store("Steam", StoreState::Failed, 40, true)]), Case::StoreFailed, "a store that failed after importing still counts");
        assert_eq!(case_of(lib(2500), vec![store("Steam", StoreState::Failed, 2500, true)]), Case::Huge);
        assert_eq!(case_of(vec![], vec![store("Steam", StoreState::Importing, 0, true)]), Case::Importing);
        assert_eq!(case_of(vec![], vec![store("Steam", StoreState::Waiting, 0, true)]), Case::Importing);
        assert_eq!(case_of(vec![], vec![store("Steam", StoreState::Importing, 0, true), store("GOG", StoreState::Failed, 0, true)]), Case::Importing);
        assert_eq!(case_of(vec![], vec![store("Steam", StoreState::Failed, 0, true)]), Case::NoStores);
        let mut pending = input(lib(40), s);
        pending.lengths_pending = true;
        assert_eq!(classify(&pending), Case::EstimatesLoading);
        pending.cards.iter_mut().for_each(|c| c.target_hours = Some(10.0));
        assert_eq!(classify(&pending), Case::Usual);
    }

    #[test]
    fn the_store_note_names_the_store_and_when_it_retries() {
        let mut epic = store("Epic", StoreState::Failed, 0, true);
        assert_eq!(failed_note(Lang::English, &[steam(1), epic.clone()]).as_deref(), Some("Epic didn't answer. Moth shows what arrived and adds Epic's games when it's back."));
        epic.retry_minutes = Some(1);
        assert!(failed_note(Lang::English, &[epic.clone()]).unwrap().ends_with("when it's back, about a minute from now."));
        let gog = store("GOG", StoreState::Failed, 0, true);
        assert_eq!(failed_note(Lang::English, &[epic, gog]).as_deref(), Some("Epic and GOG didn't answer. Moth shows what arrived and adds their games when they're back, about a minute from now."));
        assert!(failed_note(Lang::English, &[steam(1)]).is_none());
        assert_eq!((retry_text(Lang::English, 2), retry_text(Lang::English, 75), retry_text(Lang::English, 180)), ("about 2 minutes from now".to_string(), "about an hour from now".to_string(), "about 3 hours from now".to_string()));
    }

    #[test]
    fn the_progress_line_says_so_far_while_importing_and_names_a_store_that_failed() {
        let mut epic = store("Epic", StoreState::Importing, 1179, true);
        assert_eq!(store_progress(Lang::English, &epic).label, "Epic 1,179 so far");
        assert_eq!(store_progress(Lang::English, &steam(812)).label, "Steam 812");
        epic.state = StoreState::Failed;
        assert_eq!(store_progress(Lang::English, &epic).label, "Epic didn't answer");
    }

    #[test]
    fn the_cover_sample_is_deterministic_sized_and_keeps_the_most_played() {
        let cards: Vec<CardIn> = (0..5012).map(|i| card(&format!("g{i:05}"), if i % 7 == 0 { f64::from(i % 90) + 1.0 } else { 0.0 })).collect();
        let a: Vec<&str> = sample_covers(&cards, 600).iter().map(|c| c.id.as_str()).collect();
        let mut shuffled = cards.clone();
        shuffled.reverse();
        let b: Vec<&str> = sample_covers(&shuffled, 600).iter().map(|c| c.id.as_str()).collect();
        assert_eq!(a.len(), 600);
        assert_eq!(a, b);
        let unique: std::collections::HashSet<&&str> = a.iter().collect();
        assert_eq!(unique.len(), 600);
        let top = cards.iter().map(|c| c.store_hours).fold(0.0, f64::max);
        assert!(sample_covers(&cards, 600)[0].store_hours == top);
        assert_eq!(sample_covers(&cards[..40], 600).len(), 40);
    }

    #[test]
    fn lighting_counters_name_their_source() {
        let mut cards = lib(1250);
        for c in cards.iter_mut().take(312) {
            c.started = false;
            c.store_hours = 0.0;
            c.played_hours = 0.0;
        }
        let i = input(cards, vec![steam(1250)]);
        let v = lighting_view(Lang::English, &i, Case::Usual).unwrap();
        assert_eq!(v.counters, ["1,250 games, each counted once", "938h played, from Steam, before Moth", "312 never started, waiting in the dark"]);
        assert!(v.shown_note.is_none() && v.can_see && v.covers.len() == 1250);
        assert!(v.covers.iter().all(|c| c.brightness >= BRIGHTNESS_FLOOR && c.brightness <= 1.0));
        assert!(v.covers.iter().any(|c| !c.lit && c.brightness == BRIGHTNESS_FLOOR));
    }

    #[test]
    fn a_huge_library_says_how_many_covers_it_shows() {
        let i = input(lib(5012), vec![steam(5012)]);
        let v = lighting_view(Lang::English, &i, Case::Huge).unwrap();
        assert_eq!((v.covers.len(), v.shown_note.as_deref()), (600, Some("Showing 600 of 5,012 covers")));
    }

    #[test]
    fn lighting_for_tiny_and_no_hours_libraries_reads_differently() {
        let tiny = input(lib(5), vec![steam(5)]);
        assert_eq!(lighting_view(Lang::English, &tiny, Case::Tiny).unwrap().counters, ["5 games, from Steam", "5h played, before Moth"]);
        let mut cards = lib(84);
        for (i, c) in cards.iter_mut().enumerate() {
            c.started = false;
            c.store_hours = 0.0;
            c.installed = i < 12;
        }
        let mut itch = input(cards, vec![store("itch.io", StoreState::Done, 84, false)]);
        itch.lengths_pending = true;
        assert_eq!(lighting_view(Lang::English, &itch, Case::NoHours).unwrap().counters, ["84 games", "12 installed", "Lengths arriving from HowLongToBeat"]);
        assert!(lighting_view(Lang::English, &input(vec![], vec![]), Case::NoStores).is_none());
    }

    #[test]
    fn see_whats_in_it_waits_for_one_finished_store() {
        let mut i = input(lib(10), vec![store("Steam", StoreState::Importing, 10, true)]);
        assert!(!lighting_view(Lang::English, &i, Case::Usual).unwrap().can_see);
        i.stores[0].state = StoreState::Done;
        assert!(lighting_view(Lang::English, &i, Case::Usual).unwrap().can_see);
        i.stores[0].state = StoreState::Failed;
        assert!(lighting_view(Lang::English, &i, Case::Usual).unwrap().can_see, "a failed sync leaves the imported games to look at");
    }

    #[test]
    fn see_whats_in_it_lights_for_games_that_came_from_no_listed_store() {
        let mut i = input(lib(3), vec![store("Steam", StoreState::Idle, 0, true)]);
        assert!(lighting_view(Lang::English, &i, Case::Usual).unwrap().can_see, "phone games alone are something to look at");
        i.stores[0].state = StoreState::Importing;
        assert!(!lighting_view(Lang::English, &i, Case::Usual).unwrap().can_see);
    }

    #[test]
    fn nothing_came_in_says_what_moth_does_from_tonight() {
        let v = no_stores_view(Lang::English, &input(vec![], vec![]));
        assert_eq!((v.title.as_str(), v.action.as_str(), v.things.len()), ("Moth starts from tonight", "Add a game you're playing", 3));
        assert!(v.body.starts_with("No stores connected, so there's no history to bring in."));
        let v = no_stores_view(Lang::English, &input(vec![], vec![steam(0)]));
        assert!(v.body.starts_with("Nothing came in from Steam yet"));
    }
}
