//! Remote Play as a device (Phase 15a): streaming your own console to this computer through a
//! streaming app is play on that console. Moth sees the streaming app run, records the time on the
//! console's device, and asks at the end which game it was (Nenad, 2026-10-16), unless the game was
//! picked on its card first. Pure: the caller lists running programs and keeps the state.
//!
//! Apps: PS Remote Play is Sony's own (`RemotePlay.exe` on Windows, `RemotePlay` in the macOS app).
//! chiaki-ng (PlayStation; Flatpak `io.github.streetpea.Chiaki4deck`, binary `chiaki`) and Greenlight
//! (Xbox; Flatpak `io.github.unknownskl.greenlight`) are community-made, so they carry the
//! "Unofficial · Experimental" tag. The Xbox app's own console streaming runs inside the same app as
//! PC games and the store, so it can't be told apart and isn't detected.

use chrono::{DateTime, Utc};
use serde::Serialize;
use crate::i18n::{tr, tr_with, Lang};


/// The tag every unofficial route carries (Phase 15, binding).
pub const UNOFFICIAL_TAG: &str = "Unofficial · Experimental";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Console {
    Ps5,
    Xbox,
}

impl Console {
    pub fn name(self) -> &'static str {
        match self {
            Console::Ps5 => "PS5",
            Console::Xbox => "Xbox",
        }
    }

    /// The device sessions count on (the names manual logging already uses).
    pub fn device(self) -> &'static str {
        match self {
            Console::Ps5 => "PS5",
            Console::Xbox => "Xbox Series X",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Streamer {
    PsRemotePlay,
    ChiakiNg,
    Greenlight,
}

impl Streamer {
    pub const ALL: [Streamer; 3] = [Streamer::PsRemotePlay, Streamer::ChiakiNg, Streamer::Greenlight];

    pub fn id(self) -> &'static str {
        match self {
            Streamer::PsRemotePlay => "ps_remote_play",
            Streamer::ChiakiNg => "chiaki_ng",
            Streamer::Greenlight => "greenlight",
        }
    }

    pub fn from_id(id: &str) -> Option<Streamer> {
        Streamer::ALL.into_iter().find(|s| s.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Streamer::PsRemotePlay => "PS Remote Play",
            Streamer::ChiakiNg => "chiaki-ng",
            Streamer::Greenlight => "Greenlight",
        }
    }

    pub fn console(self) -> Console {
        match self {
            Streamer::PsRemotePlay | Streamer::ChiakiNg => Console::Ps5,
            Streamer::Greenlight => Console::Xbox,
        }
    }

    /// Made by the console's maker.
    pub fn official(self) -> bool {
        self == Streamer::PsRemotePlay
    }

    pub fn tag(self, lang: Lang) -> Option<String> {
        (!self.official()).then(|| tr(lang, "Unofficial · Experimental"))
    }

    /// Lower-case process names it runs as.
    pub fn process_names(self) -> &'static [&'static str] {
        match self {
            Streamer::PsRemotePlay => &["remoteplay.exe", "remoteplay"],
            Streamer::ChiakiNg => &["chiaki", "chiaki-ng", "chiaki.exe", "chiaki-ng.exe"],
            Streamer::Greenlight => &["greenlight", "greenlight.exe"],
        }
    }

    /// Program names on PATH.
    pub fn programs(self) -> &'static [&'static str] {
        match self {
            Streamer::PsRemotePlay => &[],
            Streamer::ChiakiNg => &["chiaki-ng", "chiaki"],
            Streamer::Greenlight => &["greenlight"],
        }
    }

    pub fn flatpak(self) -> Option<&'static str> {
        match self {
            Streamer::PsRemotePlay => None,
            Streamer::ChiakiNg => Some("io.github.streetpea.Chiaki4deck"),
            Streamer::Greenlight => Some("io.github.unknownskl.greenlight"),
        }
    }

    /// Where its installer puts it (Windows, macOS).
    pub fn install_paths(self) -> &'static [&'static str] {
        match self {
            Streamer::PsRemotePlay => &[r"C:\Program Files (x86)\Sony\PS Remote Play\RemotePlay.exe", "/Applications/PS Remote Play.app"],
            Streamer::ChiakiNg => &["/Applications/chiaki-ng.app"],
            Streamer::Greenlight => &["/Applications/Greenlight.app"],
        }
    }
}

/// The streaming apps running now, from the running programs' lower-case names.
pub fn running(process_names: &[String]) -> Vec<Streamer> {
    Streamer::ALL.into_iter().filter(|s| process_names.iter().any(|n| s.process_names().contains(&n.as_str()))).collect()
}

