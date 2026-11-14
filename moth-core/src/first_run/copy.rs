//! Fixed words of the first-run screens, the evenings stepper and the
//! name step's checks.

use serde::Serialize;

use super::{duration_text, DEFAULT_HOURS};
use crate::onboarding::{goal, GoalStepper, WeekChoice, GOAL_MAX, GOAL_MIN};
use crate::i18n::{tr, tr_with, Lang};

pub const LANDING_TOAST: &str = "Up next and your plan are ready. Change either any time.";
pub fn landing_toast(lang: Lang) -> String {
    tr(lang, LANDING_TOAST)
}

const EXAMPLE_GAME_HOURS: f64 = 12.0;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunHello"))]
pub struct HelloCopy {
    pub headline_top: String,
    pub headline_lit: String,
    pub body: String,
    pub local_line: String,
    pub primary: String,
    pub pair_title: String,
    pub pair_body: String,
    pub pair_primary: String,
    pub pair_secondary: String,
    pub rec_why_title: String,
    pub rec_why_body: String,
    pub rec_why_primary: String,
    pub rec_why_secondary: String,
    pub rec_wait_title: String,
    pub rec_wait_body: String,
    pub rec_wait_primary: String,
    pub rec_wait_secondary: String,
    pub rec_denied_title: String,
    pub rec_denied_body: String,
    pub rec_denied_primary: String,
    pub rec_denied_secondary: String,
    pub rec_apps_title: String,
    pub rec_apps_body: String,
    pub rec_apps_primary_one: String,
    pub rec_apps_primary_many: String,
    pub rec_apps_primary_none: String,
    pub rec_apps_empty: String,
}

