use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use super::sessions::owner_of;

const MAX_GROUP: usize = 6;
const SAME_LENGTH_WITHIN_MINUTES: f64 = 1.0;

/// What the pair detection reads of one session row.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub event_id: String,
    pub appid: String,
    pub start: String,
    pub minutes: Option<f64>,
    pub place: Option<String>,
}

/// Two sessions from different devices that start at the same moment and that nobody has decided on yet.
/// `first` sorts before `second`; merging keeps `first`, so two devices merging the same pair agree.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Twins {
    pub first: String,
    pub second: String,
    pub suggest_merge: bool,
    pub same_game: bool,
}

/// The key a decision about a pair is stored under, the same whichever order the two ids come in.
pub fn pair_key(a: &str, b: &str) -> String {
    let (low, high) = if a <= b { (a, b) } else { (b, a) };
    format!("twins:{low}|{high}")
}

/// The device that wrote a session, with a pre-log stream mapped back to its device.
pub fn owner_of_event(event_id: &str) -> &str {
    owner_of(event_id.rsplit_once(':').map_or(event_id, |(device, _)| device))
}

fn instant(start: &str) -> String {
    crate::dateutil::try_parse_dt(start).map_or_else(|| start.to_string(), |t| t.timestamp().to_string())
}

fn alike(a: &Candidate, b: &Candidate) -> bool {
    let same_length = match (a.minutes, b.minutes) {
        (Some(x), Some(y)) => (x - y).abs() <= SAME_LENGTH_WITHIN_MINUTES,
        _ => false,
    };
    a.appid == b.appid && a.place == b.place && same_length
}

/// The pairs of sessions that start at the same instant on different devices, minus the ones in `decided`
/// (keys from `pair_key`). A merge is suggested only when game, place and length agree; otherwise they are
/// two different sessions and the suggestion is to keep both.
pub fn find(sessions: &[Candidate], decided: &HashSet<String>) -> Vec<Twins> {
    let mut by_start: BTreeMap<String, Vec<&Candidate>> = BTreeMap::new();
    for s in sessions {
        by_start.entry(instant(&s.start)).or_default().push(s);
    }
    let mut out = Vec::new();
    for group in by_start.values_mut().filter(|g| g.len() > 1) {
        group.sort_by(|a, b| a.event_id.cmp(&b.event_id));
        group.truncate(MAX_GROUP);
        for (i, a) in group.iter().enumerate() {
            for b in &group[i + 1..] {
                if owner_of_event(&a.event_id) == owner_of_event(&b.event_id) || decided.contains(&pair_key(&a.event_id, &b.event_id)) {
                    continue;
                }
                out.push(Twins { first: a.event_id.clone(), second: b.event_id.clone(), suggest_merge: alike(a, b), same_game: a.appid == b.appid });
            }
        }
    }
    out
}

/// Everything that starts at one moment on different devices and still waits for a choice. Two devices make a
/// pair; three or more make one group, so the person chooses once for the whole moment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    pub start: String,
    /// Event ids, sorted; a merge keeps the first.
    pub members: Vec<String>,
    pub suggest_merge: bool,
    pub same_game: bool,
}

/// The undecided pairs of `find`, joined into one group per start instant, newest start first.
pub fn groups(sessions: &[Candidate], decided: &HashSet<String>) -> Vec<Group> {
    let by_id: BTreeMap<&str, &Candidate> = sessions.iter().map(|c| (c.event_id.as_str(), c)).collect();
    let mut by_start: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for pair in find(sessions, decided) {
        let Some(first) = by_id.get(pair.first.as_str()) else { continue };
        let entry = by_start.entry(instant(&first.start)).or_insert_with(|| (first.start.clone(), vec![]));
        for id in [pair.first, pair.second] {
            if !entry.1.contains(&id) {
                entry.1.push(id);
            }
        }
    }
    let mut out: Vec<(i64, Group)> = by_start
        .into_iter()
        .filter_map(|(key, (start, mut members))| {
            members.sort();
            let rows: Vec<&Candidate> = members.iter().filter_map(|id| by_id.get(id.as_str()).copied()).collect();
            let head = rows.first()?;
            let suggest_merge = rows.iter().all(|c| alike(head, c));
            let same_game = rows.iter().all(|c| c.appid == head.appid);
            Some((key.parse().unwrap_or(0), Group { start, members, suggest_merge, same_game }))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.members.cmp(&b.1.members)));
    out.into_iter().map(|(_, g)| g).collect()
}

