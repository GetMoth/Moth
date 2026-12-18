use std::collections::HashMap;

use anyhow::Result;
use moth_core::events::derive::{bases_from, ea_accounts, ea_derived, poll_readings, polls_of, psn_derived, switch_accounts, switch_derived, uncovered, xbox_accounts, xbox_derived, Derived, Legacy};
use chrono::{DateTime, NaiveDate, Utc};
use moth_core::events::console::{psn_facts, psn_fold, switch_days, switch_facts};
use moth_core::events::Fact;
use moth_core::nintendo::{DayKey, DayPlay};
use moth_core::psn::Title;
use moth_core::unofficial::Connector;
use rusqlite::{params, Connection, OptionalExtension};

use crate::repo;
use crate::session_events::{self, basis_pairs, device_id, emit, has_events_under, load_console, load_target};
use crate::unofficial_connectors::load_row;

/// The account key PlayStation facts are kept under; one PlayStation account is connected at a time.
pub const PSN_ACCOUNT: &str = "me";
const NO_SWITCH_ACCOUNT: &str = "unknown";

fn target(account: &str) -> String {
    format!("console:{account}")
}

fn emit_all(conn: &Connection, facts: Vec<Fact>, source: &str) -> Result<()> {
    for fact in facts {
        emit(conn, fact, Some(source))?;
    }
    Ok(())
}

/// Stores one PlayStation poll: the poll itself and the titles whose reading changed.
pub fn record_psn(conn: &Connection, titles: &[Title], unreadable: &[String], remove_missing: bool, at: i64) -> Result<()> {
    let state = psn_fold(&load_target(conn, &target(PSN_ACCOUNT))?, PSN_ACCOUNT);
    emit_all(conn, psn_facts(&state, PSN_ACCOUNT, titles, unreadable, remove_missing, at), "playstation")
}

/// Starts the account's history over, for a different account signing in. It sits one second
/// before the poll that follows, so the two are never read as one.
pub fn forget_psn(conn: &Connection, at: i64) -> Result<()> {
    emit(conn, Fact::ConsolePoll { account: PSN_ACCOUNT.into(), at: at - 1, unreadable: vec![], removed: vec![], fresh: true }, Some("playstation"))?;
    Ok(())
}

/// Stores the days that are new or grew since the log last read them.
pub fn record_switch(conn: &Connection, account: &str, days: &[DayPlay], at: i64) -> Result<()> {
    let known = switch_days(&load_target(conn, &target(account))?, account);
    emit_all(conn, switch_facts(&known, account, days, at), "nintendo")
}

pub(crate) fn shared_psn(conn: &Connection) -> Result<(HashMap<String, i64>, HashMap<String, i64>)> {
    if !has_events_under(conn, "console:")? {
        return table_psn(conn);
    }
    let state = psn_fold(&load_console(conn)?, PSN_ACCOUNT);
    Ok((state.previous, state.lower))
}

fn table_psn(conn: &Connection) -> Result<(HashMap<String, i64>, HashMap<String, i64>)> {
    let mut stmt = conn.prepare("SELECT appid, minutes, lower FROM psn_minutes")?;
    let rows: Vec<(String, i64, Option<i64>)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    let previous = rows.iter().map(|(a, m, _)| (a.clone(), *m)).collect();
    let lower = rows.iter().filter_map(|(a, _, l)| l.map(|l| (a.clone(), l))).collect();
    Ok((previous, lower))
}

fn table_switch(conn: &Connection) -> Result<HashMap<DayKey, i64>> {
    let mut stmt = conn.prepare("SELECT device, date, application_id, minutes FROM switch_play")?;
    let rows: Vec<(String, String, String, i64)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows.into_iter().filter_map(|(d, date, a, m)| Some(((d, NaiveDate::parse_from_str(&date, "%Y-%m-%d").ok()?, a), m))).collect())
}

fn connected_at(conn: &Connection, c: Connector, now: DateTime<Utc>) -> (Option<String>, i64) {
    let row = load_row(conn, c).unwrap_or_default();
    let at = row.last_sync.as_deref().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map_or(now.timestamp(), |t| t.timestamp());
    (row.account, at)
}

fn event_count(conn: &Connection, account: &str) -> Result<i64> {
    Ok(conn.query_row("SELECT count(*) FROM event_log WHERE target = ?1", [target(account)], |r| r.get(0))?)
}

