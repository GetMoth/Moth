use std::collections::BTreeMap;

use anyhow::{bail, Context, Result};
use serde_json::Value;
use chrono::{DateTime, FixedOffset};
use moth_core::i18n::i18n_key;
use moth_core::merge::{plan_union, MergePlan, SessionSpan};
use rusqlite::{params, Connection, OptionalExtension};

use crate::repo::{self, SessionRow};
use crate::session_events;
use crate::set_events;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableMove {
    pub table: String,
    pub moved: usize,
    /// Alias rows whose key the canonical game already had, folded into it by the table's rule.
    pub combined: usize,
    /// Alias rows lost because the canonical row won; each is also listed in `PairReport::notes`.
    pub dropped: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Combine {
    Sum,
    Earliest,
    Latest,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Rule {
    Move,
    Combine(&'static str, Combine),
    Drop,
    Skip,
}

/// What a merge does with each table that has an `appid` column. `Move` re-keys the alias row and drops it when the
/// canonical row exists, `Combine` folds a colliding alias row into the canonical one, `Drop` deletes the alias row,
/// `Skip` is a table another step handles. A table missing here is treated as `Move`, and the registry test fails.
const RULES: [(&str, Rule); 59] = [
    ("acquisition_decisions", Rule::Move),
    ("cloud_links", Rule::Move),
    ("emu_games", Rule::Move),
    ("exe_paths", Rule::Move),
    ("fill_hours_dismissed", Rule::Move),
    ("game_dirs", Rule::Move),
    ("game_identity", Rule::Skip),
    ("game_kinds", Rule::Move),
    ("game_launchers", Rule::Move),
    ("hltb_times", Rule::Move),
    ("itad_matches", Rule::Drop),
    ("imported_hours", Rule::Combine("hours", Combine::Sum)),
    ("installed_games", Rule::Combine("last_seen", Combine::Latest)),
    ("launch_configs", Rule::Move),
    ("launch_trust", Rule::Move),
    ("launcher_kept", Rule::Move),
    ("launcher_wrote", Rule::Move),
    ("library_snapshot_games", Rule::Combine("minutes", Combine::Sum)),
    ("local_games", Rule::Drop),
    ("shared_games", Rule::Drop),
    ("plan_due_moved", Rule::Drop),
    ("lost_play", Rule::Move),
    ("owned_games", Rule::Combine("playtime_minutes", Combine::Sum)),
    ("phone_games", Rule::Move),
    ("game_goals", Rule::Move),
    ("prefs_length_choice", Rule::Move),
    ("plan_due", Rule::Move),
    ("plan_due_release", Rule::Move),
    ("plan_pins", Rule::Move),
    ("plan_reminders", Rule::Move),
    ("prefs_completed", Rule::Combine("completed_at", Combine::Earliest)),
    ("prefs_dropped", Rule::Combine("dropped_at", Combine::Earliest)),
    ("prefs_endless", Rule::Move),
    ("prefs_finished_before_moth", Rule::Move),
    ("prefs_hidden", Rule::Move),
    ("prefs_hour_fixes", Rule::Combine("hours", Combine::Sum)),
    ("prefs_kind_choice", Rule::Move),
    ("prefs_manual_times", Rule::Combine("hours", Combine::Sum)),
    ("prefs_ownership", Rule::Move),
    ("prefs_queue", Rule::Move),
    ("prefs_set_aside", Rule::Move),
    ("prefs_wishlist", Rule::Move),
    ("prefs_wishlist_alerts", Rule::Move),
    ("prefs_wishlist_dismissed", Rule::Move),
    ("prefs_wishlist_origin", Rule::Move),
    ("prefs_wishlist_added", Rule::Move),
    ("prefs_worth_noting", Rule::Move),
    ("psn_minutes", Rule::Combine("minutes", Combine::Sum)),
    ("recon_ignored", Rule::Move),
    ("remote_play_open", Rule::Move),
    ("remote_play_picks", Rule::Move),
    ("removed_play", Rule::Move),
    ("sessions", Rule::Skip),
    ("shelf_games", Rule::Move),
    ("store_deltas", Rule::Move),
    ("umu_ids", Rule::Move),
    ("wishlist_price_history", Rule::Drop),
    ("wishlist_price_lows", Rule::Drop),
    ("wishlist_prices", Rule::Drop),
];

fn rule_of(table: &str) -> Rule {
    RULES.iter().find(|(t, _)| *t == table).map_or(Rule::Move, |(_, rule)| *rule)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UnionOutcome {
    pub groups_merged: usize,
    pub sessions_deleted: usize,
    pub minutes_saved: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PairReport {
    pub alias: String,
    pub canonical: String,
    pub alias_sessions_before: usize,
    pub alias_minutes_before: f64,
    pub canonical_sessions_before: usize,
    pub canonical_minutes_before: f64,
    pub canonical_sessions_after: usize,
    pub canonical_minutes_after: f64,
    pub moved: Vec<TableMove>,
    pub union: UnionOutcome,
    /// The alias's exe path and where it went; "dropped" when the canonical game already had its own.
    pub exe_note: Option<String>,
    pub identity_recorded: bool,
    /// Everything the merge discarded: a value the canonical game's row beat, in words.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OverlapRow {
    pub appid: String,
    pub name: String,
    pub sessions_before: usize,
    pub sessions_after: usize,
    pub outcome: UnionOutcome,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MergeReport {
    pub pairs: Vec<PairReport>,
    pub overlaps: Vec<OverlapRow>,
    pub cross_game_overlaps: usize,
    pub sessions_before: usize,
    pub sessions_after: usize,
    pub minutes_before: f64,
    pub minutes_after: f64,
}

#[derive(Clone, Copy)]
enum Home {
    Key(usize),
    Value,
}

/// The synced tables a merge rewrites through the log, and where each holds the game: in the row's key (at that
/// position after the profile id) or as its value.
const SYNCED: [(&str, Home); 29] = [
    ("acquisition_decisions", Home::Key(0)),
    ("fill_hours_dismissed", Home::Key(0)),
    ("imported_hours", Home::Key(0)),
    ("game_goals", Home::Key(0)),
    ("prefs_length_choice", Home::Key(0)),
    ("plan_due", Home::Key(0)),
    ("plan_due_release", Home::Key(0)),
    ("saved_views", Home::Key(0)),
    ("plan_pins", Home::Key(0)),
    ("plan_reminders", Home::Value),
    ("prefs_completed", Home::Key(0)),
    ("prefs_dropped", Home::Key(0)),
    ("prefs_endless", Home::Key(0)),
    ("prefs_finished_before_moth", Home::Key(0)),
    ("prefs_hidden", Home::Key(0)),
    ("prefs_hour_fixes", Home::Key(0)),
    ("prefs_kind_choice", Home::Key(0)),
    ("prefs_manual_times", Home::Key(0)),
    ("prefs_ownership", Home::Key(0)),
    ("prefs_queue", Home::Key(0)),
    ("prefs_set_aside", Home::Key(0)),
    ("prefs_wishlist", Home::Key(0)),
    ("prefs_wishlist_alerts", Home::Key(0)),
    ("prefs_wishlist_dismissed", Home::Key(0)),
    ("prefs_wishlist_origin", Home::Key(0)),
    ("prefs_wishlist_added", Home::Key(0)),
    ("prefs_worth_noting", Home::Key(0)),
    ("recon_ignored", Home::Key(0)),
    ("shelf_games", Home::Key(1)),
];

fn synced_home(table: &str) -> Option<(&'static str, Home)> {
    SYNCED.iter().find(|(t, _)| *t == table).copied()
}

fn combined_value(how: Combine, canonical: &Value, alias: &Value) -> Value {
    match how {
        Combine::Sum => match (canonical, alias) {
            (Value::Array(kept), Value::Array(other)) if !kept.is_empty() => {
                let mut row = kept.clone();
                let kept_hours = kept[0].as_f64().unwrap_or(0.0);
                let sum = ((kept_hours + other.first().and_then(Value::as_f64).unwrap_or(0.0)) * 100.0).round() / 100.0;
                row[0] = Value::from(if moth_core::data_io::hours_ok(sum) { sum } else { kept_hours });
                Value::Array(row)
            }
            _ => Value::from(canonical.as_f64().unwrap_or(0.0) + alias.as_f64().unwrap_or(0.0)),
        },
        Combine::Earliest => canonical.as_str().min(alias.as_str()).map_or_else(|| canonical.clone(), Value::from),
        Combine::Latest => canonical.as_str().max(alias.as_str()).map_or_else(|| canonical.clone(), Value::from),
    }
}

/// Moves the alias's rows of one synced table to the canonical game as events in the log, with the table's rule,
/// and answers (moved, combined, dropped). Rows of other profiles are left to the table pass.
fn merge_synced(conn: &Connection, uuid: &str, table: &'static str, home: Home, rule: Rule, alias: &str, canonical: &str) -> Result<(usize, usize, usize)> {
    let rows = set_events::rows(conn, table)?;
    let (mut moved, mut combined, mut dropped) = (0, 0, 0);
    let mut edits: Vec<set_events::Edit> = Vec::new();
    for (parts, value) in &rows {
        match home {
            Home::Value if value.as_str() == Some(alias) => {
                edits.push((table, parts.clone(), Some(Value::from(canonical))));
                moved += 1;
            }
            Home::Key(at) if parts.get(at).map(String::as_str) == Some(alias) => {
                let mut target = parts.clone();
                target[at] = canonical.to_string();
                edits.push((table, parts.clone(), None));
                match rows.iter().find(|(p, _)| *p == target) {
                    None => {
                        edits.push((table, target, Some(value.clone())));
                        moved += 1;
                    }
                    Some((_, kept)) => match rule {
                        Rule::Combine(_, how) => {
                            edits.push((table, target, Some(combined_value(how, kept, value))));
                            combined += 1;
                        }
                        _ => dropped += 1,
                    },
                }
            }
            _ => {}
        }
    }
    set_events::put_many(conn, uuid, edits)?;
    Ok((moved, combined, dropped))
}

/// Everything one run does, in one transaction: each alias folded into its
/// canonical game, then (optionally) every game's overlapping sessions unioned.
pub fn merge_all(conn: &Connection, pairs: &[(String, String)], overlaps: bool) -> Result<MergeReport> {
    crate::live::locked(|| merge_all_in(conn, pairs, overlaps))
}

fn merge_all_in(conn: &Connection, pairs: &[(String, String)], overlaps: bool) -> Result<MergeReport> {
    crate::db::write(conn, |tx| {
        let mut report = MergeReport::default();
        (report.sessions_before, report.minutes_before) = session_totals(tx)?;
        for (alias, canonical) in pairs {
            report.pairs.push(merge_pair(tx, alias, canonical)?);
        }
        if overlaps {
            report.overlaps = merge_overlaps_in(tx)?;
        }
        report.cross_game_overlaps = cross_game_overlaps(tx)?;
        (report.sessions_after, report.minutes_after) = session_totals(tx)?;
        Ok(report)
    })
}

pub fn merge_games(conn: &Connection, alias: &str, canonical: &str) -> Result<PairReport> {
    let mut report = merge_all(conn, &[(alias.to_string(), canonical.to_string())], false)?;
    Ok(report.pairs.remove(0))
}

fn merge_pair(conn: &Connection, alias: &str, canonical: &str) -> Result<PairReport> {
    if alias == canonical {
        bail!("cannot merge {alias} into itself");
    }
    flatten_identities(conn)?;
    let root = identity_root(conn, canonical)?;
    if root == alias {
        bail!("cannot merge {alias} into {canonical}: {canonical} is already recorded as a copy of {alias}");
    }
    let canonical = root.as_str();
    let (canon_before, canon_min_before) = game_totals(conn, canonical)?;
    let (alias_before, alias_min_before) = game_totals(conn, alias)?;
    let mut report = PairReport {
        alias: alias.into(),
        canonical: canonical.into(),
        alias_sessions_before: alias_before,
        alias_minutes_before: alias_min_before,
        canonical_sessions_before: canon_before,
        canonical_minutes_before: canon_min_before,
        ..Default::default()
    };

    let alias_exe: Option<String> = conn.query_row("SELECT path FROM exe_paths WHERE appid = ?1", [alias], |r| r.get(0)).optional()?;

    move_sessions(conn, alias, canonical, &mut report)?;
    let uuid = repo::current_user(conn)?;
    fold_tables(conn, &uuid, alias, canonical, false, &mut report)?;
    rekey_rules(conn, &uuid, alias, canonical)?;
    rekey_settled(conn, alias, canonical)?;
    rekey_journal_undo(conn, alias, canonical)?;
    rekey_live(conn, alias, canonical)?;
    let withdrawn = withdraw_about(conn, alias)?;
    if withdrawn > 0 {
        report.notes.push(format!("choice_questions: {withdrawn} pending question(s) about {alias} withdrawn"));
    }

    if let Some(path) = alias_exe {
        let now: Option<String> = conn.query_row("SELECT path FROM exe_paths WHERE appid = ?1", [canonical], |r| r.get(0)).optional()?;
        report.exe_note = Some(if now.as_deref() == Some(path.as_str()) {
            format!("{path} -> {canonical}")
        } else {
            format!("{path} dropped; {canonical} keeps {}", now.unwrap_or_default())
        });
    }

    report.identity_recorded = record_identity(conn, alias, canonical)?;
    report.union = union_game(conn, canonical)?;
    (report.canonical_sessions_after, report.canonical_minutes_after) = game_totals(conn, canonical)?;
    Ok(report)
}

fn fold_tables(conn: &Connection, uuid: &str, alias: &str, canonical: &str, only_local: bool, report: &mut PairReport) -> Result<()> {
    let mut clashes = Vec::new();
    for (table, label) in CLASH_TABLES {
        if let (Some(theirs), Some(mine)) = (row_json(conn, table, alias)?, row_json(conn, table, canonical)?) {
            if show_row(&theirs) != show_row(&mine) {
                clashes.push((table, label, theirs, mine));
            }
        }
    }
    journal_clashes(conn, alias, canonical, clashes)?;
    if !only_local {
        let alias_name: Option<String> = conn.query_row("SELECT name FROM local_games WHERE appid = ?1", [alias], |r| Ok(r.get::<_, String>(0).ok())).optional()?.flatten();
        let canonical_named: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM local_games WHERE appid = ?1)", [canonical], |r| r.get(0))?;
        if let (Some(name), false) = (alias_name, canonical_named) {
            repo::insert_local_game(conn, canonical, &name)?;
        }
        let dropped = repo::drop_local_game(conn, alias)?;
        if dropped > 0 {
            report.moved.push(TableMove { table: "local_games".into(), dropped, ..Default::default() });
        }
    }
    for table in appid_tables(conn)?.into_iter().filter(|t| !only_local || synced_home(t).is_none()) {
        let (logged_moved, logged_combined, logged_dropped) = match synced_home(&table) {
            Some((name, home)) => merge_synced(conn, uuid, name, home, rule_of(&table), alias, canonical)?,
            None => (0, 0, 0),
        };
        let moved = conn.execute(&format!("UPDATE OR IGNORE {table} SET appid = ?1 WHERE appid = ?2"), params![canonical, alias])?;
        let left = conn.query_row(&format!("SELECT count(*) FROM {table} WHERE appid = ?1"), [alias], |r| r.get::<_, i64>(0))? as usize;
        let combined = match rule_of(&table) {
            Rule::Combine(column, how) if left > 0 => combine_into_canonical(conn, &table, column, how, canonical, alias)?,
            _ => 0,
        };
        conn.execute(&format!("DELETE FROM {table} WHERE appid = ?1"), [alias])?;
        let (moved, combined, dropped) = (moved + logged_moved, combined + logged_combined, left - combined + logged_dropped);
        if dropped > 0 {
            report.notes.push(format!("{table}: {dropped} row(s) of {alias} dropped, {canonical}'s kept"));
        }
        if moved + combined + dropped > 0 {
            report.moved.push(TableMove { table, moved, combined, dropped });
        }
    }
    Ok(())
}

fn withdraw_about(conn: &Connection, alias: &str) -> Result<usize> {
    if alias.is_empty() {
        return Ok(0);
    }
    Ok(conn.execute(
        "DELETE FROM choice_questions WHERE instr(context, '\"' || ?1 || '\"') > 0 OR instr(question, '\"game:' || ?1 || '\"') > 0 OR instr(question, '\"pair:' || ?1 || '|') > 0 OR instr(question, '|' || ?1 || '\"') > 0 OR instr(question, '\"id\":\"' || ?1 || '\"') > 0",
        [alias],
    )?)
}

fn rekey_settled(conn: &Connection, alias: &str, canonical: &str) -> Result<()> {
    for table in ["folder_settled", "csv_settled"] {
        conn.execute(&format!("UPDATE {table} SET choice = ?1 WHERE choice = ?2"), params![canonical, alias])?;
    }
    Ok(())
}

fn rekey_undo_payload(value: &mut Value, alias: &str, canonical: &str) -> bool {
    match value {
        Value::Object(map) => {
            let mut changed = false;
            for (key, inner) in map.iter_mut() {
                if key == "appid" && inner.as_str() == Some(alias) {
                    *inner = Value::from(canonical);
                    changed = true;
                } else if key == "parts" {
                    if let Value::Array(parts) = inner {
                        let scoped = format!("game:{alias}");
                        for part in parts.iter_mut().filter(|p| p.as_str() == Some(alias) || p.as_str() == Some(scoped.as_str())) {
                            *part = Value::from(if part.as_str() == Some(alias) { canonical.to_string() } else { format!("game:{canonical}") });
                            changed = true;
                        }
                    }
                } else {
                    changed |= rekey_undo_payload(inner, alias, canonical);
                }
            }
            changed
        }
        Value::Array(items) => items.iter_mut().fold(false, |changed, item| rekey_undo_payload(item, alias, canonical) | changed),
        _ => false,
    }
}

fn rekey_journal_undo(conn: &Connection, alias: &str, canonical: &str) -> Result<()> {
    let rows: Vec<(i64, String)> = conn
        .prepare("SELECT id, undo FROM auto_choices WHERE undo IS NOT NULL AND instr(undo, ?1) > 0")?
        .query_map([alias], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, text) in rows {
        let Ok(mut payload) = serde_json::from_str::<Value>(&text) else { continue };
        if payload.get("identity").is_none() && rekey_undo_payload(&mut payload, alias, canonical) {
            conn.execute("UPDATE auto_choices SET undo = ?1 WHERE id = ?2", params![payload.to_string(), id])?;
        }
    }
    Ok(())
}

type Row = serde_json::Map<String, Value>;
type Clash = (&'static str, &'static str, Row, Row);

const CLASH_TABLES: [(&str, &str); 3] = [("exe_paths", i18n_key("program path")), ("launch_configs", i18n_key("launch setup")), ("game_dirs", i18n_key("game folder"))];

fn row_json(conn: &Connection, table: &str, appid: &str) -> Result<Option<serde_json::Map<String, Value>>> {
    let mut stmt = conn.prepare(&format!("SELECT * FROM {table} WHERE appid = ?1"))?;
    let names: Vec<String> = stmt.column_names().map(|n| n.to_string()).collect();
    let row = stmt
        .query_row([appid], |r| {
            let mut map = serde_json::Map::new();
            for (i, name) in names.iter().enumerate() {
                let value = match r.get_ref(i)? {
                    rusqlite::types::ValueRef::Integer(n) => Value::from(n),
                    rusqlite::types::ValueRef::Real(f) => Value::from(f),
                    rusqlite::types::ValueRef::Text(t) => Value::from(String::from_utf8_lossy(t).to_string()),
                    _ => Value::Null,
                };
                map.insert(name.clone(), value);
            }
            Ok(map)
        })
        .optional()?;
    Ok(row)
}

fn show_row(row: &serde_json::Map<String, Value>) -> String {
    row.iter().filter(|(k, _)| k.as_str() != "appid" && k.as_str() != "updated_at").map(|(_, v)| v.as_str().map_or_else(|| v.to_string(), str::to_string)).collect::<Vec<_>>().join(" ")
}

fn journal_clashes(conn: &Connection, alias: &str, canonical: &str, dropped: Vec<Clash>) -> Result<()> {
    for (table, label, theirs, mine) in dropped {
        let text = moth_core::choice_words::Decided::LinkClash { alias: alias.to_string(), canonical: canonical.to_string(), what: label.to_string(), kept: show_row(&mine), dropped: show_row(&theirs) }.stored();
        let mut row = theirs;
        row.remove("appid");
        let undo = serde_json::json!({"local_table": table, "appid": canonical, "row": row});
        crate::choice_questions::journal(conn, moth_core::choices::ChoiceKind::SyncConflict, &text, Some(&undo), chrono::Utc::now())?;
    }
    Ok(())
}

fn rekey_rules(conn: &Connection, uuid: &str, alias: &str, canonical: &str) -> Result<()> {
    use moth_core::choices::{rekey_scope, ChoiceKind, Rekey};
    rekey_lost_play_choices(conn, alias, canonical)?;
    let rows = set_events::rows(conn, "choice_rules")?;
    let mut edits: Vec<set_events::Edit> = Vec::new();
    for (parts, value) in &rows {
        let [kind, scope] = parts.as_slice() else { continue };
        let names_a_game = [ChoiceKind::SeveralRunning, ChoiceKind::FolderName, ChoiceKind::CsvMatch].iter().any(|k| k.key() == kind);
        let new_value = if names_a_game && value.as_str() == Some(alias) {
            Value::from(canonical)
        } else if kind == ChoiceKind::LostPlayCopy.key() {
            value.as_str().and_then(|v| rekey_copy_choice(v, alias, canonical)).map_or_else(|| value.clone(), Value::from)
        } else {
            value.clone()
        };
        match rekey_scope(scope, alias, canonical) {
            Rekey::Same => {
                if new_value != *value {
                    edits.push(("choice_rules", parts.clone(), Some(new_value)));
                }
            }
            Rekey::Drop => edits.push(("choice_rules", parts.clone(), None)),
            Rekey::To(target) => {
                edits.push(("choice_rules", parts.clone(), None));
                let there = vec![kind.clone(), target];
                match rows.iter().find(|(p, _)| *p == there) {
                    None => edits.push(("choice_rules", there, Some(new_value))),
                    Some((_, kept)) if *kept != new_value => {
                        let text = moth_core::choice_words::Decided::RuleClash { alias: alias.to_string(), canonical: canonical.to_string(), kind: kind.clone(), kept: kept.to_string(), dropped: new_value.to_string() }.stored();
                        let own = crate::session_events::device_id(conn)?;
                        let mine = moth_core::choices::scope_device(&there[1]).is_none_or(|d| d == own.as_str());
                        let undo = mine.then(|| serde_json::json!({"table": "choice_rules", "parts": there, "before": new_value}));
                        crate::choice_questions::journal(conn, ChoiceKind::SyncConflict, &text, undo.as_ref(), chrono::Utc::now())?;
                    }
                    Some(_) => {}
                }
            }
        }
    }
    set_events::put_many(conn, uuid, edits)?;
    Ok(())
}

/// A lost-play answer or remembered rule names `account|appid`; after a merge it names the main game.
fn rekey_copy_choice(choice: &str, alias: &str, canonical: &str) -> Option<String> {
    let (account, appid) = choice.split_once('|')?;
    (appid == alias).then(|| format!("{account}|{canonical}"))
}

fn rekey_lost_play_choices(conn: &Connection, alias: &str, canonical: &str) -> Result<()> {
    let rows: Vec<(i64, String)> = conn.prepare("SELECT id, chosen FROM lost_play WHERE chosen IS NOT NULL")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    for (id, chosen) in rows {
        if let Some(new) = rekey_copy_choice(&chosen, alias, canonical) {
            conn.execute("UPDATE lost_play SET chosen = ?1 WHERE id = ?2", params![new, id])?;
        }
    }
    Ok(())
}

fn rekey_live(conn: &Connection, alias: &str, canonical: &str) -> Result<()> {
    crate::live::with_state(conn, |s| s.rekey(alias, canonical))?;
    let (alias, canonical) = (alias.to_string(), canonical.to_string());
    crate::db::after_commit(conn, move || crate::launcher::rekey_started(&alias, &canonical));
    Ok(())
}

/// What another device's game link means on this one: the local, non-synced rows of the alias follow the canonical game, as the merging device's own `merge_pair` did. Safe to repeat.
pub fn fold_local(conn: &Connection, alias: &str, canonical: &str) -> Result<()> {
    fold(conn, alias, canonical, true)
}

/// The same fold for a merge link this device itself restores (an undone dropped link): no other device wrote the move of the synced rows, so they follow the main game here too, through the log.
pub fn fold_restored(conn: &Connection, alias: &str, canonical: &str) -> Result<()> {
    fold(conn, alias, canonical, false)
}

fn fold(conn: &Connection, alias: &str, canonical: &str, only_local: bool) -> Result<()> {
    if alias == canonical || alias.is_empty() || canonical.is_empty() {
        return Ok(());
    }
    let uuid = repo::current_user(conn)?;
    let mut ignored = PairReport::default();
    fold_tables(conn, &uuid, alias, canonical, only_local, &mut ignored)?;
    withdraw_about(conn, alias)?;
    rekey_rules(conn, &uuid, alias, canonical)?;
    rekey_settled(conn, alias, canonical)?;
    rekey_journal_undo(conn, alias, canonical)?;
    rekey_live(conn, alias, canonical)
}

/// Folds every alias row that collided with a canonical row into it. Returns how many were combined.
fn combine_into_canonical(conn: &Connection, table: &str, column: &str, how: Combine, canonical: &str, alias: &str) -> Result<usize> {
    let mut info = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let keys: Vec<String> = info
        .query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, i64>(5)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|(name, pk)| *pk > 0 && name != "appid")
        .map(|(name, _)| name)
        .collect();
    let matching: String = keys.iter().map(|k| format!(" AND a.{k} = {table}.{k}")).collect();
    let theirs = format!("(SELECT a.{column} FROM {table} a WHERE a.appid = ?2{matching})");
    let value = match how {
        Combine::Sum => format!("coalesce({column}, 0) + coalesce({theirs}, 0)"),
        Combine::Earliest => format!("CASE WHEN {column} IS NULL THEN {theirs} WHEN {theirs} IS NULL THEN {column} ELSE min({column}, {theirs}) END"),
        Combine::Latest => format!("CASE WHEN {column} IS NULL THEN {theirs} WHEN {theirs} IS NULL THEN {column} ELSE max({column}, {theirs}) END"),
    };
    let sql = format!("UPDATE {table} SET {column} = {value} WHERE appid = ?1 AND EXISTS (SELECT 1 FROM {table} a WHERE a.appid = ?2{matching})");
    Ok(conn.execute(&sql, params![canonical, alias])?)
}

/// Alias sessions become canonical ones.
fn move_sessions(conn: &Connection, alias: &str, canonical: &str, report: &mut PairReport) -> Result<()> {
    let ids: Vec<i64> = conn.prepare("SELECT id FROM sessions WHERE appid = ?1")?.query_map([alias], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for id in &ids {
        session_events::amend(conn, *id, |a| a.appid = Some(canonical.to_string()))?;
    }
    let moved = ids.len();
    if moved > 0 {
        report.moved.push(TableMove { table: "sessions".into(), moved, ..Default::default() });
    }
    Ok(())
}

/// The game an id resolves to by following `game_identity` links; a cycle is an error.
fn identity_root(conn: &Connection, id: &str) -> Result<String> {
    let mut seen = vec![id.to_string()];
    loop {
        let next: Option<String> = conn.query_row("SELECT canonical_id FROM game_identity WHERE appid = ?1", [seen.last().unwrap()], |r| r.get(0)).optional()?;
        match next {
            None => return Ok(seen.pop().unwrap()),
            Some(n) if n == *seen.last().unwrap() => return Ok(n),
            Some(n) if seen.contains(&n) => bail!("the recorded game links form a loop through {n}"),
            Some(n) => seen.push(n),
        }
    }
}

/// Points every link straight at its root; a link to itself ("not the same game") stays.
fn flatten_identities(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("SELECT appid, canonical_id FROM game_identity")?;
    let rows: Vec<(String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    for (appid, canonical) in rows {
        if appid == canonical {
            continue;
        }
        let root = identity_root(conn, &canonical)?;
        if root != canonical {
            set_events::put_identity_flattened(conn, &appid, &root)?;
        }
    }
    Ok(())
}

/// The alias is remembered so a launcher sync that rediscovers it files it
/// under the canonical game instead of re-creating it (`repo::sync_discovered_games`).
/// `canonical` is already a root; links stay one hop deep.
fn record_identity(conn: &Connection, alias: &str, canonical: &str) -> Result<bool> {
    flatten_identities(conn)?;
    let existing = identity_root(conn, alias)?;
    if existing != alias && existing != canonical {
        bail!("{alias} is already recorded as a copy of {existing}, not {canonical}");
    }
    let pointing: Vec<String> = conn.prepare("SELECT appid FROM game_identity WHERE canonical_id = ?1")?.query_map([alias], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for appid in pointing {
        set_events::put_identity_as(conn, &appid, Some(canonical), None)?;
    }
    let added = conn.query_row("SELECT count(*) = 0 FROM game_identity WHERE appid = ?1", [alias], |r| r.get::<_, bool>(0))?;
    set_events::put_merged_identity(conn, alias, canonical)?;
    Ok(added)
}

/// Tables keyed by an `appid` column, found from the live schema so a table
/// added later is covered. `sessions`, `local_games` and `game_identity` are
/// handled by hand.
fn tables_with_appid(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?;
    let names: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut out = vec![];
    for name in names {
        let mut info = conn.prepare(&format!("PRAGMA table_info({name})"))?;
        let has = info.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?.iter().any(|c| c == "appid");
        if has {
            out.push(name);
        }
    }
    Ok(out)
}

fn appid_tables(conn: &Connection) -> Result<Vec<String>> {
    Ok(tables_with_appid(conn)?.into_iter().filter(|t| !matches!(rule_of(t), Rule::Skip | Rule::Drop)).collect())
}

fn parse(s: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(s).ok()
}

fn sessions_of(conn: &Connection, appid: &str) -> Result<Vec<SessionRow>> {
    repo::sessions_of_games(conn, &[appid.to_string()])
}

fn kept_apart(conn: &Connection, appid: &str) -> Result<std::collections::HashSet<i64>> {
    let decided: std::collections::HashSet<String> = repo::load_inbox_dismissed(conn, &repo::current_user(conn)?)?.into_iter().collect();
    let mut out = std::collections::HashSet::new();
    if !decided.iter().any(|k| k.starts_with("twins:")) {
        return Ok(out);
    }
    let mut stmt = conn.prepare("SELECT id, event_id FROM sessions WHERE appid = ?1 AND event_id IS NOT NULL")?;
    let rows: Vec<(i64, String)> = stmt.query_map([appid], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    for (i, (id_a, a)) in rows.iter().enumerate() {
        for (id_b, b) in &rows[i + 1..] {
            if decided.contains(&moth_core::events::twins::pair_key(a, b)) {
                out.insert(*id_a);
                out.insert(*id_b);
            }
        }
    }
    Ok(out)
}

fn union_game(conn: &Connection, appid: &str) -> Result<UnionOutcome> {
    let rows = sessions_of(conn, appid)?;
    let apart = kept_apart(conn, appid)?;
    let spans: Vec<SessionSpan> = rows
        .iter()
        .filter(|r| !apart.contains(&r.id))
        .filter_map(|r| {
            Some(SessionSpan {
                id: r.id,
                start: parse(&r.start)?,
                end: r.end.as_deref().and_then(parse),
                minutes: r.minutes.unwrap_or(0.0),
                kind: r.kind.clone(),
                source: r.source.clone(),
            })
        })
        .collect();
    apply_plan(conn, &rows, &plan_union(&spans))
}

fn apply_plan(conn: &Connection, rows: &[SessionRow], plan: &MergePlan) -> Result<UnionOutcome> {
    for u in &plan.update {
        // Reuse the original text of the row that already ends there, so the stored format never changes.
        let end = rows
            .iter()
            .filter_map(|r| r.end.as_deref())
            .find(|e| parse(e) == Some(u.end))
            .map(str::to_string)
            .unwrap_or_else(|| u.end.to_rfc3339());
        let minutes = (u.minutes * 100.0).round() / 100.0;
        session_events::amend(conn, u.id, |a| {
            a.end = Some(end.clone());
            a.minutes = Some(minutes);
        })?;
    }
    for id in &plan.delete {
        session_events::remove(conn, *id)?;
    }
    Ok(UnionOutcome { groups_merged: plan.groups_merged, sessions_deleted: plan.delete.len(), minutes_saved: plan.minutes_saved })
}

fn merge_overlaps_in(conn: &Connection) -> Result<Vec<OverlapRow>> {
    let mut stmt = conn.prepare("SELECT DISTINCT appid FROM sessions ORDER BY appid")?;
    let appids: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut out = vec![];
    for appid in appids {
        let before = game_totals(conn, &appid)?.0;
        let outcome = union_game(conn, &appid).with_context(|| format!("merging overlaps of {appid}"))?;
        if outcome.groups_merged > 0 {
            out.push(OverlapRow { name: repo::game_name(conn, &appid)?, sessions_after: before - outcome.sessions_deleted, appid, sessions_before: before, outcome });
        }
    }
    Ok(out)
}

/// Pairs of closed sessions of different games that overlap in time. Legitimate
/// (a launcher beside a game), so only counted.
fn cross_game_overlaps(conn: &Connection) -> Result<usize> {
    let mut stmt = conn.prepare("SELECT appid, start, end FROM sessions WHERE end IS NOT NULL ORDER BY start")?;
    let mut spans: Vec<(String, DateTime<FixedOffset>, DateTime<FixedOffset>)> = vec![];
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))? {
        let (appid, s, e) = row?;
        if let (Some(s), Some(e)) = (parse(&s), parse(&e)) {
            spans.push((appid, s, e));
        }
    }
    spans.sort_by_key(|s| s.1);
    let mut count = 0;
    for (i, a) in spans.iter().enumerate() {
        count += spans[i + 1..].iter().take_while(|b| b.1 < a.2).filter(|b| b.0 != a.0).count();
    }
    Ok(count)
}

fn game_totals(conn: &Connection, appid: &str) -> Result<(usize, f64)> {
    let (n, m): (i64, f64) = conn.query_row("SELECT count(*), coalesce(sum(minutes), 0) FROM sessions WHERE appid = ?1", [appid], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok((n as usize, m))
}

fn session_totals(conn: &Connection) -> Result<(usize, f64)> {
    let (n, m): (i64, f64) = conn.query_row("SELECT count(*), coalesce(sum(minutes), 0) FROM sessions", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok((n as usize, m))
}

/// Per-table row counts for an appid, used by tests and the tool's checks.
pub fn rows_for(conn: &Connection, appid: &str) -> Result<BTreeMap<String, i64>> {
    let mut out = BTreeMap::new();
    for table in appid_tables(conn)?.into_iter().chain(["sessions".into(), "local_games".into()]) {
        let n: i64 = conn.query_row(&format!("SELECT count(*) FROM {table} WHERE appid = ?1"), [appid], |r| r.get(0))?;
        if n > 0 {
            out.insert(table, n);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_summed_imported_hours_value_survives_a_json_round_trip_so_it_is_not_recorded_again() {
        for (a, b) in [(1243.9, 687.9), (0.1, 0.2), (12.35, 7.7)] {
            let sum = combined_value(Combine::Sum, &json!([a, "csv", "2026-10-01"]), &json!([b, "csv", "2026-10-02"]));
            let again: Value = serde_json::from_str(&sum.to_string()).unwrap();
            assert_eq!(sum, again, "{a} + {b}");
        }
    }

    use super::*;

    fn conn() -> Connection {
        let dir = std::env::temp_dir().join(format!("moth_merge_test_{}_{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moth.sqlite3");
        std::fs::remove_file(&path).ok();
        crate::db::open(&path).unwrap()
    }

    fn session(c: &Connection, appid: &str, start: &str, end: &str, minutes: f64) {
        c.execute("INSERT INTO sessions (appid, start, end, minutes, kind) VALUES (?1, ?2, ?3, ?4, 'auto')", params![appid, start, end, minutes]).unwrap();
    }

    fn seed(c: &Connection) {
        for (id, name) in [("local:a", "A"), ("local:a--1", "A")] {
            c.execute("INSERT INTO local_games (appid, name) VALUES (?1, ?2)", params![id, name]).unwrap();
        }
        session(c, "local:a", "2026-08-26T10:00:00.000100+00:00", "2026-08-26T11:00:00+00:00", 60.0);
        session(c, "local:a--1", "2026-08-26T10:00:00.000900+00:00", "2026-08-26T11:00:00+00:00", 60.0);
        session(c, "local:a--1", "2026-08-27T10:00:00+00:00", "2026-08-27T10:30:00+00:00", 30.0);
        session(c, "local:b", "2026-08-26T10:30:00+00:00", "2026-08-26T10:45:00+00:00", 15.0);
        c.execute("INSERT INTO exe_paths (appid, path) VALUES ('local:a--1', '/x/run.sh')", []).unwrap();
        c.execute("INSERT INTO hltb_times (appid, main_hours) VALUES ('local:a--1', 9.0)", []).unwrap();
        c.execute("INSERT INTO prefs_endless (uuid, appid) SELECT uuid, 'local:a--1' FROM profiles LIMIT 1", []).ok();
    }

    #[test]
    fn a_kept_apart_pair_survives_the_union_of_a_game_merge() {
        let c = conn();
        for (start, minutes) in [("2026-08-26T10:00:00+00:00", 60.0), ("2026-08-26T10:10:00+00:00", 40.0)] {
            repo::append_session(&c, &repo::NewSession { appid: "730", start, end: start, minutes, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: None }).unwrap();
        }
        let ids: Vec<String> = c.prepare("SELECT event_id FROM sessions ORDER BY start").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(kept_apart(&c, "730").unwrap().len(), 0);
        repo::dismiss_inbox_item(&c, &repo::current_user(&c).unwrap(), &moth_core::events::twins::pair_key(&ids[0], &ids[1]), "2026-10-22T10:00:00+00:00").unwrap();
        assert_eq!(kept_apart(&c, "730").unwrap().len(), 2);
        let outcome = union_game(&c, "730").unwrap();
        assert_eq!(outcome.sessions_deleted, 0);
        assert_eq!(sessions_of(&c, "730").unwrap().len(), 2);
    }

    #[test]
    fn every_table_with_an_appid_column_has_a_merge_rule() {
        let c = conn();
        let tables = tables_with_appid(&c).unwrap();
        let missing: Vec<&String> = tables.iter().filter(|t| !RULES.iter().any(|(r, _)| *r == t.as_str())).collect();
        assert!(missing.is_empty(), "no merge rule for: {missing:?}");
        let stale: Vec<&str> = RULES.iter().map(|(t, _)| *t).filter(|t| !tables.iter().any(|x| x == t)).collect();
        assert!(stale.is_empty(), "rule for a table without an appid column: {stale:?}");
    }

    #[test]
    fn a_link_arriving_folds_the_local_rows_questions_rules_and_block_and_repeating_it_changes_nothing() {
        let c = conn();
        seed(&c);
        c.execute("INSERT INTO choice_questions (id, kind, question, context, raised_at) VALUES ('proton_keep:local:a--1', 'proton_keep', '{}', '{\"appid\":\"local:a--1\"}', 'x')", []).unwrap();
        crate::choice_rules::remember(&c, moth_core::choices::ChoiceKind::SeveralRunning, "game:local:a--1", "x").unwrap();
        crate::live::with_state(&c, |s| s.exit_blocked.push(("local:a--1".into(), 1))).unwrap();
        for _ in 0..2 {
            fold_local(&c, "local:a--1", "local:a").unwrap();
            assert_eq!(repo::load_exe_paths(&c).unwrap().get("local:a").map(String::as_str), Some("/x/run.sh"));
            assert!(!repo::load_exe_paths(&c).unwrap().contains_key("local:a--1"));
            assert!(choice_questions_left(&c).is_empty());
            let rules = crate::choice_rules::list(&c).unwrap();
            assert_eq!(rules.len(), 1);
            assert!(rules[0].scope.ends_with("game:local:a"), "{}", rules[0].scope);
            assert_eq!(crate::live::read_state(&c).unwrap().exit_blocked, vec![("local:a".to_string(), 1)]);
            assert_eq!(sessions_of(&c, "local:a--1").unwrap().len(), 2);
        }
    }

    #[test]
    fn a_link_arriving_moves_rule_choices_that_name_the_alias_and_withdraws_questions_that_name_it_only_in_their_offers() {
        let c = conn();
        c.execute("INSERT INTO choice_questions (id, kind, question, context, raised_at) VALUES ('placed:1', 'placed_vs_recorded', '{\"offers\":[{\"scope\":\"game:local:a--1\"}]}', '{}', 'x')", []).unwrap();
        c.execute("INSERT INTO choice_questions (id, kind, question, context, raised_at) VALUES ('placed:2', 'placed_vs_recorded', '{\"offers\":[{\"scope\":\"game:local:a\"}]}', '{}', 'x')", []).unwrap();
        crate::choice_rules::remember(&c, moth_core::choices::ChoiceKind::SeveralRunning, "*", "local:a--1").unwrap();
        fold_local(&c, "local:a--1", "local:a").unwrap();
        assert_eq!(choice_questions_left(&c), vec!["placed:2".to_string()]);
        let rules = crate::choice_rules::list(&c).unwrap();
        assert_eq!(rules[0].choice, "local:a");
    }

    #[test]
    fn a_journal_undo_that_names_the_merged_alias_is_re_keyed_to_the_main_game() {
        let c = conn();
        let payload = serde_json::json!({"local_table": "exe_paths", "appid": "gog:1", "row": {"path": "x"}});
        crate::choice_questions::journal(&c, moth_core::choices::ChoiceKind::SyncConflict, "t", Some(&payload), chrono::Utc::now()).unwrap();
        let rule = serde_json::json!({"table": "choice_rules", "parts": ["k", "game:gog:1"], "before": "v"});
        crate::choice_questions::journal(&c, moth_core::choices::ChoiceKind::SyncConflict, "r", Some(&rule), chrono::Utc::now()).unwrap();
        let ident = serde_json::json!({"identity": {"appid": "gog:1", "canonical": "1"}});
        crate::choice_questions::journal(&c, moth_core::choices::ChoiceKind::SyncConflict, "i", Some(&ident), chrono::Utc::now()).unwrap();
        rekey_journal_undo(&c, "gog:1", "1").unwrap();
        let undo: Vec<String> = c.prepare("SELECT undo FROM auto_choices ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&undo[0]).unwrap()["appid"], "1");
        assert_eq!(serde_json::from_str::<Value>(&undo[2]).unwrap(), ident, "a link payload keeps its own ids");
        assert_eq!(serde_json::from_str::<Value>(&undo[1]).unwrap()["parts"], serde_json::json!(["k", "game:1"]));
    }

    #[test]
    fn when_both_games_have_a_row_the_main_game_wins_and_the_dropped_one_is_journalled_and_undone() {
        let c = conn();
        c.execute("INSERT INTO exe_paths (appid, path) VALUES ('local:a--1', '/old/run.sh')", []).unwrap();
        c.execute("INSERT INTO exe_paths (appid, path) VALUES ('local:a', '/main/run.sh')", []).unwrap();
        crate::choice_rules::remember(&c, moth_core::choices::ChoiceKind::SeveralRunning, "game:local:a--1", "x").unwrap();
        crate::choice_rules::remember(&c, moth_core::choices::ChoiceKind::SeveralRunning, "game:local:a", "y").unwrap();
        fold_local(&c, "local:a--1", "local:a").unwrap();
        assert_eq!(repo::load_exe_paths(&c).unwrap().get("local:a").map(String::as_str), Some("/main/run.sh"));
        let journal: Vec<(i64, String)> = c.prepare("SELECT id, text FROM auto_choices").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(journal.len(), 2, "{journal:?}");
        assert!(journal.iter().any(|(_, t)| t.contains("/old/run.sh") && t.contains("/main/run.sh")));
        for (id, _) in &journal {
            let (kind, payload) = crate::choice_questions::take_undo(&c, *id).unwrap();
            crate::choice_apply::undo(&c, kind, &payload).unwrap();
        }
        assert_eq!(repo::load_exe_paths(&c).unwrap().get("local:a").map(String::as_str), Some("/old/run.sh"));
    }

    #[test]
    fn a_clash_between_another_devices_rules_is_told_but_cannot_be_undone_from_here() {
        use moth_core::choices::ChoiceKind;
        let c = conn();
        let kind = ChoiceKind::SeveralRunning.key();
        for (scope, value) in [("device:other-pc|game:local:a--1", "x"), ("device:other-pc|game:local:a", "y")] {
            crate::set_events::put(&c, "", "choice_rules", &[kind, scope], Some(serde_json::Value::from(value))).unwrap();
        }
        fold_local(&c, "local:a--1", "local:a").unwrap();
        let undo: Vec<Option<String>> = c.prepare("SELECT undo FROM auto_choices").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(undo, vec![None], "the note stays, with nothing that would write the other device's rule");
        let own = crate::session_events::device_id(&c).unwrap();
        let scope = format!("device:{}|game:local:a", own.as_str());
        crate::set_events::put(&c, "", "choice_rules", &[kind, scope.as_str()], Some(serde_json::Value::from("mine"))).unwrap();
        crate::set_events::put(&c, "", "choice_rules", &[kind, format!("device:{}|game:local:b--1", own.as_str()).as_str()], Some(serde_json::Value::from("other"))).unwrap();
        crate::set_events::put(&c, "", "choice_rules", &[kind, format!("device:{}|game:local:b", own.as_str()).as_str()], Some(serde_json::Value::from("kept"))).unwrap();
        fold_local(&c, "local:b--1", "local:b").unwrap();
        let withs: i64 = c.query_row("SELECT count(*) FROM auto_choices WHERE undo IS NOT NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(withs, 1, "this device's own clash keeps its Undo");
    }

    fn choice_questions_left(c: &Connection) -> Vec<String> {
        c.prepare("SELECT id FROM choice_questions").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    #[test]
    fn merges_rows_across_tables_and_unions_sessions() {
        let c = conn();
        seed(&c);
        for (id, appid) in [("proton_keep:local:a--1", "local:a--1"), ("proton_keep:local:b", "local:b")] {
            c.execute("INSERT INTO choice_questions (id, kind, question, context, raised_at) VALUES (?1, 'proton_keep', '{}', ?2, 'x')", rusqlite::params![id, format!("{{\"appid\":\"{appid}\"}}")]).unwrap();
        }
        let r = merge_games(&c, "local:a--1", "local:a").unwrap();
        let left: Vec<String> = c.prepare("SELECT id FROM choice_questions").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(left, vec!["proton_keep:local:b"]);
        assert_eq!((r.canonical_sessions_before, r.canonical_sessions_after), (1, 2));
        assert!((r.canonical_minutes_after - 90.0).abs() < 0.01);
        assert_eq!(r.union.sessions_deleted, 1);
        assert!(rows_for(&c, "local:a--1").unwrap().is_empty());
        assert_eq!(rows_for(&c, "local:a").unwrap().get("hltb_times"), Some(&1));
        assert_eq!(r.exe_note.as_deref(), Some("/x/run.sh -> local:a"));
        assert_eq!(repo::load_exe_paths(&c).unwrap().get("local:a").map(String::as_str), Some("/x/run.sh"));
        assert_eq!(repo::load_identities(&c).unwrap().get("local:a--1").map(String::as_str), Some("local:a"));
        assert!(!repo::load_local_games(&c).unwrap().contains_key("local:a--1"));
        assert_eq!(sessions_of(&c, "local:b").unwrap().len(), 1);
    }

    #[test]
    fn primary_key_conflict_keeps_the_canonical_row() {
        let c = conn();
        seed(&c);
        c.execute("INSERT INTO hltb_times (appid, main_hours) VALUES ('local:a', 5.0)", []).unwrap();
        c.execute("INSERT INTO exe_paths (appid, path) VALUES ('local:a', '/x/game.exe')", []).unwrap();
        let r = merge_games(&c, "local:a--1", "local:a").unwrap();
        let hours: f64 = c.query_row("SELECT main_hours FROM hltb_times WHERE appid = 'local:a'", [], |r| r.get(0)).unwrap();
        assert_eq!(hours, 5.0);
        assert_eq!(repo::load_exe_paths(&c).unwrap().get("local:a").map(String::as_str), Some("/x/game.exe"));
        assert!(r.exe_note.unwrap().contains("dropped"));
        assert!(r.moved.iter().any(|m| m.table == "hltb_times" && m.dropped == 1 && m.moved == 0));
    }

    fn mem() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn edit_prefs(c: &Connection, change: impl FnOnce(&mut crate::prefs::Prefs)) {
        let uuid = repo::current_user(c).unwrap();
        let mut prefs = repo::load_prefs(c, &uuid).unwrap();
        change(&mut prefs);
        repo::save_prefs(c, &uuid, &prefs).unwrap();
    }

    #[test]
    fn a_merge_writes_its_synced_rows_to_the_log_and_a_second_device_follows() {
        let (a, b) = (mem(), mem());
        let dir = std::env::temp_dir().join(format!("moth-merge-log-{}-{}", std::process::id(), uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let key = moth_core::events::chunk::SyncKey::from_bytes([7; 32]);
        edit_prefs(&a, |p| {
            p.selected = vec!["10".into(), "30".into()];
            p.hour_fixes.extend([("10".into(), 2.0), ("20".into(), 3.0)]);
            p.completed.extend([("10".into(), "2026-03-01".into()), ("20".into(), "2026-02-01".into())]);
            p.hidden = vec!["10".into()];
            p.shelves = vec!["S".into()];
            p.tags.insert("10".into(), vec!["S".into()]);
            p.plan_reminders.insert("2026-11-01".into(), "10".into());
            p.plan_due.extend([("10".into(), "2026-12-01".into()), ("20".into(), "2026-12-09".into())]);
            p.wishlist = vec!["10".into(), "20".into()];
            p.recon_ignored.insert("10:steam".into(), 5);
        });
        crate::device_sync::sync_folder(&a, &dir, &key).unwrap();
        crate::device_sync::sync_folder(&b, &dir, &key).unwrap();
        assert_eq!(repo::load_prefs(&b, &repo::current_user(&b).unwrap()).unwrap().hour_fixes.get("10"), Some(&2.0));

        let r = merge_games(&a, "10", "20").unwrap();
        let moved = |t: &str| r.moved.iter().find(|m| m.table == t).map(|m| (m.moved, m.combined, m.dropped));
        assert_eq!(moved("prefs_hour_fixes"), Some((0, 1, 0)));
        assert_eq!(moved("prefs_completed"), Some((0, 1, 0)));
        assert_eq!(moved("plan_due"), Some((0, 0, 1)));
        assert_eq!(moved("prefs_wishlist"), Some((0, 0, 1)));
        assert_eq!(moved("prefs_queue"), Some((1, 0, 0)));
        assert_eq!(moved("plan_reminders"), Some((1, 0, 0)));
        assert_eq!(moved("shelf_games"), Some((1, 0, 0)));
        assert_eq!(moved("recon_ignored"), Some((1, 0, 0)));

        let ua = repo::current_user(&a).unwrap();
        let after = repo::load_prefs(&a, &ua).unwrap();
        assert_eq!(after.selected, ["20", "30"]);
        assert_eq!(after.hour_fixes.get("20"), Some(&5.0));
        assert_eq!(after.completed, std::collections::HashMap::from([("20".to_string(), "2026-02-01".to_string())]));
        assert_eq!(after.hidden, ["20"]);
        assert_eq!(after.tags.get("20"), Some(&vec!["S".to_string()]));
        assert_eq!(after.plan_reminders.get("2026-11-01").map(String::as_str), Some("20"));
        assert_eq!(after.plan_due.get("20").map(String::as_str), Some("2026-12-09"));
        assert_eq!(after.wishlist, ["20"]);
        assert_eq!(after.recon_ignored.get("20:steam"), Some(&5));

        for (area, keys) in crate::set_events::drift(&a).unwrap() {
            assert!(keys.is_empty(), "{area} left for the catch-up: {keys:?}");
        }

        crate::device_sync::sync_folder(&a, &dir, &key).unwrap();
        crate::device_sync::sync_folder(&b, &dir, &key).unwrap();
        let got = repo::load_prefs(&b, &repo::current_user(&b).unwrap()).unwrap();
        assert_eq!(got.selected, after.selected);
        assert_eq!(got.hour_fixes, after.hour_fixes);
        assert_eq!(got.completed, after.completed);
        assert_eq!(got.hidden, after.hidden);
        assert_eq!(got.tags, after.tags);
        assert_eq!(got.plan_reminders, after.plan_reminders);
        assert_eq!(got.plan_due, after.plan_due);
        assert_eq!(got.wishlist, after.wishlist);
        assert_eq!(got.recon_ignored, after.recon_ignored);
        assert_eq!(repo::load_identities(&b).unwrap().get("10").map(String::as_str), Some("20"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_merge_re_points_links_through_the_log() {
        let c = mem();
        crate::set_events::put_identity(&c, "10", Some("20")).unwrap();
        merge_games(&c, "20", "50").unwrap();
        let links = repo::load_identities(&c).unwrap();
        assert_eq!(links.get("10").map(String::as_str), Some("50"));
        assert_eq!(links.get("20").map(String::as_str), Some("50"));
        let logged = crate::set_events::recorded_identities(&c).unwrap();
        assert_eq!(logged.get("10").map(String::as_str), Some("50"));
        assert_eq!(logged.get("20").map(String::as_str), Some("50"));
        let drift = crate::set_events::drift(&c).unwrap();
        assert!(drift.iter().all(|(_, keys)| keys.is_empty()), "{drift:?}");
    }

    #[test]
    fn a_second_run_changes_nothing() {
        let c = conn();
        seed(&c);
        merge_all(&c, &[("local:a--1".into(), "local:a".into())], true).unwrap();
        let snapshot = |c: &Connection| c.query_row("SELECT count(*), sum(minutes) FROM sessions", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))).unwrap();
        let first = snapshot(&c);
        let again = merge_all(&c, &[("local:a--1".into(), "local:a".into())], true).unwrap();
        assert_eq!(snapshot(&c), first);
        assert!(again.overlaps.is_empty());
        assert_eq!(again.pairs[0].union, UnionOutcome::default());
        assert!(again.pairs[0].moved.is_empty());
        assert!(!again.pairs[0].identity_recorded);
    }

    #[test]
    fn overlap_mode_merges_within_a_game_but_only_counts_across_games() {
        let c = conn();
        session(&c, "1", "2026-01-01T10:00:00+00:00", "2026-01-01T11:00:00+00:00", 60.0);
        session(&c, "1", "2026-01-01T10:30:00+00:00", "2026-01-01T11:30:00+00:00", 60.0);
        session(&c, "2", "2026-01-01T10:15:00+00:00", "2026-01-01T10:45:00+00:00", 30.0);
        let r = merge_all(&c, &[], true).unwrap();
        assert_eq!(r.overlaps.len(), 1);
        assert_eq!(r.overlaps[0].outcome.sessions_deleted, 1);
        assert!((r.minutes_before - r.minutes_after - 30.0).abs() < 0.01);
        assert_eq!(r.cross_game_overlaps, 1);
        assert_eq!(sessions_of(&c, "2").unwrap().len(), 1);
    }

    #[test]
    fn a_launcher_sync_does_not_recreate_a_merged_alias() {
        let c = conn();
        seed(&c);
        merge_games(&c, "local:a--1", "local:a").unwrap();
        let found = crate::launchers::DiscoveredGame {
            appid: "local:a--1".into(),
            name: "A".into(),
            directory: None,
            executable: Some("/x/other.sh".into()),
            installed_via: Some(moth_core::launch::InstalledVia::Lutris("a--1".into())),
        };
        repo::sync_discovered_games(&c, &[found]).unwrap();
        assert!(!repo::load_local_games(&c).unwrap().contains_key("local:a--1"));
        assert!(!repo::load_exe_paths(&c).unwrap().contains_key("local:a--1"));
        assert!(repo::installed_via(&c, "local:a").unwrap().is_some());
    }

    fn identities(c: &Connection) -> Vec<(String, String)> {
        let mut v: Vec<_> = repo::load_identities(c).unwrap().into_iter().collect();
        v.sort();
        v
    }

    fn row(c: &Connection, sql: &str, appid: &str) -> f64 {
        c.query_row(sql, [appid], |r| r.get(0)).unwrap()
    }

    #[test]
    fn earliest_and_latest_keep_the_date_that_exists_when_the_other_side_is_empty() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE t (appid TEXT NOT NULL, k TEXT NOT NULL, v TEXT, PRIMARY KEY (appid, k))").unwrap();
        for (how, canonical, alias, want) in [
            (Combine::Earliest, None, Some("2026-02-01"), Some("2026-02-01")),
            (Combine::Earliest, Some("2026-05-01"), None, Some("2026-05-01")),
            (Combine::Earliest, Some("2026-05-01"), Some("2026-02-01"), Some("2026-02-01")),
            (Combine::Latest, None, Some("2026-02-01"), Some("2026-02-01")),
            (Combine::Latest, Some("2026-05-01"), None, Some("2026-05-01")),
            (Combine::Latest, Some("2026-05-01"), Some("2026-02-01"), Some("2026-05-01")),
        ] {
            c.execute("DELETE FROM t", []).unwrap();
            c.execute("INSERT INTO t VALUES ('c', 'k', ?1), ('a', 'k', ?2)", params![canonical, alias]).unwrap();
            assert_eq!(combine_into_canonical(&c, "t", "v", how, "c", "a").unwrap(), 1);
            let got: Option<String> = c.query_row("SELECT v FROM t WHERE appid = 'c'", [], |r| r.get(0)).unwrap();
            assert_eq!(got.as_deref(), want, "{how:?} {canonical:?} {alias:?}");
        }
    }

    #[test]
    fn colliding_hours_are_summed_and_the_earliest_finish_is_kept() {
        let c = conn();
        seed(&c);
        let u = repo::current_user(&c).unwrap();
        for (table, a, b) in [("imported_hours", 5.0, 40.0), ("prefs_manual_times", 2.0, 3.5), ("prefs_hour_fixes", 1.0, 1.5)] {
            let extra = if table == "imported_hours" { ", 'steam', '2026-01-01'" } else { "" };
            let cols = if table == "imported_hours" { "uuid, appid, hours, source, imported_at" } else { "uuid, appid, hours" };
            for (id, h) in [("local:a", a), ("local:a--1", b)] {
                c.execute(&format!("INSERT INTO {table} ({cols}) VALUES (?1, ?2, ?3{extra})"), params![u, id, h]).unwrap();
            }
        }
        c.execute("INSERT INTO prefs_completed (uuid, appid, completed_at) VALUES (?1, 'local:a', '2026-05-01'), (?1, 'local:a--1', '2026-02-01')", [&u]).unwrap();
        c.execute("INSERT INTO prefs_dropped (uuid, appid, dropped_at) VALUES (?1, 'local:a--1', '2026-02-01')", [&u]).unwrap();
        c.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('s', 'local:a', 'A', 100), ('s', 'local:a--1', 'A', 20)", []).unwrap();
        let r = merge_games(&c, "local:a--1", "local:a").unwrap();
        assert_eq!(row(&c, "SELECT hours FROM imported_hours WHERE appid = ?1", "local:a"), 45.0);
        assert_eq!(row(&c, "SELECT hours FROM prefs_manual_times WHERE appid = ?1", "local:a"), 5.5);
        assert_eq!(row(&c, "SELECT hours FROM prefs_hour_fixes WHERE appid = ?1", "local:a"), 2.5);
        assert_eq!(row(&c, "SELECT playtime_minutes FROM owned_games WHERE appid = ?1", "local:a"), 120.0);
        let done: String = c.query_row("SELECT completed_at FROM prefs_completed WHERE appid = 'local:a'", [], |r| r.get(0)).unwrap();
        assert_eq!(done, "2026-02-01");
        let dropped: String = c.query_row("SELECT dropped_at FROM prefs_dropped WHERE appid = 'local:a'", [], |r| r.get(0)).unwrap();
        assert_eq!(dropped, "2026-02-01", "a row only the alias had moves over");
        assert!(rows_for(&c, "local:a--1").unwrap().is_empty());
        let m = r.moved.iter().find(|m| m.table == "imported_hours").unwrap();
        assert_eq!((m.combined, m.dropped), (1, 0));
        assert!(r.notes.is_empty());
    }

    #[test]
    fn a_dropped_row_is_reported_in_the_notes() {
        let c = conn();
        seed(&c);
        c.execute("INSERT INTO hltb_times (appid, main_hours) VALUES ('local:a', 5.0)", []).unwrap();
        let r = merge_games(&c, "local:a--1", "local:a").unwrap();
        assert_eq!(r.notes.len(), 1);
        assert!(r.notes[0].contains("hltb_times"));
    }

    #[test]
    fn merging_against_an_existing_link_never_writes_a_self_link() {
        let c = conn();
        c.execute("INSERT INTO game_identity (appid, canonical_id) VALUES ('A', 'B')", []).unwrap();
        let err = merge_games(&c, "B", "A").unwrap_err();
        assert!(err.to_string().contains("already recorded"), "{err}");
        assert_eq!(identities(&c), vec![("A".to_string(), "B".to_string())]);
    }

    #[test]
    fn a_link_that_points_at_itself_stays_and_does_not_block_a_merge() {
        let c = conn();
        c.execute("INSERT INTO game_identity (appid, canonical_id) VALUES ('Q', 'Q')", []).unwrap();
        merge_games(&c, "A", "B").unwrap();
        assert_eq!(identities(&c), vec![("A".to_string(), "B".to_string()), ("Q".to_string(), "Q".to_string())]);
    }

    #[test]
    fn chains_are_flattened_to_the_root() {
        let c = conn();
        c.execute("INSERT INTO game_identity (appid, canonical_id) VALUES ('B', 'C'), ('Z', 'B')", []).unwrap();
        let r = merge_games(&c, "A", "B").unwrap();
        assert_eq!(r.canonical, "C");
        assert_eq!(identities(&c), vec![("A".into(), "C".into()), ("B".into(), "C".into()), ("Z".into(), "C".into())]);
    }

    #[test]
    fn flattening_a_link_keeps_its_stamp_so_a_later_person_link_still_wins() {
        let c = conn();
        set_events::put_identity(&c, "Z", Some("B")).unwrap();
        set_events::put_identity(&c, "B", Some("C")).unwrap();
        let stamp = |c: &Connection| {
            let key = format!("{}Z", moth_core::events::sets::IDENTITY_PREFIX);
            crate::session_events::latest_rows(c, &key).unwrap().into_iter().find(|(k, ..)| *k == key).map(|(_, h, ..)| h).unwrap()
        };
        let before = stamp(&c);
        flatten_identities(&c).unwrap();
        let after = stamp(&c);
        assert_eq!(identities(&c), vec![("B".into(), "C".into()), ("Z".into(), "C".into())]);
        assert_eq!((after.wall_ms, after.counter), (before.wall_ms, before.counter + 1));
    }

    #[test]
    fn a_lost_play_answer_and_remembered_copy_follow_a_merge() {
        use moth_core::choices::{game_scope, ChoiceKind};
        let c = conn();
        c.execute("INSERT INTO lost_play (appid, start, noticed, standing, chosen) VALUES ('A', 's', 'n', 'open', 'acct|A'), ('A', 's2', 'n', 'open', 'acct|Z')", []).unwrap();
        crate::choice_rules::remember(&c, ChoiceKind::LostPlayCopy, &game_scope("A"), "acct|A").unwrap();
        merge_games(&c, "A", "B").unwrap();
        let chosen: Vec<String> = c.prepare("SELECT chosen FROM lost_play ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(chosen, vec!["acct|B".to_string(), "acct|Z".to_string()]);
        let rule = crate::choice_rules::resolve(&c, ChoiceKind::LostPlayCopy, &[game_scope("B")]).unwrap().unwrap();
        assert_eq!(rule.choice, "acct|B");
    }

    #[test]
    fn a_game_that_was_a_target_is_repointed_when_it_becomes_an_alias() {
        let c = conn();
        merge_games(&c, "A", "B").unwrap();
        merge_games(&c, "B", "C").unwrap();
        assert_eq!(identities(&c), vec![("A".into(), "C".into()), ("B".into(), "C".into())]);
    }

    #[test]
    fn a_loop_in_the_stored_links_is_an_error() {
        let c = conn();
        c.execute("INSERT INTO game_identity (appid, canonical_id) VALUES ('X', 'Y'), ('Y', 'X')", []).unwrap();
        assert!(merge_games(&c, "A", "X").is_err());
    }
}
