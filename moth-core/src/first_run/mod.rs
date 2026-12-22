//! First run (v21 section 3): the pure model behind the seven-dot setup (eight on a desktop, with the Steam library step).
//! Rules and decisions are in src-tauri/README.md, "First run model".

use std::collections::HashMap;

use chrono::NaiveDate;
use serde::Serialize;

use crate::i18n::{tr, tr_with, Lang};
use crate::planner;

pub mod cases;
pub mod copy;
pub mod phone;
pub mod picks;
pub mod reveal;
pub mod sources;
pub mod steam_library;

pub use cases::{classify, import_bar, lamp, lighting_view, no_stores_view, progress_line, retry_text, sample_covers, Case, Counter, ImportBar, ImportState, Lamp, LampState, LightingView, NoStoresView};
pub use copy::{device_languages, evenings, hello_copy, landing_toast, profile_copy, DeviceLanguage, EveningsView, HelloCopy, ProfileCopy, LANDING_TOAST};
pub use phone::{paired_view, phone_copy, phone_dots, phone_resume, phone_step_label, steps_phone, PairedIn, PairedPhase, PairedStore, PairedView, PeerIn, PhoneCopy, PhoneResume, PHONE_DOTS};
pub use picks::{first_three, Candidate, first_three_plan_line, first_three_view, FirstThreeView, Pick, Slot};
pub use sources::{sources_screen, stores_screen, FolderIn, NearbyIn, SourceIn, SourcesIn, SourcesScreen, StoresScreen};
pub use reveal::{build_reveal, share_stats, Reveal, RevealShare, ShareShape, ShareStat};
pub use steam_library::{steam_library_copy, SteamLibraryCopy};

pub const DEFAULT_HOURS: u32 = 8;
pub const SAMPLE_COVERS: usize = 600;
pub const HUGE_MIN: usize = 2000;
pub const TINY_MAX: usize = 5;
/// The dot row on a phone; a desktop adds the Steam library step.
pub const DOTS: usize = 7;
pub const DESKTOP_DOTS: usize = 8;

/// How many dots the row has on this kind of device.
pub fn dot_count(desktop: bool) -> usize {
    if desktop { DESKTOP_DOTS } else { DOTS }
}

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
    /// A desktop build (Windows, Linux, Steam Deck): Steam's own files can be on this machine, so the Steam library step is in the flow.
    pub desktop: bool,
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
    /// "Set up your profile", right after Hello. Ordinal 8.
    Profile,
    /// The phone's first step, "Sync with your other device". Ordinal 9.
    Sync,
    /// The phone's "Let Moth see which games you open". Ordinal 10.
    PhoneGames,
    /// "Found your Steam library", after Profile on a desktop only. Ordinal 11.
    SteamLibrary,
}

impl Step {
    /// Every stored ordinal and its step: the position in this list is what `first_run_state.step` holds. A `None` slot
    /// would be an ordinal no build writes; every slot is in use today.
    pub const BY_ORDINAL: [Option<Step>; 12] = [
        Some(Self::Hello),
        Some(Self::Stores),
        Some(Self::Sources),
        Some(Self::Evenings),
        Some(Self::Lighting),
        Some(Self::Reveal),
        Some(Self::FirstThree),
        Some(Self::StartsTonight),
        Some(Self::Profile),
        Some(Self::Sync),
        Some(Self::PhoneGames),
        Some(Self::SteamLibrary),
    ];

    /// The highest ordinal a row may hold.
    pub const MAX_ORDINAL: u8 = (Self::BY_ORDINAL.len() - 1) as u8;

    pub fn ordinal(self) -> u8 {
        Self::BY_ORDINAL.iter().position(|s| *s == Some(self)).unwrap_or(0) as u8
    }

    pub fn from_ordinal(ordinal: u8) -> Option<Step> {
        Self::BY_ORDINAL.get(usize::from(ordinal)).copied().flatten()
    }

    /// Where the screen sits in the flow, for "before" and "after": Profile (ordinal 8) comes second and the Steam library
    /// step (ordinal 11) third. The phone's Sync and PhoneGames stand where Hello does, ahead of Stores and Evenings.
    pub fn rank(self) -> u8 {
        match self {
            Self::Hello | Self::Sync | Self::PhoneGames => 0,
            Self::Profile => 1,
            Self::SteamLibrary => 2,
            other => other.ordinal() + 2,
        }
    }

