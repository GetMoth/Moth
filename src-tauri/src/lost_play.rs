//! Play Moth lost track of, and what becomes of it. See src-tauri/README.md "Missed play".

use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, Duration, FixedOffset, Local, Offset, TimeZone, Utc};
use rusqlite::{params, Connection};
use serde_json::json;

use moth_core::choice_words::{self, Copy};
use moth_core::choices::{game_scope, ChoiceKind, ChoiceQuestion};
use moth_core::i18n::{tr, Lang};
use moth_core::live::Ended;
use moth_core::lost_play::{self, Bound, LostPlay, Standing};
use moth_core::placement::Delta;

use crate::choice::questions::{self as choice_questions, Answered};

use crate::placement::SESSION_SOURCE as STORE_HOURS_SOURCE;
const SAME_START_SECS: i64 = 60;

pub struct Mark {
    pub play: LostPlay,
    pub standing: Standing,
    pub closed_at: Option<DateTime<FixedOffset>>,
    pub chosen: Option<String>,
}

fn stamp(text: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(text).ok()
}

pub fn load(conn: &Connection) -> Result<Vec<Mark>> {
    let mut stmt = conn.prepare("SELECT id, appid, start, noticed, standing, closed_at, chosen FROM lost_play ORDER BY id")?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, Option<String>>(5)?, r.get::<_, Option<String>>(6)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let total = rows.len();
    let marks: Vec<Mark> = rows
        .into_iter()
        .filter_map(|(id, appid, start, noticed, standing, closed_at, chosen)| {
            let play = LostPlay { id, appid, start: stamp(&start)?, noticed: stamp(&noticed)? };
            Some(Mark { play, standing: Standing::from_key(&standing)?, closed_at: closed_at.as_deref().and_then(stamp), chosen })
        })
        .collect();
    if total > marks.len() {
        log::warn!("lost play: {} unreadable marks left out", total - marks.len());
    }
    Ok(marks)
}

fn root(links: &HashMap<String, String>, appid: &str) -> String {
    moth_core::same_game::identity_root(links, appid).unwrap_or_else(|| appid.to_string())
}

/// Every copy of the game `appid` is a copy of, itself included.
fn family(links: &HashMap<String, String>, appid: &str) -> Vec<String> {
    let top = root(links, appid);
    let mut copies: Vec<String> = links.keys().filter(|a| root(links, a) == top).cloned().collect();
    copies.extend([top, appid.to_string()]);
    copies.sort();
    copies.dedup();
    copies
}

fn supplies_hours(copies: &[String]) -> bool {
    copies.iter().any(|a| moth_core::recon::is_checked(a, 1))
}

/// Keeps a mark for a session recovery had to end at nothing, because Moth saw less than a minute of the game run, if any.
pub fn record(conn: &Connection, ended: &Ended, now: DateTime<Utc>) -> Result<bool> {
    if !ended.source.follows_process() || ended.kept || (now - ended.start).num_seconds() < SAME_START_SECS {
        return Ok(false);
    }
    let copies = family(&crate::repo::load_identities(conn)?, &ended.appid);
    let standing = if supplies_hours(&copies) { Standing::Waiting } else { Standing::NoHours };
    let closed_at = (standing == Standing::NoHours).then(|| now.to_rfc3339());
    conn.execute(
        "INSERT INTO lost_play (appid, start, noticed, standing, closed_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![ended.appid, ended.start.to_rfc3339(), now.to_rfc3339(), standing.key(), closed_at],
    )?;
    Ok(true)
}

fn copy_key(d: &Delta) -> String {
    format!("{}|{}", d.account, d.appid)
}

fn local_day<Tz: TimeZone>(tz: &Tz, at: DateTime<FixedOffset>) -> chrono::NaiveDate {
    at.with_timezone(&tz.offset_from_utc_datetime(&at.naive_utc()).fix()).date_naive()
}

fn candidates<'a, Tz: TimeZone>(mark: &Mark, pending: &'a [Delta], links: &HashMap<String, String>, tz: &Tz) -> Vec<&'a Delta> {
    let copies = family(links, &mark.play.appid);
    let day = local_day(tz, mark.play.start);
    pending.iter().filter(|d| copies.contains(&d.appid) && moth_core::recon::is_checked(&d.appid, 1) && lost_play::could_supply(d, day)).collect()
}

