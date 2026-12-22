use crate::ipc::IpcResult;
use anyhow::Result;
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};
use serde::Deserialize;
use tauri::State;

use crate::commands::AppState;
use crate::repo;
use moth_core::decision_view::{self, DecisionsView};
use moth_core::events::twins;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum TwinChoice {
    Merge,
    KeepBoth,
    Remove,
}

/// The candidates with every game replaced by the copy its links end at, so twins on two linked copies are the same game.
fn by_game(conn: &Connection, mut candidates: Vec<twins::Candidate>) -> Result<Vec<twins::Candidate>> {
    let links = repo::load_identities(conn)?;
    for c in &mut candidates {
        if let Some(root) = moth_core::same_game::identity_root(&links, &c.appid) {
            c.appid = root;
        }
    }
    Ok(candidates)
}

fn candidates(conn: &Connection) -> Result<Vec<twins::Candidate>> {
    by_game(conn, crate::session_events::twin_candidates(conn)?)
}

fn decided(conn: &Connection) -> Result<HashSet<String>> {
    Ok(repo::load_inbox_dismissed(conn, &repo::current_user(conn)?)?.into_iter().collect())
}

/// The moments still waiting for a choice: one group per start instant, newest first.
pub fn pending(conn: &Connection) -> Result<Vec<twins::Group>> {
    Ok(twins::groups(&candidates(conn)?, &decided(conn)?))
}

/// How many choices wait, for the badge and the Devices summary.
pub fn count(conn: &Connection) -> usize {
    pending(conn).map(|g| g.len()).unwrap_or(0)
}

/// The list as the screen shows it: rows with their copy, the device named by who wrote each session.
pub fn view(conn: &Connection) -> Result<DecisionsView> {
    let candidates = crate::session_events::twin_candidates(conn)?;
    let decided = decided(conn)?;
    let groups = twins::groups(&by_game(conn, candidates.clone())?, &decided);
    let mut games: HashMap<String, String> = HashMap::new();
    for g in &groups {
        for id in &g.members {
            if let Some(c) = candidates.iter().find(|c| &c.event_id == id) {
                if !games.contains_key(&c.appid) {
                    games.insert(c.appid.clone(), repo::game_name(conn, &c.appid)?);
                }
            }
        }
    }
    let (names, offline) = crate::sync_peers::names_by_owner(conn)?;
    let rows = decision_view::rows(repo::language(conn), &groups, &candidates, &games, &names, &offline, &chrono::Local);
    let identical = twins::find(&by_game(conn, candidates.clone())?, &decided).iter().filter(|p| p.suggest_merge && p.same_game).count();
    Ok(decision_view::view(repo::language(conn), rows, identical))
}

/// Checks that exactly these sessions are still one group waiting: they exist, still start at the same moment
/// on different devices, and nobody has decided on them.
fn waiting(conn: &Connection, members: &[String]) -> Result<Option<twins::Group>> {
    let mut found = vec![];
    for id in members {
        match crate::session_events::twin_candidate(conn, id)? {
            Some(c) => found.push(c),
            None => return Ok(None),
        }
    }
    let found = by_game(conn, found)?;
    let mut groups = twins::groups(&found, &decided(conn)?);
    Ok((groups.len() == 1 && groups[0].members.len() == members.len()).then(|| groups.remove(0)))
}

/// Merge and Remove one both end a session with the synced `Reverted` fact, the same tombstone an ordinary
/// delete uses, so the other devices follow and a later `Restored` of the same session still wins by order.
fn remove_session(conn: &Connection, event_id: &str) -> Result<()> {
    let row: i64 = conn.query_row("SELECT id FROM sessions WHERE event_id = ?1", [event_id], |r| r.get(0))?;
    crate::session_events::remove(conn, row)?;
    Ok(())
}

