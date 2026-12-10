use std::collections::BTreeMap;

use anyhow::Result;
use moth_core::events::sets::{changes, plan_identity_apply, is_unrecorded_seed, identity_changes, pref_key, IDENTITY_MERGE_PREFIX, IDENTITY_PREFIX, PREF_PREFIX};
use moth_core::events::skew::{self, Decoded, Unapplied};
use moth_core::events::Fact;
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Map, Value};

use crate::session_events::{emit, emit_keeping_stamp, emit_seed, has_events_under, present_prefix};

fn table_identities(conn: &Connection) -> Result<BTreeMap<String, String>> {
    let mut stmt = conn.prepare("SELECT appid, canonical_id FROM game_identity")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(crate) fn identity_links(conn: &Connection) -> Result<BTreeMap<String, String>> {
    Ok(present_prefix(conn, IDENTITY_PREFIX, str::to_string)?.into_iter().filter_map(|(k, v)| Some((k.strip_prefix(IDENTITY_PREFIX)?.to_string(), v.as_str()?.to_string()))).collect())
}

pub(crate) fn identity_merge_flags(conn: &Connection) -> Result<BTreeMap<String, bool>> {
    Ok(present_prefix(conn, IDENTITY_MERGE_PREFIX, str::to_string)?.into_iter().filter_map(|(k, v)| Some((k.strip_prefix(IDENTITY_MERGE_PREFIX)?.to_string(), v.as_bool()?))).collect())
}

fn is_merged(flags: &BTreeMap<String, bool>, appid: &str) -> bool {
    flags.get(appid).copied().unwrap_or_else(|| appid.starts_with("local:"))
}

fn unnamed_main_games(conn: &Connection) -> Result<Vec<(String, String)>> {
    let links = table_identities(conn)?;
    let mut out = Vec::new();
    for alias in hidden_aliases(conn)? {
        let Some(main) = links.get(&alias) else { continue };
        let name: Option<String> = conn.query_row("SELECT name FROM local_games WHERE appid = ?1", [&alias], |r| Ok(r.get::<_, String>(0).ok())).optional()?.flatten();
        let named: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM local_games WHERE appid = ?1)", [main], |r| r.get(0))?;
        let logged = crate::session_events::has_events_for(conn, &pref_key("local_games", std::slice::from_ref(main)))?;
        if let (Some(name), false, false) = (name, named, logged) {
            out.push((main.clone(), name));
        }
    }
    Ok(out)
}

fn name_main_games(conn: &Connection, names: &[(String, String)]) -> Result<()> {
    for (main, name) in names {
        let named: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM local_games WHERE appid = ?1)", [main], |r| r.get(0))?;
        if named {
            continue;
        }
        if crate::repo::synced_game(main) {
            put_many_unchosen(conn, &crate::repo::current_user(conn)?, vec![("local_games", vec![main.clone()], Some(Value::from(name.as_str())))])?;
        } else {
            crate::repo::insert_local_game(conn, main, name)?;
        }
    }
    Ok(())
}

fn has_sessions(conn: &Connection, appid: Option<&String>) -> bool {
    appid.is_some_and(|appid| conn.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE appid = ?1)", [appid], |r| r.get::<_, bool>(0)).unwrap_or(false))
}

/// The merged aliases the link table itself holds (not the log), whose `local_games` row is still here.
fn held_aliases(conn: &Connection) -> Result<Vec<String>> {
    let flags = identity_merge_flags(conn)?;
    let mut out = Vec::new();
    for (alias, canonical) in table_identities(conn)? {
        if alias != canonical && flags.get(&alias) == Some(&true) && conn.query_row("SELECT EXISTS(SELECT 1 FROM local_games WHERE appid = ?1)", [&alias], |r| r.get::<_, bool>(0))? {
            out.push(alias);
        }
    }
    Ok(out)
}

pub fn merged_aliases(conn: &Connection) -> Result<std::collections::BTreeSet<String>> {
    let flags = identity_merge_flags(conn)?;
    Ok(identity_links(conn)?.into_iter().filter(|(a, c)| a != c && is_merged(&flags, a)).map(|(a, _)| a).collect())
}

pub fn hidden_aliases(conn: &Connection) -> Result<std::collections::BTreeSet<String>> {
    let flags = identity_merge_flags(conn)?;
    Ok(table_identities(conn)?.into_iter().filter(|(a, c)| a != c && flags.get(a) == Some(&true)).map(|(a, _)| a).collect())
}

/// Records every difference between `game_identity` and what the log last said as a `Set`. Called after
/// each write to the table (a link made or cleared by hand, an undo, a merge), so the log carries the
/// same history. Returns how many sets were written.
pub fn sync_identities(conn: &Connection) -> Result<usize> {
    let recorded = identity_links(conn)?;
    let changes = identity_changes(&recorded, &table_identities(conn)?);
    let n = changes.len();
    let flags = identity_merge_flags(conn)?;
    for (key, value) in changes {
        let flag = value.is_null().then(|| key.strip_prefix(IDENTITY_PREFIX).filter(|appid| flags.contains_key(*appid)).map(|appid| format!("{IDENTITY_MERGE_PREFIX}{appid}"))).flatten();
        emit(conn, Fact::Set { key, value }, Some("manual"))?;
        if let Some(flag_key) = flag {
            emit(conn, Fact::Set { key: flag_key, value: Value::Null }, Some("manual"))?;
        }
    }
    Ok(n)
}

/// What the log says the links are, for checking against the table.
pub fn recorded_identities(conn: &Connection) -> Result<BTreeMap<String, String>> {
    identity_links(conn)
}

/// A table the person edits, read as rows: the first `keys` columns of the query are the row's key and
/// the rest are its value.
struct Synced {
    table: &'static str,
    query: &'static str,
    keys: usize,
}

/// Settings describe the device they are on, so only the switches in `moth_core::device_settings::SYNCED_TOGGLES` are read for the log; no multi-choice value is. Rows of the others are never recorded or applied, and the values already on a device stay as they are. The one kind of `settings_values` row that travels is a theme key (`licence:<id>`, `licences.rs`): it is the person's, not the device's.
const SETTINGS: [Synced; 2] = [
    Synced { table: "settings_values", query: "SELECT uuid, key, value FROM settings_values WHERE substr(key, 1, 8) = 'licence:'", keys: 2 },
    Synced {
        table: "settings_toggles",
        query: "SELECT uuid, key, enabled FROM settings_toggles WHERE key IN ('goals_and_streaks', 'public_rewind_link', 'share_hours', 'share_top', 'share_type', 'share_genres', 'share_achievements', 'share_dropped', 'device_android', 'device_ios')",
        keys: 2,
    },
];

const LISTS: [Synced; 40] = [
    Synced { table: "prefs_queue", query: "SELECT uuid, appid, position FROM prefs_queue", keys: 2 },
    Synced { table: "plan_pins", query: "SELECT uuid, appid, lane FROM plan_pins", keys: 2 },
    Synced { table: "plan_due", query: "SELECT uuid, appid, due FROM plan_due", keys: 2 },
    Synced { table: "plan_due_release", query: "SELECT uuid, appid, release_appid FROM plan_due_release", keys: 2 },
    Synced { table: "game_goals", query: "SELECT uuid, appid, body FROM game_goals", keys: 2 },
    Synced { table: "prefs_length_choice", query: "SELECT uuid, appid, length FROM prefs_length_choice", keys: 2 },
    Synced { table: "saved_views", query: "SELECT uuid, id, body FROM saved_views", keys: 2 },
    Synced { table: "plan_reminders", query: "SELECT uuid, day, appid FROM plan_reminders", keys: 2 },
    Synced { table: "shelves", query: "SELECT uuid, name, 1 FROM shelves", keys: 2 },
    Synced { table: "shelf_games", query: "SELECT s.uuid, s.name, g.appid, 1 FROM shelf_games g JOIN shelves s ON s.id = g.shelf_id", keys: 3 },
    Synced { table: "prefs_scalar", query: SCALAR_QUERY, keys: 2 },
    Synced { table: "prefs_endless", query: "SELECT uuid, appid, 1 FROM prefs_endless", keys: 2 },
    Synced { table: "prefs_wishlist", query: "SELECT uuid, appid, 1 FROM prefs_wishlist", keys: 2 },
    Synced { table: "prefs_wishlist_alerts", query: "SELECT uuid, appid, 1 FROM prefs_wishlist_alerts", keys: 2 },
    Synced { table: "prefs_wishlist_dismissed", query: "SELECT uuid, appid, 1 FROM prefs_wishlist_dismissed", keys: 2 },
    Synced { table: "prefs_wishlist_origin", query: "SELECT uuid, appid, origin FROM prefs_wishlist_origin", keys: 2 },
    Synced { table: "prefs_wishlist_added", query: "SELECT uuid, appid, added FROM prefs_wishlist_added", keys: 2 },
    Synced { table: "prefs_hidden", query: "SELECT uuid, appid, 1 FROM prefs_hidden", keys: 2 },
    Synced { table: "prefs_dismissed_gaps", query: "SELECT uuid, gap_key, 1 FROM prefs_dismissed_gaps", keys: 2 },
    Synced { table: "prefs_completed", query: "SELECT uuid, appid, completed_at FROM prefs_completed", keys: 2 },
    Synced { table: "prefs_finished_before_moth", query: "SELECT uuid, appid, 1 FROM prefs_finished_before_moth", keys: 2 },
    Synced { table: "prefs_dropped", query: "SELECT uuid, appid, dropped_at FROM prefs_dropped", keys: 2 },
    Synced { table: "prefs_set_aside", query: "SELECT uuid, appid, set_at FROM prefs_set_aside", keys: 2 },
    Synced { table: "prefs_ownership", query: "SELECT uuid, appid, kind FROM prefs_ownership", keys: 2 },
    Synced { table: "prefs_kind_choice", query: "SELECT uuid, appid, choice FROM prefs_kind_choice", keys: 2 },
    Synced { table: "prefs_hour_fixes", query: "SELECT uuid, appid, hours FROM prefs_hour_fixes", keys: 2 },
    Synced { table: "prefs_manual_times", query: "SELECT uuid, appid, hours FROM prefs_manual_times", keys: 2 },
    Synced { table: "prefs_worth_noting", query: "SELECT uuid, appid, kind, state FROM prefs_worth_noting", keys: 3 },
    Synced { table: "recon_ignored", query: "SELECT uuid, appid, store, store_minutes FROM recon_ignored", keys: 3 },
    Synced { table: "inbox_dismissed", query: "SELECT uuid, key, dismissed_at FROM inbox_dismissed", keys: 2 },
    Synced { table: "acquisition_decisions", query: "SELECT appid, verdict FROM acquisition_decisions", keys: 1 },
    Synced { table: "fill_hours_dismissed", query: "SELECT appid, 1 FROM fill_hours_dismissed", keys: 1 },
    Synced { table: "session_checks", query: "SELECT uuid, coalesce(event_id, start), answer FROM session_checks", keys: 2 },
    Synced { table: "ignored_processes", query: "SELECT key, 1 FROM ignored_processes", keys: 1 },
    Synced { table: "choice_rules", query: "SELECT kind, scope, choice FROM choice_rules", keys: 2 },
    Synced { table: "local_games", query: "SELECT appid, name FROM local_games WHERE appid NOT LIKE 'emu:%'", keys: 1 },
    Synced { table: "shared_games", query: "SELECT appid, name FROM shared_games", keys: 1 },
    Synced { table: "shared_minutes", query: "SELECT appid, minutes FROM shared_games WHERE minutes > 0", keys: 1 },
    Synced { table: "imported_hours", query: "SELECT uuid, appid, hours, source, imported_at FROM imported_hours", keys: 2 },
    Synced { table: "profile", query: PROFILE_QUERY, keys: 2 },
];

/// The local profile as three rows (`name`, `handle`, `avatar`), one `Set` each; the avatar row is the small synced copy of the picture (`avatar::synced_copy`), an empty string once it was removed.
const PROFILE_QUERY: &str = "SELECT uuid, 'name', display_name FROM profiles WHERE display_name IS NOT NULL \
    UNION ALL SELECT uuid, 'handle', handle FROM account WHERE handle IS NOT NULL \
    UNION ALL SELECT uuid, 'avatar', data FROM profile_avatar";

/// The scalar preferences, one synced row each (`prefs_scalar`, keyed by column name), so a device that changes one setting never carries the others along. The first four are never null; the last two are removed from the log when cleared.
const SCALAR_COLUMNS: [&str; 8] = ["hours_per_week", "goal", "sort_order", "milestones_seen_at", "plan_slots", "tracking_since", "onboarding_done", "week_start"];
const SCALAR_NULLABLE: [&str; 2] = ["milestones_seen_at", "tracking_since"];
const SCALAR_NUMBERS: [&str; 3] = ["hours_per_week", "plan_slots", "onboarding_done"];
const SCALAR_QUERY: &str = "SELECT uuid, 'hours_per_week', hours_per_week FROM prefs \
    UNION ALL SELECT uuid, 'goal', goal FROM prefs \
    UNION ALL SELECT uuid, 'sort_order', sort_order FROM prefs \
    UNION ALL SELECT uuid, 'milestones_seen_at', milestones_seen_at FROM prefs WHERE milestones_seen_at IS NOT NULL \
    UNION ALL SELECT uuid, 'plan_slots', plan_slots FROM prefs \
    UNION ALL SELECT uuid, 'tracking_since', tracking_since FROM prefs WHERE tracking_since IS NOT NULL \
    UNION ALL SELECT uuid, 'onboarding_done', onboarding_done FROM prefs \
    UNION ALL SELECT uuid, 'week_start', week_start FROM prefs";

/// Before the scalar preferences had a row each, all eight were one array under `pref:prefs:`. Devices that have not updated still write it; it is read, never written.
fn legacy_prefs_key() -> String {
    pref_key("prefs", &[])
}

fn scalar_key(column: &str) -> String {
    pref_key("prefs_scalar", &[column.to_string()])
}

fn scalar_default(column: &str) -> Value {
    let p = crate::prefs::Prefs::default();
    match column {
        "hours_per_week" => Value::from(p.hours_per_week),
        "goal" => Value::from(p.goal),
        "sort_order" => Value::from(p.sort_order),
        "plan_slots" => Value::from(p.plan_slots),
        "onboarding_done" => Value::from(i64::from(p.onboarding_done)),
        "week_start" => Value::from(p.week_start),
        _ => Value::Null,
    }
}

