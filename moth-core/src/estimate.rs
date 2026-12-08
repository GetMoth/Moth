use crate::goal::Length;
use crate::numeric::round;

/// HowLongToBeat's three lengths for one game, and the one the person chose to count (`Main` unless they
/// picked another; only HowLongToBeat times are chosen from, so other sources keep `Main`).
#[derive(Debug, Clone, Default)]
pub struct EstimateGame {
    pub hltb_main: Option<f64>,
    pub hltb_extra: Option<f64>,
    pub hltb_completionist: Option<f64>,
    pub length: Length,
}

impl EstimateGame {
    fn hours(&self, length: Length) -> Option<f64> {
        positive(match length {
            Length::Main => self.hltb_main,
            Length::Extras => self.hltb_extra,
            Length::Complete => self.hltb_completionist,
        })
    }

    /// The length the estimate starts at and its hours: the chosen one, or the next shorter one with a time.
    pub fn start(&self) -> Option<(Length, f64)> {
        let order: &[Length] = match self.length {
            Length::Main => &[Length::Main],
            Length::Extras => &[Length::Extras, Length::Main],
            Length::Complete => &[Length::Complete, Length::Extras, Length::Main],
        };
        order.iter().find_map(|l| self.hours(*l).map(|h| (*l, h)))
    }

    /// The same lengths with the choice only where the time came from HowLongToBeat.
    pub fn counting(self, length: Length, source: TimeSource) -> EstimateGame {
        EstimateGame { length: if source == TimeSource::Hltb { length } else { Length::Main }, ..self }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Estimate {
    pub total: f64,
    pub left: f64,
    pub low: f64,
    pub high: f64,
    pub basis: String,
    /// Set once play passes the main-story estimate: `"main + extras"`,
    /// `"100%"`, or `"done"` when it has passed every estimate.
    pub step: Option<String>,
    /// The length `total` started at, after any fall back to a shorter one.
    pub length: Length,
    /// Where the lengths came from; set by `with_source`.
    #[serde(skip)]
    pub source: TimeSource,
}

impl Estimate {
    /// The one place an estimate is built: whatever the inputs, low <= total <= high and nothing is left below zero.
    fn new(total: f64, played: f64, (low, high): (f64, f64), step: Option<&str>, length: Length) -> Estimate {
        let left = if step == Some("done") { 0.0 } else { f64::max(0.0, round(total - played, 1)) };
        Estimate { total, left, low: f64::min(low, total), high: f64::max(high, total), basis: length_basis(length).to_string(), step: step.map(str::to_string), length, source: TimeSource::Hltb }
    }
}

pub const BASIS: &str = "HowLongToBeat main story";
const BASIS_EXTRAS: &str = "HowLongToBeat main + extras";
const BASIS_COMPLETE: &str = "HowLongToBeat completionist";

fn length_basis(length: Length) -> &'static str {
    match length {
        Length::Main => BASIS,
        Length::Extras => BASIS_EXTRAS,
        Length::Complete => BASIS_COMPLETE,
    }
}

/// Where a game's lengths came from. HowLongToBeat first; IGDB (with the person's own Twitch key) for
/// games HowLongToBeat has no main time for; a main-story time the person typed wins over both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum TimeSource {
    #[default]
    Hltb,
    Igdb,
    Person,
}

impl TimeSource {
    /// The stored form (`hltb_times.source`); no value (rows from before sources were kept) is HowLongToBeat.
    pub fn from_key(key: Option<&str>) -> TimeSource {
        match key {
            Some("igdb") => TimeSource::Igdb,
            Some("person") => TimeSource::Person,
            _ => TimeSource::Hltb,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            TimeSource::Hltb => "hltb",
            TimeSource::Igdb => "igdb",
            TimeSource::Person => "person",
        }
    }

    /// The estimate's basis line for this source.
    pub fn basis(self) -> &'static str {
        match self {
            TimeSource::Hltb => BASIS,
            TimeSource::Igdb => "IGDB main story",
            TimeSource::Person => "Main story time you typed",
        }
    }
}

