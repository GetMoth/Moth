use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use serde_json::{json, Value};

use crate::fetch::{self, RateLimited};
use crate::repo::OwnedGame;
use crate::sync_control::Gate;

pub struct DlcSummary {
    pub checked: usize,
    pub failed: usize,
}

/// Release dates of the DLC Steam lists for the games in `owned`, kept in `dlc_releases.json`
/// ({dlc appid: {parent, name, date, coming_soon, fetched_at}}). DLC the user already holds or has
/// wishlisted (`known`) is skipped: those have their own rows. A date is asked again daily while it is
/// ahead; one that is out, or that Steam has no date for, is never asked again. Parents the user played
/// most come first, failures wait as in `fetch_appdetails_cache`, and a 429 ends the batch.
pub fn fetch_dlc_releases(data_dir: &Path, owned: &HashMap<String, OwnedGame>, known: &HashSet<String>, limit: Option<usize>, gate: &Gate) -> Result<DlcSummary> {
    fetch_dlc_releases_at(fetch::STEAM_STORE, fetch::APPDETAILS_PACE, chrono::Local::now(), data_dir, owned, known, limit, gate)
}

#[allow(clippy::too_many_arguments)]
fn fetch_dlc_releases_at(
    base: &str,
    pace: Duration,
    now: chrono::DateTime<chrono::Local>,
    data_dir: &Path,
    owned: &HashMap<String, OwnedGame>,
    known: &HashSet<String>,
    limit: Option<usize>,
    gate: &Gate,
) -> Result<DlcSummary> {
    let (genres_path, dlc_path, failures_path) = (data_dir.join("genres.json"), data_dir.join("dlc_releases.json"), data_dir.join("appdetails_failures.json"));
    let read = |p: &Path| -> Result<serde_json::Map<String, Value>> { Ok(crate::json_io::read_json(p)?.as_object().cloned().unwrap_or_default()) };
    let (genres, mut dlc, mut failures) = (read(&genres_path)?, read(&dlc_path)?, read(&failures_path)?);

    let today_date = now.date_naive();
    let today = today_date.to_string();
    let paused = failures.get("paused_until").and_then(Value::as_str).and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).is_some_and(|t| t > now);
    let mut parents: Vec<(&String, &OwnedGame)> = owned.iter().filter(|(id, _)| !id.contains(':')).collect();
    parents.sort_by(|a, b| b.1.playtime_minutes.cmp(&a.1.playtime_minutes).then_with(|| a.0.cmp(b.0)));

    let mut pending: Vec<(String, &String)> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for (parent, _) in &parents {
        let ids = genres.get(parent.as_str()).and_then(|e| e.get("dlc")).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
        for id in ids {
            if known.contains(id) || owned.contains_key(id) || !seen.insert(id) {
                continue;
            }
            let settled = dlc.get(id).and_then(|e| e.get("settled")).and_then(Value::as_bool) == Some(true);
            if !settled && fetch::needs_release_date_fetch(id, &dlc, &today) && fetch::waiting_until(&failures, id).is_none_or(|day| day <= today) {
                pending.push((id.to_string(), parent));
            }
        }
    }
    if let Some(limit) = limit {
        pending.truncate(limit);
    }
    if paused {
        pending.clear();
    }

    let client = reqwest::blocking::Client::new();
    let (mut checked, mut failed, mut first) = (0, 0, true);
    for (id, parent) in &pending {
        if gate.check().is_err() {
            break;
        }
        if !first && !pace.is_zero() {
            std::thread::sleep(pace);
        }
        first = false;
        match fetch::fetch_appdetails(&client, base, id) {
            Ok(data) => {
                let release = fetch::extract_release_date(&data);
                let name = data.get("name").and_then(Value::as_str).unwrap_or(id.as_str());
                let (date, coming_soon) = release.clone().unwrap_or_default();
                dlc.insert(id.clone(), json!({"parent": parent, "name": name, "date": date, "coming_soon": coming_soon, "fetched_at": today, "settled": release.is_none()}));
                if let Some(apps) = failures.get_mut("apps").and_then(Value::as_object_mut) {
                    apps.remove(id.as_str());
                }
                checked += 1;
            }
            Err(e) => {
                if let Some(limited) = e.downcast_ref::<RateLimited>() {
                    log::warn!("DLC lookups paused: Steam answered 429");
                    let until = now.with_timezone(&chrono::Utc) + chrono::Duration::seconds(limited.pause_secs as i64);
                    failures.insert("paused_until".to_string(), json!(until.to_rfc3339()));
                    break;
                }
                log::warn!("DLC lookup failed for {id}: {e}");
                fetch::note_failure(&mut failures, id, today_date);
                failed += 1;
            }
        }
    }
    if !gate.wiping() {
        crate::json_io::write_json(&dlc_path, &Value::Object(dlc))?;
        crate::json_io::write_json(&failures_path, &Value::Object(failures))?;
    }
    Ok(DlcSummary { checked, failed })
}