fn apply(conn: &Connection, members: &[String], choice: TwinChoice, remove: Option<&str>) -> Result<()> {
    match choice {
        TwinChoice::Merge => {
            for id in &members[1..] {
                remove_session(conn, id)?;
            }
        }
        TwinChoice::Remove => remove_session(conn, remove.unwrap_or_default())?,
        TwinChoice::KeepBoth => {}
    }
    repo::dismiss_inbox_items(conn, &repo::current_user(conn)?, &twins::group_keys(members), &chrono::Local::now().to_rfc3339())
}

/// Records the choice for one group. Every choice is a synced fact, so the other devices follow and nobody is
/// asked again. Merge keeps the session with the lowest id and removes the rest; Remove deletes the one named,
/// on every device, and only for two different games.
pub fn resolve(conn: &Connection, members: &[String], choice: TwinChoice, remove: Option<&str>) -> Result<()> {
    let mut members = members.to_vec();
    members.sort();
    members.dedup();
    let Some(group) = waiting(conn, &members)? else { anyhow::bail!("Those sessions are no longer waiting for a choice.") };
    anyhow::ensure!(choice != TwinChoice::Merge || group.same_game, "Those sessions are different games, so they cannot be merged. Keep them.");
    if choice == TwinChoice::Remove {
        anyhow::ensure!(members.len() == 2 && !group.same_game, "Only one of two different games can be removed.");
        anyhow::ensure!(remove.is_some_and(|id| members.iter().any(|m| m == id)), "Choose which session to remove.");
    }
    crate::db::write(conn, |conn| apply(conn, &members, choice, remove))
}

fn identical_groups(pairs: &[twins::Twins]) -> Vec<Vec<String>> {
    let edges: std::collections::HashSet<(&str, &str)> = pairs.iter().map(|p| (p.first.as_str(), p.second.as_str())).collect();
    let mut nodes: Vec<&str> = pairs.iter().flat_map(|p| [p.first.as_str(), p.second.as_str()]).collect();
    nodes.sort();
    nodes.dedup();
    let mut used = std::collections::HashSet::new();
    let mut groups = Vec::new();
    for &first in &nodes {
        if used.contains(first) {
            continue;
        }
        let mut members = vec![first];
        for &cand in &nodes {
            if cand <= first || used.contains(cand) {
                continue;
            }
            let cand_owner = twins::owner_of_event(cand);
            let fits = members.iter().all(|&m| twins::owner_of_event(m) != cand_owner && edges.contains(&(m, cand)));
            if fits {
                members.push(cand);
            }
        }
        if members.len() > 1 {
            for &m in &members {
                used.insert(m);
            }
            groups.push(members.into_iter().map(str::to_string).collect());
        }
    }
    groups
}

fn merge_identical_ids_in(conn: &Connection, only_own_first: bool) -> Result<Vec<moth_core::events::EventId>> {
    let candidates = candidates(conn)?;
    let own = if only_own_first { Some(crate::sync_peers::own_ids(conn)?) } else { None };
    let pairs: Vec<twins::Twins> = twins::find(&candidates, &decided(conn)?)
        .into_iter()
        .filter(|p| p.suggest_merge && p.same_game)
        .collect();
    let groups: Vec<Vec<String>> = identical_groups(&pairs)
        .into_iter()
        .filter(|members| {
            let Some(first) = members.first() else { return false };
            let Some(own) = own.as_ref() else { return true };
            crate::session_events::parse_id(first).ok().is_some_and(|id| own.contains(moth_core::events::sessions::owner_of(id.device.as_str())))
        })
        .collect();
    if groups.is_empty() {
        return Ok(Vec::new());
    }
    crate::db::write(conn, |conn| {
        let present = |id: &str| -> Result<bool> { Ok(conn.query_row("SELECT count(*) > 0 FROM sessions WHERE event_id = ?1", [id], |r| r.get(0))?) };
        let mut keys = vec![];
        let mut removed = vec![];
        let mut removed_ids = std::collections::HashSet::new();
        for members in &groups {
            let Some(first) = members.first() else { continue };
            if !present(first)? {
                continue;
            }
            let mut present_dups = Vec::new();
            for dup in &members[1..] {
                if present(dup)? {
                    present_dups.push(dup.as_str());
                }
            }
            if present_dups.is_empty() {
                continue;
            }
            let present_members: Vec<String> = std::iter::once(first.clone()).chain(present_dups.iter().map(|s| (*s).to_string())).collect();
            keys.extend(twins::group_keys(&present_members));
            for dup in present_dups {
                if removed_ids.insert(dup.to_string()) {
                    let target = crate::session_events::parse_id(dup)?;
                    remove_session(conn, dup)?;
                    removed.push(target);
                }
            }
        }
        if !keys.is_empty() {
            repo::dismiss_inbox_items(conn, &repo::current_user(conn)?, &keys, &chrono::Local::now().to_rfc3339())?;
        }
        Ok(removed)
    })
}

