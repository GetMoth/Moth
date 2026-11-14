use std::collections::BTreeMap;

pub const MIN_SESSION_MS: i64 = 10_000;
pub const MERGE_GAP_MS: i64 = 60_000;
pub const STALE_OPEN_MS: i64 = 24 * 3_600_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageKind {
    Resumed,
    Paused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageEvent {
    pub package: String,
    pub at_ms: i64,
    pub kind: UsageKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneSession {
    pub package: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folded {
    pub sessions: Vec<PhoneSession>,
    pub next_since_ms: i64,
}

fn order_key(e: &UsageEvent) -> (i64, u8, &str) {
    (e.at_ms, matches!(e.kind, UsageKind::Resumed) as u8, &e.package)
}

/// Turns the phone's foreground events into sessions. Events of packages that are not games are
/// dropped before anything else, so nothing about other apps is ever kept. A session still open at
/// `until_ms` is not returned; `next_since_ms` points at its start so the next read picks it up whole.
pub fn fold(events: &[UsageEvent], is_game: &dyn Fn(&str) -> bool, until_ms: i64) -> Folded {
    let mut games: Vec<&UsageEvent> = events.iter().filter(|e| is_game(&e.package)).collect();
    games.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
    let mut open: BTreeMap<&str, i64> = BTreeMap::new();
    let mut closed: Vec<PhoneSession> = Vec::new();
    for e in games {
        match e.kind {
            UsageKind::Resumed => {
                open.insert(&e.package, e.at_ms);
            }
            UsageKind::Paused => {
                if let Some(start) = open.remove(e.package.as_str()) {
                    closed.push(PhoneSession { package: e.package.clone(), start_ms: start, end_ms: e.at_ms });
                }
            }
        }
    }
    open.retain(|_, start| until_ms - *start <= STALE_OPEN_MS);
    let earliest_open = open.values().copied().min();
    let mut next_since_ms = earliest_open.map_or(until_ms, |first| first.min(until_ms));
    let sessions = merge(closed);
    if earliest_open.is_some() {
        while let Some(start) = sessions.iter().filter(|s| s.start_ms < next_since_ms && next_since_ms < s.end_ms).map(|s| s.start_ms).min() {
            next_since_ms = start;
        }
    }
    Folded { sessions, next_since_ms }
}

/// Whether a phone session `[start, end)` overlaps a session another source already recorded for the same game;
/// `None` is a timer still running. Such a phone session is play Moth already counted.
pub fn overlaps_recorded(start_ms: i64, end_ms: i64, recorded: &[(i64, Option<i64>)]) -> bool {
    recorded.iter().any(|(from, to)| *from < end_ms && to.is_none_or(|to| start_ms < to))
}

/// The parts of a phone session `[start, end)` that no recorded session covers, each at least
/// `MIN_SESSION_MS` long; `None` is a timer still running, which covers everything after its start.
pub fn outside_recorded(start_ms: i64, end_ms: i64, recorded: &[(i64, Option<i64>)]) -> Vec<(i64, i64)> {
    let mut covers: Vec<(i64, i64)> = recorded.iter().map(|(from, to)| (*from, to.unwrap_or(i64::MAX))).filter(|(from, to)| *from < end_ms && start_ms < *to).collect();
    covers.sort();
    let (mut parts, mut at) = (Vec::new(), start_ms);
    for (from, to) in covers {
        if from > at {
            parts.push((at, from));
        }
        at = at.max(to);
    }
    if at < end_ms {
        parts.push((at, end_ms));
    }
    parts.retain(|(a, b)| b - a >= MIN_SESSION_MS);
    parts
}

/// Joins events read from two places (the background outbox and a read made now): ordered by time,
/// with the same event seen twice kept once.
pub fn merge_events(mut events: Vec<UsageEvent>) -> Vec<UsageEvent> {
    events.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
    events.dedup();
    events
}

fn merge(mut sessions: Vec<PhoneSession>) -> Vec<PhoneSession> {
    sessions.sort_by(|a, b| (&a.package, a.start_ms).cmp(&(&b.package, b.start_ms)));
    let mut out: Vec<PhoneSession> = Vec::new();
    for s in sessions {
        match out.last_mut() {
            Some(last) if last.package == s.package && s.start_ms - last.end_ms <= MERGE_GAP_MS => last.end_ms = last.end_ms.max(s.end_ms),
            _ => out.push(s),
        }
    }
    out.retain(|s| s.end_ms - s.start_ms >= MIN_SESSION_MS);
    out.sort_by_key(|s| (s.start_ms, s.package.clone()));
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub package: String,
    pub label: String,
    pub game: bool,
}

/// Keeps the first entry of each package; the plugin can list one package more than once.
pub fn dedupe_apps(apps: Vec<InstalledApp>) -> Vec<InstalledApp> {
    let mut seen = std::collections::BTreeSet::new();
    apps.into_iter().filter(|a| seen.insert(a.package.clone())).collect()
}

/// The plugin's name for an event kind; `None` for kinds Moth does not use.
pub fn usage_kind(kind: &str) -> Option<UsageKind> {
    match kind {
        "resumed" => Some(UsageKind::Resumed),
        "paused" => Some(UsageKind::Paused),
        _ => None,
    }
}

/// Plugin rows `(package, at_ms, kind)` as events, dropping rows of an unknown kind.
pub fn to_events(rows: impl IntoIterator<Item = (String, i64, String)>) -> Vec<UsageEvent> {
    rows.into_iter().filter_map(|(package, at_ms, kind)| Some(UsageEvent { kind: usage_kind(&kind)?, package, at_ms })).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub package: String,
    pub label: String,
    pub appid: String,
}

/// Pairs an installed app with the library game that has the same title. Only an exact match on the
/// normalised title is suggested, and only when exactly one game has it, so a wrong pairing is never
/// offered as if it were sure; the person confirms each one and picks the rest by hand.
pub fn suggest(apps: &[InstalledApp], games: &[(String, String)]) -> Vec<Suggestion> {
    let mut by_title: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (appid, name) in games {
        by_title.entry(crate::lutris_match::normalise(name)).or_default().push(appid);
    }
    apps.iter()
        .filter_map(|a| {
            let title = crate::lutris_match::normalise(&a.label);
            match by_title.get(&title).map(Vec::as_slice) {
                Some([only]) if !title.is_empty() => Some(Suggestion { package: a.package.clone(), label: a.label.clone(), appid: (*only).to_string() }),
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(package: &str, at_ms: i64, kind: UsageKind) -> UsageEvent {
        UsageEvent { package: package.into(), at_ms, kind }
    }

    fn game(p: &str) -> bool {
        p.starts_with("game.")
    }

    #[test]
    fn events_from_the_outbox_and_a_fresh_read_join_without_doubles() {
        let outbox = vec![ev("game.a", 1000, UsageKind::Resumed), ev("game.a", 2000, UsageKind::Paused)];
        let fresh = vec![ev("game.a", 2000, UsageKind::Paused), ev("game.a", 3000, UsageKind::Resumed), ev("game.a", 1000, UsageKind::Resumed)];
        let merged = merge_events([outbox, fresh].concat());
        assert_eq!(merged, vec![ev("game.a", 1000, UsageKind::Resumed), ev("game.a", 2000, UsageKind::Paused), ev("game.a", 3000, UsageKind::Resumed)]);
        assert!(merge_events(Vec::new()).is_empty());
    }

    #[test]
    fn a_resume_and_a_pause_make_one_session() {
        let f = fold(&[ev("game.a", 1_000, UsageKind::Resumed), ev("game.a", 61_000, UsageKind::Paused)], &game, 100_000);
        assert_eq!(f.sessions, [PhoneSession { package: "game.a".into(), start_ms: 1_000, end_ms: 61_000 }]);
        assert_eq!(f.next_since_ms, 100_000);
    }

    #[test]
    fn other_apps_are_dropped_before_anything_is_kept() {
        let f = fold(&[ev("com.bank", 0, UsageKind::Resumed), ev("com.bank", 600_000, UsageKind::Paused)], &game, 700_000);
        assert!(f.sessions.is_empty());
    }

    #[test]
    fn a_session_still_open_waits_and_the_next_read_starts_at_its_start() {
        let f = fold(&[ev("game.a", 5_000, UsageKind::Resumed), ev("game.b", 1_000, UsageKind::Resumed), ev("game.b", 40_000, UsageKind::Paused)], &game, 90_000);
        assert_eq!(f.sessions.len(), 1);
        assert_eq!(f.next_since_ms, 1_000, "the finished session overlaps the open start, so the cursor goes back to its start");
    }

    #[test]
    fn the_cursor_never_lands_inside_a_returned_merged_session() {
        let events = [ev("game.b", 1_000, UsageKind::Resumed), ev("game.b", 40_000, UsageKind::Paused), ev("game.a", 30_000, UsageKind::Resumed), ev("game.c", 80_000, UsageKind::Resumed), ev("game.c", 90_000, UsageKind::Paused)];
        let f = fold(&events, &game, 100_000);
        assert_eq!(f.next_since_ms, 1_000);
        let after = fold(&[ev("game.b", 1_000, UsageKind::Resumed), ev("game.b", 20_000, UsageKind::Paused), ev("game.a", 30_000, UsageKind::Resumed)], &game, 100_000);
        assert_eq!(after.next_since_ms, 30_000);
    }

    #[test]
    fn a_short_break_inside_play_is_one_session_but_a_long_one_is_two() {
        let events = [
            ev("game.a", 0, UsageKind::Resumed),
            ev("game.a", 100_000, UsageKind::Paused),
            ev("game.a", 130_000, UsageKind::Resumed),
            ev("game.a", 200_000, UsageKind::Paused),
            ev("game.a", 900_000, UsageKind::Resumed),
            ev("game.a", 960_000, UsageKind::Paused),
        ];
        let f = fold(&events, &game, 1_000_000);
        assert_eq!(f.sessions.iter().map(|s| (s.start_ms, s.end_ms)).collect::<Vec<_>>(), [(0, 200_000), (900_000, 960_000)]);
    }

    #[test]
    fn a_splash_activity_handing_over_inside_one_package_is_one_session() {
        let events = [
            ev("game.a", 0, UsageKind::Resumed),
            ev("game.a", 60_000, UsageKind::Paused),
            ev("game.a", 60_300, UsageKind::Resumed),
            ev("game.a", 180_000, UsageKind::Paused),
        ];
        let f = fold(&events, &game, 1_000_000);
        assert_eq!(f.sessions, [PhoneSession { package: "game.a".into(), start_ms: 0, end_ms: 180_000 }]);
    }

    #[test]
    fn a_blink_is_not_a_session_and_input_order_does_not_matter() {
        let f = fold(&[ev("game.a", 5_000, UsageKind::Paused), ev("game.a", 1_000, UsageKind::Resumed)], &game, 10_000);
        assert!(f.sessions.is_empty());
        let g = fold(&[ev("game.a", 20_000, UsageKind::Paused), ev("game.a", 0, UsageKind::Resumed)], &game, 30_000);
        assert_eq!(g.sessions.len(), 1);
    }

    #[test]
    fn a_second_resume_means_the_first_was_never_paused() {
        let f = fold(&[ev("game.a", 0, UsageKind::Resumed), ev("game.a", 10_000_000, UsageKind::Resumed), ev("game.a", 10_100_000, UsageKind::Paused)], &game, 11_000_000);
        assert_eq!(f.sessions, [PhoneSession { package: "game.a".into(), start_ms: 10_000_000, end_ms: 10_100_000 }]);
    }

    #[test]
    fn a_session_open_for_over_a_day_is_dropped_and_not_waited_for() {
        let until = 3 * STALE_OPEN_MS;
        let f = fold(&[ev("game.a", 0, UsageKind::Resumed), ev("game.b", until - 5_000, UsageKind::Resumed)], &game, until);
        assert!(f.sessions.is_empty());
        assert_eq!(f.next_since_ms, until - 5_000);
    }

    #[test]
    fn a_pause_and_a_resume_at_the_same_instant_keep_the_new_one_open() {
        let events = [ev("game.a", 0, UsageKind::Resumed), ev("game.a", 50_000, UsageKind::Resumed), ev("game.a", 50_000, UsageKind::Paused)];
        let f = fold(&merge_events(events.to_vec()), &game, 90_000);
        assert_eq!(f.sessions, [PhoneSession { package: "game.a".into(), start_ms: 0, end_ms: 50_000 }]);
        assert_eq!(f.next_since_ms, 50_000);
        let m = merge_events(events.to_vec());
        assert_eq!(m[1].kind, UsageKind::Paused);
    }

    #[test]
    fn a_pause_with_no_resume_in_the_window_is_ignored() {
        let f = fold(&[ev("game.a", 50_000, UsageKind::Paused)], &game, 60_000);
        assert!(f.sessions.is_empty());
        assert_eq!(f.next_since_ms, 60_000);
    }

    fn app(package: &str, label: &str) -> InstalledApp {
        InstalledApp { package: package.into(), label: label.into(), game: false }
    }

    fn games() -> Vec<(String, String)> {
        vec![("local:gi".into(), "Genshin Impact".into()), ("1".into(), "Dune".into()), ("2".into(), "Dune".into())]
    }

    #[test]
    fn an_app_with_the_same_title_as_one_game_is_suggested() {
        let s = suggest(&[app("com.hoyoverse.gi", "Genshin  Impact"), app("com.bank", "Bank")], &games());
        assert_eq!(s, [Suggestion { package: "com.hoyoverse.gi".into(), label: "Genshin  Impact".into(), appid: "local:gi".into() }]);
    }

    #[test]
    fn a_title_two_games_share_or_that_only_looks_alike_is_not_suggested() {
        assert!(suggest(&[app("a", "Dune"), app("b", "Genshin Impact Launcher")], &games()).is_empty());
    }

    #[test]
    fn the_cursor_goes_back_until_no_returned_session_straddles_it() {
        let events = vec![
            ev("game.d", 0, UsageKind::Resumed),
            ev("game.d", 10_000, UsageKind::Paused),
            ev("game.b", 11_000, UsageKind::Resumed),
            ev("game.b", 15_000, UsageKind::Paused),
            ev("game.d", 20_000, UsageKind::Resumed),
            ev("game.d", 30_000, UsageKind::Paused),
            ev("game.a", 31_000, UsageKind::Resumed),
            ev("game.b", 40_000, UsageKind::Resumed),
            ev("game.b", 70_000, UsageKind::Paused),
        ];
        let f = fold(&events, &game, 100_000);
        assert!(f.sessions.iter().all(|s| !(s.start_ms < f.next_since_ms && f.next_since_ms < s.end_ms)), "{f:?}");
        assert_eq!(f.next_since_ms, 0);
    }

    #[test]
    fn duplicate_packages_keep_the_first_entry() {
        let apps = vec![app("a.b", "First"), app("c.d", "Other"), app("a.b", "Second")];
        assert_eq!(dedupe_apps(apps), vec![app("a.b", "First"), app("c.d", "Other")]);
    }

    #[test]
    fn plugin_rows_become_events_and_unknown_kinds_are_dropped() {
        let rows = vec![("p".to_string(), 5, "resumed".to_string()), ("p".to_string(), 6, "moved".to_string()), ("q".to_string(), 7, "paused".to_string())];
        assert_eq!(
            to_events(rows),
            vec![UsageEvent { package: "p".into(), at_ms: 5, kind: UsageKind::Resumed }, UsageEvent { package: "q".into(), at_ms: 7, kind: UsageKind::Paused }]
        );
    }

    #[test]
    fn a_phone_session_over_recorded_play_is_a_duplicate() {
        let timer = [(1_000, Some(5_000))];
        assert!(overlaps_recorded(4_000, 9_000, &timer));
        assert!(overlaps_recorded(0, 1_001, &timer));
        assert!(!overlaps_recorded(5_000, 9_000, &timer), "touching is not overlapping");
        assert!(!overlaps_recorded(0, 1_000, &timer));
        assert!(overlaps_recorded(9_000, 12_000, &[(1_000, None)]), "a timer still running covers what follows");
        assert!(!overlaps_recorded(0, 500, &[(1_000, None)]));
    }

    #[test]
    fn only_the_part_outside_what_is_recorded_is_kept() {
        let timer = [(1_000_000, Some(1_600_000))];
        assert_eq!(outside_recorded(1_100_000, 1_500_000, &timer), Vec::<(i64, i64)>::new());
        assert_eq!(outside_recorded(0, 3_000_000, &timer), vec![(0, 1_000_000), (1_600_000, 3_000_000)]);
        assert_eq!(outside_recorded(1_000_000, 2_000_000, &timer), vec![(1_600_000, 2_000_000)]);
        assert_eq!(outside_recorded(0, 2_000_000, &[(1_999_000, Some(3_000_000))]), vec![(0, 1_999_000)]);
        assert_eq!(outside_recorded(0, 2_000_000, &[(1_995_000, None)]), vec![(0, 1_995_000)]);
        assert_eq!(outside_recorded(0, 2_000_000, &[(1_000, None)]), Vec::<(i64, i64)>::new(), "the remainder is under the minimum");
        assert_eq!(outside_recorded(0, 2_000_000, &[]), vec![(0, 2_000_000)]);
        assert_eq!(outside_recorded(0, 2_000_000, &[(500_000, Some(900_000)), (800_000, Some(1_200_000))]), vec![(0, 500_000), (1_200_000, 2_000_000)]);
    }
}
