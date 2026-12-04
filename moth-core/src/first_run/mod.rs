//! First run (v21 section 3): the pure model behind the seven-step setup.
//! Rules and decisions are in src-tauri/README.md, "First run model".

use std::collections::HashMap;

use chrono::NaiveDate;
use serde::Serialize;

use crate::i18n::{tr, tr_with, Lang};
use crate::planner;

pub mod cases;
pub mod copy;
pub mod picks;
pub mod reveal;
pub mod sources;

pub use cases::{classify, import_bar, lamp, lighting_view, no_stores_view, progress_line, retry_text, sample_covers, Case, Counter, ImportBar, ImportState, Lamp, LampState, LightingView, NoStoresView};
pub use copy::{evenings, hello_copy, landing_toast, EveningsView, HelloCopy, LANDING_TOAST};
pub use picks::{first_three, Candidate, first_three_plan_line, first_three_view, FirstThreeView, Pick, Slot};
pub use sources::{sources_screen, stores_screen, FolderIn, NearbyIn, SourceIn, SourcesIn, SourcesScreen, StoresScreen};
pub use reveal::{build_reveal, share_stats, Reveal, RevealShare, ShareShape, ShareStat};

pub const DEFAULT_HOURS: u32 = 8;
pub const SAMPLE_COVERS: usize = 600;
pub const HUGE_MIN: usize = 2000;
pub const TINY_MAX: usize = 5;
pub const DOTS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunStoreState"))]
#[serde(rename_all = "snake_case")]
pub enum StoreState {
    Idle,
    Waiting,
    Importing,
    Done,
    Failed,
}

impl StoreState {
    pub fn is_connected(self) -> bool {
        matches!(self, Self::Importing | Self::Done)
    }
}

impl StoreIn {
    /// Connected and answering, or failed on a later sync after games already came in: the games
    /// are in the library, so the store still counts.
    pub fn has_data(&self) -> bool {
        self.state.is_connected() || (self.state == StoreState::Failed && self.count > 0)
    }
}

#[derive(Debug, Clone)]
pub struct StoreIn {
    pub id: String,
    pub name: String,
    pub state: StoreState,
    pub count: u32,
    /// Whether the store hands over play time at all (itch.io does not).
    pub reports_hours: bool,
    pub retry_minutes: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct CardIn {
    pub id: String,
    pub name: String,
    /// The store it is shown as coming from ("Steam").
    pub store: String,
    pub played_hours: f64,
    pub store_hours: f64,
    pub started: bool,
    pub installed: bool,
    pub installed_on: Option<NaiveDate>,
    pub last_played: Option<NaiveDate>,
    pub genres: Vec<String>,
    /// HowLongToBeat main story, or the player's own target.
    pub target_hours: Option<f64>,
    pub copies: u32,
    /// Finished, dropped, endless or set aside: it counts everywhere but is never offered as a pick.
    pub settled: bool,
    /// Its cover is stored on this device.
    pub cover_stored: bool,
}

impl CardIn {
    pub fn hours(&self) -> f64 {
        self.played_hours.max(self.store_hours)
    }

    pub fn length(&self) -> Option<f64> {
        self.target_hours.filter(|t| *t > 0.0)
    }

    pub fn progress(&self) -> Option<f64> {
        self.length().map(|t| self.hours() / t)
    }

