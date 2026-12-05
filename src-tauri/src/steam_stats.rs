//! Steam's per-game achievements and their global unlock percentages ("rarity"), stored in
//! `achievements.json`. Two passes, both resumable: each game's own unlocks, then the global
//! percentages of the games that have achievements. See src-tauri/README.md "Achievements and rarity".

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use chrono::{NaiveDate, TimeZone};
use moth_core::stores::Store;
use moth_core::sync::{progress, SyncPhase, SyncProgress};
use serde_json::{json, Map, Value};

use crate::fetch::{achieved, push_history_entry, scrub};
use crate::repo::OwnedGame;
use crate::sync_control::{Gate, Stop};
#[cfg(test)]
use crate::sync_control::SyncControl;

pub const STEAM_API: &str = "https://api.steampowered.com";
/// Global percentages are re-fetched after this many days.
pub const RARITY_TTL_DAYS: i64 = 30;
/// "No achievements" answers are asked again after this many days.
const NONE_TTL_DAYS: i64 = 30;
/// Achievement names are re-fetched after this many days.
pub const NAMES_TTL_DAYS: i64 = 90;
const SAVE_EVERY: usize = 10;
/// A run of this many failed calls in a row ends the pass: the network or Steam is down.
pub(crate) const MAX_FAILURES_IN_A_ROW: u32 = 5;
/// This many bare 401/403 refusals (no `playerstats` document) before any game has answered: the key
/// itself is turned away, not these games' owners.
const KEY_REFUSALS: usize = 3;

#[derive(Clone)]
pub struct SteamNet {
    pub base: String,
    /// The Steam Community site, for the public profile documents read without a key.
    pub community: String,
    /// Pause between calls, so a first sync of ~140 calls stays polite.
    pub delay: Duration,
    pub timeout: Duration,
}

impl Default for SteamNet {
    fn default() -> Self {
        SteamNet { base: STEAM_API.into(), community: moth_core::steam_public::COMMUNITY.into(), delay: Duration::from_millis(120), timeout: Duration::from_secs(12) }
    }
}

pub struct StatsRun<'a> {
    pub net: &'a SteamNet,
    pub key: &'a str,
    pub steam_id: &'a str,
    pub gate: &'a Gate,
    pub progress: &'a dyn Fn(SyncProgress),
    pub today: NaiveDate,
    /// Most games per pass; none for all of them.
    pub limit: Option<usize>,
    /// This sync's owned-games call already worked with this key, so a bare 401/403 is that game's privacy, not the key.
    pub verified: bool,
}

#[derive(Debug, Default)]
pub struct StatsOutcome {
    pub checked: u32,
    pub none: u32,
    pub private: u32,
    pub failed: u32,
    pub rarity_filled: u32,
    pub rarity_failed: u32,
    pub names_filled: u32,
    pub names_failed: u32,
    pub stop: Option<Stop>,
    /// Why the pass gave up early; already scrubbed.
    pub aborted: Option<String>,
    failures_in_a_row: u32,
    /// The key is known to work: the sync said so, or Steam has answered a game in this pass.
    key_verified: bool,
    /// Games Steam refused bare before anything had answered: held until the pass shows whether the
    /// key or the games are the problem.
    held: Vec<String>,
    last_error: Option<String>,
}

enum Player {
    Entries(Vec<Unlock>),
    NoAchievements,
    Private,
    /// A 401/403 without the `playerstats` document a private profile comes with: Steam's plain
    /// "Forbidden" page for a bad or revoked key, unless the key is already known to work.
    Refused,
    Failed,
}

enum Global {
    Percents(HashMap<String, f64>),
    Failed,
}

/// Achievement id to (display name, description).
type Names = HashMap<String, (String, Option<String>)>;

enum Schema {
    Names(Names),
    Failed,
}

/// One achievement of a player document: its id, whether it is unlocked and the local day it was.
struct Unlock {
    id: String,
    unlocked: bool,
    on: Option<NaiveDate>,
}

pub use moth_core::achievements::parse_list;

