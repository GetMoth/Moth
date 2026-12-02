//! Which owned entries are games. Classification is pure (`moth_core::game_kind`); this module
//! feeds it what is stored, writes the verdicts to `game_kinds`, and merges them with the person's
//! own calls (`prefs.kind_choice`, which always win). Nothing is deleted: a not-game keeps its row
//! in `owned_games` and any sessions. See src-tauri/README.md "Games and not-games".

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::Result;
use rusqlite::{params, Connection};

use moth_core::game_kind::{self, Choice, Kind, KindIn, StoreMeta, Verdict};
use moth_core::stores::Store;

use crate::prefs::Prefs;

/// A stored verdict.
pub struct KindRow {
    pub kind: Kind,
    pub reason: String,
    pub parent: Option<String>,
    pub meta: StoreMeta,
}

pub use moth_core::game_kind::KindState;

/// Hand-added and unknown-namespace entries are the person's own: never classified.
fn classifiable(appid: &str) -> bool {
    !matches!(Store::of(appid), Store::Local | Store::Emulated | Store::Other)
}

pub fn load_rows(conn: &Connection) -> Result<HashMap<String, KindRow>> {
    let mut stmt = conn.prepare("SELECT appid, kind, reason, parent, meta FROM game_kinds")?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().map(|(appid, kind, reason, parent, meta)| (appid, KindRow { kind: Kind::from_key(&kind), reason, parent, meta: StoreMeta::from_json(&meta) })).collect())
}

fn owned_names(conn: &Connection) -> Result<BTreeMap<String, String>> {
    let mut stmt = conn.prepare("SELECT appid, name FROM owned_games")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().filter(|(appid, _)| classifiable(appid)).collect())
}

fn meta_for(appid: &str, fresh: &HashMap<String, StoreMeta>, rows: &HashMap<String, KindRow>, steam_types: &HashMap<String, String>) -> StoreMeta {
    if let Some(meta) = fresh.get(appid).filter(|m| !m.is_empty()) {
        return meta.clone();
    }
    if Store::of(appid) == Store::Steam {
        return StoreMeta { store_type: steam_types.get(appid).cloned(), ..Default::default() };
    }
    rows.get(appid).map(|r| r.meta.clone()).unwrap_or_default()
}

fn write_verdicts(conn: &Connection, entries: &[(&String, &StoreMeta, &Verdict, Option<&str>)]) -> Result<()> {
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    crate::db::write(conn, |tx| {
    // Compiled once for the whole library, not once per entry.
    let mut upsert = tx.prepare_cached(
        "INSERT INTO game_kinds (appid, kind, reason, source, confidence, parent, meta, decided_at, announced) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)
         ON CONFLICT(appid) DO UPDATE SET
           announced = CASE WHEN excluded.kind != game_kinds.kind THEN 0 ELSE game_kinds.announced END,
           decided_at = CASE WHEN excluded.kind != game_kinds.kind THEN excluded.decided_at ELSE game_kinds.decided_at END,
           kind = excluded.kind, reason = excluded.reason, source = excluded.source, confidence = excluded.confidence, parent = excluded.parent, meta = excluded.meta",
    )?;
    for (appid, meta, v, parent) in entries {
        upsert.execute(params![appid, v.kind.key(), v.reason, v.source.key(), v.confidence.key(), parent, meta.to_json(), at])?;
    }
    Ok(())
    })
}