fn migrate_psn(conn: &Connection, now: DateTime<Utc>) -> Result<()> {
    let (previous, lower) = table_psn(conn)?;
    if previous.is_empty() || event_count(conn, PSN_ACCOUNT)? > 0 {
        return Ok(());
    }
    let (_, at) = connected_at(conn, Connector::PlayStation, now);
    let name_of = |appid: &str| conn.query_row("SELECT name FROM owned_games WHERE appid = ?1 AND name <> '' LIMIT 1", [appid], |r| r.get::<_, String>(0)).unwrap_or_default();
    let title = |appid: &str, minutes: i64| Title { title_id: appid.strip_prefix("ps:").unwrap_or(appid).to_string(), name: name_of(appid), category: "ps5_native_game".into(), minutes, last_played: None };
    let mut sorted: Vec<(&String, &i64)> = previous.iter().collect();
    sorted.sort();
    let believed: Vec<Title> = sorted.iter().filter(|(_, m)| **m >= 0).map(|(a, m)| title(a, **m)).collect();
    let unknown: Vec<String> = sorted.iter().filter(|(_, m)| **m < 0).map(|(a, _)| (*a).clone()).collect();
    let state = psn_fold(&load_target(conn, &target(PSN_ACCOUNT))?, PSN_ACCOUNT);
    emit_all(conn, psn_facts(&state, PSN_ACCOUNT, &believed, &unknown, false, at), "playstation")?;
    if !lower.is_empty() {
        let mut waiting: Vec<(&String, &i64)> = lower.iter().collect();
        waiting.sort();
        let titles: Vec<Title> = waiting.iter().map(|(a, l)| title(a, **l)).collect();
        let state = psn_fold(&load_target(conn, &target(PSN_ACCOUNT))?, PSN_ACCOUNT);
        emit_all(conn, psn_facts(&state, PSN_ACCOUNT, &titles, &[], false, at + 1), "playstation")?;
    }
    let rebuilt = psn_fold(&load_target(conn, &target(PSN_ACCOUNT))?, PSN_ACCOUNT);
    if rebuilt.previous != previous || rebuilt.lower != lower {
        return Err(crate::needs_repair::mismatch("the PlayStation history did not match its old table after the move to events; nothing was changed"));
    }
    Ok(())
}

