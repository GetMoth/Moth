//! Fixed words of the first-run screens, the evenings stepper and the
//! name step's checks.

use serde::Serialize;

use super::{duration_text, DEFAULT_HOURS};
use crate::onboarding::{goal, GoalStepper, WeekChoice, GOAL_MAX, GOAL_MIN};
use crate::i18n::{tr, tr_plural, tr_with, Lang};

pub const LANDING_TOAST: &str = "Queue and hours a week are ready. Change either any time.";
pub fn landing_toast(lang: Lang) -> String {
    tr(lang, LANDING_TOAST)
}

/// The Profile step: nickname, picture and language, plus the sync note.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunProfile"))]
pub struct ProfileCopy {
    pub title: String,
    pub sub: String,
    pub sub_phone: String,
    pub nickname: String,
    pub nickname_placeholder: String,
    /// Under the picture while the nickname is empty.
    pub nickname_empty: String,
    /// The longest nickname, the same limit as Settings' name.
    pub nickname_max: u32,
    pub language: String,
    pub choose: String,
    pub change: String,
    pub remove: String,
    pub primary: String,
    pub skip: String,
    pub sync_lead: String,
    pub sync_body: String,
}

pub fn profile_copy(lang: Lang) -> ProfileCopy {
    ProfileCopy {
        title: tr(lang, "Set up your profile"),
        sub: tr(lang, "Only on this computer. You can change it later in Settings."),
        sub_phone: tr(lang, "Only on this phone. You can change it later in Settings."),
        nickname: tr(lang, "Nickname"),
        nickname_placeholder: tr(lang, "e.g. NightOwl"),
        nickname_empty: tr(lang, "Your nickname"),
        nickname_max: crate::profile::NAME_MAX as u32,
        language: tr(lang, "Language"),
        choose: tr(lang, "Choose picture"),
        change: tr(lang, "Change picture"),
        remove: tr(lang, "Remove"),
        primary: tr(lang, "Continue"),
        skip: tr(lang, "Skip for now"),
        sync_lead: tr(lang, "Already use Moth on another device?"),
        sync_body: tr(lang, "Skip this. Your nickname and picture come over when you sync this device with it."),
    }
}

/// "Your device is set to Deutsch" offered in that language: each catalogue names its own language.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export, rename = "FirstRunDeviceLanguage"))]
pub struct DeviceLanguage {
    pub code: String,
    pub line: String,
    pub action: String,
    pub rtl: bool,
}