/// Classifies every owned entry from what is stored (names, Steam's cached type and genres, the
/// metadata the last library fetch kept) plus `fresh` metadata a fetch just received, and writes the
/// verdicts. Offline and idempotent. The person's calls are not touched: they live in the prefs.
pub fn reclassify(conn: &Connection, data_dir: &Path, fresh: &HashMap<String, StoreMeta>) -> Result<()> {
    let owned = owned_names(conn)?;
    let rows = load_rows(conn)?;
    let (types, genres) = (crate::bridge::read_steam_types(data_dir).unwrap_or_default(), crate::bridge::read_genres(data_dir).unwrap_or_default());
    let metas: Vec<StoreMeta> = owned.keys().map(|a| meta_for(a, fresh, &rows, &types)).collect();
    let none: Vec<String> = vec![];
    let items: Vec<KindIn> = owned.iter().zip(&metas).map(|((appid, name), meta)| KindIn { appid, name, meta, genres: genres.get(appid).unwrap_or(&none) }).collect();
    let verdicts = game_kind::classify_library(&items);
    let parents = game_kind::parents(&items, &verdicts);
    let entries: Vec<(&String, &StoreMeta, &Verdict, Option<&str>)> =
        owned.keys().zip(&metas).zip(&verdicts).zip(&parents).map(|(((a, m), v), p)| (a, m, v, p.map(|i| items[i].appid))).collect();
    write_verdicts(conn, &entries)
}

/// Runs `reclassify` when some owned entry has never been classified: the first start after the
/// update, or a store connected without a sync. Quiet and offline.
pub fn ensure(conn: &Connection, data_dir: &Path) -> Result<()> {
    let missing: i64 = conn.query_row(
        "SELECT count(*) FROM owned_games o WHERE o.appid NOT LIKE 'local:%' AND NOT EXISTS (SELECT 1 FROM game_kinds k WHERE k.appid = o.appid)",
        [],
        |r| r.get(0),
    )?;
    if missing > 0 {
        reclassify(conn, data_dir, &HashMap::new())?;
    }
    Ok(())
}

fn choice_of(prefs: &Prefs, appid: &str) -> Option<Choice> {
    prefs.kind_choice.get(appid).and_then(|k| Choice::from_key(k))
}

/// The state of every classified entry, with the person's calls applied and each game's add-ons
/// listed. An entry with no row (hand-added games, not yet classified) is simply a game.
pub fn states(conn: &Connection, prefs: &Prefs, names: &HashMap<String, String>) -> Result<HashMap<String, KindState>> {
    let rows = load_rows(conn)?;
    let mut out: HashMap<String, KindState> =
        rows.iter().map(|(appid, r)| (appid.clone(), KindState { effective: game_kind::effective(r.kind, &r.reason, choice_of(prefs, appid)), includes: vec![] })).collect();
    for (appid, choice) in &prefs.kind_choice {
        if !out.contains_key(appid) {
            out.insert(appid.clone(), KindState { effective: game_kind::effective(Kind::Game, "", Choice::from_key(choice)), includes: vec![] });
        }
    }
    let mut children: Vec<(&String, &String, &String)> =
        rows.iter().filter(|(a, r)| r.parent.is_some() && out[*a].effective.hidden).filter_map(|(a, r)| Some((a, r.parent.as_ref()?, names.get(a)?))).collect();
    children.sort();
    for (_, parent, child_name) in children {
        if let (Some(state), Some(parent_name)) = (out.get_mut(parent), names.get(parent)) {
            state.includes.push(game_kind::child_label(parent_name, child_name));
        }
    }
    Ok(out)
}

/// How many entries were newly kept out of the Library since the last sync said so, then marks all
/// of them as said. Entries the person decided about are not news to them.
pub fn announce(conn: &Connection, prefs: &Prefs) -> Result<u32> {
    let mut stmt = conn.prepare("SELECT appid, kind FROM game_kinds WHERE announced = 0")?;
    let fresh = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);
    let news = fresh.iter().filter(|(appid, kind)| Kind::from_key(kind).hidden_by_default() && !prefs.kind_choice.contains_key(appid)).count();
    conn.execute("UPDATE game_kinds SET announced = 1 WHERE announced = 0", [])?;
    Ok(news as u32)
}

/// Owned entries the Library does not count as games now, per store.
pub fn hidden_by_store(conn: &Connection, prefs: &Prefs) -> Result<HashMap<Store, usize>> {
    let owned = owned_names(conn)?;
    let mut out = HashMap::new();
    for appid in states(conn, prefs, &HashMap::new())?.into_iter().filter(|(a, s)| s.effective.hidden && owned.contains_key(a)).map(|(a, _)| a) {
        *out.entry(Store::of(&appid)).or_default() += 1;
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests;
