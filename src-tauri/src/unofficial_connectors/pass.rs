use std::path::Path;

use chrono::{DateTime, Utc};
use moth_core::unofficial::{self, Connector};
use rusqlite::Connection;

use super::{load_row, parse_time, running, save_row, switch_on, Claim, Ctx, Failure, Net, Row, APP_VERSION, CHANGED_AFTER, SYNC_EVERY_HOURS};
use crate::commands::AppState;
use crate::repo;
use crate::wiping::Wiping;

/// Notes a sync's outcome on the row; a changed service marks it broken for this app version.
pub(super) fn record(conn: &Connection, c: Connector, outcome: Result<u32, Failure>) {
    record_at(conn, c, outcome, Utc::now());
}

pub(super) fn record_at(conn: &Connection, c: Connector, outcome: Result<u32, Failure>, now: chrono::DateTime<Utc>) {
    let Ok(mut row) = load_row(conn, c) else { return };
    if !row.connected {
        return;
    }
    let lang = repo::language(conn);
    let failed = |row: &mut Row| {
        row.fail_count = row.fail_count.saturating_add(1);
        row.last_fail = Some(now.to_rfc3339());
    };
    row.sign_in_expired = matches!(outcome, Err(Failure::SignIn(_)));
    match outcome {
        Ok(_) => {
            row.changed_count = 0;
            row.last_sync = Some(now.to_rfc3339());
            row.last_error = None;
            row.broken_in = None;
            row.fail_count = 0;
            row.last_fail = None;
            row.retry_at = None;
        }
        Err(Failure::Changed(why)) => {
            log::warn!("{} connector stopped working: {why}", c.id());
            row.broken_in = Some(APP_VERSION.into());
            row.last_error = None;
        }
        Err(Failure::Wiping | Failure::Busy(_)) => return,
        Err(Failure::Gone(why)) => {
            failed(&mut row);
            row.changed_count = row.changed_count.saturating_add(1);
            if row.changed_count >= CHANGED_AFTER {
                log::warn!("{} connector stopped working: {why}, {} times in a row", c.id(), row.changed_count);
                row.broken_in = Some(APP_VERSION.into());
                row.last_error = None;
            } else {
                row.last_error = Some(Failure::Unreachable.sentence(lang, c));
            }
        }
        Err(f @ Failure::SignIn(_)) => {
            log::warn!("sign-in refused connector={} fail_count={}", c.id(), row.fail_count.saturating_add(1));
            failed(&mut row);
            row.last_error = Some(f.sentence(lang, c));
        }
        Err(Failure::Unreachable) => {
            failed(&mut row);
            row.last_error = Some(Failure::Unreachable.sentence(lang, c));
        }
        Err(f @ Failure::Limited(secs)) => {
            log::warn!("{} connector rate limited, left alone for {secs}s", c.id());
            failed(&mut row);
            row.retry_at = Some((now + chrono::Duration::seconds(secs as i64)).to_rfc3339());
            row.last_error = Some(f.sentence(lang, c));
        }
        Err(f @ Failure::Waiting(_)) => row.last_error = Some(f.sentence(lang, c)),
        Err(Failure::Local(why)) => {
            log::warn!("{} connector couldn't save: {why}", c.id());
            failed(&mut row);
            row.last_error = Some(unofficial::couldnt_save(lang, c));
        }
    }
    let _ = save_row(conn, c, &row);
}

#[cfg(test)]
pub(super) fn sync_one(conn: &mut Connection, data_dir: &Path, c: Connector, ctx: &Ctx) -> Result<u32, Failure> {
    sync_pass(conn, data_dir, c, ctx, false)
}

/// `sync_one`, with the outcome noted on the row before `running` is released, so a Disconnect that
/// was waiting cannot be undone by this sync's row save.
pub(super) fn sync_one_recorded(conn: &mut Connection, data_dir: &Path, c: Connector, ctx: &Ctx) -> Result<u32, Failure> {
    sync_pass(conn, data_dir, c, ctx, true)
}

fn sync_pass(conn: &mut Connection, data_dir: &Path, c: Connector, ctx: &Ctx, record: bool) -> Result<u32, Failure> {
    let _claim = Claim::take(data_dir, c).ok_or(Failure::Busy(c))?;
    let _one_at_a_time = running(c);
    let _op = crate::diag::op("fetch");
    let started = std::time::Instant::now();
    log::info!("connector pass start connector={}", c.id());
    let outcome = crate::connectors::of(c).sync(conn, data_dir, ctx);
    let ms = started.elapsed().as_millis();
    match &outcome {
        Ok(0) => log::warn!("connector pass end connector={} ms={ms} items=0", c.id()),
        Ok(n) => log::info!("connector pass end connector={} ms={ms} items={n}", c.id()),
        Err(f) => log::warn!("connector pass failed connector={} ms={ms} kind={}", c.id(), failure_kind(f)),
    }
    if record {
        record_at(conn, c, outcome.clone(), ctx.now);
    }
    outcome
}