/// The DLC with a calendar date, for the radar. `name_of` gives the library name of a parent and `None`
/// for one that is gone or hidden; DLC that is itself in the library (owned or wishlisted) has its own row.
pub fn upcoming(data_dir: &Path, name_of: &dyn Fn(&str) -> Option<String>, in_library: &dyn Fn(&str) -> bool, today: chrono::NaiveDate) -> Result<Vec<moth_core::tonight_view::DlcIn>> {
    let doc = crate::json_io::read_json(&data_dir.join("dlc_releases.json"))?;
    let Some(map) = doc.as_object() else { return Ok(Vec::new()) };
    let mut rows: Vec<moth_core::tonight_view::DlcIn> = map
        .iter()
        .filter(|(id, _)| !in_library(id))
        .filter_map(|(id, e)| {
            let day = moth_core::planner::parse_steam_release_date(e.get("date")?.as_str()?)?;
            let parent = e.get("parent")?.as_str()?;
            Some(moth_core::tonight_view::DlcIn {
                appid: id.clone(),
                name: e.get("name")?.as_str()?.to_string(),
                parent_appid: parent.to_string(),
                parent_name: name_of(parent)?,
                release_in_days: (day - today).num_days(),
            })
        })
        .collect();
    rows.sort_by(|a, b| a.release_in_days.cmp(&b.release_in_days).then_with(|| a.name.cmp(&b.name)));
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("moth-dlc-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn at(day: &str) -> chrono::DateTime<chrono::Local> {
        use chrono::TimeZone;
        let d = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap();
        chrono::Local.from_local_datetime(&d.and_hms_opt(9, 0, 0).unwrap()).unwrap()
    }

    fn appid_of(target: &str) -> String {
        target.split("appids=").nth(1).unwrap().split('&').next().unwrap().to_string()
    }

    fn answer(id: &str) -> (u16, String) {
        let release = match id {
            "11" => json!({"coming_soon": true, "date": "Mar 12, 2027"}),
            "12" => json!({"coming_soon": false, "date": "Jan 5, 2020"}),
            _ => return (200, json!({id: {"success": true, "data": {"steam_appid": id.parse::<u64>().unwrap(), "name": format!("DLC {id}")}}}).to_string()),
        };
        (200, json!({id: {"success": true, "data": {"steam_appid": id.parse::<u64>().unwrap(), "name": format!("DLC {id}"), "release_date": release}}}).to_string())
    }

    fn setup(d: &Path) -> HashMap<String, OwnedGame> {
        std::fs::write(d.join("genres.json"), json!({"1": {"dlc": ["11", "12", "13", "14", "15"]}}).to_string()).unwrap();
        HashMap::from([("1".to_string(), OwnedGame { name: "Parent".into(), playtime_minutes: 60, installed: None }), ("14".to_string(), OwnedGame { name: "Owned DLC".into(), playtime_minutes: 0, installed: None })])
    }

    #[test]
    fn records_dates_skips_owned_and_wishlisted_dlc_and_asks_only_for_what_can_still_change() {
        let d = dir("run");
        let owned = setup(&d);
        let known = HashSet::from(["15".to_string()]);
        let stub = crate::stub_http::serve(|t| answer(&appid_of(t)));
        let run = |day: &str| fetch_dlc_releases_at(&stub.base, Duration::ZERO, at(day), &d, &owned, &known, None, &Gate::default()).unwrap();
        assert_eq!(run("2026-11-08").checked, 3, "11, 12 and 13; 14 is owned and 15 is wishlisted");
        let doc: Value = crate::json_io::read_json(&d.join("dlc_releases.json")).unwrap();
        assert_eq!((doc["11"]["name"].as_str(), doc["11"]["parent"].as_str(), doc["11"]["date"].as_str()), (Some("DLC 11"), Some("1"), Some("Mar 12, 2027")));
        assert_eq!(run("2026-11-08").checked, 0, "same day: nothing is asked again");
        assert_eq!(run("2026-11-09").checked, 1, "only the upcoming date is asked again; the released and the dateless are settled");
        assert_eq!((stub.count("appids=11"), stub.count("appids=12"), stub.count("appids=13"), stub.count("appids=14")), (2, 1, 1, 0));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn upcoming_keeps_dated_dlc_of_known_parents_and_drops_library_entries() {
        let d = dir("upcoming");
        std::fs::write(
            d.join("dlc_releases.json"),
            json!({
                "11": {"parent": "1", "name": "Expansion", "date": "Mar 12, 2027"},
                "12": {"parent": "1", "name": "Wishlisted", "date": "Mar 13, 2027"},
                "13": {"parent": "9", "name": "Orphan", "date": "Mar 14, 2027"},
                "14": {"parent": "1", "name": "Undated", "date": "Q1 2027"}
            })
            .to_string(),
        )
        .unwrap();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let rows = upcoming(&d, &|p| (p == "1").then(|| "Parent".to_string()), &|id| id == "12", today).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].name.as_str(), rows[0].parent_name.as_str(), rows[0].release_in_days), ("Expansion", "Parent", 124));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_failure_waits_and_a_limit_caps_the_batch() {
        let d = dir("fail");
        let owned = setup(&d);
        let stub = crate::stub_http::serve(|t| if appid_of(t) == "11" { (500, String::new()) } else { answer(&appid_of(t)) });
        let first = fetch_dlc_releases_at(&stub.base, Duration::ZERO, at("2026-11-08"), &d, &owned, &HashSet::new(), Some(2), &Gate::default()).unwrap();
        assert_eq!((first.checked, first.failed), (1, 1));
        let again = fetch_dlc_releases_at(&stub.base, Duration::ZERO, at("2026-11-08"), &d, &owned, &HashSet::new(), None, &Gate::default()).unwrap();
        assert_eq!((again.checked, again.failed), (2, 0), "11 waits until tomorrow; 13 and 15 are left");
        assert_eq!(stub.count("appids=11"), 1);
        std::fs::remove_dir_all(&d).ok();
    }
}
