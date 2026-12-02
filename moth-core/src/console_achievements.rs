//! Console achievements (G4): PlayStation trophies and Xbox achievements in the `achievements.json`
//! shape the Steam and GOG entries use, so the card's achievements tab shows them unchanged. Pure: the
//! entry a fetched list becomes, and which titles a sync asks about.
//!
//! An entry is `{unlocked, total, fetched_at, history, list: [{id, unlocked, percent, name,
//! description, unlocked_on, kind}], source, ...}`. `percent` is the share of all players who have it
//! (PlayStation's `trophyEarnedRate`, Xbox's `rarity.currentPercentage`), `kind` the trophy grade.

use serde_json::{json, Map, Value};

/// One achievement or trophy as a console service reported it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Item {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub unlocked: bool,
    /// `YYYY-MM-DD`.
    pub unlocked_on: Option<String>,
    /// 0-100; `None` when the service gave none or an impossible one.
    pub percent: Option<f64>,
    /// PlayStation's grade: `bronze`, `silver`, `gold`, `platinum`.
    pub kind: Option<String>,
}

/// The day's point appended to an entry's history (one per day, the last count of that day wins).
pub fn push_history(existing: &[Value], today: &str, unlocked: usize) -> Vec<Value> {
    let mut history: Vec<Value> = existing.iter().filter(|h| h.get("at").and_then(Value::as_str) != Some(today)).cloned().collect();
    history.push(json!({"at": today, "unlocked": unlocked}));
    history
}

/// The entry a fetched list becomes. The history carries on from `old`; the fields in `KEEP` (a PlayStation
/// title's trophy-set link) are copied from `old` unless `extra` sets them.
pub fn entry(items: &[Item], old: Option<&Value>, today: &str, source: &str, extra: &[(&str, Value)]) -> Value {
    let unlocked = items.iter().filter(|i| i.unlocked).count();
    let list: Vec<Value> = items
        .iter()
        .map(|i| json!({"id": i.id, "unlocked": i.unlocked, "percent": i.percent.filter(|p| (0.0..=100.0).contains(p)), "name": i.name, "description": i.description, "unlocked_on": i.unlocked_on, "kind": i.kind}))
        .collect();
    let history = old.and_then(|o| o.get("history")).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut out = Map::new();
    if let Some(old) = old.and_then(Value::as_object) {
        for k in KEEP {
            if let Some(v) = old.get(*k) {
                out.insert((*k).into(), v.clone());
            }
        }
    }
    out.insert("unlocked".into(), json!(unlocked));
    out.insert("total".into(), json!(items.len()));
    out.insert("fetched_at".into(), json!(today));
    out.insert("list_fetched_at".into(), json!(today));
    out.insert("history".into(), Value::Array(push_history(&history, today, unlocked)));
    out.insert("list".into(), Value::Array(list));
    out.insert("source".into(), json!(source));
    for (k, v) in extra {
        out.insert((*k).into(), v.clone());
    }
    Value::Object(out)
}

/// Fields an entry keeps across fetches.
const KEEP: &[&str] = &["psn_set", "psn_set_checked"];

/// What a title's summary says, to decide whether its list is worth fetching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub appid: String,
    pub unlocked: u32,
    /// 0 when the summary does not say (Xbox's `totalAchievements` is often 0 on recent games).
    pub total: u32,
}

/// A list older than this is fetched again even if the counts did not move, for fresh percentages.
pub const REFRESH_DAYS: i64 = 30;

fn days_between(from: &str, to: &str) -> Option<i64> {
    let f = chrono::NaiveDate::parse_from_str(from, "%Y-%m-%d").ok()?;
    let t = chrono::NaiveDate::parse_from_str(to, "%Y-%m-%d").ok()?;
    Some((t - f).num_days())
}

/// The titles whose list a sync fetches, in the order given, at most `cap`: those with no list yet, whose
/// counts moved since the stored list, or whose list is `REFRESH_DAYS` old. A title whose list was
/// fetched today is never asked twice, so a failed or capped pass carries on next time instead of
/// starting over. `doc` is `achievements.json`.
pub fn due(candidates: &[Candidate], doc: &Map<String, Value>, today: &str, cap: usize) -> Vec<String> {
    candidates
        .iter()
        .filter(|c| {
            let Some(old) = doc.get(&c.appid) else { return true };
            let listed = old.get("list").and_then(Value::as_array).filter(|l| !l.is_empty());
            let fetched = old.get("list_fetched_at").and_then(Value::as_str);
            if fetched == Some(today) {
                return false;
            }
            let Some(list) = listed else { return true };
            let stored_unlocked = list.iter().filter(|i| i.get("unlocked").and_then(Value::as_bool) == Some(true)).count() as u32;
            let moved = stored_unlocked != c.unlocked || (c.total > 0 && list.len() as u32 != c.total);
            moved || fetched.and_then(|f| days_between(f, today)).is_none_or(|d| d >= REFRESH_DAYS)
        })
        .take(cap)
        .map(|c| c.appid.clone())
        .collect()
}

