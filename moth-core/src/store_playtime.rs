//! Lifetime play time as GOG's and Epic's playtime services answer it, turned into minutes per
//! Moth appid. Plain data in, plain data out; the HTTP calls live in `src-tauri/src/store_playtime.rs`.
//! See src-tauri/README.md "GOG and Epic play time".

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::stores::Store;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlaytimeReport {
    pub received: usize,
    pub mapped: usize,
    pub dropped: usize,
    pub collisions: usize,
    pub minutes: i64,
}

impl PlaytimeReport {
    /// A line with counts only: no id, token or body ever reaches it.
    pub fn log_line(&self, store: Store) -> String {
        let hours = (self.minutes as f64 / 6.0).round() / 10.0;
        let unit = if store == Store::Gog { "; GOG unit assumed minutes" } else { "" };
        format!("playtime: {} rows received, {} mapped, {} dropped, {} duplicates, {hours} h in total{unit}", self.received, self.mapped, self.dropped, self.collisions)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Playtime {
    /// Minutes by appid (`epic:<catalogItemId>`, `gog:<id>`); only games with time on them.
    pub minutes: HashMap<String, i64>,
    pub report: PlaytimeReport,
}

/// The most a store may report for one game, in minutes (the same bound PSN and Xbox use).
pub const MAX_LIFETIME_MINUTES: i64 = crate::psn::MAX_LIFETIME_MINUTES;

/// A non-negative whole number no larger than `max`: a negative, fractional, huge or unit-mixed
/// value (milliseconds read as seconds) is not believed.
fn whole_up_to(v: &Value, max: i64) -> Option<i64> {
    v.as_i64().filter(|n| (0..=max).contains(n))
}

fn sum(values: impl Iterator<Item = i64>) -> i64 {
    values.fold(0, i64::saturating_add)
}

fn keep_longest(minutes: &mut HashMap<String, i64>, appid: String, m: i64, report: &mut PlaytimeReport) {
    match minutes.get_mut(&appid) {
        Some(old) => {
            report.collisions += 1;
            *old = (*old).max(m);
        }
        None => {
            minutes.insert(appid, m);
        }
    }
}

fn finish(mut p: Playtime) -> Playtime {
    p.report.mapped = p.minutes.len();
    p.report.minutes = sum(p.minutes.values().copied());
    p
}

/// Epic's `playtime/account/{id}/all` answer: a bare array of `{accountId, artifactId, totalTime}`,
/// `totalTime` in whole seconds. `artifactId` is the library record's `appName`, so `app_names`
/// maps appName to catalogItemId. Rows for other accounts, unknown artifacts (Fortnite, engine
/// tooling) and totals that are negative, not whole numbers or past `MAX_LIFETIME_MINUTES` (a unit mix-up) are dropped,
/// which keeps that title's stored minutes.
pub fn epic_playtime(body: &Value, account_id: &str, app_names: &HashMap<String, String>) -> Result<Playtime, String> {
    let rows = body.as_array().ok_or("the answer was not a list")?;
    let mut out = Playtime::default();
    out.report.received = rows.len();
    for row in rows {
        let ours = row.get("accountId").and_then(Value::as_str).is_none_or(|a| a == account_id);
        let seconds = row.get("totalTime").and_then(|v| whole_up_to(v, MAX_LIFETIME_MINUTES * 60));
        let item = row.get("artifactId").and_then(Value::as_str).and_then(|a| app_names.get(a));
        match (ours, seconds, item) {
            (true, Some(s), Some(item)) => keep_longest(&mut out.minutes, Store::Epic.appid(item), (s + 30) / 60, &mut out.report),
            _ => out.report.dropped += 1,
        }
    }
    out.minutes.retain(|_, m| *m > 0);
    Ok(finish(out))
}

fn gog_game_id(v: &Value) -> Option<String> {
    let id = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

/// GOG's bulk `users/{id}/sessions` answer: `{"game_time": [{"game_id", "time_sum"}]}`, `time_sum` in
/// minutes. Ids that are not plain numbers or not in `owned` (appids as `gog:<id>`) are dropped.
pub fn gog_playtime(body: &Value, owned: &HashSet<String>) -> Result<Playtime, String> {
    let rows = body.get("game_time").and_then(Value::as_array).ok_or("the answer had no game list")?;
    let mut out = Playtime::default();
    out.report.received = rows.len();
    for row in rows {
        let id = row.get("game_id").and_then(gog_game_id).map(|id| Store::Gog.appid(&id)).filter(|a| owned.contains(a));
        match (id, row.get("time_sum").and_then(|v| whole_up_to(v, MAX_LIFETIME_MINUTES))) {
            (Some(appid), Some(m)) => keep_longest(&mut out.minutes, appid, m, &mut out.report),
            _ => out.report.dropped += 1,
        }
    }
    out.minutes.retain(|_, m| *m > 0);
    Ok(finish(out))
}

/// GOG's per-game `games/{id}/users/{id}/sessions` answer: `{"time_sum": N}` minutes.
pub fn gog_game_minutes(body: &Value) -> Option<i64> {
    body.get("time_sum").and_then(|v| whole_up_to(v, MAX_LIFETIME_MINUTES))
}

/// Builds the result from per-game answers (the fallback when the bulk call is missing).
pub fn gog_from_games(answers: &[(String, i64)]) -> Playtime {
    let mut out = Playtime::default();
    out.report.received = answers.len();
    for (appid, m) in answers {
        if (1..=MAX_LIFETIME_MINUTES).contains(m) {
            keep_longest(&mut out.minutes, appid.clone(), *m, &mut out.report);
        }
    }
    finish(out)
}

/// (Keyless Steam only: Xbox counts a title only when OpenXBL answered it with an explicit 0.) The listed games an answer that does carry hours leaves without any: the store omits an unplayed game's minutes, so
/// with a game that has no saved minutes and no recorded session they read as a measured 0 and a first untracked play is offered. Nothing when no listed game
/// carried hours (hidden, or a store that reports none), for a game with saved minutes or a session Moth recorded (the store may only lag), and for GOG and Epic (a first play after 0 is ignored there).
pub fn unplayed_unreported(listed: &HashSet<String>, measured: &HashSet<String>, has_play: impl Fn(&str) -> bool) -> HashSet<String> {
    if !listed.iter().any(|a| measured.contains(a)) {
        return HashSet::new();
    }
    listed.iter().filter(|a| !measured.contains(*a) && !has_play(a) && !crate::stores::zero_means_unasked(a)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn names() -> HashMap<String, String> {
        [("Sugar", "item1"), ("SugarAlt", "item1"), ("Other", "item2")].map(|(a, b)| (a.to_string(), b.to_string())).into()
    }

    #[test]
    fn epic_seconds_become_minutes_on_the_catalog_items_appid() {
        let body = json!([{"accountId": "me", "artifactId": "Sugar", "totalTime": 3630}, {"accountId": "me", "artifactId": "Fortnite", "totalTime": 99999}]);
        let p = epic_playtime(&body, "me", &names()).unwrap();
        assert_eq!(p.minutes, HashMap::from([("epic:item1".to_string(), 61)]));
        assert_eq!((p.report.received, p.report.mapped, p.report.dropped, p.report.minutes), (2, 1, 1, 61));
    }

    #[test]
    fn epic_duplicates_take_the_longest_and_are_counted() {
        let body = json!([{"artifactId": "Sugar", "totalTime": 600}, {"artifactId": "SugarAlt", "totalTime": 1200}]);
        let p = epic_playtime(&body, "me", &names()).unwrap();
        assert_eq!((p.minutes["epic:item1"], p.report.collisions), (20, 1));
    }

    #[test]
    fn epic_rejects_other_accounts_negative_and_fractional_totals() {
        let body = json!([
            {"accountId": "someone", "artifactId": "Sugar", "totalTime": 600},
            {"accountId": "me", "artifactId": "Other", "totalTime": -5},
            {"accountId": "me", "artifactId": "Other", "totalTime": 12.5},
            {"accountId": "me", "artifactId": "Other", "totalTime": "600"},
        ]);
        let p = epic_playtime(&body, "me", &names()).unwrap();
        assert!(p.minutes.is_empty());
        assert_eq!(p.report.dropped, 4);
    }

    #[test]
    fn epic_non_list_answers_are_errors() {
        assert!(epic_playtime(&json!({"error": "x"}), "me", &names()).is_err());
        assert_eq!(epic_playtime(&json!([]), "me", &names()).unwrap().minutes.len(), 0);
    }

    fn owned() -> HashSet<String> {
        ["gog:10", "gog:20", "gog:30"].map(String::from).into()
    }

    #[test]
    fn gog_minutes_map_to_owned_games_only() {
        let body = json!({"total_sum": 500, "game_time": [{"game_id": "10", "time_sum": 300}, {"game_id": 20, "time_sum": 60}, {"game_id": "99", "time_sum": 40}, {"game_id": "abc", "time_sum": 5}, {"game_id": "30", "time_sum": 0}]});
        let p = gog_playtime(&body, &owned()).unwrap();
        assert_eq!(p.minutes, HashMap::from([("gog:10".to_string(), 300), ("gog:20".to_string(), 60)]));
        assert_eq!((p.report.received, p.report.dropped, p.report.minutes), (5, 2, 360));
    }

    #[test]
    fn gog_empty_game_time_is_a_successful_nothing() {
        let p = gog_playtime(&json!({"total_sum": 0, "game_time": []}), &owned()).unwrap();
        assert!(p.minutes.is_empty());
        assert!(gog_playtime(&json!({"nope": 1}), &owned()).is_err());
    }

    #[test]
    fn gog_per_game_answers_read_time_sum() {
        assert_eq!((gog_game_minutes(&json!({"time_sum": 42})), gog_game_minutes(&json!({"time_sum": -1})), gog_game_minutes(&json!({}))), (Some(42), None, None));
        let p = gog_from_games(&[("gog:10".into(), 42), ("gog:20".into(), 0)]);
        assert_eq!(p.minutes, HashMap::from([("gog:10".to_string(), 42)]));
    }

    #[test]
    fn the_log_line_has_counts_and_the_unit_note_only() {
        let report = PlaytimeReport { received: 3, mapped: 2, dropped: 1, collisions: 0, minutes: 135 };
        assert_eq!(report.log_line(Store::Gog), "playtime: 3 rows received, 2 mapped, 1 dropped, 0 duplicates, 2.3 h in total; GOG unit assumed minutes");
        assert!(!report.log_line(Store::Epic).contains("unit"));
    }

    #[test]
    fn absurd_totals_are_dropped_not_overflowed_or_wrapped() {
        let limit = MAX_LIFETIME_MINUTES * 60;
        let body = json!([
            {"artifactId": "Sugar", "totalTime": i64::MAX},
            {"artifactId": "Other", "totalTime": 1_700_000_000_000i64},
            {"artifactId": "SugarAlt", "totalTime": limit + 1},
        ]);
        let p = epic_playtime(&body, "me", &names()).unwrap();
        assert!(p.minutes.is_empty());
        assert_eq!(p.report.dropped, 3);
        let edge = epic_playtime(&json!([{"artifactId": "Other", "totalTime": limit}]), "me", &names()).unwrap();
        assert_eq!(edge.minutes["epic:item2"], MAX_LIFETIME_MINUTES);

        let gog = json!({"game_time": [{"game_id": "10", "time_sum": i64::MAX}, {"game_id": "20", "time_sum": MAX_LIFETIME_MINUTES + 1}, {"game_id": "30", "time_sum": 5}]});
        let p = gog_playtime(&gog, &owned()).unwrap();
        assert_eq!((p.minutes.len(), p.report.dropped, p.report.minutes), (1, 2, 5));
        assert_eq!(gog_game_minutes(&json!({"time_sum": i64::MAX})), None);
        assert!(!gog_from_games(&[("gog:10".into(), i64::MAX), ("gog:20".into(), 7)]).minutes.contains_key("gog:10"));
    }

    #[test]
    fn totals_add_up_without_overflowing() {
        assert_eq!(sum([i64::MAX, 5].into_iter()), i64::MAX);
    }
}

#[cfg(test)]
mod unplayed_tests {
    use super::*;

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_game_without_hours_beside_games_with_hours_is_unplayed_unless_it_has_play_or_is_gog_or_epic() {
        let listed = set(&["1", "2", "3", "gog:4", "epic:5"]);
        let out = unplayed_unreported(&listed, &set(&["1"]), |a| a == "3");
        assert_eq!(out, set(&["2"]));
    }

    #[test]
    fn nothing_is_unplayed_when_no_listed_game_carried_hours() {
        assert!(unplayed_unreported(&set(&["1", "2"]), &set(&[]), |_| false).is_empty());
        assert!(unplayed_unreported(&set(&["1", "2"]), &set(&["9"]), |_| false).is_empty());
    }
}
