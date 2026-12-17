
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::Session;
use crate::session_events;
use moth_core::events::sessions::SessionState;
use moth_core::events::ClockOff;

#[derive(Debug)]
pub struct SessionRow {
    pub id: i64,
    pub appid: String,
    pub start: String,
    pub end: Option<String>,
    pub minutes: Option<f64>,
    pub source: Option<String>,
    pub flagged: bool,
    pub note: Option<String>,
    pub edited: bool,
    pub kind: String,
    pub device: Option<String>,
    pub recovered: bool,
    /// Only while unanswered: not kept and not edited.
    pub clock_off: Option<ClockOff>,
}

pub(super) const SESSION_COLUMNS: &str = "id, appid, start, end, minutes, source, flagged, note, edited, kind, device, recovered, clock_off, clock_kept";

pub(super) fn session_row(r: &rusqlite::Row) -> rusqlite::Result<SessionRow> {
    let edited: bool = r.get(8)?;
    let kept: bool = r.get(13)?;
    let clock_off: Option<ClockOff> = r.get::<_, Option<String>>(12)?.and_then(|text| serde_json::from_str(&text).ok()).filter(|_| !kept && !edited);
    Ok(SessionRow {
        id: r.get(0)?,
        appid: r.get(1)?,
        start: r.get(2)?,
        end: r.get(3)?,
        minutes: r.get(4)?,
        source: r.get(5)?,
        flagged: r.get(6)?,
        note: r.get(7)?,
        edited,
        kind: r.get(9)?,
        device: r.get(10)?,
        recovered: r.get(11)?,
        clock_off,
    })
}

impl SessionRow {
    /// `None` for a row whose start is not a timestamp (a hand-edited database); an unreadable end is dropped.
    pub fn try_domain(&self) -> Option<Session> {
        self.try_domain_in(&chrono::Local)
    }

    /// With the stamps written at `tz`'s offsets, so every date taken from the session is the person's own day.
    pub fn try_domain_in<Tz: chrono::TimeZone>(&self, tz: &Tz) -> Option<Session> {
        let session = Session {
            appid: self.appid.clone(),
            start: crate::dateutil::try_parse_dt(&self.start)?,
            end: self.end.as_deref().and_then(crate::dateutil::try_parse_dt),
            minutes: self.minutes.unwrap_or(0.0),
            flagged: self.flagged,
        };
        Some(session.in_zone(tz))
    }

    fn with_readable_end(mut self) -> Self {
        if self.end.as_deref().is_some_and(|e| crate::dateutil::try_parse_dt(e).is_none()) {
            self.end = None;
        }
        self
    }

    fn readable(&self) -> bool {
        crate::dateutil::try_parse_dt(&self.start).is_some()
    }
}

pub fn load_sessions(conn: &Connection) -> Result<Vec<SessionRow>> {
    let mut stmt = conn.prepare(&format!("SELECT {SESSION_COLUMNS} FROM sessions ORDER BY start"))?;
    let rows: Vec<SessionRow> = stmt.query_map([], session_row)?.collect::<rusqlite::Result<_>>()?;
    Ok(rows.into_iter().filter(SessionRow::readable).map(SessionRow::with_readable_end).collect())
}

