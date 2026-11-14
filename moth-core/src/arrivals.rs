//! The question after a sync that brought in a bundle: bought now, or had before.
//! Pure: pending batches in, the wording out.

use serde::{Deserialize, Serialize};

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

pub fn view(batches: &[Batch]) -> ArrivalsView {
    ArrivalsView { prompts: batches.iter().map(prompt).collect() }
}

fn prompt(b: &Batch) -> ArrivalPrompt {
    ArrivalPrompt {
        id: batch_id(b),
        title: format!("{} games arrived from {}", b.appids.len(), b.store),
        body: "Did you buy them now, or did you have them before? Buying them now counts them in this year's new games; having them before keeps them out.".to_string(),
        bought_label: "Bought now".to_string(),
        before_label: "Had them before".to_string(),
        later_label: "Decide later".to_string(),
    }
}

pub fn answered_toast(verdict: ArrivalVerdict, count: usize) -> String {
    let games = if count == 1 { "1 game".to_string() } else { format!("{count} games") };
    match verdict {
        ArrivalVerdict::Bought => format!("Counted {games} as bought now."),
        ArrivalVerdict::Before => format!("Counted {games} as owned before."),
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
        let v = view(&[batch(3)]);
        assert_eq!(v.prompts[0].title, "3 games arrived from Epic");
        assert_eq!(v.prompts[0].id, "Epic|2026-09-01");
    }

    #[test]
    fn toasts_say_what_was_counted() {
        assert_eq!(answered_toast(ArrivalVerdict::Bought, 3), "Counted 3 games as bought now.");
        assert_eq!(answered_toast(ArrivalVerdict::Before, 1), "Counted 1 game as owned before.");
    }

    #[test]
    fn write_arrivals_fixture() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/arrivals");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("view.json"), serde_json::to_string_pretty(&view(&[batch(3)])).unwrap() + "\n").unwrap();
    }
}