/// The pair keys inside a group, so one choice about the group is stored as a decision on every pair in it.
pub fn group_keys(members: &[String]) -> Vec<String> {
    let mut keys = vec![];
    for (i, a) in members.iter().enumerate() {
        for b in &members[i + 1..] {
            keys.push(pair_key(a, b));
        }
    }
    keys
}

fn length_text(lang: crate::i18n::Lang, minutes: Option<f64>) -> String {
    minutes.map_or_else(|| crate::i18n::tr(lang, "no length"), |m| crate::i18n::tr_with(lang, "{} min", &[&(m.round() as i64).to_string()]))
}

/// Which of the two sessions a merge keeps, in words: the first one (the one that sorts before), named by
/// its device and length. A pair of different games cannot be merged, so it has no such line.
pub fn keeps_line(lang: crate::i18n::Lang, same_game: bool, device: Option<&str>, minutes: Option<f64>) -> Option<String> {
    use crate::i18n::{tr, tr_with};
    same_game.then(|| {
        let kept = minutes.map_or_else(|| tr(lang, "the session"), |_| tr_with(lang, "the {}", &[&length_text(lang, minutes)]));
        let from = device.map_or_else(|| tr(lang, "the other device"), str::to_string);
        tr_with(lang, "Merging keeps {} from {}.", &[&kept, &from])
    })
}

/// The label of the button that merges every pair that looks identical; `None` when there are none.
pub fn merge_all_label(lang: crate::i18n::Lang, identical: usize) -> Option<String> {
    (identical > 0).then(|| crate::i18n::tr_with(lang, "Merge all that look identical ({})", &[&identical.to_string()]))
}

