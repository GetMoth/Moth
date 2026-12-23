//! Store-hours placement: the stored answers, the "Moth ran" marks, and the
//! commands behind the Needs-you questions. The maths is `moth_core::placement`.

use crate::ipc::IpcResult;
use std::collections::{BTreeSet, HashMap};

use anyhow::Result;
use chrono::{DateTime, FixedOffset, Local, NaiveDate, TimeZone};
use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::State;

use moth_core::devices::store_default_device;
use moth_core::domain::Session;
use moth_core::placement::{self, Answer, Context, Decision, Delta, DeltaEntry, Draft, PlacementCheck, PlacementDayInput, PlacementView, StoreHistory, Zone};

use crate::commands::AppState;
use crate::repo::{self, SessionRow};
use crate::undo::{UndoEntry, UndoStore};

const STEAM_LABEL: &str = "Steam";
const CLOUD_LABEL: &str = "GOG and Epic";
pub(crate) const SESSION_SOURCE: &str = "store-hours";

pub fn mark_ran(conn: &Connection, day: &str) -> Result<()> {
    let uuid = repo::current_user(conn)?;
    conn.execute("INSERT OR IGNORE INTO moth_ran_days (uuid, day) VALUES (?1, ?2)", params![uuid, day])?;
    Ok(())
}