pub fn device_languages() -> Vec<DeviceLanguage> {
    Lang::ALL
        .iter()
        .map(|l| DeviceLanguage { code: l.code().to_string(), line: tr(*l, "Your device is set to English."), action: tr(*l, "Use English"), rtl: l.rtl() })
        .collect()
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
        headline_top: tr(lang, "Record"),
        headline_lit: tr(lang, "what you play."),
        body: tr(lang, "Moth imports every game you own, records what you play, and plans what to play next."),
        local_line: tr(lang, "Your library stays on this computer."),
        primary: tr(lang, "Import my games"),
        pair_title: tr(lang, "Scan the code on your computer"),
        pair_body: tr(lang, "In Moth on your PC, open Settings → Devices → Pair a device."),
        pair_primary: tr(lang, "Open camera"),
        pair_secondary: tr(lang, "Start on this phone instead"),
        rec_why_title: tr(lang, "Let Moth see which games you open"),
        rec_why_body: tr(lang, "Moth reads only which games were open, never messages, sites or typing. It stays on this phone."),
        rec_why_primary: tr(lang, "Open settings"),
        rec_why_secondary: tr(lang, "Not now"),
        rec_wait_title: tr(lang, "Allow usage access for Moth"),
        rec_wait_body: tr(lang, "Find Moth in the list and switch it on."),
        rec_wait_primary: tr(lang, "Open settings again"),
        rec_wait_secondary: tr(lang, "Skip for now"),
        rec_denied_title: tr(lang, "Moth can't see your phone games yet"),
        rec_denied_body: tr(lang, "You can log phone play by hand, or turn this on later in You."),
        rec_denied_primary: tr(lang, "Log by hand"),
        rec_denied_secondary: tr(lang, "Open settings again"),
        rec_apps_title: tr(lang, "These look like games"),
        rec_apps_body: tr(lang, "Ticked games are counted. Change in You → Recording."),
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

/// "a day", "3 days", "a week", "2 weeks", "6 weeks", "4 months".
fn span_words(lang: Lang, days: f64) -> String {
    if days < 7.0 {
        let d = days.round().max(1.0) as i64;
        return if d == 1 { tr(lang, "a day") } else { tr_plural(lang, d, "{} day", "{} days") };
    }
    match ((days / 7.0).round() as i64).max(1) {
        1 if days < 60.0 => tr(lang, "a week"),
        2 if days < 60.0 => tr(lang, "2 weeks"),
        _ => duration_text(lang, days),
    }
}

pub fn evenings(lang: Lang, hours: f64, week_start: &str) -> EveningsView {
    let base = goal(hours.clamp(GOAL_MIN as f64, GOAL_MAX as f64));
    let stepper = GoalStepper { unit: tr(lang, "a week, about"), label: tr_with(lang, "{}h a week", &[&base.hours.to_string()]), ..base };
    let h = stepper.hours;
    let week = [("monday", "Monday"), ("sunday", "Sunday")].map(|(v, l)| WeekChoice { value: v.into(), label: tr(lang, l), on: week_start == v });
    EveningsView {
        title: tr(lang, "Hours a week"),
        body: tr(lang, "How many hours a week do you play? Moth uses this to estimate finish dates."),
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
    fn profile_copy_says_where_it_lives_and_keeps_the_settings_name_limit() {
        let p = profile_copy(Lang::English);
        assert_eq!((p.title.as_str(), p.nickname.as_str(), p.nickname_max), ("Set up your profile", "Nickname", 40));
        assert!(p.sub.contains("this computer") && p.sub_phone.contains("this phone"));
        let de = profile_copy(Lang::German);
        assert_ne!(de.title, p.title);
    }

    #[test]
    fn every_language_names_itself_in_its_own_device_line() {
        let all = device_languages();
        assert_eq!(all.len(), Lang::ALL.len());
        let de = all.iter().find(|d| d.code == "de").unwrap();
        assert_eq!((de.line.as_str(), de.action.as_str()), ("Dein Gerät ist auf Deutsch eingestellt.", "Deutsch verwenden"));
        for d in all.iter().filter(|d| d.code != "en") {
            assert_ne!(d.line, "Your device is set to English.", "{} has no device line", d.code);
            assert_ne!(d.action, "Use English", "{} has no device button", d.code);
            assert!(!d.line.contains("English") && !d.action.contains("English"), "{} names English instead of itself", d.code);
        }
        assert!(all.iter().find(|d| d.code == "ar").unwrap().rtl);
    }

    #[test]
    fn hello_has_the_headline_the_local_line_and_both_buttons() {
        let h = hello_copy(Lang::English);
        assert_eq!((h.headline_top.as_str(), h.headline_lit.as_str()), ("Record", "what you play."));
        assert_eq!(h.local_line, "Your library stays on this computer.");
        assert_eq!(h.primary, "Import my games");
        assert_eq!((h.pair_title.as_str(), h.pair_primary.as_str(), h.pair_secondary.as_str()), ("Scan the code on your computer", "Open camera", "Start on this phone instead"));
        assert_eq!((h.rec_why_primary.as_str(), h.rec_denied_primary.as_str(), h.rec_apps_primary_many.as_str()), ("Open settings", "Log by hand", "Count {n} games"));
    }

    #[test]
    fn evenings_default_to_eight_with_a_worked_example() {
        let e = evenings(Lang::English, 8.0, "monday");
        assert_eq!((e.stepper.value.as_str(), e.stepper.unit.as_str()), ("8h", "a week, about"));
        assert_eq!(e.example, "At 8h a week, a 12-hour game takes about 2 weeks.");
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
        assert_eq!(LANDING_TOAST, "Queue and hours a week are ready. Change either any time.");
    }
}
