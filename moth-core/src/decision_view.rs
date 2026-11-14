//! Needs your decision (v22 05): one row per start moment that more than one device recorded. Plain data in,
//! rows and copy out; the caller names the devices and games and applies the choice.

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, TimeZone};
use serde::Serialize;

use crate::events::twins::{owner_of_event, Candidate, Group};
use crate::format::fhm_l;
use crate::i18n::{day_label, tr, tr_with, Lang};

pub const INTRO: &str = "Two devices recorded the same moment. Choose what to keep.";
pub const DONE: &str = "Done. Both devices will get this.";
pub const EMPTY: &str = "Nothing needs your decision.";
const REMOVE_TITLE: &str = "Remove which session?";
const REMOVE_NOTE: &str = "If someone else played on one of these devices, remove their session. It's deleted on every device.";

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DecisionSide {
    pub event_id: String,
    pub device: String,
    pub appid: String,
    pub game: String,
    pub length: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DecisionRow {
    pub key: String,
    pub title: String,
    /// The games to show covers for, one per distinct game.
    pub covers: Vec<String>,
    pub sides: Vec<DecisionSide>,
    pub chip: Option<String>,
    pub suggest_merge: bool,
    pub diff: String,
    pub keeps: Option<String>,
    pub can_merge: bool,
    pub merge_label: String,
    pub keep_label: String,
    /// Only a pair of different games can have one session removed.
    pub remove: Option<RemoveMenu>,
    pub offline: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RemoveMenu {
    pub label: String,
    pub title: String,
    pub note: String,
    /// `(event id, "Balatro · 45m")` per session, with the device name beside it.
    pub options: Vec<RemoveOption>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RemoveOption {
    pub event_id: String,
    pub device: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DecisionsView {
    pub heading: String,
    pub intro: String,
    pub done: String,
    pub empty: String,
    pub rows: Vec<DecisionRow>,
    /// The quiet link that merges every pair that looks identical; only for a long backlog of them.
    pub merge_all: Option<String>,
}

/// Below this many identical pairs the bulk link stays out of the way: the rows are quick to go through.
pub const BULK_FROM: usize = 10;

fn length_text(lang: Lang, minutes: Option<f64>) -> String {
    minutes.map_or_else(|| tr(lang, "no length"), |m| fhm_l(lang, m / 60.0))
}

fn list(lang: Lang, names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => tr_with(lang, "{} and {}", &[&init.join(", "), last]),
    }
}

fn moment<Tz: TimeZone>(lang: Lang, start: &str, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    crate::dateutil::try_parse_dt(start).map_or_else(
        || start.to_string(),
        |t| {
            let t = t.with_timezone(tz);
            tr_with(lang, "{}, {}", &[&day_label(lang, t.date_naive(), t.date_naive().year()), &t.format("%H:%M").to_string()])
        },
    )
}

fn iso(lang: Lang, s: &str) -> String {
    if lang.rtl() {
        format!("\u{2068}{s}\u{2069}")
    } else {
        s.to_string()
    }
}

fn diff_line(lang: Lang, sides: &[DecisionSide], same_game: bool) -> String {
    let names: Vec<String> = sides.iter().map(|s| iso(lang, &s.device)).collect();
    if same_game && sides.iter().all(|s| s.length == sides[0].length) {
        let line = if sides.len() == 2 { "{} both say {}." } else { "{} all say {}." };
        return tr_with(lang, line, &[&list(lang, &names), &iso(lang, &sides[0].length)]);
    }
    let says = sides.iter().map(|s| tr_with(lang, "{} says {}", &[&iso(lang, &s.device), &iso(lang, if same_game { &s.length } else { &s.game })])).reduce(|a, b| tr_with(lang, "{}, {}", &[&a, &b])).unwrap_or_default();
    tr_with(lang, "{}.", &[&says])
}

fn offline_line(lang: Lang, devices: &[String]) -> Option<String> {
    match devices {
        [] => None,
        [one] => Some(tr_with(lang, "{} is offline. It gets your choice next time it syncs.", &[&iso(lang, one)])),
        many => Some(tr_with(lang, "{} are offline. They get your choice next time they sync.", &[&list(lang, &many.iter().map(|d| iso(lang, d)).collect::<Vec<_>>())])),
    }
}

/// The rows for `groups`. `games` maps appid to name, `devices` maps a device id to its display name, and
/// `offline` holds the ids of the devices that are not reachable right now. Times are shown in `tz`.
pub fn rows<Tz: TimeZone>(lang: Lang, groups: &[Group], candidates: &[Candidate], games: &HashMap<String, String>, devices: &HashMap<String, String>, offline: &HashSet<String>, tz: &Tz) -> Vec<DecisionRow>
where
    Tz::Offset: std::fmt::Display,
{
    let by_id: HashMap<&str, &Candidate> = candidates.iter().map(|c| (c.event_id.as_str(), c)).collect();
    groups
        .iter()
        .filter_map(|g| {
            let sides: Vec<DecisionSide> = g
                .members
                .iter()
                .filter_map(|id| {
                    let c = by_id.get(id.as_str())?;
                    let owner = owner_of_event(id);
                    Some(DecisionSide {
                        event_id: id.clone(),
                        device: devices.get(owner).cloned().unwrap_or_else(|| tr(lang, "Another device")),
                        appid: c.appid.clone(),
                        game: games.get(&c.appid).cloned().unwrap_or_else(|| c.appid.clone()),
                        length: length_text(lang, c.minutes),
                    })
                })
                .collect();
            if sides.len() < 2 {
                return None;
            }
            let pair = sides.len() == 2;
            let mut covers: Vec<String> = vec![];
            for s in &sides {
                if !covers.contains(&s.appid) {
                    covers.push(s.appid.clone());
                }
            }
            let when = moment(lang, &by_id[g.members[0].as_str()].start, tz);
            let title = if g.same_game { tr_with(lang, "Session · {} · {}", &[&sides[0].game, &when]) } else { tr_with(lang, "Session · {}", &[&when]) };
            let keeps = if g.same_game {
                let keeper = &sides[0];
                Some(if pair {
                    tr_with(lang, "Merging keeps the {} from {}.", &[&iso(lang, &keeper.length), &iso(lang, &keeper.device)])
                } else if sides.len() == 3 {
                    tr_with(lang, "Merging keeps the {} from {} and drops the other two.", &[&iso(lang, &keeper.length), &iso(lang, &keeper.device)])
                } else {
                    tr_with(lang, "Merging keeps the {} from {} and drops the other {}.", &[&iso(lang, &keeper.length), &iso(lang, &keeper.device), &(sides.len() - 1).to_string()])
                })
            } else {
                Some(tr(lang, "Different games can't be merged."))
            };
            let remove = (pair && !g.same_game).then(|| RemoveMenu {
                label: tr(lang, "Remove one"),
                title: tr(lang, REMOVE_TITLE),
                note: tr(lang, REMOVE_NOTE),
                options: sides.iter().map(|s| RemoveOption { event_id: s.event_id.clone(), device: s.device.clone(), text: tr_with(lang, "{} · {}", &[&s.game, &s.length]) }).collect(),
            });
            let mut gone: Vec<String> = vec![];
            for id in &g.members {
                let owner = owner_of_event(id);
                if offline.contains(owner) {
                    if let Some(n) = devices.get(owner).filter(|n| !gone.contains(n)) {
                        gone.push(n.clone());
                    }
                }
            }
            Some(DecisionRow {
                key: g.members.join("|"),
                title,
                covers,
                diff: diff_line(lang, &sides, g.same_game),
                chip: g.same_game.then(|| tr(lang, if g.suggest_merge { "Suggested: merge" } else { "Suggested: keep both" })),
                suggest_merge: g.suggest_merge && g.same_game,
                keeps,
                can_merge: g.same_game,
                merge_label: tr(lang, if pair { "Merge into one session" } else { "Merge all into one" }),
                keep_label: tr(lang, if pair { "Keep both" } else { "Keep all" }),
                remove,
                offline: offline_line(lang, &gone),
                sides,
            })
        })
        .collect()
}

/// The whole list with its copy; `identical` is the number of pairs that look the same, for the bulk link.
pub fn view(lang: Lang, rows: Vec<DecisionRow>, identical: usize) -> DecisionsView {
    DecisionsView {
        heading: tr(lang, "Needs your decision"),
        intro: tr(lang, INTRO),
        done: tr(lang, DONE),
        empty: tr(lang, EMPTY),
        merge_all: (identical >= BULK_FROM).then(|| crate::events::twins::merge_all_label(lang, identical)).flatten(),
        rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::twins::groups;

    fn c(id: &str, appid: &str, start: &str, minutes: f64) -> Candidate {
        Candidate { event_id: id.into(), appid: appid.into(), start: start.into(), minutes: Some(minutes), place: None }
    }

    fn names() -> (HashMap<String, String>, HashMap<String, String>) {
        let games = [("1", "Hades"), ("2", "Balatro"), ("3", "Hollow Knight: Silksong"), ("4", "Celeste")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let devices = [("a-pc", "Mira's PC"), ("b-ph", "Mira's phone"), ("c-deck", "Steam Deck")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        (games, devices)
    }

    fn build(cs: &[Candidate], offline: &[&str]) -> Vec<DecisionRow> {
        let (games, devices) = names();
        let off = offline.iter().map(|s| s.to_string()).collect();
        rows(Lang::English, &groups(cs, &HashSet::new()), cs, &games, &devices, &off, &chrono::FixedOffset::east_opt(2 * 3600).unwrap())
    }

    #[test]
    fn a_pair_that_differs_in_length_suggests_keeping_both_and_says_what_a_merge_keeps() {
        let at = "2026-10-14T21:02:00+02:00";
        let r = &build(&[c("a-pc:1", "1", at, 80.0), c("b-ph:1", "1", at, 65.0)], &[])[0];
        assert_eq!(r.title, "Session · Hades · 14 Oct, 21:02");
        assert_eq!(r.chip.as_deref(), Some("Suggested: keep both"));
        assert_eq!(r.diff, "Mira's PC says 1h 20m, Mira's phone says 1h 5m.");
        assert_eq!(r.keeps.as_deref(), Some("Merging keeps the 1h 20m from Mira's PC."));
        assert_eq!((r.merge_label.as_str(), r.keep_label.as_str(), r.can_merge, r.remove.is_none()), ("Merge into one session", "Keep both", true, true));
    }

    #[test]
    fn two_that_agree_read_as_one_sentence_and_suggest_a_merge() {
        let at = "2026-10-14T21:02:00+02:00";
        let r = &build(&[c("a-pc:1", "3", at, 134.0), c("c-deck:1", "3", at, 134.0)], &[])[0];
        assert_eq!(r.chip.as_deref(), Some("Suggested: merge"));
        assert_eq!(r.diff, "Mira's PC and Steam Deck both say 2h 14m.");
    }

    #[test]
    fn different_games_cannot_merge_and_offer_remove_one_with_each_session() {
        let at = "2026-10-12T22:10:00+02:00";
        let r = &build(&[c("a-pc:1", "2", at, 45.0), c("c-deck:1", "3", at, 30.0)], &[])[0];
        assert_eq!(r.title, "Session · 12 Oct, 22:10");
        assert_eq!(r.diff, "Mira's PC says Balatro, Steam Deck says Hollow Knight: Silksong.");
        assert_eq!(r.keeps.as_deref(), Some("Different games can't be merged."));
        assert!(!r.can_merge && r.chip.is_none());
        let menu = r.remove.as_ref().unwrap();
        assert_eq!(menu.options[0].text, "Balatro · 45m");
        assert_eq!(menu.options[1].device, "Steam Deck");
        assert_eq!(r.covers, ["2", "3"]);
    }

    #[test]
    fn three_devices_are_one_row_that_names_all_and_keeps_the_first() {
        let at = "2026-10-10T20:00:00+02:00";
        let r = &build(&[c("a-pc:1", "4", at, 48.0), c("b-ph:1", "4", at, 48.0), c("c-deck:1", "4", at, 49.0)], &[]);
        assert_eq!(r.len(), 1);
        let r = &r[0];
        assert_eq!(r.diff, "Mira's PC says 48m, Mira's phone says 48m, Steam Deck says 49m.");
        assert_eq!(r.keeps.as_deref(), Some("Merging keeps the 48m from Mira's PC and drops the other two."));
        assert_eq!((r.merge_label.as_str(), r.keep_label.as_str(), r.remove.is_none()), ("Merge all into one", "Keep all", true));
    }

    #[test]
    fn an_unreachable_device_is_named_under_the_row() {
        let at = "2026-10-14T21:02:00+02:00";
        let r = &build(&[c("a-pc:1", "3", at, 134.0), c("c-deck:1", "3", at, 134.0)], &["c-deck"])[0];
        assert_eq!(r.offline.as_deref(), Some("Steam Deck is offline. It gets your choice next time it syncs."));
    }

    #[test]
    fn the_bulk_link_waits_for_a_long_backlog() {
        assert!(view(Lang::English, vec![], 3).merge_all.is_none());
        assert_eq!(view(Lang::English, vec![], 12).merge_all.as_deref(), Some("Merge all that look identical (12)"));
    }

    #[test]
    fn write_decisions_fixture() {
        let games = [("1145360", "Hades"), ("1030300", "Silksong"), ("2379780", "Balatro"), ("504230", "Celeste"), ("367520", "Hollow Knight")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let devices = [("da", "Mira's PC"), ("db", "Mira's phone"), ("dc", "Steam Deck")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let cs = [
            c("da:4", "1145360", "2026-10-14T21:02:00+02:00", 80.0),
            c("db:9", "1145360", "2026-10-14T21:02:00+02:00", 65.0),
            c("da:7", "1030300", "2026-10-15T21:00:00+02:00", 40.0),
            c("db:12", "1030300", "2026-10-15T21:00:00+02:00", 130.0),
            c("da:8", "2379780", "2026-10-16T19:30:00+02:00", 45.0),
            c("db:13", "504230", "2026-10-16T19:30:00+02:00", 50.0),
            c("da:9", "367520", "2026-10-17T20:00:00+02:00", 60.0),
            c("db:14", "367520", "2026-10-17T20:00:00+02:00", 60.0),
            c("dc:2", "367520", "2026-10-17T20:00:00+02:00", 58.0),
        ];
        let tz = chrono::FixedOffset::east_opt(2 * 3600).unwrap();
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/i18n");
        for code in crate::fixture_library::scene_langs() {
            let lang = Lang::from_code(code).unwrap();
            let v = view(lang, rows(lang, &groups(&cs, &HashSet::new()), &cs, &games, &devices, &HashSet::new(), &tz), 0);
            let dir = root.join(code);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("decisions.json"), serde_json::to_string_pretty(&v).unwrap() + "\n").unwrap();
        }
    }

    #[test]
    fn right_to_left_sentences_isolate_names_and_lengths() {
        let at = "2026-10-14T21:02:00+02:00";
        let (games, devices) = names();
        let cs = [c("a-pc:1", "1", at, 80.0), c("b-ph:1", "1", at, 65.0)];
        let r = &rows(Lang::Arabic, &groups(&cs, &HashSet::new()), &cs, &games, &devices, &HashSet::new(), &chrono::Utc)[0];
        assert!(r.diff.contains("\u{2068}Mira's PC\u{2069}"));
        assert_eq!(r.sides[0].device, "Mira's PC");
        assert!(!build(&cs, &[])[0].diff.contains('\u{2068}'));
    }

    #[test]
    fn the_time_is_shown_where_the_reader_is_not_where_the_writer_was() {
        let at = "2026-10-14T21:02:00+02:00";
        let (games, devices) = names();
        let cs = [c("a-pc:1", "1", at, 80.0), c("b-ph:1", "1", at, 65.0)];
        let utc = rows(Lang::English, &groups(&cs, &HashSet::new()), &cs, &games, &devices, &HashSet::new(), &chrono::Utc);
        assert_eq!(utc[0].title, "Session · Hades · 14 Oct, 19:02");
    }
}