pub fn hello_copy(lang: Lang) -> HelloCopy {
    HelloCopy {
        headline_top: tr(lang, "Drawn to"),
        headline_lit: tr(lang, "what you play."),
        body: tr(lang, "Moth brings in every game you own, records what you play, and plans your evenings around it."),
        local_line: tr(lang, "Your library stays on this computer."),
        primary: tr(lang, "Bring in my games"),
        pair_title: tr(lang, "Scan the code on your computer"),
        pair_body: tr(lang, "In Moth on your PC, open You → Add a phone. Your library, plan and hours arrive in a few seconds."),
        pair_primary: tr(lang, "Open camera"),
        pair_secondary: tr(lang, "Start on this phone instead"),
        rec_why_title: tr(lang, "Let Moth see which games you open"),
        rec_why_body: tr(lang, "Android shares which apps were open and for how long. Moth only reads games, never messages, sites or anything you type. It stays on this phone."),
        rec_why_primary: tr(lang, "Open settings"),
        rec_why_secondary: tr(lang, "Not now"),
        rec_wait_title: tr(lang, "Turn on Moth, then come back"),
        rec_wait_body: tr(lang, "Find Moth in the list and switch it on. Moth notices when you're back."),
        rec_wait_primary: tr(lang, "Open settings again"),
        rec_wait_secondary: tr(lang, "Skip for now"),
        rec_denied_title: tr(lang, "Moth can't see your phone games yet"),
        rec_denied_body: tr(lang, "That's fine. You can log or time phone play like a console, and turn this on later from You."),
        rec_denied_primary: tr(lang, "Use the timer and quick log"),
        rec_denied_secondary: tr(lang, "Try settings again"),
        rec_apps_title: tr(lang, "These look like games"),
        rec_apps_body: tr(lang, "Ticked ones are counted. Change it any time in You → Recording."),
        rec_apps_primary_one: tr(lang, "Count 1 game"),
        rec_apps_primary_many: tr(lang, "Count {n} games"),
        rec_apps_primary_none: tr(lang, "Continue"),
        rec_apps_empty: tr(lang, "No games found on this phone. Add one later from You → Recording."),
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunEvenings"))]
pub struct EveningsView {
    pub title: String,
    pub body: String,
    pub stepper: GoalStepper,
    pub example: String,
    pub example_note: String,
    pub week_label: String,
    pub week: Vec<WeekChoice>,
    pub skip_label: String,
    /// What Skip uses.
    pub default_hours: u32,
    pub continue_label: String,
}

/// "a day", "3 days", "a week", "a fortnight", "6 weeks", "4 months".
fn span_words(lang: Lang, days: f64) -> String {
    if days < 7.0 {
        let d = days.round().max(1.0) as i64;
        return if d == 1 { tr(lang, "a day") } else { tr_with(lang, "{} days", &[&d.to_string()]) };
    }
    match ((days / 7.0).round() as i64).max(1) {
        1 if days < 60.0 => tr(lang, "a week"),
        2 if days < 60.0 => tr(lang, "a fortnight"),
        _ => duration_text(lang, days),
    }
}

pub fn evenings(lang: Lang, hours: f64, week_start: &str) -> EveningsView {
    let base = goal(hours.clamp(GOAL_MIN as f64, GOAL_MAX as f64));
    let stepper = GoalStepper { unit: tr(lang, "a week, about"), label: tr_with(lang, "{}h a week", &[&base.hours.to_string()]), ..base };
    let h = stepper.hours;
    let week = [("monday", "Monday"), ("sunday", "Sunday")].map(|(v, l)| WeekChoice { value: v.into(), label: tr(lang, l), on: week_start == v });
    EveningsView {
        title: tr(lang, "Your evenings"),
        body: tr(lang, "Roughly how many hours a week do you play? Moth uses it to date your finishes. It's not a goal and it never nags."),
        example: tr_with(lang, "At {}h a week, a {}-hour game takes about {}.", &[&h.to_string(), &(EXAMPLE_GAME_HOURS as i64).to_string(), &span_words(lang, EXAMPLE_GAME_HOURS / f64::from(h) * 7.0)]),
        example_note: tr(lang, "Change it any time in Settings."),
        week_label: tr(lang, "Your week starts on"),
        week: week.to_vec(),
        skip_label: tr_with(lang, "Skip, use {}h", &[&DEFAULT_HOURS.to_string()]),
        default_hours: DEFAULT_HOURS,
        continue_label: tr(lang, "Continue"),
        stepper,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_has_the_headline_the_local_line_and_both_buttons() {
        let h = hello_copy(Lang::English);
        assert_eq!((h.headline_top.as_str(), h.headline_lit.as_str()), ("Drawn to", "what you play."));
        assert_eq!(h.local_line, "Your library stays on this computer.");
        assert_eq!(h.primary, "Bring in my games");
        assert_eq!((h.pair_title.as_str(), h.pair_primary.as_str(), h.pair_secondary.as_str()), ("Scan the code on your computer", "Open camera", "Start on this phone instead"));
        assert_eq!((h.rec_why_primary.as_str(), h.rec_denied_primary.as_str(), h.rec_apps_primary_many.as_str()), ("Open settings", "Use the timer and quick log", "Count {n} games"));
    }

    #[test]
    fn evenings_default_to_eight_with_a_worked_example() {
        let e = evenings(Lang::English, 8.0, "monday");
        assert_eq!((e.stepper.value.as_str(), e.stepper.unit.as_str()), ("8h", "a week, about"));
        assert_eq!(e.example, "At 8h a week, a 12-hour game takes about a fortnight.");
        assert_eq!(e.skip_label, "Skip, use 8h");
        assert!(e.week[0].on && !e.week[1].on);
        assert_eq!(evenings(Lang::English, 14.0, "sunday").example, "At 14h a week, a 12-hour game takes about 6 days.");
        assert_eq!(evenings(Lang::English, 12.0, "sunday").example, "At 12h a week, a 12-hour game takes about a week.");
        assert_eq!(evenings(Lang::English, 40.0, "sunday").example, "At 40h a week, a 12-hour game takes about 2 days.");
        assert_eq!(evenings(Lang::English, 2.0, "sunday").example, "At 2h a week, a 12-hour game takes about 6 weeks.");
    }

    #[test]
    fn the_evenings_stepper_stays_within_its_clamps() {
        let hi = evenings(Lang::English, 99.0, "monday");
        assert_eq!((hi.stepper.hours, hi.stepper.can_up), (GOAL_MAX, false));
        let lo = evenings(Lang::English, 0.0, "monday");
        assert_eq!((lo.stepper.hours, lo.stepper.can_down), (GOAL_MIN, false));
    }

    #[test]
    fn the_landing_toast_is_exact() {
        assert_eq!(LANDING_TOAST, "Up next and your plan are ready. Change either any time.");
    }
}