fn day(entry: &Value, key: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(entry.get(key)?.as_str()?, "%Y-%m-%d").ok()
}

fn age_days(entry: &Value, key: &str, today: NaiveDate) -> Option<i64> {
    day(entry, key).map(|d| (today - d).num_days())
}

fn is_none_entry(entry: &Value) -> bool {
    entry.get("total").is_none_or(Value::is_null)
}

/// A game whose player data needs no new call: fetched today (a resumed run), or confirmed to have
/// no achievements within the last 30 days. Entries from before rarity have no list and are stale.
fn player_fresh(entry: &Value, today: NaiveDate) -> bool {
    let age = age_days(entry, "fetched_at", today);
    if age == Some(0) {
        return entry.get("list").is_some() || is_none_entry(entry);
    }
    is_none_entry(entry) && entry.get("status").and_then(Value::as_str) != Some("private") && age.is_some_and(|a| a < NONE_TTL_DAYS)
}

fn rarity_stale(entry: &Value, today: NaiveDate) -> bool {
    let has_list = entry.get("list").and_then(Value::as_array).is_some_and(|l| !l.is_empty());
    has_list && age_days(entry, "percent_fetched_at", today).is_none_or(|a| !(0..RARITY_TTL_DAYS).contains(&a))
}

fn names_stale(entry: &Value, today: NaiveDate) -> bool {
    let has_list = entry.get("list").and_then(Value::as_array).is_some_and(|l| !l.is_empty());
    has_list && age_days(entry, "names_fetched_at", today).is_none_or(|a| !(0..NAMES_TTL_DAYS).contains(&a))
}

fn by_playtime<'a>(appids: impl Iterator<Item = &'a String>, games: &HashMap<String, OwnedGame>) -> Vec<String> {
    let mut out: Vec<(&String, i64)> = appids.map(|a| (a, games.get(a).map_or(0, |g| g.playtime_minutes))).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    out.into_iter().map(|(a, _)| a.clone()).collect()
}

struct Cache {
    path: PathBuf,
    map: Map<String, Value>,
    unsaved: usize,
}

impl Cache {
    fn load(data_dir: &Path) -> Result<Cache> {
        let path = data_dir.join("achievements.json");
        let map = crate::json_io::read_json(&path)?.as_object().cloned().unwrap_or_default();
        Ok(Cache { path, map, unsaved: 0 })
    }

    /// Write-then-rename, so a crash mid-save leaves the previous file whole. Never while wiping.
    fn save(&mut self, gate: &Gate) -> Result<()> {
        if gate.wiping() || self.unsaved == 0 {
            return Ok(());
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&Value::Object(self.map.clone()))?)?;
        std::fs::rename(&tmp, &self.path)?;
        self.unsaved = 0;
        Ok(())
    }

    fn changed(&mut self, gate: &Gate) -> Result<()> {
        self.unsaved += 1;
        if self.unsaved >= SAVE_EVERY { self.save(gate) } else { Ok(()) }
    }
}

