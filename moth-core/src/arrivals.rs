//! The question after a sync that brought in a bundle: bought now, or had before.
//! Pure: pending batches in, the wording out.

use serde::{Deserialize, Serialize};

use crate::i18n::{tr, tr_plural, tr_plural_with, Lang};
use crate::year_view::{Batch, Decision};

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ArrivalPrompt {
    /// Names the batch to answer: store and sync day.
    pub id: String,
    pub title: String,
    pub body: String,
    pub bought_label: String,
    pub before_label: String,
    pub later_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ArrivalsView {
    pub prompts: Vec<ArrivalPrompt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ArrivalVerdict {
    Bought,
    Before,
}

impl From<ArrivalVerdict> for Decision {
    fn from(v: ArrivalVerdict) -> Decision {
        match v {
            ArrivalVerdict::Bought => Decision::Bought,
            ArrivalVerdict::Before => Decision::Before,
        }
    }
}

pub fn batch_id(b: &Batch) -> String {
    format!("{}|{}", b.store, b.at)
}

pub fn view(lang: Lang, batches: &[Batch]) -> ArrivalsView {
    ArrivalsView { prompts: batches.iter().map(|b| prompt(lang, b)).collect() }
}

fn prompt(lang: Lang, b: &Batch) -> ArrivalPrompt {
    ArrivalPrompt {
        id: batch_id(b),
        title: tr_plural_with(lang, b.appids.len() as i64, "{} game arrived from {}", "{} games arrived from {}", &[b.store]),
        body: tr(lang, "Did you buy them now, or did you have them before? Buying them now counts them in this year's new games; having them before keeps them out."),
        bought_label: tr(lang, "Bought now"),
        before_label: tr(lang, "Had them before"),
        later_label: tr(lang, "Decide later"),
    }
}

pub fn answered_toast(lang: Lang, verdict: ArrivalVerdict, count: usize) -> String {
    let n = count as i64;
    match verdict {
        ArrivalVerdict::Bought => tr_plural(lang, n, "Counted 1 game as bought now.", "Counted {} games as bought now."),
        ArrivalVerdict::Before => tr_plural(lang, n, "Counted 1 game as owned before.", "Counted {} games as owned before."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn batch(n: usize) -> Batch {
        Batch { store: "Epic", at: NaiveDate::from_ymd_opt(2026, 9, 1).unwrap(), appids: (0..n).map(|i| format!("epic:{i}")).collect() }
    }

    #[test]
    fn the_prompt_names_the_count_and_the_store() {
        let v = view(Lang::English, &[batch(3)]);
        assert_eq!(v.prompts[0].title, "3 games arrived from Epic");
        assert_eq!(view(Lang::English, &[batch(1)]).prompts[0].title, "1 game arrived from Epic");
        let de = view(Lang::German, &[batch(3)]);
        assert_eq!((de.prompts[0].title.as_str(), de.prompts[0].bought_label.as_str()), ("3 Spiele sind von Epic gekommen", "Jetzt gekauft"));
        assert_eq!(v.prompts[0].id, "Epic|2026-09-01");
    }

    #[test]
    fn toasts_say_what_was_counted() {
        assert_eq!(answered_toast(Lang::English, ArrivalVerdict::Bought, 3), "Counted 3 games as bought now.");
        assert_eq!(answered_toast(Lang::English, ArrivalVerdict::Before, 1), "Counted 1 game as owned before.");
        assert_eq!(answered_toast(Lang::German, ArrivalVerdict::Bought, 3), "3 Spiele als jetzt gekauft gezählt.");
    }

    #[test]
    fn write_arrivals_fixture() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/arrivals");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("view.json"), serde_json::to_string_pretty(&view(Lang::English, &[batch(3)])).unwrap() + "\n").unwrap();
    }
}