    /// Which dot the screen sits under: seven on a phone, eight on a desktop, where the Steam library step takes the third.
    /// The phone's own steps have their own row (`phone_dots`).
    pub fn dot(self, desktop: bool) -> usize {
        let after_profile = usize::from(desktop);
        match self {
            Self::Hello | Self::Sync | Self::PhoneGames => 0,
            Self::Profile => 1,
            Self::SteamLibrary => 2,
            Self::Stores | Self::Sources => 2 + after_profile,
            Self::Evenings => 3 + after_profile,
            Self::Lighting => 4 + after_profile,
            Self::Reveal | Self::StartsTonight => 5 + after_profile,
            Self::FirstThree => 6 + after_profile,
        }
    }
}

pub fn steps(case: Case, desktop: bool) -> Vec<Step> {
    let mut out = vec![Step::Hello, Step::Profile];
    if desktop {
        out.push(Step::SteamLibrary);
    }
    out.extend([Step::Stores, Step::Evenings]);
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

pub fn dots(step: Step, desktop: bool) -> Vec<Dot> {
    let at = step.dot(desktop);
    (0..dot_count(desktop)).map(|i| if i < at { Dot::Done } else if i == at { Dot::Current } else { Dot::ToCome }).collect()
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunStepDots"))]
pub struct StepDots {
    pub step: Step,
    pub dots: Vec<Dot>,
    /// "Step 3 of 7", beside the dots.
    pub label: String,
}

/// The words that do not depend on the library: Hello, Profile, the dots and the landing toast.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunCopy"))]
pub struct FirstRunCopy {
    pub hello: HelloCopy,
    pub profile: ProfileCopy,
    /// "Found your Steam library" (desktop only).
    pub steam_library: SteamLibraryCopy,
    /// One line and button per language, each in its own language, for "Your device is set to ...".
    pub device_languages: Vec<DeviceLanguage>,
    pub dots: Vec<StepDots>,
    /// The phone's four-dot row: Sync, phone games, stores, profile.
    pub phone_dots: Vec<StepDots>,
    /// Where a step saved by the older seven-step phone run lands in the four-step one.
    pub phone_resume: Vec<PhoneResume>,
    pub phone: PhoneCopy,
    pub landing_toast: String,
}

/// Every screen that has a dot row, in flow order.
pub const SCREENS: [Step; 10] = [Step::Hello, Step::Profile, Step::SteamLibrary, Step::Stores, Step::Sources, Step::Evenings, Step::Lighting, Step::Reveal, Step::FirstThree, Step::StartsTonight];

/// The screens with a dot row on this kind of device: a phone has no Steam library step.
pub fn screens(desktop: bool) -> impl Iterator<Item = Step> {
    SCREENS.into_iter().filter(move |s| desktop || *s != Step::SteamLibrary)
}

/// "Step 3 of 8": the screen's dot, counted from one, of all the dots.
pub fn step_label(lang: Lang, step: Step, desktop: bool) -> String {
    tr_with(lang, "Step {} of {}", &[&thousands(lang, (step.dot(desktop) + 1) as i64), &thousands(lang, dot_count(desktop) as i64)])
}

pub fn shared_copy(lang: Lang, desktop: bool) -> FirstRunCopy {
    FirstRunCopy {
        hello: hello_copy(lang),
        profile: profile_copy(lang),
        steam_library: steam_library_copy(lang),
        device_languages: device_languages(),
        dots: screens(desktop).map(|s| StepDots { step: s, dots: dots(s, desktop), label: step_label(lang, s, desktop) }).collect(),
        phone_dots: steps_phone().into_iter().map(|s| StepDots { step: s, dots: phone_dots(s), label: phone_step_label(lang, s) }).collect(),
        phone_resume: phone_resume(),
        phone: phone_copy(lang),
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
    /// The phone's run: always the same four steps.
    pub phone_steps: Vec<Step>,
    /// The device this phone is paired with and what came over from it; `None` while it is paired with nothing.
    pub paired: Option<PairedView>,
}

pub fn build(lang: Lang, input: &FirstRunInput, sources: &SourcesIn) -> FirstRunView {
    let case = classify(input);
    let mut stores = stores_screen(lang, sources);
    if sources.paired.is_none() {
        let imported = input.cards.len() as u32;
        if imported > stores.total {
            stores.total = imported;
            stores.total_text = thousands(lang, i64::from(imported));
            stores.total_label = crate::i18n::tr_plural(lang, i64::from(imported), "game found", "games found");
            stores.continue_with = crate::i18n::tr_plural_grouped_with(lang, i64::from(imported), "Continue with {} game", "Continue with {} games", &[]);
        }
    }
    FirstRunView {
        case,
        steps: steps(case, input.desktop),
        phone_steps: steps_phone(),
        paired: sources.paired.as_ref().map(|p| paired_view(lang, p, input, sources)),
        stores,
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
        FirstRunInput { cards, stores, hours_per_week: 8.0, week_start: "monday".into(), today: day(2026, 9, 26), genre_hours: HashMap::new(), lengths_pending: false, covers_filling: false, desktop: true }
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
    fn seven_dots_profile_follows_hello_and_one_source_screen_follows_profile() {
        assert_eq!(steps(Case::Usual, false), [Step::Hello, Step::Profile, Step::Stores, Step::Evenings, Step::Lighting, Step::Reveal, Step::FirstThree]);
        let dot_set: std::collections::BTreeSet<usize> = steps(Case::Usual, false).iter().map(|s| s.dot(false)).collect();
        assert_eq!(dot_set.len(), DOTS);
        assert_eq!(dots(Step::Profile, false), [Dot::Done, Dot::Current, Dot::ToCome, Dot::ToCome, Dot::ToCome, Dot::ToCome, Dot::ToCome]);
        assert_eq!(dots(Step::Evenings, false), [Dot::Done, Dot::Done, Dot::Done, Dot::Current, Dot::ToCome, Dot::ToCome, Dot::ToCome]);
        assert_eq!(dots(Step::Sources, false), dots(Step::Stores, false), "a saved Sources step sits under the Stores dot");
    }

    #[test]
    fn a_desktop_has_eight_dots_with_the_steam_library_step_third() {
        assert_eq!(steps(Case::Usual, true), [Step::Hello, Step::Profile, Step::SteamLibrary, Step::Stores, Step::Evenings, Step::Lighting, Step::Reveal, Step::FirstThree]);
        let dot_set: std::collections::BTreeSet<usize> = steps(Case::Usual, true).iter().map(|s| s.dot(true)).collect();
        assert_eq!(dot_set.len(), DESKTOP_DOTS);
        assert_eq!(dots(Step::SteamLibrary, true), [Dot::Done, Dot::Done, Dot::Current, Dot::ToCome, Dot::ToCome, Dot::ToCome, Dot::ToCome, Dot::ToCome]);
        assert_eq!(steps(Case::NoStores, true)[2], Step::SteamLibrary);
        assert!(!steps(Case::NoStores, false).contains(&Step::SteamLibrary) && !steps(Case::Importing, false).contains(&Step::SteamLibrary));
    }

    #[test]
    fn saved_ordinals_keep_their_screens_and_profile_takes_the_next_one() {
        let old = [Step::Hello, Step::Stores, Step::Sources, Step::Evenings, Step::Lighting, Step::Reveal, Step::FirstThree, Step::StartsTonight];
        for (n, step) in old.iter().enumerate() {
            assert_eq!(Step::from_ordinal(n as u8), Some(*step));
            assert_eq!(step.ordinal(), n as u8);
        }
        assert_eq!((Step::Profile.ordinal(), Step::from_ordinal(8)), (8, Some(Step::Profile)));
        assert_eq!((Step::from_ordinal(9), Step::from_ordinal(10)), (Some(Step::Sync), Some(Step::PhoneGames)));
        assert_eq!((Step::SteamLibrary.ordinal(), Step::from_ordinal(11), Step::from_ordinal(12)), (11, Some(Step::SteamLibrary), None));
        assert_eq!(Step::MAX_ORDINAL, 11);
        for step in SCREENS {
            assert_eq!(Step::from_ordinal(step.ordinal()), Some(step), "{step:?} round-trips");
        }
        let ranks: Vec<u8> = SCREENS.iter().map(|s| s.rank()).collect();
        assert!(ranks.windows(2).all(|w| w[0] < w[1]), "SCREENS is in flow order and the ranks follow it");
        assert!(Step::Profile.rank() < Step::Stores.rank() && Step::Profile.rank() > Step::Hello.rank());
        assert!(Step::SteamLibrary.rank() > Step::Profile.rank() && Step::SteamLibrary.rank() < Step::Stores.rank());
    }

    #[test]
    fn no_stores_skips_lighting_reveal_and_first_three() {
        assert_eq!(steps(Case::NoStores, false), [Step::Hello, Step::Profile, Step::Stores, Step::Evenings, Step::StartsTonight]);
        let v = build(Lang::English, &input(vec![], vec![store("Steam", StoreState::Idle, 0, true)]), &SourcesIn::default());
        assert!(v.reveal.is_none() && v.lighting.is_none() && v.first_three.is_none() && v.no_stores.is_some());
        assert_eq!(v.stores.tiles.len(), 3);
        assert_eq!(v.sources.tiles.len(), 4);
    }

    #[test]
    fn an_empty_library_with_a_store_still_importing_waits_on_lighting() {
        assert_eq!(steps(Case::Importing, false), [Step::Hello, Step::Profile, Step::Stores, Step::Evenings, Step::Lighting]);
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
        let c = shared_copy(Lang::English, false);
        assert_eq!(c.dots.len(), 9);
        assert!(c.dots.iter().all(|d| d.dots.len() == DOTS));
        assert_eq!(c.landing_toast, LANDING_TOAST);
        let label = |step: Step| c.dots.iter().find(|d| d.step == step).unwrap().label.clone();
        assert_eq!(label(Step::Profile), "Step 2 of 7");
        assert_eq!(label(Step::Evenings), "Step 4 of 7");
        assert_eq!(label(Step::FirstThree), "Step 7 of 7");
        assert!(c.dots.iter().all(|d| d.step != Step::SteamLibrary), "a phone has no Steam library step");
    }

    #[test]
    fn the_desktop_copy_counts_eight_steps_with_steam_third() {
        let c = shared_copy(Lang::English, true);
        assert_eq!(c.dots.len(), 10);
        assert!(c.dots.iter().all(|d| d.dots.len() == DESKTOP_DOTS));
        let label = |step: Step| c.dots.iter().find(|d| d.step == step).unwrap().label.clone();
        assert_eq!(label(Step::Profile), "Step 2 of 8");
        assert_eq!(label(Step::SteamLibrary), "Step 3 of 8");
        assert_eq!(label(Step::Stores), "Step 4 of 8");
        assert_eq!(label(Step::FirstThree), "Step 8 of 8");
    }

    #[test]
    fn genre_and_list_helpers_read_naturally() {
        assert_eq!(join_and(Lang::English, &["Steam".into(), "GOG".into(), "Epic".into()]), "Steam, GOG and Epic");
        assert_eq!(number_word(Lang::English, 4), "four");
        assert_eq!(number_word(Lang::English, 32), "32");
    }

    #[test]
    fn imported_games_count_on_stores_screen_without_connected_stores() {
        let cards = (0..12).map(|i| card(&format!("local:{i}"), 1.0)).collect();
        let v = build(Lang::English, &input(cards, vec![]), &SourcesIn::default());
        assert_eq!(v.stores.total, 12);
        assert_eq!(v.stores.total_text, "12");
        assert_eq!(v.stores.continue_with, "Continue with 12 games");

        // Detected local Steam games are already in input.cards and found_here: never double-count them.
        let with_found = SourcesIn {
            sources: vec![SourceIn { id: "steam".into(), found_here: 20, ..SourceIn::default() }],
            ..SourcesIn::default()
        };
        let steam_only: Vec<CardIn> = (0..20).map(|i| card(&format!("{i}"), 1.0)).collect();
        let v_steam = build(Lang::English, &input(steam_only, vec![]), &with_found);
        assert_eq!(v_steam.stores.total, 20);
        assert_eq!(v_steam.stores.continue_with, "Continue with 20 games");

        // Adding 12 file-imported games on top of those 20 detected Steam games shows 32 total.
        let mut combined: Vec<CardIn> = (0..20).map(|i| card(&format!("{i}"), 1.0)).collect();
        combined.extend((0..12).map(|i| card(&format!("local:{i}"), 1.0)));
        let v2 = build(Lang::English, &input(combined, vec![]), &with_found);
        assert_eq!(v2.stores.total, 32);
        assert_eq!(v2.stores.total_text, "32");
        assert_eq!(v2.stores.continue_with, "Continue with 32 games");
    }
}