fn migrate_switch(conn: &Connection, now: DateTime<Utc>) -> Result<()> {
    let recorded = table_switch(conn)?;
    let (account, at) = connected_at(conn, Connector::Nintendo, now);
    let account = account.unwrap_or_else(|| NO_SWITCH_ACCOUNT.to_string());
    if recorded.is_empty() || event_count(conn, &account)? > 0 {
        return Ok(());
    }
    let mut days: Vec<DayPlay> = recorded
        .iter()
        .map(|((device, date, app), minutes)| {
            let name = conn.query_row("SELECT name FROM owned_games WHERE appid = ?1 AND name <> '' LIMIT 1", [format!("switch:{}", app.to_ascii_lowercase())], |r| r.get::<_, String>(0)).unwrap_or_else(|_| app.clone());
            DayPlay { device: device.clone(), date: *date, application_id: app.clone(), title: name, minutes: *minutes, offset_secs: 0 }
        })
        .collect();
    days.sort_by_key(DayPlay::key);
    emit_all(conn, switch_facts(&HashMap::new(), &account, &days, at), "nintendo")?;
    let rebuilt = switch_days(&load_target(conn, &target(&account))?, &account);
    if rebuilt != recorded {
        return Err(crate::needs_repair::mismatch("the Switch history did not match its old table after the move to events; nothing was changed"));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reconciled {
    pub added: usize,
    pub grown: usize,
    pub merged_away: usize,
}

fn covered(conn: &Connection, legacy: &Legacy) -> bool {
    let n: rusqlite::Result<i64> = match legacy {
        Legacy::Psn { appid, start } => conn.query_row("SELECT count(*) FROM sessions WHERE appid = ?1 AND start = ?2", params![appid, start], |r| r.get(0)),
        Legacy::Switch { device, date, application_id } => conn.query_row("SELECT count(*) FROM switch_play WHERE device = ?1 AND date = ?2 AND application_id = ?3", params![device, date.format("%Y-%m-%d").to_string(), application_id], |r| r.get(0)),
    };
    n.map_or(true, |n| n > 0)
}

fn add(conn: &Connection, d: &Derived) -> Result<()> {
    let written = repo::append_session_based(conn, &repo::NewSession { appid: &d.appid, start: &d.start, end: &d.end, minutes: d.minutes, source: Some(d.source), edited: false, kind: repo::KIND_AUTO, device: Some(d.device) }, Some(&d.basis))?;
    if let Legacy::Switch { device, date, application_id } = &d.legacy {
        conn.execute(
            "INSERT INTO switch_play (device, date, application_id, minutes, start) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(device, date, application_id) DO UPDATE SET minutes = excluded.minutes, start = excluded.start",
            params![device, date.format("%Y-%m-%d").to_string(), application_id, d.minutes as i64, written],
        )?;
    }
    Ok(())
}

/// A Switch day that grew on another device: the session it wrote is made longer, unless the person
/// has taken that session over, in which case only the day's total is noted.
fn grow(conn: &Connection, d: &Derived) -> Result<bool> {
    let Legacy::Switch { device, date, application_id } = &d.legacy else { return Ok(false) };
    let date = date.format("%Y-%m-%d").to_string();
    let row: Option<(i64, Option<String>)> = conn.query_row("SELECT minutes, start FROM switch_play WHERE device = ?1 AND date = ?2 AND application_id = ?3", params![device, date, application_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((minutes, start)) = row else { return Ok(false) };
    if (d.minutes as i64) <= minutes {
        return Ok(false);
    }
    if let Some(start) = start {
        let session: Option<(i64, bool)> = conn.query_row("SELECT id, edited FROM sessions WHERE appid = ?1 AND start = ?2 AND source = 'nintendo'", params![d.appid, start], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        if let Some((id, false)) = session {
            session_events::amend(conn, id, |a| {
                a.end = Some(d.end.clone());
                a.minutes = Some(d.minutes);
            })?;
        }
    }
    conn.execute("UPDATE switch_play SET minutes = ?4 WHERE device = ?1 AND date = ?2 AND application_id = ?3", params![device, date, application_id, d.minutes as i64])?;
    Ok(true)
}

/// Writes the PlayStation baselines the table keeps as the fold of the shared log has them, so a poll
/// another device made moves this device's baseline too.
fn project_psn(conn: &Connection, state: &moth_core::events::console::PsnState) -> Result<()> {
    let (previous, lower) = table_psn(conn)?;
    if previous == state.previous && lower == state.lower {
        return Ok(());
    }
    for (appid, minutes) in &state.previous {
        conn.execute("INSERT INTO psn_minutes (appid, minutes, lower) VALUES (?1, ?2, ?3) ON CONFLICT(appid) DO UPDATE SET minutes = excluded.minutes, lower = excluded.lower", params![appid, minutes, state.lower.get(appid)])?;
    }
    for appid in previous.keys().filter(|a| !state.previous.contains_key(*a)) {
        conn.execute("DELETE FROM psn_minutes WHERE appid = ?1", [appid])?;
    }
    Ok(())
}

/// Brings the sessions and the PlayStation baselines in line with the console readings in the log (Xbox
/// Live accounts, `console:xbox:<xuid>`, and EA accounts, `console:ea:<user id>`, derive by the same
/// fold and keep no table). A
/// reading another device sent that this one never turned into a session becomes one, and polls this
/// device made itself were applied as they happened; a Switch day that grew makes its session longer. Sessions
/// that already stand for a derivation (by basis, or older ones by place), including removed ones, are
/// left alone.
pub fn reconcile(conn: &Connection) -> Result<Reconciled> {
    if !has_events_under(conn, "console:")? {
        return Ok(Reconciled::default());
    }
    let device = device_id(conn)?;
    let log = load_console(conn)?;
    let recorded = bases_from(basis_pairs(conn)?);
    let own = polls_of(&log, PSN_ACCOUNT, &device);
    let mut out = Reconciled::default();
    let state = psn_fold(&log, PSN_ACCOUNT);
    project_psn(conn, &state)?;
    if let Err(e) = crate::choice::cap::settle(conn, &state, PSN_ACCOUNT) {
        log::warn!("PlayStation time left out by the cap was not put to the person: {e:#}");
    }
    let psn: Vec<Derived> = psn_derived(&state, PSN_ACCOUNT).into_iter().filter(|d| d.poll_at.is_none_or(|at| !own.contains(&at))).collect();
    let mut switch: Vec<Derived> = vec![];
    for account in switch_accounts(&log) {
        switch.extend(switch_derived(&log, &account));
    }
    let mut xbox: Vec<Derived> = vec![];
    for account in xbox_accounts(&log) {
        let own = polls_of(&log, &account, &device);
        xbox.extend(xbox_derived(&psn_fold(&log, &account), &account).into_iter().filter(|d| d.poll_at.is_none_or(|at| !own.contains(&at))));
    }
    for account in ea_accounts(&log) {
        let own = polls_of(&log, &account, &device);
        xbox.extend(ea_derived(&psn_fold(&log, &account), &account).into_iter().filter(|d| d.poll_at.is_none_or(|at| !own.contains(&at))));
    }
    for d in uncovered(&psn, &recorded, |l| covered(conn, l)).into_iter().chain(uncovered(&switch, &recorded, |l| covered(conn, l))).chain(uncovered(&xbox, &recorded, |l| covered(conn, l))) {
        add(conn, d)?;
        out.added += 1;
    }
    for d in &switch {
        if grow(conn, d)? {
            out.grown += 1;
        }
    }
    out.merged_away = merge_remote_play(conn)?;
    crate::placement::reduce_placed_or_warn(conn);
    Ok(out)
}

/// Takes the Remote Play minutes of the same game off each unedited PlayStation gain when the person said to (the gain minus the streams across the whole poll period: the previous poll that read the game to when it was last played; a stream that ends after that poll counts in full); a gain with nothing left is removed.
/// Without a saved answer it asks and changes nothing. A gain with no stream in its period is never touched. It works from the gain the log reports, so running it again, or on another device, lands on the same minutes.
/// Answers how many sessions it removed.
pub fn merge_remote_play(conn: &Connection) -> Result<usize> {
    merge_remote_play_with(conn, None)
}

pub fn merge_remote_play_forced(conn: &Connection, key: &str) -> Result<usize> {
    merge_remote_play_with(conn, Some(key))
}

fn merge_remote_play_with(conn: &Connection, forced: Option<&str>) -> Result<usize> {
    if !has_events_under(conn, "console:")? {
        return Ok(0);
    }
    let log = load_console(conn)?;
    let state = psn_fold(&log, PSN_ACCOUNT);
    let polls = poll_readings(&log, PSN_ACCOUNT);
    let recorded = bases_from(basis_pairs(conn)?);
    let mut removed = 0;
    let mut asked = Vec::new();
    for (d, (at, gain)) in psn_derived(&state, PSN_ACCOUNT).iter().zip(&state.gains) {
        let Some(event) = recorded.get(&d.basis) else { continue };
        let row: Option<(i64, Option<f64>, bool)> = conn
            .query_row("SELECT id, minutes, edited FROM sessions WHERE event_id = ?1 AND source = 'playstation'", [session_events::id_text(event)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let Some((id, minutes, false)) = row else { continue };
        let from = polls.iter().rev().find(|(p, unreadable)| *p < *at && !unreadable.contains(&d.appid)).and_then(|(p, _)| DateTime::from_timestamp(*p, 0)).map_or(gain.start, |p| p.min(gain.start));
        let streamed: f64 = repo::source_overlaps(conn, &d.appid, "remote_play", &from.to_rfc3339(), &d.end)?.iter().map(|o| o.1).sum();
        if streamed < 0.05 {
            continue;
        }
        let key = crate::choice::stream::key(&d.basis, streamed);
        let by_rule = forced != Some(key.as_str());
        if by_rule {
            match crate::choice::stream::verdict(conn, &d.appid, &key)? {
                crate::choice::stream::Verdict::Keep => continue,
                crate::choice::stream::Verdict::Ask => {
                    crate::choice::stream::ask(conn, &d.appid, &key, streamed)?;
                    asked.push(key);
                    continue;
                }
                crate::choice::stream::Verdict::Deduct => {}
            }
        }
        let left = crate::numeric::round((d.minutes - streamed).max(0.0), 1);
        if left < 0.05 {
            session_events::remove(conn, id)?;
            removed += 1;
        } else if (minutes.unwrap_or(0.0) - left).abs() >= 0.05 {
            session_events::amend(conn, id, |a| a.minutes = Some(left))?;
        } else {
            continue;
        }
        if by_rule {
            crate::choice::stream::journal_deducted(conn, &d.appid, streamed)?;
        }
    }
    crate::choice::stream::settle(conn, &asked)?;
    Ok(removed)
}

/// Runs on every open. Gives a connector's stored baselines their first snapshots, so the log can
/// carry on from what the old tables hold, and checks the log reproduces those tables.
pub fn migrate(conn: &Connection) -> Result<()> {
    let now = Utc::now();
    crate::db::write(conn, |tx| {
        migrate_psn(tx, now)?;
        migrate_switch(tx, now)?;
        reconcile(tx).map(|_| ())
    })
}
