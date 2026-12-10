use std::collections::{HashMap, HashSet};

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};

use crate::domain::{Session, Snapshot};
use crate::i18n::{self, tr, tr_plural_grouped_with, tr_with, Lang};
use crate::numeric::round;
use crate::stores::{reports_lifetime_playtime, zero_means_unasked};

pub const STARTED_THRESHOLD_HOURS: f64 = 0.5;
pub const STALL_WEEKS: i64 = 6;
pub const MIN_GAP_MINUTES: f64 = 30.0;
pub const ZERO_READING_LAG_DAYS: i64 = 7;

pub fn hours_left(played_hours: f64, target_hours: Option<f64>) -> Option<f64> {
    target_hours.map(|target| f64::max(0.0, round(target - played_hours, 1)))
}

pub fn is_started(played_hours: f64) -> bool {
    played_hours >= STARTED_THRESHOLD_HOURS
}

pub fn game_state(
    played: f64,
    target: Option<f64>,
    last_played: Option<NaiveDate>,
    today: NaiveDate,
    beaten: bool,
    endless: bool,
) -> String {
    if beaten {
        return "beaten".into();
    }
    if endless {
        return "endless".into();
    }
    if !is_started(played) {
        return "untouched".into();
    }
    if let Some(target) = target {
        if played >= target {
            return "playing".into();
        }
    }
    if let Some(last_played) = last_played {
        if (today - last_played).num_days() as f64 / 7.0 >= STALL_WEEKS as f64 {
            return "stalled".into();
        }
    }
    "playing".into()
}

// MOTH_V2_SPEC.md Phase 4 Q5: explicit Set aside overrides the derived state
// until a session after `set_aside_at` exists; beaten/endless outrank it.
pub fn apply_set_aside(state: String, last_played: Option<NaiveDate>, set_aside_at: Option<NaiveDate>) -> String {
    if state == "beaten" || state == "endless" {
        return state;
    }
    match set_aside_at {
        Some(since) if last_played.is_none_or(|lp| lp <= since) => "stalled".to_string(),
        _ => state,
    }
}

/// Dropping a game is final and explicit, so it outranks every derived state.
pub fn apply_dropped(state: String, dropped: bool) -> String {
    if dropped {
        "dropped".to_string()
    } else {
        state
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct GapOffer {
    pub appid: String,
    pub at: String,
    pub span_start: String,
    pub untracked_minutes: f64,
}

struct GapSpan<'a> {
    prev_minutes: i64,
    sessions: &'a [&'a Session],
    start: NaiveDate,
    end: NaiveDate,
    first_day_counts: bool,
    prev_read: Option<DateTime<Utc>>,
    end_read: Option<DateTime<Utc>>,
    first_reading: bool,
}

type Listing = (NaiveDate, i64, Option<DateTime<Utc>>, bool);

fn session_end(s: &Session) -> DateTime<FixedOffset> {
    let by_length = s.start + chrono::Duration::seconds((s.minutes.max(0.0) * 60.0) as i64);
    s.end.map_or(by_length, |end| end.max(by_length))
}

fn span_opening(appid: &str, cur_minutes: i64, span: &GapSpan, carried: &mut HashMap<String, f64>) -> Option<GapOffer> {
    let GapSpan { prev_minutes, sessions, start: span_start, end: span_end, first_day_counts, prev_read, end_read, first_reading } = *span;
    if !reports_lifetime_playtime(appid) {
        return None;
    }
    if prev_minutes == 0 && zero_means_unasked(appid) {
        return None;
    }
    let steam_delta = (cur_minutes - prev_minutes).max(0) as f64;
    let after_start = |s: &Session| match prev_read {
        Some(read) if first_reading && prev_minutes == 0 => session_end(s) > read - chrono::Duration::days(ZERO_READING_LAG_DAYS),
        Some(read) if first_reading => session_end(s) > read,
        Some(read) => s.start > read,
        None => first_day_counts || s.start.date_naive() > span_start,
    };
    let before_end = |s: &Session| match end_read {
        Some(read) => s.start <= read,
        None => s.start.date_naive() <= span_end,
    };
    let in_span = |s: &&&Session| s.appid == appid && after_start(s) && before_end(s);
    let tracked: f64 = sessions.iter().filter(in_span).map(|s| s.minutes.max(0.0)).sum();
    let straddles = |s: &Session| end_read.is_some_and(|r| s.start <= r && session_end(s) > r);
    let on_end_day: f64 = sessions.iter().filter(|s| s.appid == appid && ((in_span(&s) && s.start.date_naive() == span_end) || straddles(s))).map(|s| s.minutes.max(0.0)).sum();
    let credit = carried.remove(appid).unwrap_or(0.0);
    let surplus = (tracked + credit - steam_delta).clamp(0.0, on_end_day.max(0.0));
    if surplus > 0.0 {
        carried.insert(appid.to_string(), surplus);
    }
    let untracked = round(steam_delta - tracked - credit, 1);
    Some(GapOffer { appid: appid.to_string(), at: span_end.to_string(), span_start: span_start.to_string(), untracked_minutes: untracked })
}