/// Merges every pair that looks identical (same game, place and length) in one transaction, returning
/// the `EventId` of each reverted duplicate so Undo can emit `Fact::Restored` without clearing `inbox_dismissed`.
pub fn merge_identical_ids(conn: &Connection) -> Result<Vec<moth_core::events::EventId>> {
    merge_identical_ids_in(conn, false)
}

/// Merges every pair that looks identical (same game, place and length) in one transaction, and answers
/// how many. Pairs that differ stay in the list.
pub fn merge_identical(conn: &Connection) -> Result<usize> {
    merge_identical_ids(conn).map(|v| v.len())
}

/// Auto-merges identical twin sessions after a device sync pass; returns the localized toast sentence
/// and the reverted `EventId`s for Undo when at least one pair was merged. Restricted to pairs where
/// this install owns the deterministic winning `first` session so two peers cannot race an explicit Undo.
pub fn auto_merge_after_sync(conn: &Connection) -> Result<Option<(String, Vec<moth_core::events::EventId>)>> {
    let removed = merge_identical_ids_in(conn, true)?;
    if removed.is_empty() {
        return Ok(None);
    }
    Ok(Some((twins::merged_all_sentence(repo::language(conn), removed.len()), removed)))
}

/// Restores twin sessions that were merged away using synced `Fact::Restored` events, leaving their
/// `inbox_dismissed` pair keys in place so future syncs treat them as "Keep both" and never re-merge them.
pub fn restore_merged(conn: &Connection, targets: &[moth_core::events::EventId]) -> Result<()> {
    let restored = crate::db::write(conn, |conn| {
        let mut restored = 0usize;
        for target in targets {
            let text = crate::session_events::id_text(target);
            let exists: bool = conn.query_row("SELECT count(*) > 0 FROM sessions WHERE event_id = ?1", [&text], |r| r.get(0))?;
            if exists {
                continue;
            }
            crate::session_events::emit(conn, moth_core::events::Fact::Restored { target: target.clone() }, None)?;
            if crate::session_events::refresh(conn, target, None)?.is_some() {
                restored += 1;
            }
        }
        Ok::<_, anyhow::Error>(restored)
    })?;
    if restored == 0 {
        return Err(crate::undo::NothingToUndo.into());
    }
    Ok(())
}

#[tauri::command(async)]
pub fn get_session_twins(state: State<AppState>) -> IpcResult<DecisionsView> {
    let conn = state.open_read()?;
    Ok(view(&conn).map_err(|e| e.to_string())?)
}

#[tauri::command]
pub async fn resolve_session_twins(app: tauri::AppHandle, members: Vec<String>, choice: TwinChoice, remove: Option<String>) -> IpcResult<()> {
    crate::writer::run(&app, "resolve_session_twins", move |app| resolve_session_twins_now(tauri::Manager::state(app), tauri::Manager::state(app), members, choice, remove)).await
}

