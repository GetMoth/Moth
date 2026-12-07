//! The sentence a change's toast shows, built from the names and numbers the
//! change touched. Every platform shows these as they are; none writes its own.

use chrono::NaiveDate;

use crate::i18n::{helpers::plural, tr, tr_plural, tr_plural_with, tr_with, Lang};

fn games(lang: Lang, n: usize) -> String {
    plural(lang, n as u32, "{} game", "{} games")
}

pub fn session_edited(lang: Lang, name: &str) -> String {
    tr_with(lang, "Saved {}.", &[name])
}

pub fn session_split(lang: Lang, name: &str) -> String {
    tr_with(lang, "Split {} in two.", &[name])
}

pub fn session_moved(lang: Lang, to: &str) -> String {
    tr_with(lang, "Moved the session to {}.", &[to])
}

pub fn sessions_merged(lang: Lang, count: usize) -> String {
    tr_plural(lang, count as i64, "Merged {} session.", "Merged {} sessions.")
}

pub fn session_deleted(lang: Lang, name: &str, length: &str) -> String {
    tr_with(lang, "Deleted {} ({}).", &[name, length])
}

pub fn session_added(lang: Lang, name: &str, length: &str) -> String {
    tr_with(lang, "Added {} of {}.", &[length, name])
}

pub fn session_logged(lang: Lang, name: &str, minutes: f64) -> String {
    tr_plural_with(lang, minutes.round() as i64, "Logged {} minute of {}.", "Logged {} minutes of {}.", &[name])
}

pub fn status_set(lang: Lang, name: &str, label: &str) -> String {
    tr_with(lang, "{} is now {}.", &[name, label])
}

pub fn finished_before_moth_set(lang: Lang, name: &str, on: bool) -> String {
    if on { tr_with(lang, "{} is finished, from before Moth. It's left out of Stats.", &[name]) } else { tr_with(lang, "{} counts as finished now.", &[name]) }
}

pub fn up_next_set(lang: Lang, name: &str, on: bool) -> String {
    if on { tr_with(lang, "{} added to the queue.", &[name]) } else { tr_with(lang, "{} removed from the queue.", &[name]) }
}

/// Adding a game that isn't installed: it still goes in, with a gentle note. `store` is the
/// store's name; "Local" and "Other" have nothing to install from.
pub fn up_next_not_installed(lang: Lang, name: &str, store: &str) -> String {
    let base = up_next_set(lang, name, true);
    match store {
        "Local" | "Other" | "" => tr_with(lang, "{} Not installed yet.", &[&base]),
        s => tr_with(lang, "{} Not installed yet. Install it from {} first.", &[&base, s]),
    }
}

pub fn first_in_up_next(lang: Lang, name: &str) -> String {
    tr_with(lang, "{} is first in the queue now.", &[name])
}

pub fn release_alert_set(lang: Lang, name: &str, on: bool) -> String {
    if on { tr_with(lang, "Moth will tell you when {} is out.", &[name]) } else { tr_with(lang, "Release alert off for {}.", &[name]) }
}

pub fn pin_set(lang: Lang, name: &str, lane: Option<i64>) -> String {
    match lane {
        Some(l) => tr_with(lang, "{} pinned to slot {}.", &[name, &(l + 1).to_string()]),
        None => tr_with(lang, "{} is no longer pinned to a slot.", &[name]),
    }
}

pub fn due_set(lang: Lang, name: &str, set: bool) -> String {
    if set { tr_with(lang, "Moth will plan {} to finish by then.", &[name]) } else { tr(lang, "Finish by date removed.") }
}

/// A goal that waits for a release with no date yet.
pub fn goal_waits_for_date(lang: Lang) -> String {
    tr(lang, "Goal set. Moth looks for a release date every day.")
}

/// Goals for `games` games before one release: one toast for the whole list. A release with no date yet says Moth checks every day.
pub fn goals_set_before(lang: Lang, games: usize, dated: bool) -> String {
    if !dated {
        return goal_waits_for_date(lang);
    }
    crate::i18n::tr_plural(lang, games as i64, "Goal set for {} game.", "Goals set for {} games.")
}

pub fn game_goal_set(lang: Lang, name: &str) -> String {
    tr_with(lang, "Goal set for {}.", &[name])
}

pub fn hours_fixed(lang: Lang, name: &str, back_to_tracked: bool) -> String {
    if back_to_tracked { tr_with(lang, "{} uses recorded hours again.", &[name]) } else { tr_with(lang, "Saved hours for {}.", &[name]) }
}

pub fn main_time_set(lang: Lang, name: &str) -> String {
    tr_with(lang, "Main story time for {} saved.", &[name])
}

pub fn length_choice_set(lang: Lang, name: &str) -> String {
    tr_with(lang, "Length that counts for {} saved.", &[name])
}

