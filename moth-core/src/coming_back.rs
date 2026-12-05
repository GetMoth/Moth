use serde::Serialize;

use crate::format::{fh_l, fhm_l};
use crate::i18n::{tr, tr_with, Lang};

/// A recorded session shorter than this does not bring up the "Welcome back" question.
pub const MIN_MINUTES: f64 = 10.0;
/// Within this many hours of the estimate, Mark finished is the likeliest answer.
pub const NEAR_FINISH_HOURS: f64 = 1.0;

pub struct ComingBackInput {
    pub lang: Lang,
    pub appid: String,
    pub name: String,
    pub session_id: i64,
    pub store_label: String,
    pub start_clock: String,
    pub end_clock: String,
    pub minutes: f64,
    pub played_hours: f64,
    /// Hours left by the game's estimate; none without one.
    pub left_hours: Option<f64>,
    pub tonight_hours: f64,
    pub week_hours: f64,
    pub in_queue: bool,
    pub finished: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ComingBackKey {
    /// Up next already has it.
    Keep,
    /// Put it in Up next.
    Add,
    Finish,
    Swap,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ComingBackAction {
    pub key: ComingBackKey,
    pub label: String,
    pub primary: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ComingBackView {
    pub appid: String,
    pub name: String,
    #[cfg_attr(any(test, feature = "ts"), ts(type = "number"))]
    pub session_id: i64,
    /// "1h 12m of Hades."
    pub title: String,
    pub sentence: String,
    pub footer: String,
    /// In the order shown; the first one holds focus.
    pub actions: Vec<ComingBackAction>,
    pub focus: ComingBackKey,
}

fn short_name(name: &str) -> &str {
    let head = name.split(':').next().unwrap_or(name).trim();
    if head.is_empty() {
        name
    } else {
        head
    }
}

fn sentence(i: &ComingBackInput) -> String {
    let lang = i.lang;
    let saved = tr_with(lang, "Saved from {}, {} to {}.", &[&i.store_label, &i.start_clock, &i.end_clock]);
    let played = fh_l(lang, i.played_hours);
    let rest = match i.left_hours {
        Some(left) if left >= 0.05 => tr_with(lang, "That's {} in, and about {} left for you.", &[&played, &fh_l(lang, left)]),
        Some(_) => tr_with(lang, "That's {} in, which is the estimate.", &[&played]),
        None => tr_with(lang, "That's {} in.", &[&played]),
    };
    tr_with(lang, "{} {}", &[&saved, &rest])
}

/// The "Welcome back" question after a recorded session (frame 1s), or none when it was too short. The likeliest answer comes
/// first and holds focus: Mark finished when the game is within an hour of its estimate, otherwise keeping it in Up next.
pub fn coming_back_view(i: &ComingBackInput) -> Option<ComingBackView> {
    if i.minutes < MIN_MINUTES {
        return None;
    }
    let short = short_name(&i.name);
    let near = !i.finished && i.left_hours.is_some_and(|l| l <= NEAR_FINISH_HOURS);
    let lang = i.lang;
    let keep = if i.in_queue { (ComingBackKey::Keep, tr(lang, "Keep it in the queue")) } else { (ComingBackKey::Add, tr(lang, "Add to queue")) };
    let finish = (ComingBackKey::Finish, tr(lang, "Mark finished"));
    let swap = (ComingBackKey::Swap, tr_with(lang, "That wasn't {}", &[short]));
    let order = match (near, i.finished) {
        (true, _) => vec![finish, keep, swap],
        (false, true) => vec![keep, swap],
        (false, false) => vec![keep, finish, swap],
    };
    let focus = order[0].0;
    let actions = order.into_iter().map(|(key, label)| ComingBackAction { primary: key == focus, key, label }).collect();
    Some(ComingBackView {
        appid: i.appid.clone(),
        name: i.name.clone(),
        session_id: i.session_id,
        title: tr_with(lang, "{} of {}.", &[&fhm_l(lang, i.minutes / 60.0), short]),
        sentence: sentence(i),
        footer: tr_with(lang, "Today {} · this week {}", &[&fhm_l(lang, i.tonight_hours), &fh_l(lang, i.week_hours)]),
        actions,
        focus,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(minutes: f64, left: Option<f64>) -> ComingBackInput {
        ComingBackInput {
            lang: Lang::English,
            appid: "1145360".into(),
            name: "Hades: Complete".into(),
            session_id: 7,
            store_label: "Steam".into(),
            start_clock: "21:02".into(),
            end_clock: "22:14".into(),
            minutes,
            played_hours: 32.1,
            left_hours: left,
            tonight_hours: minutes / 60.0,
            week_hours: 19.1,
            in_queue: true,
            finished: false,
        }
    }

    fn keys(v: &ComingBackView) -> Vec<ComingBackKey> {
        v.actions.iter().map(|a| a.key).collect()
    }

    #[test]
    fn a_short_session_asks_nothing() {
        assert!(coming_back_view(&input(9.9, Some(27.0))).is_none());
        assert!(coming_back_view(&input(10.0, Some(27.0))).is_some());
    }

    #[test]
    fn keeping_it_is_the_likeliest_answer_far_from_the_estimate() {
        let v = coming_back_view(&input(72.0, Some(27.0))).unwrap();
        assert_eq!(v.focus, ComingBackKey::Keep);
        assert_eq!(keys(&v), [ComingBackKey::Keep, ComingBackKey::Finish, ComingBackKey::Swap]);
        assert_eq!(v.title, "1h 12m of Hades.");
        assert_eq!(v.sentence, "Saved from Steam, 21:02 to 22:14. That's 32.1h in, and about 27h left for you.");
        assert_eq!(v.footer, "Today 1h 12m · this week 19.1h");
        assert_eq!(v.actions.iter().filter(|a| a.primary).count(), 1);
    }

    #[test]
    fn within_an_hour_of_the_estimate_mark_finished_goes_first_and_takes_focus() {
        for left in [1.0, 0.4, 0.0] {
            let v = coming_back_view(&input(40.0, Some(left))).unwrap();
            assert_eq!(v.focus, ComingBackKey::Finish);
            assert_eq!(keys(&v)[0], ComingBackKey::Finish);
            assert!(v.actions[0].primary);
        }
        assert_eq!(coming_back_view(&input(40.0, Some(1.1))).unwrap().focus, ComingBackKey::Keep);
        assert_eq!(coming_back_view(&input(40.0, None)).unwrap().focus, ComingBackKey::Keep);
    }

    #[test]
    fn a_finished_game_is_not_offered_finishing_and_a_game_out_of_the_queue_is_offered_adding() {
        let mut i = input(40.0, Some(0.0));
        i.finished = true;
        i.in_queue = false;
        let v = coming_back_view(&i).unwrap();
        assert_eq!(keys(&v), [ComingBackKey::Add, ComingBackKey::Swap]);
        assert_eq!(v.actions[0].label, "Add to queue");
    }

    #[test]
    fn the_copy_has_no_exclamation_marks_and_says_when_there_is_no_estimate() {
        for left in [Some(27.0), Some(0.0), None] {
            let v = coming_back_view(&input(40.0, left)).unwrap();
            let all = format!("{} {} {} {}", v.title, v.sentence, v.footer, v.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>().join(" "));
            assert!(!all.contains('!'));
        }
        assert_eq!(coming_back_view(&input(40.0, None)).unwrap().sentence, "Saved from Steam, 21:02 to 22:14. That's 32.1h in.");
        assert!(coming_back_view(&input(40.0, Some(0.0))).unwrap().sentence.ends_with("which is the estimate."));
    }

    #[test]
    fn the_swap_label_uses_the_short_name() {
        assert_eq!(coming_back_view(&input(40.0, None)).unwrap().actions[2].label, "That wasn't Hades");
    }

    fn write(name: &str, v: &ComingBackView) {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/coming_back");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string(v).unwrap() + "\n").unwrap();
    }

    #[test]
    fn write_coming_back_scenes() {
        write("far", &coming_back_view(&input(72.0, Some(27.0))).unwrap());
        write("near", &coming_back_view(&input(72.0, Some(0.6))).unwrap());
    }

    #[test]
    fn a_german_reader_gets_the_question_in_german() {
        let v = coming_back_view(&ComingBackInput { lang: Lang::German, ..input(72.0, Some(27.0)) }).unwrap();
        assert!(!v.sentence.contains("Saved from") && v.sentence.contains("32,1"), "{}", v.sentence);
        assert!(!v.footer.contains("this week") && v.actions.iter().all(|a| a.label != "Keep it in the queue" && a.label != "Mark finished"), "{:?}", v.actions);
    }
}