/// A percentage from a number or a numeric string, kept only inside 0-100.
pub fn percent(v: Option<&Value>) -> Option<f64> {
    let n = match v? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    (n.is_finite() && (0.0..=100.0).contains(&n)).then_some(n)
}

/// The day of an ISO 8601 time, when it is a real one (Xbox writes `0001-01-01T…` for "never").
pub fn day_of(v: Option<&Value>) -> Option<String> {
    let t = chrono::DateTime::parse_from_rfc3339(v?.as_str()?).ok()?;
    let d = t.date_naive();
    (chrono::Datelike::year(&d) >= 2000).then(|| d.format("%Y-%m-%d").to_string())
}

/// Short text from the service: trimmed, without control characters, at most `max` characters.
pub fn text(v: Option<&Value>, max: usize) -> Option<String> {
    let s: String = v?.as_str()?.chars().filter(|c| !c.is_control()).take(max).collect();
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, unlocked: bool) -> Item {
        Item { id: id.into(), unlocked, ..Default::default() }
    }

    #[test]
    fn an_entry_has_the_shared_shape_and_carries_the_history_and_the_link_on() {
        let old = json!({"history": [{"at": "2026-11-01", "unlocked": 1}], "psn_set": {"id": "NPWR1_00"}, "list": []});
        let mut a = item("1", true);
        a.percent = Some(12.5);
        a.unlocked_on = Some("2026-11-10".into());
        let mut b = item("2", false);
        b.percent = Some(250.0);
        let e = entry(&[a, b], Some(&old), "2026-11-14", "playstation", &[]);
        assert_eq!((e["unlocked"].as_u64(), e["total"].as_u64()), (Some(1), Some(2)));
        assert_eq!(e["history"].as_array().unwrap().len(), 2);
        assert_eq!(e["psn_set"]["id"], "NPWR1_00");
        assert_eq!(e["list"][1]["percent"], Value::Null, "an impossible percentage is dropped");
        let stored = crate::achievements::parse_list(&e);
        assert_eq!(stored.len(), 2);
        assert_eq!((stored[0].unlocked, stored[0].percent, stored[0].unlocked_on.map(|d| d.to_string())), (true, Some(12.5), Some("2026-11-10".into())));
    }

    #[test]
    fn only_titles_without_a_list_with_moved_counts_or_an_old_list_are_due_and_never_twice_a_day() {
        let doc: Map<String, Value> = serde_json::from_value(json!({
            "same": {"list": [{"id": "1", "unlocked": true}, {"id": "2", "unlocked": false}], "list_fetched_at": "2026-11-10"},
            "moved": {"list": [{"id": "1", "unlocked": false}], "list_fetched_at": "2026-11-10"},
            "old": {"list": [{"id": "1", "unlocked": true}], "list_fetched_at": "2026-09-01"},
            "today": {"list": [], "list_fetched_at": "2026-11-14"},
            "counts_only": {"unlocked": 3, "total": 10, "list": []}
        }))
        .unwrap();
        let c = |appid: &str, unlocked, total| Candidate { appid: appid.into(), unlocked, total };
        let all = [c("same", 1, 2), c("moved", 1, 1), c("old", 1, 1), c("today", 4, 9), c("counts_only", 3, 10), c("new", 0, 5)];
        assert_eq!(due(&all, &doc, "2026-11-14", 10), ["moved", "old", "counts_only", "new"]);
        assert_eq!(due(&all, &doc, "2026-11-14", 2), ["moved", "old"], "capped");
        assert_eq!(due(&[c("same", 1, 3)], &doc, "2026-11-14", 10), ["same"], "a known total that differs");
        assert!(due(&[c("same", 1, 0)], &doc, "2026-11-14", 10).is_empty(), "an unknown total is not a change");
    }

    #[test]
    fn percentages_days_and_text_are_read_defensively() {
        assert_eq!(percent(Some(&json!("4.6"))), Some(4.6));
        assert_eq!(percent(Some(&json!(51))), Some(51.0));
        for bad in [json!("x"), json!(-1), json!(101), json!(null), json!([1])] {
            assert_eq!(percent(Some(&bad)), None, "{bad}");
        }
        assert_eq!(day_of(Some(&json!("2015-10-26T18:11:03.6689508Z"))).as_deref(), Some("2015-10-26"));
        assert_eq!(day_of(Some(&json!("0001-01-01T00:00:00.0000000Z"))), None);
        assert_eq!(day_of(Some(&json!("yesterday"))), None);
        assert_eq!(text(Some(&json!("  A\u{0007}B  ")), 10).as_deref(), Some("AB"));
        assert_eq!(text(Some(&json!("abcdef")), 3).as_deref(), Some("abc"));
        assert_eq!(text(Some(&json!("   ")), 3), None);
    }
}