pub fn hours_filled(lang: Lang, name: &str, hours: f64) -> String {
    tr_with(lang, "{} added to {}, as hours from before Moth.", &[&crate::format::fh(hours), name])
}

pub fn hours_filled_many(lang: Lang, count: usize) -> String {
    tr_with(lang, "Added hours to {}.", &[&games(lang, count)])
}

pub fn store_hours_kept(lang: Lang, name: &str) -> String {
    tr_with(lang, "Keeping {} as Moth recorded it.", &[name])
}

pub fn same_game_linked(lang: Lang, name: &str, other: &str) -> String {
    tr_with(lang, "{} and {} are now one game.", &[name, other])
}

pub fn copy_ownership_set(lang: Lang, name: &str, store: &str, label: &str) -> String {
    tr_with(lang, "The {} copy of {} is now {}.", &[store, name, label])
}

pub fn game_hidden(lang: Lang, name: &str, reason: crate::game_card::HideReason) -> String {
    match reason {
        crate::game_card::HideReason::NotAGame => tr_with(lang, "{} hidden and no longer counted as a game.", &[name]),
        crate::game_card::HideReason::DontWant => tr_with(lang, "{} hidden from the Library. Its hours still count.", &[name]),
    }
}

pub fn game_shown_again(lang: Lang, name: &str) -> String {
    tr_with(lang, "{} is back in the Library.", &[name])
}

pub fn not_same_game(lang: Lang, name: &str, store: &str) -> String {
    tr_with(lang, "The {} copy is no longer counted as {}.", &[store, name])
}

pub fn bulk_kind(lang: Lang, count: usize, is_game: bool) -> String {
    let n = games(lang, count);
    if is_game { tr_with(lang, "{} counted as games.", &[&n]) } else { tr_with(lang, "{} no longer counted as games.", &[&n]) }
}

pub fn shelf_made(lang: Lang, name: &str) -> String {
    tr_with(lang, "Made list {}. Select games to add them.", &[name])
}

pub fn shelf_deleted(lang: Lang, name: &str) -> String {
    tr_with(lang, "Deleted list {}.", &[name])
}

pub fn shelf_added(lang: Lang, shelf: &str, count: usize) -> String {
    tr_with(lang, "Added {} to {}.", &[&games(lang, count), shelf])
}

pub fn shelf_removed(lang: Lang, shelf: &str, count: usize) -> String {
    tr_with(lang, "Removed {} from {}.", &[&games(lang, count), shelf])
}

pub fn bulk_up_next(lang: Lang, count: usize) -> String {
    tr_with(lang, "Added {} to the queue.", &[&games(lang, count)])
}

pub fn bulk_status(lang: Lang, count: usize, label: &str) -> String {
    tr_with(lang, "{} marked {}.", &[&games(lang, count), label])
}

pub fn bulk_finished_before_moth(lang: Lang, count: usize) -> String {
    tr_with(lang, "{} marked finished, from before Moth.", &[&games(lang, count)])
}

pub fn game_added(lang: Lang, name: &str, wishlist: bool) -> String {
    if wishlist { tr_with(lang, "{} added to your wishlist.", &[name]) } else { tr_with(lang, "{} added to your Library.", &[name]) }
}

/// A queue move: one step reads as earlier or later, a longer drag names the place. A place past the
/// end of a queue of `len` is the last one.
pub fn queue_moved(lang: Lang, name: &str, from: usize, to: usize, len: usize) -> String {
    let (from, to) = (from.min(len.saturating_sub(1)), to.min(len.saturating_sub(1)));
    match (to as i64 - from as i64).abs() {
        1 if to < from => tr_with(lang, "Moved {} earlier.", &[name]),
        1 => tr_with(lang, "Moved {} later.", &[name]),
        _ => tr_with(lang, "Moved {} to #{} in the queue.", &[name, &(to + 1).to_string()]),
    }
}

pub fn queue_removed(lang: Lang, name: &str) -> String {
    tr_with(lang, "Removed {} from the queue.", &[name])
}

pub fn games_at_once(lang: Lang, count: i64) -> String {
    tr_with(lang, "Planning {} at once.", &[&tr_plural(lang, count, "{} game", "{} games")])
}

pub fn goal_set(lang: Lang, label: &str) -> String {
    tr_with(lang, "Hours a week: {}.", &[label])
}

