//! Genres, themes, play modes and systems for Steam, GOG and Epic games from GOG's GamesDB (Phase 12h),
//! cached in `game_tags.json` beside `genres.json`. Each sync asks for at most `PER_RUN` games not yet
//! asked, most played first, through the same allow-listed client as the covers; a game the GamesDB
//! doesn't know is asked again after `RETRY_NONE_DAYS`. A busy or unreachable server ends the run
//! early and nothing is marked. The words are folded into the Library's labels in `moth_core::game_tags`.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use chrono::NaiveDate;
use moth_core::art_sources::GOG_GAMESDB;
use moth_core::game_tags::{gamesdb_release_url, parse_gamesdb, GamesDbTags};
use serde_json::{json, Value};

use crate::art_net::{Fetcher, Reply, Want};
use crate::json_io::{read_json, write_json};
use crate::repo::OwnedGame;
use crate::sync_control::Gate;

pub const FILE: &str = "game_tags.json";
/// Games asked per sync, so a big library fills in over a few syncs instead of holding one up.
pub const PER_RUN: usize = 300;
const RETRY_NONE_DAYS: i64 = 30;
const PACE: Duration = Duration::from_millis(150);

/// Genres Lutris.net listed for games, by appid, kept from the cover lookups' answers (no request of
/// their own): the fallback for a game the GamesDB has no record of.
pub const LUTRIS_FILE: &str = "lutris_genres.json";

/// Every cached record, by appid. Games the GamesDB doesn't know are left out, unless Lutris.net
/// listed genres for them: then those are the record's genres (no themes, modes or systems).
pub fn read(data_dir: &Path) -> Result<HashMap<String, GamesDbTags>> {
    let doc = read_json(&data_dir.join(FILE))?;
    let list = |e: &Value, k: &str| -> Vec<String> { e.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
    let mut out: HashMap<String, GamesDbTags> = doc
        .as_object()
        .map(|obj| {
            obj.iter()
                .filter(|(_, e)| e.get("none").is_none())
                .map(|(appid, e)| (appid.clone(), GamesDbTags { genres: list(e, "genres"), themes: list(e, "themes"), modes: list(e, "modes"), os: list(e, "os") }))
                .collect()
        })
        .unwrap_or_default();
    let lutris = read_json(&data_dir.join(LUTRIS_FILE)).unwrap_or_default();
    for (appid, genres) in lutris.as_object().into_iter().flatten() {
        let genres: Vec<String> = genres.as_array().into_iter().flatten().filter_map(|g| g.as_str().map(String::from)).collect();
        if !genres.is_empty() && !out.contains_key(appid) {
            out.insert(appid.clone(), GamesDbTags { genres, ..Default::default() });
        }
    }
    Ok(out)
}

/// Keeps the genres a Lutris.net answer listed for `appid`. An empty list changes nothing, so a later
/// answer without genres never loses the ones already kept. A failed write is logged and ignored.
pub fn remember_lutris(data_dir: &Path, appid: &str, genres: &[String]) {
    if genres.is_empty() {
        return;
    }
    let path = data_dir.join(LUTRIS_FILE);
    let mut doc = read_json(&path).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    if doc.get(appid) == Some(&json!(genres)) {
        return;
    }
    doc.insert(appid.to_string(), json!(genres));
    if let Err(e) = write_json(&path, &Value::Object(doc)) {
        log::warn!("lutris genres not saved reason={}", moth_core::diag_log::value(&e.to_string()));
    }
}

/// Whether to ask for this game: never asked, or not known there and last asked a while ago.
fn due(entry: Option<&Value>, today: NaiveDate) -> bool {
    let Some(e) = entry else { return true };
    if e.get("none").is_none() {
        return false;
    }
    let asked = e.get("fetched_at").and_then(Value::as_str).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    asked.is_none_or(|d| (today - d).num_days() >= RETRY_NONE_DAYS)
}

fn record(tags: &GamesDbTags, today: NaiveDate) -> Value {
    json!({"genres": tags.genres, "themes": tags.themes, "modes": tags.modes, "os": tags.os, "fetched_at": today.to_string()})
}

pub struct TagsRun<'a> {
    pub fetcher: &'a dyn Fetcher,
    pub base: &'a str,
    pub gate: &'a Gate,
    pub today: NaiveDate,
    pub limit: usize,
    pub pace: Duration,
}

/// Asks the GamesDB for the games due, most played first. Answers how many were asked.
pub fn fetch_cache(run: &TagsRun, data_dir: &Path, games: &HashMap<String, OwnedGame>) -> Result<usize> {
    let path = data_dir.join(FILE);
    let mut store = read_json(&path)?.as_object().cloned().unwrap_or_default();
    let mut pending: Vec<(&String, &OwnedGame, String)> =
        games.iter().filter(|(appid, _)| due(store.get(*appid), run.today)).filter_map(|(appid, g)| gamesdb_release_url(run.base, appid).map(|url| (appid, g, url))).collect();
    pending.sort_by(|a, b| b.1.playtime_minutes.cmp(&a.1.playtime_minutes).then_with(|| a.0.cmp(b.0)));
    pending.truncate(run.limit);
    let mut asked = 0;
    for (appid, _, url) in pending {
        if run.gate.check().is_err() {
            break;
        }
        let entry = match run.fetcher.get(&url, Want::Json) {
            Reply::Transient => break,
            Reply::NotFound | Reply::Declined | Reply::Unusable => json!({"none": true, "fetched_at": run.today.to_string()}),
            Reply::Body(bytes) => match std::str::from_utf8(&bytes).ok().and_then(parse_gamesdb) {
                Some(tags) => record(&tags, run.today),
                None => json!({"none": true, "fetched_at": run.today.to_string()}),
            },
        };
        store.insert(appid.clone(), entry);
        asked += 1;
        std::thread::sleep(run.pace);
    }
    if asked > 0 && !run.gate.wiping() {
        write_json(&path, &Value::Object(store))?;
    }
    Ok(asked)
}