fn stamp_of(conn: &Connection, key: &str) -> Result<Option<(i64, i64)>> {
    Ok(conn.query_row("SELECT wall_ms, counter FROM set_latest WHERE key = ?1", [key], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
}

/// Folds the old one-array row into the per-column keys, by `legacy_holding`.
fn fold_legacy_prefs(conn: &Connection, recorded: &mut BTreeMap<String, Value>) -> Result<()> {
    let Some(legacy) = recorded.remove(&legacy_prefs_key()) else { return Ok(()) };
    for (column, value) in legacy_holding(conn, &legacy)? {
        let key = scalar_key(column);
        if value.is_null() {
            recorded.remove(&key);
        } else {
            recorded.insert(key, value);
        }
    }
    Ok(())
}

/// The columns the old one-array row holds, with its element for each: a column takes the row's value when the log has
/// no value of its own for it, or the row is newer (a device that has not updated wrote it). The projection
/// (`fold_legacy_prefs`) and the Undo rule (`pref_holder`, `pref_chosen_since`) both decide by this.
fn legacy_holding(conn: &Connection, legacy: &Value) -> Result<Vec<(&'static str, Value)>> {
    let Ok((Value::Array(values), _)) = known_form("prefs", legacy) else { return Ok(Vec::new()) };
    let legacy_stamp = stamp_of(conn, &legacy_prefs_key())?;
    let mut out = Vec::new();
    for (column, value) in SCALAR_COLUMNS.iter().zip(values) {
        let own = stamp_of(conn, &scalar_key(column))?;
        if own.is_none() || legacy_stamp > own {
            out.push((*column, value));
        }
    }
    Ok(out)
}

/// Whether the old one-array row holds a prefs column now (`legacy_holding`).
fn legacy_holds(conn: &Connection, column: &str) -> Result<bool> {
    let Some(legacy) = present_prefix(conn, &legacy_prefs_key(), norm)?.remove(&legacy_prefs_key()) else { return Ok(false) };
    Ok(legacy_holding(conn, &legacy)?.iter().any(|(c, _)| *c == column))
}

fn json_of(v: Sql) -> Value {
    match v {
        Sql::Null => Value::Null,
        Sql::Integer(i) => Value::from(i),
        Sql::Real(f) => Value::from(f),
        Sql::Text(t) => Value::String(t),
        Sql::Blob(b) => Value::String(format!("{} bytes", b.len())),
    }
}

fn text_of(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

const NO_PROFILE: [&str; 7] = ["acquisition_decisions", "fill_hours_dismissed", "ignored_processes", "choice_rules", "local_games", "shared_games", "shared_minutes"];

fn has_profile(table: &str) -> bool {
    !NO_PROFILE.contains(&table)
}

/// Sets are kept without the profile id, so devices whose profile ids differ still agree on a row's
/// key; older sets that carry one are read as if they did not.
fn norm(key: &str) -> String {
    let Some(rest) = key.strip_prefix(PREF_PREFIX) else {
        return key.to_string();
    };
    let Some((table, parts)) = rest.split_once(':') else {
        return key.to_string();
    };
    let Some(t) = LISTS.iter().chain(SETTINGS.iter()).find(|t| t.table == table).filter(|t| has_profile(t.table)) else {
        return key.to_string();
    };
    let count = parts.split(moth_core::events::sets::KEY_SEPARATOR).count();
    if count != t.keys || (t.keys == 1 && parts.is_empty()) {
        return key.to_string();
    }
    format!("{PREF_PREFIX}{table}:{}", parts.split_once(moth_core::events::sets::KEY_SEPARATOR).map_or("", |(_, tail)| tail))
}

fn recorded_prefs(conn: &Connection) -> Result<BTreeMap<String, Value>> {
    let mut recorded = present_prefix(conn, PREF_PREFIX, norm)?;
    recorded.retain(|key, _| !moth_core::device_settings::is_device_only_key(key));
    fold_legacy_prefs(conn, &mut recorded)?;
    Ok(recorded)
}

/// Whether this version writes a multi-column row as an object keyed by column. Off until every
/// device reads objects; a row that arrived with fields from a newer version is written back keyed so
/// those fields survive.
const WRITE_KEYED: bool = false;

const MAX_SHARED_MINUTES: i64 = 60 * 24 * 366 * 100;

fn spec_of(table: &str) -> Option<&'static Write> {
    WRITES.iter().chain(WRITES_UNPROFILED.iter()).find(|s| s.table == table)
}

fn value_columns(table: &str) -> Vec<&'static str> {
    match table {
        "shelves" | "shelf_games" => Vec::new(),
        "session_checks" => vec!["answer"],
        _ => spec_of(table).map(|s| s.values.to_vec()).unwrap_or_default(),
    }
}

fn table_of(key: &str) -> Option<&str> {
    key.strip_prefix(PREF_PREFIX)?.split_once(':').map(|(table, _)| table)
}

/// A recorded value in the form `rows_of` reads the table in, and the fields of columns this version
/// does not have; `Err` says why this version cannot store the value.
fn known_form(table: &str, value: &Value) -> Result<(Value, Map<String, Value>), String> {
    let columns = value_columns(table);
    match skew::decode(&columns, value) {
        Decoded::Unapplied(why) => Err(why),
        Decoded::Row { values, extras } => {
            let known = match columns.len() {
                0 => Value::from(1),
                1 => values.into_iter().next().unwrap_or(Value::Null),
                _ => Value::Array(values),
            };
            Ok((known, extras))
        }
    }
}

fn load_unapplied(conn: &Connection) -> Result<Vec<Unapplied>> {
    let mut stmt = conn.prepare("SELECT key, value, local FROM set_unapplied")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (key, value, local) = row?;
        let (Ok(value), local) = (serde_json::from_str(&value), local.and_then(|t| serde_json::from_str(&t).ok())) else { continue };
        out.push(Unapplied { key, value, local });
    }
    Ok(out)
}

fn extras_of(conn: &Connection, key: &str) -> Result<Map<String, Value>> {
    let text: Option<String> = conn.query_row("SELECT extras FROM set_extras WHERE key = ?1", [key], |r| r.get(0)).optional()?;
    Ok(text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default())
}

fn store_extras(conn: &Connection, key: &str, extras: &Map<String, Value>) -> Result<()> {
    if extras.is_empty() {
        conn.execute("DELETE FROM set_extras WHERE key = ?1", [key])?;
    } else {
        conn.execute("INSERT OR REPLACE INTO set_extras (key, extras) VALUES (?1, ?2)", rusqlite::params![key, Value::Object(extras.clone()).to_string()])?;
    }
    Ok(())
}

/// The value to record for a row read from the table: keyed, with the fields a newer version sent,
/// when there are any (or when this version always writes keyed).
fn outgoing(conn: &Connection, key: &str, value: Value) -> Result<Value> {
    let Some(table) = table_of(key) else { return Ok(value) };
    let columns = value_columns(table);
    let extras = extras_of(conn, key)?;
    if columns.len() == 1 && !extras.is_empty() {
        let mut object = extras;
        object.insert(columns[0].to_string(), value);
        return Ok(Value::Object(object));
    }
    if columns.len() < 2 || !(WRITE_KEYED || !extras.is_empty()) {
        return Ok(value);
    }
    let Value::Array(values) = &value else { return Ok(value) };
    Ok(skew::encode(&columns, values, &extras, true))
}

/// The recorded rows this device can hold, as the tables read: an answer for a session that has not
/// arrived here yet stays in the log, unapplied and unrecorded as removed, and is written when the
/// session is imported. A value this version refused is read as what the table holds, so nothing is
/// recorded about it; a value from a newer version is read as its known columns.
fn local_recorded(conn: &Connection) -> Result<BTreeMap<String, Value>> {
    let mut recorded = recorded_prefs(conn)?;
    let held = load_unapplied(conn)?;
    if !held.is_empty() {
        let mut current = BTreeMap::new();
        for t in LISTS.iter().chain(SETTINGS.iter()).filter(|t| held.iter().any(|h| table_of(&h.key) == Some(t.table))) {
            current.extend(rows_of(conn, t)?);
        }
        skew::hold_back(&mut recorded, &held, &current);
    }
    for (key, value) in recorded.iter_mut() {
        if let Some((known, _)) = table_of(key).and_then(|table| known_form(table, value).ok()) {
            *value = known;
        }
    }
    let prefix = format!("{PREF_PREFIX}session_checks:");
    let current = rows_of(conn, LISTS.iter().find(|t| t.table == "session_checks").expect("session_checks is a synced list"))?;
    recorded.retain(|key, _| !key.starts_with(&prefix) || current.contains_key(key) || session_known(conn, &key[prefix.len()..]));
    let prefix = format!("{PREF_PREFIX}shared_minutes:");
    let current = rows_of(conn, synced_table("shared_minutes").expect("shared_minutes is a synced list"))?;
    recorded.retain(|key, _| !key.starts_with(&prefix) || current.contains_key(key) || shared_game_known(conn, &key[prefix.len()..]));
    Ok(recorded)
}

fn shared_game_known(conn: &Connection, appid: &str) -> bool {
    conn.query_row("SELECT count(*) > 0 FROM shared_games WHERE appid = ?1", [appid], |r| r.get(0)).unwrap_or(true)
}

fn session_known(conn: &Connection, answer_key: &str) -> bool {
    let found: rusqlite::Result<bool> = if crate::session_events::parse_id(answer_key).is_ok() {
        conn.query_row("SELECT count(*) > 0 FROM sessions WHERE event_id = ?1", [answer_key], |r| r.get(0))
    } else {
        conn.query_row("SELECT count(*) > 0 FROM sessions WHERE start = ?1", [answer_key], |r| r.get(0))
    };
    found.unwrap_or(true)
}

fn rows_of(conn: &Connection, t: &Synced) -> Result<BTreeMap<String, Value>> {
    let mut stmt = conn.prepare(t.query)?;
    let width = stmt.column_count();
    let rows = stmt.query_map([], |r| (0..width).map(|i| r.get::<_, Sql>(i).map(json_of)).collect::<rusqlite::Result<Vec<Value>>>())?;
    let aliases = if t.table == "local_games" { hidden_aliases(conn)? } else { Default::default() };
    let mut out = BTreeMap::new();
    for row in rows {
        let row = row?;
        let skip = usize::from(has_profile(t.table));
        let key: Vec<String> = row[skip..t.keys].iter().map(text_of).collect();
        if key.first().is_some_and(|appid| aliases.contains(appid)) {
            continue;
        }
        if key.iter().any(|part| part.contains(moth_core::events::sets::KEY_SEPARATOR)) {
            log::warn!("sync: leaving out a {} row whose key holds a control character", t.table);
            continue;
        }
        let value = if row.len() - t.keys == 1 { row[t.keys].clone() } else { Value::Array(row[t.keys..].to_vec()) };
        let value = serde_json::from_str(&value.to_string()).unwrap_or(value);
        out.insert(pref_key(t.table, &key), value);
    }
    Ok(out)
}

/// The rows of a synced table that may differ from the log as local edits. An empty picture row the log holds nothing
/// for is no picture, the same as no row: it is never recorded, so a projection of nothing cannot come back as a chosen
/// removal.
fn local_rows(conn: &Connection, t: &Synced, recorded: &BTreeMap<String, Value>) -> Result<BTreeMap<String, Value>> {
    let mut rows = rows_of(conn, t)?;
    if t.table == "profile" {
        let key = pref_key("profile", &["avatar".to_string()]);
        if !recorded.contains_key(&key) && rows.get(&key).is_some_and(|v| v.as_str() == Some("")) {
            rows.remove(&key);
        }
    }
    Ok(rows)
}

/// A scalar preference still at its default that neither its own key nor the old one-array row has ever carried a value for: nobody chose it, so it is recorded at wall time 0.
fn is_scalar_seed(conn: &Connection, table: &str, key: &str, value: &Value) -> Result<bool> {
    if table != "prefs_scalar" {
        return Ok(false);
    }
    let Some(column) = key.strip_prefix(&format!("{PREF_PREFIX}prefs_scalar:")) else { return Ok(false) };
    let known = has_events_under(conn, key)? || has_events_under(conn, &legacy_prefs_key())?;
    Ok(is_unrecorded_seed(known, value, &scalar_default(column)))
}

fn sync(conn: &Connection, tables: &[Synced]) -> Result<usize> {
    crate::db::write(conn, |conn| sync_in(conn, tables))
}

fn sync_in(conn: &Connection, tables: &[Synced]) -> Result<usize> {
    let recorded = local_recorded(conn)?;
    let mut n = 0;
    for t in tables {
        let prefix = format!("{PREF_PREFIX}{}:", t.table);
        let pending = changes(&prefix, &recorded, &local_rows(conn, t, &recorded)?);
        for (key, value) in pending {
            let value = if value.is_null() { value } else { outgoing(conn, &key, value)? };
            if is_scalar_seed(conn, t.table, &key, &value)? {
                emit_seed(conn, Fact::Set { key, value }, Some("manual"))?;
            } else {
                emit(conn, Fact::Set { key, value }, Some("manual"))?;
            }
            n += 1;
        }
    }
    Ok(n)
}

fn synced_table(table: &str) -> Option<&'static Synced> {
    LISTS.iter().chain(SETTINGS.iter()).find(|t| t.table == table)
}

/// One row edit for `put_many`: the table, the key columns after the profile id, and the new value
/// (`None` removes the row).
pub type Edit = (&'static str, Vec<String>, Option<Value>);

/// Records one row's new value in the log first, then writes it to the table as a projection of that
/// event. `None` removes the row. A value the log already holds records nothing. A row that is never
/// recorded (the device-only settings) is written to the table alone. Answers whether an event was
/// written.
pub fn put(conn: &Connection, uuid: &str, table: &'static str, parts: &[&str], value: Option<Value>) -> Result<bool> {
    let edit = (table, parts.iter().map(|p| (*p).to_string()).collect(), value);
    Ok(put_many(conn, uuid, vec![edit])? > 0)
}

/// `put` for several rows at once, in order; answers how many events it wrote.
pub fn put_many(conn: &Connection, uuid: &str, edits: Vec<Edit>) -> Result<usize> {
    crate::db::write(conn, |conn| {
        let recorded = local_recorded(conn)?;
        let mut n = 0;
        for (table, parts, value) in edits {
            n += usize::from(put_in(conn, uuid, &recorded, table, &parts, value, false)?);
        }
        Ok(n)
    })
}

/// `put_many` for values the person did not choose (first run's defaults): each is recorded at wall time 0, so
/// any value another device holds wins over it, and a row a real value already holds is left as it is.
pub fn put_many_unchosen(conn: &Connection, uuid: &str, edits: Vec<Edit>) -> Result<usize> {
    crate::db::write(conn, |conn| {
        let recorded = local_recorded(conn)?;
        let mut n = 0;
        for (table, parts, value) in edits {
            n += usize::from(put_in(conn, uuid, &recorded, table, &parts, value, true)?);
        }
        Ok(n)
    })
}

/// Records one profile row (`name` or `avatar`) as first run's Profile step (or the Undo of a finished setup) leaves
/// it. What the step puts there is this device's own step value, marked as the step's (`step_mark`): a seed while
/// nothing else holds the row, and an ordinary edit when it changes a value the person saw that this run's step did not
/// put there (another device's, or this device's from before the run). A removal, or an Undo, of the step's own value
/// retracts it and projects the row from what the log then holds, so what held the row before stands. A removal of a
/// value the step did not put there is the person's own removal of what they saw, recorded as an ordinary edit. README
/// "Synced profile".
pub fn record_profile_seed(conn: &Connection, field: &str, undoing: bool) -> Result<()> {
    crate::db::write(conn, |conn| {
        mark_open_run_seeds(conn)?;
        let key = pref_key("profile", &[field.to_string()]);
        let t = synced_table("profile").expect("profile is a synced list");
        let held = rows_of(conn, t)?.remove(&key).filter(|v| !v.is_null());
        let empty = held.as_ref().is_none_or(|v| field == "avatar" && v.as_str() == Some(""));
        let step_values = crate::session_events::own_live_step_values_of(conn, &key)?;
        let latest = crate::session_events::latest_event_of(conn, &key)?;
        let step_holds = latest.as_ref().is_some_and(|id| step_values.contains(id));
        let uuid = crate::repo::current_user(conn)?;
        if undoing || (empty && step_holds) {
            for target in step_values {
                emit(conn, Fact::Reverted { target }, Some("manual"))?;
            }
            if empty || crate::session_events::latest_event_of(conn, &key)?.is_some() {
                project_profile_row(conn, field, &key)?;
            } else {
                put_many_unchosen(conn, &uuid, vec![("profile", vec![field.to_string()], held)])?;
            }
        } else if empty {
            if latest.is_none() {
                project_profile_row(conn, field, &key)?;
            }
        } else if (latest.is_some() && !step_holds) || chosen_value_holds(conn, &key)? {
            if put_many(conn, &uuid, vec![("profile", vec![field.to_string()], held)])? > 0 {
                mark_step_value(conn, &key)?;
            }
        } else if put_many_unchosen(conn, &uuid, vec![("profile", vec![field.to_string()], held)])? > 0 {
            mark_step_value(conn, &key)?;
        }
        sync_lists(conn)?;
        Ok(())
    })
}

/// Marks the set this device just wrote for `key` as a value of the run's Profile step.
fn mark_step_value(conn: &Connection, key: &str) -> Result<()> {
    let own = crate::session_events::device_id(conn)?;
    if let Some(id) = crate::session_events::latest_event_of(conn, key)?.filter(|id| id.device == own) {
        conn.execute("INSERT OR REPLACE INTO install (key, value) VALUES (?1, ?2)", rusqlite::params![crate::session_events::step_mark(&id), key])?;
    }
    Ok(())
}

/// The `install` key that says the seeds of a build that did not mark them have been settled (`mark_open_run_seeds`).
const STEP_SEEDS_SETTLED: &str = "profile_step_seeds_settled";

/// Once per install, marks the seeds an older build wrote unmarked in the run still open. README "Synced profile".
pub(crate) fn mark_open_run_seeds(conn: &Connection) -> Result<()> {
    let settled: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM install WHERE key = ?1)", [STEP_SEEDS_SETTLED], |r| r.get(0))?;
    if settled {
        return Ok(());
    }
    let uuid = crate::repo::current_user(conn)?;
    if crate::first_run_state::is_open(crate::first_run_state::load(conn, &uuid)?.as_ref()) {
        let own = crate::session_events::device_id(conn)?;
        let [name, avatar] = ["name", "avatar"].map(|field| pref_key("profile", &[field.to_string()]));
        conn.execute(
            "INSERT OR IGNORE INTO install (key, value) SELECT ?1 || e.device || ':' || e.seq, e.target FROM event_log e
             WHERE e.device = ?2 AND e.kind = 'set' AND e.wall_ms = 0 AND e.target IN (?3, ?4)
             AND e.seq > coalesce((SELECT max(f.seq) FROM event_log f WHERE f.device = ?2 AND f.kind = 'set' AND f.target = ?5 AND (f.wall_ms > 0 OR json_extract(f.json, '$.payload.data.value') = 1)), 0)
             AND NOT EXISTS (SELECT 1 FROM event_log c WHERE c.target = e.device || ':' || e.seq AND c.kind IN ('reverted', 'restored'))",
            rusqlite::params![crate::session_events::STEP_MARK_PREFIX, own.as_str(), name, avatar, scalar_key("onboarding_done")],
        )?;
    }
    conn.execute("INSERT OR IGNORE INTO install (key, value) VALUES (?1, '1')", [STEP_SEEDS_SETTLED])?;
    Ok(())
}

