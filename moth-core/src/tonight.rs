use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_with, Lang};

/// The four "How long have you got?" lengths, in hours.
pub const SLOTS: [(&str, f64); 4] = [("30 min", 0.5), ("1 hour", 1.0), ("2 hours", 2.0), ("All evening", 3.5)];
pub const PICK_COUNT: usize = 3;
const RELIGHT_AFTER_DAYS: i64 = 20;
/// The short note on a pick, and on an Up next card, for a game that isn't installed.
pub const NOT_INSTALLED: &str = "Not installed";

/// Points an installed game adds to its pick score. Picks score about 44 to 110 and the rules
/// differ by well over 10 between them (Start fresh 44+, Keep going 60+, Relight 66+, Finish
/// tonight ~99); a game's own fit to the slot is worth up to 10 and the front of Up next 8. 6
/// is below both of those: it settles near-ties (within 6 points) in favour of what can start
/// now, and a clearly better pick (6 or more points ahead) still wins whether or not it is installed.
pub const INSTALLED_BOOST: f64 = 6.0;

/// One candidate: in Up next, playing or endless, and not the live game.
#[derive(Debug, Clone, Default)]
pub struct TonightGame {
    pub appid: String,
    pub name: String,
    pub played_hours: f64,
    /// Estimate left for this player; `None` when there's no estimate.
    pub left_hours: Option<f64>,
    /// Estimated total, for "Start fresh".
    pub total_hours: Option<f64>,
    pub endless: bool,
    /// A daily check-in game (gacha); `played_today` hides it once done.
    pub dailies: bool,
    pub played_today: bool,
    pub days_quiet: Option<i64>,
    /// Position in Up next, if queued.
    pub queue_index: Option<usize>,
    /// This game's usual sitting length in hours, if known.
    pub usual_session_hours: Option<f64>,
    /// Installed on this computer. `None` when Moth has no install data at all (nothing scanned
    /// yet), so nothing is boosted or labelled.
    pub installed: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct TonightPick {
    pub appid: String,
    pub name: String,
    pub tag: String,
    pub why: String,
    pub score: f64,
}

/// v20 `vTonight` picks: first matching rule wins per game, top three by score.
pub fn picks(lang: Lang, games: &[TonightGame], slot_hours: f64) -> Vec<TonightPick> {
    let mut out: Vec<TonightPick> = games.iter().filter_map(|g| pick(lang, g, slot_hours)).collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out.truncate(PICK_COUNT);
    out
}

type Rule = (&'static str, String, f64);

fn pick(lang: Lang, g: &TonightGame, slot: f64) -> Option<TonightPick> {
    let fit = f64::max(0.0, 1.0 - (g.usual_session_hours.unwrap_or(1.5) - slot).abs() / 2.0) * 10.0;
    let left = g.left_hours.unwrap_or(0.0);
    let (tag, why, score) = if g.dailies {
        dailies(lang, g)?
    } else if g.endless {
        quick_hit(lang, g, slot, fit)?
    } else if g.played_hours <= 0.0 {
        start_fresh(lang, g, slot, fit)
    } else if left > 0.0 && left <= slot * 1.15 {
        ("Finish tonight", tr_with(lang, "{} left for you. You could see the ending tonight.", &[&fh(left)]), 100.0 - left)
    } else if g.days_quiet.is_some_and(|q| q > RELIGHT_AFTER_DAYS) {
        relight(lang, g, slot, left, fit)
    } else {
        keep_going(lang, g, fit)
    };
    let (why, score) = apply_install(lang, g, why, score);
    Some(TonightPick { appid: g.appid.clone(), name: g.name.clone(), tag: tag.to_string(), why, score })
}

/// Installed games get `INSTALLED_BOOST`; known-not-installed ones say so. Dailies are left alone:
/// a check-in often happens on a phone.
fn apply_install(lang: Lang, g: &TonightGame, why: String, score: f64) -> (String, f64) {
    match g.installed {
        _ if g.dailies => (why, score),
        Some(true) => (why, score + INSTALLED_BOOST),
        Some(false) => (format!("{why} {}", tr(lang, "Not installed.")), score),
        None => (why, score),
    }
}

fn quiet_days(g: &TonightGame) -> f64 {
    g.days_quiet.unwrap_or(0) as f64
}

fn bonus(cond: bool, points: f64) -> f64 {
    if cond {
        points
    } else {
        0.0
    }
}

fn dailies(lang: Lang, g: &TonightGame) -> Option<Rule> {
    (!g.played_today).then(|| ("Dailies", tr(lang, "Today's check-in is still open. About 15 minutes, on your phone or PC."), 92.0))
}

fn quick_hit(lang: Lang, g: &TonightGame, slot: f64, fit: f64) -> Option<Rule> {
    let score = 58.0 + if slot <= 0.5 { 18.0 } else { 6.0 } - f64::min(20.0, quiet_days(g) / 3.0) + fit;
    let why = if slot <= 0.5 { tr(lang, "No finish line to chase. Good for 30 min.") } else { tr(lang, "No finish line to chase. Good for 1 hour.") };
    (slot <= 1.0).then_some(("Quick hit", why, score))
}

fn start_fresh(lang: Lang, g: &TonightGame, slot: f64, fit: f64) -> Rule {
    let score = 44.0 + bonus(slot >= 2.0, 16.0) + bonus(slot >= 3.0, 14.0) + bonus(g.queue_index.is_some(), 6.0) + fit;
    let why = match g.total_hours {
        Some(t) => tr_with(lang, "About {} for you in total. Tonight is chapter one.", &[&fh(t)]),
        None => tr(lang, "Tonight is chapter one."),
    };
    ("Start fresh", why, score)
}

fn relight(lang: Lang, g: &TonightGame, slot: f64, left: f64, fit: f64) -> Rule {
    let quiet = quiet_days(g);
    let score = 66.0 + f64::min(12.0, quiet / 5.0) + bonus(slot >= 2.0, 6.0) - bonus(slot < 1.5 && left > 10.0, 8.0) + fit;
    ("Relight", tr_with(lang, "{} days quiet, {} in. A good night to pick it back up.", &[&g.days_quiet.unwrap_or(0).to_string(), &fh(g.played_hours)]), score)
}

fn keep_going(lang: Lang, g: &TonightGame, fit: f64) -> Rule {
    let mut why = match g.left_hours {
        Some(l) => tr_with(lang, "About {} left for you.", &[&fh(l)]),
        None => tr_with(lang, "{} in so far.", &[&fh(g.played_hours)]),
    };
    let warm = match g.days_quiet {
        Some(d) if d <= 0 => Some(tr(lang, "Still warm from today.")),
        Some(1) => Some(tr(lang, "Still warm from yesterday.")),
        Some(d) if d <= 3 => Some(tr_plural(lang, d, "Still warm from {} day ago.", "Still warm from {} days ago.")),
        _ => None,
    };
    if let Some(w) = warm {
        why.push(' ');
        why.push_str(&w);
    }
    let queue_bonus = g.queue_index.map_or(0.0, |i| 8.0 - i as f64);
    ("Keep going", why, 60.0 + queue_bonus - quiet_days(g) / 4.0 + fit)
}

/// "Your sessions usually run 1.4h": total hours over sessions, 1.4h with none.
pub fn usual_session_hours(total_hours: f64, sessions: usize) -> f64 {
    if sessions == 0 {
        1.4
    } else {
        total_hours / sessions as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(appid: &str) -> TonightGame {
        TonightGame { appid: appid.into(), name: appid.into(), played_hours: 10.0, left_hours: Some(20.0), days_quiet: Some(2), ..Default::default() }
    }

    #[test]
    fn dailies_outrank_everything_until_played_today() {
        let d = TonightGame { dailies: true, ..game("zzz") };
        assert_eq!(picks(Lang::English, &[game("a"), d.clone()], 1.0)[0].tag, "Dailies");
        let done = TonightGame { played_today: true, ..d };
        assert!(picks(Lang::English, &[done], 1.0).is_empty());
    }

    #[test]
    fn endless_games_only_suit_short_slots() {
        let e = TonightGame { endless: true, ..game("e") };
        assert_eq!(picks(Lang::English, std::slice::from_ref(&e), 0.5)[0].tag, "Quick hit");
        assert_eq!(picks(Lang::English, std::slice::from_ref(&e), 0.5)[0].why, "No finish line to chase. Good for 30 min.");
        assert!(picks(Lang::English, &[e], 2.0).is_empty());
    }

    #[test]
    fn a_fresh_game_with_no_estimate_does_not_claim_a_length() {
        let fresh = TonightGame { played_hours: 0.0, total_hours: None, ..game("fresh") };
        assert_eq!(picks(Lang::English, &[fresh], 3.5)[0].why, "Tonight is chapter one.");
    }

    #[test]
    fn rules_apply_in_order_with_v20_scores() {
        let fresh = TonightGame { played_hours: 0.0, total_hours: Some(12.0), queue_index: Some(0), ..game("fresh") };
        let p = &picks(Lang::English, &[fresh], 3.5)[0];
        assert_eq!(p.tag, "Start fresh");
        assert_eq!(p.why, "About 12h for you in total. Tonight is chapter one.");
        assert_eq!(p.score, 44.0 + 16.0 + 14.0 + 6.0);

        let close = TonightGame { left_hours: Some(0.9), ..game("close") };
        let p = &picks(Lang::English, &[close], 1.0)[0];
        assert_eq!((p.tag.as_str(), p.score), ("Finish tonight", 99.1));

        let quiet = TonightGame { days_quiet: Some(62), played_hours: 14.0, ..game("quiet") };
        let p = &picks(Lang::English, &[quiet], 2.0)[0];
        assert_eq!(p.tag, "Relight");
        assert_eq!(p.why, "62 days quiet, 14h in. A good night to pick it back up.");
    }

    #[test]
    fn keep_going_mentions_a_recent_session_and_favours_the_queue_front() {
        let first = TonightGame { queue_index: Some(0), days_quiet: Some(1), ..game("first") };
        let later = TonightGame { queue_index: Some(5), days_quiet: Some(1), ..game("later") };
        let out = picks(Lang::English, &[later, first], 1.0);
        assert_eq!(out[0].appid, "first");
        assert_eq!(out[0].why, "About 20h left for you. Still warm from yesterday.");
    }

    fn near(id: &str, installed: Option<bool>) -> TonightGame {
        TonightGame { installed, ..game(id) }
    }

    #[test]
    fn installed_games_win_near_ties_and_unknown_install_data_changes_nothing() {
        let out = picks(Lang::English, &[near("a", Some(false)), near("b", Some(true))], 1.0);
        assert_eq!(out[0].appid, "b");
        assert_eq!(out[0].score - out[1].score, INSTALLED_BOOST);
        let unknown = picks(Lang::English, &[near("a", None), near("b", None)], 1.0);
        assert_eq!((unknown[0].appid.as_str(), unknown[0].why.as_str()), ("a", "About 20h left for you. Still warm from 2 days ago."));
    }

    #[test]
    fn the_boost_never_beats_a_clearly_better_fit() {
        let queued = |id: &str, at: usize, installed: bool| TonightGame { queue_index: Some(at), ..near(id, Some(installed)) };
        let front = queued("front", 0, false);
        let gap = picks(Lang::English, &[front.clone(), queued("back", 7, false)], 1.0);
        assert_eq!(gap[0].score - gap[1].score, 7.0, "seven points apart, more than the boost");
        assert_eq!(picks(Lang::English, &[queued("back", 7, true), front.clone()], 1.0)[0].appid, "front");
        assert_eq!(picks(Lang::English, &[queued("third", 3, true), front], 1.0)[0].appid, "third", "five points apart: the installed game moves ahead");
    }

    #[test]
    fn a_game_that_is_not_installed_says_so_in_its_reason_and_dailies_do_not() {
        let p = &picks(Lang::English, &[near("a", Some(false))], 1.0)[0];
        assert_eq!(p.why, "About 20h left for you. Still warm from 2 days ago. Not installed.");
        assert!(picks(Lang::English, &[near("a", Some(true))], 1.0)[0].why.ends_with("days ago."));
        let daily = TonightGame { dailies: true, ..near("d", Some(false)) };
        let p = &picks(Lang::English, &[daily], 1.0)[0];
        assert_eq!((p.score, p.why.contains("Not installed")), (92.0, false));
    }

    #[test]
    fn at_most_three_picks() {
        let games: Vec<TonightGame> = (0..6).map(|i| game(&i.to_string())).collect();
        assert_eq!(picks(Lang::English, &games, 1.0).len(), 3);
    }
}