fn failure_kind(f: &Failure) -> &'static str {
    match f {
        Failure::SignIn(_) => "sign_in",
        Failure::Gone(_) => "gone",
        Failure::Changed(_) => "changed",
        Failure::Unreachable => "unreachable",
        Failure::Local(_) => "local",
        Failure::Waiting(_) => "waiting",
        Failure::Wiping => "wiping",
        Failure::Busy(_) => "busy",
        Failure::Limited(_) => "rate_limited",
    }
}

/// Every connected connector whose last sync is old, while the switch and auto sync are on and no
/// Delete all is running; called by the routines thread. Answers whether one of them synced.
pub fn maybe_sync_all(state: &AppState, wiping: &Wiping) -> bool {
    let Ok(mut conn) = state.open() else { return false };
    sync_due(&mut conn, &state.data_dir, &Ctx { net: &Net::live(), wiping, now: Utc::now() }).iter().any(|(_, outcome)| outcome.is_ok())
}

/// The phone's background job (G6), with no Moth window: the same pass as the routines thread, with the
/// phone's rule for when a check is due. Answers each connector tried and how it went, for the log.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn phone_pass(conn: &mut Connection, data_dir: &Path, now: DateTime<Utc>) -> Vec<(&'static str, &'static str)> {
    let wiping = Wiping::default();
    sync_due(conn, data_dir, &Ctx { net: &Net::live(), wiping: &wiping, now }).into_iter().map(|(c, outcome)| (c.id(), outcome.as_ref().map_or_else(failure_kind, |_| "ok"))).collect()
}

/// Whether the phone's background job has console work at all: the switch and auto sync on, and a
/// connector connected and not turned off. The job is not kept running for the consoles otherwise.
pub fn background_wanted(conn: &Connection) -> bool {
    switch_on(conn) && crate::routines::auto_sync_on(conn) && Connector::all().any(|c| load_row(conn, c).is_ok_and(|r| r.connected) && !repo::connector_off(conn, c.id()))
}

const ON_PHONE: bool = cfg!(target_os = "android");

pub(super) fn sync_due(conn: &mut Connection, data_dir: &Path, ctx: &Ctx) -> Vec<(Connector, Result<u32, Failure>)> {
    let mut tried = vec![];
    if ctx.wiping.active() || !switch_on(conn) || !crate::routines::auto_sync_on(conn) {
        return tried;
    }
    for c in Connector::all() {
        let Ok(row) = load_row(conn, c) else { continue };
        if repo::connector_off(conn, c.id()) {
            continue;
        }
        let due = if ON_PHONE { phone_due(conn, c, &row, ctx.now) } else { row.last_sync.as_deref().and_then(|at| crate::sync_state::seconds_since(at, ctx.now)).is_none_or(|s| s >= SYNC_EVERY_HOURS * 3600) };
        let since_fail = row.last_fail.as_deref().and_then(|at| crate::sync_state::seconds_since(at, ctx.now));
        let limited = row.retry_at.as_deref().and_then(parse_time).is_some_and(|at| at > ctx.now);
        if row.connected && due && !limited && unofficial::may_sync(row.broken_in.as_deref(), APP_VERSION) && unofficial::may_retry(row.fail_count, since_fail) {
            tried.push((c, sync_one_recorded(conn, data_dir, c, ctx)));
        }
    }
    tried
}

/// The phone's rule (G6, `moth_core::phone_consoles`): due by the normal interval, and no computer that
/// is on evidently checks this console.
pub(super) fn phone_due(conn: &Connection, c: Connector, row: &Row, now: DateTime<Utc>) -> bool {
    let check = moth_core::phone_consoles::PhoneCheck {
        own_check_secs: row.last_sync.as_deref().and_then(|at| crate::sync_state::seconds_since(at, now)),
        computer_seen_secs: computer_seen_secs(conn, now),
        others_wrote_secs: others_wrote_secs(conn, c, now),
    };
    moth_core::phone_consoles::phone_checks(&check, SYNC_EVERY_HOURS * 3600)
}

/// Seconds since the freshest paired computer (desktop or Deck) last synced with this device.
pub(super) fn computer_seen_secs(conn: &Connection, now: DateTime<Utc>) -> Option<i64> {
    let roster = crate::sync_peers::roster(conn, now.timestamp()).ok()?;
    roster.peers.iter().filter(|p| p.kind != moth_core::sync_status::Kind::Android).filter_map(|p| p.last_seen_secs).min()
}

/// Seconds since another device last wrote a console event about this connector's account.
pub(super) fn others_wrote_secs(conn: &Connection, c: Connector, now: DateTime<Utc>) -> Option<i64> {
    let own = crate::sync_peers::own_ids(conn).ok()?;
    let mut stmt = conn.prepare("SELECT device, target, MAX(wall_ms) FROM event_log WHERE target >= 'console:' AND target < 'console;' GROUP BY device, target").ok()?;
    let rows: Vec<(String, String, i64)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).ok()?.filter_map(Result::ok).collect();
    let newest = rows
        .into_iter()
        .filter(|(device, target, _)| !own.contains(moth_core::events::sessions::owner_of(device)) && moth_core::phone_consoles::console_of_target(target) == Some(c))
        .map(|(_, _, wall_ms)| wall_ms)
        .max()?;
    Some(((now.timestamp_millis() - newest) / 1000).max(0))
}