/// A new run of first run (Settings' "Run setup again") starts with no step values: what an earlier run left is the
/// person's. Also called when this install takes a new device id, where the old marks name events it no longer owns.
pub fn forget_step_marks(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM install WHERE substr(key, 1, ?2) = ?1", rusqlite::params![crate::session_events::STEP_MARK_PREFIX, crate::session_events::STEP_MARK_PREFIX.len() as i64])?;
    conn.execute("INSERT OR IGNORE INTO install (key, value) VALUES (?1, '1')", [STEP_SEEDS_SETTLED])?;
    Ok(())
}

fn project_profile_row(conn: &Connection, field: &str, key: &str) -> Result<()> {
    let uuid = crate::repo::current_user(conn)?;
    let parts = [field.to_string()];
    match local_recorded(conn)?.get(key).filter(|v| !v.is_null()) {
        Some(v) => {
            write_row(conn, "profile", &uuid, &parts, v)?;
        }
        None => delete_row(conn, "profile", &uuid, &parts)?,
    }
    Ok(())
}

/// The paired device whose set holds the profile row (`name` or `avatar`), when it is not this install's: the row came
/// over by sync. First run's phone Profile step says so beside the field.
pub fn profile_writer(conn: &Connection, field: &str) -> Result<Option<String>> {
    let key = pref_key("profile", &[field.to_string()]);
    let own = crate::sync_peers::own_ids(conn)?;
    Ok(crate::session_events::latest_event_of(conn, &key)?.map(|id| moth_core::events::sessions::owner_of(id.device.as_str()).to_string()).filter(|d| !own.contains(d)))
}

/// Where a set sits in the log, ordered like the log: wall time, counter, device, sequence.
pub type PrefStamp = (i64, i64, String, i64);

/// What another device chose for a prefs column after a point in the log (`pref_chosen_since`).
#[derive(Debug, Clone, PartialEq)]
pub enum ChosenSince {
    /// The newest such choice is the value the column holds now.
    Holds,
    /// The newest such choice, which something newer has replaced since.
    Value(Value),
    /// No other device chose the column since.
    Nothing,
}

/// The key whose set holds a prefs column now: the old one-array row when it holds the column (`legacy_holds`), else the
/// column's own key.
fn column_source(conn: &Connection, column: &str) -> Result<String> {
    Ok(if legacy_holds(conn, column)? { legacy_prefs_key() } else { scalar_key(column) })
}

