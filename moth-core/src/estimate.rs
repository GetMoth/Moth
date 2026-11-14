use crate::numeric::round;

/// HowLongToBeat's three lengths for one game.
#[derive(Debug, Clone, Default)]
pub struct EstimateGame {
    pub hltb_main: Option<f64>,
    pub hltb_extra: Option<f64>,
    pub hltb_completionist: Option<f64>,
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
}

impl Estimate {
    /// The one place an estimate is built: whatever the inputs, low <= total <= high and nothing is left below zero.
    fn new(total: f64, played: f64, (low, high): (f64, f64), step: Option<&str>) -> Estimate {
        let left = if step == Some("done") { 0.0 } else { f64::max(0.0, round(total - played, 1)) };
        Estimate { total, left, low: f64::min(low, total), high: f64::max(high, total), basis: BASIS.to_string(), step: step.map(str::to_string) }
    }
}

pub const BASIS: &str = "HowLongToBeat main story";

fn positive(h: Option<f64>) -> Option<f64> {
    h.filter(|h| *h > 0.0)
}

/// v20 `predict` with the pace factor fixed at 1: HowLongToBeat's main time
/// with a low/high range. `None` when HowLongToBeat has no main time.
pub fn predict(game: &EstimateGame, played: f64) -> Option<Estimate> {
    let main = positive(game.hltb_main)?;
    let total = round(main, 1);
    let extra_cap = positive(game.hltb_extra).unwrap_or(f64::INFINITY);
    let range = (round(f64::min(total, main * 0.9), 1), round(f64::max(total * 1.1, f64::min(extra_cap, total * 1.2)), 1));
    Some(Estimate::new(total, played, range, None))
}

/// v20 `predFor`: `predict`, but once play reaches the estimate it steps up to
/// main + extras, then 100%; past all of them the game is "done" and nothing
/// is left.
pub fn pred_for(game: &EstimateGame, played: f64) -> Option<Estimate> {
    let est = predict(game, played)?;
    if played < est.total - 0.05 {
        return Some(est);
    }
    let steps = [(game.hltb_extra, "main + extras"), (game.hltb_completionist, "100%")];
    for (hours, label) in steps.iter().filter_map(|(h, l)| positive(*h).map(|h| (h, *l))) {
        let total = round(hours, 1);
        if total > played + 0.2 {
            return Some(Estimate::new(total, played, (est.low, est.high), Some(label)));
        }
    }
    Some(Estimate::new(played, played, (est.low, est.high), Some("done")))
}

/// A wishlist game has no play yet: its HowLongToBeat main time.
pub fn predict_wishlist(hltb_main: Option<f64>, played: f64) -> Option<Estimate> {
    let main = positive(hltb_main)?;
    let total = round(main, 1);
    Some(Estimate::new(total, played, (total, total), None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(main: f64) -> EstimateGame {
        EstimateGame { hltb_main: Some(main), hltb_extra: Some(main * 1.5), hltb_completionist: Some(main * 2.0) }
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
        let g = EstimateGame { hltb_main: Some(10.0), hltb_extra: Some(10.5), hltb_completionist: None };
        assert_eq!(predict(&g, 0.0).unwrap().high, 11.0);
    }

    #[test]
    fn nothing_without_a_main_time() {
        let none = EstimateGame { hltb_main: None, hltb_extra: Some(30.0), hltb_completionist: Some(50.0) };
        let zero = EstimateGame { hltb_main: Some(0.0), ..none.clone() };
        for g in [&none, &zero] {
            assert!(predict(g, 0.0).is_none());
            assert!(pred_for(g, 5.0).is_none());
        }
        assert!(predict_wishlist(None, 0.0).is_none());
        assert!(predict_wishlist(Some(0.0), 0.0).is_none());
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
        let tiny = EstimateGame { hltb_main: Some(0.04), hltb_extra: Some(0.01), hltb_completionist: Some(0.02) };
        let inverted = EstimateGame { hltb_main: Some(30.0), hltb_extra: Some(5.0), hltb_completionist: Some(1.0) };
        let huge = EstimateGame { hltb_main: Some(1e9), hltb_extra: Some(1e12), hltb_completionist: Some(f64::INFINITY) };
        for g in [game(10.0), tiny, inverted, huge] {
            for played in [0.0, 0.01, 4.0, 10.0, 14.9, 15.0, 19.9, 20.0, 31.0, 1e10] {
                for e in [predict(&g, played), pred_for(&g, played)].into_iter().flatten() {
                    assert!(ordered(&e), "{g:?} {played} {e:?}");
                }
            }
        }
        assert!(ordered(&predict_wishlist(Some(0.04), 3.0).unwrap()));
    }

    #[test]
    fn wishlist_estimate_is_the_main_time() {
        let e = predict_wishlist(Some(20.0), 0.0).unwrap();
        assert_eq!(e.total, 20.0);
        assert_eq!(e.left, 20.0);
        assert_eq!(e.basis, "HowLongToBeat main story");
    }
}