impl StatsRun<'_> {
    fn get(&self, path: &str, query: &[(&str, &str)], client: &reqwest::blocking::Client) -> Result<(u16, Option<Value>)> {
        let resp = client.get(format!("{}{path}", self.net.base)).query(query).timeout(self.net.timeout).send().map_err(scrub)?;
        let status = resp.status().as_u16();
        Ok((status, crate::bounded::json::<Value>(resp, crate::bounded::PAGE).ok()))
    }

    fn player(&self, client: &reqwest::blocking::Client, appid: &str, out: &mut StatsOutcome) -> Player {
        let query = [(moth_core::steam_qr::credential_param(self.key), self.key), ("steamid", self.steam_id), ("appid", appid), ("format", "json")];
        match self.get("/ISteamUserStats/GetPlayerAchievements/v1/", &query, client) {
            Ok((status, body)) => classify_player(status, body.as_ref()),
            Err(e) => {
                out.last_error = Some(e.to_string());
                Player::Failed
            }
        }
    }

    fn global(&self, client: &reqwest::blocking::Client, appid: &str, out: &mut StatsOutcome) -> Global {
        match self.get("/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2/", &[("gameid", appid), ("format", "json")], client) {
            Ok((200, body)) => {
                let percents = body.as_ref().map(parse_percents).unwrap_or_default();
                if percents.is_empty() {
                    out.last_error = Some("Steam gave no global percentages".into());
                    Global::Failed
                } else {
                    Global::Percents(percents)
                }
            }
            Ok((status, _)) => {
                out.last_error = Some(format!("Steam answered {status} for the global percentages"));
                Global::Failed
            }
            Err(e) => {
                out.last_error = Some(e.to_string());
                Global::Failed
            }
        }
    }

    fn schema(&self, client: &reqwest::blocking::Client, appid: &str, out: &mut StatsOutcome) -> Schema {
        let query = [(moth_core::steam_qr::credential_param(self.key), self.key), ("appid", appid), ("l", "english"), ("format", "json")];
        match self.get("/ISteamUserStats/GetSchemaForGame/v2/", &query, client) {
            Ok((200, body)) => {
                let names = body.as_ref().map(parse_schema).unwrap_or_default();
                if names.is_empty() {
                    out.last_error = Some("Steam gave no achievement names".into());
                    Schema::Failed
                } else {
                    Schema::Names(names)
                }
            }
            Ok((status, _)) => {
                out.last_error = Some(format!("Steam answered {status} for the achievement names"));
                Schema::Failed
            }
            Err(e) => {
                out.last_error = Some(e.to_string());
                Schema::Failed
            }
        }
    }

    fn pause(&self) {
        if !self.net.delay.is_zero() {
            std::thread::sleep(self.net.delay);
        }
    }
}

/// Only an answer that is a Steam achievements document is believed: with achievements listed, or
/// (a 200 with none, or the 400 Steam gives a game without stats) with the `playerstats` object and
/// none. A 401/403 with the `playerstats` document is a private profile; one without it is
/// `Refused`, which `record_player` reads as a rejected key until the key is verified and as a private game after. A page that isn't JSON, a body of another shape, a 5xx: a failure, so the entry kept
/// stays and the game is asked again next time.
fn classify_player(status: u16, body: Option<&Value>) -> Player {
    let stats = body.and_then(|b| b.get("playerstats")).filter(|p| p.is_object());
    match (status, stats) {
        (200, Some(stats)) => match stats.get("achievements").and_then(Value::as_array) {
            Some(items) if !items.is_empty() => Player::Entries(items.iter().filter_map(unlock_of).collect()),
            _ => Player::NoAchievements,
        },
        (400 | 404, Some(_)) => Player::NoAchievements,
        (401 | 403, Some(_)) => Player::Private,
        (401 | 403, None) => Player::Refused,
        _ => Player::Failed,
    }
}

fn unlock_of(a: &Value) -> Option<Unlock> {
    let unlocked = achieved(a);
    let on = a.get("unlocktime").and_then(Value::as_i64).filter(|&t| unlocked && t > 0).and_then(|t| chrono::Local.timestamp_opt(t, 0).single()).map(|t| t.date_naive());
    Some(Unlock { id: a.get("apiname")?.as_str()?.to_string(), unlocked, on })
}

fn parse_schema(body: &Value) -> Names {
    let items = body.get("game").and_then(|g| g.get("availableGameStats")).and_then(|g| g.get("achievements")).and_then(Value::as_array);
    items
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let name = a.get("displayName")?.as_str()?.trim();
            let description = a.get("description").and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty()).map(str::to_string);
            (!name.is_empty()).then(|| Some((a.get("name")?.as_str()?.to_string(), (name.to_string(), description)))).flatten()
        })
        .collect()
}

fn parse_percents(body: &Value) -> HashMap<String, f64> {
    let items = body.get("achievementpercentages").and_then(|p| p.get("achievements")).and_then(Value::as_array);
    items
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let percent = a.get("percent").and_then(|p| p.as_f64().or_else(|| p.as_str()?.parse().ok()))?;
            Some((a.get("name")?.as_str()?.to_string(), percent))
        })
        .collect()
}

