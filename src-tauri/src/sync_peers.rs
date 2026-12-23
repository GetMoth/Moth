use anyhow::{ensure, Result};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use moth_core::events::sessions::owner_of;
use moth_core::sync_compat::{PeerSync, SyncLevel};
use moth_core::sync_status::{Kind, PeerFacts, Via};

use crate::session_events;

const SEEN: &str = "peer_seen:";
const VECTOR: &str = "peer_vec:";
const HELD_MTIME: &str = "peer_held_mtime:";
const NAME: &str = "peer_name:";
const KIND: &str = "peer_kind:";
const PAIRED_AT: &str = "peer_paired_at:";
/// How long a device paired here counts as on its way before its first event arrives.
const WAIT_SECS: i64 = 30 * 60;
const FORGOTTEN: &str = "peer_forgotten:";
const ADDRESS: &str = "peer_address:";
const FORMAT: &str = "peer_format:";
const LEVEL: &str = "peer_sync:";
const THIS_NAME: &str = "this_device_name";
const NAME_MAX: usize = 40;
const LEGACY_ORIGIN: &str = "origin";

fn get(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT value FROM install WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

fn put(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![key, value])?;
    Ok(())
}

fn drop_key(conn: &Connection, key: &str) -> Result<()> {
    conn.execute("DELETE FROM install WHERE key = ?1", [key])?;
    Ok(())
}

fn parse_seen(raw: String) -> Option<(i64, Via)> {
    let (ts, tag) = match raw.split_once('|') {
        Some((t, v)) => (t, v),
        None => (raw.as_str(), "lan"),
    };
    let at = ts.parse::<i64>().ok()?;
    let via = match tag {
        "folder" => Via::Folder,
        _ => Via::Network,
    };
    Some((at, via))
}

fn via_tag(via: Via) -> &'static str {
    match via {
        Via::Folder => "folder",
        Via::Network | Via::Unknown => "lan",
    }
}

/// Records that `device` confirmed holding `held` at `at` (unix seconds) over `via`.
/// The held vector merges per-stream maxima so an older folder receipt never regresses a newer LAN exchange,
/// and `SEEN` advances monotonically. Never fails the pass: the ledger is only for the status screen and compaction.
pub(crate) fn note_reached_at(conn: &Connection, device: &str, held: &BTreeMap<String, u64>, at: i64, via: Via) {
    let owner = owner_of(device);
    let written = (|| -> Result<()> {
        let seen_key = format!("{SEEN}{owner}");
        let prev_seen = get(conn, &seen_key)?.and_then(parse_seen);
        if prev_seen.is_none_or(|(prev, _)| at > prev || (at == prev && via == Via::Network)) {
            put(conn, &seen_key, &format!("{at}|{}", via_tag(via)))?;
        }
        let vec_key = format!("{VECTOR}{owner}");
        let mut merged: BTreeMap<String, u64> = get(conn, &vec_key)?.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        for (stream, seq) in held {
            let entry = merged.entry(stream.clone()).or_insert(0);
            if *seq > *entry {
                *entry = *seq;
            }
        }
        put(conn, &vec_key, &serde_json::to_string(&merged)?)
    })();
    if let Err(e) = written {
        log::debug!("peer ledger not written reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

/// Records that this device just finished an exchange with `device` over the network. `held` is what this
/// device holds afterwards, which is also what the other one holds, so "behind by" has a real baseline.
/// Never fails the pass: the ledger is only for the status screen.
pub(crate) fn note_reached(conn: &Connection, device: &str, held: &BTreeMap<String, u64>) {
    note_reached_at(conn, device, held, chrono::Utc::now().timestamp(), Via::Network);
}

/// Records a sealed `moth-held` receipt read from `device`'s shared folder, capping `seen_at` at local now so
/// a remote file with a future mtime cannot pin `last_seen` ahead of this clock, and skipping repeated reads of
/// an unchanged receipt file so a future mtime does not bump `last_seen` every pass or clobber `Via::Network`.
pub(crate) fn note_folder_reached(conn: &Connection, device: &str, held: &BTreeMap<String, u64>, seen_at: i64) {
    let owner = owner_of(device);
    let mtime_key = format!("{HELD_MTIME}{owner}");
    let prev_mtime = get(conn, &mtime_key).ok().flatten().and_then(|s| s.parse::<i64>().ok());
    let prev_vec: BTreeMap<String, u64> = get(conn, &format!("{VECTOR}{owner}")).ok().flatten().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let vec_grew = held.iter().any(|(k, v)| *v > prev_vec.get(k).copied().unwrap_or(0));
    let seen_missing = get(conn, &format!("{SEEN}{owner}")).ok().flatten().and_then(parse_seen).is_none();
    if prev_mtime == Some(seen_at) && !vec_grew && !seen_missing {
        return;
    }
    let _ = put(conn, &mtime_key, &seen_at.to_string());
    let capped = seen_at.min(chrono::Utc::now().timestamp());
    note_reached_at(conn, device, held, capped, Via::Folder);
}

/// Highest sequence number held per stream (applied or held back for clock skew), for `moth-held`.
/// Forgotten streams are marked `FORGOTTEN` (`u64::MAX`, matching `lan_sync/hello.rs::held_for_hello`) so
/// remaining peers that still hold historical events from a forgotten device do not count this one as behind.
pub(crate) fn held_for_receipt(conn: &Connection) -> Result<BTreeMap<String, u64>> {
    let mut stmt = conn.prepare("SELECT device, max(seq) FROM (SELECT device, seq FROM event_log UNION ALL SELECT device, seq FROM event_held) GROUP BY device")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)))?;
    let mut out: BTreeMap<String, u64> = rows.collect::<rusqlite::Result<_>>()?;
    for id in forgotten_ids(conn)? {
        out.insert(format!("origin-{id}"), moth_core::events::lan::FORGOTTEN);
        out.insert(id, moth_core::events::lan::FORGOTTEN);
    }
    Ok(out)
}

