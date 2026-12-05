//! Finished games with no hours at all: most likely old ones, played before Moth or without a
//! store. Pure: the games in, the questions out. The answer is an ordinary hours fix.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::format::fh_l;
use crate::i18n::{tr, tr_with, Lang};

pub const MAX_HOURS: f64 = 10_000.0;
/// Most games one Save may carry.
pub const MAX_BATCH: usize = 2000;

/// What the detector needs of one game (all its copies together).
#[derive(Debug, Clone)]
pub struct FinishedGame {
    pub appid: String,
    pub name: String,
    /// The stores the game's copies are in, as one label ("Steam, GOG").
    pub store: String,
    pub finished: bool,
    /// Store minutes, recorded sessions, imported hours and any hours fix, all copies, as the Year reads them.
    pub lifetime_hours: f64,
    pub hltb_main: Option<f64>,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FillHoursPrompt {
    pub appid: String,
    pub name: String,
    pub store: String,
    pub title: String,
    pub body: String,
    /// How Long to Beat's main story, when it has one.
    pub hltb_main: Option<f64>,
    /// "Use 12h"; `None` when there is no time to offer.
    pub use_label: Option<String>,
    /// Shown instead of a "Use" button when How Long to Beat has no time yet.
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FillHoursView {
    pub prompts: Vec<FillHoursPrompt>,
}

/// One row of a Save: the hours the person gave a game.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FillHoursEntry {
    pub appid: String,
    pub hours: f64,
}

/// A row that was not written, and why, in plain words.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FillHoursRefusal {
    pub appid: String,
    pub message: String,
}

fn prompt(lang: Lang, g: &FinishedGame) -> FillHoursPrompt {
    let main = g.hltb_main.filter(|h| h.is_finite() && *h > 0.0);
    let body = match main {
        Some(h) => tr_with(lang, "{} is marked finished but has no hours. How Long to Beat says {} (main story).", &[&g.name, &fh_l(lang, h)]),
        None => tr_with(lang, "{} is marked finished but has no hours.", &[&g.name]),
    };
    FillHoursPrompt {
        appid: g.appid.clone(),
        name: g.name.clone(),
        store: g.store.clone(),
        title: tr(lang, "Finished, with no hours"),
        body,
        hltb_main: main,
        use_label: main.map(|h| tr_with(lang, "Use {}", &[&fh_l(lang, h)])),
        hint: main.is_none().then(|| tr(lang, "No HowLongToBeat time yet")),
    }
}

/// Finished, not hidden, nothing played anywhere and not dismissed; by name.
pub fn zero_hour_finished(lang: Lang, games: &[FinishedGame], dismissed: &HashSet<String>) -> FillHoursView {
    let mut open: Vec<&FinishedGame> = games.iter().filter(|g| g.finished && !g.hidden && g.lifetime_hours <= 0.0 && !dismissed.contains(&g.appid)).collect();
    open.sort_by_cached_key(|g| (g.name.to_lowercase(), g.appid.clone()));
    FillHoursView { prompts: open.into_iter().map(|g| prompt(lang, g)).collect() }
}

/// The hours a person may give an old game.
pub fn valid_hours(hours: f64) -> Result<f64, String> {
    let rounded = (hours * 100.0).round() / 100.0;
    if !hours.is_finite() || rounded <= 0.0 || rounded > MAX_HOURS {
        return Err(format!("hours must be more than 0 and at most {}", MAX_HOURS as i64));
    }
    Ok(rounded)
}

/// What a person typed into an hours box as hours they may give, or none when it is not that.
pub fn typed_hours(text: &str) -> Option<f64> {
    let hours = crate::data_io::parse_hours(text).ok().flatten()?;
    valid_hours(hours).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_hours_agree_with_the_frontend_cases() {
        let cases: serde_json::Value = serde_json::from_str(include_str!("../testdata/text_parity.json")).unwrap();
        for case in cases["hours"].as_array().unwrap() {
            let (text, want) = (case[0].as_str().unwrap(), case[1].as_f64());
            assert_eq!(typed_hours(text), want, "{text:?}");
        }
    }

    fn game(appid: &str, name: &str, finished: bool, hours: f64, hltb: Option<f64>) -> FinishedGame {
        FinishedGame { appid: appid.into(), name: name.into(), store: "Steam".into(), finished, lifetime_hours: hours, hltb_main: hltb, hidden: false }
    }

    fn ids(v: &FillHoursView) -> Vec<&str> {
        v.prompts.iter().map(|p| p.appid.as_str()).collect()
    }

    #[test]
    fn a_finished_game_with_no_hours_is_listed_with_its_how_long_to_beat_time() {
        let v = zero_hour_finished(Lang::English, &[game("1", "Old Game", true, 0.0, Some(12.0))], &HashSet::new());
        assert_eq!(v.prompts[0].body, "Old Game is marked finished but has no hours. How Long to Beat says 12h (main story).");
        assert_eq!(v.prompts[0].use_label.as_deref(), Some("Use 12h"));
        assert_eq!(v.prompts[0].hint, None);
    }

    #[test]
    fn without_a_time_only_the_hint_is_offered() {
        let v = zero_hour_finished(Lang::English, &[game("1", "Old Game", true, 0.0, None), game("2", "Zero", true, 0.0, Some(0.0))], &HashSet::new());
        assert!(v.prompts.iter().all(|p| p.use_label.is_none() && p.hltb_main.is_none()));
        assert_eq!(v.prompts[0].hint.as_deref(), Some("No HowLongToBeat time yet"));
        assert_eq!(v.prompts[0].body, "Old Game is marked finished but has no hours.");
    }

    #[test]
    fn games_with_any_hours_are_not_listed() {
        let v = zero_hour_finished(Lang::English, &[game("1", "Store minutes", true, 0.5, None), game("2", "Sessions", true, 3.0, Some(5.0)), game("3", "Fix", true, 10.0, None)], &HashSet::new());
        assert!(v.prompts.is_empty());
    }

    #[test]
    fn unfinished_hidden_and_dismissed_games_are_not_listed() {
        let mut hidden = game("3", "Hidden", true, 0.0, None);
        hidden.hidden = true;
        let dismissed: HashSet<String> = ["4".to_string()].into();
        let v = zero_hour_finished(Lang::English, &[game("1", "Unfinished", false, 0.0, None), game("2", "Open", true, 0.0, None), hidden, game("4", "Dismissed", true, 0.0, None)], &dismissed);
        assert_eq!(ids(&v), ["2"]);
    }

    #[test]
    fn the_list_is_by_name() {
        let v = zero_hour_finished(Lang::English, &[game("1", "beta", true, 0.0, None), game("2", "Alpha", true, 0.0, None)], &HashSet::new());
        assert_eq!(ids(&v), ["2", "1"]);
    }

    #[test]
    fn hours_must_be_a_sane_positive_number() {
        assert_eq!(valid_hours(12.345), Ok(12.35));
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, 10_000.5] {
            assert!(valid_hours(bad).is_err(), "{bad}");
        }
        assert!(valid_hours(10_000.0).is_ok());
        assert!(valid_hours(0.004).is_err(), "0.004 rounds to nothing");
        assert_eq!(valid_hours(0.005), Ok(0.01));
    }

    #[test]
    fn write_fill_hours_fixture() {
        let games = [game("fx-1", "Old Racer", true, 0.0, Some(12.0)), game("fx-2", "Backyard Quest", true, 0.0, None)];
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/fill_hours");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("view.json"), serde_json::to_string_pretty(&zero_hour_finished(Lang::English, &games, &HashSet::new())).unwrap() + "\n").unwrap();
    }
}