fn none_entry(status: &str, today: &str) -> Value {
    json!({"unlocked": null, "total": null, "fetched_at": today, "status": status})
}

/// A fresh entry for a game's list, keeping the history and any percentages already fetched.
fn entry_with(list: &[Unlock], old: Option<&Value>, today: &str) -> Value {
    let unlocked = list.iter().filter(|u| u.unlocked).count();
    let old_items = old.and_then(|o| o.get("list")).and_then(Value::as_array).cloned().unwrap_or_default();
    let items: Vec<Value> = list
        .iter()
        .map(|u| {
            let old = old_items.iter().find(|o| o.get("id").and_then(Value::as_str) == Some(u.id.as_str()));
            let kept = |key: &str| old.and_then(|o| o.get(key)).cloned().unwrap_or(Value::Null);
            let on = u.on.map(|d| json!(d.to_string())).or_else(|| u.unlocked.then(|| kept("unlocked_on"))).unwrap_or(Value::Null);
            json!({"id": u.id, "unlocked": u.unlocked, "percent": kept("percent"), "name": kept("name"), "description": kept("description"), "unlocked_on": on})
        })
        .collect();
    let history = old.and_then(|o| o.get("history")).and_then(Value::as_array).cloned().unwrap_or_default();
    json!({
        "unlocked": unlocked, "total": list.len(), "fetched_at": today, "history": push_history_entry(&history, today, unlocked),
        "list": items, "percent_fetched_at": old.and_then(|o| o.get("percent_fetched_at")).cloned().unwrap_or(Value::Null),
        "names_fetched_at": old.and_then(|o| o.get("names_fetched_at")).cloned().unwrap_or(Value::Null),
    })
}

impl StatsOutcome {
    fn record_failure(&mut self, rarity: bool) -> bool {
        if rarity {
            self.rarity_failed += 1;
        } else {
            self.failed += 1;
        }
        self.failures_in_a_row += 1;
        false
    }

    fn record_player(&mut self, map: &mut Map<String, Value>, appid: &str, result: Player, today: &str) -> bool {
        let answered = !matches!(result, Player::Refused | Player::Failed);
        if answered {
            self.key_verified = true;
            self.settle_held(map, today);
        }
        match result {
            Player::Entries(list) => {
                self.checked += 1;
                let entry = entry_with(&list, map.get(appid), today);
                map.insert(appid.to_string(), entry);
            }
            Player::NoAchievements => {
                self.none += 1;
                note_none(map, appid, today);
            }
            Player::Private => self.note_private(map, appid, today),
            Player::Refused if !self.key_verified => return self.hold_refused(appid),
            Player::Refused => self.note_private(map, appid, today),
            Player::Failed => return self.record_failure(false),
        }
        self.failures_in_a_row = 0;
        true
    }

    /// An answer came in, so the held games were private after all.
    fn settle_held(&mut self, map: &mut Map<String, Value>, today: &str) {
        for appid in std::mem::take(&mut self.held) {
            self.note_private(map, &appid, today);
        }
    }

    fn note_private(&mut self, map: &mut Map<String, Value>, appid: &str, today: &str) {
        self.private += 1;
        if map.get(appid).is_none_or(is_none_entry) {
            map.insert(appid.to_string(), none_entry("private", today));
        }
    }

    /// Steam turned a request away without a profile document and nothing has answered yet. A few of
    /// those in a row mean the key is the problem: the pass ends and says so instead of marking every
    /// game private. Nothing is written for them meanwhile.
    fn hold_refused(&mut self, appid: &str) -> bool {
        self.held.push(appid.to_string());
        if self.held.len() >= KEY_REFUSALS {
            self.held.clear();
            self.aborted = Some(moth_core::steam_setup::explain_status(moth_core::i18n::Lang::English, 403));
            self.failed += 1;
        }
        false
    }