/// Remembers the newest chunk format a device was seen writing, when it is newer than this Moth reads, and the
/// first event of the chunk that could not be read.
pub(crate) fn note_format(conn: &Connection, device: &str, version: u32, first: u64) {
    if let Err(e) = put(conn, &format!("{FORMAT}{}", owner_of(device)), &format!("{version}|{first}")) {
        log::debug!("peer format not written reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

/// A chunk of this device ending at `last` opened. That clears the mark only when it reaches the unreadable
/// range: an older chunk arriving by another route proves nothing about the newer ones.
pub(crate) fn clear_format(conn: &Connection, device: &str, last: u64) {
    let key = format!("{FORMAT}{}", owner_of(device));
    let first = get(conn, &key).ok().flatten().and_then(|v| v.split_once('|')?.1.parse::<u64>().ok()).unwrap_or(0);
    if last < first {
        return;
    }
    if let Err(e) = drop_key(conn, &key) {
        log::debug!("peer format not cleared reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

fn format_of(conn: &Connection, device: &str) -> Option<u32> {
    get(conn, &format!("{FORMAT}{}", owner_of(device))).ok().flatten()?.split('|').next()?.parse::<u32>().ok().filter(|v| *v > u32::from(moth_core::events::chunk::FORMAT))
}

/// Whether `device` was last seen writing a format this Moth cannot read.
pub(crate) fn needs_update(conn: &Connection, device: &str) -> bool {
    format_of(conn, device).is_some()
}

/// Remembers the sync level a device advertised (LAN hello, or its `moth-about` file in the shared folder). One that
/// advertised none, or nonsense, is forgotten, so it counts as the baseline again. Never fails the pass.
pub(crate) fn note_level(conn: &Connection, device: &str, level: Option<SyncLevel>) {
    let key = format!("{LEVEL}{}", owner_of(device));
    let written = match level.filter(|l| l.sound()) {
        Some(l) => put(conn, &key, &format!("{}|{}", l.version, l.min_reader)),
        None => drop_key(conn, &key),
    };
    if let Err(e) = written {
        log::debug!("peer sync level not written reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

fn level_of(conn: &Connection, device: &str) -> Option<SyncLevel> {
    let text = get(conn, &format!("{LEVEL}{}", owner_of(device))).ok().flatten()?;
    let (version, min_reader) = text.split_once('|')?;
    Some(SyncLevel { version: version.parse().ok()?, min_reader: min_reader.parse().ok()? }).filter(|l| l.sound())
}

/// Every paired device with what it advertised and whether a chunk of it could not be opened here, for
/// `moth_core::sync_compat` (the sync strip and Settings > Devices).
pub fn peer_syncs(conn: &Connection) -> Vec<PeerSync> {
    let Ok(roster) = roster(conn, chrono::Utc::now().timestamp()) else { return Vec::new() };
    roster.peers.iter().map(|p| peer_sync(conn, &p.id, &p.name)).collect()
}

/// One paired device's sync facts, under the name the person sees.
pub(crate) fn peer_sync(conn: &Connection, device: &str, name: &str) -> PeerSync {
    PeerSync { name: name.to_string(), level: level_of(conn, device), unreadable_format: needs_update(conn, device) }
}

/// Whether events from `device` (or its pre-log stream) are no longer taken in. A forgotten device's earlier
/// events stay; this is not a revoke, because it still holds the sync code.
pub(crate) fn is_forgotten(conn: &Connection, device: &str) -> bool {
    get(conn, &format!("{FORGOTTEN}{}", owner_of(device))).ok().flatten().is_some()
}

/// The ids of every forgotten device, as written when it was forgotten.
pub(crate) fn forgotten_ids(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT key FROM install WHERE key LIKE ?1")?;
    let keys = stmt.query_map([format!("{FORGOTTEN}%")], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(keys.into_iter().filter_map(|k| k.strip_prefix(FORGOTTEN).map(String::from)).collect())
}

pub fn forget(conn: &Connection, device: &str) -> Result<()> {
    let device = owner_of(device);
    ensure!(!device.is_empty() && device != LEGACY_ORIGIN, "that device is not paired");
    put(conn, &format!("{FORGOTTEN}{device}"), "1")?;
    for prefix in [SEEN, VECTOR, HELD_MTIME, NAME, KIND, PAIRED_AT, FORMAT, LEVEL] {
        drop_key(conn, &format!("{prefix}{device}"))?;
    }
    let dropped = drop_addresses(conn, device)?;
    conn.execute("DELETE FROM event_held WHERE device = ?1 OR device = 'origin-' || ?1", [device])?;
    crate::peer_live::forget(device);
    let no_lan_peers = crate::lan_sync::peers(conn).is_ok_and(|p| p.is_empty());
    crate::sync_problems::forget_device(conn, device, &dropped, no_lan_peers);
    crate::lan_sync::reconcile_silences(conn);
    Ok(())
}

/// Remembers that a saved network address was kept for this device when it was paired.
pub(crate) fn note_address(conn: &Connection, device: &str, address: &str) -> Result<()> {
    put(conn, &format!("{ADDRESS}{address}"), owner_of(device))
}

/// The device a saved address was kept for, when it was kept by a pairing.
pub(crate) fn address_owner(conn: &Connection, address: &str) -> Result<Option<String>> {
    get(conn, &format!("{ADDRESS}{address}"))
}

/// The device now answers at `new`: the mark follows it.
pub(crate) fn move_address(conn: &Connection, old: &str, new: &str, owner: &str) -> Result<()> {
    drop_key(conn, &format!("{ADDRESS}{old}"))?;
    put(conn, &format!("{ADDRESS}{new}"), owner)
}

fn drop_addresses(conn: &Connection, device: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT key FROM install WHERE key LIKE ?1 AND value = ?2")?;
    let keys: Vec<String> = stmt.query_map(rusqlite::params![format!("{ADDRESS}%"), device], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    drop(stmt);
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let gone: Vec<String> = keys.iter().filter_map(|k| k.strip_prefix(ADDRESS).map(String::from)).collect();
    let kept: Vec<String> = crate::lan_sync::peers(conn)?.into_iter().filter(|a| !gone.iter().any(|g| g == a)).collect();
    crate::lan_sync::store_peers(conn, &kept)?;
    for key in &keys {
        drop_key(conn, key)?;
    }
    Ok(gone)
}

/// Entering a sync code pairs again: every forgotten device is welcome back.
pub fn forget_none(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM install WHERE key LIKE ?1", [format!("{FORGOTTEN}%")])?;
    Ok(())
}

/// A device paired here that has sent nothing yet.
pub(crate) struct Waiting {
    /// The name noted when the pairing finished.
    pub name: String,
    /// What the device said it is during the pairing; `None` for one paired before the kind was kept.
    pub kind: Option<moth_core::pairing::preview::DeviceKind>,
}

/// Devices paired here in the last `WAIT_SECS` that have sent nothing yet: the roster lists a device only once its first
/// event arrives. Forgotten ones, and pairings older than that or made before the time was kept, are left out.
pub(crate) fn waiting_peers(conn: &Connection, now: i64) -> Result<Vec<Waiting>> {
    let listed: HashSet<String> = peer_ids(conn)?.into_iter().chain(own_ids(conn)?).collect();
    let mut stmt = conn.prepare("SELECT key, value FROM install WHERE substr(key, 1, ?2) = ?1 ORDER BY key")?;
    let rows = stmt.query_map(rusqlite::params![NAME, NAME.len() as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for (id, name) in rows.into_iter().filter_map(|(key, name)| Some((key.strip_prefix(NAME)?.to_string(), name))) {
        if name.is_empty() || listed.contains(&id) || is_forgotten(conn, &id) {
            continue;
        }
        let paired_at = get(conn, &format!("{PAIRED_AT}{id}"))?.and_then(|t| t.parse::<i64>().ok());
        if !paired_at.is_some_and(|at| (0..=WAIT_SECS).contains(&(now - at))) {
            continue;
        }
        let kind = get(conn, &format!("{KIND}{id}"))?.and_then(|k| serde_json::from_value(serde_json::Value::String(k)).ok());
        out.push(Waiting { name, kind });
    }
    Ok(out)
}

/// Keeps what a just-paired device said it is, so first run can show it before its first event arrives.
pub fn note_paired_kind(conn: &Connection, device: &str, kind: moth_core::pairing::preview::DeviceKind) -> Result<()> {
    let device = owner_of(device);
    ensure!(!device.is_empty() && device != LEGACY_ORIGIN, "that device has no id");
    let word = serde_json::to_value(kind)?;
    put(conn, &format!("{KIND}{device}"), word.as_str().unwrap_or_default())
}

/// A finished pairing: this device is welcome back and keeps a name already chosen for it, else carries the name it gave itself.
/// Returns the name it ends up with.
pub fn note_paired(conn: &Connection, device: &str, name: &str) -> Result<String> {
    let device = owner_of(device);
    ensure!(!device.is_empty() && device != LEGACY_ORIGIN, "that device has no id");
    drop_key(conn, &format!("{FORGOTTEN}{device}"))?;
    put(conn, &format!("{PAIRED_AT}{device}"), &chrono::Utc::now().timestamp().to_string())?;
    let key = format!("{NAME}{device}");
    if let Some(chosen) = get(conn, &key)?.filter(|n| !n.is_empty()) {
        return Ok(chosen);
    }
    let name: String = name.chars().take(NAME_MAX).collect();
    put(conn, &key, &name)?;
    Ok(name)
}

/// Renames a paired device, or this one with `None`; an empty name goes back to the default.
pub fn rename(conn: &Connection, device: Option<&str>, name: &str) -> Result<()> {
    let name = name.trim();
    ensure!(name.chars().count() <= NAME_MAX, "Use {NAME_MAX} letters or fewer.");
    let key = device.map_or_else(|| THIS_NAME.to_string(), |d| format!("{NAME}{}", owner_of(d)));
    if name.is_empty() {
        drop_key(conn, &key)
    } else {
        put(conn, &key, name)
    }
}

fn held_by_device(conn: &Connection) -> Result<BTreeMap<String, u64>> {
    let mut stmt = conn.prepare("SELECT device, max(seq) FROM event_log GROUP BY device")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// This install's own ids: the current one and the owner of its pre-log stream.
pub(crate) fn own_ids(conn: &Connection) -> Result<HashSet<String>> {
    let mut own = HashSet::from([session_events::device_id(conn)?.as_str().to_string()]);
    if let Some(stream) = session_events::existing_prelog_stream(conn)? {
        own.insert(owner_of(stream.as_str()).to_string());
    }
    Ok(own)
}

/// Ids this install wrote under before it switched to its current one. A copy of the data folder may still write
/// under them, so they count as live devices, not as gone ones.
pub(crate) fn former_ids(conn: &Connection) -> Result<Vec<String>> {
    let current = session_events::device_id(conn)?.as_str().to_string();
    let mut ids: Vec<String> = own_ids(conn)?.into_iter().filter(|d| *d != current).collect();
    ids.sort();
    Ok(ids)
}

/// The paired devices: every other device that wrote an event this install holds, unless forgotten.
pub(crate) fn peer_ids(conn: &Connection) -> Result<Vec<String>> {
    let own = own_ids(conn)?;
    let mut stmt = conn.prepare("SELECT device FROM event_log UNION SELECT device FROM event_held")?;
    let all: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut ids: Vec<String> = all.iter().map(|d| owner_of(d).to_string()).filter(|d| d != LEGACY_ORIGIN && !own.contains(d)).collect::<HashSet<_>>().into_iter().collect();
    ids.retain(|d| !is_forgotten(conn, d));
    ids.sort();
    Ok(ids)
}

pub(crate) fn this_kind() -> Kind {
    if cfg!(target_os = "android") {
        Kind::Android
    } else if crate::platform_hints::hints(&|k| std::env::var(k).ok(), Path::new("/")).deck {
        Kind::Deck
    } else {
        Kind::Desktop
    }
}

pub(crate) fn this_os() -> &'static str {
    if cfg!(target_os = "android") {
        "Android"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else if this_kind() == Kind::Deck {
        "SteamOS"
    } else {
        "Linux"
    }
}

/// What kind of device wrote these events, judged from what it recorded: Android usage means a phone, a
/// session placed on a Deck means a Deck, anything else a computer.
fn kind_of(conn: &Connection, device: &str) -> Result<Kind> {
    let stream = format!("origin-{device}");
    let phone: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM event_log WHERE device IN (?1, ?2) AND kind = 'session_recorded' AND json_extract(json, '$.source') = 'android_usage' LIMIT 1)",
        [device, stream.as_str()],
        |r| r.get(0),
    )?;
    if phone {
        return Ok(Kind::Android);
    }
    let deck: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sessions WHERE (event_id LIKE ?1 OR event_id LIKE ?2) AND device LIKE '%Deck%' LIMIT 1)",
        [format!("{device}:%"), format!("{stream}:%")],
        |r| r.get(0),
    )?;
    Ok(if deck { Kind::Deck } else { Kind::Desktop })
}

fn os_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Android => "Android",
        Kind::Deck => "SteamOS",
        Kind::Desktop => "Computer",
    }
}

fn newest_chunk(folder: &Path, device: &str) -> Option<i64> {
    let dir = crate::device_sync::shared_devices_dir(folder)?.join(device);
    crate::device_sync::chunk_files(&dir)
        .into_iter()
        .filter_map(|(_, _, path)| std::fs::metadata(path).ok()?.modified().ok())
        .filter_map(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .max()
}

fn newest_event(conn: &Connection, device: &str) -> Result<Option<i64>> {
    let ms: Option<i64> = conn
        .query_row("SELECT wall_ms FROM event_log WHERE device = ?1 ORDER BY seq DESC LIMIT 1", [device], |r| r.get(0))
        .optional()?;
    Ok(ms.filter(|m| *m > 0).map(|m| m / 1000))
}

/// The newest word from a device and how it arrived: the peer ledger (network exchange or folder receipt),
/// a chunk it left in the shared folder, or the newest change we hold from it.
pub(crate) fn heard_from(conn: &Connection, folder: Option<&Path>, device: &str) -> Result<Option<(i64, Via)>> {
    let seen = get(conn, &format!("{SEEN}{device}"))?.and_then(parse_seen);
    let chunk = folder.and_then(|f| newest_chunk(f, device));
    let event = newest_event(conn, device)?;
    Ok(match (seen, chunk, event) {
        (Some((s, via)), Some(c), _) if s >= c => Some((s, via)),
        (Some((s, via)), None, _) => Some((s, via)),
        (_, Some(c), _) => Some((c, Via::Folder)),
        (None, None, Some(e)) => Some((e, Via::Unknown)),
        (None, None, None) => None,
    })
}

/// Exact number of changes we hold that `device` has not confirmed holding via a LAN exchange or a sealed
/// folder `moth-held` receipt. Without a receipt, answers `0` rather than fabricating a guess from file mtime.
fn behind_by(conn: &Connection, device: &str, mine: &BTreeMap<String, u64>) -> Result<u32> {
    let known: Option<BTreeMap<String, u64>> = get(conn, &format!("{VECTOR}{device}"))?.and_then(|t| serde_json::from_str(&t).ok());
    let count = match known {
        Some(vector) => mine
            .iter()
            .filter(|(d, _)| {
                let owner = owner_of(d);
                owner != device && owner != LEGACY_ORIGIN && !is_forgotten(conn, owner)
            })
            .map(|(d, seq)| seq.saturating_sub(vector.get(d).copied().unwrap_or(0)))
            .sum::<u64>(),
        None => 0,
    };
    Ok(count.min(u32::MAX as u64) as u32)
}

fn clock_ahead(conn: &Connection, device: &str, now_secs: i64) -> Result<Option<i64>> {
    let newest: Option<i64> = conn
        .query_row("SELECT max(wall_ms) FROM event_held WHERE device IN (?1, ?2)", [device, &format!("origin-{device}")], |r| r.get(0))
        .optional()?
        .flatten();
    Ok(newest.map(|ms| ms / 1000 - now_secs).filter(|s| *s > 0))
}

/// The facts the status screen needs about this device and every paired one, with names filled in: an
/// override the person typed, else the profile name and the device type, numbered when two would match.
pub struct Roster {
    pub this_name: String,
    pub peers: Vec<PeerFacts>,
}

pub fn roster(conn: &Connection, now_secs: i64) -> Result<Roster> {
    let folder = crate::device_sync::chosen_folder(conn)?;
    let ids = peer_ids(conn)?;
    let mine = held_by_device(conn)?;
    let profile = crate::repo::load_profile(conn)?.display_name.unwrap_or_default();
    let kinds: Vec<Kind> = std::iter::once(Ok(this_kind())).chain(ids.iter().map(|d| kind_of(conn, d))).collect::<Result<_>>()?;
    let defaults = moth_core::sync_status::default_names(&profile, &kinds);
    let this_name = get(conn, THIS_NAME)?.unwrap_or_else(|| defaults[0].clone());
    let mut peers = vec![];
    for (n, id) in ids.iter().enumerate() {
        let heard = heard_from(conn, folder.as_deref(), id)?;
        let last_seen = heard.map(|(at, _)| at);
        peers.push(PeerFacts {
            id: id.clone(),
            name: get(conn, &format!("{NAME}{id}"))?.unwrap_or_else(|| defaults[n + 1].clone()),
            kind: kinds[n + 1],
            os: os_of(kinds[n + 1]).into(),
            last_seen_secs: last_seen.map(|at| (now_secs - at).max(0)),
            behind_by: behind_by(conn, id, &mine)?,
            via: heard.map_or(Via::Unknown, |(_, via)| via),
            clock_ahead_secs: clock_ahead(conn, id, now_secs)?,
            syncing: false,
        });
    }
    Ok(Roster { this_name, peers })
}

/// Names for event owners, for the lists that say which device wrote a session. This install's own ids all
/// map to its name.
pub fn names_by_owner(conn: &Connection) -> Result<(std::collections::HashMap<String, String>, HashSet<String>)> {
    let roster = roster(conn, chrono::Utc::now().timestamp())?;
    let mut names: std::collections::HashMap<String, String> = own_ids(conn)?.into_iter().map(|id| (id, roster.this_name.clone())).collect();
    let mut offline = HashSet::new();
    for p in &roster.peers {
        names.insert(p.id.clone(), p.name.clone());
        if p.last_seen_secs.is_none_or(|s| s >= OFFLINE_AFTER_SECS) {
            offline.insert(p.id.clone());
        }
    }
    Ok((names, offline))
}

/// Names of the devices that may still be writing, by id: the paired ones, and the old ids of this install.
pub fn peer_names(conn: &Connection) -> Result<std::collections::HashMap<String, String>> {
    let roster = roster(conn, chrono::Utc::now().timestamp())?;
    let mut names: std::collections::HashMap<String, String> = former_ids(conn)?.into_iter().map(|id| (id, "a copy that kept this install's old id".to_string())).collect();
    names.extend(roster.peers.into_iter().map(|p| (p.id, p.name)));
    Ok(names)
}

pub fn clock_names(conn: &Connection, owner: &str) -> Result<(String, Option<String>)> {
    let roster = roster(conn, chrono::Utc::now().timestamp())?;
    let mut names: std::collections::HashMap<String, String> = former_ids(conn)?.into_iter().map(|id| (id, "a copy that kept this install's old id".to_string())).collect();
    names.extend(roster.peers.into_iter().map(|p| (p.id, p.name)));
    let device = names.remove(owner).unwrap_or_else(|| owner.to_string());
    let seen_by = (!roster.this_name.is_empty() && roster.this_name != device).then_some(roster.this_name);
    Ok((device, seen_by))
}

/// A device unseen this long is called offline in the decisions list.
pub const OFFLINE_AFTER_SECS: i64 = 3600;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use moth_core::events::{Attribution, DeviceId, Event, EventId, Fact, Hlc, Payload};

    fn mem() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    #[test]
    fn a_newer_format_is_remembered_until_that_device_is_readable_again_or_forgotten() {
        let conn = mem();
        let unreadable = |conn: &Connection| peer_syncs(conn).into_iter().filter(|p| p.unreadable_format).count();
        theirs(&conn, "laptop", 1, 1_000_000);
        theirs(&conn, "phone", 1, 1_000_000);
        assert_eq!(unreadable(&conn), 0);
        note_format(&conn, "laptop", 2, 1);
        note_format(&conn, "phone", 3, 1);
        assert!(needs_update(&conn, "laptop"));
        assert_eq!(unreadable(&conn), 2);
        clear_format(&conn, "phone", 5);
        assert_eq!(unreadable(&conn), 1);
        forget(&conn, "laptop").unwrap();
        assert_eq!(unreadable(&conn), 0);
        note_format(&conn, "tablet", 1, 1);
        assert!(!needs_update(&conn, "tablet"), "a format this Moth reads is not a problem");
    }

    #[test]
    fn an_advertised_sync_level_is_kept_per_device_replaced_cleared_and_forgotten_with_the_device() {
        let conn = mem();
        theirs(&conn, "deck", 1, 1_000_000);
        let level = |conn: &Connection| peer_syncs(conn).into_iter().find(|p| !p.name.is_empty()).and_then(|p| p.level);
        assert_eq!(level(&conn), None, "never said");
        note_level(&conn, "deck", Some(SyncLevel { version: 4, min_reader: 2 }));
        assert_eq!(level(&conn), Some(SyncLevel { version: 4, min_reader: 2 }));
        note_level(&conn, "origin-deck", Some(SyncLevel { version: 5, min_reader: 2 }));
        assert_eq!(level(&conn), Some(SyncLevel { version: 5, min_reader: 2 }), "its pre-log stream is the same device");
        note_level(&conn, "deck", Some(SyncLevel { version: 1, min_reader: 3 }));
        assert_eq!(level(&conn), None, "an unsound level counts as unsaid");
        note_level(&conn, "deck", Some(SyncLevel { version: 2, min_reader: 1 }));
        note_level(&conn, "deck", None);
        assert_eq!(level(&conn), None, "a hello without a level is a build from before the advert");
        note_level(&conn, "deck", Some(SyncLevel { version: 2, min_reader: 1 }));
        forget(&conn, "deck").unwrap();
        assert!(get(&conn, "peer_sync:deck").unwrap().is_none());
    }

    #[test]
    fn an_older_chunk_opening_does_not_clear_a_newer_format_mark() {
        let conn = mem();
        note_format(&conn, "phone", 3, 11);
        clear_format(&conn, "phone", 10);
        assert!(needs_update(&conn, "phone"), "events 1 to 10 opened; events from 11 still cannot be read");
        clear_format(&conn, "phone", 20);
        assert!(!needs_update(&conn, "phone"));
    }

    pub(crate) fn theirs(conn: &Connection, device: &str, seq: u64, wall_ms: u64) {
        let id = EventId { device: DeviceId::new(device).unwrap(), seq };
        let state = moth_core::events::sessions::SessionState { appid: "730".into(), start: "2026-10-01T20:00:00+02:00".into(), end: None, minutes: Some(5.0), source: None, flagged: false, note: None, edited: false, kind: "auto".into(), place: None, recovered: false, clock_off: None, clock_kept: false };
        let (source, precision) = moth_core::events::sessions::classify(None);
        let event = Event { id: id.clone(), hlc: Hlc { wall_ms, counter: 0, device: id.device.clone() }, source, precision, attribution: Attribution::Exact, schema: moth_core::events::CURRENT_SCHEMA, payload: Payload::Fact(Fact::SessionRecorded(state.into())), extra: Default::default(), payload_extra: Default::default() };
        session_events::import_at(conn, &[event], wall_ms).unwrap();
    }

    #[test]
    fn every_other_device_in_the_log_is_a_paired_device_with_a_default_name_and_this_one_is_not() {
        let conn = mem();
        theirs(&conn, "dphone", 1, 1_000_000);
        theirs(&conn, "dother", 1, 2_000_000);
        let r = roster(&conn, 10_000).unwrap();
        assert_eq!(r.peers.len(), 2);
        assert!(r.peers.iter().all(|p| p.name.starts_with("My PC")), "{:?}", r.peers.iter().map(|p| &p.name).collect::<Vec<_>>());
        assert!(!r.this_name.is_empty());
    }

    #[test]
    fn rename_sticks_an_empty_name_goes_back_and_a_long_one_is_refused() {
        let conn = mem();
        theirs(&conn, "dphone", 1, 1_000_000);
        rename(&conn, Some("dphone"), "  Couch tablet ").unwrap();
        assert_eq!(roster(&conn, 10_000).unwrap().peers[0].name, "Couch tablet");
        rename(&conn, Some("dphone"), "").unwrap();
        assert_ne!(roster(&conn, 10_000).unwrap().peers[0].name, "Couch tablet");
        rename(&conn, None, "Desk").unwrap();
        assert_eq!(roster(&conn, 10_000).unwrap().this_name, "Desk");
        assert!(rename(&conn, None, &"x".repeat(41)).is_err());
    }

    #[test]
    fn forgetting_removes_the_device_keeps_its_events_and_a_new_code_welcomes_it_back() {
        let conn = mem();
        theirs(&conn, "dphone", 1, 1_000_000);
        forget(&conn, "dphone").unwrap();
        assert!(roster(&conn, 10_000).unwrap().peers.is_empty());
        assert!(is_forgotten(&conn, "origin-dphone"));
        let kept: i64 = conn.query_row("SELECT count(*) FROM event_log WHERE device = 'dphone'", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, 1);
        forget_none(&conn).unwrap();
        assert_eq!(roster(&conn, 10_000).unwrap().peers.len(), 1);
    }

    #[test]
    fn the_network_ledger_gives_last_seen_and_a_baseline_for_behind_by() {
        let conn = mem();
        theirs(&conn, "dphone", 1, 1_000_000);
        let held = held_by_device(&conn).unwrap();
        note_reached(&conn, "dphone", &held);
        theirs(&conn, "dother", 1, 1_000);
        let p = &roster(&conn, chrono::Utc::now().timestamp() + 60).unwrap().peers;
        let phone = p.iter().find(|p| p.id == "dphone").unwrap();
        assert_eq!((phone.via, phone.behind_by), (Via::Network, 1));
        assert!(phone.last_seen_secs.unwrap() >= 60);
    }

    #[test]
    fn a_phone_is_known_by_its_android_usage_events() {
        let conn = mem();
        theirs(&conn, "dpc", 1, 1_000_000);
        assert_eq!(kind_of(&conn, "dpc").unwrap(), Kind::Desktop);
        conn.execute("UPDATE event_log SET json = json_set(json, '$.source', 'android_usage') WHERE device = 'dpc'", []).unwrap();
        assert_eq!(kind_of(&conn, "dpc").unwrap(), Kind::Android);
    }

    #[test]
    fn forgotten_ids_lists_every_mark() {
        let conn = mem();
        theirs(&conn, "dphone", 1, 1_000_000);
        theirs(&conn, "dother", 1, 1_000_000);
        forget(&conn, "dphone").unwrap();
        forget(&conn, "origin-dother").unwrap();
        let mut ids = forgotten_ids(&conn).unwrap();
        ids.sort();
        assert_eq!(ids, ["dother", "dphone"]);
    }

    #[test]
    fn a_finished_pairing_clears_the_forgotten_marks_and_names_the_device() {
        let conn = mem();
        theirs(&conn, "dphone", 1, 1_000_000);
        forget(&conn, "dphone").unwrap();
        assert!(is_forgotten(&conn, "dphone"));
        note_paired(&conn, "dphone", "Mira's phone").unwrap();
        assert!(!is_forgotten(&conn, "dphone"));
        assert_eq!(roster(&conn, 10_000).unwrap().peers[0].name, "Mira's phone");
        assert!(note_paired(&conn, "", "x").is_err());
    }

    #[test]
    fn pairing_again_keeps_the_name_already_chosen() {
        let conn = mem();
        note_paired(&conn, "dphone", "Mira's phone").unwrap();
        rename(&conn, Some("dphone"), "Kitchen phone").unwrap();
        assert_eq!(note_paired(&conn, "dphone", "Mira's phone").unwrap(), "Kitchen phone");
    }

    #[test]
    fn pairing_one_device_does_not_welcome_back_another_forgotten_one() {
        let conn = mem();
        forget(&conn, "dphone").unwrap();
        forget(&conn, "dother").unwrap();
        note_paired(&conn, "dphone", "Phone").unwrap();
        assert!(!is_forgotten(&conn, "dphone"));
        assert!(is_forgotten(&conn, "dother"));
    }

    #[test]
    fn without_a_receipt_behind_by_is_zero_rather_than_fabricated_from_mtime() {
        let conn = mem();
        theirs(&conn, "ddeck", 1, 1_000_000);
        let own = session_events::device_id(&conn).unwrap();
        theirs(&conn, own.as_str(), 1, 5_000_000);
        theirs(&conn, own.as_str(), 2, 6_000_000);
        let r = roster(&conn, 10_000).unwrap();
        let deck = r.peers.iter().find(|p| p.id == "ddeck").unwrap();
        assert_eq!(deck.behind_by, 0, "no receipt means we do not fabricate behind_by from timestamps");
    }

    #[test]
    fn folder_receipt_sets_via_folder_exact_behind_by_and_never_regresses_a_newer_lan_exchange() {
        let conn = mem();
        theirs(&conn, "ddeck", 1, 1_000_000);
        let own = session_events::device_id(&conn).unwrap();
        theirs(&conn, own.as_str(), 1, 2_000_000);
        theirs(&conn, own.as_str(), 2, 3_000_000);
        let now = chrono::Utc::now().timestamp();
        note_folder_reached(&conn, "ddeck", &BTreeMap::from([(own.as_str().to_string(), 1)]), now - 120);
        let r = roster(&conn, now).unwrap();
        let deck = r.peers.iter().find(|p| p.id == "ddeck").unwrap();
        assert_eq!((deck.via, deck.behind_by), (Via::Folder, 1));
        assert!(deck.last_seen_secs.unwrap() >= 120);

        // A newer LAN exchange advances the vector and seen timestamp.
        note_reached(&conn, "ddeck", &BTreeMap::from([(own.as_str().to_string(), 2)]));
        // Re-reading an older folder receipt must not regress either `via`, `last_seen`, or `behind_by`.
        note_folder_reached(&conn, "ddeck", &BTreeMap::from([(own.as_str().to_string(), 1)]), now - 300);
        let r2 = roster(&conn, now + 5).unwrap();
        let deck2 = r2.peers.iter().find(|p| p.id == "ddeck").unwrap();
        assert_eq!((deck2.via, deck2.behind_by), (Via::Network, 0));

        // A future file mtime is capped at local now.
        let future_mtime = now + 86_400;
        note_folder_reached(&conn, "ddeck", &BTreeMap::from([(own.as_str().to_string(), 2)]), future_mtime);
        let (seen_at, _) = heard_from(&conn, None, "ddeck").unwrap().unwrap();
        assert!(seen_at <= chrono::Utc::now().timestamp() + 1);

        // Re-reading the same unchanged future-dated receipt after a LAN sync must not clobber Via::Network.
        note_reached_at(&conn, "ddeck", &BTreeMap::from([(own.as_str().to_string(), 2)]), seen_at + 10, Via::Network);
        note_folder_reached(&conn, "ddeck", &BTreeMap::from([(own.as_str().to_string(), 2)]), future_mtime);
        let (seen_after, via_after) = heard_from(&conn, None, "ddeck").unwrap().unwrap();
        assert_eq!(seen_after, seen_at + 10);
        assert_eq!(via_after, Via::Network);
    }

    #[test]
    fn forgotten_peer_streams_never_cause_permanent_behind_by_lag() {
        let conn = mem();
        theirs(&conn, "ddeck", 1, 1_000_000);
        theirs(&conn, "dlost", 1, 1_500_000);
        theirs(&conn, "dlost", 2, 1_600_000);
        let own = session_events::device_id(&conn).unwrap();
        theirs(&conn, own.as_str(), 1, 2_000_000);
        forget(&conn, "dlost").unwrap();

        // A new peer holding all of our live events (without `dlost`'s historical stream) is not behind.
        let now = chrono::Utc::now().timestamp();
        note_folder_reached(&conn, "ddeck", &BTreeMap::from([(own.as_str().to_string(), 1)]), now);
        let r = roster(&conn, now).unwrap();
        let deck = r.peers.iter().find(|p| p.id == "ddeck").unwrap();
        assert_eq!(deck.behind_by, 0);

        // Our own receipt marks forgotten streams as FORGOTTEN so remaining peers don't count us behind on them.
        let receipt = held_for_receipt(&conn).unwrap();
        assert_eq!(receipt.get("dlost"), Some(&moth_core::events::lan::FORGOTTEN));
        assert_eq!(receipt.get("origin-dlost"), Some(&moth_core::events::lan::FORGOTTEN));
    }
}