/// Every game's hours between the last snapshot that read it and the next one that does, that `sessions`
/// leave unexplained, small or negative included. A snapshot lists only the stores that were read that day, so
/// a game's span can stretch over snapshots of other stores. A listing whose minutes were not read is no
/// reading and neither opens nor closes a span. When both readings carry their time, a session counts toward
/// a span exactly when it began after the earlier read and no later than the later one, so a session that runs across a read is counted in the span it began in and its surplus is carried on (the first span of a game also counts a session that ended after its first read, or, when that first read is a 0, one that ended within `ZERO_READING_LAG_DAYS` before it).
pub fn span_openings(snapshots: &[Snapshot], sessions: &[Session]) -> Vec<GapOffer> {
    let mut ordered: Vec<&Snapshot> = snapshots.iter().collect();
    ordered.sort_by_key(|s| s.at);
    let Some(first_day) = ordered.first().map(|s| s.at) else { return Vec::new() };
    let mut by_game: HashMap<&str, Vec<&Session>> = HashMap::new();
    for s in sessions {
        by_game.entry(s.appid.as_str()).or_default().push(s);
    }

    let mut offers = Vec::new();
    let mut carried: HashMap<String, f64> = HashMap::new();
    let mut last_listed: HashMap<&str, Listing> = HashMap::new();
    for cur in ordered {
        let mut games: Vec<(&String, &i64)> = cur.games.iter().collect();
        games.sort();
        for (appid, &cur_minutes) in games {
            let read = cur.read(appid);
            if !read.measured {
                continue;
            }
            let was_first = !last_listed.contains_key(appid.as_str());
            if let Some(&(start, prev_minutes, prev_read, prev_first)) = last_listed.get(appid.as_str()) {
                let sessions = by_game.get(appid.as_str()).map_or(&[][..], Vec::as_slice);
                let span = GapSpan { prev_minutes, sessions, start, end: cur.at, first_day_counts: start == first_day, prev_read, end_read: read.at, first_reading: prev_first };
                offers.extend(span_opening(appid, cur_minutes, &span, &mut carried));
            }
            last_listed.insert(appid, (cur.at, cur_minutes, read.at, was_first));
        }
    }
    offers
}

/// A store's snapshots are daily and taken at some point in the day, so play later that same day
/// (or a session running across the read) is reported by the next snapshot while its session already sits on the earlier day. Whatever a
/// span's recorded play on its last day exceeds the store's own rise by is carried into the next
/// span, so that hour is explained once and never offered again.
pub fn find_gaps(snapshots: &[Snapshot], sessions: &[Session], dismissed: &HashSet<(String, String)>) -> Vec<GapOffer> {
    let mut offers: Vec<GapOffer> = span_openings(snapshots, sessions)
        .into_iter()
        .filter(|o| o.untracked_minutes >= MIN_GAP_MINUTES && !dismissed.contains(&(o.appid.clone(), o.at.clone())))
        .collect();
    offers.sort_by(|a, b| b.at.cmp(&a.at));
    offers
}