fn remembered(conn: &Connection, appid: &str, links: &HashMap<String, String>) -> Result<Option<String>> {
    Ok(crate::choice::rules::resolve(conn, ChoiceKind::LostPlayCopy, &[game_scope(&root(links, appid))])?.map(|r| r.choice))
}

fn live_marks(conn: &Connection, now: DateTime<Utc>) -> Result<Vec<Mark>> {
    let now = now.fixed_offset();
    Ok(load(conn)?.into_iter().filter(|m| m.standing == Standing::Waiting && !m.play.expired(now)).collect())
}

/// The lost sessions that have exactly one copy to take their hours from, or the one the person chose
/// when several could.
pub fn bind<Tz: TimeZone>(conn: &Connection, pending: &[Delta], tz: &Tz, now: DateTime<Utc>) -> Result<Vec<Bound>> {
    let marks = live_marks(conn, now)?;
    if marks.is_empty() {
        return Ok(vec![]);
    }
    let links = crate::repo::load_identities(conn)?;
    let mut bound = Vec::new();
    for mark in &marks {
        let found = candidates(mark, pending, &links, tz);
        let delta = match found.as_slice() {
            [] => continue,
            [only] => {
                let named = match &mark.chosen {
                    Some(c) => Some(c.clone()),
                    None => remembered(conn, &mark.play.appid, &links)?,
                };
                named.is_none_or(|c| c == copy_key(only)).then_some(*only)
            }
            many => {
                let chosen = mark.chosen.clone().filter(|c| many.iter().any(|d| copy_key(d) == *c));
                let choice = match chosen {
                    Some(c) => Some(c),
                    None => remembered(conn, &mark.play.appid, &links)?,
                };
                choice.and_then(|c| many.iter().copied().find(|d| copy_key(d) == c))
            }
        };
        if let Some(d) = delta {
            bound.push(Bound { delta_id: d.id(), start: mark.play.start, noticed: mark.play.noticed });
        }
    }
    Ok(bound)
}

/// "Thu 14 Aug, 20:15" in `lang`.
fn when_label<Tz: TimeZone>(lang: Lang, tz: &Tz, at: DateTime<FixedOffset>) -> String {
    use chrono::Datelike;
    let local = at.with_timezone(&tz.offset_from_utc_datetime(&at.naive_utc()).fix()).naive_local();
    moth_core::i18n::tr_with(lang, "{}, {}", &[&moth_core::i18n::day_phrase_dow(lang, local.date(), local.date().year()), &local.format("%H:%M").to_string()])
}

/// The plain notices in the reader's language, newest last.
pub fn notes<Tz: TimeZone>(conn: &Connection, tz: &Tz) -> Result<Vec<String>> {
    let lang = crate::repo::language(conn);
    load(conn)?
        .into_iter()
        .map(|m| {
            let name = crate::repo::game_name(conn, &m.play.appid).unwrap_or_else(|_| m.play.appid.clone());
            Ok(lost_play::note(lang, m.standing, &name, &when_label(lang, tz, m.play.start), m.play.window_minutes()))
        })
        .collect()
}

fn question_id(mark: i64) -> String {
    format!("{}:{mark}", ChoiceKind::LostPlayCopy.key())
}

fn ask(conn: &Connection, mark: &Mark, found: &[&Delta], now: DateTime<Utc>) -> Result<()> {
    let links = crate::repo::load_identities(conn)?;
    let copies: Vec<serde_json::Value> = found.iter().map(|d| json!([copy_key(d), d.store, d.minutes])).collect();
    let context = json!({"mark": mark.play.id, "appid": mark.play.appid, "start": mark.play.start.to_rfc3339(), "scope": game_scope(&root(&links, &mark.play.appid)), "copies": copies});
    let question = reworded(conn, crate::repo::language(conn), &question_id(mark.play.id), &context).ok_or_else(|| anyhow::anyhow!("the question context could not be read"))?;
    choice_questions::raise(conn, &question, &context, now)?;
    conn.execute("UPDATE choice_questions SET question = ?1, context = ?3 WHERE id = ?2", params![serde_json::to_string(&question)?, question.id, context.to_string()])?;
    Ok(())
}