    /// The pass ended with games still held: nothing ever answered, so the key is the likelier cause
    /// than every game being private. They stay unwritten and are asked again next pass.
    fn reject_held(&mut self) {
        if self.held.is_empty() {
            return;
        }
        self.held.clear();
        if self.aborted.is_none() {
            self.aborted = Some(moth_core::steam_setup::explain_status(moth_core::i18n::Lang::English, 403));
            self.failed += 1;
        }
    }

    fn record_global(&mut self, map: &mut Map<String, Value>, appid: &str, result: Global, today: &str) -> bool {
        let Global::Percents(percents) = result else { return self.record_failure(true) };
        if let Some(entry) = map.get_mut(appid).and_then(Value::as_object_mut) {
            fill_percents(entry, &percents, today);
        }
        self.rarity_filled += 1;
        self.failures_in_a_row = 0;
        true
    }

    fn record_schema(&mut self, map: &mut Map<String, Value>, appid: &str, result: Schema, today: &str) -> bool {
        let Schema::Names(names) = result else {
            self.names_failed += 1;
            self.failures_in_a_row += 1;
            return false;
        };
        if let Some(entry) = map.get_mut(appid).and_then(Value::as_object_mut) {
            fill_names(entry, &names, today);
        }
        self.names_filled += 1;
        self.failures_in_a_row = 0;
        true
    }

    fn gave_up(&mut self) -> bool {
        if self.aborted.is_some() {
            return true;
        }
        if self.failures_in_a_row < MAX_FAILURES_IN_A_ROW {
            return false;
        }
        let why = self.last_error.clone().unwrap_or_else(|| "no answer".into());
        self.aborted = Some(format!("Steam stopped answering ({why}); the rest waits for the next sync"));
        true
    }
}

/// Writes a "no achievements" answer. A game with stored achievements keeps them the first time Steam
/// says so (a delisted app, a bad day) and loses them only when the next fetch agrees.
fn note_none(map: &mut Map<String, Value>, appid: &str, today: &str) {
    if let Some(entry) = map.get_mut(appid).filter(|e| !is_none_entry(e)) {
        if entry.get("none_seen").and_then(Value::as_u64).unwrap_or(0) == 0 {
            entry["none_seen"] = json!(1);
            return;
        }
    }
    map.insert(appid.to_string(), none_entry("none", today));
}

/// Writes each achievement's global percentage into an entry's list and stamps the fetch day.
fn fill_percents(entry: &mut Map<String, Value>, percents: &HashMap<String, f64>, today: &str) {
    if let Some(list) = entry.entry("list").or_insert_with(|| json!([])).as_array_mut() {
        for item in list {
            if let Some(percent) = item.get("id").and_then(Value::as_str).and_then(|id| percents.get(id)).copied() {
                item["percent"] = json!(percent);
            }
        }
    }
    entry.insert("percent_fetched_at".into(), json!(today));
}

/// Writes each named achievement's name and description into an entry's list and stamps the fetch day;
/// one the schema doesn't name keeps what it had.
fn fill_names(entry: &mut Map<String, Value>, names: &Names, today: &str) {
    if let Some(list) = entry.get_mut("list").and_then(Value::as_array_mut) {
        for item in list {
            if let Some((name, description)) = item.get("id").and_then(Value::as_str).and_then(|id| names.get(id)).cloned() {
                item["name"] = json!(name);
                item["description"] = json!(description);
            }
        }
    }
    entry.insert("names_fetched_at".into(), json!(today));
}

/// What both passes share: the request settings, the HTTP client, the owned games and today's date.
struct Pass<'a> {
    run: &'a StatsRun<'a>,
    client: reqwest::blocking::Client,
    games: &'a HashMap<String, OwnedGame>,
    today: String,
}