/// MOTH_V2_SPEC.md Phase 6 "your type", new domain concept #8. Plain data
/// in, no I/O, no clock -- the caller resolves a period's sessions/funnel
/// into these shares before calling.
#[derive(Debug, Clone, Default)]
pub struct ArchetypeInput {
    pub finished: usize,
    pub abandoned: usize,
    pub total_hours: f64,
    /// Hours played between 21:00 and 03:59 (v20's "late").
    pub late_hours: f64,
    pub endless_hours: f64,
    pub median_session_minutes: Option<f64>,
    pub total_sessions: usize,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Archetype {
    pub name: String,
    pub rank: String,
    pub why: String,
}

// Below this many sessions in the period, any classification would be a guess dressed as a pattern.
pub const ARCHETYPE_MIN_SESSIONS: usize = 5;

/// Scores five candidate archetypes against a period's shape and returns the
/// strongest one with a rank word describing how strong the signal actually
/// is (never a fictional population percentile -- there is no population;
/// see MOTH_V2_SPEC.md Phase 6) and a why-sentence built from the same
/// numbers. `None` below `ARCHETYPE_MIN_SESSIONS` or with zero hours.
pub fn classify_archetype(lang: Lang, input: &ArchetypeInput) -> Option<Archetype> {
    if input.total_sessions < ARCHETYPE_MIN_SESSIONS || input.total_hours <= 0.0 {
        return None;
    }
    let attempts = input.finished + input.abandoned;
    let finish_rate = if attempts > 0 { input.finished as f64 / attempts as f64 } else { 0.0 };
    let endless_share = (input.endless_hours / input.total_hours).clamp(0.0, 1.0);
    let late_share = (input.late_hours / input.total_hours).clamp(0.0, 1.0);
    let avg_session = crate::format::fh(input.total_hours / input.total_sessions as f64);

    // MOTH_V2_SPEC.md Phase 6 fix #2: missing median must exclude the median-based candidates, never substitute 0.
    let mut candidates = vec![
        (tr(lang, "The Night Finisher"), late_share * finish_rate, tr_with(lang, "{}% of your hours come after 21:00, usually {} at a time, and you finish your games.", &[&i18n::decimal(lang, late_share * 100.0, 0), &avg_session])),
        (tr(lang, "The Completionist"), finish_rate * (1.0 - endless_share), tr_with(lang, "You finish {}% of what you start.", &[&i18n::decimal(lang, finish_rate * 100.0, 0)])),
        (tr(lang, "The Collector"), endless_share, tr_with(lang, "{}% of your hours this period went to games with no ending.", &[&i18n::decimal(lang, endless_share * 100.0, 0)])),
    ];
    if let Some(median) = input.median_session_minutes {
        candidates.push((tr(lang, "The Marathoner"), (median / 180.0).min(1.0), tr_plural_grouped_with(lang, median.round() as i64, "Your median session is {} minute. Sessions are long.", "Your median session is {} minutes. Sessions are long.", &[])));
        candidates.push((tr(lang, "The Sprinter"), (1.0 - median / 90.0).max(0.0), tr_plural_grouped_with(lang, median.round() as i64, "Your median session is {} minute. Sessions are short.", "Your median session is {} minutes. Sessions are short.", &[])));
    }
    // Fixed candidate order breaks ties deterministically in favor of the earlier (more specific) archetype.
    let (name, score, why) = candidates.into_iter().fold(None, |best: Option<(String, f64, String)>, cur| match &best {
        Some(b) if b.1 >= cur.1 => best,
        _ => Some(cur),
    })?;
    let rank = if score >= 0.55 {
        tr(lang, "Strong match this period")
    } else if score >= 0.3 {
        tr(lang, "Partial match this period")
    } else {
        tr(lang, "Weak match this period")
    };
    Some(Archetype { name, rank, why })
}

// MOTH_V2_SPEC.md Phase 8 Q6: a status chip within this many days counts as "soon" (shows the weekday), matching the reference's fixtures.
pub const RELEASE_SOON_DAYS: i64 = 7;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReleaseStatus {
    pub label: String,
    pub category: String,
    pub days_until: Option<i64>,
}

/// Parses Steam appdetails' free-text `release_date.date` -- `cc=us&l=en`
/// gives "Jul 9, 2013" (month first, no leading zero on the day; confirmed
/// against the real API, not assumed). `None` for anything not in that exact
/// shape ("Q1 2027", "2027", "Coming soon") -- MOTH_V2_SPEC.md Phase 8's own
/// honesty rule, not a best-effort guess.
pub fn parse_steam_release_date(raw: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(raw.trim(), "%b %d, %Y").ok()
}

/// MOTH_V2_SPEC.md Phase 8: a wishlist entry's release status, honest about
/// what it doesn't know rather than fabricating a date. Pure: `today` is an
/// argument. `coming_soon` is Steam's own signal (review pass) -- it drives
/// the category whenever the date text itself can't be parsed, instead of
/// assuming every unparseable string means "upcoming".
pub fn release_status(lang: Lang, raw_date: Option<&str>, coming_soon: bool, today: NaiveDate) -> ReleaseStatus {
    use chrono::Datelike;
    let raw = raw_date.map(str::trim).filter(|s| !s.is_empty());
    let Some(raw) = raw else {
        if coming_soon {
            return ReleaseStatus { label: tr(lang, "Coming soon"), category: "upcoming".to_string(), days_until: None };
        }
        return ReleaseStatus { label: tr(lang, "Release date unknown"), category: "unknown".to_string(), days_until: None };
    };
    let Some(date) = parse_steam_release_date(raw) else {
        // Real Steam text that isn't a plain calendar date (e.g. "Q1 2027", "To be announced") -- shown as-is, not discarded, but the category comes from coming_soon rather than being assumed "upcoming" (that mislabels an already-released game's odd text).
        let category = if coming_soon { "upcoming" } else { "out_now" };
        return ReleaseStatus { label: raw.to_string(), category: category.to_string(), days_until: None };
    };
    let days = (date - today).num_days();
    if days <= 0 {
        return ReleaseStatus { label: tr(lang, "Out now"), category: "out_now".to_string(), days_until: Some(days) };
    }
    if days == 1 {
        return ReleaseStatus { label: tr(lang, "Out tomorrow"), category: "soon".to_string(), days_until: Some(days) };
    }
    if days <= RELEASE_SOON_DAYS {
        let weekday = tr(lang, &date.format("%A").to_string());
        return ReleaseStatus { label: tr_with(lang, "Out {}", &[&weekday]), category: "soon".to_string(), days_until: Some(days) };
    }
    if days <= 60 {
        // MOTH_V2_SPEC.md Phase 8 review: weeks==1 is unreachable here (days is already >7, so ceil(days/7) is at least 2) -- no singular branch to keep dead code out.
        let weeks = (days as f64 / 7.0).ceil() as i64;
        return ReleaseStatus { label: crate::i18n::tr_plural(lang, weeks, "In 1 week", "In {} weeks"), category: "upcoming".to_string(), days_until: Some(days) };
    }
    let year = date.year().to_string();
    let label = match date.month() {
        1..=4 => tr_with(lang, "Early {}", &[&year]),
        5..=8 => tr_with(lang, "Mid {}", &[&year]),
        _ => tr_with(lang, "Late {}", &[&year]),
    };
    ReleaseStatus { label, category: "upcoming".to_string(), days_until: Some(days) }
}

/// MOTH_V2_SPEC.md Phase 8: wishlist "match %" reuses Phase 2's Taste-tab
/// genre-hours model (`stats::genre_mix`) instead of a second scorer. `None`
/// when there isn't enough play history yet or the game's genres are unknown.
pub fn wishlist_taste_match_pct(genre_hours: &HashMap<String, f64>, game_genres: &[String]) -> Option<f64> {
    if game_genres.is_empty() {
        return None;
    }
    let total: f64 = genre_hours.values().sum();
    if total <= 0.0 {
        return None;
    }
    let matched: f64 = game_genres.iter().filter_map(|g| genre_hours.get(g)).sum();
    Some(round((matched / total * 100.0).min(100.0), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_dropped_overrides_any_state_only_when_dropped() {
        assert_eq!(apply_dropped("beaten".to_string(), true), "dropped");
        assert_eq!(apply_dropped("playing".to_string(), false), "playing");
    }
    use crate::dateutil::parse_dt;

    fn session(appid: &str, start: &str, minutes: f64) -> Session {
        Session { appid: appid.to_string(), start: parse_dt(start), end: Some(parse_dt(start)), minutes, flagged: false }
    }

    fn snap(at: &str, games: &[(&str, i64)]) -> Snapshot {
        Snapshot {
            at: crate::dateutil::parse_date(at),
            total_minutes: games.iter().map(|(_, m)| m).sum(),
            games: games.iter().map(|(a, m)| (a.to_string(), *m)).collect(),
            reads: HashMap::new(),
        }
    }

    #[test]
    fn gog_and_epic_totals_arriving_after_zero_snapshots_are_a_baseline_then_deltas() {
        let snaps = vec![snap("2026-08-01", &[("gog:1", 0), ("epic:a", 0), ("5", 0)]), snap("2026-08-02", &[("gog:1", 6000), ("epic:a", 3000), ("5", 120)]), snap("2026-08-03", &[("gog:1", 6090), ("epic:a", 3000), ("5", 120)])];
        let offers: Vec<(String, String, f64)> = find_gaps(&snaps, &[], &HashSet::new()).into_iter().map(|o| (o.appid, o.at, o.untracked_minutes)).collect();
        assert_eq!(offers, vec![("gog:1".to_string(), "2026-08-03".to_string(), 90.0), ("5".to_string(), "2026-08-02".to_string(), 120.0)]);
    }

    #[test]
    fn a_game_first_seen_in_a_snapshot_is_a_baseline_and_only_its_later_growth_is_a_gap() {
        let snaps = vec![snap("2026-08-01", &[("5", 60)]), snap("2026-08-02", &[("5", 60), ("7", 3000)]), snap("2026-08-03", &[("5", 60), ("7", 3100)])];
        let offers: Vec<(String, String, f64)> = find_gaps(&snaps, &[], &HashSet::new()).into_iter().map(|o| (o.appid, o.at, o.untracked_minutes)).collect();
        assert_eq!(offers, vec![("7".to_string(), "2026-08-03".to_string(), 100.0)]);
    }

    #[test]
    fn find_gaps_survives_a_session_with_negative_minutes() {
        let snaps = vec![snap("2026-08-01", &[("100", 0)]), snap("2026-08-08", &[("100", 0)])];
        let sessions = vec![session("100", "2026-08-08T12:00:00+00:00", -30.0)];
        assert_eq!(find_gaps(&snaps, &sessions, &HashSet::new()), vec![]);
    }

    #[test]
    fn find_gaps_no_snapshots() {
        assert_eq!(find_gaps(&[], &[], &HashSet::new()), vec![]);
    }

    #[test]
    fn find_gaps_single_snapshot() {
        let snaps = vec![snap("2026-08-01", &[("100", 60)])];
        assert_eq!(find_gaps(&snaps, &[], &HashSet::new()), vec![]);
    }

    #[test]
    fn find_gaps_fully_tracked_produces_no_offer() {
        let snaps = vec![snap("2026-08-01", &[("100", 0)]), snap("2026-08-08", &[("100", 120)])];
        let sessions = vec![session("100", "2026-08-05T12:00:00+00:00", 120.0)];
        assert_eq!(find_gaps(&snaps, &sessions, &HashSet::new()), vec![]);
    }

    fn read_at(t: &str) -> crate::domain::GameRead {
        crate::domain::GameRead { at: Some(parse_dt(t).with_timezone(&Utc)), measured: true }
    }

    fn snap_read(at: &str, game: &str, minutes: i64, read: crate::domain::GameRead) -> Snapshot {
        Snapshot { reads: [(game.to_string(), read)].into(), ..snap(at, &[(game, minutes)]) }
    }

    fn timed(appid: &str, start: &str, end: &str, minutes: f64) -> Session {
        Session { appid: appid.to_string(), start: parse_dt(start), end: Some(parse_dt(end)), minutes, flagged: false }
    }

    #[test]
    fn play_that_ended_before_the_first_read_is_already_in_its_minutes_and_hides_nothing() {
        let snaps = vec![snap_read("2026-08-01", "5", 90, read_at("2026-08-01T20:00:00+00:00")), snap_read("2026-08-02", "5", 90, read_at("2026-08-02T20:00:00+00:00"))];
        let sessions = vec![timed("5", "2026-08-01T18:00:00+00:00", "2026-08-01T19:30:00+00:00", 90.0)];
        let offers = span_openings(&snaps, &sessions);
        assert_eq!(offers.iter().map(|o| o.untracked_minutes).collect::<Vec<_>>(), [0.0], "the 90 minutes are in the first reading; the second adds nothing");
    }

    #[test]
    fn play_that_began_after_the_first_read_counts_once_toward_the_next_span() {
        let snaps = vec![snap_read("2026-08-01", "5", 90, read_at("2026-08-01T20:00:00+00:00")), snap_read("2026-08-02", "5", 120, read_at("2026-08-02T20:00:00+00:00"))];
        let sessions = vec![
            timed("5", "2026-08-01T18:00:00+00:00", "2026-08-01T19:30:00+00:00", 90.0),
            timed("5", "2026-08-01T21:00:00+00:00", "2026-08-01T21:30:00+00:00", 30.0),
        ];
        let offers = span_openings(&snaps, &sessions);
        assert_eq!(offers.iter().map(|o| o.untracked_minutes).collect::<Vec<_>>(), [0.0], "only the evening session is new, and it explains the rise");
    }

    #[test]
    fn a_session_running_across_a_read_is_counted_once_and_its_surplus_is_carried() {
        let snaps = vec![
            snap_read("2026-08-01", "5", 100, read_at("2026-08-01T10:00:00+00:00")),
            snap_read("2026-08-02", "5", 100, read_at("2026-08-02T20:00:00+00:00")),
            snap_read("2026-08-03", "5", 310, read_at("2026-08-03T20:00:00+00:00")),
        ];
        let sessions = vec![timed("5", "2026-08-02T19:00:00+00:00", "2026-08-02T21:00:00+00:00", 120.0)];
        let offers = span_openings(&snaps, &sessions);
        assert_eq!(offers.iter().map(|o| o.untracked_minutes).collect::<Vec<_>>(), [-120.0, 90.0], "the 90 minutes played elsewhere are still offered");
    }

    #[test]
    fn a_session_running_across_a_games_first_read_is_still_counted_in_its_first_span() {
        let snaps = vec![
            snap_read("2026-08-01", "5", 1000, read_at("2026-08-01T19:30:00+00:00")),
            snap_read("2026-08-02", "5", 1120, read_at("2026-08-02T20:00:00+00:00")),
        ];
        let sessions = vec![timed("5", "2026-08-01T19:00:00+00:00", "2026-08-01T21:00:00+00:00", 120.0)];
        let offers = span_openings(&snaps, &sessions);
        assert_eq!(offers.iter().map(|o| o.untracked_minutes).collect::<Vec<_>>(), [0.0]);
    }

    #[test]
    fn a_first_reading_of_zero_holds_none_of_the_play_recorded_before_it() {
        let snaps = vec![
            snap_read("2026-08-02", "5", 0, read_at("2026-08-02T09:00:00+00:00")),
            snap_read("2026-08-03", "5", 120, read_at("2026-08-03T09:00:00+00:00")),
        ];
        let sessions = vec![timed("5", "2026-08-01T20:00:00+00:00", "2026-08-01T22:00:00+00:00", 120.0)];
        let offers = span_openings(&snaps, &sessions);
        assert_eq!(offers.iter().map(|o| o.untracked_minutes).collect::<Vec<_>>(), [0.0], "a session another device sent late, from before the zero reading, explains the rise");
    }

    #[test]
    fn a_first_reading_of_zero_holds_only_play_from_the_lag_window_before_it() {
        let snaps = vec![
            snap_read("2026-08-20", "5", 0, read_at("2026-08-20T09:00:00+00:00")),
            snap_read("2026-08-21", "5", 120, read_at("2026-08-21T09:00:00+00:00")),
        ];
        let old = timed("5", "2021-03-01T20:00:00+00:00", "2021-03-01T22:00:00+00:00", 120.0);
        let edge = timed("5", "2026-08-13T20:00:00+00:00", "2026-08-13T22:00:00+00:00", 120.0);
        let untracked = |s: &Session| span_openings(&snaps, std::slice::from_ref(s))[0].untracked_minutes;
        assert_eq!(untracked(&old), 120.0, "a hand-logged old session is not the store's play, so the rise is offered");
        assert_eq!(untracked(&edge), 0.0, "a session that ended inside the 7 days before the read still explains the rise");
    }

    #[test]
    fn a_session_across_two_reads_in_a_row_is_carried_through_both() {
        let snaps = vec![
            snap_read("2026-08-01", "5", 100, read_at("2026-08-01T20:00:00+00:00")),
            snap_read("2026-08-02", "5", 100, read_at("2026-08-02T23:40:00+00:00")),
            snap_read("2026-08-03", "5", 100, read_at("2026-08-03T00:05:00+00:00")),
            snap_read("2026-08-04", "5", 280, read_at("2026-08-04T20:00:00+00:00")),
        ];
        let sessions = vec![timed("5", "2026-08-02T22:00:00+00:00", "2026-08-03T01:00:00+00:00", 180.0)];
        let untracked: Vec<f64> = span_openings(&snaps, &sessions).iter().map(|o| o.untracked_minutes).collect();
        assert_eq!(untracked, [-180.0, -180.0, 0.0], "the store counts the session at its end, after both reads: nothing is offered twice");
    }

    #[test]
    fn a_span_from_a_row_without_a_read_time_to_a_timed_one_uses_the_day_rule_at_its_start() {
        let snaps = vec![snap("2026-08-01", &[("5", 100)]), snap_read("2026-08-02", "5", 250, read_at("2026-08-02T20:00:00+00:00"))];
        let sessions = vec![
            timed("5", "2026-08-01T18:00:00+00:00", "2026-08-01T19:00:00+00:00", 60.0),
            timed("5", "2026-08-02T18:00:00+00:00", "2026-08-02T19:30:00+00:00", 90.0),
            timed("5", "2026-08-02T21:00:00+00:00", "2026-08-02T21:30:00+00:00", 30.0),
        ];
        let untracked: Vec<f64> = span_openings(&snaps, &sessions).iter().map(|o| o.untracked_minutes).collect();
        assert_eq!(untracked, [0.0], "150 minutes of rise: the first day's hour and the second day's 90 count; the session after the read does not");
    }

    #[test]
    fn a_listing_without_read_minutes_is_no_reading_so_the_first_real_one_is_a_baseline() {
        let unread = crate::domain::GameRead { at: None, measured: false };
        let snaps = vec![snap_read("2026-08-01", "xbox:1", 0, unread), snap("2026-08-02", &[("xbox:1", 3000)])];
        assert!(span_openings(&snaps, &[]).is_empty());
    }

    #[test]
    fn a_game_is_paired_with_the_last_snapshot_that_lists_it_not_the_one_before() {
        let snaps = vec![
            snap("2026-08-01", &[("100", 0), ("gog:1", 60)]),
            snap("2026-08-04", &[("100", 30)]),
            snap("2026-08-08", &[("100", 30), ("gog:1", 240)]),
        ];
        let sessions = vec![session("gog:1", "2026-08-02T20:00:00+00:00", 120.0)];
        let offers = find_gaps(&snaps, &sessions, &HashSet::new());
        let gog: Vec<_> = offers.iter().filter(|o| o.appid == "gog:1").collect();
        assert_eq!(gog.len(), 1);
        assert_eq!((gog[0].span_start.as_str(), gog[0].at.as_str(), gog[0].untracked_minutes), ("2026-08-01", "2026-08-08", 60.0));
    }

    #[test]
    fn find_gaps_untracked_delta_produces_offer() {
        let snaps = vec![snap("2026-08-01", &[("100", 0)]), snap("2026-08-08", &[("100", 180)])];
        let offers = find_gaps(&snaps, &[], &HashSet::new());
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].appid, "100");
        assert_eq!(offers[0].at, "2026-08-08");
        assert_eq!(offers[0].span_start, "2026-08-01");
        assert_eq!(offers[0].untracked_minutes, 180.0);
    }

    #[test]
    fn find_gaps_partial_tracking_only_offers_the_remainder() {
        let snaps = vec![snap("2026-08-01", &[("100", 0)]), snap("2026-08-08", &[("100", 180)])];
        let sessions = vec![session("100", "2026-08-05T12:00:00+00:00", 60.0)];
        let offers = find_gaps(&snaps, &sessions, &HashSet::new());
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].untracked_minutes, 120.0);
    }

    #[test]
    fn find_gaps_a_sync_day_belongs_to_one_interval_only() {
        let snaps = vec![snap("2026-08-01", &[("100", 0)]), snap("2026-08-08", &[("100", 120)]), snap("2026-08-15", &[("100", 240)])];
        let sessions = vec![session("100", "2026-08-08T12:00:00+00:00", 120.0)];
        let offers = find_gaps(&snaps, &sessions, &HashSet::new());
        assert_eq!(offers.iter().map(|o| (o.at.as_str(), o.untracked_minutes)).collect::<Vec<_>>(), vec![("2026-08-15", 120.0)]);
    }

    #[test]
    fn find_gaps_play_after_the_days_snapshot_is_explained_once_when_the_store_reports_it() {
        let snaps = vec![snap("2026-10-15", &[("100", 100)]), snap("2026-10-16", &[("100", 181)]), snap("2026-10-17", &[("100", 282)])];
        let sessions = vec![session("100", "2026-10-16T19:04:00+00:00", 81.0), session("100", "2026-10-16T22:07:00+00:00", 101.0)];
        assert_eq!(find_gaps(&snaps, &sessions, &HashSet::new()), vec![]);
    }

    #[test]
    fn find_gaps_a_carried_surplus_explains_only_what_the_next_span_reports() {
        let snaps = vec![snap("2026-10-15", &[("100", 100)]), snap("2026-10-16", &[("100", 181)]), snap("2026-10-17", &[("100", 382)])];
        let sessions = vec![session("100", "2026-10-16T19:04:00+00:00", 81.0), session("100", "2026-10-16T22:07:00+00:00", 101.0)];
        let offers = find_gaps(&snaps, &sessions, &HashSet::new());
        assert_eq!(offers.iter().map(|o| (o.at.as_str(), o.untracked_minutes)).collect::<Vec<_>>(), vec![("2026-10-17", 100.0)]);
    }

    #[test]
    fn find_gaps_an_evening_after_each_days_snapshot_is_carried_through_two_spans_in_a_row() {
        let snaps = vec![snap("2026-10-15", &[("100", 100)]), snap("2026-10-16", &[("100", 100)]), snap("2026-10-17", &[("100", 160)]), snap("2026-10-18", &[("100", 220)])];
        let sessions = vec![session("100", "2026-10-16T20:00:00+00:00", 60.0), session("100", "2026-10-17T20:00:00+00:00", 60.0)];
        assert_eq!(find_gaps(&snaps, &sessions, &HashSet::new()), vec![]);
    }

    #[test]
    fn find_gaps_play_on_the_baseline_day_counts_for_the_first_interval() {
        let snaps = vec![snap("2026-08-01", &[("100", 0)]), snap("2026-08-08", &[("100", 120)])];
        let sessions = vec![session("100", "2026-08-01T12:00:00+00:00", 120.0)];
        assert_eq!(find_gaps(&snaps, &sessions, &HashSet::new()), vec![]);
    }

    #[test]
    fn find_gaps_below_threshold_is_not_offered() {
        let snaps = vec![snap("2026-08-01", &[("100", 0)]), snap("2026-08-08", &[("100", 20)])];
        assert_eq!(find_gaps(&snaps, &[], &HashSet::new()), vec![]);
    }

    #[test]
    fn find_gaps_ignores_stores_that_report_no_lifetime_playtime() {
        let snaps = vec![
            snap("2026-08-01", &[("gog:100", 0), ("epic:200", 0), ("itch:300", 0)]),
            snap("2026-08-08", &[("gog:100", 300), ("epic:200", 300), ("itch:300", 300)]),
        ];
        assert_eq!(find_gaps(&snaps, &[], &HashSet::new()), vec![]);
    }

    #[test]
    fn find_gaps_covers_xbox_where_openxbl_reported_minutes() {
        let snaps = vec![snap("2026-08-01", &[("xbox:100", 60)]), snap("2026-08-08", &[("xbox:100", 360)])];
        let offers = find_gaps(&snaps, &[], &HashSet::new());
        assert_eq!((offers.len(), offers[0].untracked_minutes), (1, 300.0));
    }

    #[test]
    fn find_gaps_shrinking_delta_is_ignored() {
        let snaps = vec![snap("2026-08-01", &[("100", 300)]), snap("2026-08-08", &[("100", 0)])];
        assert_eq!(find_gaps(&snaps, &[], &HashSet::new()), vec![]);
    }

    #[test]
    fn find_gaps_respects_dismissed() {
        let snaps = vec![snap("2026-08-01", &[("100", 0)]), snap("2026-08-08", &[("100", 180)])];
        let dismissed: HashSet<(String, String)> = [("100".to_string(), "2026-08-08".to_string())].into_iter().collect();
        assert_eq!(find_gaps(&snaps, &[], &dismissed), vec![]);
    }

    #[test]
    fn find_gaps_newest_first() {
        let snaps = vec![
            snap("2026-08-01", &[("100", 0)]),
            snap("2026-08-08", &[("100", 180)]),
            snap("2026-08-15", &[("100", 360)]),
        ];
        let offers = find_gaps(&snaps, &[], &HashSet::new());
        assert_eq!(offers.iter().map(|o| o.at.as_str()).collect::<Vec<_>>(), vec!["2026-08-15", "2026-08-08"]);
    }

    #[test]
    fn find_gaps_appid_missing_from_earlier_snapshot_is_skipped() {
        let snaps = vec![snap("2026-08-01", &[]), snap("2026-08-08", &[("100", 180)])];
        assert_eq!(find_gaps(&snaps, &[], &HashSet::new()), vec![]);
    }

    #[test]
    fn release_status_none_is_unknown() {
        let out = release_status(Lang::English, None, false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.category, "unknown");
        assert_eq!(out.days_until, None);
    }

    #[test]
    fn release_status_none_but_coming_soon_true_is_an_honest_coming_soon_not_unknown() {
        let out = release_status(Lang::English, None, true, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.label, "Coming soon");
        assert_eq!(out.category, "upcoming");
    }

    #[test]
    fn release_status_today_is_out_now() {
        let out = release_status(Lang::English, Some("Sep 25, 2026"), false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.label, "Out now");
        assert_eq!(out.category, "out_now");
    }

    #[test]
    fn release_status_past_date_is_out_now() {
        let out = release_status(Lang::English, Some("Apr 10, 2010"), false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.category, "out_now");
    }

    #[test]
    fn release_status_tomorrow() {
        let out = release_status(Lang::English, Some("Sep 26, 2026"), false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.label, "Out tomorrow");
        assert_eq!(out.category, "soon");
    }

    #[test]
    fn release_status_within_soon_window_shows_weekday() {
        // 2026-09-30 is a Wednesday, 5 days out.
        let out = release_status(Lang::English, Some("Sep 30, 2026"), false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.label, "Out Wednesday");
        assert_eq!(out.category, "soon");
        let de = release_status(Lang::German, Some("Sep 30, 2026"), false, crate::dateutil::parse_date("2026-09-25"));
        assert!(!de.label.contains("Wednesday"), "the weekday is translated: {}", de.label);
    }

    #[test]
    fn release_status_seven_days_is_still_the_soon_weekday_bucket() {
        // Boundary: RELEASE_SOON_DAYS = 7, so exactly 7 days out is the last day of the "soon" bucket.
        let out = release_status(Lang::English, Some("Oct 2, 2026"), false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.days_until, Some(7));
        assert_eq!(out.label, "Out Friday");
        assert_eq!(out.category, "soon");
    }

    #[test]
    fn release_status_eight_days_crosses_into_the_weeks_bucket() {
        // Boundary: one day past RELEASE_SOON_DAYS, ceil(8/7) = 2 weeks -- also pins that "weeks" is plural at the lower edge.
        let out = release_status(Lang::English, Some("Oct 3, 2026"), false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.days_until, Some(8));
        assert_eq!(out.label, "In 2 weeks");
        assert_eq!(out.category, "upcoming");
    }

    #[test]
    fn release_status_weeks_out() {
        // 19 days out -> ceil(19/7) = 3 weeks.
        let out = release_status(Lang::English, Some("Oct 14, 2026"), false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.label, "In 3 weeks");
        assert_eq!(out.category, "upcoming");
    }

    #[test]
    fn release_status_sixty_days_is_the_last_weeks_bucket_day() {
        // Boundary: the weeks bucket's own upper edge, ceil(60/7) = 9 weeks.
        let out = release_status(Lang::English, Some("Nov 24, 2026"), false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.days_until, Some(60));
        assert_eq!(out.label, "In 9 weeks");
        assert_eq!(out.category, "upcoming");
    }

    #[test]
    fn release_status_sixty_one_days_crosses_into_the_season_bucket() {
        // Boundary: one day past the weeks bucket's upper edge.
        let out = release_status(Lang::English, Some("Nov 25, 2026"), false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.days_until, Some(61));
        assert_eq!(out.label, "Late 2026");
        assert_eq!(out.category, "upcoming");
    }

    #[test]
    fn release_status_distant_date_gets_a_season_label() {
        let out = release_status(Lang::English, Some("Jan 1, 2027"), false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.label, "Early 2027");
        assert_eq!(out.category, "upcoming");
    }

    #[test]
    fn parse_steam_release_date_handles_the_real_apis_single_digit_day_format() {
        // Confirmed against a real appdetails response body (MOTH_V2_SPEC.md Phase 8 Done note): "Jul 9, 2013", not "09".
        assert_eq!(parse_steam_release_date("Jul 9, 2013"), Some(crate::dateutil::parse_date("2013-07-09")));
    }

    #[test]
    fn release_status_unparseable_text_is_shown_as_is_not_discarded() {
        let out = release_status(Lang::English, Some("Q1 2027"), true, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.label, "Q1 2027");
        assert_eq!(out.category, "upcoming");
        assert_eq!(out.days_until, None);
    }

    #[test]
    fn release_status_unparseable_text_with_coming_soon_false_is_out_now_not_upcoming() {
        // MOTH_V2_SPEC.md Phase 8 review: unparseable text used to be hardcoded to "upcoming", asserting a future release the code cannot know -- an already-released game with odd text (or Steam simply omitting coming_soon) must not render inside "Coming soon".
        let out = release_status(Lang::English, Some("To be announced"), false, crate::dateutil::parse_date("2026-09-25"));
        assert_eq!(out.label, "To be announced");
        assert_eq!(out.category, "out_now");
        assert_eq!(out.days_until, None);
    }

    #[test]
    fn wishlist_taste_match_pct_none_without_genre_data() {
        assert_eq!(wishlist_taste_match_pct(&HashMap::new(), &["RPG".to_string()]), None);
    }

    #[test]
    fn wishlist_taste_match_pct_none_without_game_genres() {
        let hours = HashMap::from([("RPG".to_string(), 40.0)]);
        assert_eq!(wishlist_taste_match_pct(&hours, &[]), None);
    }

    #[test]
    fn wishlist_taste_match_pct_shares_of_total() {
        let hours = HashMap::from([("RPG".to_string(), 30.0), ("Action".to_string(), 10.0), ("Puzzle".to_string(), 60.0)]);
        let out = wishlist_taste_match_pct(&hours, &["RPG".to_string()]).unwrap();
        assert_eq!(out, 30.0);
    }

    #[test]
    fn wishlist_taste_match_pct_sums_multiple_matching_genres_capped_at_100() {
        let hours = HashMap::from([("RPG".to_string(), 60.0), ("Action".to_string(), 60.0)]);
        let out = wishlist_taste_match_pct(&hours, &["RPG".to_string(), "Action".to_string()]).unwrap();
        assert_eq!(out, 100.0);
    }

    #[test]
    fn wishlist_taste_match_pct_ignores_genres_not_in_the_players_history() {
        let hours = HashMap::from([("RPG".to_string(), 40.0)]);
        let out = wishlist_taste_match_pct(&hours, &["Puzzle".to_string()]).unwrap();
        assert_eq!(out, 0.0);
    }


    // ---------- MOTH_V2_SPEC.md Phase 4 ----------

    #[test]
    fn apply_set_aside_overrides_when_not_replayed() {
        let d = |s: &str| crate::dateutil::parse_date(s);
        assert_eq!(apply_set_aside("playing".into(), Some(d("2026-09-01")), Some(d("2026-09-10"))), "stalled");
        assert_eq!(apply_set_aside("playing".into(), None, Some(d("2026-09-10"))), "stalled");
    }

    #[test]
    fn apply_set_aside_clears_after_replay() {
        let d = |s: &str| crate::dateutil::parse_date(s);
        // A session logged AFTER the set-aside date clears the override.
        assert_eq!(apply_set_aside("playing".into(), Some(d("2026-09-15")), Some(d("2026-09-10"))), "playing");
    }

    #[test]
    fn apply_set_aside_never_overrides_beaten_or_endless() {
        assert_eq!(apply_set_aside("beaten".into(), None, Some(crate::dateutil::parse_date("2026-09-10"))), "beaten");
        assert_eq!(apply_set_aside("endless".into(), None, Some(crate::dateutil::parse_date("2026-09-10"))), "endless");
    }

    #[test]
    fn apply_set_aside_noop_when_not_set_aside() {
        assert_eq!(apply_set_aside("playing".into(), None, None), "playing");
    }


    fn archetype_input(finished: usize, abandoned: usize, total_hours: f64, late_hours: f64, endless_hours: f64, median_session_minutes: Option<f64>, total_sessions: usize) -> ArchetypeInput {
        ArchetypeInput { finished, abandoned, total_hours, late_hours, endless_hours, median_session_minutes, total_sessions }
    }

    #[test]
    fn classify_archetype_none_below_min_sessions() {
        let input = archetype_input(2, 0, 10.0, 8.0, 0.0, Some(120.0), ARCHETYPE_MIN_SESSIONS - 1);
        assert!(classify_archetype(Lang::English, &input).is_none());
    }

    #[test]
    fn classify_archetype_none_with_zero_hours() {
        let input = archetype_input(0, 0, 0.0, 0.0, 0.0, None, 10);
        assert!(classify_archetype(Lang::English, &input).is_none());
    }

    #[test]
    fn classify_archetype_night_finisher_when_evening_heavy_and_finishing() {
        // All 20h after 21:00, 4 finished / 1 abandoned -- both the late share and the finish rate are high.
        let input = archetype_input(4, 1, 20.0, 20.0, 0.0, Some(70.0), 30);
        let out = classify_archetype(Lang::English, &input).unwrap();
        assert_eq!(out.name, "The Night Finisher");
        assert!(out.why.contains("100%"));
    }

    #[test]
    fn classify_archetype_collector_when_endless_dominates() {
        let input = archetype_input(0, 0, 30.0, 2.0, 27.0, Some(45.0), 20);
        let out = classify_archetype(Lang::English, &input).unwrap();
        assert_eq!(out.name, "The Collector");
    }

    #[test]
    fn classify_archetype_marathoner_for_long_median_sessions_with_no_other_strong_signal() {
        let input = archetype_input(0, 0, 10.0, 1.0, 0.0, Some(200.0), 10);
        let out = classify_archetype(Lang::English, &input).unwrap();
        assert_eq!(out.name, "The Marathoner");
        assert_eq!(out.rank, "Strong match this period");
    }

    #[test]
    fn classify_archetype_completionist_when_finishing_without_endless_hours() {
        let input = archetype_input(9, 1, 20.0, 2.0, 0.0, Some(30.0), 20);
        let out = classify_archetype(Lang::English, &input).unwrap();
        assert_eq!(out.name, "The Completionist");
    }

    #[test]
    fn classify_archetype_sprinter_for_short_median_sessions_with_no_other_strong_signal() {
        let input = archetype_input(0, 0, 10.0, 1.0, 0.0, Some(5.0), 10);
        let out = classify_archetype(Lang::English, &input).unwrap();
        assert_eq!(out.name, "The Sprinter");
    }

    // MOTH_V2_SPEC.md Phase 6 fix #2: a missing median must never let the Sprinter win on a fabricated 0.
    #[test]
    fn classify_archetype_sprinter_excluded_when_median_missing() {
        let input = archetype_input(0, 0, 10.0, 1.0, 0.0, None, 10);
        let out = classify_archetype(Lang::English, &input).unwrap();
        assert_ne!(out.name, "The Sprinter");
        assert_ne!(out.name, "The Marathoner");
        assert!(!out.why.contains("median"));
    }

    // Pins the fixed candidate order + fold's `>=` rule: equal scores resolve to the earlier candidate, every run.
    #[test]
    fn classify_archetype_tie_break_favors_earlier_candidate() {
        // Night Finisher and Completionist both score exactly finish_rate (evening_share=1.0, endless_share=0.0).
        let input = archetype_input(1, 0, 10.0, 10.0, 0.0, Some(60.0), 10);
        for _ in 0..5 {
            let out = classify_archetype(Lang::English, &input).unwrap();
            assert_eq!(out.name, "The Night Finisher");
        }
    }
}
