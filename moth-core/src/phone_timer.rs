//! What the phone shows while a Moth timer runs: one ongoing line, and one "Still playing?" question
//! after three hours. Plain data in, plain data out; the notification calls live in `src-tauri`.

use crate::i18n::{tr, tr_with, Lang};

pub const ONGOING_ID: i32 = 7101;
pub const QUESTION_ID: i32 = 7102;

/// Played time after which the timer asks whether it was left running.
pub const STILL_PLAYING_SECS: f64 = 3.0 * 3600.0;

/// Whose clock the line shows. A game a paired device records has its own lines (`playing_elsewhere`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A timer started on this phone.
    Timer,
    /// A game this device detected or launched.
    Own,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunningTimer<'a> {
    pub kind: Kind,
    pub session_id: &'a str,
    pub name: &'a str,
    pub played_secs: f64,
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shown {
    /// The ongoing line, `(title, body)`; `None` clears it.
    pub ongoing: Option<(String, String)>,
    /// The question, `(title, body)`, at most once per session.
    pub still_playing: Option<(String, String)>,
}

fn clock(secs: f64) -> String {
    let minutes = (secs.max(0.0) / 60.0) as u64;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// `asked` is the session the question was last sent for.
pub fn decide(lang: Lang, timer: Option<&RunningTimer>, asked: Option<&str>) -> Shown {
    let Some(t) = timer else { return Shown::default() };
    let played = clock(t.played_secs);
    let ongoing = Some(match (t.kind, t.paused) {
        (Kind::Timer, false) => (tr_with(lang, "{} (playing)", &[&t.name]), tr_with(lang, "{} so far. Open Moth to stop the timer.", &[&played])),
        (Kind::Timer, true) => (tr_with(lang, "{} (paused)", &[&t.name]), tr_with(lang, "{} so far. Open Moth to stop the timer.", &[&played])),
        (Kind::Own, false) => (tr_with(lang, "Moth is recording {} (playing)", &[&t.name]), tr_with(lang, "{} so far.", &[&played])),
        (Kind::Own, true) => (tr_with(lang, "Moth is recording {} (paused)", &[&t.name]), tr_with(lang, "{} so far.", &[&played])),
    });
    let due = t.kind == Kind::Timer && !t.paused && t.played_secs >= STILL_PLAYING_SECS && asked != Some(t.session_id);
    let still_playing = due.then(|| (tr(lang, "Still playing?"), tr_with(lang, "The {} timer has run {}. Stop it if you finished, or leave it if you are still at it.", &[&t.name, &played])));
    Shown { ongoing, still_playing }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remove {
    Nothing,
    Question,
    Both,
}

impl Remove {
    /// Notification ids to cancel; empty for `Nothing`, which must never reach the plugin (an empty list cancels everything).
    pub fn ids(self) -> Vec<i32> {
        match self {
            Remove::Nothing => vec![],
            Remove::Question => vec![QUESTION_ID],
            Remove::Both => vec![ONGOING_ID, QUESTION_ID],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Memory {
    pub on_screen: bool,
    pub asked: Option<String>,
}

impl Memory {
    /// A fresh process cannot know what an earlier one left on screen, so assume both notifications may be there.
    pub fn at_start() -> Self {
        Memory { on_screen: true, asked: Some(String::new()) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub ongoing: Option<(String, String)>,
    pub remove: Remove,
    pub question: Option<(String, String)>,
}

/// One tick as pure data: what to show and remove for the memory, the decision and the running session.
pub fn step(mem: &Memory, shown: &Shown, session: Option<&str>) -> Plan {
    let remove = if shown.ongoing.is_none() && mem.on_screen {
        Remove::Both
    } else if mem.asked.is_some() && mem.asked.as_deref() != session {
        Remove::Question
    } else {
        Remove::Nothing
    };
    Plan { ongoing: shown.ongoing.clone(), remove, question: shown.still_playing.clone() }
}

/// Memory after the removal ran: only a successful removal clears it.
pub fn removed(mem: &mut Memory, remove: Remove, ok: bool) {
    if !ok {
        return;
    }
    match remove {
        Remove::Nothing => {}
        Remove::Question => mem.asked = None,
        Remove::Both => *mem = Memory::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timer(played_secs: f64, paused: bool) -> RunningTimer<'static> {
        RunningTimer { kind: Kind::Timer, session_id: "s1", name: "Celeste", played_secs, paused }
    }

    #[test]
    fn no_timer_shows_nothing() {
        assert_eq!(decide(Lang::English, None, None), Shown::default());
    }

    #[test]
    fn a_running_timer_shows_its_clock_and_no_question_before_three_hours() {
        let shown = decide(Lang::English, Some(&timer(4500.0, false)), None);
        assert_eq!(shown.ongoing, Some(("Celeste (playing)".into(), "1:15 so far. Open Moth to stop the timer.".into())));
        assert_eq!(shown.still_playing, None);
    }

    #[test]
    fn the_question_comes_once_per_session_and_not_while_paused() {
        let long = timer(STILL_PLAYING_SECS + 60.0, false);
        assert!(decide(Lang::English, Some(&long), None).still_playing.is_some());
        assert_eq!(decide(Lang::English, Some(&long), Some("s1")).still_playing, None);
        assert!(decide(Lang::English, Some(&long), Some("older")).still_playing.is_some());
        assert_eq!(decide(Lang::English, Some(&timer(STILL_PLAYING_SECS + 60.0, true)), None).still_playing, None);
    }

    #[test]
    fn a_detected_game_gets_a_line_but_never_the_question() {
        let own = RunningTimer { kind: Kind::Own, ..timer(STILL_PLAYING_SECS + 60.0, false) };
        let shown = decide(Lang::English, Some(&own), None);
        assert_eq!(shown.ongoing, Some(("Moth is recording Celeste (playing)".into(), "3:01 so far.".into())));
        assert_eq!(shown.still_playing, None);
    }

    fn running() -> Shown {
        Shown { ongoing: Some(("t".into(), "b".into())), still_playing: None }
    }

    #[test]
    fn first_tick_without_a_timer_cancels_both_once() {
        let mut mem = Memory { on_screen: true, asked: None };
        let plan = step(&mem, &Shown::default(), None);
        assert_eq!(plan.remove, Remove::Both);
        removed(&mut mem, plan.remove, true);
        assert_eq!(step(&mem, &Shown::default(), None).remove, Remove::Nothing);
    }

    #[test]
    fn a_failed_removal_keeps_the_memory_so_the_next_tick_retries() {
        let mut mem = Memory { on_screen: true, asked: Some("a".into()) };
        let plan = step(&mem, &Shown::default(), None);
        removed(&mut mem, plan.remove, false);
        assert_eq!(mem, Memory { on_screen: true, asked: Some("a".into()) });
        assert_eq!(step(&mem, &Shown::default(), None).remove, Remove::Both);
        removed(&mut mem, plan.remove, true);
        assert_eq!(mem, Memory::default());
    }

    #[test]
    fn a_different_session_removes_the_old_question_and_clears_asked() {
        let mut mem = Memory { on_screen: true, asked: Some("old".into()) };
        let plan = step(&mem, &running(), Some("new"));
        assert_eq!(plan.remove, Remove::Question);
        removed(&mut mem, plan.remove, false);
        assert_eq!(mem.asked.as_deref(), Some("old"));
        removed(&mut mem, plan.remove, true);
        assert_eq!(mem, Memory { on_screen: true, asked: None });
    }

    #[test]
    fn the_same_session_keeps_its_question() {
        let mem = Memory { on_screen: true, asked: Some("s".into()) };
        assert_eq!(step(&mem, &running(), Some("s")).remove, Remove::Nothing);
        assert_eq!(step(&Memory::default(), &running(), Some("s")).remove, Remove::Nothing);
    }

    #[test]
    fn the_plan_carries_what_to_show() {
        let shown = Shown { ongoing: Some(("a".into(), "b".into())), still_playing: Some(("q".into(), "r".into())) };
        let plan = step(&Memory::default(), &shown, Some("s"));
        assert_eq!((plan.ongoing, plan.question), (shown.ongoing, shown.still_playing));
    }

    #[test]
    fn at_start_removes_a_stale_question_once_and_the_ongoing_line_when_idle() {
        let mut mem = Memory::at_start();
        assert_eq!(step(&mem, &running(), Some("s")).remove, Remove::Question);
        removed(&mut mem, Remove::Question, true);
        assert_eq!(step(&mem, &running(), Some("s")).remove, Remove::Nothing);
        assert_eq!(step(&Memory::at_start(), &Shown::default(), None).remove, Remove::Both);
    }

    #[test]
    fn nothing_yields_no_ids_so_the_plugin_never_cancels_everything() {
        assert!(Remove::Nothing.ids().is_empty());
        assert_eq!(Remove::Question.ids(), vec![QUESTION_ID]);
        assert_eq!(Remove::Both.ids(), vec![ONGOING_ID, QUESTION_ID]);
    }

}