/// Undo for a session edit: removes the rows the edit left behind
/// (by row id) and puts back the rows that existed before it.
pub fn sessions_of_games(conn: &Connection, appids: &[String]) -> Result<Vec<SessionRow>> {
    let mut stmt = conn.prepare(&format!("SELECT {SESSION_COLUMNS} FROM sessions WHERE appid = ?1 ORDER BY start"))?;
    let mut out = vec![];
    for appid in appids {
        out.extend(stmt.query_map([appid], session_row)?.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    Ok(out.into_iter().filter(SessionRow::readable).map(SessionRow::with_readable_end).collect())
}

pub(super) fn row_state(row: &SessionRow, start: String, end: Option<String>) -> SessionState {
    SessionState {
        appid: row.appid.clone(),
        start,
        end,
        minutes: row.minutes,
        source: row.source.clone(),
        flagged: row.flagged,
        note: row.note.clone(),
        edited: row.edited,
        kind: row.kind.clone(),
        place: row.device.clone(),
        recovered: row.recovered,
        clock_off: row.clock_off.clone(),
        clock_kept: false,
    }
}

/// Records the rows as new sessions and answers their ids, for an undo that removes exactly them.
pub fn insert_sessions(conn: &Connection, rows: &[SessionRow]) -> Result<Vec<i64>> {
    crate::db::write(conn, |tx| rows.iter().map(|row| session_events::record(tx, row_state(row, row.start.clone(), row.end.clone()), None)).collect())
}

/// Every game Moth holds a session of, kept or removed (removed play is still recorded play).
pub fn appids_with_sessions(conn: &Connection) -> Result<std::collections::HashSet<String>> {
    let mut stmt = conn.prepare_cached("SELECT appid FROM sessions UNION SELECT appid FROM removed_play")?;
    let ids = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// The newest row of this game with this start and end.
pub fn session_id_of(conn: &Connection, appid: &str, start: &str, end: &str) -> Result<Option<i64>> {
    Ok(conn.query_row("SELECT id FROM sessions WHERE appid = ?1 AND start = ?2 AND end = ?3 ORDER BY id DESC LIMIT 1", params![appid, start, end], |r| r.get(0)).optional()?)
}

/// Removes exactly these rows.
pub fn remove_sessions_by_id(conn: &Connection, ids: &[i64]) -> Result<()> {
    restore_sessions_by_id(conn, ids, &[])
}

pub const KIND_AUTO: &str = "auto";
pub const KIND_MANUAL: &str = "manual";
pub const KIND_UNTRACKED: &str = "untracked";

/// A session added outside the watcher (by hand, by import, or from a store
/// gap); the watcher's own go through `append_tracked_session`.
pub struct NewSession<'a> {
    pub appid: &'a str,
    pub start: &'a str,
    pub end: &'a str,
    pub minutes: f64,
    pub source: Option<&'a str>,
    pub edited: bool,
    pub kind: &'a str,
    pub device: Option<&'a str>,
}

/// Before events told sessions apart, a taken start was moved earlier by whole seconds, up to this many.
/// Only the code that finds sessions written that way still reads it.
pub(crate) const MAX_START_NUDGE_SECONDS: i64 = 3600;

/// Sessions of one game and source that overlap `[start, end]`: (row id, minutes, minutes inside the span, edited).
pub fn source_overlaps(conn: &Connection, appid: &str, source: &str, start: &str, end: &str) -> Result<Vec<(i64, f64, f64, bool)>> {
    let parse = |at: &str| chrono::DateTime::parse_from_rfc3339(at).ok();
    let (Some(from), Some(to)) = (parse(start), parse(end)) else { return Ok(vec![]) };
    let mut stmt = conn.prepare("SELECT id, minutes, start, end, edited FROM sessions WHERE appid = ?1 AND source = ?2 AND julianday(start) < julianday(?4) AND julianday(end) > julianday(?3)")?;
    let rows = stmt.query_map(rusqlite::params![appid, source, start, end], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<f64>>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, bool>(4)?)))?;
    let mut out = vec![];
    for row in rows {
        let (id, minutes, s, e, edited) = row?;
        let (Some(s), Some(e)) = (parse(&s), e.as_deref().and_then(parse)) else { continue };
        let inside = (e.min(to) - s.max(from)).num_seconds().max(0) as f64 / 60.0;
        out.push((id, minutes.unwrap_or(0.0), inside, edited));
    }
    Ok(out)
}

/// Inserts the session and returns the start it was stored under. Sessions are told apart by their event, so
/// the start is stored as given even when another session starts at the same moment.
pub fn append_session(conn: &Connection, s: &NewSession) -> Result<String> {
    append_session_based(conn, s, None)
}

/// As `append_session`, for a session derived from console readings (see `moth_core::events::derive`).
pub fn append_session_based(conn: &Connection, s: &NewSession, basis: Option<&str>) -> Result<String> {
    append_session_row(conn, s, basis)?;
    Ok(s.start.to_string())
}

/// As `append_session_based`, answering the new row's id: the way to find the session just recorded
/// when other sessions may start at the same moment.
pub fn append_session_row(conn: &Connection, s: &NewSession, basis: Option<&str>) -> Result<i64> {
    let state = SessionState {
        appid: s.appid.to_string(),
        start: s.start.to_string(),
        end: Some(s.end.to_string()),
        minutes: Some(s.minutes),
        source: s.source.map(str::to_string),
        flagged: false,
        note: None,
        edited: s.edited,
        kind: s.kind.to_string(),
        place: s.device.map(str::to_string),
        recovered: false,
        clock_off: None,
        clock_kept: false,
    };
    session_events::record_based(conn, state, None, basis)
}

/// A session the watcher or a timer recorded.
pub struct TrackedSession<'a> {
    pub appid: &'a str,
    pub start: &'a str,
    pub end: &'a str,
    pub minutes: f64,
    pub flagged: bool,
    pub note: Option<&'a str>,
    /// Where it was played when not this PC (a cloud service's, Phase 14f).
    pub device: Option<&'a str>,
    /// Its end was set by crash or restart recovery.
    pub recovered: bool,
}