/// A game picked on its card before streaming ("Play on PS5 (Remote Play)").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub appid: String,
    pub at: DateTime<Utc>,
}

/// A pick counts for a stream that starts within this long of it.
pub const PICK_VALID_SECS: i64 = 10 * 60;

/// A stream shorter than this isn't kept: opening the app to check on a download isn't play.
pub const MIN_STREAM_SECS: i64 = 120;

/// The watcher polls this often; a stream that ends is dated at most this long after the last poll that saw it.
pub const POLL_SECS: i64 = 10;

/// Longer than this between two polls that saw the app (the computer slept, or Moth was closed) and
/// nothing is known about the time in between: the stream ended at the last poll that saw it.
pub const STREAM_GAP_SECS: i64 = 120;

/// A stream longer than this is asked about, never saved on its own: an app left open overnight is
/// not ten hours of play.
pub const MAX_STREAM_SECS: i64 = 10 * 3600;

/// A stream in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    pub start: DateTime<Utc>,
    pub appid: Option<String>,
    /// The last poll that saw the app running.
    pub last_seen: DateTime<Utc>,
}

/// A stream that ended long enough to keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// `None` when none was picked, or when the end is uncertain: it is then asked about.
    pub appid: Option<String>,
    /// The end was inferred (a gap with no polls, or an implausibly long stream), not seen.
    pub uncertain: bool,
}

impl Finished {
    pub fn minutes(&self) -> f64 {
        (self.end - self.start).num_seconds() as f64 / 60.0
    }
}

fn finish(o: Open, end: DateTime<Utc>, uncertain: bool) -> Option<Finished> {
    let end = end.max(o.start);
    let uncertain = uncertain || (end - o.start).num_seconds() > MAX_STREAM_SECS;
    ((end - o.start).num_seconds() >= MIN_STREAM_SECS).then_some(Finished { start: o.start, end, appid: if uncertain { None } else { o.appid }, uncertain })
}

fn begin(now: DateTime<Utc>, pick: Option<&Pick>) -> Open {
    let appid = pick.filter(|p| (now - p.at).num_seconds().abs() <= PICK_VALID_SECS).map(|p| p.appid.clone());
    Open { start: now, appid, last_seen: now }
}

/// One poll for one streaming app: it starts, keeps going, or ends. A stream shorter than
/// `MIN_STREAM_SECS` is dropped. A stream ends where it was last seen, not where it was noticed gone:
/// after a gap longer than `STREAM_GAP_SECS` between polls it ended at the last poll that saw it (a
/// still-running app then starts a fresh stream), and such an end is `uncertain`.
pub fn step(open: Option<Open>, running: bool, now: DateTime<Utc>, pick: Option<&Pick>) -> (Option<Open>, Option<Finished>) {
    match (open, running) {
        (None, true) => (Some(begin(now, pick)), None),
        (Some(o), true) => {
            if (now - o.last_seen).num_seconds() > STREAM_GAP_SECS {
                let last_seen = o.last_seen;
                return (Some(begin(now, pick)), finish(o, last_seen, true));
            }
            if let Some(p) = pick.filter(|p| p.at > o.start && p.at <= now && o.appid.as_deref() != Some(p.appid.as_str())) {
                let end = p.at;
                return (Some(begin(now, pick)), finish(o, end, false));
            }
            (Some(Open { last_seen: now, ..o }), None)
        }
        (Some(o), false) => {
            let gap = (now - o.last_seen).num_seconds();
            let end = now.min(o.last_seen + chrono::Duration::seconds(POLL_SECS));
            (None, finish(o, end, gap > STREAM_GAP_SECS))
        }
        (None, false) => (None, None),
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StreamGame {
    pub appid: String,
    pub name: String,
}

/// "What did you play on PS5?" for one ended stream.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RemotePlayQuestion {
    #[cfg_attr(any(test, feature = "ts"), ts(type = "number"))]
    pub id: i64,
    pub title: String,
    /// "1h 12m through PS Remote Play, 20:05–21:17."
    pub sub: String,
    pub tag: Option<String>,
    /// Games played on this console lately, first.
    pub recent: Vec<StreamGame>,
    /// Other games played lately, for "Another game…".
    pub others: Vec<StreamGame>,
    pub other_label: String,
    pub save_label: String,
    pub later_label: String,
    pub discard_label: String,
}

fn duration(lang: Lang, minutes: f64) -> String {
    let m = minutes.round().max(1.0) as i64;
    match (m / 60, m % 60) {
        (0, m) => tr_with(lang, "{}m", &[&m.to_string()]),
        (h, 0) => tr_with(lang, "{}h", &[&h.to_string()]),
        (h, m) => tr_with(lang, "{}h {}m", &[&h.to_string(), &m.to_string()]),
    }
}

/// The question; `when` is the caller's local "20:05–21:17".
pub fn question(lang: Lang, id: i64, streamer: Streamer, minutes: f64, when: &str, recent: Vec<StreamGame>, others: Vec<StreamGame>) -> RemotePlayQuestion {
    let others = others.into_iter().filter(|o| !recent.iter().any(|r| r.appid == o.appid)).collect();
    RemotePlayQuestion {
        id,
        title: tr_with(lang, "What did you play on {}?", &[streamer.console().name()]),
        sub: tr_with(lang, "{} through {}, {}.", &[&duration(lang, minutes), streamer.name(), when]),
        tag: streamer.tag(lang),
        recent,
        others,
        other_label: tr(lang, "Another game…"),
        save_label: tr(lang, "Save"),
        later_label: tr(lang, "Ask me later"),
        discard_label: tr(lang, "Not a game"),
    }
}

pub fn saved_toast(lang: Lang, name: &str, console: Console, minutes: f64) -> String {
    tr_with(lang, "Saved {} of {} on {}.", &[&duration(lang, minutes), name, console.name()])
}

/// "Play on PS5 (Remote Play)" on a game's card.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RemotePlayButton {
    pub streamer: Streamer,
    pub label: String,
    pub tag: Option<String>,
}