/// The stored question worded again in `lang`; `None` for a row raised before the context carried the copies.
pub fn reworded(conn: &Connection, lang: Lang, id: &str, context: &serde_json::Value) -> Option<ChoiceQuestion> {
    let appid = context["appid"].as_str()?;
    let name = crate::repo::game_name(conn, appid).unwrap_or_else(|_| appid.to_string());
    let when = when_label(lang, &Local, DateTime::parse_from_rfc3339(context["start"].as_str()?).ok()?);
    let rows = context["copies"].as_array()?;
    let copies: Vec<Copy> = rows.iter().map(|c| Some(Copy { id: c[0].as_str()?, store: c[1].as_str()?, minutes: c[2].as_f64()? })).collect::<Option<_>>()?;
    Some(choice_words::lost_copy(lang, id, context["scope"].as_str()?, &name, &when, &copies))
}

pub fn apply(conn: &Connection, answered: &Answered) -> Result<String> {
    if let Some(mark) = answered.context["mark"].as_i64() {
        conn.execute("UPDATE lost_play SET chosen = ?1 WHERE id = ?2", params![answered.option, mark])?;
    }
    Ok(tr(crate::repo::language(conn), "Noted. Moth will use that copy's hours."))
}

/// Closes the marks that waited too long, forgets old notices and the marks a placed answer used, and asks
/// about the ones that more than one copy could supply.
pub fn settle(conn: &Connection, now: DateTime<Utc>) -> Result<()> {
    if !conn.query_row("SELECT EXISTS (SELECT 1 FROM lost_play)", [], |r| r.get::<_, bool>(0))? {
        return Ok(());
    }
    let links = crate::repo::load_identities(conn)?;
    let sessions = crate::repo::load_sessions(conn)?;
    crate::db::write(conn, |tx| {
        for mark in load(tx)? {
            let fixed = now.fixed_offset();
            let copies = family(&links, &mark.play.appid);
            let used = mark.standing == Standing::Waiting
                && sessions.iter().any(|s| s.source.as_deref() == Some(STORE_HOURS_SOURCE) && copies.contains(&s.appid) && stamp(&s.start).is_some_and(|t| (t - mark.play.start).num_seconds().abs() < SAME_START_SECS));
            let forgotten = mark.closed_at.is_some_and(|c| fixed - c >= Duration::days(lost_play::NOTE_KEEP_DAYS));
            if used || forgotten {
                tx.execute("DELETE FROM lost_play WHERE id = ?1", [mark.play.id])?;
            } else if mark.standing == Standing::Waiting && mark.play.expired(fixed) {
                tx.execute("UPDATE lost_play SET standing = ?1, closed_at = ?2 WHERE id = ?3", params![Standing::Expired.key(), now.to_rfc3339(), mark.play.id])?;
            }
        }
        anyhow::Ok(())
    })?;
    let loaded = crate::placement::Loaded::load(conn)?;
    let pending = loaded.pending();
    let mut asked = Vec::new();
    for mark in live_marks(conn, now)? {
        let found = candidates(&mark, &pending, &links, &Local);
        let among = |c: &String| found.iter().any(|d| copy_key(d) == *c);
        if found.len() > 1 && mark.chosen.as_ref().is_none_or(|c| !among(c)) && remembered(conn, &mark.play.appid, &links)?.is_none_or(|c| !among(&c)) {
            ask(conn, &mark, &found, now)?;
            asked.push(question_id(mark.play.id));
        }
    }
    choice_questions::withdraw_kind_not_in(conn, ChoiceKind::LostPlayCopy, &asked)
}