pub fn append_tracked_session(conn: &Connection, s: &TrackedSession) -> Result<i64> {
    let state = SessionState {
        appid: s.appid.to_string(),
        start: s.start.to_string(),
        end: Some(s.end.to_string()),
        minutes: Some(s.minutes),
        source: None,
        flagged: s.flagged,
        note: s.note.map(str::to_string),
        edited: false,
        kind: KIND_AUTO.to_string(),
        place: s.device.map(str::to_string),
        recovered: s.recovered,
        clock_off: None,
        clock_kept: false,
    };
    session_events::record(conn, state, None)
}

/// The starts of sessions that came from Moth's own timer, for the card's Recorded / Logged / Timer badge.
pub fn timer_starts(conn: &Connection) -> Result<std::collections::HashSet<String>> {
    session_events::referenced_starts(conn, "session_timer", "1 = 1", &[])
}

pub fn mark_timer_session(conn: &Connection, row_id: i64) -> Result<()> {
    let Some(session) = session_by_id(conn, row_id)? else { return Ok(()) };
    let event_id = session_events::event_id_of_row(conn, row_id)?.map(|id| session_events::id_text(&id));
    conn.execute("INSERT OR IGNORE INTO session_timer (start, event_id) VALUES (?1, ?2)", params![session.start, event_id])?;
    Ok(())
}

pub fn session_by_id(conn: &Connection, id: i64) -> Result<Option<SessionRow>> {
    Ok(conn.query_row(&format!("SELECT {SESSION_COLUMNS} FROM sessions WHERE id = ?1"), [id], session_row).optional()?.map(SessionRow::with_readable_end))
}

pub fn delete_session_by_id(conn: &Connection, id: i64) -> Result<bool> {
    session_events::remove(conn, id)
}

pub fn update_session_by_id(conn: &Connection, id: i64, start: &str, end: &str, minutes: f64) -> Result<bool> {
    session_events::amend(conn, id, |a| {
        a.start = Some(start.to_string());
        a.end = Some(end.to_string());
        a.minutes = Some(minutes);
        a.edited = Some(true);
        a.flagged = Some(false);
    })
}

pub fn move_session_by_id(conn: &Connection, id: i64, new_appid: &str) -> Result<bool> {
    let marked = session_by_id(conn, id)?.is_some_and(|r| r.clock_off.is_some());
    session_events::amend(conn, id, |a| {
        a.appid = Some(new_appid.to_string());
        a.edited = (!marked).then_some(true);
    })
}

/// Undo for an id-keyed session edit: removes the rows the edit left behind
/// (`after_ids`) and puts back the rows that existed before it, under the
/// same ids.
pub fn restore_sessions_by_id(conn: &Connection, after_ids: &[i64], before: &[SessionRow]) -> Result<()> {
    crate::db::write(conn, |tx| {
        for id in after_ids {
            session_events::remove(tx, *id)?;
        }
        for row in before {
            let id_taken = tx.query_row("SELECT count(*) FROM sessions WHERE id = ?1", [row.id], |r| r.get::<_, i64>(0))? > 0;
            session_events::record(tx, row_state(row, row.start.clone(), row.end.clone()), (!id_taken).then_some(row.id))?;
        }
        Ok(())
    })
}

pub fn load_live_state(conn: &Connection, uuid: &str) -> Result<moth_core::live::LiveState> {
    let json: Option<String> = conn.query_row("SELECT state FROM live_state WHERE uuid = ?1", [uuid], |r| r.get(0)).optional()?;
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
}