pub fn load_ran_days(conn: &Connection) -> Result<BTreeSet<NaiveDate>> {
    let uuid = repo::current_user(conn)?;
    let mut stmt = conn.prepare("SELECT day FROM moth_ran_days WHERE uuid = ?1")?;
    let days = stmt.query_map([uuid], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let parsed: Vec<NaiveDate> = days.iter().filter_map(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()).collect();
    note_unreadable("Moth-ran days", days.len() - parsed.len());
    Ok(parsed.into_iter().collect())
}

/// Counts only: the rows hold the person's play history.
fn note_unreadable(what: &str, count: usize) {
    if count > 0 {
        log::warn!("placement: {count} unreadable {what} left out");
    }
}

/// A removed live session still explains the hours the store counted for it, so they are not asked about again.
pub fn note_removed(conn: &Connection, ended: &moth_core::live::Ended) -> Result<i64> {
    conn.execute(
        "INSERT INTO removed_play (appid, start, end, minutes) VALUES (?1, ?2, ?3, ?4)",
        params![ended.appid, ended.start.to_rfc3339(), ended.end.to_rfc3339(), ended.played_secs / 60.0],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn forget_removed(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM removed_play WHERE id = ?1", [id])?;
    Ok(())
}

pub(crate) fn load_removed<Tz: TimeZone>(conn: &Connection, tz: &Tz) -> Result<Vec<Session>> {
    let mut stmt = conn.prepare("SELECT appid, start, end, minutes FROM removed_play")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, f64>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let total = rows.len();
    let sessions: Vec<Session> = rows
        .into_iter()
        .filter_map(|(appid, start, end, minutes)| {
            let (start, end) = (DateTime::parse_from_rfc3339(&start).ok()?, DateTime::parse_from_rfc3339(&end).ok()?);
            Some(Session { appid, start, end: Some(end), minutes, flagged: false }.in_zone(tz))
        })
        .collect();
    note_unreadable("removed sessions", total - sessions.len());
    Ok(sessions)
}

fn decision_from_row(r: &rusqlite::Row) -> rusqlite::Result<Option<Decision>> {
    let (account, appid, from_at, to_at): (String, String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
    let (store, minutes, status, placement): (String, f64, String, Option<String>) = (r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?);
    let (Ok(from_at), Ok(to_at), Some(answer)) = (from_at.parse(), to_at.parse(), Answer::from_key(&status)) else { return Ok(None) };
    let days = match placement.map(|p| serde_json::from_str(&p)).transpose() {
        Ok(days) => days.unwrap_or_default(),
        Err(_) => {
            note_unreadable("placed-day lists", 1);
            vec![]
        }
    };
    Ok(Some(Decision { delta: Delta { account, store, appid, from_at, to_at, minutes }, answer, days }))
}

pub fn load_decisions(conn: &Connection) -> Result<Vec<Decision>> {
    let mut stmt = conn.prepare("SELECT store_account, appid, from_at, to_at, store, minutes, status, placement FROM store_deltas")?;
    let rows = stmt.query_map([], decision_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    let total = rows.len();
    let decisions: Vec<Decision> = rows.into_iter().flatten().collect();
    note_unreadable("stored answers", total - decisions.len());
    Ok(decisions)
}

fn save_decision(conn: &Connection, d: &Decision) -> Result<()> {
    let days = (d.answer == Answer::Placed).then(|| serde_json::to_string(&d.days)).transpose()?;
    conn.execute(
        "INSERT OR REPLACE INTO store_deltas (store_account, appid, from_at, to_at, store, minutes, status, placement, decided_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![d.delta.account, d.delta.appid, d.delta.from_at.to_string(), d.delta.to_at.to_string(), d.delta.store, d.delta.minutes, d.answer.key(), days, Local::now().to_rfc3339()],
    )?;
    Ok(())
}

/// Undo: the delta goes back to being a question, or to the answer a re-answer replaced.
pub fn restore_decision(conn: &Connection, id: &str, answer: Answer, before: Option<&Decision>) -> Result<()> {
    forget_decision(conn, id, answer)?;
    before.map_or(Ok(()), |d| save_decision(conn, d))
}

fn forget_decision(conn: &Connection, id: &str, answer: Answer) -> Result<()> {
    let mut parts = id.rsplitn(3, '|');
    let (Some(to_at), Some(from_at), Some(rest)) = (parts.next(), parts.next(), parts.next()) else { anyhow::bail!("not a store-hours id: {id}") };
    let (account, appid) = rest.split_once('|').ok_or_else(|| anyhow::anyhow!("not a store-hours id: {id}"))?;
    conn.execute("DELETE FROM store_deltas WHERE store_account = ?1 AND appid = ?2 AND from_at = ?3 AND to_at = ?4 AND status = ?5", params![account, appid, from_at, to_at, answer.key()])?;
    Ok(())
}

/// Everything the maths needs, read once.
/// One store account's snapshot history: Steam's, then each connected key store's.
struct AccountHistory {
    account: String,
    label: &'static str,
    snapshots: Vec<moth_core::domain::Snapshot>,
}

pub struct Loaded {
    histories: Vec<AccountHistory>,
    sessions: Vec<Session>,
    /// Sessions that explain store hours; placed hours are left out so they don't also explain the next interval.
    recorded: Vec<Session>,
    /// The sessions earlier answers created; when they are all gone the answer is void.
    placed: Vec<Session>,
    start_hour: u32,
    decisions: Vec<Decision>,
    ran: BTreeSet<NaiveDate>,
    names: HashMap<String, String>,
    pub(crate) lost: Vec<moth_core::lost_play::Bound>,
    notes: Vec<String>,
    lang: moth_core::i18n::Lang,
}

fn history_accounts(conn: &Connection) -> Result<Vec<(String, &'static str)>> {
    let steam = repo::linked_steam_id(conn)?;
    let mut accounts: Vec<(String, &'static str)> = vec![];
    for bucket in repo::shown_buckets(conn, steam.as_deref())? {
        if steam.as_deref() == Some(bucket.as_str()) {
            accounts.push((bucket, STEAM_LABEL));
        } else if bucket == repo::CLOUD_BUCKET {
            accounts.push((bucket, CLOUD_LABEL));
        } else if let Some(store) = bucket.split(':').next().and_then(moth_core::api_key::key_store) {
            accounts.push((bucket, store.name()));
        }
    }
    Ok(accounts)
}

fn account_histories(conn: &Connection) -> Result<Vec<AccountHistory>> {
    history_accounts(conn)?.into_iter().map(|(account, label)| Ok(AccountHistory { snapshots: repo::load_snapshots(conn, &account)?, account, label })).collect()
}

pub use crate::repo::ReadMoment;

/// When the stores last read each game as a measured listing: the snapshot's day and, when the read carried one, its time.
pub fn last_measured_reads(conn: &Connection) -> Result<HashMap<String, ReadMoment>> {
    let mut last: HashMap<String, ReadMoment> = HashMap::new();
    for (account, _) in history_accounts(conn)? {
        for (appid, seen) in repo::last_measured_listings(conn, &account)? {
            if last.get(&appid).is_none_or(|held| seen > *held) {
                last.insert(appid, seen);
            }
        }
    }
    Ok(last)
}

/// Where a fix-up session ends: at the store's latest read of the copy (the end of that day when the read carried no time), never after `now`, so the span that offered the same hours counts it.
pub(crate) fn store_read_end(conn: &Connection, appid: &str, now: DateTime<Local>) -> DateTime<Local> {
    let read = last_measured_reads(conn).ok().and_then(|mut all| all.remove(appid));
    let end = read.and_then(|(day, at)| match at {
        Some(at) => Some(at.with_timezone(&Local)),
        None => day.and_hms_opt(23, 59, 0).and_then(|t| t.and_local_timezone(Local).earliest()),
    });
    end.map_or(now, |e| e.min(now))
}

impl Loaded {
    pub fn load(conn: &Connection) -> Result<Loaded> {
        Loaded::load_in(conn, &Local)
    }

    /// With the sessions written at `tz`'s offsets, so each is on the person's own day.
    pub fn load_in<Tz: TimeZone>(conn: &Connection, tz: &Tz) -> Result<Loaded> {
        Loaded::load_at(conn, tz, chrono::Utc::now())
    }

    pub(crate) fn load_at<Tz: TimeZone>(conn: &Connection, tz: &Tz, now: DateTime<chrono::Utc>) -> Result<Loaded> {
        let rows = repo::load_sessions(conn)?;
        Loaded::load_rows(conn, &rows, tz, now)
    }

    /// With the session rows the caller already holds, each parsed once.
    pub(crate) fn load_rows<Tz: TimeZone>(conn: &Connection, rows: &[SessionRow], tz: &Tz, now: DateTime<chrono::Utc>) -> Result<Loaded> {
        Ok(Loaded::load_rows_pending(conn, rows, tz, now)?.0)
    }

    /// `load_rows` with the pending deltas it worked out on the way, so a caller that needs both pays for them once.
    pub(crate) fn load_rows_pending<Tz: TimeZone>(conn: &Connection, rows: &[SessionRow], tz: &Tz, now: DateTime<chrono::Utc>) -> Result<(Loaded, Vec<Delta>)> {
        let parsed: Vec<Option<Session>> = rows.iter().map(|r| r.try_domain_in(tz)).collect();
        let domain = |keep: &dyn Fn(&SessionRow) -> bool| -> Vec<Session> { rows.iter().zip(&parsed).filter(|(r, _)| keep(r)).filter_map(|(_, p)| p.clone()).collect() };
        note_unreadable("sessions", parsed.iter().filter(|p| p.is_none()).count());
        let histories = account_histories(conn)?;
        let mut names = HashMap::new();
        for h in &histories {
            names.extend(repo::load_owned_games(conn, &h.account)?.into_iter().map(|(appid, g)| (appid, g.name)));
        }
        let mut loaded = Loaded {
            histories,
            start_hour: placement::habitual_start_hour(&domain(&|r| r.kind != repo::KIND_UNTRACKED)),
            recorded: domain(&|r| r.source.as_deref() != Some(SESSION_SOURCE) && !moth_core::devices::is_phone_play(r.device.as_deref(), r.kind == repo::KIND_UNTRACKED)).into_iter().chain(load_removed(conn, tz)?).collect(),
            placed: domain(&|r| r.source.as_deref() == Some(SESSION_SOURCE)),
            sessions: domain(&|_| true),
            decisions: load_decisions(conn)?,
            ran: load_ran_days(conn)?,
            names,
            lost: vec![],
            notes: crate::lost_play::notes(conn, tz)?,
            lang: repo::language(conn),
        };
        let pending = loaded.pending();
        loaded.lost = crate::lost_play::bind(conn, &pending, tz, now)?;
        Ok((loaded, pending))
    }

    fn histories(&self) -> Vec<StoreHistory<'_>> {
        self.histories.iter().map(|h| StoreHistory { account: &h.account, label: h.label, snapshots: &h.snapshots }).collect()
    }

    pub fn pending(&self) -> Vec<Delta> {
        placement::pending_deltas(&self.histories(), &self.recorded, &self.placed, &self.decisions)
    }

    pub fn entries(&self) -> Vec<DeltaEntry> {
        placement::all_deltas(&self.histories(), &self.recorded, &self.placed, &self.decisions)
    }

    fn with_context<T>(&self, f: impl FnOnce(&Context) -> T) -> T {
        self.with_context_at(&Local, Local::now().fixed_offset(), f)
    }

    pub(crate) fn with_context_at<T>(&self, zone: &dyn Zone, now: DateTime<FixedOffset>, f: impl FnOnce(&Context) -> T) -> T {
        f(&Context { now, sessions: &self.sessions, recorded: &self.recorded, ran_days: &self.ran, start_hour: self.start_hour, zone, lang: self.lang, lost: &self.lost })
    }

    pub fn view(&self) -> PlacementView {
        PlacementView { notes: self.notes.clone(), ..self.with_context(|ctx| placement::view(&self.pending(), &self.names, ctx)) }
    }

    fn find(&self, id: &str) -> Result<Delta, String> {
        self.pending().into_iter().find(|d| d.id() == id).ok_or_else(|| moth_core::i18n::tr(self.lang, "That question was already answered, or the hours changed."))
    }

    fn stored(&self, id: &str, answer: Answer) -> Option<&Decision> {
        self.decisions.iter().find(|d| d.delta.id() == id && d.answer == answer)
    }

    fn game_name(&self, delta: &Delta) -> String {
        self.names.get(&delta.appid).cloned().unwrap_or_else(|| delta.appid.clone())
    }
}

/// Takes back from placed answers the hours recorded play has since explained, so they count once. Run
/// after anything that can bring recorded play in; answers whose sessions the person edited are left alone.
pub fn reduce_placed(conn: &Connection) -> Result<usize> {
    reduce_placed_in(conn, &Local)
}

/// For the writers of recorded play: a failure is logged and never blocks the write that called it.
pub fn reduce_placed_or_warn(conn: &Connection) {
    if let Err(e) = reduce_placed(conn) {
        log::warn!("placed store hours were not reconciled with recorded play: {e:#}");
    }
}

fn reduce_placed_in<Tz: TimeZone>(conn: &Connection, tz: &Tz) -> Result<usize> {
    reduce_placed_with(conn, tz, None)
}

/// Takes one asked-about reduction (by its key) off the placed days, whatever the standing answer is.
pub fn reduce_forced(conn: &Connection, key: &str) -> Result<usize> {
    reduce_placed_with(conn, &Local, Some(key))
}

pub fn reduction_key(reduction: &placement::Reduction) -> String {
    format!("{}#{}", reduction.id, reduction.cuts.iter().map(|c| c.minutes).sum::<u32>())
}

fn reduce_placed_with<Tz: TimeZone>(conn: &Connection, tz: &Tz, forced: Option<&str>) -> Result<usize> {
    if !conn.query_row("SELECT EXISTS (SELECT 1 FROM store_deltas WHERE status = ?1)", [Answer::Placed.key()], |r| r.get::<_, bool>(0))? {
        return Ok(0);
    }
    crate::db::write(conn, |tx| {
        let loaded = Loaded::load_in(tx, tz)?;
        let reductions = placement::reductions(&loaded.histories(), &loaded.recorded, &loaded.placed, &loaded.decisions);
        let rows: Vec<(SessionRow, Session)> = repo::load_sessions(tx)?.into_iter().filter(|r| r.source.as_deref() == Some(SESSION_SOURCE)).filter_map(|r| r.try_domain_in(tz).map(|s| (r, s))).collect();
        let mut done = 0;
        let mut asked = Vec::new();
        for reduction in reductions {
            let Some(before) = loaded.stored(&reduction.id, Answer::Placed) else { continue };
            let key = reduction_key(&reduction);
            let by_rule = forced != Some(key.as_str());
            if by_rule {
                match crate::choice::placed::verdict(tx, &before.delta.appid, &key)? {
                    crate::choice::placed::Verdict::Keep => continue,
                    crate::choice::placed::Verdict::Ask => {
                        crate::choice::placed::ask(tx, &before.delta.appid, &key, reduction.cuts.iter().map(|c| c.minutes).sum())?;
                        asked.push(key);
                        continue;
                    }
                    crate::choice::placed::Verdict::Reduce => {}
                }
            }
            let found: Vec<Option<&(SessionRow, Session)>> = reduction.cuts.iter().map(|cut| rows.iter().find(|(r, s)| r.appid == before.delta.appid && s.start.date_naive() == cut.date && s.start.format("%H:%M").to_string() == cut.start_time)).collect();
            if found.iter().any(|f| f.is_none_or(|(r, _)| r.edited)) {
                continue;
            }
            for (cut, (row, session)) in reduction.cuts.iter().zip(found.into_iter().flatten()) {
                let left = row.minutes.unwrap_or(session.minutes) - f64::from(cut.minutes);
                if left < 0.5 {
                    repo::delete_session_by_id(tx, row.id)?;
                } else {
                    let end = (session.start + chrono::Duration::seconds((left * 60.0).round() as i64)).to_rfc3339();
                    crate::session_events::amend(tx, row.id, |a| {
                        a.end = Some(end);
                        a.minutes = Some(left);
                    })?;
                }
            }
            match &reduction.after {
                Some(after) => save_decision(tx, after)?,
                None => forget_decision(tx, &reduction.id, Answer::Placed)?,
            }
            if by_rule {
                crate::choice::placed::journal_reduced(tx, &before.delta.appid, reduction.cuts.iter().map(|c| c.minutes).sum())?;
            }
            done += 1;
        }
        crate::choice::placed::settle(tx, &asked)?;
        Ok(done)
    })
}

/// Every delta with where it stands; what the Year view's untracked-play slot lists, from the session rows the caller already holds.
pub fn delta_entries_in(conn: &Connection, rows: &[SessionRow]) -> Result<Vec<DeltaEntry>> {
    Ok(Loaded::load_rows(conn, rows, &Local, chrono::Utc::now())?.entries())
}

/// The games Needs-you still asks about, and the minutes answered "Not played" by game.
pub fn pending_and_left_out(conn: &Connection) -> Result<(std::collections::HashSet<String>, HashMap<String, f64>)> {
    let loaded = Loaded::load(conn)?;
    let pending = loaded.pending().into_iter().map(|d| d.appid).collect();
    let left_out = placement::left_out_remaining(&loaded.histories(), &loaded.recorded, &loaded.placed, &loaded.decisions);
    Ok((pending, left_out))
}

/// As `pending_and_left_out`, from the session rows the caller already loaded.
pub fn pending_and_left_out_in(conn: &Connection, rows: &[SessionRow]) -> Result<(std::collections::HashSet<String>, HashMap<String, f64>)> {
    let (loaded, pending) = Loaded::load_rows_pending(conn, rows, &Local, chrono::Utc::now())?;
    let pending = pending.into_iter().map(|d| d.appid).collect();
    let left_out = placement::left_out_remaining(&loaded.histories(), &loaded.recorded, &loaded.placed, &loaded.decisions);
    Ok((pending, left_out))
}

fn err(e: impl ToString) -> String {
    e.to_string()
}

fn insert_drafts(tx: &Connection, delta: &Delta, drafts: &[Draft]) -> Result<Vec<i64>> {
    let device = store_default_device(&delta.store);
    drafts
        .iter()
        .map(|d| {
            let new = repo::NewSession { appid: &delta.appid, start: &d.start.to_rfc3339(), end: &d.end.to_rfc3339(), minutes: d.minutes, source: Some(SESSION_SOURCE), edited: false, kind: repo::KIND_UNTRACKED, device: Some(device) };
            repo::append_session_row(tx, &new, None)
        })
        .collect()
}

fn store_answer(conn: &Connection, loaded: &Loaded, decision: Decision, drafts: &[Draft]) -> Result<UndoEntry> {
    let (id, answer, before) = (decision.delta.id(), decision.answer, loaded.stored(&decision.delta.id(), decision.answer));
    let combined = placement::combine(before, decision, &loaded.placed);
    let dates: Vec<chrono::NaiveDate> = combined.days.iter().filter_map(|d| d.date.parse().ok()).collect();
    let voids: Vec<Decision> = loaded
        .decisions
        .iter()
        .filter(|d| d.answer == Answer::Placed && d.delta.id() != id && d.delta.appid == combined.delta.appid && !placement::is_live(d, &loaded.placed))
        .filter(|d| dates.iter().any(|day| *day >= d.delta.from_at && *day <= d.delta.to_at))
        .cloned()
        .collect();
    let ids = crate::db::write(conn, |tx| {
        for void in &voids {
            forget_decision(tx, &void.delta.id(), void.answer)?;
        }
        let ids = insert_drafts(tx, &combined.delta, drafts)?;
        save_decision(tx, &combined)?;
        Ok::<_, anyhow::Error>(ids)
    })?;
    let mut undo = vec![UndoEntry::SessionsById { before: vec![], after_ids: ids }, UndoEntry::Placement { id, answer, before: before.cloned().map(Box::new) }];
    undo.extend(voids.into_iter().map(|d| UndoEntry::Placement { id: d.delta.id(), answer: d.answer, before: Some(Box::new(d)) }));
    Ok(UndoEntry::Many(undo))
}

/// Why an answer was not stored: the person can fix it, or the database failed.
enum Refused {
    Declined(String),
    Broken(String),
}

impl From<rusqlite::Error> for Refused {
    fn from(e: rusqlite::Error) -> Refused {
        Refused::Broken(e.to_string())
    }
}

impl From<Refused> for String {
    fn from(r: Refused) -> String {
        match r {
            Refused::Declined(m) | Refused::Broken(m) => m,
        }
    }
}

fn place_checked(conn: &Connection, id: &str, days: Vec<PlacementDayInput>) -> Result<(UndoEntry, String), Refused> {
    crate::db::write(conn, |conn| {
        let loaded = Loaded::load(conn).map_err(|e| Refused::Broken(err(e)))?;
        let delta = loaded.find(id).map_err(Refused::Declined)?;
        let drafts = loaded.with_context(|ctx| placement::drafts_for(&delta, &days, ctx)).map_err(Refused::Declined)?;
        let summary = moth_core::i18n::tr_with(loaded.lang, "Placed {} of {}.", &[&moth_core::format::fhm_l(loaded.lang, delta.minutes / 60.0), &loaded.game_name(&delta)]);
        let decision = Decision { delta, answer: Answer::Placed, days };
        Ok((store_answer(conn, &loaded, decision, &drafts).map_err(|e| Refused::Broken(err(e)))?, summary))
    })
}

/// The user's answer: put the hours on these days.
pub fn place(conn: &Connection, id: &str, days: Vec<PlacementDayInput>) -> Result<(UndoEntry, String), String> {
    place_checked(conn, id, days).map_err(String::from)
}

/// The user's answer: this wasn't play. Nothing is counted.
pub fn not_play(conn: &Connection, id: &str) -> Result<(UndoEntry, String), String> {
    crate::db::write_msg(conn, |conn| {
        let loaded = Loaded::load(conn).map_err(err)?;
        let delta = loaded.find(id)?;
        let summary = moth_core::i18n::tr_with(loaded.lang, "Left {} of {} out.", &[&moth_core::format::fhm_l(loaded.lang, delta.minutes / 60.0), &loaded.game_name(&delta)]);
        let (id, before) = (delta.id(), loaded.stored(&delta.id(), Answer::NotPlay));
        let combined = placement::combine(before, Decision { delta, answer: Answer::NotPlay, days: vec![] }, &loaded.placed);
        let void = loaded.stored(&id, Answer::Placed).filter(|d| !placement::is_live(d, &loaded.placed)).cloned();
        if let Some(void) = &void {
            forget_decision(conn, &id, void.answer).map_err(err)?;
        }
        save_decision(conn, &combined).map_err(err)?;
        let undo = UndoEntry::Placement { id: id.clone(), answer: Answer::NotPlay, before: before.cloned().map(Box::new) };
        let undo = match void {
            Some(void) => UndoEntry::Many(vec![UndoEntry::Placement { id, answer: Answer::Placed, before: Some(Box::new(void)) }, undo]),
            None => undo,
        };
        Ok((undo, summary))
    })
}

/// Places every pending delta (of one sync, when `group` names it) on Moth's suggested days, one after another so
/// each sees the sessions the last one added. Deltas the suggestion can't
/// fit stay in the inbox.
pub fn place_suggested(conn: &Connection, group: Option<&str>) -> Result<(UndoEntry, String), String> {
    crate::db::write_msg(conn, |conn| place_suggested_in(conn, group))
}

fn place_suggested_in(conn: &Connection, group: Option<&str>) -> Result<(UndoEntry, String), String> {
    let lang = repo::language(conn);
    let pending = Loaded::load(conn).map_err(err)?.pending();
    let ids: Vec<String> = pending.iter().filter(|d| group.is_none_or(|g| placement::group_key(&d.account, d.from_at, d.to_at) == g)).map(Delta::id).collect();
    let (mut entries, mut left, mut broken) = (vec![], 0, None);
    for id in &ids {
        let placed = suggest(conn, id).map_err(Refused::Declined).and_then(|days| place_checked(conn, id, days));
        match placed {
            Ok((entry, _)) => entries.push(entry),
            Err(Refused::Declined(_)) => left += 1,
            Err(Refused::Broken(e)) => {
                broken = Some(e);
                break;
            }
        }
    }
    if let Some(e) = &broken {
        log::warn!("placing suggested days stopped: {e}");
        left = ids.len() - entries.len();
    }
    if entries.is_empty() {
        return Err(broken.unwrap_or_else(|| moth_core::i18n::tr(lang, "Moth couldn't fit its suggested days around your recorded play. Place them one at a time.")));
    }
    let placed = moth_core::i18n::tr_plural(lang, entries.len() as i64, "1 game's hours", "{} games' hours");
    let summary = if left == 0 { moth_core::i18n::tr_with(lang, "Placed {} on the suggested days.", &[&placed]) } else { moth_core::i18n::tr_plural_with(lang, left as i64, "Placed {2}; 1 still needs you.", "Placed {2}; {1} still need you.", &[&placed]) };
    Ok((UndoEntry::Many(entries), summary))
}

fn suggest(conn: &Connection, id: &str) -> Result<Vec<PlacementDayInput>, String> {
    let loaded = Loaded::load(conn).map_err(err)?;
    let delta = loaded.find(id)?;
    Ok(loaded.with_context(|ctx| placement::suggested_days(&delta, ctx)))
}

#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PlacementChange {
    pub view: PlacementView,
    /// What the toast says.
    pub summary: String,
    pub undo: String,
}

fn respond(state: &AppState, undo: &UndoStore, done: (UndoEntry, String)) -> Result<PlacementChange, String> {
    let view = Loaded::load(&state.open()?).map_err(err)?.view();
    Ok(PlacementChange { view, summary: done.1, undo: undo.push(done.0) })
}

#[tauri::command(async)]
pub fn get_pending_placements(state: State<AppState>) -> IpcResult<PlacementView> {
    Ok(Loaded::load(&*state.open_read()?).map_err(err)?.view())
}

#[tauri::command]
pub async fn check_placement(app: tauri::AppHandle, id: String, days: Vec<PlacementDayInput>) -> IpcResult<PlacementCheck> {
    crate::writer::run(&app, "check_placement", move |app| check_placement_now(tauri::Manager::state(app), id, days)).await
}

pub fn check_placement_now(state: State<AppState>, id: String, days: Vec<PlacementDayInput>) -> Result<PlacementCheck, String> {
    let loaded = Loaded::load(&state.open()?).map_err(err)?;
    let delta = loaded.find(&id)?;
    Ok(loaded.with_context(|ctx| placement::check(&delta, &days, ctx)))
}

#[tauri::command]
pub async fn place_store_hours(app: tauri::AppHandle, id: String, days: Vec<PlacementDayInput>) -> IpcResult<PlacementChange> {
    crate::writer::run(&app, "place_store_hours", move |app| place_store_hours_now(tauri::Manager::state(app), tauri::Manager::state(app), id, days)).await
}

pub fn place_store_hours_now(state: State<AppState>, undo: State<UndoStore>, id: String, days: Vec<PlacementDayInput>) -> Result<PlacementChange, String> {
    let done = place(&state.open()?, &id, days)?;
    respond(&state, &undo, done)
}

#[tauri::command]
pub async fn mark_not_play(app: tauri::AppHandle, id: String) -> IpcResult<PlacementChange> {
    crate::writer::run(&app, "mark_not_play", move |app| mark_not_play_now(tauri::Manager::state(app), tauri::Manager::state(app), id)).await
}

pub fn mark_not_play_now(state: State<AppState>, undo: State<UndoStore>, id: String) -> Result<PlacementChange, String> {
    let done = not_play(&state.open()?, &id)?;
    respond(&state, &undo, done)
}

#[tauri::command]
pub async fn place_all_suggested(app: tauri::AppHandle, group: Option<String>) -> IpcResult<PlacementChange> {
    crate::writer::run(&app, "place_all_suggested", move |app| place_all_suggested_now(tauri::Manager::state(app), tauri::Manager::state(app), group)).await
}

pub fn place_all_suggested_now(state: State<AppState>, undo: State<UndoStore>, group: Option<String>) -> Result<PlacementChange, String> {
    let done = place_suggested(&state.open()?, group.as_deref())?;
    respond(&state, &undo, done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::placement::DeltaStatus;

    fn db() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn seed(conn: &Connection, snaps: &[(&str, i64)]) {
        let uuid = repo::current_user(conn).unwrap();
        conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', 'acct')", [uuid]).unwrap();
        for (at, minutes) in snaps {
            conn.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('acct', ?1, ?2)", params![at, minutes]).unwrap();
            conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('acct', ?1, '100', ?2)", params![at, minutes]).unwrap();
        }
    }

    #[test]
    fn xbox_hours_from_openxbl_join_the_store_hours_check_under_their_own_label() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 600), ("2026-08-14", 600)]);
        crate::key_connector::link_account(&conn, moth_core::stores::Store::Xbox, "2533").unwrap();
        for (at, minutes) in [("2026-08-12", 300), ("2026-08-14", 300), ("2026-08-24", 480)] {
            conn.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('xbox:2533', ?1, ?2)", params![at, minutes]).unwrap();
            conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('xbox:2533', ?1, 'xbox:1001', ?2)", params![at, minutes]).unwrap();
        }
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('xbox:2533', 'xbox:1001', 'Halo Infinite', 480)", []).unwrap();
        let pending = Loaded::load(&conn).unwrap().pending();
        assert_eq!(pending.len(), 1);
        assert_eq!((pending[0].store.as_str(), pending[0].appid.as_str(), pending[0].account.as_str(), pending[0].minutes), ("Xbox", "xbox:1001", "xbox:2533", 180.0));
    }

    #[test]
    fn a_gog_or_epic_only_library_gets_store_hours_questions() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 600), ("2026-08-14", 600)]);
        conn.execute("DELETE FROM linked_accounts WHERE platform = 'steam'", []).unwrap();
        for (at, minutes) in [("2026-08-12", 300), ("2026-08-14", 300), ("2026-08-24", 480)] {
            conn.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('cloud', ?1, ?2)", params![at, minutes]).unwrap();
            conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('cloud', ?1, 'gog:1', ?2)", params![at, minutes]).unwrap();
        }
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('cloud', 'gog:1', 'Witcher', 480)", []).unwrap();
        let loaded = Loaded::load(&conn).unwrap();
        let pending = loaded.pending();
        assert_eq!(pending.len(), 1);
        assert_eq!((pending[0].appid.as_str(), pending[0].account.as_str()), ("gog:1", "cloud"));
    }

    #[test]
    fn a_removed_session_explains_the_store_hours_until_its_removal_is_undone() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 600), ("2026-08-14", 600), ("2026-08-24", 720)]);
        assert_eq!(Loaded::load(&conn).unwrap().pending().len(), 1, "two hours the store counted and no session explains");
        let start = chrono::DateTime::parse_from_rfc3339("2026-08-20T20:00:00+00:00").unwrap().with_timezone(&chrono::Utc);
        let ended = moth_core::live::Ended {
            appid: "100".into(),
            session_id: "s".into(),
            source: moth_core::live::LiveSource::Detected,
            start,
            end: start + chrono::Duration::minutes(120),
            played_secs: 7200.0,
            reason: moth_core::live::EndReason::Stopped,
            kept: false,
        };
        let id = note_removed(&conn, &ended).unwrap();
        let loaded = Loaded::load(&conn).unwrap();
        assert!(loaded.pending().is_empty(), "the removed session explains those hours");
        assert!(repo::load_sessions(&conn).unwrap().is_empty(), "and it is not a session");
        forget_removed(&conn, id).unwrap();
        assert_eq!(Loaded::load(&conn).unwrap().pending().len(), 1, "undoing the removal brings the question back");
    }

    #[test]
    fn a_fix_up_session_ending_at_the_last_read_explains_the_question_that_offered_the_same_hours() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 600), ("2026-08-14", 600), ("2026-08-24", 780)]);
        let pending = Loaded::load(&conn).unwrap().pending();
        assert_eq!(pending.len(), 1);
        let end = store_read_end(&conn, "100", Local::now());
        assert_eq!(end.date_naive().to_string(), "2026-08-24");
        let (start, end) = ((end - chrono::Duration::minutes(180)).to_rfc3339(), end.to_rfc3339());
        let new = repo::NewSession { appid: "100", start: &start, end: &end, minutes: 180.0, source: Some("store-check"), edited: false, kind: repo::KIND_UNTRACKED, device: None };
        repo::append_session_row(&conn, &new, None).unwrap();
        assert!(Loaded::load(&conn).unwrap().pending().is_empty(), "the added hours are the question's hours, counted once");
        let now = chrono::DateTime::parse_from_rfc3339("2026-08-20T10:00:00+00:00").unwrap().with_timezone(&Local);
        assert_eq!(store_read_end(&conn, "100", now), now, "never in the future");
        assert_eq!(store_read_end(&conn, "nothing", now), now, "a copy no store read ends now");
    }

    #[test]
    fn a_read_with_a_time_ends_the_fix_up_session_at_that_time() {
        let conn = db();
        seed(&conn, &[("2026-08-24", 780)]);
        let at = chrono::DateTime::parse_from_rfc3339("2026-08-24T15:30:00+00:00").unwrap().with_timezone(&chrono::Utc);
        conn.execute("UPDATE library_snapshot_games SET read_at = ?1", [at.to_rfc3339()]).unwrap();
        let now = chrono::DateTime::parse_from_rfc3339("2026-09-01T10:00:00+00:00").unwrap().with_timezone(&Local);
        assert_eq!(store_read_end(&conn, "100", now), at.with_timezone(&Local));
    }

    fn pending_id(conn: &Connection) -> String {
        Loaded::load(conn).unwrap().pending()[0].id()
    }

    fn days(date: &str, minutes: u32) -> Vec<PlacementDayInput> {
        vec![PlacementDayInput { date: date.into(), start_time: "10:00".into(), minutes }]
    }

    #[test]
    fn ran_marks_are_one_row_per_day() {
        let conn = db();
        mark_ran(&conn, "2026-08-14").unwrap();
        mark_ran(&conn, "2026-08-14").unwrap();
        mark_ran(&conn, "2026-08-15").unwrap();
        assert_eq!(load_ran_days(&conn).unwrap().len(), 2);
    }

    #[test]
    fn placing_creates_untracked_sessions_and_undo_restores_the_question() {
        let mut conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 120)]);
        let id = pending_id(&conn);
        let (entry, summary) = place(&conn, &id, days("2026-08-13", 120)).unwrap();
        assert_eq!(summary, "Placed 2h of 100.");
        let rows = repo::load_sessions(&conn).unwrap();
        assert_eq!((rows.len(), rows[0].kind.as_str(), rows[0].minutes), (1, repo::KIND_UNTRACKED, Some(120.0)));
        assert!(Loaded::load(&conn).unwrap().pending().is_empty());
        assert_eq!(delta_entries_in(&conn, &repo::load_sessions(&conn).unwrap()).unwrap()[0].status, DeltaStatus::Placed);

        crate::undo::apply(&mut conn, entry).unwrap();
        assert!(repo::load_sessions(&conn).unwrap().is_empty());
        assert_eq!(Loaded::load(&conn).unwrap().pending().len(), 1);
    }

    fn local_at(h: u32) -> String {
        Local.with_ymd_and_hms(2026, 8, 13, h, 0, 0).unwrap().to_rfc3339()
    }

    fn recorded_hour(conn: &Connection, minutes: i64) {
        let (start, end) = (local_at(15), (Local.with_ymd_and_hms(2026, 8, 13, 15, 0, 0).unwrap() + chrono::Duration::minutes(minutes)).to_rfc3339());
        repo::append_session(conn, &repo::NewSession { appid: "100", start: &start, end: &end, minutes: minutes as f64, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: Some("PC") }).unwrap();
    }

    fn remember_reduce(conn: &Connection) {
        crate::choice::rules::remember(conn, moth_core::choices::ChoiceKind::PlacedVsRecorded, moth_core::choices::ANY, crate::choice::placed::REDUCE).unwrap();
    }

    #[test]
    fn a_remembered_keep_for_a_pc_game_leaves_both_and_asks_nothing() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 180)]);
        place(&conn, &pending_id(&conn), days("2026-08-13", 180)).unwrap();
        recorded_hour(&conn, 60);
        crate::choice::rules::remember(&conn, moth_core::choices::ChoiceKind::PlacedVsRecorded, &moth_core::choices::game_scope("100"), crate::choice::placed::KEEP).unwrap();
        assert_eq!(reduce_placed(&conn).unwrap(), 0);
        assert_eq!(placed_minutes(&conn), vec![180.0]);
        assert!(crate::choice::questions::pending(&conn).unwrap().items.is_empty());
    }

    fn placed_minutes(conn: &Connection) -> Vec<f64> {
        repo::load_sessions(conn).unwrap().iter().filter(|r| r.source.as_deref() == Some(SESSION_SOURCE)).filter_map(|r| r.minutes).collect()
    }

    #[test]
    fn recorded_play_that_arrives_later_takes_its_hours_off_the_placed_answer_once() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 180)]);
        let id = pending_id(&conn);
        place(&conn, &id, days("2026-08-13", 180)).unwrap();
        assert_eq!(reduce_placed(&conn).unwrap(), 0, "nothing explains it yet");
        recorded_hour(&conn, 60);
        assert_eq!(reduce_placed(&conn).unwrap(), 1, "a store game's recorded play is inside its store hours, so no question");
        assert!(crate::choice::questions::pending(&conn).unwrap().items.is_empty());
        assert_eq!(placed_minutes(&conn), vec![120.0]);
        assert_eq!(load_decisions(&conn).unwrap()[0].delta.minutes, 120.0);
        let placed = repo::load_sessions(&conn).unwrap().into_iter().find(|r| r.source.as_deref() == Some(SESSION_SOURCE)).unwrap();
        assert_eq!(placed.end.as_deref().map(|e| chrono::DateTime::parse_from_rfc3339(e).unwrap() - chrono::DateTime::parse_from_rfc3339(&placed.start).unwrap()), Some(chrono::Duration::minutes(120)));
        assert_eq!(reduce_placed(&conn).unwrap(), 0, "a second run changes nothing");
        assert!(Loaded::load(&conn).unwrap().pending().is_empty(), "and the hours are not asked about");
    }

    #[test]
    fn recorded_play_that_explains_all_of_it_removes_the_placed_session_and_the_answer() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 120)]);
        let id = pending_id(&conn);
        place(&conn, &id, days("2026-08-13", 120)).unwrap();
        recorded_hour(&conn, 120);
        remember_reduce(&conn);
        assert_eq!(reduce_placed(&conn).unwrap(), 1);
        assert!(placed_minutes(&conn).is_empty() && load_decisions(&conn).unwrap().is_empty());
        let loaded = Loaded::load(&conn).unwrap();
        assert!(loaded.pending().is_empty() && loaded.entries().is_empty());
        assert_eq!(reduce_placed(&conn).unwrap(), 0);
    }

    #[test]
    fn removing_the_recorded_play_again_brings_the_hours_back_as_a_question() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 120)]);
        place(&conn, &pending_id(&conn), days("2026-08-13", 120)).unwrap();
        recorded_hour(&conn, 120);
        remember_reduce(&conn);
        reduce_placed(&conn).unwrap();
        let manual = repo::load_sessions(&conn).unwrap().remove(0);
        repo::delete_session_by_id(&conn, manual.id).unwrap();
        let pending = Loaded::load(&conn).unwrap().pending();
        assert_eq!((pending.len(), pending[0].minutes), (1, 120.0));
    }

    #[test]
    fn an_answer_the_person_edited_is_left_as_it_is() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 180)]);
        place(&conn, &pending_id(&conn), days("2026-08-13", 180)).unwrap();
        let placed = repo::load_sessions(&conn).unwrap().remove(0);
        let (start, end) = (placed.start.clone(), placed.end.clone().unwrap());
        repo::update_session_by_id(&conn, placed.id, &start, &end, 180.0).unwrap();
        recorded_hour(&conn, 60);
        assert_eq!(reduce_placed(&conn).unwrap(), 0);
        assert_eq!((placed_minutes(&conn), load_decisions(&conn).unwrap()[0].delta.minutes), (vec![180.0], 180.0));
    }

    #[test]
    fn a_placed_answer_for_hours_in_another_game_is_not_touched() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 180)]);
        place(&conn, &pending_id(&conn), days("2026-08-13", 180)).unwrap();
        let (start, end) = (local_at(15), local_at(16));
        repo::append_session(&conn, &repo::NewSession { appid: "200", start: &start, end: &end, minutes: 60.0, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: Some("PC") }).unwrap();
        assert_eq!(reduce_placed(&conn).unwrap(), 0);
        assert_eq!(placed_minutes(&conn), vec![180.0]);
    }

    #[test]
    fn a_later_sync_neither_asks_again_nor_duplicates() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 120)]);
        let id = pending_id(&conn);
        place(&conn, &id, days("2026-08-13", 120)).unwrap();
        seed(&conn, &[("2026-08-24", 120)]);
        let loaded = Loaded::load(&conn).unwrap();
        assert!(loaded.pending().is_empty());
        assert_eq!(repo::load_sessions(&conn).unwrap().len(), 1);
    }

    #[test]
    fn not_play_counts_nothing_and_stays_answered() {
        let mut conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 120)]);
        let id = pending_id(&conn);
        let (entry, _) = not_play(&conn, &id).unwrap();
        assert!(repo::load_sessions(&conn).unwrap().is_empty());
        assert!(Loaded::load(&conn).unwrap().pending().is_empty());
        crate::undo::apply(&mut conn, entry).unwrap();
        assert_eq!(Loaded::load(&conn).unwrap().pending().len(), 1);
    }

    #[test]
    fn recorded_play_that_arrives_later_takes_the_not_play_hours_off_the_left_out_figure() {
        let conn = db();
        seed(&conn, &[("2026-08-10", 0), ("2026-08-14", 60)]);
        let id = pending_id(&conn);
        not_play(&conn, &id).unwrap();
        assert_eq!(pending_and_left_out(&conn).unwrap().1.get("100").copied(), Some(60.0));
        recorded_hour(&conn, 60);
        assert_eq!(pending_and_left_out(&conn).unwrap().1.get("100").copied().unwrap_or(0.0), 0.0);
    }

    #[test]
    fn the_left_out_figures_from_rows_already_loaded_match_the_ones_it_loads_itself() {
        let conn = db();
        seed(&conn, &[("2026-08-10", 0), ("2026-08-14", 60)]);
        let id = pending_id(&conn);
        not_play(&conn, &id).unwrap();
        recorded_hour(&conn, 20);
        let rows = repo::load_sessions(&conn).unwrap();
        assert_eq!(pending_and_left_out_in(&conn, &rows).unwrap(), pending_and_left_out(&conn).unwrap());
    }

    #[test]
    fn answering_not_play_drops_a_void_placed_row_under_the_same_id() {
        let conn = db();
        seed(&conn, &[("2026-08-10", 0), ("2026-08-14", 60)]);
        let id = pending_id(&conn);
        place(&conn, &id, days("2026-08-12", 60)).unwrap();
        conn.execute("DELETE FROM sessions", []).unwrap();
        let (entry, _) = not_play(&conn, &id).unwrap();
        let rows: i64 = conn.query_row("SELECT count(*) FROM store_deltas", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 1);
        let mut conn = conn;
        crate::undo::apply(&mut conn, entry).unwrap();
        let answers: Vec<String> = conn.prepare("SELECT status FROM store_deltas").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0], Answer::Placed.key());
    }

    #[test]
    fn placing_on_a_day_a_void_answer_covers_drops_that_void_answer_and_undo_brings_it_back() {
        let mut conn = db();
        seed(&conn, &[("2026-08-10", 0), ("2026-08-14", 60), ("2026-08-20", 150)]);
        let by_end = |conn: &Connection, to: &str| Loaded::load(conn).unwrap().pending().iter().find(|d| d.to_at.to_string() == to).unwrap().id();
        let first = by_end(&conn, "2026-08-14");
        place(&conn, &first, days("2026-08-12", 60)).unwrap();
        conn.execute("DELETE FROM sessions", []).unwrap();
        let rows = |conn: &Connection| conn.query_row("SELECT count(*) FROM store_deltas", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(rows(&conn), 1);
        let second = by_end(&conn, "2026-08-20");
        let (entry, _) = place(&conn, &second, days("2026-08-14", 90)).unwrap();
        assert_eq!(rows(&conn), 1);
        crate::undo::apply(&mut conn, entry).unwrap();
        assert_eq!(rows(&conn), 1);
        assert!(Loaded::load(&conn).unwrap().decisions.iter().any(|d| d.delta.id() == first));
    }

    #[test]
    fn a_wrong_answer_changes_nothing() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 120)]);
        let id = pending_id(&conn);
        assert!(place(&conn, &id, days("2026-08-13", 60)).is_err());
        assert!(repo::load_sessions(&conn).unwrap().is_empty());
        assert!(place(&conn, "acct|100|2020-01-01|2020-01-02", days("2026-08-13", 120)).is_err());
    }

    #[test]
    fn suggested_placement_answers_every_delta_and_undoes_as_one() {
        let mut conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 120), ("2026-08-20", 300)]);
        let (entry, _) = place_suggested(&conn, None).unwrap();
        assert!(Loaded::load(&conn).unwrap().pending().is_empty());
        assert_eq!(repo::load_sessions(&conn).unwrap().iter().filter_map(|s| s.minutes).sum::<f64>(), 300.0);
        crate::undo::apply(&mut conn, entry).unwrap();
        assert!(repo::load_sessions(&conn).unwrap().is_empty());
        assert_eq!(Loaded::load(&conn).unwrap().pending().len(), 2);
    }

    #[test]
    fn suggested_placement_can_take_one_sync_only() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 120), ("2026-08-20", 300)]);
        let older = Loaded::load(&conn).unwrap().pending().into_iter().find(|d| d.to_at.to_string() == "2026-08-14").unwrap();
        place_suggested(&conn, Some(&placement::group_key(&older.account, older.from_at, older.to_at))).unwrap();
        let left = Loaded::load(&conn).unwrap().pending();
        assert_eq!((left.len(), left[0].to_at.to_string()), (1, "2026-08-20".to_string()));
    }

    #[test]
    fn deleting_every_placed_session_brings_the_question_back_and_a_new_answer_replaces_the_old() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 120)]);
        let id = pending_id(&conn);
        place(&conn, &id, days("2026-08-13", 120)).unwrap();
        for row in repo::load_sessions(&conn).unwrap() {
            repo::delete_session_by_id(&conn, row.id).unwrap();
        }
        let loaded = Loaded::load(&conn).unwrap();
        assert_eq!((loaded.pending().len(), loaded.pending()[0].id()), (1, id.clone()));
        assert_eq!(delta_entries_in(&conn, &repo::load_sessions(&conn).unwrap()).unwrap()[0].status, DeltaStatus::Pending);
        place(&conn, &id, days("2026-08-12", 120)).unwrap();
        assert!(Loaded::load(&conn).unwrap().pending().is_empty());
        assert_eq!(load_decisions(&conn).unwrap().len(), 1);
    }

    #[test]
    fn a_later_resync_that_raises_the_total_asks_only_about_the_extra_and_undo_keeps_the_first_answer() {
        let mut conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 120)]);
        let id = pending_id(&conn);
        place(&conn, &id, days("2026-08-13", 120)).unwrap();
        conn.execute("UPDATE library_snapshots SET total_minutes = 180 WHERE at = '2026-08-14'", []).unwrap();
        conn.execute("UPDATE library_snapshot_games SET minutes = 180 WHERE at = '2026-08-14'", []).unwrap();
        let extra = Loaded::load(&conn).unwrap().pending();
        assert_eq!((extra.len(), extra[0].minutes, extra[0].from_at, extra[0].to_at), (1, 60.0, extra[0].to_at, extra[0].to_at));
        let extra_id = extra[0].id();
        let (undo_first, _) = place(&conn, &extra_id, days("2026-08-14", 60)).unwrap();
        assert!(Loaded::load(&conn).unwrap().pending().is_empty());
        assert_eq!(repo::load_sessions(&conn).unwrap().iter().filter_map(|s| s.minutes).sum::<f64>(), 180.0);

        conn.execute("UPDATE library_snapshot_games SET minutes = 210 WHERE at = '2026-08-14'", []).unwrap();
        let more = Loaded::load(&conn).unwrap().pending();
        assert_eq!((more.len(), more[0].minutes, more[0].id()), (1, 30.0, extra_id.clone()));
        let (undo_second, _) = not_play(&conn, &extra_id).unwrap();
        assert!(Loaded::load(&conn).unwrap().pending().is_empty());
        let of = |conn: &Connection, answer: Answer| load_decisions(conn).unwrap().iter().find(|d| d.delta.id() == extra_id && d.answer == answer).map(|d| d.delta.minutes);
        assert_eq!((of(&conn, Answer::Placed), of(&conn, Answer::NotPlay)), (Some(60.0), Some(30.0)), "the Not play extra keeps its own answer beside the placed one");
        crate::undo::apply(&mut conn, undo_second).unwrap();
        assert_eq!((of(&conn, Answer::Placed), of(&conn, Answer::NotPlay)), (Some(60.0), None));
        assert_eq!(Loaded::load(&conn).unwrap().pending().len(), 1, "the 30 minutes are a question again");
        crate::undo::apply(&mut conn, undo_first).unwrap();
        assert_eq!((of(&conn, Answer::Placed), of(&conn, Answer::NotPlay)), (None, None));
    }

    #[test]
    fn a_long_gap_with_a_partial_snapshot_inside_is_one_offer_and_place_all_suggested_does_not_count_it_twice() {
        let conn = db();
        seed(&conn, &[("2026-08-10", 600), ("2026-08-20", 720)]);
        conn.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('acct', '2026-08-15', 30)", []).unwrap();
        conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('acct', '2026-08-15', '200', 30)", []).unwrap();
        let pending = Loaded::load(&conn).unwrap().pending();
        assert_eq!((pending.len(), pending[0].minutes), (1, 120.0), "the store's two hours since it last listed the game, once");
        place_suggested(&conn, None).unwrap();
        let recorded = |conn: &Connection| repo::load_sessions(conn).unwrap().iter().filter_map(|s| s.minutes).sum::<f64>();
        assert_eq!(recorded(&conn), 120.0);
        assert!(Loaded::load(&conn).unwrap().pending().is_empty());
        let _ = place_suggested(&conn, None);
        assert_eq!(recorded(&conn), 120.0, "a second Place all suggested adds nothing");
    }

    #[test]
    fn suggested_placement_never_stacks_more_than_a_day_of_play_on_a_day() {
        let conn = db();
        seed(&conn, &[("2026-08-14", 0), ("2026-08-15", 4800)]);
        let Err(err) = place_suggested(&conn, None) else { panic!("nothing fits") };
        assert!(err.contains("couldn't fit"), "{err}");
        assert!(repo::load_sessions(&conn).unwrap().is_empty());
        assert_eq!(Loaded::load(&conn).unwrap().pending().len(), 1);

        let loaded = Loaded::load(&conn).unwrap();
        let delta = loaded.pending().remove(0);
        let (days, left) = loaded.with_context(|ctx| placement::suggestion(&delta, ctx));
        assert!(days.iter().all(|d| d.minutes <= 960) && left == 4800 - days.iter().map(|d| i64::from(d.minutes)).sum::<i64>() && left > 0);
    }

    #[test]
    fn sessions_are_read_on_the_days_of_the_zone_given() {
        let conn = db();
        repo::append_session(&conn, &repo::NewSession { appid: "5", start: "2026-08-15T02:00:00+00:00", end: "2026-08-15T03:00:00+00:00", minutes: 60.0, source: None, edited: false, kind: repo::KIND_UNTRACKED, device: None }).unwrap();
        let west = FixedOffset::west_opt(5 * 3600).unwrap();
        let loaded = Loaded::load_in(&conn, &west).unwrap();
        assert_eq!(loaded.sessions[0].start.date_naive().to_string(), "2026-08-14");
        let seen = loaded.with_context_at(&west, loaded.sessions[0].start, |ctx| ctx.sessions.len());
        assert_eq!(seen, 1);
    }

    #[test]
    fn unreadable_stored_rows_are_left_out_without_stopping_the_load() {
        let conn = db();
        for (appid, status, placement) in [("1", "bogus", None), ("2", "placed", Some("not json")), ("3", "not_play", None)] {
            conn.execute("INSERT INTO store_deltas (store_account, appid, from_at, to_at, store, minutes, status, placement, decided_at) VALUES ('a', ?1, '2026-08-01', '2026-08-02', 'Steam', 60, ?2, ?3, 'x')", params![appid, status, placement]).unwrap();
        }
        let decisions = load_decisions(&conn).unwrap();
        assert_eq!(decisions.iter().map(|d| d.delta.appid.as_str()).collect::<Vec<_>>(), ["2", "3"]);
        assert!(decisions[0].days.is_empty());
        conn.execute("INSERT INTO moth_ran_days (uuid, day) VALUES (?1, 'not a day')", [repo::current_user(&conn).unwrap()]).unwrap();
        assert!(load_ran_days(&conn).unwrap().is_empty());
    }

    #[test]
    fn ids_survive_the_round_trip_to_forget() {
        let conn = db();
        seed(&conn, &[("2026-08-12", 0), ("2026-08-14", 120)]);
        let delta = Loaded::load(&conn).unwrap().pending().remove(0);
        save_decision(&conn, &Decision { delta: delta.clone(), answer: Answer::NotPlay, days: vec![] }).unwrap();
        forget_decision(&conn, &delta.id(), Answer::NotPlay).unwrap();
        assert!(load_decisions(&conn).unwrap().is_empty());
        assert!(forget_decision(&conn, "junk", Answer::NotPlay).is_err());
    }
}