/// The sync step: production address and client.
pub fn fill(data_dir: &Path, games: &HashMap<String, OwnedGame>, limit: Option<usize>, gate: &Gate) -> Result<usize> {
    let fetcher = crate::art_net::HttpFetcher::new();
    let run = TagsRun { fetcher: &fetcher, base: GOG_GAMESDB, gate, today: chrono::Local::now().date_naive(), limit: limit.unwrap_or(PER_RUN), pace: PACE };
    fetch_cache(&run, data_dir, games)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art_net::HttpFetcher;
    use crate::stub_http::{serve_raw, Answer};

    fn owned(pairs: &[(&str, i64)]) -> HashMap<String, OwnedGame> {
        pairs.iter().map(|(a, m)| (a.to_string(), OwnedGame { name: a.to_string(), playtime_minutes: *m, installed: None })).collect()
    }

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-game-tags-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lutris_genres_fill_in_for_games_the_gamesdb_has_no_record_of() {
        let dir = temp("lutris");
        std::fs::write(dir.join(FILE), r#"{"10": {"genres": ["Shooter"], "fetched_at": "2026-10-15"}, "11": {"none": true, "fetched_at": "2026-10-15"}}"#).unwrap();
        remember_lutris(&dir, "10", &["Puzzle".into()]);
        remember_lutris(&dir, "11", &["Platform".into()]);
        remember_lutris(&dir, "local:x", &["Role-playing".into(), "Indie".into()]);
        remember_lutris(&dir, "local:x", &[]);
        let tags = read(&dir).unwrap();
        assert_eq!(tags["10"].genres, ["Shooter"], "the GamesDB's record wins");
        assert_eq!(tags["11"].genres, ["Platform"], "the GamesDB knows nothing: Lutris fills in");
        assert_eq!(tags["local:x"], GamesDbTags { genres: vec!["Role-playing".into(), "Indie".into()], ..Default::default() }, "an answer without genres keeps the ones kept");
        assert_eq!(moth_core::game_tags::genres(tags["local:x"].genres.iter()), ["RPG", "Indie"], "folded through the same vocabulary");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn steam_gog_and_epic_games_are_asked_most_played_first_and_unknown_ones_are_marked() {
        let stub = serve_raw(|t| match t {
            "/gamesdb/platforms/steam/external_releases/10" => Answer::json(r#"{"supported_operating_systems":[{"slug":"linux"}],"game":{"genres":[{"name":{"*":"Shooter"}}],"themes":[{"name":{"*":"Science fiction"}}],"game_modes":[{"name":"Co-operative"}]}}"#),
            "/gamesdb/platforms/gog/external_releases/20" => Answer::json(r#"{"game":{"genres":[{"name":{"*":"Role-playing (RPG)"}}]}}"#),
            _ => Answer::status(404),
        });
        let dir = temp("ask");
        let (fetcher, gate, base) = (HttpFetcher::for_stub(&stub.base), Gate::default(), format!("{}/gamesdb", stub.base));
        let run = TagsRun { fetcher: &fetcher, base: &base, gate: &gate, today: day("2026-10-15"), limit: 10, pace: Duration::ZERO };
        let games = owned(&[("10", 5), ("gog:20", 50), ("epic:abc", 1), ("local:x", 999)]);
        assert_eq!(fetch_cache(&run, &dir, &games).unwrap(), 3, "the hand-added game has no GamesDB address");
        assert_eq!(stub.requests().first().map(String::as_str), Some("/gamesdb/platforms/gog/external_releases/20"), "most played first");
        let tags = read(&dir).unwrap();
        assert_eq!(tags["10"], GamesDbTags { genres: vec!["Shooter".into()], themes: vec!["Science fiction".into()], modes: vec!["Co-operative".into()], os: vec!["linux".into()] });
        assert_eq!(tags["gog:20"].genres, ["Role-playing (RPG)"]);
        assert!(!tags.contains_key("epic:abc"), "not known there: marked, not listed");
        assert_eq!(fetch_cache(&run, &dir, &games).unwrap(), 0, "nothing is asked twice");
        let later = TagsRun { today: day("2026-11-20"), ..run };
        assert_eq!(fetch_cache(&later, &dir, &games).unwrap(), 1, "an unknown game is asked again a month later");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_busy_server_ends_the_run_without_marking_anything() {
        let stub = serve_raw(|_| Answer::status(503));
        let dir = temp("busy");
        let (fetcher, gate, base) = (HttpFetcher::for_stub(&stub.base), Gate::default(), format!("{}/gamesdb", stub.base));
        let run = TagsRun { fetcher: &fetcher, base: &base, gate: &gate, today: day("2026-10-15"), limit: 10, pace: Duration::ZERO };
        assert_eq!(fetch_cache(&run, &dir, &owned(&[("1", 1), ("2", 2)])).unwrap(), 0);
        assert_eq!(stub.requests().len(), 1, "stopped at the first busy answer");
        assert!(!dir.join(FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