pub fn save_live_state(conn: &Connection, uuid: &str, state: &moth_core::live::LiveState) -> Result<()> {
    conn.execute(
        "INSERT INTO live_state (uuid, state) VALUES (?1, ?2) ON CONFLICT(uuid) DO UPDATE SET state = excluded.state WHERE state IS NOT excluded.state",
        params![uuid, serde_json::to_string(state)?],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::test_support::*;

    #[test]
    fn saving_an_unchanged_live_state_writes_nothing() {
        let conn = mem_conn();
        let uuid = crate::repo::profile::current_user(&conn).unwrap();
        let mut state = moth_core::live::LiveState::default();
        save_live_state(&conn, &uuid, &state).unwrap();
        save_live_state(&conn, &uuid, &state).unwrap();
        assert_eq!(conn.changes(), 0);
        state.idle_blocked = Some("1".into());
        save_live_state(&conn, &uuid, &state).unwrap();
        assert_eq!(conn.changes(), 1);
        assert_eq!(load_live_state(&conn, &uuid).unwrap(), state);
    }

    #[test]
    fn append_session_keeps_the_start_it_is_given_even_when_taken() {
        let conn = mem_conn();
        let new = |start, end| NewSession { appid: "1", start, end, minutes: 10.0, source: Some("manual"), edited: false, kind: KIND_MANUAL, device: None };
        let a = append_session(&conn, &new("2026-10-01T20:00:00+02:00", "2026-10-01T20:10:00+02:00")).unwrap();
        let b = append_session(&conn, &new("2026-10-01T20:00:00+02:00", "2026-10-01T20:10:00+02:00")).unwrap();
        assert_eq!((a.as_str(), b.as_str()), ("2026-10-01T20:00:00+02:00", "2026-10-01T20:00:00+02:00"));
        assert_eq!(load_sessions(&conn).unwrap().len(), 2);
    }

    #[test]
    fn session_append_round_trips_through_load_sessions() {
        let conn = mem_conn();
        add_manual(&conn, "100", "2026-01-01T10:00:00+00:00", "2026-01-01T11:00:00+00:00", 60.0);
        let rows = load_sessions(&conn).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].appid, "100");
        assert_eq!(rows[0].minutes, Some(60.0));
        assert_eq!(rows[0].kind, KIND_MANUAL);
    }

    #[test]
    fn restore_sessions_by_id_swaps_the_current_rows_for_the_saved_ones() {
        let conn = mem_conn();
        add_manual(&conn, "100", "2026-01-01T10:00:00+00:00", "2026-01-01T11:00:00+00:00", 60.0);
        let ids = vec!["100".to_string()];
        let before = sessions_of_games(&conn, &ids).unwrap();
        add_manual(&conn, "100", "2026-01-02T10:00:00+00:00", "2026-01-02T10:30:00+00:00", 30.0);
        let after: Vec<i64> = sessions_of_games(&conn, &ids).unwrap().into_iter().map(|r| r.id).collect();
        assert_eq!(after.len(), 2);

        restore_sessions_by_id(&conn, &after, &before).unwrap();
        let restored = sessions_of_games(&conn, &ids).unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].minutes, Some(60.0));
    }

    fn start_of(conn: &Connection, appid: &str) -> Vec<String> {
        sessions_of_games(conn, &[appid.to_string()]).unwrap().into_iter().map(|r| r.start).collect()
    }

    #[test]
    fn restore_sessions_by_id_keeps_a_different_game_that_took_the_start() {
        let conn = mem_conn();
        let s = "2026-01-01T10:00:00+00:00";
        add_manual(&conn, "100", s, "2026-01-01T11:00:00+00:00", 60.0);
        let before = sessions_of_games(&conn, &["100".to_string()]).unwrap();
        delete_session_by_id(&conn, before[0].id).unwrap();
        add_manual(&conn, "200", s, "2026-01-01T10:30:00+00:00", 30.0);

        restore_sessions_by_id(&conn, &[], &before).unwrap();
        assert_eq!(start_of(&conn, "200"), vec![s.to_string()]);
        assert_eq!(load_sessions(&conn).unwrap().len(), 2);
        assert_eq!(start_of(&conn, "100"), vec![s.to_string()]);
    }

    #[test]
    fn removing_by_id_leaves_another_game_that_started_at_the_same_moment() {
        let conn = mem_conn();
        let s = "2026-01-01T10:00:00+00:00";
        let new = |appid| NewSession { appid, start: s, end: "2026-01-01T11:00:00+00:00", minutes: 60.0, source: Some("manual"), edited: false, kind: KIND_MANUAL, device: None };
        let first = append_session_row(&conn, &new("100"), None).unwrap();
        let second = append_session_row(&conn, &new("200"), None).unwrap();
        remove_sessions_by_id(&conn, &[second]).unwrap();
        assert_eq!(start_of(&conn, "100"), vec![s.to_string()]);
        assert!(start_of(&conn, "200").is_empty());
        assert_eq!(session_id_of(&conn, "100", s, "2026-01-01T11:00:00+00:00").unwrap(), Some(first));
    }
}

#[cfg(test)]
mod appid_tests {
    use super::*;

    #[test]
    fn a_game_with_a_kept_or_a_removed_session_has_recorded_play() {
        let conn = crate::repo::test_support::mem_conn();
        let row = SessionRow { id: 0, appid: "1".into(), start: "2026-08-01T10:00:00+00:00".into(), end: Some("2026-08-01T11:00:00+00:00".into()), minutes: Some(60.0), source: None, flagged: false, note: None, edited: false, kind: "tracked".into(), device: None, recovered: false, clock_off: None };
        insert_sessions(&conn, &[row]).unwrap();
        conn.execute("INSERT INTO removed_play (appid, start, end, minutes) VALUES ('2', '2026-08-01T10:00:00+00:00', '2026-08-01T11:00:00+00:00', 60)", []).unwrap();
        let mut ids: Vec<String> = appids_with_sessions(&conn).unwrap().into_iter().collect();
        ids.sort();
        assert_eq!(ids, ["1", "2"]);
    }
}