/// What the person is told after the bulk merge.
pub fn merged_all_sentence(lang: crate::i18n::Lang, merged: usize) -> String {
    match merged {
        0 => crate::i18n::tr(lang, "Nothing was merged."),
        1 => crate::i18n::tr(lang, "Merged 1 pair into one session."),
        n => crate::i18n::tr_with(lang, "Merged {} pairs into single sessions.", &[&n.to_string()]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str, appid: &str, start: &str, minutes: f64, place: Option<&str>) -> Candidate {
        Candidate { event_id: id.into(), appid: appid.into(), start: start.into(), minutes: Some(minutes), place: place.map(str::to_string) }
    }

    #[test]
    fn equal_starts_on_different_devices_are_a_pair_and_the_same_device_is_not() {
        let rows = [s("da:1", "730", "2026-10-01T20:00:00+02:00", 60.0, None), s("db:1", "730", "2026-10-01T20:00:00+02:00", 60.0, None), s("da:2", "5", "2026-10-01T20:00:00+02:00", 5.0, None)];
        let pairs = find(&rows, &HashSet::new());
        let ids: Vec<(&str, &str)> = pairs.iter().map(|p| (p.first.as_str(), p.second.as_str())).collect();
        assert_eq!(ids, [("da:1", "db:1"), ("da:2", "db:1")]);
    }

    #[test]
    fn the_same_instant_written_with_two_offsets_is_one_start() {
        let rows = [s("da:1", "730", "2026-10-01T20:00:00+02:00", 60.0, None), s("db:1", "730", "2026-10-01T18:00:00+00:00", 60.0, None)];
        assert_eq!(find(&rows, &HashSet::new()).len(), 1);
    }

    #[test]
    fn a_pre_log_stream_belongs_to_its_device() {
        let rows = [s("origin-da:3", "730", "2026-10-01T20:00:00+02:00", 60.0, None), s("da:9", "730", "2026-10-01T20:00:00+02:00", 60.0, None)];
        assert!(find(&rows, &HashSet::new()).is_empty());
    }

    #[test]
    fn merge_is_suggested_only_when_game_place_and_length_agree() {
        let at = "2026-10-01T20:00:00+02:00";
        let twin = |b: Candidate| find(&[s("da:1", "730", at, 60.0, Some("Deck")), b], &HashSet::new())[0].suggest_merge;
        assert!(twin(s("db:1", "730", at, 60.5, Some("Deck"))));
        assert!(!twin(s("db:1", "730", at, 75.0, Some("Deck"))));
        assert!(!twin(s("db:1", "730", at, 60.0, None)));
        assert!(!twin(s("db:1", "440", at, 60.0, Some("Deck"))));
    }

    #[test]
    fn a_decided_pair_is_not_offered_again_in_either_order() {
        let at = "2026-10-01T20:00:00+02:00";
        let rows = [s("da:1", "730", at, 60.0, None), s("db:1", "730", at, 60.0, None)];
        let decided: HashSet<String> = [pair_key("db:1", "da:1")].into();
        assert!(find(&rows, &decided).is_empty());
        assert_eq!(pair_key("da:1", "db:1"), pair_key("db:1", "da:1"));
    }

    #[test]
    fn a_crowd_at_one_instant_is_capped() {
        let at = "2026-10-01T20:00:00+02:00";
        let rows: Vec<Candidate> = (0..20).map(|n| s(&format!("d{n:02}:1"), "730", at, 60.0, None)).collect();
        assert_eq!(find(&rows, &HashSet::new()).len(), MAX_GROUP * (MAX_GROUP - 1) / 2);
    }

    #[test]
    fn three_devices_at_one_moment_make_one_group_and_two_make_a_pair() {
        let at = "2026-10-01T20:00:00+02:00";
        let later = "2026-10-02T20:00:00+02:00";
        let rows = [s("da:1", "730", at, 48.0, None), s("db:1", "730", at, 48.0, None), s("dc:1", "730", at, 49.0, None), s("da:2", "5", later, 10.0, None), s("db:2", "6", later, 10.0, None)];
        let g = groups(&rows, &HashSet::new());
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].members, ["da:2", "db:2"]);
        assert!(!g[0].same_game && !g[0].suggest_merge);
        assert_eq!(g[1].members, ["da:1", "db:1", "dc:1"]);
        assert!(g[1].same_game && g[1].suggest_merge);
        assert_eq!(group_keys(&g[1].members).len(), 3);
    }

    #[test]
    fn a_trio_with_one_odd_length_is_a_group_without_a_merge_suggestion() {
        let at = "2026-10-01T20:00:00+02:00";
        let rows = [s("da:1", "730", at, 48.0, None), s("db:1", "730", at, 48.0, None), s("dc:1", "730", at, 90.0, None)];
        let g = groups(&rows, &HashSet::new());
        assert_eq!((g.len(), g[0].suggest_merge, g[0].same_game), (1, false, true));
    }

    #[test]
    fn a_group_fully_decided_is_gone() {
        let at = "2026-10-01T20:00:00+02:00";
        let rows = [s("da:1", "730", at, 48.0, None), s("db:1", "730", at, 48.0, None), s("dc:1", "730", at, 48.0, None)];
        let decided: HashSet<String> = group_keys(&["da:1".into(), "db:1".into(), "dc:1".into()]).into_iter().collect();
        assert!(groups(&rows, &decided).is_empty());
    }

    #[test]
    fn the_wording_names_the_session_a_merge_keeps_and_hides_merge_for_different_games() {
        assert_eq!(keeps_line(crate::i18n::Lang::English, true, Some("Deck"), Some(59.6)).as_deref(), Some("Merging keeps the 60 min from Deck."));
        assert_eq!(keeps_line(crate::i18n::Lang::English, true, None, None).as_deref(), Some("Merging keeps the session from the other device."));
        assert_eq!(keeps_line(crate::i18n::Lang::English, false, Some("Deck"), Some(5.0)), None);
        assert_eq!(merge_all_label(crate::i18n::Lang::English, 0), None);
        assert_eq!(merge_all_label(crate::i18n::Lang::English, 12).as_deref(), Some("Merge all that look identical (12)"));
        assert_eq!(merged_all_sentence(crate::i18n::Lang::English, 1), "Merged 1 pair into one session.");
        let at = "2026-10-01T20:00:00+02:00";
        let pairs = find(&[s("da:1", "730", at, 60.0, None), s("db:1", "440", at, 60.0, None)], &HashSet::new());
        assert!(!pairs[0].same_game && !pairs[0].suggest_merge);
    }
}