/// The estimate with its basis line naming `source`; HowLongToBeat's estimate is unchanged.
pub fn with_source(estimate: Option<Estimate>, source: TimeSource) -> Option<Estimate> {
    estimate.map(|e| Estimate { basis: if source == TimeSource::Hltb { length_basis(e.length) } else { source.basis() }.to_string(), source, ..e })
}

fn positive(h: Option<f64>) -> Option<f64> {
    h.filter(|h| *h > 0.0)
}

/// v20 `predict` with the pace factor fixed at 1: HowLongToBeat's time for the chosen length (main story
/// unless the person chose another, falling back to the next shorter one) with a low/high range. `None`
/// when there is no time to start from.
pub fn predict(game: &EstimateGame, played: f64) -> Option<Estimate> {
    let (length, hours) = game.start()?;
    let total = round(hours, 1);
    let longer = match length {
        Length::Main => game.hours(Length::Extras),
        Length::Extras => game.hours(Length::Complete),
        Length::Complete => None,
    };
    let cap = longer.unwrap_or(f64::INFINITY);
    let range = (round(f64::min(total, hours * 0.9), 1), round(f64::max(total * 1.1, f64::min(cap, total * 1.2)), 1));
    Some(Estimate::new(total, played, range, None, length))
}

/// v20 `predFor`: `predict`, but once play reaches the estimate it steps up to
/// the next longer length (main + extras, then 100%); past all of them the game is "done" and nothing
/// is left.
pub fn pred_for(game: &EstimateGame, played: f64) -> Option<Estimate> {
    let est = predict(game, played)?;
    if played < est.total - 0.05 {
        return Some(est);
    }
    let later: &[(Length, &str)] = match est.length {
        Length::Main => &[(Length::Extras, "main + extras"), (Length::Complete, "100%")],
        Length::Extras => &[(Length::Complete, "100%")],
        Length::Complete => &[],
    };
    for (length, label) in later {
        if let Some(hours) = game.hours(*length) {
            let total = round(hours, 1);
            if total > played + 0.2 {
                return Some(Estimate::new(total, played, (est.low, est.high), Some(label), est.length));
            }
        }
    }
    Some(Estimate::new(played, played, (est.low, est.high), Some("done"), est.length))
}