pub fn reminder_set(lang: Lang, name: &str, day: NaiveDate, on: bool) -> String {
    let weekday = crate::i18n::weekday_in_sentence(lang, day);
    let text = if on { tr_with(lang, "Moth will remind you about {} on {}.", &[name, &weekday]) } else { tr_with(lang, "Reminder off for {}.", &[&weekday]) };
    if !text.starts_with(&weekday) {
        return text;
    }
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    #[test]
    fn hiding_says_whether_the_hours_still_count() {
        use crate::game_card::HideReason::*;
        assert_eq!(game_hidden(Lang::English, "Hades OST", NotAGame), "Hades OST hidden and no longer counted as a game.");
        assert_eq!(game_hidden(Lang::English, "Hades", DontWant), "Hades hidden from the Library. Its hours still count.");
        assert_eq!(game_shown_again(Lang::English, "Hades"), "Hades is back in the Library.");
        assert_eq!(copy_ownership_set(Lang::English, "Hades", "GOG", "Physical"), "The GOG copy of Hades is now Physical.");
    }

    #[test]
    fn a_queue_move_of_one_place_says_earlier_or_later_and_a_longer_one_names_the_place() {
        assert_eq!(queue_moved(Lang::English, "Hades", 3, 2, 6), "Moved Hades earlier.");
        assert_eq!(queue_moved(Lang::English, "Hades", 2, 3, 6), "Moved Hades later.");
        assert_eq!(queue_moved(Lang::English, "Hades", 5, 0, 6), "Moved Hades to #1 in the queue.");
        assert_eq!(queue_moved(Lang::English, "Hades", 0, 999, 4), "Moved Hades to #4 in the queue.");
        assert_eq!(queue_moved(Lang::English, "Hades", 2, 999, 4), "Moved Hades later.");
    }

    #[test]
    fn counts_and_toggles_read_naturally() {
        assert_eq!(shelf_added(Lang::English, "Cosy", 1), "Added 1 game to Cosy.");
        assert_eq!(bulk_status(Lang::English, 3, "Finished"), "3 games marked Finished.");
        assert_eq!(hours_filled_many(Lang::English, 3), "Added hours to 3 games.");
        assert_eq!(up_next_set(Lang::English, "Hades", false), "Hades removed from the queue.");
        assert_eq!(pin_set(Lang::English, "Hades", Some(0)), "Hades pinned to slot 1.");
        assert_eq!(pin_set(Lang::English, "Hades", None), "Hades is no longer pinned to a slot.");
        assert_eq!(due_set(Lang::English, "Hades", false), "Finish by date removed.");
        assert_eq!(games_at_once(Lang::English, 1), "Planning 1 game at once.");
        assert_eq!(session_logged(Lang::English, "Hades", 45.0), "Logged 45 minutes of Hades.");
    }

    #[test]
    fn adding_a_game_that_is_not_installed_adds_a_gentle_note() {
        assert_eq!(up_next_not_installed(Lang::English, "Hades", "Steam"), "Hades added to the queue. Not installed yet. Install it from Steam first.");
        assert_eq!(up_next_not_installed(Lang::English, "Hades", "Local"), "Hades added to the queue. Not installed yet.");
    }

    #[test]
    fn a_reminder_names_the_weekday() {
        let thursday = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
        assert_eq!(reminder_set(Lang::English, "Hades", thursday, true), "Moth will remind you about Hades on Thursday.");
        assert_eq!(reminder_set(Lang::English, "Hades", thursday, false), "Reminder off for Thursday.");
    }

    #[test]
    fn a_reminder_writes_the_weekday_in_lower_case_where_the_language_does() {
        let monday = NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
        assert_eq!(reminder_set(Lang::German, "Hades", monday, true), "Moth erinnert dich an Hades am Montag.");
        assert_eq!(reminder_set(Lang::French, "Hades", monday, true), "Rappel pour Hades : lundi.");
        assert_eq!(reminder_set(Lang::Spanish, "Hades", monday, true), "Moth te avisar\u{e1} de Hades. D\u{ed}a: lunes.");
        assert_eq!(reminder_set(Lang::Polish, "Hades", monday, false), "Przypomnienie wy\u{142}\u{105}czone: poniedzia\u{142}ek.");
    }

    #[test]
    fn a_reminder_that_opens_with_the_weekday_starts_with_a_capital() {
        let monday = NaiveDate::from_ymd_opt(2026, 10, 12).unwrap();
        assert_eq!(reminder_set(Lang::Turkish, "Hades", monday, false), "Pazartesi i\u{e7}in hat\u{131}rlatma kapal\u{131}.");
        assert_eq!(reminder_set(Lang::Ukrainian, "Hades", monday, false), "\u{41d}\u{430}\u{433}\u{430}\u{434}\u{443}\u{432}\u{430}\u{43d}\u{43d}\u{44f} \u{432}\u{438}\u{43c}\u{43a}\u{43d}\u{435}\u{43d}\u{43e}: \u{43f}\u{43e}\u{43d}\u{435}\u{434}\u{456}\u{43b}\u{43e}\u{43a}.");
        assert_eq!(reminder_set(Lang::German, "Hades", monday, false), "Erinnerung f\u{fc}r Montag ausgeschaltet.");
        assert_eq!(reminder_set(Lang::French, "Hades", monday, false), "Rappel d\u{e9}sactiv\u{e9} : lundi.");
    }
}