impl Pass<'_> {
    /// The Steam games `wanted` accepts (given each one's cached entry), most played first, cut to the run's limit.
    fn pending(&self, cache: &Cache, wanted: impl Fn(Option<&Value>) -> bool) -> Vec<String> {
        let due = self.games.keys().filter(|a| Store::of(a) == Store::Steam && wanted(cache.map.get(a.as_str())));
        let mut pending = by_playtime(due, self.games);
        pending.truncate(self.run.limit.unwrap_or(usize::MAX));
        pending
    }

    /// Calls `step` for each game until the gate stops the run or Steam stops answering. `step`
    /// fetches and records one game and says whether the cache changed.
    fn drive(&self, cache: &mut Cache, out: &mut StatsOutcome, phase: SyncPhase, pending: &[String], step: impl Fn(&Self, &str, &mut Map<String, Value>, &mut StatsOutcome) -> bool) -> Result<()> {
        let total = pending.len() as u32;
        for (i, appid) in pending.iter().enumerate() {
            if let Err(stop) = self.run.gate.check() {
                out.stop = Some(stop);
                return Ok(());
            }
            if step(self, appid, &mut cache.map, out) {
                cache.changed(self.run.gate)?;
            }
            (self.run.progress)(progress("steam", phase, i as u32 + 1, total));
            if out.gave_up() {
                return Ok(());
            }
            self.run.pause();
        }
        Ok(())
    }

    fn player_pass(&self, cache: &mut Cache, out: &mut StatsOutcome) -> Result<()> {
        let pending = self.pending(cache, |e| !e.is_some_and(|e| player_fresh(e, self.run.today)));
        self.drive(cache, out, SyncPhase::Achievements, &pending, |pass, appid, map, out| {
            let result = pass.run.player(&pass.client, appid, out);
            out.record_player(map, appid, result, &pass.today)
        })
    }

    fn rarity_pass(&self, cache: &mut Cache, out: &mut StatsOutcome) -> Result<()> {
        let pending = self.pending(cache, |e| e.is_some_and(|e| rarity_stale(e, self.run.today)));
        self.drive(cache, out, SyncPhase::Rarity, &pending, |pass, appid, map, out| {
            let result = pass.run.global(&pass.client, appid, out);
            out.record_global(map, appid, result, &pass.today)
        })
    }

    fn names_pass(&self, cache: &mut Cache, out: &mut StatsOutcome) -> Result<()> {
        let pending = self.pending(cache, |e| e.is_some_and(|e| names_stale(e, self.run.today)));
        out.failures_in_a_row = 0;
        self.drive(cache, out, SyncPhase::Achievements, &pending, |pass, appid, map, out| {
            let result = pass.run.schema(&pass.client, appid, out);
            out.record_schema(map, appid, result, &pass.today)
        })
    }
}

/// Fetches the player's achievements for every owned Steam game (playtime first), then the global
/// percentages of those with achievements. Saves every few games and when it stops for any reason
/// but a wipe, so the next call carries on from the cache.
pub fn fetch_steam_stats(run: &StatsRun, data_dir: &Path, games: &HashMap<String, OwnedGame>) -> Result<StatsOutcome> {
    let mut cache = Cache::load(data_dir)?;
    let pass = Pass { run, client: reqwest::blocking::Client::new(), games, today: run.today.to_string() };
    let mut out = StatsOutcome { key_verified: run.verified, ..StatsOutcome::default() };
    let result = pass.player_pass(&mut cache, &mut out);
    if out.stop.is_none() {
        out.reject_held();
    }
    let result = result.and_then(|()| if out.stop.is_none() && out.aborted.is_none() { pass.rarity_pass(&mut cache, &mut out) } else { Ok(()) });
    let result = result.and_then(|()| if out.stop.is_none() && out.aborted.is_none() { pass.names_pass(&mut cache, &mut out) } else { Ok(()) });
    cache.save(run.gate)?;
    result?;
    Ok(out)
}

impl StatsOutcome {
    /// The last request error, for the failure line; never holds a key (every error is scrubbed).
    pub fn error(&self) -> Option<&str> {
        self.aborted.as_deref().or(self.last_error.as_deref())
    }
}

#[cfg(test)]
mod tests;