pub fn resolve_session_twins_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>, members: Vec<String>, choice: TwinChoice, remove: Option<String>) -> Result<(), String> {
    wiping.check()?;
    let conn = state.open()?;
    resolve(&conn, &members, choice, remove.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn merge_identical_twins(app: tauri::AppHandle) -> IpcResult<String> {
    crate::writer::run(&app, "merge_identical_twins", move |app| merge_identical_twins_now(tauri::Manager::state(app), tauri::Manager::state(app))).await
}

pub fn merge_identical_twins_now(state: State<AppState>, wiping: State<crate::wiping::Wiping>) -> Result<String, String> {
    wiping.check()?;
    let conn = state.open()?;
    merge_identical(&conn).map(|n| twins::merged_all_sentence(crate::repo::language(&conn), n)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::events::sessions::{classify, SessionState};
    use moth_core::events::{Attribution, DeviceId, Event, EventId, Fact, Hlc, Payload};
    use std::path::Path;

    fn mem() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn theirs(conn: &Connection, device: &str, appid: &str, start: &str, minutes: f64) -> String {
        theirs_n(conn, device, 1, appid, start, minutes)
    }

    fn theirs_n(conn: &Connection, device: &str, seq: u64, appid: &str, start: &str, minutes: f64) -> String {
        let id = EventId { device: DeviceId::new(device).unwrap(), seq };
        let (source, precision) = classify(None);
        let state = SessionState { appid: appid.into(), start: start.into(), end: Some(start.into()), minutes: Some(minutes), source: None, flagged: false, note: None, edited: false, kind: "auto".into(), place: None, recovered: false, clock_off: None, clock_kept: false };
        let wall_ms = chrono::Utc::now().timestamp_millis() as u64;
        let event = Event { id: id.clone(), hlc: Hlc { wall_ms, counter: 0, device: id.device.clone() }, source, precision, attribution: Attribution::Exact, schema: moth_core::events::CURRENT_SCHEMA, payload: Payload::Fact(Fact::SessionRecorded(state.into())), extra: Default::default(), payload_extra: Default::default() };
        crate::session_events::import(conn, &[event]).unwrap();
        crate::session_events::id_text(&id)
    }

    fn mine(conn: &Connection, appid: &str, start: &str, minutes: f64) {
        repo::append_session(conn, &repo::NewSession { appid, start, end: start, minutes, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: None }).unwrap();
    }

    fn ids(conn: &Connection) -> Vec<String> {
        pending(conn).unwrap().remove(0).members
    }

    #[test]
    fn twins_on_two_linked_copies_are_the_same_game_and_merge_with_the_identical_ones() {
        let conn = mem();
        let tag = uuid::Uuid::new_v4().simple().to_string();
        let (main, copy) = (format!("local:twin-main-{tag}"), format!("gog:twin-copy-{tag}"));
        mine(&conn, &main, "2026-10-01T20:00:00+02:00", 60.0);
        theirs(&conn, "dtheirs", &copy, "2026-10-01T20:00:00+02:00", 60.0);
        assert!(!pending(&conn).unwrap()[0].same_game);
        crate::set_events::put_identity(&conn, &copy, Some(&main)).unwrap();
        let group = pending(&conn).unwrap().remove(0);
        assert!(group.same_game && group.suggest_merge);
        assert_eq!(merge_identical(&conn).unwrap(), 1);
        assert!(pending(&conn).unwrap().is_empty());
    }

    #[test]
    fn equal_starts_from_two_devices_are_one_row_and_keep_both_removes_nothing() {
        let conn = mem();
        mine(&conn, "730", "2026-10-01T20:00:00+02:00", 60.0);
        let other = theirs(&conn, "dtheirs", "730", "2026-10-01T20:00:00+02:00", 60.0);
        let list = view(&conn).unwrap();
        assert_eq!(list.rows.len(), 1);
        assert!(list.rows[0].suggest_merge);
        assert_eq!(list.rows[0].sides.len(), 2);
        resolve(&conn, &ids(&conn), TwinChoice::KeepBoth, None).unwrap();
        assert!(pending(&conn).unwrap().is_empty());
        assert_eq!(repo::load_sessions(&conn).unwrap().len(), 2);
        assert!(resolve(&conn, &[other.clone(), other], TwinChoice::KeepBoth, None).is_err());
    }

    #[test]
    fn merge_removes_the_later_id_through_an_event_and_is_not_asked_again() {
        let conn = mem();
        mine(&conn, "730", "2026-10-01T20:00:00+02:00", 60.0);
        theirs(&conn, "dtheirs", "730", "2026-10-01T20:00:00+02:00", 60.0);
        let mut members = ids(&conn);
        let first = members[0].clone();
        members.reverse();
        resolve(&conn, &members, TwinChoice::Merge, None).unwrap();
        let left: Vec<String> = conn.prepare("SELECT event_id FROM sessions").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(left, [first]);
        assert!(pending(&conn).unwrap().is_empty());
        assert!(crate::session_events::verify(&conn).unwrap().is_empty());
    }

    #[test]
    fn different_places_or_lengths_are_listed_without_a_merge_suggestion() {
        let conn = mem();
        mine(&conn, "730", "2026-10-01T20:00:00+02:00", 60.0);
        theirs(&conn, "dtheirs", "730", "2026-10-01T20:00:00+02:00", 5.0);
        assert!(!pending(&conn).unwrap()[0].suggest_merge);
    }

    #[test]
    fn a_pair_of_different_games_cannot_be_merged_and_says_so() {
        let conn = mem();
        mine(&conn, "730", "2026-10-01T20:00:00+02:00", 60.0);
        theirs(&conn, "dtheirs", "440", "2026-10-01T20:00:00+02:00", 60.0);
        let row = view(&conn).unwrap().rows.remove(0);
        assert!(!row.can_merge && row.remove.is_some());
        assert_eq!(row.keeps.as_deref(), Some("Different games can't be merged."));
        let err = resolve(&conn, &ids(&conn), TwinChoice::Merge, None).unwrap_err();
        assert!(err.to_string().contains("different games"), "{err}");
        resolve(&conn, &ids(&conn), TwinChoice::KeepBoth, None).unwrap();
        assert_eq!(repo::load_sessions(&conn).unwrap().len(), 2);
    }

    #[test]
    fn remove_one_deletes_the_chosen_session_only_for_two_different_games() {
        let conn = mem();
        mine(&conn, "730", "2026-10-01T20:00:00+02:00", 60.0);
        let other = theirs(&conn, "dtheirs", "440", "2026-10-01T20:00:00+02:00", 60.0);
        assert!(resolve(&conn, &ids(&conn), TwinChoice::Remove, None).is_err(), "it must say which");
        assert!(resolve(&conn, &ids(&conn), TwinChoice::Remove, Some("dnobody:1")).is_err());
        resolve(&conn, &ids(&conn), TwinChoice::Remove, Some(&other)).unwrap();
        let left: Vec<String> = conn.prepare("SELECT event_id FROM sessions").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(left.len(), 1);
        assert!(!left.contains(&other));
        assert!(pending(&conn).unwrap().is_empty());
        let same = mem();
        mine(&same, "730", "2026-10-01T20:00:00+02:00", 60.0);
        let twin = theirs(&same, "dtheirs", "730", "2026-10-01T20:00:00+02:00", 60.0);
        assert!(resolve(&same, &ids(&same), TwinChoice::Remove, Some(&twin)).is_err(), "the same game is merged, not removed");
    }

    #[test]
    fn a_removal_travels_to_the_other_device_and_a_restore_that_is_newer_wins() {
        let (a, b) = (mem(), mem());
        mine(&a, "730", "2026-10-01T20:00:00+02:00", 60.0);
        let b_id = theirs(&a, "dbdevice", "440", "2026-10-01T20:00:00+02:00", 60.0);
        resolve(&a, &ids(&a), TwinChoice::Remove, Some(&b_id)).unwrap();
        let events = crate::session_events::load_all(&a).unwrap();
        let sent: Vec<moth_core::events::Event> = events.iter().cloned().collect();
        crate::session_events::import(&b, &sent).unwrap();
        let gone: i64 = b.query_row("SELECT count(*) FROM sessions WHERE event_id = ?1", [&b_id], |r| r.get(0)).unwrap();
        assert_eq!(gone, 0, "the removal reached the other device");
        let target = crate::session_events::parse_id(&b_id).unwrap();
        crate::session_events::emit(&b, Fact::Restored { target: target.clone() }, None).unwrap();
        crate::session_events::refresh(&b, &target, None).unwrap();
        let back: i64 = b.query_row("SELECT count(*) FROM sessions WHERE event_id = ?1", [&b_id], |r| r.get(0)).unwrap();
        assert_eq!(back, 1, "a later restore wins, as with any delete");
    }

    #[test]
    fn three_devices_at_one_moment_are_one_row_and_merge_all_keeps_the_first() {
        let conn = mem();
        mine(&conn, "730", "2026-10-01T20:00:00+02:00", 48.0);
        theirs(&conn, "dtwo", "730", "2026-10-01T20:00:00+02:00", 48.0);
        theirs(&conn, "dthree", "730", "2026-10-01T20:00:00+02:00", 49.0);
        let v = view(&conn).unwrap();
        assert_eq!(v.rows.len(), 1);
        assert_eq!((v.rows[0].sides.len(), v.rows[0].merge_label.as_str(), v.rows[0].keep_label.as_str()), (3, "Merge all into one", "Keep all"));
        let members = ids(&conn);
        resolve(&conn, &members, TwinChoice::Merge, None).unwrap();
        let left: Vec<String> = conn.prepare("SELECT event_id FROM sessions").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(left, [members[0].clone()]);
        assert!(pending(&conn).unwrap().is_empty());
    }

    #[test]
    fn a_stale_choice_about_sessions_that_changed_is_refused() {
        let conn = mem();
        mine(&conn, "730", "2026-10-01T20:00:00+02:00", 60.0);
        theirs(&conn, "dtheirs", "730", "2026-10-01T20:00:00+02:00", 60.0);
        let mut members = ids(&conn);
        resolve(&conn, &members, TwinChoice::KeepBoth, None).unwrap();
        assert!(resolve(&conn, &members, TwinChoice::Merge, None).is_err());
        members.push("dx:9".into());
        assert!(resolve(&conn, &members, TwinChoice::KeepBoth, None).is_err());
    }

    #[test]
    fn merge_all_merges_every_identical_pair_in_one_go_and_leaves_the_others() {
        let conn = mem();
        for day in 1..=30 {
            let start = format!("2026-09-{day:02}T20:00:00+02:00");
            mine(&conn, "730", &start, 60.0);
            theirs_n(&conn, "dtheirs", day, "730", &start, 60.0);
        }
        mine(&conn, "440", "2026-10-01T20:00:00+02:00", 60.0);
        theirs_n(&conn, "dtheirs", 99, "440", "2026-10-01T20:00:00+02:00", 5.0);
        let view = view(&conn).unwrap();
        assert_eq!(view.rows.len(), 31);
        assert_eq!(view.merge_all.as_deref(), Some("Merge all that look identical (30)"));
        assert_eq!(merge_identical(&conn).unwrap(), 30);
        let left = pending(&conn).unwrap();
        assert_eq!(left.len(), 1, "the pair that differs is still waiting");
        assert_eq!(repo::load_sessions(&conn).unwrap().len(), 32);
        assert_eq!(merge_identical(&conn).unwrap(), 0);
        assert!(crate::session_events::verify(&conn).unwrap().is_empty());
    }
}
