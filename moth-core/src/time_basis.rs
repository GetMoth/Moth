use serde::Serialize;

use crate::estimate::{Estimate, TimeSource};
use crate::format::fh;
use crate::goal::Length;
use crate::i18n::{tr, tr_with, Lang};
use crate::numeric::round;

/// Where a time-left number comes from, so every screen names the same basis: the hours and the length they
/// count, the source, and the chip's words ("32h main story · HowLongToBeat").
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct TimeBasis {
    /// The whole length counted, in hours.
    pub hours: f64,
    pub length: Length,
    pub kind: TimeSource,
    /// "32h main story · HowLongToBeat"
    pub label: String,
    /// "32h main story"
    pub length_label: String,
    /// "HowLongToBeat", "IGDB", "your estimate"
    pub source: String,
}

/// Time left after `played` hours, the one formula the Queue, the Library and the Plan hero use: nothing once
/// every estimate is passed, otherwise the total less play, to a tenth of an hour.
pub fn left_at(e: &Estimate, played: f64) -> f64 {
    if e.step.as_deref() == Some("done") {
        0.0
    } else {
        f64::max(0.0, round(e.total - played, 1))
    }
}

/// The length `total` counts now: the chosen one, or the longer one play has stepped up to.
pub fn counted_length(e: &Estimate) -> Length {
    match e.step.as_deref() {
        Some("main + extras") => Length::Extras,
        Some("100%") => Length::Complete,
        _ => e.length,
    }
}

/// What a time left counts and where it comes from; `None` once play has passed every estimate.
pub fn time_basis(lang: Lang, e: &Estimate) -> Option<TimeBasis> {
    if e.step.as_deref() == Some("done") || e.total <= 0.0 {
        return None;
    }
    let length = counted_length(e);
    let hours = fh(e.total);
    let length_label = match length {
        Length::Main => tr_with(lang, "{} main story", &[&hours]),
        Length::Extras => tr_with(lang, "{} main + extras", &[&hours]),
        Length::Complete => tr_with(lang, "{} 100%", &[&hours]),
    };
    let source = match e.source {
        TimeSource::Hltb => "HowLongToBeat".to_string(),
        TimeSource::Igdb => "IGDB".to_string(),
        TimeSource::Person => tr(lang, "your estimate"),
    };
    Some(TimeBasis { hours: e.total, length, kind: e.source, label: tr_with(lang, "{} · {}", &[&length_label, &source]), length_label, source })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::estimate::{pred_for, predict, with_source, EstimateGame};

    fn game(main: f64) -> EstimateGame {
        EstimateGame { hltb_main: Some(main), hltb_extra: Some(main * 1.5), hltb_completionist: Some(main * 2.0), ..Default::default() }
    }

    fn main_only(main: f64) -> EstimateGame {
        EstimateGame { hltb_main: Some(main), ..Default::default() }
    }

    fn label(e: Option<Estimate>) -> Option<String> {
        e.and_then(|e| time_basis(Lang::English, &e)).map(|b| b.label)
    }

    #[test]
    fn the_basis_names_the_hours_and_length_that_count_and_the_source() {
        assert_eq!(label(with_source(predict(&game(32.0), 5.0), TimeSource::Hltb)), Some("32h main story · HowLongToBeat".into()));
        assert_eq!(label(with_source(pred_for(&game(30.0), 31.0), TimeSource::Hltb)), Some("45h main + extras · HowLongToBeat".into()), "play past the main story counts main + extras");
        let complete = EstimateGame { length: Length::Complete, ..game(10.0) };
        assert_eq!(label(with_source(pred_for(&complete, 1.0), TimeSource::Hltb)), Some("20h 100% · HowLongToBeat".into()));
        assert_eq!(label(with_source(predict(&main_only(15.0), 0.0), TimeSource::Person)), Some("15h main story · your estimate".into()));
        assert_eq!(label(with_source(predict(&main_only(18.0), 0.0), TimeSource::Igdb)), Some("18h main story · IGDB".into()));
        assert_eq!(label(pred_for(&main_only(10.0), 12.0)), None, "past every estimate there is no basis to name");
    }

    #[test]
    fn the_basis_carries_the_hours_length_and_source_as_data() {
        let b = time_basis(Lang::English, &with_source(pred_for(&game(30.0), 31.0), TimeSource::Hltb).unwrap()).unwrap();
        assert_eq!((b.hours, b.length, b.kind), (45.0, Length::Extras, TimeSource::Hltb));
    }

    #[test]
    fn time_left_is_one_formula_for_every_screen() {
        let e = predict(&game(32.0), 0.0).unwrap();
        assert_eq!((left_at(&e, 28.46), left_at(&e, 40.0)), (3.5, 0.0));
        assert_eq!(left_at(&e, 5.0), predict(&game(32.0), 5.0).unwrap().left, "the same as an estimate made at that play");
        let done = pred_for(&main_only(10.0), 12.0).unwrap();
        assert_eq!(left_at(&done, 12.0), 0.0);
    }
}