/// The log stamp of the set that holds a prefs column now (`column_source`), if any does.
pub fn pref_holder(conn: &Connection, column: &str) -> Result<Option<PrefStamp>> {
    let key = column_source(conn, column)?;
    Ok(conn.query_row("SELECT wall_ms, counter, device, seq FROM set_latest WHERE key = ?1", [&key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?)
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

/// The newest value another device chose for a prefs column (`hours_per_week`, `week_start`) in a set newer than
/// `since`: wall time above 0, not reverted, in the column's own key or in an old one-array row, whose element for the
/// column counts only when it differs from `baseline`. It holds when its key holds the column (`column_source`) and it
/// is that key's newest set. README "Undo of Finish leaves another device's hours alone".
pub fn pref_chosen_since(conn: &Connection, column: &str, since: Option<&PrefStamp>, baseline: &Value) -> Result<ChosenSince> {
    let own = crate::sync_peers::own_ids(conn)?;
    let (scalar, legacy_key) = (scalar_key(column), legacy_prefs_key());
    let holder = column_source(conn, column)?;
    let index = SCALAR_COLUMNS.iter().position(|c| *c == column);
    let (wall, counter, device, seq) = since.cloned().unwrap_or((-1, 0, String::new(), 0));
    let mut stmt = conn.prepare(
        "SELECT e.target, e.device, e.seq, e.json, e.wall_ms, e.counter FROM event_log e WHERE e.kind = 'set' AND e.target IN (?1, ?2) AND e.wall_ms > 0
         AND (e.wall_ms, e.counter, e.device, e.seq) > (?3, ?4, ?5, ?6)
         AND NOT EXISTS (SELECT 1 FROM event_log c WHERE c.target = e.device || ':' || e.seq AND c.kind IN ('reverted', 'restored'))
         ORDER BY e.wall_ms DESC, e.counter DESC, e.device DESC, e.seq DESC",
    )?;
    let rows = stmt
        .query_map(rusqlite::params![scalar, legacy_key, wall, counter, device, seq], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, (r.get::<_, i64>(4)?, r.get::<_, i64>(5)?)))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let holder_at = stamp_of(conn, &holder)?;
    for (key, device, seq, json, at) in rows {
        if key != holder && holder_at.is_some_and(|h| at >= h) {
            continue;
        }
        if own.contains(moth_core::events::sessions::owner_of(&device)) {
            continue;
        }
        let legacy = key == legacy_key;
        let Ok(event) = serde_json::from_str::<moth_core::events::Event>(&json) else { continue };
        let moth_core::events::Payload::Fact(Fact::Set { value, .. }) = event.payload else { continue };
        let value = if legacy {
            match (known_form("prefs", &value), index) {
                (Ok((Value::Array(values), _)), Some(i)) => values.get(i).cloned(),
                _ => None,
            }
        } else {
            known_form("prefs_scalar", &value).ok().map(|(v, _)| v)
        };
        let Some(value) = value.filter(|v| !v.is_null()) else { continue };
        if legacy && same_value(&value, baseline) {
            continue;
        }
        let holds = key == holder && crate::session_events::latest_event_of(conn, &key)?.is_some_and(|id| id.device.as_str() == device && id.seq == seq as u64);
        return Ok(if holds { ChosenSince::Holds } else { ChosenSince::Value(value) });
    }
    Ok(ChosenSince::Nothing)
}

/// Whether a value somebody chose (wall time above 0) holds this key: a row another device sent, or one the person edited.
pub(crate) fn chosen_value_holds(conn: &Connection, key: &str) -> Result<bool> {
    let wall: Option<i64> = conn.query_row("SELECT wall_ms FROM set_latest WHERE key = ?1", [key], |r| r.get(0)).optional()?;
    Ok(wall.is_some_and(|w| w > 0))
}

/// Whether the weekly hours or the week start hold a value somebody chose, here or on another device
/// (or in the old one-array row an older device wrote).
pub fn prefs_chosen(conn: &Connection) -> Result<bool> {
    for key in [scalar_key("hours_per_week"), scalar_key("week_start"), legacy_prefs_key()] {
        if chosen_value_holds(conn, &key)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn put_in(conn: &Connection, uuid: &str, recorded: &BTreeMap<String, Value>, table: &str, key_parts: &[String], value: Option<Value>, unchosen: bool) -> Result<bool> {
    let t = synced_table(table).ok_or_else(|| anyhow::anyhow!("{table} is not a synced table"))?;
    anyhow::ensure!(key_parts.len() + usize::from(has_profile(table)) == t.keys, "{table} is keyed by {} columns", t.keys);
    anyhow::ensure!(!key_parts.iter().any(|part| part.contains(moth_core::events::sets::KEY_SEPARATOR)), "a {table} key cannot hold a control character");
    let key = pref_key(table, key_parts);
    let prefix = format!("{PREF_PREFIX}{table}:");
    if unchosen && !moth_core::device_settings::is_device_only_key(&key) && (chosen_value_holds(conn, &key)? || (table == "prefs_scalar" && chosen_value_holds(conn, &legacy_prefs_key())?)) {
        return Ok(false);
    }
    let wrote = if moth_core::device_settings::is_device_only_key(&key) {
        false
    } else {
        let held = recorded.get(&key).filter(|v| !v.is_null());
        let unchanged = match (&value, held) {
            (None, None) => true,
            (Some(v), Some(h)) => v == h,
            _ => false,
        };
        if unchanged {
            false
        } else {
            let out = match &value {
                Some(v) => outgoing(conn, &key, v.clone())?,
                None => Value::Null,
            };
            if unchosen {
                emit_seed(conn, Fact::Set { key: key.clone(), value: out }, Some("manual"))?;
            } else {
                emit(conn, Fact::Set { key: key.clone(), value: out }, Some("manual"))?;
            }
            true
        }
    };
    match value {
        Some(v) => {
            write_row(conn, table, uuid, &parts_of(&key, &prefix), &v)?;
        }
        None => {
            delete_row(conn, table, uuid, &parts_of(&key, &prefix))?;
            store_extras(conn, &key, &Map::new())?;
        }
    }
    Ok(wrote)
}

/// What undoing a change to the preferences did: rows put back, and rows left alone because they
/// changed again since.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Undone {
    pub flipped: usize,
    pub blocked: usize,
}

/// Undoes a change that took the preferences from `before` to `after`: each row the change touched
/// that still holds what the change left gets the event that set it reverted in the log, and the table
/// follows the log; a row that was changed again since is left alone. A row whose old value the log does
/// not yield afterwards is set back to it.
pub fn revert_prefs(conn: &Connection, uuid: &str, before: &crate::prefs::Prefs, after: &crate::prefs::Prefs) -> Result<Undone> {
    crate::db::write(conn, |conn| {
        let recorded = local_recorded(conn)?;
        let mut undone = Undone::default();
        let mut restore: Vec<Edit> = Vec::new();
        for c in crate::prefs_rows::changes(before, after) {
            let key = pref_key(c.table, &c.parts);
            let current = recorded.get(&key).filter(|v| !v.is_null());
            if current != c.after.as_ref() {
                undone.blocked += 1;
                continue;
            }
            undone.flipped += 1;
            if let Some(target) = crate::session_events::latest_event_of(conn, &key)? {
                emit(conn, Fact::Reverted { target }, Some("manual"))?;
            }
            restore.push((c.table, c.parts, c.before));
        }
        if undone.flipped == 0 && undone.blocked > 0 {
            return Ok(undone);
        }
        let mut removals: Vec<Edit> = Vec::new();
        let mut writes: Vec<Edit> = Vec::new();
        for (table, parts, wanted) in restore {
            if wanted.is_none() {
                removals.push((table, parts, None));
            } else {
                writes.push((table, parts, wanted));
            }
        }
        removals.reverse();
        put_many(conn, uuid, removals)?;
        let (seeds, real): (Vec<Edit>, Vec<Edit>) = if prefs_chosen(conn)? { (Vec::new(), writes) } else { writes.into_iter().partition(|(table, parts, value)| is_default_seed(table, parts, value.as_ref())) };
        put_many_unchosen(conn, uuid, seeds)?;
        put_many(conn, uuid, real)?;
        Ok(undone)
    })
}

/// A weekly-hours or week-start row put back to a fresh profile's value while nobody chose one: it goes in as a seed, so an Undo cannot make that default beat another device's real value.
fn is_default_seed(table: &str, parts: &[String], value: Option<&Value>) -> bool {
    let fresh = crate::prefs::Prefs::default();
    table == "prefs_scalar"
        && match (parts.first().map(String::as_str), value) {
            (Some("hours_per_week"), Some(v)) => v.as_f64() == Some(fresh.hours_per_week),
            (Some("week_start"), Some(v)) => v.as_str() == Some(fresh.week_start.as_str()),
            _ => false,
        }
}

/// Sets the link of one game in the log and then in `game_identity`; `None` clears it.
pub fn put_identity(conn: &Connection, appid: &str, canonical: Option<&str>) -> Result<bool> {
    put_identity_as(conn, appid, canonical, None)
}

/// A link made by merging a duplicate away: other devices fold their local rows of the alias into the main game.
pub fn put_merged_identity(conn: &Connection, appid: &str, canonical: &str) -> Result<bool> {
    put_identity_as(conn, appid, Some(canonical), Some(true))
}

/// `merged`: `Some` writes the merge flag of the link, `None` keeps the flag it has (a new link gets `false`). A cleared link clears its flag.
pub fn put_identity_as(conn: &Connection, appid: &str, canonical: Option<&str>, merged: Option<bool>) -> Result<bool> {
    put_identity_stamped(conn, appid, canonical, merged, false)
}

/// Re-points a link at its root without making it newer: the new fact keeps the old link's stamp, so a person's later link still wins.
pub fn put_identity_flattened(conn: &Connection, appid: &str, root: &str) -> Result<bool> {
    put_identity_stamped(conn, appid, Some(root), None, true)
}

fn put_identity_stamped(conn: &Connection, appid: &str, canonical: Option<&str>, merged: Option<bool>, keep_stamp: bool) -> Result<bool> {
    crate::db::write(conn, |conn| {
        let key = format!("{IDENTITY_PREFIX}{appid}");
        let flag_key = format!("{IDENTITY_MERGE_PREFIX}{appid}");
        let held_flag = identity_merge_flags(conn)?.get(appid).copied();
        let wanted_flag = match canonical {
            None => None,
            Some(_) => merged.or(held_flag).or(Some(false)),
        };
        let mut flag_fact = (held_flag != wanted_flag).then(|| Fact::Set { key: flag_key, value: wanted_flag.map_or(Value::Null, Value::from) });
        if canonical.is_some() {
            if let Some(f) = flag_fact.take() {
                emit(conn, f, Some("manual"))?;
            }
        }
        let held = identity_links(conn)?.get(appid).cloned();
        let wrote = if held.as_deref() == canonical {
            false
        } else {
            let fact = Fact::Set { key: key.clone(), value: canonical.map_or(Value::Null, Value::from) };
            let stamp = if keep_stamp { crate::session_events::latest_rows(conn, &key)?.into_iter().find(|(k, ..)| *k == key).map(|(_, h, ..)| h) } else { None };
            match stamp {
                Some(stamp) => emit_keeping_stamp(conn, fact, Some("manual"), &stamp)?,
                None => emit(conn, fact, Some("manual"))?,
            };
            true
        };
        if let Some(f) = flag_fact.take() {
            emit(conn, f, Some("manual"))?;
        }
        match canonical {
            Some(c) => conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES (?1, ?2) ON CONFLICT(appid) DO UPDATE SET canonical_id = excluded.canonical_id", rusqlite::params![appid, c])?,
            None => conn.execute("DELETE FROM game_identity WHERE appid = ?1", [appid])?,
        };
        Ok(wrote)
    })
}

/// The rows of a synced table as the log sees them: the key columns after the profile id, and the value.
pub fn rows(conn: &Connection, table: &str) -> Result<Vec<(Vec<String>, Value)>> {
    let t = synced_table(table).ok_or_else(|| anyhow::anyhow!("{table} is not a synced table"))?;
    let prefix = format!("{PREF_PREFIX}{table}:");
    Ok(rows_of(conn, t)?.into_iter().map(|(key, value)| (parts_of(&key, &prefix), value)).collect())
}

/// Queue, pins, due dates, reminders and shelves, after `repo::save_prefs`.
pub fn sync_lists(conn: &Connection) -> Result<usize> {
    sync(conn, &LISTS)
}

/// Toggles and values on the Settings page.
pub fn sync_settings(conn: &Connection) -> Result<usize> {
    sync(conn, &SETTINGS)
}

/// What the log says a synced table holds, for checking against the table.
fn recorded_matches(conn: &Connection, tables: &[Synced]) -> Result<bool> {
    let recorded = local_recorded(conn)?;
    for t in tables {
        let prefix = format!("{PREF_PREFIX}{}:", t.table);
        if !changes(&prefix, &recorded, &local_rows(conn, t, &recorded)?).is_empty() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// What differs between the synced tables and the log, read without writing anything: the keys that would
/// need a set, per area (`lists`, `settings`, `identities`). For "Test this device" and the developer export.
pub fn drift(conn: &Connection) -> Result<Vec<(&'static str, Vec<String>)>> {
    let recorded = local_recorded(conn)?;
    let mut out = vec![];
    for (area, tables) in [("lists", &LISTS[..]), ("settings", &SETTINGS[..])] {
        let mut keys = vec![];
        for t in tables {
            let prefix = format!("{PREF_PREFIX}{}:", t.table);
            let rows = local_rows(conn, t, &recorded)?;
            let pending = changes(&prefix, &recorded, &rows);
            for (key, value) in pending {
                if is_scalar_seed(conn, t.table, &key, &value)? {
                    continue;
                }
                keys.push(format!("{key} {}", if value.is_null() { "removed in the table" } else { "differs from the log" }));
            }
        }
        out.push((area, keys));
    }
    let identities = identity_changes(&identity_links(conn)?, &table_identities(conn)?);
    out.push(("identities", identities.into_iter().map(|(key, _)| format!("{key} differs from the log")).collect()));
    Ok(out)
}

#[cfg(test)]
pub fn recorded_matches_lists(conn: &Connection) -> Result<bool> {
    if crate::db::write(conn, sync_lists)? > SCALAR_COLUMNS.len() {
        return Ok(false);
    }
    recorded_matches(conn, &LISTS)
}

/// Runs on every open: links that predate the log get their first sets, and the log must then
/// reproduce the table exactly.
pub fn migrate(conn: &Connection) -> Result<()> {
    crate::db::write(conn, |tx| {
        if sync_identities(tx)? > 0 && recorded_identities(tx)? != table_identities(tx)? {
            return Err(crate::needs_repair::mismatch("the game links did not match their old table after the move to events; nothing was changed"));
        }
        adopt_new_lists(tx)?;
        sync_lists(tx)?;
        sync_settings(tx)?;
        if !recorded_matches(tx, &LISTS)? || !recorded_matches(tx, &SETTINGS)? {
            return Err(crate::needs_repair::mismatch("the lists and settings did not match their old tables after the move to events; nothing was changed"));
        }
        Ok(())
    })
}

/// Lists that joined the log after others did. On the first open that knows one, whatever another device already
/// recorded for it is written into the table before the table is recorded, so a device that updates later never
/// reads rows only the other device had as rows it deleted. Rows the table has and the log lacks stay and are
/// recorded afterwards.
const ADOPTED: [&str; 7] = ["local_games", "imported_hours", "shared_games", "shared_minutes", "game_goals", "prefs_length_choice", "prefs_wishlist_added"];

pub(crate) fn adopt_new_lists(conn: &Connection) -> Result<()> {
    let mut recorded: Option<BTreeMap<String, Value>> = None;
    let mut uuid: Option<String> = None;
    for t in LISTS.iter().filter(|t| ADOPTED.contains(&t.table)) {
        if conn.query_row("SELECT 1 FROM set_adopted WHERE list = ?1", [t.table], |_| Ok(())).optional()?.is_some() {
            continue;
        }
        if recorded.is_none() {
            recorded = Some(recorded_prefs(conn)?);
        }
        let mut to_name = Vec::new();
        if t.table == "local_games" {
            to_name = unnamed_main_games(conn)?;
            for alias in hidden_aliases(conn)? {
                conn.execute("DELETE FROM local_games WHERE appid = ?1", [alias])?;
            }
        }
        let prefix = format!("{PREF_PREFIX}{}:", t.table);
        let pending: Vec<(&String, &Value)> = recorded.iter().flatten().filter(|(k, v)| k.starts_with(&prefix) && !v.is_null()).collect();
        let removed: Vec<String> = crate::session_events::latest_rows(conn, &prefix)?.into_iter().filter(|(k, _, _, v)| v.is_null() && !(t.table == "local_games" && k.strip_prefix(&prefix).is_some_and(|id| id.starts_with("emu:")))).map(|(k, _, _, _)| k).collect();
        if !pending.is_empty() || !removed.is_empty() {
            let user = match &uuid {
                Some(u) => u.clone(),
                None => {
                    let u = crate::repo::current_user(conn)?;
                    uuid = Some(u.clone());
                    u
                }
            };
            for key in &removed {
                let parts = parts_of(key, &prefix);
                if !(t.table == "local_games" && has_sessions(conn, parts.first())) {
                    delete_row(conn, t.table, &user, &parts)?;
                }
            }
            let current = rows_of(conn, t)?;
            for (key, value) in pending {
                if t.table == "local_games" && current.contains_key(key) && !chosen_value_holds(conn, key)? {
                    continue;
                }
                if let Outcome::Unapplied(why) = apply_row(conn, t.table, &user, key, &prefix, value, current.get(key)) {
                    note_unapplied(conn, key, value, current.get(key), &why)?;
                }
            }
        }
        name_main_games(conn, &to_name)?;
        conn.execute("INSERT OR IGNORE INTO set_adopted (list) VALUES (?1)", [t.table])?;
    }
    Ok(())
}

/// First open that knows the synced profile (schema step 19). A picture already on this device becomes its synced copy, so it travels like a typed name does. A name, handle or picture another device already recorded is written here only where this device has none: a value held on both sides is kept and recorded now, so the later of the two devices to update decides and neither profile is wiped. `data_dir` is None for an in-memory database.
pub fn adopt_profile(conn: &Connection, data_dir: Option<&std::path::Path>) -> Result<()> {
    conn.execute_batch(crate::schema::PROFILE_AVATAR_TABLE)?;
    if conn.query_row("SELECT 1 FROM set_adopted WHERE list = 'profile'", [], |_| Ok(())).optional()?.is_some() {
        return Ok(());
    }
    let uuid = crate::repo::current_user(conn)?;
    if let Some(dir) = data_dir {
        crate::avatar::seed_from_file(conn, &uuid, dir)?;
    }
    let prefix = format!("{PREF_PREFIX}profile:");
    let t = synced_table("profile").expect("profile is a synced list");
    let current = rows_of(conn, t)?;
    for (key, value) in recorded_prefs(conn)?.iter().filter(|(k, v)| k.starts_with(&prefix) && !v.is_null()) {
        if current.contains_key(key) {
            continue;
        }
        if let Outcome::Unapplied(why) = apply_row(conn, "profile", &uuid, key, &prefix, value, None) {
            note_unapplied(conn, key, value, None, &why)?;
        }
    }
    if let Some(dir) = data_dir {
        if let Err(e) = crate::avatar::materialize_in(conn, dir) {
            log::warn!("sync: could not put the synced profile picture in place: {e:#}");
        }
    }
    conn.execute("INSERT OR IGNORE INTO set_adopted (list) VALUES ('profile')", [])?;
    Ok(())
}

/// `put` for a row that may have been changed by another device since this one wrote it (an Undo): when the latest
/// event on the row is not this device's, nothing is written. Answers whether the row was written.
pub fn put_unless_changed_elsewhere(conn: &Connection, uuid: &str, table: &'static str, parts: &[&str], value: Option<Value>) -> Result<bool> {
    let parts_owned: Vec<String> = parts.iter().map(|p| (*p).to_string()).collect();
    let key = pref_key(table, &parts_owned);
    if let Some(latest) = crate::session_events::latest_event_of(conn, &key)? {
        if latest.device != crate::session_events::device_id(conn)? {
            return Ok(false);
        }
    }
    put(conn, uuid, table, parts, value)?;
    Ok(true)
}

/// How a synced table is written back: its key columns (the profile id aside), its value columns, and a
/// column that wants a timestamp the log does not carry.
struct Write {
    table: &'static str,
    keys: &'static [&'static str],
    values: &'static [&'static str],
    stamp: Option<&'static str>,
}

const fn w(table: &'static str, keys: &'static [&'static str], values: &'static [&'static str]) -> Write {
    Write { table, keys, values, stamp: None }
}

const WRITES: [Write; 34] = [
    w("prefs_queue", &["appid"], &["position"]),
    w("plan_pins", &["appid"], &["lane"]),
    w("plan_due", &["appid"], &["due"]),
    w("plan_due_release", &["appid"], &["release_appid"]),
    w("game_goals", &["appid"], &["body"]),
    w("prefs_length_choice", &["appid"], &["length"]),
    w("saved_views", &["id"], &["body"]),
    w("plan_reminders", &["day"], &["appid"]),
    w("prefs", &[], &SCALAR_COLUMNS),
    w("prefs_scalar", &["column"], &["value"]),
    w("prefs_endless", &["appid"], &[]),
    w("prefs_wishlist", &["appid"], &[]),
    w("prefs_wishlist_alerts", &["appid"], &[]),
    w("prefs_wishlist_dismissed", &["appid"], &[]),
    w("prefs_wishlist_origin", &["appid"], &["origin"]),
    w("prefs_wishlist_added", &["appid"], &["added"]),
    w("prefs_hidden", &["appid"], &[]),
    w("prefs_dismissed_gaps", &["gap_key"], &[]),
    w("prefs_completed", &["appid"], &["completed_at"]),
    w("prefs_finished_before_moth", &["appid"], &[]),
    w("prefs_dropped", &["appid"], &["dropped_at"]),
    w("prefs_set_aside", &["appid"], &["set_at"]),
    w("prefs_ownership", &["appid"], &["kind"]),
    w("prefs_kind_choice", &["appid"], &["choice"]),
    w("prefs_hour_fixes", &["appid"], &["hours"]),
    w("prefs_manual_times", &["appid"], &["hours"]),
    w("prefs_worth_noting", &["appid", "kind"], &["state"]),
    w("recon_ignored", &["appid", "store"], &["store_minutes"]),
    w("inbox_dismissed", &["key"], &["dismissed_at"]),
    w("settings_values", &["key"], &["value"]),
    w("settings_toggles", &["key"], &["enabled"]),
    w("imported_hours", &["appid"], &["hours", "source", "imported_at"]),
    w("profile", &["field"], &["value"]),
    Write { table: "acquisition_decisions", keys: &["appid"], values: &["verdict"], stamp: Some("decided_at") },
];

const WRITES_UNPROFILED: [Write; 6] = [
    Write { table: "fill_hours_dismissed", keys: &["appid"], values: &[], stamp: Some("dismissed_at") },
    Write { table: "ignored_processes", keys: &["key"], values: &[], stamp: Some("ignored_at") },
    Write { table: "choice_rules", keys: &["kind", "scope"], values: &["choice"], stamp: Some("decided_at") },
    Write { table: "local_games", keys: &["appid"], values: &["name"], stamp: None },
    Write { table: "shared_games", keys: &["appid"], values: &["name"], stamp: None },
    Write { table: "shared_minutes", keys: &["appid"], values: &["minutes"], stamp: None },
];

fn sql_of(v: &Value) -> Sql {
    match v {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => n.as_i64().map_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0)), Sql::Integer),
        Value::String(t) => Sql::Text(t.clone()),
        other => Sql::Text(other.to_string()),
    }
}

fn values_of(value: &Value, count: usize) -> Vec<Sql> {
    match (count, value) {
        (0, _) => Vec::new(),
        (1, v) => vec![sql_of(v)],
        (_, Value::Array(items)) => items.iter().map(sql_of).collect(),
        _ => Vec::new(),
    }
}

fn parts_of(key: &str, prefix: &str) -> Vec<String> {
    let rest = &key[prefix.len()..];
    if rest.is_empty() {
        Vec::new()
    } else {
        rest.split(moth_core::events::sets::KEY_SEPARATOR).map(str::to_string).collect()
    }
}

fn write_row(conn: &Connection, table: &str, uuid: &str, parts: &[String], value: &Value) -> Result<bool> {
    match table {
        "local_games" if parts.first().is_some_and(|appid| appid.starts_with("emu:")) => Ok(false),
        "local_games" if parts.first().is_some_and(|appid| hidden_aliases(conn).is_ok_and(|m| m.contains(appid))) => Ok(true),
        "shelves" => {
            conn.execute("INSERT OR IGNORE INTO shelves (uuid, name) VALUES (?1, ?2)", rusqlite::params![uuid, parts.first()])?;
            Ok(true)
        }
        "shelf_games" => {
            let [name, appid] = parts else { return Ok(false) };
            conn.execute("INSERT OR IGNORE INTO shelf_games (shelf_id, appid) SELECT id, ?3 FROM shelves WHERE uuid = ?1 AND name = ?2", rusqlite::params![uuid, name, appid])?;
            Ok(true)
        }
        "session_checks" => write_check(conn, uuid, parts, value),
        "prefs_scalar" => write_scalar(conn, uuid, parts, value),
        "profile" => write_profile(conn, uuid, parts, value),
        "shared_minutes" => write_shared_minutes(conn, parts, value),
        _ => write_listed(conn, table, uuid, parts, value),
    }
}

/// The store's lifetime minutes for a shared game: a whole number of minutes in range, kept when it is more than what the row holds and never lowered. The row is made by `shared_games`; until it is here the minutes wait.
fn write_shared_minutes(conn: &Connection, parts: &[String], value: &Value) -> Result<bool> {
    let [appid] = parts else { return Ok(false) };
    let minutes = value.as_i64().filter(|m| (0..=MAX_SHARED_MINUTES).contains(m));
    let Some(minutes) = minutes else { anyhow::bail!("shared minutes must be a whole number of minutes in range") };
    Ok(conn.execute("UPDATE shared_games SET minutes = MAX(minutes, ?2) WHERE appid = ?1", rusqlite::params![appid, minutes])? > 0)
}

/// One profile field: a name or handle that passes the same rules as a typed one, or an avatar copy that decodes as a small PNG (empty means removed). Anything else is refused and kept as unapplied.
fn write_profile(conn: &Connection, uuid: &str, parts: &[String], value: &Value) -> Result<bool> {
    let ([field], Some(text)) = (parts, value.as_str()) else { return Ok(false) };
    match field.as_str() {
        "name" => {
            if moth_core::profile::check_name(moth_core::i18n::Lang::default(), text).ok().as_deref() != Some(text) {
                return Ok(false);
            }
            conn.execute("UPDATE profiles SET display_name = ?2 WHERE uuid = ?1", rusqlite::params![uuid, text])?;
        }
        "handle" => {
            if moth_core::profile::check_handle(text).ok().as_deref() != Some(text) {
                return Ok(false);
            }
            crate::profile::save_handle(conn, uuid, Some(text))?;
        }
        "avatar" => {
            if !crate::avatar::synced_valid(text) {
                return Ok(false);
            }
            conn.execute("INSERT INTO profile_avatar (uuid, data) VALUES (?1, ?2) ON CONFLICT(uuid) DO UPDATE SET data = excluded.data", rusqlite::params![uuid, text])?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// One scalar preference: the column is named by the key and must be one of the eight; a value of the wrong kind is refused.
fn write_scalar(conn: &Connection, uuid: &str, parts: &[String], value: &Value) -> Result<bool> {
    let [column] = parts else { return Ok(false) };
    let Some(column) = SCALAR_COLUMNS.iter().find(|c| **c == column) else { return Ok(false) };
    if value.is_null() || value.is_number() != SCALAR_NUMBERS.contains(column) || !(value.is_number() || value.is_string()) {
        return Ok(false);
    }
    let d = crate::prefs::Prefs::default();
    conn.execute(
        "INSERT OR IGNORE INTO prefs (uuid, hours_per_week, goal, sort_order, plan_slots, onboarding_done, week_start) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![uuid, d.hours_per_week, d.goal, d.sort_order, d.plan_slots, d.onboarding_done, d.week_start],
    )?;
    conn.execute(&format!("UPDATE prefs SET {column} = ?1 WHERE uuid = ?2"), rusqlite::params![sql_of(value), uuid])?;
    Ok(true)
}

/// An answer is written once its session is here; until then it stays in the log only.
fn write_check(conn: &Connection, uuid: &str, parts: &[String], value: &Value) -> Result<bool> {
    let Some(key) = parts.first() else { return Ok(false) };
    let answer = values_of(value, 1).remove(0);
    if crate::session_events::parse_id(key).is_err() {
        conn.execute("INSERT INTO session_checks (uuid, start, answer) VALUES (?1, ?2, ?3) ON CONFLICT(uuid, start) DO UPDATE SET answer = excluded.answer", rusqlite::params![uuid, key, answer])?;
        return Ok(true);
    }
    let start: Option<String> = conn.query_row("SELECT start FROM sessions WHERE event_id = ?1", [key], |r| r.get(0)).optional()?;
    let Some(start) = start else { return Ok(false) };
    if conn.execute("UPDATE session_checks SET answer = ?3 WHERE uuid = ?1 AND event_id = ?2", rusqlite::params![uuid, key, answer])? > 0 {
        return Ok(true);
    }
    let holder: Option<Option<String>> = conn.query_row("SELECT event_id FROM session_checks WHERE uuid = ?1 AND start = ?2", rusqlite::params![uuid, start], |r| r.get(0)).optional()?;
    let slot = match holder {
        Some(Some(other)) if other != *key => format!("{start}#{key}"),
        _ => start,
    };
    conn.execute(
        "INSERT INTO session_checks (uuid, start, answer, event_id) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(uuid, start) DO UPDATE SET answer = excluded.answer, event_id = excluded.event_id",
        rusqlite::params![uuid, slot, answer, key],
    )?;
    Ok(true)
}

fn imported_hours_readable(value: &Value) -> bool {
    matches!(value, Value::Array(items) if items.len() == 3
        && items[0].as_f64().is_some_and(moth_core::data_io::hours_ok)
        && items[1].is_string()
        && items[2].is_string())
}

fn write_listed(conn: &Connection, table: &str, uuid: &str, parts: &[String], value: &Value) -> Result<bool> {
    let profile = has_profile(table);
    let Some(spec) = WRITES.iter().chain(WRITES_UNPROFILED.iter()).find(|s| s.table == table) else { return Ok(false) };
    if parts.len() != spec.keys.len() {
        return Ok(false);
    }
    let mut columns: Vec<&str> = Vec::new();
    let mut args: Vec<Sql> = Vec::new();
    if profile {
        columns.push("uuid");
        args.push(Sql::Text(uuid.to_string()));
    }
    columns.extend(spec.keys);
    args.extend(parts.iter().map(|k| Sql::Text(k.clone())));
    let key_count = columns.len();
    columns.extend(spec.values);
    if let Some(stamp) = spec.stamp {
        columns.push(stamp);
    }
    args.extend(values_of(value, spec.values.len()));
    anyhow::ensure!(table != "imported_hours" || imported_hours_readable(value), "imported hours must be a number of hours in range, a source and a date");
    if spec.stamp.is_some() {
        args.push(Sql::Text(chrono::Utc::now().to_rfc3339()));
    }
    if args.len() != columns.len() {
        return Ok(false);
    }
    let marks: Vec<String> = (1..=columns.len()).map(|i| format!("?{i}")).collect();
    let update: Vec<String> = columns[key_count..].iter().filter(|c| Some(**c) != spec.stamp).map(|c| format!("{c} = excluded.{c}")).collect();
    let sql = if update.is_empty() {
        format!("INSERT OR IGNORE INTO {table} ({}) VALUES ({})", columns.join(", "), marks.join(", "))
    } else {
        format!("INSERT INTO {table} ({}) VALUES ({}) ON CONFLICT({}) DO UPDATE SET {}", columns.join(", "), marks.join(", "), columns[..key_count].join(", "), update.join(", "))
    };
    conn.execute(&sql, rusqlite::params_from_iter(args))?;
    Ok(true)
}

fn delete_row(conn: &Connection, table: &str, uuid: &str, parts: &[String]) -> Result<()> {
    match table {
        "prefs" => {}
        "prefs_scalar" => {
            if let [column] = parts {
                if SCALAR_NULLABLE.contains(&column.as_str()) {
                    conn.execute(&format!("UPDATE prefs SET {column} = NULL WHERE uuid = ?1"), [uuid])?;
                }
            }
        }
        "profile" => match parts {
            [field] if field == "name" => {
                conn.execute("UPDATE profiles SET display_name = NULL WHERE uuid = ?1", [uuid])?;
            }
            [field] if field == "handle" => crate::profile::save_handle(conn, uuid, None)?,
            [field] if field == "avatar" => crate::avatar::forget(conn, uuid)?,
            _ => {}
        },
        "shelves" => {
            conn.execute("DELETE FROM shelf_games WHERE shelf_id IN (SELECT id FROM shelves WHERE uuid = ?1 AND name = ?2)", rusqlite::params![uuid, parts.first()])?;
            conn.execute("DELETE FROM shelves WHERE uuid = ?1 AND name = ?2", rusqlite::params![uuid, parts.first()])?;
        }
        "shelf_games" => {
            if let [name, appid] = parts {
                conn.execute("DELETE FROM shelf_games WHERE appid = ?3 AND shelf_id IN (SELECT id FROM shelves WHERE uuid = ?1 AND name = ?2)", rusqlite::params![uuid, name, appid])?;
            }
        }
        "shared_minutes" => {}
        "session_checks" => {
            conn.execute("DELETE FROM session_checks WHERE uuid = ?1 AND coalesce(event_id, start) = ?2", rusqlite::params![uuid, parts.first()])?;
        }
        _ => {
            let Some(spec) = WRITES.iter().chain(WRITES_UNPROFILED.iter()).find(|s| s.table == table) else { return Ok(()) };
            if parts.len() != spec.keys.len() {
                return Ok(());
            }
            let mut conditions: Vec<String> = Vec::new();
            let mut args: Vec<Sql> = Vec::new();
            if has_profile(table) {
                conditions.push("uuid = ?1".to_string());
                args.push(Sql::Text(uuid.to_string()));
            }
            for (column, part) in spec.keys.iter().zip(parts) {
                args.push(Sql::Text(part.clone()));
                conditions.push(format!("{column} = ?{}", args.len()));
            }
            conn.execute(&format!("DELETE FROM {table} WHERE {}", conditions.join(" AND ")), rusqlite::params_from_iter(args))?;
        }
    }
    Ok(())
}

/// Makes `game_identity` follow the links the log carries, so a game another device merged or split is
/// merged or split here, and the next `sync_identities` finds nothing to record. A link that would
/// close a loop is left out and logged; the next local recording then replaces it in the log.
fn apply_identities(conn: &Connection) -> Result<(usize, Vec<(String, String)>)> {
    let held = table_identities(conn)?;
    let stamps: moth_core::events::sets::LinkStamps = crate::session_events::latest_rows(conn, IDENTITY_PREFIX)?.into_iter().filter(|(_, _, _, v)| !v.is_null()).filter_map(|(k, h, id, _)| Some((k.strip_prefix(IDENTITY_PREFIX)?.to_string(), (h, id)))).collect();
    let recorded = recorded_identities(conn)?;
    let plan = plan_identity_apply(&recorded, &held, &stamps);
    let flags = identity_merge_flags(conn)?;
    for appid in &plan.refused {
        log::warn!("sync: leaving out the older link of {appid}: a newer one closes a loop with it");
        if let Some(canonical) = recorded.get(appid).filter(|c| *c != appid && held.get(appid) == Some(*c)) {
            let text = moth_core::choice_words::Decided::LinkDropped { appid: appid.clone(), canonical: canonical.clone() }.stored();
            let undo = serde_json::json!({"identity": {"appid": appid, "canonical": canonical, "merged": is_merged(&flags, appid)}});
            if let Err(e) = crate::choice_questions::journal(conn, moth_core::choices::ChoiceKind::SyncConflict, &text, Some(&undo), chrono::Utc::now()) {
                log::warn!("sync: could not journal the dropped link of {appid}: {e}");
            }
        }
    }
    let mut folds = Vec::new();
    for (appid, canonical) in &plan.write {
        conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES (?1, ?2) ON CONFLICT(appid) DO UPDATE SET canonical_id = excluded.canonical_id", rusqlite::params![appid, canonical])?;
        if is_merged(&flags, appid) {
            folds.push((appid.clone(), canonical.clone()));
        }
    }
    for appid in &plan.remove {
        conn.execute("DELETE FROM game_identity WHERE appid = ?1", [appid])?;
    }
    Ok((plan.write.len() + plan.remove.len(), folds))
}

pub fn synced_table_name(table: &str) -> Option<&'static str> {
    synced_table(table).map(|t| t.table)
}

/// Brings the tables in line with the log, for rows other devices changed. Call it after the local
/// differences have been recorded (`sync_lists`, `sync_settings`) and the remote events imported, so
/// that every difference left is theirs. Returns how many rows it wrote or removed.
pub fn apply_remote(conn: &Connection, uuid: &str) -> Result<usize> {
    crate::live::locked(|| crate::db::write(conn, |conn| apply_remote_in(conn, uuid)))
}

fn apply_remote_in(conn: &Connection, uuid: &str) -> Result<usize> {
    let (mut n, folds) = apply_identities(conn)?;
    let recorded = recorded_prefs(conn)?;
    let mut newly = 0;
    let mut licence_arrived = false;
    for t in LISTS.iter().chain(SETTINGS.iter()) {
        let prefix = format!("{PREF_PREFIX}{}:", t.table);
        let current = rows_of(conn, t)?;
        let hidden: Vec<String> = if t.table == "local_games" { held_aliases(conn)? } else { Vec::new() };
        let to_name = if t.table == "local_games" && !hidden.is_empty() { unnamed_main_games(conn)? } else { Vec::new() };
        for (key, value) in recorded.iter().filter(|(k, _)| k.starts_with(&prefix)) {
            match apply_row(conn, t.table, uuid, key, &prefix, value, current.get(key)) {
                Outcome::Applied(wrote) => {
                    n += usize::from(wrote);
                    if wrote {
                        licence_arrived |= is_licence_row(t.table, key);
                        if let Err(e) = crate::choice_synced::note(conn, t.table, &parts_of(key, &prefix), current.get(key), value) {
                            log::warn!("sync: could not write down the change to {key}: {e:#}");
                        }
                    }
                    conn.execute("DELETE FROM set_unapplied WHERE key = ?1", [key])?;
                }
                Outcome::Waiting => {}
                Outcome::Unapplied(why) => newly += usize::from(note_unapplied(conn, key, value, current.get(key), &why)?),
            }
        }
        let hidden_keys: Vec<String> = hidden.iter().map(|appid| pref_key(t.table, std::slice::from_ref(appid))).collect();
        let unrecorded = current.keys().filter(|k| !recorded.contains_key(*k));
        for key in unrecorded.chain(hidden_keys.iter()).filter(|k| k.starts_with(&prefix)) {
            if t.table == "local_games" && !hidden_keys.contains(key) && has_sessions(conn, parts_of(key, &prefix).first()) {
                continue;
            }
            match delete_row(conn, t.table, uuid, &parts_of(key, &prefix)) {
                Ok(()) => {
                    n += 1;
                    store_extras(conn, key, &Map::new())?;
                }
                Err(e) => log::warn!("sync: skipping {key}: {e:#}"),
            }
        }
        name_main_games(conn, &to_name)?;
    }
    for held in load_unapplied(conn)? {
        if recorded.get(&held.key) != Some(&held.value) {
            conn.execute("DELETE FROM set_unapplied WHERE key = ?1", [&held.key])?;
        }
    }
    for (appid, canonical) in &folds {
        crate::merge::fold_local(conn, appid, canonical)?;
    }
    if let Err(e) = crate::avatar::materialize(conn) {
        log::warn!("sync: could not put the synced profile picture in place: {e:#}");
    }
    if licence_arrived {
        // A new or renewed theme key: fetch its packs and tell the page, once the write is saved.
        crate::db::after_commit(conn, crate::licence_upkeep::licences_arrived);
    }
    if newly > 0 {
        crate::problems::record(moth_core::problem_report::ProblemKind::Sync, moth_core::i18n::i18n_key("Some of what another device sent could not be applied here, because it comes from a newer Moth. It is kept and applies after Moth is updated."), None);
    }
    Ok(n)
}

/// A theme key's row (`licence:<id>` in `settings_values`), as a log key.
fn is_licence_row(table: &str, key: &str) -> bool {
    table == "settings_values" && parts_of(key, &format!("{PREF_PREFIX}{table}:")).last().is_some_and(|name| moth_core::device_settings::is_synced_value(name))
}

/// What became of one recorded row when the tables were brought in line with the log.
enum Outcome {
    Applied(bool),
    Waiting,
    Unapplied(String),
}

fn apply_row(conn: &Connection, table: &str, uuid: &str, key: &str, prefix: &str, value: &Value, current: Option<&Value>) -> Outcome {
    let (known, extras) = match known_form(table, value) {
        Ok(read) => read,
        Err(why) => return Outcome::Unapplied(why),
    };
    if let Err(e) = store_extras(conn, key, &extras) {
        return Outcome::Unapplied(format!("{e:#}"));
    }
    if current == Some(&known) || (table == "shared_minutes" && current.is_some() && current.and_then(Value::as_i64) >= known.as_i64()) {
        return Outcome::Applied(false);
    }
    if is_licence_row(table, key) && current.and_then(Value::as_str).zip(known.as_str()).is_some_and(|(here, sent)| crate::licences::keeps_current(here, sent)) {
        // An older copy of a theme key that runs shorter than the one here: kept, and the next local pass records
        // the longer one again, so it wins the log on every device.
        return Outcome::Applied(false);
    }
    if table == "imported_hours" && !imported_hours_readable(&known) {
        log::warn!("sync: dropping {key}: not a number of hours, a source and a date");
        if let Err(e) = conn.execute("DELETE FROM set_unapplied WHERE key = ?1", [key]) {
            log::warn!("sync: could not clear the held copy of {key}: {e}");
        }
        return Outcome::Applied(false);
    }
    match write_row(conn, table, uuid, &parts_of(key, prefix), &known) {
        Ok(true) => Outcome::Applied(true),
        Ok(false) if table == "session_checks" || table == "shared_minutes" => Outcome::Waiting,
        Ok(false) => Outcome::Unapplied("the key has a shape this version does not know".to_string()),
        Err(e) => Outcome::Unapplied(format!("{e:#}")),
    }
}

/// Keeps a refused row: the value, and what the table held for it, so nothing is recorded back about
/// it. Answers whether it is new. A row refused again with the same value keeps its first entry.
fn note_unapplied(conn: &Connection, key: &str, value: &Value, current: Option<&Value>, why: &str) -> Result<bool> {
    log::warn!("sync: not applying {key}: {why}");
    if load_unapplied(conn)?.iter().any(|h| h.key == key && &h.value == value) {
        return Ok(false);
    }
    conn.execute(
        "INSERT OR REPLACE INTO set_unapplied (key, value, local, reason) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![key, value.to_string(), current.map(Value::to_string), why],
    )?;
    Ok(true)
}

/// Tries again the rows an earlier version refused; run at the start of every pass, so a Moth that was
/// updated since applies them without waiting for new events.
pub fn retry_unapplied(conn: &Connection) -> Result<usize> {
    if load_unapplied(conn)?.is_empty() {
        return Ok(0);
    }
    crate::live::locked(|| crate::db::write(conn, |tx| apply_remote_in(tx, &crate::repo::current_user(tx)?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mem() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn link(conn: &Connection, appid: &str, canonical: &str) {
        conn.execute("INSERT INTO game_identity (appid, canonical_id) VALUES (?1, ?2) ON CONFLICT(appid) DO UPDATE SET canonical_id = excluded.canonical_id", [appid, canonical]).unwrap();
    }

    #[test]
    fn an_answer_whose_session_lookup_fails_reports_the_error() {
        let conn = mem();
        conn.execute_batch("ALTER TABLE sessions RENAME TO sessions_gone").unwrap();
        let err = write_check(&conn, "u", &["dmine:1".to_string()], &Value::from("keep")).unwrap_err();
        assert!(format!("{err:#}").contains("sessions"), "{err:#}");
    }

    #[test]
    fn answers_for_twin_sessions_keep_their_own_rows() {
        let conn = mem();
        for id in ["dmine:1", "dtheirs:1"] {
            conn.execute("INSERT INTO sessions (appid, start, end, minutes, kind, event_id) VALUES ('730', '2026-10-01T20:00:00+02:00', '2026-10-01T21:00:00+02:00', 60, 'auto', ?1)", [id]).unwrap();
        }
        let answer = Value::from("keep");
        assert!(write_check(&conn, "u", &["dmine:1".to_string()], &answer).unwrap());
        assert!(write_check(&conn, "u", &["dtheirs:1".to_string()], &answer).unwrap());
        assert!(write_check(&conn, "u", &["dtheirs:1".to_string()], &Value::from("trim")).unwrap());
        let rows: Vec<(String, String)> = conn.prepare("SELECT event_id, answer FROM session_checks ORDER BY event_id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(rows, [("dmine:1".to_string(), "keep".to_string()), ("dtheirs:1".to_string(), "trim".to_string())]);
        delete_row(&conn, "session_checks", "u", &["dmine:1".to_string()]).unwrap();
        let left: i64 = conn.query_row("SELECT count(*) FROM session_checks", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 1);
    }

    #[test]
    fn every_change_to_the_table_is_recorded_once_and_the_log_matches() {
        let conn = mem();
        link(&conn, "gog:1", "1");
        link(&conn, "epic:1", "1");
        assert_eq!(sync_identities(&conn).unwrap(), 2);
        assert_eq!(sync_identities(&conn).unwrap(), 0, "nothing new, nothing written");
        link(&conn, "gog:1", "2");
        conn.execute("DELETE FROM game_identity WHERE appid = 'epic:1'", []).unwrap();
        assert_eq!(sync_identities(&conn).unwrap(), 2);
        assert_eq!(recorded_identities(&conn).unwrap(), table_identities(&conn).unwrap());
        let target: String = conn.query_row("SELECT DISTINCT target FROM event_log WHERE target = 'identity:gog:1'", [], |r| r.get(0)).unwrap();
        assert_eq!(target, "identity:gog:1");
    }

    #[test]
    fn links_from_before_the_log_get_their_first_sets_once() {
        let conn = mem();
        link(&conn, "local:a", "7");
        migrate(&conn).unwrap();
        let count = |c: &Connection| c.query_row::<i64, _, _>("SELECT count(*) FROM event_log WHERE kind = 'set' AND target LIKE 'identity:%'", [], |r| r.get(0)).unwrap();
        assert_eq!(count(&conn), 1);
        migrate(&conn).unwrap();
        assert_eq!(count(&conn), 1);
        assert_eq!(recorded_identities(&conn).unwrap()["local:a"], "7");
    }

    #[test]
    fn a_merge_records_the_link_it_makes() {
        let conn = mem();
        conn.execute("INSERT INTO owned_games (user, appid, name, playtime_minutes) VALUES ('steam:u', '9', 'G', 10), ('steam:u', 'local:g', 'G', 5)", []).ok();
        crate::merge::merge_games(&conn, "local:g", "9").unwrap();
        assert_eq!(recorded_identities(&conn).unwrap().get("local:g").map(String::as_str), Some("9"));
    }

    #[test]
    fn saving_prefs_records_the_queue_pins_and_shelves_and_only_what_changed() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        let mut prefs = crate::repo::load_prefs(&conn, &uuid).unwrap();
        prefs.selected = vec!["10".into(), "20".into()];
        prefs.plan_pins.insert("10".into(), 1);
        prefs.shelves = vec!["Cozy".into()];
        prefs.tags.insert("10".into(), vec!["Cozy".into()]);
        crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
        let first = event_count(&conn);
        assert!(first >= 5, "two queue rows, a pin, a shelf and its game: {first}");
        crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
        assert_eq!(event_count(&conn), first, "an unchanged save writes nothing");
        prefs.selected = vec!["20".into(), "10".into()];
        prefs.plan_pins.clear();
        crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
        assert_eq!(event_count(&conn), first + 3, "two moved queue rows and one removed pin");
        assert!(crate::db::write(&conn, sync_lists).unwrap() <= SCALAR_COLUMNS.len(), "only the seeded scalar prefs were missing from the log");
        assert!(recorded_matches(&conn, &LISTS).unwrap());
    }

    #[test]
    fn a_settings_change_is_an_event_and_the_log_matches_the_table() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, "share_hours", true).unwrap();
        let after_first = event_count(&conn);
        crate::repo::set_settings_toggle(&conn, &uuid, "share_hours", true).unwrap();
        assert_eq!(event_count(&conn), after_first);
        crate::repo::set_settings_toggle(&conn, &uuid, "share_hours", false).unwrap();
        assert_eq!(event_count(&conn), after_first + 1);
        assert!(recorded_matches(&conn, &SETTINGS).unwrap());
    }

    #[test]
    fn dropped_completed_ownership_and_hour_fixes_are_sets_that_can_be_cleared() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        let mut prefs = crate::repo::load_prefs(&conn, &uuid).unwrap();
        prefs.dropped.insert("10".into(), "2026-10-01".into());
        prefs.completed.insert("20".into(), "2026-10-02".into());
        prefs.ownership.insert("10".into(), "gift".into());
        prefs.hour_fixes.insert("20".into(), 12.5);
        prefs.hidden = vec!["30".into()];
        crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
        let recorded = recorded_prefs(&conn).unwrap();
        for table in ["prefs_dropped", "prefs_completed", "prefs_ownership", "prefs_hour_fixes", "prefs_hidden"] {
            assert!(recorded.keys().any(|k| k.starts_with(&format!("{PREF_PREFIX}{table}:"))), "{table}");
        }
        prefs.dropped.clear();
        crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
        let recorded = recorded_prefs(&conn).unwrap();
        assert!(!recorded.keys().any(|k| k.starts_with(&format!("{PREF_PREFIX}prefs_dropped:"))));
        assert!(crate::db::write(&conn, sync_lists).unwrap() <= SCALAR_COLUMNS.len(), "only the seeded scalar prefs were missing from the log");
        assert!(recorded_matches(&conn, &LISTS).unwrap());
    }

    #[test]
    fn a_dismissed_inbox_item_is_recorded() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::dismiss_inbox_item(&conn, &uuid, "k1", "2026-10-19").unwrap();
        assert!(crate::db::write(&conn, sync_lists).unwrap() <= SCALAR_COLUMNS.len(), "only the seeded scalar prefs were missing from the log");
        assert!(recorded_matches(&conn, &LISTS).unwrap());
        let recorded = recorded_prefs(&conn).unwrap();
        assert!(recorded.keys().any(|k| k.starts_with(&format!("{PREF_PREFIX}inbox_dismissed:"))));
    }

    #[test]
    fn start_at_login_stays_on_its_device_and_out_of_the_log() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, "start_at_login", true).unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, "show_tray", false).ok();
        sync_settings(&conn).unwrap();
        assert!(!recorded_prefs(&conn).unwrap().keys().any(|k| k.contains("start_at_login")));
        assert!(recorded_matches(&conn, &SETTINGS).unwrap());
    }

    #[test]
    fn display_behaviour_and_hardware_settings_never_enter_the_log_but_plan_and_sharing_do() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, "detect_games", false).unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, "reduce_motion", true).unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, "share_hours", false).unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, "goals_and_streaks", true).unwrap();
        crate::repo::set_settings_value(&conn, &uuid, "screen", "tv").unwrap();
        crate::repo::set_settings_value(&conn, &uuid, "idle_minutes", "15").unwrap();
        sync_settings(&conn).unwrap();
        let recorded = recorded_prefs(&conn).unwrap();
        for name in ["detect_games", "reduce_motion", "screen", "idle_minutes"] {
            assert!(!recorded.keys().any(|k| k.ends_with(name)), "{name}");
        }
        for name in ["share_hours", "goals_and_streaks"] {
            assert!(recorded.keys().any(|k| k.ends_with(name)), "{name}");
        }
        assert!(recorded_matches(&conn, &SETTINGS).unwrap());
    }

    #[test]
    fn the_sql_lists_and_the_device_settings_lists_name_the_same_switches() {
        use moth_core::device_settings::{is_synced_toggle, DEVICE_TOGGLES, SYNCED_TOGGLES};
        let query = SETTINGS.iter().find(|t| t.table == "settings_toggles").unwrap().query;
        for (key, _) in crate::repo::SETTINGS_TOGGLES {
            assert!(is_synced_toggle(key) != DEVICE_TOGGLES.contains(key), "{key} must be on exactly one list");
            assert_eq!(query.contains(&format!("'{key}'")), is_synced_toggle(key), "{key}");
        }
        assert_eq!(query.matches('\'').count(), SYNCED_TOGGLES.len() * 2);
        assert_eq!(crate::repo::SETTINGS_TOGGLES.len(), SYNCED_TOGGLES.len() + DEVICE_TOGGLES.len());
        for (key, _, _) in crate::repo::SETTINGS_VALUES {
            assert!(moth_core::device_settings::DEVICE_VALUES.contains(key), "{key}");
        }
    }

    #[test]
    fn values_another_device_sent_for_device_only_settings_are_ignored_and_old_synced_ones_stay_put() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, "detect_games", false).unwrap();
        crate::repo::set_settings_value(&conn, &uuid, "idle_minutes", "60").unwrap();
        crate::repo::set_settings_toggle(&conn, &uuid, "share_top", false).unwrap();
        remote(&conn, "pref:settings_toggles:detect_games", Value::from(1));
        remote(&conn, "pref:settings_values:idle_minutes", Value::from("15"));
        remote(&conn, "pref:settings_values:screen", Value::from("tv"));
        remote(&conn, "pref:settings_toggles:reduce_motion", Value::from(1));
        remote(&conn, "pref:settings_toggles:share_top", Value::from(1));
        crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
        sync_settings(&conn).unwrap();
        let toggles = crate::repo::load_settings_toggles(&conn, &uuid).unwrap();
        let values = crate::repo::load_settings_values(&conn, &uuid).unwrap();
        assert!(!toggles["detect_games"], "this device's own choice stays");
        assert!(!toggles["reduce_motion"], "a remote value for a device-only switch is not applied");
        assert_eq!(values["idle_minutes"], "60");
        assert_eq!(values["screen"], "auto");
        assert!(toggles["share_top"], "a synced switch still follows the log");
        assert_eq!(nulls(&conn), 0, "nothing was deleted anywhere");
        assert!(recorded_matches(&conn, &SETTINGS).unwrap());
    }

    #[test]
    fn an_answer_is_known_here_only_once_its_session_has_arrived() {
        let conn = mem();
        assert!(!session_known(&conn, "2026-10-01T20:00:00+02:00"));
        conn.execute("INSERT INTO sessions (appid, start, end, minutes, source, kind) VALUES ('730', '2026-10-01T20:00:00+02:00', '2026-10-01T21:00:00+02:00', 60, 'manual', 'manual')", []).unwrap();
        assert!(session_known(&conn, "2026-10-01T20:00:00+02:00"));
    }

    fn remote(conn: &Connection, key: &str, value: Value) {
        emit(conn, Fact::Set { key: key.to_string(), value }, Some("manual")).unwrap();
    }

    const LICENCE_SEED: [u8; 32] = [7; 32];

    fn member_token(id: &str, paid_on: &str) -> String {
        let keys = vec![moth_core::licence::PackKey { theme: "void".into(), key: "k".into() }];
        moth_core::licence::sign(&moth_core::licence::member_licence(id, "a", keys, paid_on.parse().unwrap()), &LICENCE_SEED)
    }

    fn held_expiry(conn: &Connection, id: &str) -> Option<chrono::NaiveDate> {
        crate::licences::held(conn, &moth_core::licence::public_key(&LICENCE_SEED)).into_iter().find(|l| l.id == id).map(|l| l.expires)
    }

    #[test]
    fn the_settings_query_reads_exactly_the_theme_key_rows() {
        let query = SETTINGS.iter().find(|t| t.table == "settings_values").unwrap().query;
        let prefix = moth_core::device_settings::LICENCE_KEY_PREFIX;
        assert!(query.contains(&format!("substr(key, 1, {}) = '{prefix}'", prefix.len())));
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::set_settings_value(&conn, &uuid, "screen", "tv").unwrap();
        conn.execute("INSERT INTO settings_values (uuid, key, value) VALUES (?1, 'licences', 'old'), (?1, 'LICENCE:x', 'y')", [&uuid]).unwrap();
        assert!(rows(&conn, "settings_values").unwrap().is_empty());
    }

    #[test]
    fn a_theme_key_another_device_sent_is_applied_and_the_page_hears_of_it() {
        crate::licences::use_test_key(&LICENCE_SEED);
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::data_changed::heard();
        remote(&conn, "pref:settings_values:licence:M", Value::from(member_token("M", "2026-11-01")));
        crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
        assert_eq!(held_expiry(&conn, "M"), Some("2026-12-09".parse().unwrap()));
        assert!(crate::data_changed::heard().iter().any(|areas| areas.contains(&moth_core::data_changed::DataArea::Themes)));
        crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
        assert!(crate::data_changed::heard().is_empty(), "nothing new, nothing announced");

        remote(&conn, "pref:settings_values:licence:M", Value::from(member_token("M", "2026-12-01")));
        crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
        assert_eq!(held_expiry(&conn, "M"), Some("2027-01-08".parse().unwrap()), "a renewal from another device replaces the copy here");
        assert!(!crate::data_changed::heard().is_empty());
        assert!(recorded_matches(&conn, &SETTINGS).unwrap());
    }

    #[test]
    fn an_older_copy_arriving_later_never_shortens_a_key_and_the_longer_one_is_recorded_again() {
        crate::licences::use_test_key(&LICENCE_SEED);
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        let newer = member_token("M", "2026-12-01");
        crate::licences::import(&conn, &newer, &moth_core::licence::public_key(&LICENCE_SEED), "2026-12-02".parse().unwrap(), moth_core::i18n::Lang::English).unwrap();
        remote(&conn, "pref:settings_values:licence:M", Value::from(member_token("M", "2026-11-01")));
        crate::db::write(&conn, |c| apply_remote_in(c, &uuid)).unwrap();
        assert_eq!(held_expiry(&conn, "M"), Some("2027-01-08".parse().unwrap()), "the longer copy stays");
        assert!(crate::data_changed::heard().iter().all(|areas| !areas.contains(&moth_core::data_changed::DataArea::Themes)));
        sync_settings(&conn).unwrap();
        assert_eq!(recorded_prefs(&conn).unwrap().get("pref:settings_values:licence:M"), Some(&Value::from(newer)), "the next pass puts the longer copy back in the log");
        assert!(recorded_matches(&conn, &SETTINGS).unwrap());
    }

    fn unapplied_count(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM set_unapplied", [], |r| r.get(0)).unwrap()
    }

    fn nulls(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM event_log WHERE kind = 'set' AND target LIKE 'pref:%' AND json LIKE '%\"value\":null%'", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn an_old_combined_prefs_row_of_another_width_is_ignored_and_never_answered_with_a_removal() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        let before: i64 = conn.query_row("SELECT hours_per_week FROM prefs", [], |r| r.get(0)).unwrap_or(0);
        remote(&conn, &format!("{PREF_PREFIX}prefs:"), json!([1, 2, 3, 4, 5, 6, 7, 8, 9]));
        assert_eq!(apply_remote(&conn, &uuid).unwrap(), 0);
        assert_eq!(unapplied_count(&conn), 0);
        let after: i64 = conn.query_row("SELECT hours_per_week FROM prefs", [], |r| r.get(0)).unwrap_or(0);
        assert_eq!(before, after, "the table was not touched");
        let events = event_count(&conn);
        assert_eq!(sync_lists(&conn).unwrap(), 0, "nothing recorded back");
        assert_eq!(apply_remote(&conn, &uuid).unwrap(), 0);
        assert_eq!(event_count(&conn), events);
        assert_eq!(nulls(&conn), 0);
        assert!(crate::db::write(&conn, sync_lists).unwrap() <= SCALAR_COLUMNS.len(), "only the seeded scalar prefs were missing from the log");
        assert!(recorded_matches(&conn, &LISTS).unwrap());
    }

    fn column_of(conn: &Connection, column: &str) -> Value {
        match conn.query_row(&format!("SELECT {column} FROM prefs"), [], |r| Ok(json_of(r.get::<_, Sql>(0)?))).unwrap() {
            Value::Number(n) if n.as_f64().is_some_and(|f| f.fract() == 0.0) => Value::from(n.as_f64().unwrap_or_default() as i64),
            other => other,
        }
    }

    #[test]
    fn a_remote_value_for_one_setting_leaves_the_others_alone() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        put(&conn, &uuid, "prefs_scalar", &["goal"], Some(json!("finish"))).unwrap();
        remote(&conn, &scalar_key("hours_per_week"), json!(12));
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(column_of(&conn, "hours_per_week"), json!(12));
        assert_eq!(column_of(&conn, "goal"), json!("finish"), "a setting the other device did not touch is kept");
        assert!(recorded_matches_lists(&conn).unwrap());
    }

    #[test]
    fn a_newer_remote_weekly_hours_replaces_a_chosen_one_and_is_written_down() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        put(&conn, &uuid, "prefs_scalar", &["hours_per_week"], Some(json!(9))).unwrap();
        remote(&conn, &scalar_key("hours_per_week"), json!(14));
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(column_of(&conn, "hours_per_week"), json!(14));
        let view = crate::choice_questions::view(&conn, chrono::Utc::now()).unwrap();
        assert_eq!(view.decided.len(), 1);
        assert!(view.decided[0].text.contains("weekly hours from 9h to 14h"));
    }

    #[test]
    fn a_value_of_the_wrong_type_for_a_setting_is_refused() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        let before = column_of(&conn, "hours_per_week");
        remote(&conn, &scalar_key("hours_per_week"), json!("lots"));
        remote(&conn, &scalar_key("nonsense"), json!(1));
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(column_of(&conn, "hours_per_week"), before);
        assert_eq!(unapplied_count(&conn), 2);
    }

    #[test]
    fn the_old_combined_row_applies_per_column_and_a_newer_own_value_beats_it() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        remote(&conn, &legacy_prefs_key(), json!([21, "main", "name", null, 4, null, 1, "sunday"]));
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(column_of(&conn, "hours_per_week"), json!(21));
        assert_eq!(column_of(&conn, "week_start"), json!("sunday"));
        assert_eq!(column_of(&conn, "plan_slots"), json!(4));
        put(&conn, &uuid, "prefs_scalar", &["hours_per_week"], Some(json!(9))).unwrap();
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(column_of(&conn, "hours_per_week"), json!(9), "a newer value of its own is not undone by the old row");
        assert_eq!(column_of(&conn, "week_start"), json!("sunday"));
        assert!(recorded_matches_lists(&conn).unwrap());
    }

    #[test]
    fn writing_a_setting_never_writes_the_old_combined_key() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        put(&conn, &uuid, "prefs_scalar", &["goal"], Some(json!("finish"))).unwrap();
        sync_lists(&conn).unwrap();
        assert!(!has_events_under(&conn, &legacy_prefs_key()).unwrap());
        assert!(has_events_under(&conn, &scalar_key("goal")).unwrap());
    }

    #[test]
    fn a_key_part_holding_the_separator_is_refused_and_nothing_is_written() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        let events = event_count(&conn);
        assert!(put(&conn, &uuid, "prefs_queue", &["a\u{1f}b"], Some(json!(1))).is_err());
        assert_eq!(event_count(&conn), events);
    }

    #[test]
    fn a_key_of_an_unknown_shape_or_a_value_the_table_refuses_is_not_turned_into_a_removal() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        remote(&conn, &format!("{PREF_PREFIX}prefs_queue:a\u{1f}b\u{1f}c"), json!(1));
        remote(&conn, &format!("{PREF_PREFIX}acquisition_decisions:730"), json!("maybe"));
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(unapplied_count(&conn), 2);
        let events = event_count(&conn);
        assert_eq!(sync_lists(&conn).unwrap(), 0);
        assert_eq!(event_count(&conn), events);
        assert_eq!(nulls(&conn), 0);
    }

    #[test]
    fn a_local_edit_of_a_refused_row_is_recorded_and_wins() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        remote(&conn, &format!("{PREF_PREFIX}acquisition_decisions:730"), json!("maybe"));
        apply_remote(&conn, &uuid).unwrap();
        conn.execute("INSERT INTO acquisition_decisions (appid, verdict, decided_at) VALUES ('730', 'bought', '2026-10-01')", []).unwrap();
        assert_eq!(sync_lists(&conn).unwrap(), 1);
        assert_eq!(apply_remote(&conn, &uuid).unwrap(), 0);
        assert_eq!(unapplied_count(&conn), 0);
        let verdict: String = conn.query_row("SELECT verdict FROM acquisition_decisions WHERE appid = '730'", [], |r| r.get(0)).unwrap();
        assert_eq!(verdict, "bought");
    }

    #[test]
    fn a_refused_row_is_applied_by_the_next_pass_once_it_can_be() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        let key = format!("{PREF_PREFIX}prefs_queue:10");
        remote(&conn, &key, json!(3));
        conn.execute("INSERT INTO set_unapplied (key, value, local, reason) VALUES (?1, '3', NULL, 'older')", [&key]).unwrap();
        assert_eq!(retry_unapplied(&conn).unwrap(), 1);
        assert_eq!(unapplied_count(&conn), 0);
        let position: i64 = conn.query_row("SELECT position FROM prefs_queue WHERE appid = '10'", [], |r| r.get(0)).unwrap();
        assert_eq!(position, 3);
    }

    #[test]
    fn fields_a_newer_version_added_are_applied_by_their_known_columns_and_written_back_with_the_row() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        let key = format!("{PREF_PREFIX}recon_ignored:730\u{1f}steam");
        remote(&conn, &key, json!({"store_minutes": 90, "reason": "dupe"}));
        assert_eq!(apply_remote(&conn, &uuid).unwrap(), 1);
        assert_eq!(unapplied_count(&conn), 0);
        assert_eq!(sync_lists(&conn).unwrap(), 0, "the known columns match, so nothing is recorded back");
        conn.execute("UPDATE recon_ignored SET store_minutes = 120 WHERE appid = '730'", []).unwrap();
        assert_eq!(sync_lists(&conn).unwrap(), 1);
        let text: String = conn.query_row("SELECT json FROM event_log WHERE target = ?1 ORDER BY rowid DESC LIMIT 1", [&key], |r| r.get(0)).unwrap();
        let event: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(event["payload"]["data"]["value"], json!({"store_minutes": 120, "reason": "dupe"}));
    }

    fn event_count(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM event_log WHERE kind = 'set' AND target LIKE 'pref:%'", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn put_records_a_change_once_and_projects_it() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        let before = event_count(&conn);
        assert!(put(&conn, &uuid, "prefs_hidden", &["77"], Some(json!(1))).unwrap());
        assert_eq!(event_count(&conn), before + 1);
        assert!(!put(&conn, &uuid, "prefs_hidden", &["77"], Some(json!(1))).unwrap(), "unchanged writes nothing");
        assert_eq!(event_count(&conn), before + 1);
        let hidden: i64 = conn.query_row("SELECT count(*) FROM prefs_hidden WHERE appid = '77'", [], |r| r.get(0)).unwrap();
        assert_eq!(hidden, 1);
        assert!(put(&conn, &uuid, "prefs_hidden", &["77"], None).unwrap());
        let hidden: i64 = conn.query_row("SELECT count(*) FROM prefs_hidden WHERE appid = '77'", [], |r| r.get(0)).unwrap();
        assert_eq!(hidden, 0);
        assert!(recorded_matches_lists(&conn).unwrap());
    }

    #[test]
    fn an_old_unflagged_local_link_is_not_a_merged_alias_and_keeps_its_name() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        remote(&conn, &format!("{IDENTITY_PREFIX}local:x"), json!("123"));
        apply_remote(&conn, &uuid).unwrap();
        assert!(hidden_aliases(&conn).unwrap().is_empty());
        remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:x"), json!(true));
        apply_remote(&conn, &uuid).unwrap();
        assert!(hidden_aliases(&conn).unwrap().contains("local:x"));
    }

    #[test]
    fn a_self_link_and_a_same_game_copy_are_not_merged_aliases() {
        let conn = mem();
        put_merged_identity(&conn, "local:self", "local:self").unwrap();
        put_identity(&conn, "gog:1", Some("123")).unwrap();
        assert!(hidden_aliases(&conn).unwrap().is_empty());
        put_merged_identity(&conn, "local:old", "123").unwrap();
        assert_eq!(hidden_aliases(&conn).unwrap().into_iter().collect::<Vec<_>>(), vec!["local:old".to_string()]);
    }

    #[test]
    fn arriving_with_an_old_unflagged_local_link_and_its_name_keeps_the_name_and_logs_no_removal() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        remote(&conn, &format!("{PREF_PREFIX}local_games:local:x"), json!("X"));
        remote(&conn, &format!("{IDENTITY_PREFIX}local:x"), json!("123"));
        apply_remote(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        let names: Vec<String> = conn.prepare("SELECT appid FROM local_games").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(names, vec!["local:x".to_string()]);
        let latest = crate::session_events::latest_rows(&conn, &format!("{PREF_PREFIX}local_games:local:x")).unwrap();
        assert!(latest.iter().all(|(_, _, _, v)| !v.is_null()));
    }

    #[test]
    fn adoption_keeps_a_removed_game_that_this_device_has_sessions_for() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        remote(&conn, &format!("{PREF_PREFIX}local_games:local:c"), serde_json::Value::Null);
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:c', 'C')", []).unwrap();
        conn.execute("INSERT INTO sessions (appid, start, end, minutes, source) VALUES ('local:c', '2026-01-01T10:00:00', '2026-01-01T11:00:00', 60, 'manual')", []).unwrap();
        conn.execute("DELETE FROM set_adopted", []).unwrap();
        adopt_new_lists(&conn).unwrap();
        let n: i64 = conn.query_row("SELECT count(*) FROM local_games WHERE appid = 'local:c'", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn adoption_leaves_an_emulator_name_alone_when_the_log_holds_a_removal_for_it() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        remote(&conn, &format!("{PREF_PREFIX}local_games:emu:snes:zelda"), serde_json::Value::Null);
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('emu:snes:zelda', 'Zelda')", []).unwrap();
        conn.execute("DELETE FROM set_adopted", []).unwrap();
        adopt_new_lists(&conn).unwrap();
        assert_eq!(names(&conn), vec![("emu:snes:zelda".to_string(), "Zelda".to_string())]);
    }

    fn names(conn: &Connection) -> Vec<(String, String)> {
        conn.prepare("SELECT appid, name FROM local_games ORDER BY appid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    }

    #[test]
    fn adoption_gives_an_unnamed_main_game_the_name_of_the_merged_alias_it_deletes() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', 'Old Name')", []).unwrap();
        put_merged_identity(&conn, "local:old", "local:main").unwrap();
        conn.execute("DELETE FROM set_adopted", []).unwrap();
        adopt_new_lists(&conn).unwrap();
        assert_eq!(names(&conn), vec![("local:main".to_string(), "Old Name".to_string())]);
    }

    #[test]
    fn a_name_guessed_by_a_receiver_loses_to_the_merging_devices_own_row_at_adoption() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        put_unchosen_name(&conn, &uuid, "local:main", "Guess");
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:main', 'Real')", []).unwrap();
        conn.execute("DELETE FROM set_adopted", []).unwrap();
        adopt_new_lists(&conn).unwrap();
        sync_lists(&conn).unwrap();
        assert_eq!(names(&conn), vec![("local:main".to_string(), "Real".to_string())]);
        assert!(chosen_value_holds(&conn, "pref:local_games:local:main").unwrap());
        assert_eq!(present_prefix(&conn, "pref:local_games:", str::to_string).unwrap().get("pref:local_games:local:main"), Some(&json!("Real")));
    }

    #[test]
    fn a_main_game_whose_name_another_device_removed_is_not_named_again_from_an_alias() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        remote(&conn, &format!("{PREF_PREFIX}local_games:local:main"), json!("Gone"));
        remote(&conn, &format!("{PREF_PREFIX}local_games:local:main"), serde_json::Value::Null);
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', 'Old Name')", []).unwrap();
        remote(&conn, &format!("{IDENTITY_PREFIX}local:old"), json!("local:main"));
        remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:old"), json!(true));
        apply_remote(&conn, &uuid).unwrap();
        assert!(names(&conn).is_empty());
    }

    fn put_unchosen_name(conn: &Connection, uuid: &str, appid: &str, name: &str) {
        put_many_unchosen(conn, uuid, vec![("local_games", vec![appid.to_string()], Some(json!(name)))]).unwrap();
        conn.execute("DELETE FROM local_games", []).unwrap();
    }

    #[test]
    fn the_name_a_receiver_gives_a_main_game_is_a_seed_and_a_real_name_arriving_later_replaces_it() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', 'Guess')", []).unwrap();
        remote(&conn, &format!("{IDENTITY_PREFIX}local:old"), json!("local:main"));
        remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:old"), json!(true));
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(names(&conn), vec![("local:main".to_string(), "Guess".to_string())]);
        assert!(!chosen_value_holds(&conn, "pref:local_games:local:main").unwrap());
        remote(&conn, "pref:local_games:local:main", json!("Real"));
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(names(&conn), vec![("local:main".to_string(), "Real".to_string())]);
    }

    #[test]
    fn a_stored_hours_number_that_does_not_read_back_equal_is_recorded_once_not_every_pass() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        conn.execute("INSERT INTO imported_hours (uuid, appid, hours, source, imported_at) VALUES (?1, 'local:x', 1931.8000000000002, 'csv', 'd')", [&uuid]).unwrap();
        assert!(sync_lists(&conn).unwrap() >= 1);
        assert_eq!(sync_lists(&conn).unwrap(), 0);
    }

    #[test]
    fn a_merged_alias_with_an_unreadable_name_does_not_stop_adoption_or_apply() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', X'ff00')", []).unwrap();
        put_merged_identity(&conn, "local:old", "local:main").unwrap();
        conn.execute("DELETE FROM set_adopted", []).unwrap();
        adopt_new_lists(&conn).unwrap();
        assert!(names(&conn).is_empty());
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', X'ff00')", []).unwrap();
        apply_remote(&conn, &uuid).unwrap();
        assert!(names(&conn).is_empty());
    }

    #[test]
    fn an_imported_hours_value_that_is_not_hours_is_dropped_and_recorded_over_and_never_reaches_the_table() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        remote(&conn, &format!("{PREF_PREFIX}imported_hours:local:x"), json!(["abc", "csv", "2026-10-01"]));
        remote(&conn, &format!("{PREF_PREFIX}imported_hours:local:y"), json!([-4.0, "csv", "2026-10-01"]));
        remote(&conn, &format!("{PREF_PREFIX}imported_hours:local:z"), json!([1e300, "csv", "2026-10-01"]));
        remote(&conn, &format!("{PREF_PREFIX}imported_hours:local:ok"), json!([2.5, "csv", "2026-10-01"]));
        apply_remote(&conn, &uuid).unwrap();
        remote(&conn, &format!("{PREF_PREFIX}imported_hours:local:s"), json!([2.5, 7, "2026-10-01"]));
        apply_remote(&conn, &uuid).unwrap();
        assert!(load_unapplied(&conn).unwrap().is_empty());
        sync_lists(&conn).unwrap();
        let latest = crate::session_events::latest_rows(&conn, &format!("{PREF_PREFIX}imported_hours:local:x")).unwrap();
        assert!(latest.iter().all(|(_, _, _, v)| v.is_null()));
        let rows = crate::imported_hours::load_all(&conn, &uuid).unwrap();
        assert_eq!(rows.iter().map(|r| r.appid.as_str()).collect::<Vec<_>>(), vec!["local:ok"]);
        conn.execute("INSERT INTO imported_hours (uuid, appid, hours, source, imported_at) VALUES (?1, 'local:bad', 'abc', 'csv', 'd')", [&uuid]).unwrap();
        let rows = crate::imported_hours::load_all(&conn, &uuid).unwrap();
        assert_eq!(rows.iter().map(|r| r.appid.as_str()).collect::<Vec<_>>(), vec!["local:ok"]);
    }

    #[test]
    fn a_main_game_whose_id_starts_another_logged_games_id_is_still_named_from_its_alias() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a-b', 'A B')", []).unwrap();
        sync_lists(&conn).unwrap();
        remote(&conn, &format!("{IDENTITY_PREFIX}local:a-b"), json!("local:a"));
        remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:a-b"), json!(true));
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(names(&conn), vec![("local:a".to_string(), "A B".to_string())]);
    }

    #[test]
    fn a_flagged_merge_arriving_names_the_unnamed_main_game_and_a_named_one_keeps_its_name() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:bmain', 'Kept')", []).unwrap();
        sync_lists(&conn).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:old', 'Old Name'), ('local:b', 'B alias')", []).unwrap();
        remote(&conn, &format!("{IDENTITY_PREFIX}local:old"), json!("local:main"));
        remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:old"), json!(true));
        remote(&conn, &format!("{IDENTITY_PREFIX}local:b"), json!("local:bmain"));
        remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}local:b"), json!(true));
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(names(&conn), vec![("local:bmain".to_string(), "Kept".to_string()), ("local:main".to_string(), "Old Name".to_string())]);
    }

    #[test]
    fn adding_a_game_by_the_name_of_a_merged_alias_is_refused_as_already_in_the_library() {
        let conn = mem();
        put_merged_identity(&conn, "local:hades", "1145360").unwrap();
        assert!(crate::commands::refuse_merged_alias(&conn, "Hades").is_err());
        assert!(crate::commands::refuse_merged_alias(&conn, "Tunic").is_ok());
    }

    #[test]
    fn a_link_from_another_device_folds_the_local_rows_here_and_applying_it_again_changes_nothing() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        for id in ["local:a", "local:a--1"] {
            conn.execute("INSERT INTO local_games (appid, name) VALUES (?1, 'A')", [id]).unwrap();
        }
        conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('local:a--1', '/x/run.sh')", []).unwrap();
        conn.execute("INSERT INTO choice_questions (id, kind, question, context, raised_at) VALUES ('proton_keep:local:a--1', 'proton_keep', '{}', '{\"appid\":\"local:a--1\"}', 'x')", []).unwrap();
        remote(&conn, &format!("{IDENTITY_PREFIX}local:a--1"), json!("local:a"));
        apply_remote(&conn, &uuid).unwrap();
        let paths = crate::repo::load_exe_paths(&conn).unwrap();
        assert_eq!(paths.get("local:a").map(String::as_str), Some("/x/run.sh"));
        assert!(!paths.contains_key("local:a--1"));
        let questions: i64 = conn.query_row("SELECT count(*) FROM choice_questions", [], |r| r.get(0)).unwrap();
        assert_eq!(questions, 0);
        assert_eq!(apply_remote(&conn, &uuid).unwrap(), 0);
        assert_eq!(crate::repo::load_exe_paths(&conn).unwrap(), paths);
    }

    #[test]
    fn an_old_link_without_the_merge_flag_folds_only_local_aliases_and_a_flagged_link_folds_any() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('gog:1', '/x/run.sh')", []).unwrap();
        conn.execute("INSERT INTO exe_paths (appid, path) VALUES ('gog:2', '/y/run.sh')", []).unwrap();
        remote(&conn, &format!("{IDENTITY_PREFIX}gog:1"), json!("1"));
        remote(&conn, &format!("{IDENTITY_PREFIX}gog:2"), json!("2"));
        remote(&conn, &format!("{IDENTITY_MERGE_PREFIX}gog:2"), json!(true));
        apply_remote(&conn, &uuid).unwrap();
        let paths = crate::repo::load_exe_paths(&conn).unwrap();
        assert_eq!(paths.get("gog:1").map(String::as_str), Some("/x/run.sh"));
        assert!(!paths.contains_key("gog:2"));
        assert_eq!(paths.get("2").map(String::as_str), Some("/y/run.sh"));
    }

    #[test]
    fn a_same_game_link_with_its_self_link_arrives_and_stays_on_every_pass() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        remote(&conn, &format!("{IDENTITY_PREFIX}1"), json!("1"));
        remote(&conn, &format!("{IDENTITY_PREFIX}gog:7"), json!("1"));
        apply_remote(&conn, &uuid).unwrap();
        let table = |c: &Connection| -> Vec<(String, String)> { c.prepare("SELECT appid, canonical_id FROM game_identity ORDER BY appid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap() };
        let want = vec![("1".to_string(), "1".to_string()), ("gog:7".to_string(), "1".to_string())];
        assert_eq!(table(&conn), want);
        sync_lists(&conn).unwrap();
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(table(&conn), want);
    }

    #[test]
    fn links_made_from_both_sides_keep_the_newer_journal_the_dropped_one_and_undo_brings_it_back_as_the_winner() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        sync_lists(&conn).unwrap();
        put_merged_identity(&conn, "x", "r").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        remote(&conn, &format!("{IDENTITY_PREFIX}r"), json!("x"));
        apply_remote(&conn, &uuid).unwrap();
        let table = |c: &Connection| -> Vec<(String, String)> { c.prepare("SELECT appid, canonical_id FROM game_identity ORDER BY appid").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap() };
        assert_eq!(table(&conn), vec![("r".to_string(), "x".to_string())]);
        let view = crate::choice_questions::view(&conn, chrono::Utc::now()).unwrap();
        assert_eq!(view.decided.len(), 1);
        assert!(view.decided[0].text.contains("dropped the link of x to r"));
        sync_lists(&conn).unwrap();
        assert_eq!(apply_remote(&conn, &uuid).unwrap(), 0);
        put(&conn, &uuid, "prefs_completed", &["x"], Some(json!("2026-01-01"))).unwrap();
        crate::choice_commands::undo_decided_in(&conn, view.decided[0].id.parse().unwrap()).unwrap();
        let completed: Vec<Vec<String>> = rows(&conn, "prefs_completed").unwrap().into_iter().map(|(p, _)| p).collect();
        assert_eq!(completed, vec![vec!["r".to_string()]]);
        assert_eq!(table(&conn), vec![("x".to_string(), "r".to_string())]);
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(table(&conn), vec![("x".to_string(), "r".to_string())]);
        assert_eq!(identity_merge_flags(&conn).unwrap().get("x"), Some(&true));
        assert_eq!(crate::choice_questions::view(&conn, chrono::Utc::now()).unwrap().decided.len(), 1);
    }

    #[test]
    fn re_pointing_a_link_keeps_its_merge_flag_and_a_new_link_gets_false() {
        let conn = mem();
        put_merged_identity(&conn, "x", "y").unwrap();
        put_identity(&conn, "x", Some("z")).unwrap();
        assert_eq!(identity_merge_flags(&conn).unwrap().get("x"), Some(&true));
        put_identity(&conn, "n", Some("z")).unwrap();
        assert_eq!(identity_merge_flags(&conn).unwrap().get("n"), Some(&false));
        put_identity(&conn, "x", None).unwrap();
        assert!(!identity_merge_flags(&conn).unwrap().contains_key("x"));
    }

    #[test]
    fn a_rule_re_keyed_by_an_arriving_link_stays_re_keyed_and_is_not_written_back_over() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        crate::choice_rules::remember(&conn, moth_core::choices::ChoiceKind::GapCounts, "game:local:a--1", "count").unwrap();
        sync_lists(&conn).unwrap();
        sync_settings(&conn).unwrap();
        remote(&conn, &format!("{IDENTITY_PREFIX}local:a--1"), json!("local:a"));
        apply_remote(&conn, &uuid).unwrap();
        let scopes = |c: &Connection| crate::choice_rules::list(c).unwrap().into_iter().map(|r| r.scope.rsplit('|').next().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(scopes(&conn), vec!["game:local:a".to_string()]);
        sync_lists(&conn).unwrap();
        sync_settings(&conn).unwrap();
        apply_remote(&conn, &uuid).unwrap();
        assert_eq!(scopes(&conn), vec!["game:local:a".to_string()]);
    }

    #[test]
    fn a_rule_forgotten_on_another_device_in_the_same_chunk_as_its_link_is_not_brought_back_by_the_fold() {
        let conn = mem();
        let uuid = crate::repo::current_user(&conn).unwrap();
        crate::repo::load_prefs(&conn, &uuid).unwrap();
        crate::choice_rules::remember(&conn, moth_core::choices::ChoiceKind::GapCounts, "game:local:a--1", "count").unwrap();
        sync_lists(&conn).unwrap();
        sync_settings(&conn).unwrap();
        let scope = crate::choice_rules::list(&conn).unwrap().remove(0).scope;
        let key = format!("{PREF_PREFIX}choice_rules:{}{}{scope}", moth_core::choices::ChoiceKind::GapCounts.key(), moth_core::events::sets::KEY_SEPARATOR);
        remote(&conn, &format!("{IDENTITY_PREFIX}local:a--1"), json!("local:a"));
        remote(&conn, &key, Value::Null);
        apply_remote(&conn, &uuid).unwrap();
        assert!(crate::choice_rules::list(&conn).unwrap().is_empty());
        sync_lists(&conn).unwrap();
        sync_settings(&conn).unwrap();
        apply_remote(&conn, &uuid).unwrap();
        assert!(crate::choice_rules::list(&conn).unwrap().is_empty());
    }

    #[test]
    fn a_link_cleared_by_the_table_also_clears_its_merge_flag_so_a_later_plain_link_does_not_inherit_it() {
        let conn = mem();
        assert!(put_identity_as(&conn, "gog:7", Some("1"), Some(true)).unwrap());
        assert_eq!(identity_merge_flags(&conn).unwrap().get("gog:7"), Some(&true));
        conn.execute("DELETE FROM game_identity WHERE appid = 'gog:7'", []).unwrap();
        sync_identities(&conn).unwrap();
        assert!(!identity_merge_flags(&conn).unwrap().contains_key("gog:7"));
        assert!(put_identity(&conn, "gog:7", Some("2")).unwrap());
        assert_eq!(identity_merge_flags(&conn).unwrap().get("gog:7"), Some(&false));
    }

    #[test]
    fn a_game_link_is_recorded_once_and_the_table_follows() {
        let conn = mem();
        let count = |c: &Connection| c.query_row::<i64, _, _>("SELECT count(*) FROM event_log WHERE kind = 'set' AND target LIKE 'identity:%'", [], |r| r.get(0)).unwrap();
        let before = count(&conn);
        assert!(put_identity(&conn, "local:g", Some("9")).unwrap());
        assert!(!put_identity(&conn, "local:g", Some("9")).unwrap());
        assert_eq!(count(&conn), before + 1);
        assert_eq!(recorded_identities(&conn).unwrap(), table_identities(&conn).unwrap());
        assert!(put_identity(&conn, "local:g", None).unwrap());
        assert_eq!(recorded_identities(&conn).unwrap(), table_identities(&conn).unwrap());
    }

    #[test]
    fn reopening_a_populated_database_keeps_every_projected_row_and_the_log_reproduces_them() {
        let dir = std::env::temp_dir().join(format!("moth-reopen-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moth.sqlite3");
        let dump = |c: &Connection| -> Vec<String> {
            let mut out = vec![];
            for t in LISTS.iter().chain(SETTINGS.iter()).filter(|t| !["prefs_scalar", "profile"].contains(&t.table)) {
                let table = if t.table == "shared_minutes" { "shared_games" } else { t.table };
                let mut stmt = c.prepare(&format!("SELECT * FROM {table}")).unwrap();
                let n = stmt.column_count();
                let rows: Vec<String> = stmt.query_map([], |r| Ok((0..n).map(|i| format!("{:?}", r.get::<_, Sql>(i).unwrap())).collect::<Vec<_>>().join("|"))).unwrap().map(Result::unwrap).collect();
                out.extend(rows.into_iter().map(|r| format!("{}:{r}", t.table)));
            }
            let mut stmt = c.prepare("SELECT * FROM prefs").unwrap();
            let n = stmt.column_count();
            let rows: Vec<String> = stmt.query_map([], |r| Ok((0..n).map(|i| format!("{:?}", r.get::<_, Sql>(i).unwrap())).collect::<Vec<_>>().join("|"))).unwrap().map(Result::unwrap).collect();
            out.extend(rows.into_iter().map(|r| format!("prefs:{r}")));
            out.sort();
            out
        };
        let before = {
            let conn = crate::db::open(&path).unwrap();
            let uuid = crate::repo::current_user(&conn).unwrap();
            let mut prefs = crate::repo::load_prefs(&conn, &uuid).unwrap();
            prefs.selected = vec!["10".into(), "20".into()];
            prefs.plan_pins.insert("10".into(), 1);
            prefs.hidden = vec!["30".into()];
            prefs.completed.insert("20".into(), "2026-10-02".into());
            prefs.shelves = vec!["Cozy".into()];
            prefs.tags.insert("10".into(), vec!["Cozy".into()]);
            crate::repo::save_prefs(&conn, &uuid, &prefs).unwrap();
            dump(&conn)
        };
        let conn = crate::db::open(&path).unwrap();
        assert_eq!(dump(&conn), before);
        assert!(recorded_matches_lists(&conn).unwrap());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn shared_minutes_only_ever_rise_and_wait_for_their_game() {
        let conn = mem();
        let prefix = "pref:shared_minutes:";
        let apply = |appid: &str, minutes: i64, current: Option<i64>| {
            let current = current.map(|m| json!(m));
            apply_row(&conn, "shared_minutes", "u", &format!("{prefix}{appid}"), prefix, &json!(minutes), current.as_ref())
        };
        let minutes = || -> i64 { conn.query_row("SELECT minutes FROM shared_games WHERE appid = '1973530'", [], |r| r.get(0)).unwrap() };
        assert!(matches!(apply("1973530", 102, None), Outcome::Waiting), "minutes for a game this device has no row for yet wait");
        conn.execute("INSERT INTO shared_games (appid, name, minutes) VALUES ('1973530', 'Limbus Company', 0)", []).unwrap();
        assert!(matches!(apply("1973530", 102, None), Outcome::Applied(true)));
        assert_eq!(minutes(), 102);
        assert!(matches!(apply("1973530", 40, Some(102)), Outcome::Applied(false)));
        assert_eq!(minutes(), 102, "a smaller report never lowers the store's lifetime minutes");
        assert!(matches!(apply("1973530", 130, Some(102)), Outcome::Applied(true)));
        assert_eq!(minutes(), 130);
        assert!(matches!(apply("1973530", -5, None), Outcome::Unapplied(_)), "an impossible number is kept as unapplied");
    }
}