pub fn button(lang: Lang, streamer: Streamer) -> RemotePlayButton {
    RemotePlayButton { streamer, label: tr_with(lang, "Play on {} ({})", &[streamer.console().name(), streamer.name()]), tag: streamer.tag(lang) }
}

pub fn started_toast(lang: Lang, streamer: Streamer, name: &str, detecting: bool) -> String {
    if detecting {
        tr_with(lang, "Starting {}. Moth records play on {} as {} until you close it.", &[streamer.name(), streamer.console().name(), name])
    } else {
        tr_with(lang, "Starting {}. Game detection is off, so Moth records nothing for {}.", &[streamer.name(), name])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_saved_toast_keeps_its_slots_in_a_language_with_another_word_order() {
        assert_eq!(saved_toast(Lang::Korean, "Hades", Console::Ps5, 75.0), "PS5에서 Hades 플레이 1시간 15분을 저장했어요.");
        assert_eq!(saved_toast(Lang::Japanese, "Hades", Console::Ps5, 75.0), "PS5 での Hades の 1時間15分 を保存しました。");
    }

    #[test]
    fn the_start_toast_says_plainly_that_nothing_is_recorded_while_detection_is_off() {
        let on = started_toast(Lang::English, Streamer::ALL[0], "Elden Ring", true);
        let off = started_toast(Lang::English, Streamer::ALL[0], "Elden Ring", false);
        assert!(on.contains("records play on") && !off.contains("records play on") && off.contains("records nothing"));
    }

    fn t(min: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 10, 16, 20, 0, 0).unwrap() + chrono::Duration::minutes(min)
    }

    #[test]
    fn the_streaming_apps_are_found_by_their_program_names() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(running(&names(&["remoteplay.exe", "explorer.exe"])), [Streamer::PsRemotePlay]);
        assert_eq!(running(&names(&["chiaki", "greenlight"])), [Streamer::ChiakiNg, Streamer::Greenlight]);
        assert!(running(&names(&["xboxpcapp.exe"])).is_empty(), "the Xbox app isn't a stream by itself");
        assert_eq!(Streamer::Greenlight.console().device(), "Xbox Series X");
    }

    #[test]
    fn a_stream_starts_ends_and_carries_a_recent_pick() {
        let pick = Pick { appid: "ps:elden-ring".into(), at: t(-2) };
        let (open, done) = step(None, true, t(0), Some(&pick));
        assert_eq!((open.as_ref().unwrap().appid.as_deref(), done), (Some("ps:elden-ring"), None));
        let open = polls(10, 72 * 60 - 10, open);
        let (open, done) = step(open, false, t(72), None);
        assert!(open.is_none());
        let done = done.unwrap();
        assert_eq!((done.minutes(), done.appid.as_deref(), done.uncertain), (72.0, Some("ps:elden-ring"), false));
        let stale = Pick { appid: "x".into(), at: t(-60) };
        assert_eq!(step(None, true, t(0), Some(&stale)).0.unwrap().appid, None, "an old pick doesn't count");
        let (open, _) = step(None, true, t(0), None);
        assert_eq!(step(open, false, t(1), None).1, None, "too short to keep");
    }

    #[test]
    fn a_pick_made_during_an_open_stream_for_another_game_splits_the_stream_there() {
        let first = Pick { appid: "ps:a".into(), at: t(-1) };
        let (open, _) = step(None, true, t(0), Some(&first));
        let open = polls(10, 40 * 60, open);
        let pick = Pick { appid: "ps:b".into(), at: t(40) };
        let (open, done) = step(open, true, t(41), Some(&pick));
        let done = done.unwrap();
        assert_eq!((done.appid.as_deref(), done.minutes()), (Some("ps:a"), 40.0));
        assert_eq!(open.unwrap().appid.as_deref(), Some("ps:b"));
        let same = Pick { appid: "ps:b".into(), at: t(45) };
        let (open, _) = step(Some(Open { start: t(41), appid: Some("ps:b".into()), last_seen: t(44) }), true, t(46), Some(&same));
        assert_eq!(open.unwrap().start, t(41), "a pick for the game already on keeps the stream");
    }

    fn polls(from: i64, to: i64, mut open: Option<Open>) -> Option<Open> {
        let mut at = t(0) + chrono::Duration::seconds(from);
        while at <= t(0) + chrono::Duration::seconds(to) {
            open = step(open, true, at, None).0;
            at += chrono::Duration::seconds(POLL_SECS);
        }
        open
    }

    #[test]
    fn a_stream_ends_where_it_was_last_seen_and_a_normal_end_is_certain() {
        let open = polls(0, 3600, None);
        let (_, done) = step(open, false, t(0) + chrono::Duration::seconds(3610), None);
        let done = done.unwrap();
        assert_eq!((done.end, done.uncertain), (t(60) + chrono::Duration::seconds(10), false));
    }

    #[test]
    fn quitting_moth_during_a_stream_and_starting_it_next_morning_ends_it_at_the_last_poll_and_asks() {
        let pick = Pick { appid: "ps:elden-ring".into(), at: t(-1) };
        let open = step(None, true, t(0), Some(&pick)).0;
        let open = polls(0, 3600, open);
        let (next, done) = step(open, false, t(13 * 60), None);
        let done = done.unwrap();
        assert!(next.is_none());
        assert_eq!((done.end, done.uncertain, done.appid), (t(60) + chrono::Duration::seconds(10), true, None), "a 13-hour session is never saved");
    }

    #[test]
    fn a_pc_that_slept_with_the_app_open_ends_the_stream_before_the_sleep_and_starts_a_new_one() {
        let open = polls(0, 3600, None);
        let (next, done) = step(open, true, t(14 * 60), None);
        let done = done.unwrap();
        assert_eq!((done.end, done.uncertain), (t(60), true));
        assert_eq!(next.unwrap().start, t(14 * 60));
        let short = polls(0, 60, None);
        assert!(step(short, true, t(14 * 60), None).1.is_none(), "too short to keep");
    }

    #[test]
    fn a_short_pause_in_polling_is_not_a_sleep() {
        let open = polls(0, 600, None);
        let (next, done) = step(open, true, t(0) + chrono::Duration::seconds(600 + STREAM_GAP_SECS), None);
        assert!(done.is_none());
        assert_eq!(next.unwrap().start, t(0));
    }

    #[test]
    fn a_very_long_unbroken_stream_is_asked_about_not_saved_on_its_pick() {
        let pick = Pick { appid: "ps:elden-ring".into(), at: t(0) };
        let mut open = step(None, true, t(0), Some(&pick)).0.unwrap();
        open.last_seen = t(11 * 60);
        let (_, done) = step(Some(open), false, t(11 * 60) + chrono::Duration::seconds(5), None);
        let done = done.unwrap();
        assert_eq!((done.uncertain, done.appid.is_none()), (true, true));
    }

    #[test]
    fn the_question_names_the_console_and_tags_unofficial_apps() {
        let recent = vec![StreamGame { appid: "a".into(), name: "Elden Ring".into() }];
        let others = vec![StreamGame { appid: "a".into(), name: "Elden Ring".into() }, StreamGame { appid: "b".into(), name: "Hades".into() }];
        let q = question(Lang::English, 7, Streamer::ChiakiNg, 72.0, "20:05–21:17", recent, others);
        assert_eq!(q.title, "What did you play on PS5?");
        assert_eq!(q.sub, "1h 12m through chiaki-ng, 20:05–21:17.");
        assert_eq!(q.tag.as_deref(), Some(UNOFFICIAL_TAG));
        assert_eq!(q.others.len(), 1, "a recent game isn't listed twice");
        assert!(question(Lang::English, 1, Streamer::PsRemotePlay, 5.0, "x", vec![], vec![]).tag.is_none());
        assert_eq!(button(Lang::English, Streamer::PsRemotePlay).label, "Play on PS5 (PS Remote Play)");
    }
}