    pub fn hours_left(&self) -> Option<f64> {
        planner::hours_left(self.hours(), self.length())
    }
}

#[derive(Debug, Clone)]
pub struct FirstRunInput {
    pub cards: Vec<CardIn>,
    pub stores: Vec<StoreIn>,
    pub hours_per_week: f64,
    pub week_start: String,
    pub today: NaiveDate,
    pub genre_hours: HashMap<String, f64>,
    /// HowLongToBeat lengths are still arriving.
    pub lengths_pending: bool,
    /// The cover cache is storing covers right now.
    pub covers_filling: bool,
}

pub(crate) use crate::i18n::helpers::{duration_text, join_and, plural, thousands};

pub(crate) fn number_word(lang: Lang, n: usize) -> String {
    const WORDS: [&str; 11] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    WORDS.get(n).map_or_else(|| thousands(lang, n as i64), |w| tr(lang, w))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunStep"))]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Hello,
    /// "Where do you play?": every store, console, pairing and the optional price key on one screen.
    Stores,
    /// The old second source screen, merged into Stores. Kept so a saved ordinal 2 still resumes; never in `steps`.
    Sources,
    Evenings,
    Lighting,
    Reveal,
    FirstThree,
    /// Replaces Lighting, Reveal and FirstThree when nothing came in.
    StartsTonight,
}

impl Step {
    /// Which of the six dots the screen sits under.
    pub fn dot(self) -> usize {
        match self {
            Self::Hello => 0,
            Self::Stores | Self::Sources => 1,
            Self::Evenings => 2,
            Self::Lighting => 3,
            Self::Reveal | Self::StartsTonight => 4,
            Self::FirstThree => 5,
        }
    }
}

pub fn steps(case: Case) -> Vec<Step> {
    let mut out = vec![Step::Hello, Step::Stores, Step::Evenings];
    if case == Case::NoStores {
        out.push(Step::StartsTonight);
    } else if case == Case::Importing {
        out.push(Step::Lighting);
    } else {
        out.extend([Step::Lighting, Step::Reveal, Step::FirstThree]);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunDot"))]
#[serde(rename_all = "snake_case")]
pub enum Dot {
    Done,
    Current,
    ToCome,
}

pub fn dots(step: Step) -> Vec<Dot> {
    (0..DOTS).map(|i| if i < step.dot() { Dot::Done } else if i == step.dot() { Dot::Current } else { Dot::ToCome }).collect()
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunStepDots"))]
pub struct StepDots {
    pub step: Step,
    pub dots: Vec<Dot>,
    /// "Step 3 of 6", beside the dots.
    pub label: String,
}

/// The words that do not depend on the library: Hello, the dots and the landing toast.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunCopy"))]
pub struct FirstRunCopy {
    pub hello: HelloCopy,
    pub dots: Vec<StepDots>,
    pub landing_toast: String,
}

/// "Step 3 of 6": the screen's dot, counted from one, of all the dots.
pub fn step_label(lang: Lang, step: Step) -> String {
    tr_with(lang, "Step {} of {}", &[&thousands(lang, (step.dot() + 1) as i64), &thousands(lang, DOTS as i64)])
}

pub fn shared_copy(lang: Lang) -> FirstRunCopy {
    let screens = [Step::Hello, Step::Stores, Step::Sources, Step::Evenings, Step::Lighting, Step::Reveal, Step::FirstThree, Step::StartsTonight];
    FirstRunCopy {
        hello: hello_copy(lang),
        dots: screens.iter().map(|s| StepDots { step: *s, dots: dots(*s), label: step_label(lang, *s) }).collect(),
        landing_toast: landing_toast(lang),
    }
}

/// First run is for an empty library only: a library with games or sessions
/// never triggers it, whatever the flag says.
pub fn is_due(onboarding_done: bool, game_count: usize, session_count: usize) -> bool {
    !onboarding_done && game_count == 0 && session_count == 0
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunView"))]
pub struct FirstRunView {
    pub case: Case,
    pub steps: Vec<Step>,
    pub stores: StoresScreen,
    pub sources: SourcesScreen,
    pub evenings: EveningsView,
    pub lighting: Option<LightingView>,
    pub reveal: Option<Reveal>,
    pub first_three: Option<FirstThreeView>,
    pub no_stores: Option<NoStoresView>,
    /// The import's lamp beside the dots on the steps that have no import bar of their own.
    pub lamp: Option<Lamp>,
    pub landing_toast: String,
}

pub fn build(lang: Lang, input: &FirstRunInput, sources: &SourcesIn) -> FirstRunView {
    let case = classify(input);
    FirstRunView {
        case,
        steps: steps(case),
        stores: stores_screen(lang, sources),
        sources: sources_screen(lang, sources),
        evenings: evenings(lang, input.hours_per_week, &input.week_start),
        lighting: lighting_view(lang, input, case),
        reveal: build_reveal(lang, input, case),
        first_three: first_three_view(lang, input, case),
        no_stores: (case == Case::NoStores).then(|| no_stores_view(lang, input)),
        lamp: lamp(lang, input, case),
        landing_toast: landing_toast(lang),
    }
}

#[cfg(test)]
pub(crate) mod testkit {
    use super::*;

    pub fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    pub fn card(id: &str, hours: f64) -> CardIn {
        CardIn { id: id.into(), name: format!("Game {id}"), store: "Steam".into(), played_hours: hours, store_hours: hours, started: hours >= 0.5, copies: 1, ..CardIn::default() }
    }

    /// `n` started one-hour games with no length, none installed.
    pub fn lib(n: usize) -> Vec<CardIn> {
        (0..n).map(|i| card(&format!("g{i:04}"), 1.0)).collect()
    }

    pub fn store(name: &str, state: StoreState, count: u32, reports_hours: bool) -> StoreIn {
        StoreIn { id: name.to_lowercase(), name: name.into(), state, count, reports_hours, retry_minutes: None }
    }

    pub fn steam(count: u32) -> StoreIn {
        store("Steam", StoreState::Done, count, true)
    }

    pub fn input(cards: Vec<CardIn>, stores: Vec<StoreIn>) -> FirstRunInput {
        FirstRunInput { cards, stores, hours_per_week: 8.0, week_start: "monday".into(), today: day(2026, 9, 26), genre_hours: HashMap::new(), lengths_pending: false, covers_filling: false }
    }
}

#[cfg(test)]
mod tests {
    use super::testkit::*;
    use super::*;

    #[test]
    fn first_run_is_due_only_for_an_empty_library() {
        assert!(is_due(false, 0, 0));
        assert!(!is_due(true, 0, 0));
        assert!(!is_due(false, 1, 0));
        assert!(!is_due(false, 0, 1));
    }

    #[test]
    fn six_dots_and_one_source_screen_follows_hello() {
        assert_eq!(steps(Case::Usual), [Step::Hello, Step::Stores, Step::Evenings, Step::Lighting, Step::Reveal, Step::FirstThree]);
        let dot_set: std::collections::BTreeSet<usize> = steps(Case::Usual).iter().map(|s| s.dot()).collect();
        assert_eq!(dot_set.len(), DOTS);
        assert_eq!(dots(Step::Evenings), [Dot::Done, Dot::Done, Dot::Current, Dot::ToCome, Dot::ToCome, Dot::ToCome]);
        assert_eq!(dots(Step::Sources), dots(Step::Stores), "a saved Sources step sits under the Stores dot");
    }

    #[test]
    fn no_stores_skips_lighting_reveal_and_first_three() {
        assert_eq!(steps(Case::NoStores), [Step::Hello, Step::Stores, Step::Evenings, Step::StartsTonight]);
        let v = build(Lang::English, &input(vec![], vec![store("Steam", StoreState::Idle, 0, true)]), &SourcesIn::default());
        assert!(v.reveal.is_none() && v.lighting.is_none() && v.first_three.is_none() && v.no_stores.is_some());
        assert_eq!(v.stores.tiles.len(), 3);
        assert_eq!(v.sources.tiles.len(), 4);
    }

    #[test]
    fn an_empty_library_with_a_store_still_importing_waits_on_lighting() {
        assert_eq!(steps(Case::Importing), [Step::Hello, Step::Stores, Step::Evenings, Step::Lighting]);
        let v = build(Lang::English, &input(vec![], vec![store("Steam", StoreState::Importing, 120, true)]), &SourcesIn::default());
        assert_eq!(v.case, Case::Importing);
        assert!(v.no_stores.is_none() && v.reveal.is_none() && v.first_three.is_none());
        let l = v.lighting.unwrap();
        assert_eq!(l.counters, ["Your games are still loading", "120 games so far"]);
        assert!(!l.can_see);
        let none_yet = build(Lang::English, &input(vec![], vec![store("Steam", StoreState::Importing, 0, true)]), &SourcesIn::default());
        assert_eq!(none_yet.lighting.unwrap().counters, ["Your games are still loading"]);
    }

    #[test]
    fn the_shared_copy_has_a_dot_row_for_every_screen() {
        let c = shared_copy(Lang::English);
        assert_eq!(c.dots.len(), 8);
        assert!(c.dots.iter().all(|d| d.dots.len() == DOTS));
        assert_eq!(c.landing_toast, LANDING_TOAST);
        let evenings = c.dots.iter().find(|d| d.step == Step::Evenings).unwrap();
        assert_eq!(evenings.label, "Step 3 of 6");
        assert_eq!(c.dots.iter().find(|d| d.step == Step::FirstThree).unwrap().label, "Step 6 of 6");
    }

    #[test]
    fn genre_and_list_helpers_read_naturally() {
        assert_eq!(join_and(Lang::English, &["Steam".into(), "GOG".into(), "Epic".into()]), "Steam, GOG and Epic");
        assert_eq!(number_word(Lang::English, 4), "four");
        assert_eq!(number_word(Lang::English, 32), "32");
    }
}