/// A wishlist game has no play yet: the time for its chosen length.
pub fn predict_wishlist(game: &EstimateGame, played: f64) -> Option<Estimate> {
    let (length, hours) = game.start()?;
    let total = round(hours, 1);
    Some(Estimate::new(total, played, (total, total), None, length))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn main_only(main: Option<f64>) -> EstimateGame {
        EstimateGame { hltb_main: main, ..Default::default() }
    }

    fn game(main: f64) -> EstimateGame {
        EstimateGame { hltb_main: Some(main), hltb_extra: Some(main * 1.5), hltb_completionist: Some(main * 2.0), ..Default::default() }
    }

    #[test]
    fn predict_is_the_hltb_main_time_with_a_range() {
        let e = predict(&game(20.0), 4.0).unwrap();
        assert_eq!(e.total, 20.0);
        assert_eq!(e.left, 16.0);
        assert_eq!(e.low, 18.0);
        assert_eq!(e.high, 24.0);
        assert_eq!(e.basis, "HowLongToBeat main story");
        assert_eq!(e.step, None);
    }

    #[test]
    fn high_is_capped_by_the_extras_time_but_never_below_main_plus_ten_percent() {
        let g = EstimateGame { hltb_main: Some(10.0), hltb_extra: Some(10.5), hltb_completionist: None, ..Default::default() };
        assert_eq!(predict(&g, 0.0).unwrap().high, 11.0);
    }

    #[test]
    fn nothing_without_a_main_time() {
        let none = EstimateGame { hltb_main: None, hltb_extra: Some(30.0), hltb_completionist: Some(50.0), ..Default::default() };
        let zero = EstimateGame { hltb_main: Some(0.0), ..none.clone() };
        for g in [&none, &zero] {
            assert!(predict(g, 0.0).is_none());
            assert!(pred_for(g, 5.0).is_none());
        }
        assert!(predict_wishlist(&main_only(None), 0.0).is_none());
        assert!(predict_wishlist(&main_only(Some(0.0)), 0.0).is_none());
    }

    #[test]
    fn pred_for_steps_up_past_the_main_estimate_then_finishes() {
        let g = game(10.0);
        let before = pred_for(&g, 5.0).unwrap();
        assert_eq!(before.step, None);
        assert_eq!(before.total, 10.0);

        let extras = pred_for(&g, 10.0).unwrap();
        assert_eq!(extras.step.as_deref(), Some("main + extras"));
        assert_eq!(extras.total, 15.0);
        assert_eq!(extras.left, 5.0);

        let full = pred_for(&g, 15.0).unwrap();
        assert_eq!(full.step.as_deref(), Some("100%"));
        assert_eq!(full.total, 20.0);

        let done = pred_for(&g, 25.0).unwrap();
        assert_eq!(done.step.as_deref(), Some("done"));
        assert_eq!(done.left, 0.0);
        assert_eq!(done.total, 25.0);
    }

    fn ordered(e: &Estimate) -> bool {
        e.low <= e.total && e.total <= e.high && e.left >= 0.0
    }

    #[test]
    fn the_point_estimate_always_sits_inside_its_range() {
        let tiny = EstimateGame { hltb_main: Some(0.04), hltb_extra: Some(0.01), hltb_completionist: Some(0.02), ..Default::default() };
        let inverted = EstimateGame { hltb_main: Some(30.0), hltb_extra: Some(5.0), hltb_completionist: Some(1.0), ..Default::default() };
        let huge = EstimateGame { hltb_main: Some(1e9), hltb_extra: Some(1e12), hltb_completionist: Some(f64::INFINITY), ..Default::default() };
        for g in [game(10.0), tiny, inverted, huge] {
            for played in [0.0, 0.01, 4.0, 10.0, 14.9, 15.0, 19.9, 20.0, 31.0, 1e10] {
                for e in [predict(&g, played), pred_for(&g, played)].into_iter().flatten() {
                    assert!(ordered(&e), "{g:?} {played} {e:?}");
                }
            }
        }
        assert!(ordered(&predict_wishlist(&main_only(Some(0.04)), 3.0).unwrap()));
    }

    #[test]
    fn the_basis_names_the_source_and_hltb_stays_as_it_was() {
        let e = pred_for(&game(10.0), 2.0);
        assert_eq!(with_source(e.clone(), TimeSource::Hltb), e);
        assert_eq!(with_source(e.clone(), TimeSource::Igdb).unwrap().basis, "IGDB main story");
        assert_eq!(with_source(e, TimeSource::Person).unwrap().basis, "Main story time you typed");
        assert_eq!(with_source(None, TimeSource::Igdb), None);
        for s in [TimeSource::Hltb, TimeSource::Igdb, TimeSource::Person] {
            assert_eq!(TimeSource::from_key(Some(s.key())), s);
        }
        assert_eq!(TimeSource::from_key(None), TimeSource::Hltb);
    }

    #[test]
    fn wishlist_estimate_is_the_main_time() {
        let e = predict_wishlist(&main_only(Some(20.0)), 0.0).unwrap();
        assert_eq!(e.total, 20.0);
        assert_eq!(e.left, 20.0);
        assert_eq!(e.basis, "HowLongToBeat main story");
    }

    fn choosing(length: Length) -> EstimateGame {
        EstimateGame { length, ..game(10.0) }
    }

    #[test]
    fn main_is_the_default_and_nothing_changes_for_it() {
        let by_default = pred_for(&game(10.0), 2.0).unwrap();
        let chosen = pred_for(&choosing(Length::Main), 2.0).unwrap();
        assert_eq!((by_default.total, by_default.length, by_default.basis.as_str()), (10.0, Length::Main, "HowLongToBeat main story"));
        assert_eq!((chosen.total, chosen.low, chosen.high, chosen.step), (by_default.total, by_default.low, by_default.high, by_default.step));
    }

    #[test]
    fn the_chosen_length_is_where_the_total_starts() {
        let extras = pred_for(&choosing(Length::Extras), 2.0).unwrap();
        assert_eq!((extras.total, extras.left, extras.length, extras.step), (15.0, 13.0, Length::Extras, None));
        let complete = pred_for(&choosing(Length::Complete), 2.0).unwrap();
        assert_eq!((complete.total, complete.left, complete.length, complete.step), (20.0, 18.0, Length::Complete, None));
    }

    #[test]
    fn a_length_with_no_time_falls_back_to_the_next_shorter_one() {
        let no_full = EstimateGame { hltb_completionist: None, length: Length::Complete, ..game(10.0) };
        let e = pred_for(&no_full, 1.0).unwrap();
        assert_eq!((e.total, e.length), (15.0, Length::Extras));
        let only_main = EstimateGame { hltb_extra: None, hltb_completionist: Some(0.0), length: Length::Complete, ..game(10.0) };
        let e = pred_for(&only_main, 1.0).unwrap();
        assert_eq!((e.total, e.length, e.basis.as_str()), (10.0, Length::Main, "HowLongToBeat main story"));
        let wishlist = predict_wishlist(&EstimateGame { hltb_extra: None, length: Length::Extras, ..game(10.0) }, 0.0).unwrap();
        assert_eq!((wishlist.total, wishlist.length), (10.0, Length::Main));
        let none = EstimateGame { hltb_main: None, hltb_extra: None, hltb_completionist: None, length: Length::Complete };
        assert!(pred_for(&none, 1.0).is_none(), "no time at all still means no estimate");
    }

    #[test]
    fn the_basis_line_names_the_length_used() {
        let basis = |length| with_source(pred_for(&choosing(length), 1.0), TimeSource::Hltb).unwrap().basis;
        assert_eq!(basis(Length::Main), "HowLongToBeat main story");
        assert_eq!(basis(Length::Extras), "HowLongToBeat main + extras");
        assert_eq!(basis(Length::Complete), "HowLongToBeat completionist");
        let igdb = with_source(pred_for(&choosing(Length::Extras), 1.0), TimeSource::Igdb).unwrap();
        assert_eq!(igdb.basis, "IGDB main story", "other sources keep their own basis");
    }

    #[test]
    fn only_how_long_to_beat_times_can_be_chosen() {
        let chosen = |source| choosing(Length::Complete).counting(Length::Complete, source);
        assert_eq!(chosen(TimeSource::Hltb).length, Length::Complete);
        assert_eq!(chosen(TimeSource::Igdb).length, Length::Main);
        assert_eq!(chosen(TimeSource::Person).length, Length::Main);
    }

    #[test]
    fn playing_past_the_chosen_length_steps_up_and_then_is_done() {
        let extras = choosing(Length::Extras);
        let up = pred_for(&extras, 15.0).unwrap();
        assert_eq!((up.total, up.step.as_deref(), up.length), (20.0, Some("100%"), Length::Extras));
        let done = pred_for(&extras, 21.0).unwrap();
        assert_eq!((done.total, done.left, done.step.as_deref()), (21.0, 0.0, Some("done")));
        let complete = pred_for(&choosing(Length::Complete), 20.0).unwrap();
        assert_eq!((complete.step.as_deref(), complete.left), (Some("done"), 0.0));
        let main = pred_for(&choosing(Length::Main), 10.0).unwrap();
        assert_eq!((main.total, main.step.as_deref()), (15.0, Some("main + extras")), "the main story still steps up as before");
    }
}
