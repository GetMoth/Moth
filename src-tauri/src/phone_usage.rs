use std::collections::BTreeMap;

use anyhow::Result;
use moth_core::phone_usage::{fold, UsageEvent};
use rusqlite::{params, Connection, OptionalExtension};

use crate::{repo, session_events};

pub const SOURCE: &str = "android_usage";
pub const DEVICE: &str = moth_core::devices::PHONE;

/// Where the phone's foreground events come from. The Android plugin implements it; tests use a fake.
pub trait UsageProvider {
    fn events(&self, since_ms: i64, until_ms: i64) -> Result<Vec<UsageEvent>>;
    /// Told after an import was recorded: events before `before_ms` will not be asked for again.
    fn acknowledge(&self, _before_ms: i64) {}
    /// The phone's own per-package foreground totals by interval kind (`yearly`, `monthly`, ...), for the packages asked about.
    fn foreground_totals(&self) -> Result<Vec<ForegroundTotal>> {
        Ok(Vec::new())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundTotal {
    pub package: String,
    pub interval: String,
    pub ms: i64,
}

/// Hours the phone has for a game from before Moth recorded it: the largest total any interval kind holds for each of
/// its packages (a coarser interval keeps more history), summed, minus what Moth recorded itself; `None` when the
/// phone reported nothing for these packages or nothing is left over. See src-tauri/README.md "Phone play and totals".
pub fn baseline_hours(totals: &[ForegroundTotal], packages: &[&String], recorded_minutes: f64) -> Option<f64> {
    let mut best: BTreeMap<&str, i64> = BTreeMap::new();
    for t in totals.iter().filter(|t| t.ms > 0 && packages.iter().any(|p| **p == t.package)) {
        let e = best.entry(t.package.as_str()).or_insert(0);
        *e = (*e).max(t.ms);
    }
    if best.is_empty() {
        return None;
    }
    let hours = best.values().sum::<i64>() as f64 / 3_600_000.0 - recorded_minutes.max(0.0) / 60.0;
    (hours > 0.0 && moth_core::data_io::hours_ok(hours)).then_some(hours)
}

/// Gives each mapped game that has no number yet its before-Moth baseline (an `imported_hours` row with source
/// `phone`, so it syncs like the other hours). Written once; a game that already has an imported number keeps it.
pub fn record_baselines(conn: &Connection, provider: &dyn UsageProvider, packages: &BTreeMap<String, String>, today: &str) -> Result<usize> {
    let uuid = repo::current_user(conn)?;
    let have = crate::imported_hours::load_by_appid(conn, &uuid)?;
    let waiting: BTreeMap<&String, Vec<&String>> = packages.iter().filter(|(_, appid)| !have.contains_key(*appid)).fold(BTreeMap::new(), |mut m, (p, a)| {
        m.entry(a).or_default().push(p);
        m
    });
    if waiting.is_empty() {
        return Ok(0);
    }
    let totals = provider.foreground_totals()?;
    let mut written = 0;
    for (appid, own) in waiting {
        let recorded: f64 = conn.query_row("SELECT coalesce(sum(minutes), 0) FROM sessions WHERE source = ?1 AND appid = ?2", params![SOURCE, appid], |r| r.get(0))?;
        let Some(hours) = baseline_hours(&totals, &own, recorded) else { continue };
        let row = crate::imported_hours::ImportedRow { appid: appid.clone(), hours: (hours * 100.0).round() / 100.0, source: crate::imported_hours::PHONE_SOURCE.into(), imported_at: today.into() };
        crate::imported_hours::upsert(conn, &uuid, &row)?;
        written += 1;
    }
    log::info!("usage baselines written={written} packages_asked={}", packages.len());
    Ok(written)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub added: usize,
    pub next_since_ms: i64,
}

/// The packages whose usage is read, each with the game it counts for.
pub fn mapped_packages(conn: &Connection) -> Result<BTreeMap<String, String>> {
    let mut stmt = conn.prepare("SELECT package, appid FROM phone_games")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The package Play opens for a game, with the game it is mapped to: the clicked copy's own package, else the
/// package of another copy of the same game (`copies`), so the usage import counts the hours under that game once.
pub fn package_for(mapped: &BTreeMap<String, String>, copies: &[String], appid: &str) -> Option<(String, String)> {
    let own = mapped.iter().find(|(_, a)| a.as_str() == appid);
    let other = || mapped.iter().find(|(_, a)| copies.contains(a));
    own.or_else(other).map(|(p, a)| (p.clone(), a.clone()))
}

/// Maps a package to a game; the package must look like an Android package name and the game must exist.
pub fn map_package(conn: &Connection, package: &str, appid: &str) -> Result<()> {
    if !valid_package(package) {
        anyhow::bail!("not an Android package name");
    }
    let known: i64 = conn.query_row("SELECT count(*) FROM (SELECT appid FROM owned_games UNION SELECT appid FROM local_games WHERE appid = ?1 UNION SELECT appid FROM shared_games WHERE appid = ?1) WHERE appid = ?1", [appid], |r| r.get(0))?;
    if known == 0 {
        anyhow::bail!("unknown game");
    }
    conn.execute("INSERT INTO phone_games (package, appid) VALUES (?1, ?2) ON CONFLICT(package) DO UPDATE SET appid = excluded.appid", params![package, appid])?;
    Ok(())
}

pub fn unmap_package(conn: &Connection, package: &str) -> Result<()> {
    conn.execute("DELETE FROM phone_games WHERE package = ?1", [package])?;
    Ok(())
}

pub(crate) fn valid_package(p: &str) -> bool {
    p.len() <= 255 && p.contains('.') && p.split('.').all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// The phone's zone: the offset in force at an instant, and the offset a wall-clock time was written at.
pub trait Zone {
    fn offset_at(&self, ms: i64) -> i32;
    /// The offset for a wall-clock time (the earlier instant when it happens twice); `None` when it never happened.
    fn offset_for_local(&self, local: &chrono::NaiveDateTime) -> Option<i32>;
}

/// A zone that never changes offset (seconds east of UTC).
impl Zone for i32 {
    fn offset_at(&self, _: i64) -> i32 {
        *self
    }
    fn offset_for_local(&self, _: &chrono::NaiveDateTime) -> Option<i32> {
        Some(*self)
    }
}

/// The device's own zone, daylight saving included.
pub struct SystemZone;

impl Zone for SystemZone {
    fn offset_at(&self, ms: i64) -> i32 {
        use chrono::{Offset, TimeZone};
        chrono::Local.timestamp_millis_opt(ms).single().map_or(0, |t| t.offset().fix().local_minus_utc())
    }
    fn offset_for_local(&self, local: &chrono::NaiveDateTime) -> Option<i32> {
        use chrono::{Offset, TimeZone};
        chrono::Local.from_local_datetime(local).earliest().map(|t| t.offset().fix().local_minus_utc())
    }
}

/// An RFC 3339 stamp of the instant at the offset in force then, which is what the session list reads.
fn stamp(ms: i64, zone: &dyn Zone) -> String {
    use chrono::TimeZone;
    let offset = chrono::FixedOffset::east_opt(zone.offset_at(ms)).unwrap_or_else(|| chrono::FixedOffset::east_opt(0).unwrap());
    offset.timestamp_millis_opt(ms).single().unwrap_or_default().to_rfc3339()
}

struct Known {
    row_id: i64,
    end_ms: Option<i64>,
    edited: bool,
}

/// Phone sessions already recorded, by game and start instant.
fn known_sessions(conn: &Connection) -> Result<BTreeMap<(String, i64), Known>> {
    let mut stmt = conn.prepare("SELECT id, appid, start, end, edited FROM sessions WHERE source = ?1")?;
    let rows = stmt.query_map([SOURCE], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, bool>(4)?)))?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (row_id, appid, start, end, edited) = row?;
        let Some(start) = crate::dateutil::try_parse_dt(&start) else { continue };
        let end_ms = end.as_deref().and_then(crate::dateutil::try_parse_dt).map(|e| e.timestamp_millis());
        out.insert((appid, start.timestamp_millis()), Known { row_id, end_ms, edited });
    }
    Ok(out)
}

/// Sessions of other sources per game as `(start, end)` instants, with the session running now as an unfinished one.
type Spans = Vec<(i64, Option<i64>)>;

fn recorded_elsewhere(conn: &Connection) -> Result<BTreeMap<String, Spans>> {
    let mut stmt = conn.prepare("SELECT appid, start, end FROM sessions WHERE source IS NOT ?1 AND coalesce(source, '') NOT IN ('store-hours', 'store-check')")?;
    let rows = stmt.query_map([SOURCE], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
    let mut out: BTreeMap<String, Spans> = BTreeMap::new();
    for row in rows {
        let (appid, start, end) = row?;
        let Some(start) = crate::dateutil::try_parse_dt(&start) else { continue };
        let Some(end) = end.as_deref().and_then(crate::dateutil::try_parse_dt) else { continue };
        out.entry(appid).or_default().push((start.timestamp_millis(), Some(end.timestamp_millis())));
    }
    if let Some(live) = crate::live::read_state(conn)?.live {
        out.entry(live.appid).or_default().push((live.start.timestamp_millis(), None));
    }
    Ok(out)
}

const NAIVE: &str = "%Y-%m-%dT%H:%M:%S";

/// Older versions wrote phone sessions as a bare local time, which the session list cannot read.
/// Rewrites each such row to an RFC 3339 stamp (through an amendment, so synced devices get it too).
/// Only rows this install wrote are touched; another phone's rows were stamped in its own zone.
pub fn repair_naive_stamps(conn: &Connection, zone: &dyn Zone) -> Result<usize> {
    let mut mine = vec![session_events::device_id(conn)?.as_str().to_string()];
    mine.extend(session_events::existing_prelog_stream(conn)?.map(|d| d.as_str().to_string()));
    let mut stmt = conn.prepare("SELECT id, start, end, event_id FROM sessions WHERE source = ?1")?;
    let rows = stmt.query_map([SOURCE], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);
    let rows = rows.into_iter().filter(|(.., event)| event.as_deref().is_none_or(|e| e.rsplit_once(':').is_some_and(|(device, _)| mine.iter().any(|m| m == device)))).map(|(id, start, end, _)| (id, start, end));
    let to_stamp = |text: &str| -> Option<String> {
        let local = chrono::NaiveDateTime::parse_from_str(text, NAIVE).ok()?;
        let offset = zone.offset_for_local(&local)?;
        let ms = local.and_utc().timestamp_millis() - i64::from(offset) * 1000;
        Some(stamp(ms, zone))
    };
    let mut fixed = 0;
    for (id, start, end) in rows {
        let (new_start, new_end) = (to_stamp(&start), end.as_deref().and_then(to_stamp));
        if new_start.is_none() && new_end.is_none() {
            continue;
        }
        session_events::amend(conn, id, |p| {
            p.start = new_start;
            p.end = new_end;
        })?;
        fixed += 1;
    }
    if fixed > 0 {
        log::info!("usage repaired naive_stamps={fixed}");
    }
    Ok(fixed)
}

/// Reads events since the last cursor, keeps only packages mapped to a game, and records each finished
/// session once. `packages` maps an Android package to an appid; it is also the only list of apps whose
/// events are looked at.
pub fn import(conn: &Connection, provider: &dyn UsageProvider, packages: &BTreeMap<String, String>, since_ms: i64, until_ms: i64, zone: &dyn Zone) -> Result<Imported> {
    let events = provider.events(since_ms, until_ms)?;
    let folded = fold(&events, &|p| packages.contains_key(p), until_ms);
    let kept = events.iter().filter(|e| packages.contains_key(&e.package)).count();
    log::info!("usage read since_ms={since_ms} until_ms={until_ms} read={} kept={kept} dropped={} oldest_ms={}", events.len(), events.len() - kept, events.iter().map(|e| e.at_ms).min().map_or_else(|| "none".to_string(), |m| m.to_string()));
    let mut added = 0;
    let mut known = known_sessions(conn)?;
    let elsewhere = recorded_elsewhere(conn)?;
    let mut skipped_overlap = 0;
    for whole in &folded.sessions {
        let Some(appid) = packages.get(&whole.package) else { continue };
        let parts = match elsewhere.get(appid) {
            Some(rows) => moth_core::phone_usage::outside_recorded(whole.start_ms, whole.end_ms, rows),
            None => vec![(whole.start_ms, whole.end_ms)],
        };
        if parts.is_empty() {
            skipped_overlap += 1;
            continue;
        }
        for (start_ms, end_ms) in parts {
            let minutes = (end_ms - start_ms) as f64 / 60_000.0;
            let held = known.range((appid.clone(), i64::MIN)..(appid.clone(), end_ms)).rev().find(|(key, k)| key.1 == start_ms || k.end_ms.is_none_or(|e| e > start_ms)).map(|(key, _)| key.clone());
            if let Some(key) = held {
                if let Some(have) = known.get_mut(&key) {
                    if key.1 == start_ms && !have.edited && have.end_ms.is_none_or(|e| end_ms > e) {
                        let end = stamp(end_ms, zone);
                        session_events::amend(conn, have.row_id, |p| {
                            p.end = Some(end);
                            p.minutes = Some(minutes);
                        })?;
                        have.end_ms = Some(end_ms);
                    }
                }
                continue;
            }
            let (start, end) = (stamp(start_ms, zone), stamp(end_ms, zone));
            let row_id = repo::append_session_row(conn, &repo::NewSession { appid, start: &start, end: &end, minutes, source: Some(SOURCE), edited: false, kind: repo::KIND_AUTO, device: Some(DEVICE) }, None)?;
            known.insert((appid.clone(), start_ms), Known { row_id, end_ms: Some(end_ms), edited: false });
            added += 1;
        }
    }
    log::info!("usage folded sessions={} written={added} already_known={} skipped_overlap={skipped_overlap} next_since_ms={}", folded.sessions.len(), folded.sessions.len().saturating_sub(added + skipped_overlap), folded.next_since_ms);
    if added > 0 {
        crate::placement::reduce_placed_or_warn(conn);
    }
    Ok(Imported { added, next_since_ms: folded.next_since_ms })
}

static LAST_IMPORT_MS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// When the last import round finished in this run of the app (epoch ms), if one has.
pub fn last_import_ms() -> Option<i64> {
    Some(LAST_IMPORT_MS.load(std::sync::atomic::Ordering::Relaxed)).filter(|t| *t > 0)
}

const FIRST_LOOK_BACK_MS: i64 = 7 * 24 * 3600 * 1000;

fn cursor(conn: &Connection) -> Result<Option<i64>> {
    Ok(conn.query_row("SELECT since_ms FROM phone_cursor WHERE id = 1", [], |r| r.get(0)).optional()?)
}

/// One import round: reads from the saved cursor (seven days back the first time), records what the
/// mapped games did and moves the cursor. With no mapped game nothing is read and the cursor stays,
/// so mapping a game later still picks up the history the phone kept.
pub fn run_import(conn: &Connection, make_provider: &dyn Fn(Vec<String>) -> Box<dyn UsageProvider>, now_ms: i64, zone: &dyn Zone) -> Result<usize> {
    repair_naive_stamps(conn, zone)?;
    let packages = mapped_packages(conn)?;
    if packages.is_empty() {
        log::info!("usage import skipped reason=no_mapped_game");
        return Ok(0);
    }
    let _op = crate::diag::op("import");
    let saved = cursor(conn)?;
    let since = saved.filter(|c| *c <= now_ms).unwrap_or(now_ms - FIRST_LOOK_BACK_MS);
    log::info!("usage import start mapped={} cursor={}", packages.len(), saved.map_or_else(|| "none".to_string(), |c| c.to_string()));
    let provider = make_provider(packages.keys().cloned().collect());
    let done = import(conn, provider.as_ref(), &packages, since, now_ms, zone)?;
    conn.execute("INSERT INTO phone_cursor (id, since_ms) VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET since_ms = excluded.since_ms", [done.next_since_ms])?;
    provider.acknowledge(done.next_since_ms);
    let today = chrono::DateTime::from_timestamp_millis(now_ms).unwrap_or_default().format("%Y-%m-%d").to_string();
    if let Err(e) = record_baselines(conn, provider.as_ref(), &packages, &today) {
        log::warn!("usage baselines skipped reason={e}");
    }
    LAST_IMPORT_MS.store(now_ms, std::sync::atomic::Ordering::Relaxed);
    log::info!("usage import end cursor_before={} cursor_after={} added={}", since, done.next_since_ms, done.added);
    Ok(done.added)
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::phone_usage::UsageKind;

    #[test]
    fn play_finds_the_package_of_any_copy_of_the_same_game() {
        let mapped: BTreeMap<String, String> = [("com.a.game".to_string(), "local:genshin".to_string()), ("com.b.other".to_string(), "epic:9".to_string())].into();
        let copies = vec!["epic:1".to_string(), "local:genshin".to_string()];
        assert_eq!(package_for(&mapped, &copies, "epic:1"), Some(("com.a.game".into(), "local:genshin".into())));
        assert_eq!(package_for(&mapped, &copies, "local:genshin"), Some(("com.a.game".into(), "local:genshin".into())));
        assert_eq!(package_for(&mapped, &["epic:5".to_string()], "epic:5"), None);
        let both: BTreeMap<String, String> = [("com.a.game".to_string(), "local:genshin".to_string()), ("com.z.game".to_string(), "epic:1".to_string())].into();
        assert_eq!(package_for(&both, &copies, "epic:1"), Some(("com.z.game".into(), "epic:1".into())), "the clicked copy's own package wins");
    }

    struct Fake(Vec<UsageEvent>);
    impl UsageProvider for Fake {
        fn events(&self, _: i64, _: i64) -> Result<Vec<UsageEvent>> {
            Ok(self.0.clone())
        }
    }

    struct WithTotals(Vec<ForegroundTotal>);
    impl UsageProvider for WithTotals {
        fn events(&self, _: i64, _: i64) -> Result<Vec<UsageEvent>> {
            Ok(Vec::new())
        }
        fn foreground_totals(&self) -> Result<Vec<ForegroundTotal>> {
            Ok(self.0.clone())
        }
    }

    fn total(package: &str, interval: &str, hours: f64) -> ForegroundTotal {
        ForegroundTotal { package: package.into(), interval: interval.into(), ms: (hours * 3_600_000.0) as i64 }
    }

    #[test]
    fn the_baseline_is_the_phones_best_total_minus_what_moth_recorded() {
        let (a, b) = ("game.a".to_string(), "game.b".to_string());
        let totals = [total("game.a", "yearly", 22.9), total("game.a", "monthly", 5.0), total("game.b", "yearly", 1.0), total("other", "yearly", 99.0)];
        assert!((baseline_hours(&totals, &[&a], 90.0).unwrap() - 21.4).abs() < 1e-6);
        assert!((baseline_hours(&totals, &[&a, &b], 0.0).unwrap() - 23.9).abs() < 1e-6, "two packages of one game add");
        assert_eq!(baseline_hours(&totals, &[&a], 23.0 * 60.0), None, "nothing left over");
        assert_eq!(baseline_hours(&[], &[&a], 0.0), None, "the phone reported nothing");
        assert_eq!(baseline_hours(&[total("game.a", "yearly", 0.0)], &[&a], 0.0), None);
    }

    #[test]
    fn baselines_are_written_once_count_with_what_moth_recorded_and_leave_imported_numbers_alone() {
        let (conn, map) = setup();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'A')", []).ok();
        let uuid = repo::current_user(&conn).unwrap();
        let fake = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_000_000 + 3_600_000, UsageKind::Paused)]);
        import(&conn, &fake, &map, 0, 9_000_000, &0).unwrap();
        let totals = WithTotals(vec![total("game.a", "yearly", 21.0)]);
        assert_eq!(record_baselines(&conn, &totals, &map, "2026-11-06").unwrap(), 1);
        let rows = crate::imported_hours::load_all(&conn, &uuid).unwrap();
        assert_eq!((rows.len(), rows[0].source.as_str()), (1, "phone"));
        assert!((rows[0].hours - 20.0).abs() < 1e-9, "21 h on the phone, 1 h of it recorded since");
        assert_eq!(record_baselines(&conn, &WithTotals(vec![total("game.a", "yearly", 30.0)]), &map, "2026-11-07").unwrap(), 0, "once");
        assert!((crate::imported_hours::load_phone_baseline(&conn, &uuid).unwrap()["local:a"] - 20.0).abs() < 1e-9);
        assert!(crate::imported_hours::load_spreadsheet(&conn, &uuid).unwrap().is_empty());

        let (conn2, map2) = setup();
        let uuid2 = repo::current_user(&conn2).unwrap();
        crate::imported_hours::upsert(&conn2, &uuid2, &crate::imported_hours::ImportedRow { appid: "local:a".into(), hours: 5.0, source: "csv".into(), imported_at: "d".into() }).unwrap();
        assert_eq!(record_baselines(&conn2, &totals, &map2, "2026-11-06").unwrap(), 0);
        assert_eq!(crate::imported_hours::load_by_appid(&conn2, &uuid2).unwrap()["local:a"], 5.0);
    }

    fn ev(package: &str, at_ms: i64, kind: UsageKind) -> UsageEvent {
        UsageEvent { package: package.into(), at_ms, kind }
    }

    fn setup() -> (Connection, BTreeMap<String, String>) {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        (conn, BTreeMap::from([("game.a".to_string(), "local:a".to_string())]))
    }

    #[test]
    fn a_mapped_game_becomes_a_phone_session_and_a_second_read_adds_nothing() {
        let (conn, map) = setup();
        let fake = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_600_000, UsageKind::Paused), ev("com.bank", 0, UsageKind::Resumed), ev("com.bank", 9_000_000, UsageKind::Paused)]);
        let first = import(&conn, &fake, &map, 0, 2_000_000, &0).unwrap();
        assert_eq!(first.added, 1);
        let again = import(&conn, &fake, &map, 0, 2_000_000, &0).unwrap();
        assert_eq!(again.added, 0);
        let (appid, source, place, minutes): (String, String, Option<String>, f64) = conn.query_row("SELECT appid, source, device, minutes FROM sessions", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!((appid.as_str(), source.as_str(), place.as_deref()), ("local:a", SOURCE, Some(DEVICE)));
        assert!((minutes - 10.0).abs() < 1e-9);
        let total: i64 = conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(total, 1);
    }

    #[test]
    fn play_the_timer_already_recorded_is_not_imported_again() {
        let (conn, map) = setup();
        let timer = repo::NewSession { appid: "local:a", start: &stamp(900_000, &0), end: &stamp(1_700_000, &0), minutes: 13.0, source: Some("timer"), edited: false, kind: repo::KIND_AUTO, device: None };
        repo::append_session_row(&conn, &timer, None).unwrap();
        let fake = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_600_000, UsageKind::Paused), ev("game.a", 5_000_000, UsageKind::Resumed), ev("game.a", 5_600_000, UsageKind::Paused)]);
        let done = import(&conn, &fake, &map, 0, 6_000_000, &0).unwrap();
        assert_eq!(done.added, 1, "only the evening the timer did not cover");
    }

    #[test]
    fn a_phone_session_that_runs_past_a_timer_keeps_the_part_after_it() {
        let (conn, map) = setup();
        let timer = repo::NewSession { appid: "local:a", start: &stamp(1_000_000, &0), end: &stamp(1_600_000, &0), minutes: 10.0, source: Some("timer"), edited: false, kind: repo::KIND_AUTO, device: None };
        repo::append_session_row(&conn, &timer, None).unwrap();
        let fake = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 2_200_000, UsageKind::Paused)]);
        assert_eq!(import(&conn, &fake, &map, 0, 3_000_000, &0).unwrap().added, 1);
        assert_eq!(import(&conn, &fake, &map, 0, 3_000_000, &0).unwrap().added, 0, "a second read adds nothing");
        let (start, minutes): (String, f64) = conn.query_row("SELECT start, minutes FROM sessions WHERE source = ?1", [SOURCE], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(start, stamp(1_600_000, &0));
        assert!((minutes - 10.0).abs() < 1e-9);
    }

    #[test]
    fn a_second_read_after_another_source_appears_inside_a_phone_session_adds_no_second_row() {
        let (conn, map) = setup();
        let fake = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 2_200_000, UsageKind::Paused)]);
        assert_eq!(import(&conn, &fake, &map, 0, 3_000_000, &0).unwrap().added, 1);
        let timer = repo::NewSession { appid: "local:a", start: &stamp(1_600_000, &0), end: &stamp(1_900_000, &0), minutes: 5.0, source: Some("timer"), edited: false, kind: repo::KIND_AUTO, device: None };
        repo::append_session_row(&conn, &timer, None).unwrap();
        assert_eq!(import(&conn, &fake, &map, 0, 3_000_000, &0).unwrap().added, 0);
        let rows: i64 = conn.query_row("SELECT COUNT(*) FROM sessions WHERE source = ?1", [SOURCE], |r| r.get(0)).unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn a_session_split_into_two_parts_is_logged_without_underflow() {
        let (conn, map) = setup();
        let timer = repo::NewSession { appid: "local:a", start: &stamp(1_300_000, &0), end: &stamp(1_500_000, &0), minutes: 3.0, source: Some("timer"), edited: false, kind: repo::KIND_AUTO, device: None };
        repo::append_session_row(&conn, &timer, None).unwrap();
        let fake = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 2_000_000, UsageKind::Paused)]);
        assert_eq!(import(&conn, &fake, &map, 0, 3_000_000, &0).unwrap().added, 2);
        assert_eq!(import(&conn, &fake, &map, 0, 3_000_000, &0).unwrap().added, 0);
    }

    #[test]
    fn play_while_a_timer_is_still_running_is_not_imported() {
        let (conn, map) = setup();
        let start = chrono::DateTime::from_timestamp_millis(900_000).unwrap();
        crate::live::with_state(&conn, |s| {
            s.live = Some(moth_core::live::Live { appid: "local:a".into(), session_id: "t".into(), start, source: moth_core::live::LiveSource::Timer, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false });
        })
        .unwrap();
        let fake = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_600_000, UsageKind::Paused)]);
        assert_eq!(import(&conn, &fake, &map, 0, 6_000_000, &0).unwrap().added, 0);
    }

    #[test]
    fn hours_a_store_check_placed_over_the_phone_play_do_not_cover_it() {
        let (conn, map) = setup();
        for source in ["store-hours", "store-check"] {
            let placed = repo::NewSession { appid: "local:a", start: &stamp(900_000, &0), end: &stamp(1_700_000, &0), minutes: 13.0, source: Some(source), edited: false, kind: repo::KIND_UNTRACKED, device: None };
            repo::append_session_row(&conn, &placed, None).unwrap();
        }
        let fake = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_600_000, UsageKind::Paused)]);
        assert_eq!(import(&conn, &fake, &map, 0, 6_000_000, &0).unwrap().added, 1);
    }

    #[test]
    fn a_row_of_another_source_with_no_readable_end_blocks_nothing() {
        let (conn, map) = setup();
        conn.execute("INSERT INTO sessions (appid, start, end, minutes, source) VALUES ('local:a', ?1, NULL, 30, 'manual')", [stamp(900_000, &0)]).unwrap();
        let fake = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_600_000, UsageKind::Paused)]);
        assert_eq!(import(&conn, &fake, &map, 0, 6_000_000, &0).unwrap().added, 1);
    }

    #[test]
    fn mapping_a_package_needs_a_real_package_name_and_a_known_game() {
        let (conn, _) = setup();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'A')", []).unwrap();
        assert!(map_package(&conn, "not a package", "local:a").is_err());
        assert!(map_package(&conn, "game.a", "nope").is_err());
        map_package(&conn, "game.a", "local:a").unwrap();
        assert_eq!(mapped_packages(&conn).unwrap().get("game.a").map(String::as_str), Some("local:a"));
        unmap_package(&conn, "game.a").unwrap();
        assert!(mapped_packages(&conn).unwrap().is_empty());
    }

    #[test]
    fn a_round_with_no_mapped_game_keeps_the_cursor_and_a_later_round_moves_it() {
        let (conn, _) = setup();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'A')", []).unwrap();
        let make = |_: Vec<String>| -> Box<dyn UsageProvider> { Box::new(Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_600_000, UsageKind::Paused)])) };
        assert_eq!(run_import(&conn, &make, 2_000_000, &0).unwrap(), 0);
        assert_eq!(cursor(&conn).unwrap(), None);
        map_package(&conn, "game.a", "local:a").unwrap();
        assert_eq!(run_import(&conn, &make, 2_000_000, &0).unwrap(), 1);
        assert!(cursor(&conn).unwrap().is_some());
        assert_eq!(run_import(&conn, &make, 2_100_000, &0).unwrap(), 0);
    }

    #[test]
    fn a_cursor_ahead_of_the_clock_looks_back_a_week_instead_of_skipping_the_play() {
        let (conn, _) = setup();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'A')", []).unwrap();
        map_package(&conn, "game.a", "local:a").unwrap();
        conn.execute("INSERT INTO phone_cursor (id, since_ms) VALUES (1, 9_000_000)", []).unwrap();
        let make = |_: Vec<String>| -> Box<dyn UsageProvider> { Box::new(Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_600_000, UsageKind::Paused)])) };
        assert_eq!(run_import(&conn, &make, 2_000_000, &0).unwrap(), 1);
        assert_eq!(cursor(&conn).unwrap(), Some(2_000_000));
    }

    #[test]
    fn the_provider_is_told_how_far_the_import_got_only_after_it_was_recorded() {
        struct Told(std::sync::Arc<std::sync::Mutex<Vec<i64>>>);
        impl UsageProvider for Told {
            fn events(&self, _: i64, _: i64) -> Result<Vec<UsageEvent>> {
                Ok(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_600_000, UsageKind::Paused), ev("game.a", 1_900_000, UsageKind::Resumed)])
            }
            fn acknowledge(&self, before_ms: i64) {
                self.0.lock().unwrap().push(before_ms);
            }
        }
        let (conn, _) = setup();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'A')", []).unwrap();
        map_package(&conn, "game.a", "local:a").unwrap();
        let told = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let make = |_: Vec<String>| -> Box<dyn UsageProvider> { Box::new(Told(told.clone())) };
        run_import(&conn, &make, 2_000_000, &0).unwrap();
        assert_eq!(*told.lock().unwrap(), vec![1_900_000], "the open session's start stays, so its events are kept");
        assert_eq!(cursor(&conn).unwrap(), Some(1_900_000));
    }

    /// Offset +1 h until `switch_ms`, +2 h from then on (a spring-forward); local 02:00-03:00 on the switch day never happens.
    struct Dst {
        switch_ms: i64,
    }
    impl Zone for Dst {
        fn offset_at(&self, ms: i64) -> i32 {
            if ms < self.switch_ms { 3600 } else { 7200 }
        }
        fn offset_for_local(&self, local: &chrono::NaiveDateTime) -> Option<i32> {
            let as_utc = local.and_utc().timestamp_millis();
            if as_utc - 3_600_000 < self.switch_ms { Some(3600) } else { Some(7200) }
        }
    }

    fn load(conn: &Connection) -> Vec<repo::SessionRow> {
        repo::load_sessions(conn).unwrap()
    }

    #[test]
    fn a_stamp_carries_the_offset() {
        assert_eq!(stamp(0, &3600), "1970-01-01T01:00:00+01:00");
    }

    #[test]
    fn an_imported_phone_session_is_readable_by_the_session_list() {
        let (conn, map) = setup();
        let fake = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_600_000, UsageKind::Paused)]);
        import(&conn, &fake, &map, 0, 2_000_000, &7200).unwrap();
        let rows = load(&conn);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].start, "1970-01-01T02:16:40+02:00");
        assert_eq!(rows[0].try_domain().unwrap().start.timestamp_millis(), 1_000_000);
    }

    #[test]
    fn an_import_across_a_clock_change_stamps_each_instant_with_its_own_offset() {
        let (conn, map) = setup();
        let zone = Dst { switch_ms: 10_000_000 };
        let fake = Fake(vec![ev("game.a", 9_000_000, UsageKind::Resumed), ev("game.a", 9_500_000, UsageKind::Paused), ev("game.a", 10_500_000, UsageKind::Resumed), ev("game.a", 11_000_000, UsageKind::Paused)]);
        import(&conn, &fake, &map, 0, 12_000_000, &zone).unwrap();
        let rows = load(&conn);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].start.ends_with("+01:00") && rows[1].start.ends_with("+02:00"), "{:?}", rows.iter().map(|r| &r.start).collect::<Vec<_>>());
        let again = import(&conn, &fake, &map, 0, 12_000_000, &zone).unwrap();
        assert_eq!(again.added, 0, "known by instant, whatever offset the text carries");
    }

    #[test]
    fn a_session_known_by_instant_is_not_added_again_under_another_offset() {
        let (conn, map) = setup();
        let fake = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_600_000, UsageKind::Paused)]);
        assert_eq!(import(&conn, &fake, &map, 0, 2_000_000, &3600).unwrap().added, 1);
        assert_eq!(import(&conn, &fake, &map, 0, 2_000_000, &7200).unwrap().added, 0);
    }

    #[test]
    fn a_later_end_for_a_known_start_extends_the_session() {
        let (conn, map) = setup();
        let short = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 1_600_000, UsageKind::Paused)]);
        let long = Fake(vec![ev("game.a", 1_000_000, UsageKind::Resumed), ev("game.a", 2_200_000, UsageKind::Paused)]);
        import(&conn, &short, &map, 0, 3_000_000, &0).unwrap();
        let second = import(&conn, &long, &map, 0, 3_000_000, &0).unwrap();
        assert_eq!(second.added, 0);
        let rows = load(&conn);
        assert_eq!(rows.len(), 1);
        assert!((rows[0].minutes.unwrap() - 20.0).abs() < 1e-9);
        assert_eq!(crate::dateutil::try_parse_dt(rows[0].end.as_deref().unwrap()).unwrap().timestamp_millis(), 2_200_000);
        import(&conn, &short, &map, 0, 3_000_000, &0).unwrap();
        assert!((load(&conn)[0].minutes.unwrap() - 20.0).abs() < 1e-9, "a shorter read never shortens it");
    }

    #[test]
    fn old_naive_phone_rows_are_rewritten_so_the_list_reads_them() {
        let (conn, _) = setup();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'A')", []).unwrap();
        repo::append_session(&conn, &repo::NewSession { appid: "local:a", start: "2026-10-01T20:00:00", end: "2026-10-01T20:30:00", minutes: 30.0, source: Some(SOURCE), edited: false, kind: repo::KIND_AUTO, device: Some(DEVICE) }).unwrap();
        assert!(load(&conn).is_empty(), "unreadable before the repair");
        assert_eq!(repair_naive_stamps(&conn, &7200).unwrap(), 1);
        let rows = load(&conn);
        assert_eq!((rows[0].start.as_str(), rows[0].end.as_deref()), ("2026-10-01T20:00:00+02:00", Some("2026-10-01T20:30:00+02:00")));
        assert_eq!(repair_naive_stamps(&conn, &7200).unwrap(), 0);
    }

    #[test]
    fn naive_rows_that_came_from_another_phone_are_left_alone() {
        let (conn, _) = setup();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'A')", []).unwrap();
        let new = |start, end| repo::NewSession { appid: "local:a", start, end, minutes: 30.0, source: Some(SOURCE), edited: false, kind: repo::KIND_AUTO, device: Some(DEVICE) };
        repo::append_session(&conn, &new("2026-10-01T20:00:00", "2026-10-01T20:30:00")).unwrap();
        repo::append_session(&conn, &new("2026-10-02T20:00:00", "2026-10-02T20:30:00")).unwrap();
        conn.execute("UPDATE sessions SET event_id = 'other-phone:5' WHERE start LIKE '2026-10-02%'", []).unwrap();
        assert_eq!(repair_naive_stamps(&conn, &7200).unwrap(), 1);
        let left: String = conn.query_row("SELECT start FROM sessions WHERE event_id = 'other-phone:5'", [], |r| r.get(0)).unwrap();
        assert_eq!(left, "2026-10-02T20:00:00");
    }

    fn naive_row(conn: &Connection, day: &str) -> i64 {
        repo::append_session(conn, &repo::NewSession { appid: "local:a", start: &format!("{day}T20:00:00"), end: &format!("{day}T20:30:00"), minutes: 30.0, source: Some(SOURCE), edited: false, kind: repo::KIND_AUTO, device: Some(DEVICE) }).unwrap();
        conn.query_row("SELECT max(id) FROM sessions", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_naive_row_without_an_event_is_repaired() {
        let (conn, _) = setup();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'A')", []).unwrap();
        let id = naive_row(&conn, "2026-10-01");
        conn.execute("UPDATE sessions SET event_id = NULL WHERE id = ?1", [id]).unwrap();
        assert_eq!(repair_naive_stamps(&conn, &7200).unwrap(), 1);
        assert_eq!(load(&conn)[0].start, "2026-10-01T20:00:00+02:00");
    }

    #[test]
    fn naive_rows_in_this_installs_pre_log_stream_are_repaired_and_another_installs_are_not() {
        let (conn, _) = setup();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'A')", []).unwrap();
        let (mine, theirs) = (naive_row(&conn, "2026-10-01"), naive_row(&conn, "2026-10-02"));
        conn.execute("UPDATE sessions SET event_id = NULL", []).unwrap();
        session_events::event_id_of_row(&conn, mine).unwrap();
        let stream = session_events::existing_prelog_stream(&conn).unwrap().expect("adopting made the pre-log stream");
        let event: String = conn.query_row("SELECT event_id FROM sessions WHERE id = ?1", [mine], |r| r.get(0)).unwrap();
        assert!(event.starts_with(&format!("{}:", stream.as_str())) && stream.as_str().starts_with("origin-"), "{event}");
        conn.execute("UPDATE sessions SET event_id = 'origin-dother:9' WHERE id = ?1", [theirs]).unwrap();
        assert_eq!(repair_naive_stamps(&conn, &7200).unwrap(), 1);
        let start = |id: i64| -> String { conn.query_row("SELECT start FROM sessions WHERE id = ?1", [id], |r| r.get(0)).unwrap() };
        assert_eq!(start(mine), "2026-10-01T20:00:00+02:00");
        assert_eq!(start(theirs), "2026-10-02T20:00:00");
    }
}
