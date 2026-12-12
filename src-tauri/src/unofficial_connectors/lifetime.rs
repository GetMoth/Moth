use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use moth_core::psn;
use moth_core::unofficial::Connector;
use rusqlite::{params, Connection};

use super::bucket;
use crate::console_events;
use crate::repo;

/// One read of a store that reports lifetime minutes per game (PlayStation, Xbox Live, EA app): what
/// the lifetime-minutes rule (`psn::plan`) needs, the games to keep in the bucket and how to record the
/// poll on the console log.
pub(crate) struct LifetimeRead<'a> {
    pub connector: Connector,
    pub account: &'a str,
    /// The account this connector held before, when the read is for another one: its bucket is emptied.
    pub replaced: Option<&'a str>,
    pub source: &'static str,
    pub previous: &'a HashMap<String, i64>,
    pub lower: &'a HashMap<String, i64>,
    pub lifetime: &'a [psn::Title],
    pub unreadable: &'a [String],
    /// The games to write to the bucket, by appid, with their names.
    pub games: Vec<(String, &'a str)>,
    /// Every listed game gets a row (minutes from this read or the last baseline, else kept); otherwise
    /// only games with a believable total from this read are written.
    pub keep_listed: bool,
    pub listed: &'a HashSet<String>,
    pub remove_missing: bool,
    pub basis: &'a dyn Fn(&str) -> String,
    pub record: &'a dyn Fn(&Connection) -> anyhow::Result<()>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct LifetimeApplied {
    /// New sessions this read recorded that are still there after the console log was reconciled.
    pub added: u32,
    pub gains: usize,
    pub merged_away: usize,
    pub capped: usize,
    pub lower: usize,
    pub removed: usize,
}

/// The shared pipeline of the lifetime-minutes stores: gains since `since` become sessions, the
/// bucket's games and totals are written, the poll goes on the console log, games missing from a
/// whole list leave the bucket, and the log is reconciled. A session the reconcile took back (merged
/// with Remote Play) is not counted as new.
pub(crate) fn apply_lifetime_store_in(tx: &Connection, read: &LifetimeRead, since: Option<DateTime<Utc>>, now: DateTime<Utc>) -> anyhow::Result<LifetimeApplied> {
    let plan = psn::plan(read.previous, read.lower, read.lifetime, read.unreadable, since, now);
    let mut new_rows = Vec::with_capacity(plan.gains.len());
    for g in &plan.gains {
        let (start, end) = (g.start.to_rfc3339(), g.end.to_rfc3339());
        let basis = (read.basis)(&g.appid);
        new_rows.push(repo::append_session_row(tx, &repo::NewSession { appid: &g.appid, start: &start, end: &end, minutes: g.minutes, source: Some(read.source), edited: false, kind: repo::KIND_AUTO, device: Some(g.device) }, Some(&basis))?);
    }
    if let Some(old) = read.replaced.filter(|old| *old != read.account) {
        let ob = bucket(read.connector, old);
        let before = repo::owned_appids(tx, &ob)?;
        tx.execute("DELETE FROM owned_games WHERE store_account = ?1", [&ob])?;
        repo::mirror_shared_games(tx, &ob, &before)?;
    }
    let b = bucket(read.connector, read.account);
    let before = repo::owned_appids(tx, &b)?;
    let stored: HashMap<&str, i64> = plan.stored.iter().filter(|s| s.minutes >= 0).map(|s| (s.appid.as_str(), s.minutes)).collect();
    for (appid, name) in &read.games {
        let from_read = stored.get(appid.as_str()).copied();
        let known = if read.keep_listed { from_read.or_else(|| read.previous.get(appid).copied().filter(|m| *m >= 0)) } else { from_read };
        if known.is_none() && !read.keep_listed {
            continue;
        }
        tx.execute(
            "INSERT INTO owned_games (store_account, appid, name, playtime_minutes, installed) VALUES (?1, ?2, ?3, ?4, NULL)
             ON CONFLICT(store_account, appid) DO UPDATE SET name = excluded.name, playtime_minutes = CASE WHEN ?5 THEN excluded.playtime_minutes ELSE owned_games.playtime_minutes END",
            params![b, appid, name, known.unwrap_or(0), known.is_some()],
        )?;
    }
    (read.record)(tx)?;
    let mut removed = 0;
    if read.remove_missing {
        for a in repo::owned_appids(tx, &b)?.iter().filter(|a| !read.listed.contains(*a)) {
            tx.execute("DELETE FROM owned_games WHERE store_account = ?1 AND appid = ?2", params![b, a])?;
            removed += 1;
        }
    }
    let merged_away = console_events::reconcile(tx)?.merged_away;
    let mut kept = 0u32;
    {
        let mut still = tx.prepare_cached("SELECT EXISTS(SELECT 1 FROM sessions WHERE id = ?1)")?;
        for id in &new_rows {
            if still.query_row([id], |r| r.get::<_, bool>(0))? {
                kept += 1;
            }
        }
    }
    repo::mirror_shared_games(tx, &b, &before)?;
    Ok(LifetimeApplied { added: kept, gains: plan.gains.len(), merged_away, capped: plan.capped, lower: plan.lower, removed })
}
