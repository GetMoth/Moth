//! "Time's up" (Phase 12g, opt-in): Tonight asks how long you've got; once you pick, Moth sends one
//! quiet note when you have played that long. Never a second note, never on "All evening".

use serde::{Deserialize, Serialize};

pub const TOGGLE_KEY: &str = "notify_times_up";

/// What the person picked on Tonight, and whether the note went out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Budget {
    pub hours: f64,
    /// "1 hour", as the Tonight chip said it.
    pub label: String,
    /// RFC 3339 UTC.
    pub set_at: String,
    /// The evening it was set (`evening_day`): local `YYYY-MM-DD`, which a budget set at 23:00 keeps
    /// until the small hours are over.
    pub day: String,
    pub notified: bool,
}

/// Local hour at which an evening is over: play at 00:30 still belongs to the evening before.
pub const EVENING_ENDS_HOUR: i64 = 5;

/// The evening a local time belongs to, as `YYYY-MM-DD`.
pub fn evening_day(local: chrono::NaiveDateTime) -> String {
    (local - chrono::Duration::hours(EVENING_ENDS_HOUR)).date().format("%Y-%m-%d").to_string()
}

/// Whether the note is due: the current evening's budget (`today` is `evening_day` now), not sent yet, played at least that long since it was set.
pub fn due(b: &Budget, today: &str, played_secs: f64) -> bool {
    !b.notified && b.day == today && b.hours > 0.0 && played_secs >= b.hours * 3600.0
}

fn hm(secs: f64) -> String {
    let m = (secs / 60.0).round() as i64;
    if m < 60 {
        format!("{m}m")
    } else {
        format!("{}h {:02}m", m / 60, m % 60)
    }
}

/// The notification: no guilt, one plain sentence.
pub fn note(lang: crate::i18n::Lang, b: &Budget, played_secs: f64, game: &str) -> (String, String) {
    (crate::i18n::tr(lang, "Time's up for tonight"), crate::i18n::tr_with(lang, "{} of {}, the {} you had in mind. Keep going if you like.", &[&hm(played_secs), game, &b.label]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget(hours: f64) -> Budget {
        Budget { hours, label: "1 hour".into(), set_at: "2026-10-15T18:00:00Z".into(), day: "2026-10-15".into(), notified: false }
    }

    #[test]
    fn the_note_goes_once_on_the_evening_it_was_asked_for() {
        let b = budget(1.0);
        assert!(!due(&b, "2026-10-15", 3500.0));
        assert!(due(&b, "2026-10-15", 3600.0));
        assert!(!due(&b, "2026-10-16", 9000.0), "yesterday's choice");
        assert!(!due(&Budget { notified: true, ..b.clone() }, "2026-10-15", 9000.0), "only once");
        assert!(!due(&budget(0.0), "2026-10-15", 9000.0), "All evening never nudges");
        assert_eq!(note(crate::i18n::Lang::English, &b, 3725.0, "Hades II").1, "1h 02m of Hades II, the 1 hour you had in mind. Keep going if you like.");
    }

    #[test]
    fn an_evening_runs_past_midnight_until_five() {
        let at = |d: &str| chrono::NaiveDateTime::parse_from_str(d, "%Y-%m-%d %H:%M").unwrap();
        assert_eq!(evening_day(at("2026-10-15 23:10")), "2026-10-15");
        assert_eq!(evening_day(at("2026-10-16 00:30")), "2026-10-15");
        assert_eq!(evening_day(at("2026-10-16 04:59")), "2026-10-15");
        assert_eq!(evening_day(at("2026-10-16 05:00")), "2026-10-16");
        let b = budget(1.0);
        assert!(due(&b, &evening_day(at("2026-10-16 00:30")), 3600.0), "a budget set last night still fires after midnight");
        assert!(!due(&b, &evening_day(at("2026-10-16 18:00")), 9000.0), "but not the next evening");
    }
}