pub fn settle_or_warn(conn: &Connection, now: DateTime<Utc>) {
    if let Err(e) = settle(conn, now) {
        log::warn!("lost play was not settled: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::Loaded;
    use moth_core::placement as core_placement;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn at(secs: i64) -> DateTime<Utc> {
        static BASE: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
        DateTime::from_timestamp(*BASE.get_or_init(|| Utc::now().timestamp() - 10 * 3600) + secs, 0).unwrap()
    }

    fn scratch() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("moth-lost-{}", uuid::Uuid::new_v4().simple()))
    }

    fn stamp_of(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().with_timezone(&Utc)
    }

    fn steam_hours(conn: &Connection, last: i64) {
        let uuid = crate::repo::current_user(conn).unwrap();
        conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', 'acct')", [uuid]).unwrap();
        for (day, minutes) in [("2026-08-12", 600), ("2026-08-14", 600), ("2026-08-24", last)] {
            conn.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('acct', ?1, ?2)", params![day, minutes]).unwrap();
            conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('acct', ?1, '100', ?2)", params![day, minutes]).unwrap();
        }
    }

    fn xbox_hours(conn: &Connection, last: i64) {
        crate::key_connector::link_account(conn, moth_core::stores::Store::Xbox, "2533").unwrap();
        for (day, minutes) in [("2026-08-12", 300), ("2026-08-14", 300), ("2026-08-24", last)] {
            conn.execute("INSERT INTO library_snapshots (store_account, at, total_minutes) VALUES ('xbox:2533', ?1, ?2)", params![day, minutes]).unwrap();
            conn.execute("INSERT INTO library_snapshot_games (store_account, at, appid, minutes) VALUES ('xbox:2533', ?1, 'xbox:1001', ?2)", params![day, minutes]).unwrap();
        }
    }

    fn mark(conn: &Connection, appid: &str, start: &str, noticed: &str) {
        conn.execute("INSERT INTO lost_play (appid, start, noticed, standing) VALUES (?1, ?2, ?3, 'waiting')", params![appid, start, noticed]).unwrap();
    }

    fn first_day(loaded: &Loaded, now: &str) -> Vec<moth_core::placement::PlacementDayInput> {
        let delta = loaded.pending().remove(0);
        loaded.with_context_at(&Utc, stamp_of(now).fixed_offset(), |ctx| core_placement::suggested_days(&delta, ctx))
    }

    #[test]
    fn the_start_of_a_lost_session_reads_as_a_date_in_its_sentence() {
        let start = DateTime::parse_from_rfc3339("2026-08-14T20:15:00+00:00").unwrap();
        assert_eq!(when_label(Lang::German, &Utc, start), "am Fr 14. Aug, 20:15");
        assert_eq!(when_label(Lang::Latvian, &Utc, start), "Pk 14. august\u{101}, 20:15");
        assert_eq!(when_label(Lang::Estonian, &Utc, start), "R 14. augustil, 20:15");
        assert_eq!(when_label(Lang::English, &Utc, start), "Fri 14 Aug, 20:15");
    }

    #[test]
    fn a_game_that_closed_while_the_watcher_was_down_is_kept_as_a_mark_not_a_session() {
        let c = conn();
        let dir = scratch();
        crate::live::with_state(&c, |s| drop(s.start_launched("100", at(0), "s1".into()))).unwrap();
        crate::live::recover_after_crash_with(&c, &dir, Vec::new, at(3 * 3600), Some(at(-60))).unwrap();
        let marks = load(&c).unwrap();
        assert_eq!(marks.len(), 1);
        assert_eq!((marks[0].play.appid.as_str(), marks[0].standing, marks[0].play.start.to_utc(), marks[0].play.noticed.to_utc()), ("100", Standing::Waiting, at(0), at(3 * 3600)));
        assert!(crate::repo::load_sessions(&c).unwrap().is_empty());
        assert!(notes(&c, &Utc).unwrap()[0].contains("lost track of a 100 session"));
    }

    #[test]
    fn a_store_without_play_time_gets_the_notice_to_add_it_by_hand_and_no_waiting() {
        let c = conn();
        let dir = scratch();
        crate::live::with_state(&c, |s| drop(s.start_launched("gog:1", at(0), "s1".into()))).unwrap();
        crate::live::recover_after_crash_with(&c, &dir, Vec::new, at(3600), Some(at(-60))).unwrap();
        let marks = load(&c).unwrap();
        assert_eq!((marks[0].standing, marks[0].closed_at.is_some()), (Standing::NoHours, true));
        assert!(notes(&c, &Utc).unwrap()[0].contains("by hand"));
        assert!(bind(&c, &[], &Utc, at(3600)).unwrap().is_empty());
    }

    #[test]
    fn a_session_the_watcher_did_see_or_one_that_just_started_leaves_no_mark() {
        let c = conn();
        let dir = scratch();
        crate::live::with_state(&c, |s| drop(s.start_launched("100", at(0), "s1".into()))).unwrap();
        crate::live::recover_after_crash_with(&c, &dir, Vec::new, at(3 * 3600), Some(at(1800))).unwrap();
        assert_eq!(crate::repo::load_sessions(&c).unwrap().len(), 1);
        crate::live::with_state(&c, |s| drop(s.start_launched("100", at(4 * 3600), "s2".into()))).unwrap();
        crate::live::recover_after_crash_with(&c, &dir, Vec::new, at(4 * 3600 + 30), Some(at(4 * 3600 - 60))).unwrap();
        assert!(load(&c).unwrap().is_empty());
    }

    #[test]
    fn the_stores_extra_hours_pre_fill_the_question_at_the_lost_start_and_never_past_what_it_allows() {
        let c = conn();
        steam_hours(&c, 645);
        mark(&c, "100", "2026-08-20T19:10:00+00:00", "2026-08-20T21:00:00+00:00");
        let loaded = Loaded::load_at(&c, &Utc, stamp_of("2026-08-25T12:00:00+00:00")).unwrap();
        let days = first_day(&loaded, "2026-08-25T12:00:00+00:00");
        assert_eq!(days.len(), 1);
        assert_eq!((days[0].date.as_str(), days[0].start_time.as_str(), days[0].minutes), ("2026-08-20", "19:10", 45));
        let unmarked = Loaded::load_at(&c, &Utc, stamp_of("2026-09-25T12:00:00+00:00")).unwrap();
        assert!(unmarked.lost.is_empty(), "an expired mark is not used");
        c.execute("UPDATE lost_play SET start = '2026-08-30T19:10:00+00:00', noticed = '2026-08-30T21:00:00+00:00'", []).unwrap();
        let later = Loaded::load_at(&c, &Utc, stamp_of("2026-08-31T12:00:00+00:00")).unwrap();
        assert!(later.lost.is_empty(), "a mark outside the interval the store reported is not used");
    }

    #[test]
    fn a_store_that_reports_nothing_in_seven_days_closes_the_mark_with_a_notice_that_goes_later() {
        let c = conn();
        mark(&c, "100", "2026-08-20T19:10:00+00:00", "2026-08-20T21:00:00+00:00");
        settle(&c, stamp_of("2026-08-26T12:00:00+00:00")).unwrap();
        assert_eq!(load(&c).unwrap()[0].standing, Standing::Waiting);
        settle(&c, stamp_of("2026-08-27T21:00:00+00:00")).unwrap();
        assert_eq!(load(&c).unwrap()[0].standing, Standing::Expired);
        assert!(notes(&c, &Utc).unwrap()[0].contains("stopped waiting"));
        settle(&c, stamp_of("2026-09-03T21:00:01+00:00")).unwrap();
        assert!(load(&c).unwrap().is_empty());
    }

    #[test]
    fn placing_the_hours_uses_the_mark_up() {
        let c = conn();
        steam_hours(&c, 645);
        mark(&c, "100", "2026-08-20T19:10:00+00:00", "2026-08-20T21:00:00+00:00");
        c.execute("INSERT INTO sessions (appid, start, end, minutes, source, kind) VALUES ('100', '2026-08-20T19:10:00+00:00', '2026-08-20T19:55:00+00:00', 45.0, 'store-hours', 'untracked')", []).unwrap();
        settle(&c, stamp_of("2026-08-25T12:00:00+00:00")).unwrap();
        assert!(load(&c).unwrap().is_empty());
    }

    #[test]
    fn when_two_copies_could_supply_the_hours_it_asks_and_the_answer_or_a_remembered_rule_picks() {
        let c = conn();
        steam_hours(&c, 645);
        xbox_hours(&c, 345);
        crate::set_events::put_identity(&c, "xbox:1001", Some("100")).unwrap();
        mark(&c, "100", "2026-08-20T19:10:00+00:00", "2026-08-20T21:00:00+00:00");
        let now = stamp_of("2026-08-25T12:00:00+00:00");
        assert!(Loaded::load_at(&c, &Utc, now).unwrap().lost.is_empty(), "nothing is guessed");
        let pending = choice_questions::pending(&c).unwrap();
        assert!(pending.items.is_empty());
        let loaded = Loaded::load(&c).unwrap();
        assert_eq!(loaded.pending().len(), 2);
        let (marks, pending, identities) = (load(&c).unwrap(), loaded.pending(), crate::repo::load_identities(&c).unwrap());
        let found = candidates(&marks[0], &pending, &identities, &Utc);
        assert_eq!(found.len(), 2);
        settle(&c, now).unwrap();
        let asked = choice_questions::pending(&c).unwrap();
        assert_eq!(asked.items.len(), 1);
        let answered = choice_questions::answer(&c, &question_id(1), "xbox:2533|xbox:1001", None).unwrap();
        apply(&c, &answered).unwrap();
        let bound = Loaded::load_at(&c, &Utc, now).unwrap().lost;
        assert_eq!(bound.len(), 1);
        assert!(bound[0].delta_id.starts_with("xbox:2533|xbox:1001|"));
        c.execute("UPDATE lost_play SET chosen = NULL", []).unwrap();
        crate::choice::rules::remember(&c, ChoiceKind::LostPlayCopy, &game_scope("100"), "acct|100").unwrap();
        let by_rule = Loaded::load_at(&c, &Utc, now).unwrap().lost;
        assert!(by_rule[0].delta_id.starts_with("acct|100|"));
        settle(&c, now).unwrap();
        assert!(choice_questions::pending(&c).unwrap().items.is_empty());
    }

    #[test]
    fn an_answer_for_a_copy_that_is_gone_asks_again_with_the_copies_there_now_and_two_copies_of_one_account_differ() {
        let c = conn();
        steam_hours(&c, 645);
        xbox_hours(&c, 345);
        crate::set_events::put_identity(&c, "xbox:1001", Some("100")).unwrap();
        mark(&c, "100", "2026-08-20T19:10:00+00:00", "2026-08-20T21:00:00+00:00");
        let now = stamp_of("2026-08-25T12:00:00+00:00");
        settle(&c, now).unwrap();
        let first = choice_questions::pending(&c).unwrap().items.remove(0);
        let ids: Vec<_> = first.options.iter().map(|o| o.id.clone()).collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.iter().all(|i| i.contains('|')));
        c.execute("UPDATE lost_play SET chosen = 'gone|999'", []).unwrap();
        assert!(Loaded::load_at(&c, &Utc, now).unwrap().lost.is_empty());
        settle(&c, now).unwrap();
        assert_eq!(choice_questions::pending(&c).unwrap().items.len(), 1);
    }

    #[test]
    fn a_run_seen_for_less_than_a_minute_before_the_watcher_went_away_is_still_kept_as_a_mark() {
        let c = conn();
        crate::live::with_state(&c, |s| drop(s.start_launched("100", at(0), "s1".into()))).unwrap();
        crate::live::recover_after_crash_with(&c, &scratch(), Vec::new, at(3600), Some(at(30))).unwrap();
        assert_eq!(load(&c).unwrap().len(), 1);
        assert!(crate::repo::load_sessions(&c).unwrap().is_empty());
    }

    #[test]
    fn a_lone_copy_left_is_not_used_when_the_person_named_another_for_the_session() {
        let c = conn();
        steam_hours(&c, 645);
        xbox_hours(&c, 345);
        crate::set_events::put_identity(&c, "xbox:1001", Some("100")).unwrap();
        mark(&c, "100", "2026-08-20T19:10:00+00:00", "2026-08-20T21:00:00+00:00");
        c.execute("UPDATE lost_play SET chosen = 'xbox:2533|xbox:1001'", []).unwrap();
        let now = stamp_of("2026-08-25T12:00:00+00:00");
        assert_eq!(Loaded::load_at(&c, &Utc, now).unwrap().lost.len(), 1);
        c.execute("DELETE FROM library_snapshot_games WHERE appid = 'xbox:1001'", []).unwrap();
        assert!(Loaded::load_at(&c, &Utc, now).unwrap().lost.is_empty());
    }

    #[test]
    fn a_lone_copy_left_is_not_used_when_a_remembered_rule_names_another() {
        let c = conn();
        steam_hours(&c, 645);
        xbox_hours(&c, 345);
        crate::set_events::put_identity(&c, "xbox:1001", Some("100")).unwrap();
        mark(&c, "100", "2026-08-20T19:10:00+00:00", "2026-08-20T21:00:00+00:00");
        crate::choice::rules::remember(&c, ChoiceKind::LostPlayCopy, &game_scope("100"), "acct|100").unwrap();
        let now = stamp_of("2026-08-25T12:00:00+00:00");
        assert!(Loaded::load_at(&c, &Utc, now).unwrap().lost[0].delta_id.starts_with("acct|100|"));
        c.execute("DELETE FROM library_snapshot_games WHERE appid = '100'", []).unwrap();
        assert!(Loaded::load_at(&c, &Utc, now).unwrap().lost.is_empty());
    }
}
