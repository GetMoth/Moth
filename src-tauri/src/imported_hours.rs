//! Hours played before Moth, from a spreadsheet or a backup: one number per game, undated.
//! See src-tauri/README.md "Imported hours" for how they combine with store hours.

use std::collections::HashMap;

use anyhow::Result;
use moth_core::installed::steam_shortcuts::{baselines, LocalShortcut, ShortcutTarget};
use rusqlite::{params, Connection};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ImportedRow {
    pub appid: String,
    pub hours: f64,
    pub source: String,
    pub imported_at: String,
}

impl Default for ImportedRow {
    fn default() -> Self {
        ImportedRow { appid: String::new(), hours: 0.0, source: "backup".into(), imported_at: String::new() }
    }
}

pub fn load_all(conn: &Connection, uuid: &str) -> Result<Vec<ImportedRow>> {
    let mut stmt = conn.prepare("SELECT appid, hours, source, imported_at FROM imported_hours WHERE uuid = ?1 ORDER BY appid")?;
    let rows = stmt
        .query_map([uuid], |r| Ok(ImportedRow { appid: r.get(0)?, hours: r.get(1)?, source: r.get(2)?, imported_at: r.get(3)? }))?
        .filter(|row| !matches!(row, Err(rusqlite::Error::InvalidColumnType(..) | rusqlite::Error::FromSqlConversionFailure(..))))
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// The source of a number the phone read as a game's play from before Moth recorded it (`phone_usage::record_baselines`).
pub const PHONE_SOURCE: &str = "phone";

pub fn load_by_appid(conn: &Connection, uuid: &str) -> Result<HashMap<String, f64>> {
    Ok(load_all(conn, uuid)?.into_iter().map(|r| (r.appid, r.hours)).collect())
}

/// Spreadsheet and backup numbers: what `played_hours` takes as imported. The phone's own baseline is not among them.
pub fn load_spreadsheet(conn: &Connection, uuid: &str) -> Result<HashMap<String, f64>> {
    Ok(load_all(conn, uuid)?.into_iter().filter(|r| r.source != PHONE_SOURCE).map(|r| (r.appid, r.hours)).collect())
}

/// The phone's before-Moth play per game, which counts as phone play whether or not the game has a store total.
pub fn load_phone_baseline(conn: &Connection, uuid: &str) -> Result<HashMap<String, f64>> {
    Ok(load_all(conn, uuid)?.into_iter().filter(|r| r.source == PHONE_SOURCE).map(|r| (r.appid, r.hours)).collect())
}

/// The source of the hours Steam kept for a non-Steam shortcut before Moth recorded the game (`record_steam_shortcuts`).
pub const STEAM_SHORTCUT_SOURCE: &str = "steam_shortcut";

/// Gives each library game a Steam shortcut names its before-Moth hours (`steam_shortcuts::baselines`): written once,
/// like the phone's baseline, so later play counts through Moth's own sessions.
pub fn record_steam_shortcuts(conn: &Connection, shortcuts: &[LocalShortcut], steam_id: Option<&str>, today: &str) -> Result<usize> {
    if shortcuts.is_empty() {
        return Ok(0);
    }
    let uuid = crate::repo::current_user(conn)?;
    let have = load_by_appid(conn, &uuid)?;
    let owned = crate::views::merged_owned(conn, steam_id)?;
    let mut recorded: HashMap<String, f64> = HashMap::new();
    for s in crate::repo::load_sessions(conn)? {
        *recorded.entry(s.appid).or_default() += s.minutes.unwrap_or(0.0);
    }
    let targets: Vec<ShortcutTarget> = owned
        .iter()
        .map(|(appid, o)| ShortcutTarget { appid, name: &o.name, store_minutes: o.playtime_minutes, recorded_minutes: recorded.get(appid).copied().unwrap_or(0.0), has_number: have.contains_key(appid) })
        .collect();
    let found = baselines(shortcuts, &targets);
    if found.is_empty() {
        return Ok(0);
    }
    crate::db::write(conn, |c| {
        for (appid, hours) in &found {
            upsert(c, &uuid, &ImportedRow { appid: appid.clone(), hours: *hours, source: STEAM_SHORTCUT_SOURCE.into(), imported_at: today.into() })?;
        }
        Ok(found.len())
    })
}

/// The sources of hours a program on this PC counted for a game before Moth recorded it (`record_local`).
pub const LUTRIS_SOURCE: &str = "lutris";
pub const HEROIC_SOURCE: &str = "heroic";
pub const EMULATOR_SOURCE: &str = "emulator";

/// Gives each library game a program on this PC (Lutris, Heroic, an emulator) counted play for its before-Moth hours:
/// that program's minutes less Moth's own sessions of the game, so no hour counts twice. Only a game with no store
/// total and no number yet; written once, like the phone's baseline, so later play counts through Moth's sessions.
pub fn record_local(conn: &Connection, played: &HashMap<String, f64>, source: &str, today: &str) -> Result<usize> {
    if played.is_empty() {
        return Ok(0);
    }
    let uuid = crate::repo::current_user(conn)?;
    let have = load_by_appid(conn, &uuid)?;
    let mut waiting: Vec<(&String, &f64)> = played.iter().filter(|(appid, _)| !have.contains_key(*appid)).collect();
    if waiting.is_empty() {
        return Ok(0);
    }
    waiting.sort_by(|a, b| a.0.cmp(b.0));
    let mut due = Vec::new();
    for (appid, minutes) in waiting {
        if local_hours(conn, appid, *minutes)?.is_some() {
            due.push((appid, *minutes));
        }
    }
    if due.is_empty() {
        return Ok(0);
    }
    crate::db::write(conn, |c| {
        let mut written = 0;
        for (appid, minutes) in &due {
            let Some(hours) = local_hours(c, appid, *minutes)? else { continue };
            upsert(c, &uuid, &ImportedRow { appid: (*appid).clone(), hours, source: source.into(), imported_at: today.into() })?;
            written += 1;
        }
        Ok(written)
    })
}

/// The program's minutes less Moth's own sessions of `appid`, in hours, for a library game with no store total; `None` otherwise.
fn local_hours(conn: &Connection, appid: &str, minutes: f64) -> Result<Option<f64>> {
    let (in_library, store_minutes, recorded): (bool, i64, f64) = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM local_games WHERE appid = ?1) OR EXISTS(SELECT 1 FROM owned_games WHERE appid = ?1), \
         (SELECT coalesce(max(playtime_minutes), 0) FROM owned_games WHERE appid = ?1), \
         (SELECT coalesce(sum(minutes), 0.0) FROM sessions WHERE appid = ?1)",
        [appid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let hours = (minutes - recorded.max(0.0)) / 60.0;
    Ok((in_library && store_minutes <= 0 && hours > 0.0 && moth_core::data_io::hours_ok(hours)).then(|| (hours * 100.0).round() / 100.0))
}

/// One game's number; importing again replaces it rather than adding to it. Written through the log, so every
/// device ends up with the same number.
pub fn upsert(conn: &Connection, uuid: &str, row: &ImportedRow) -> Result<()> {
    anyhow::ensure!(row.hours.is_finite(), "imported hours must be a number");
    if synced(&row.appid) {
        let value = serde_json::json!([row.hours, row.source, row.imported_at]);
        crate::set_events::put(conn, uuid, "imported_hours", &[&row.appid], Some(value))?;
    } else {
        conn.execute(
            "INSERT INTO imported_hours (uuid, appid, hours, source, imported_at) VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT(uuid, appid) DO UPDATE SET hours = excluded.hours, source = excluded.source, imported_at = excluded.imported_at",
            params![uuid, row.appid, row.hours, row.source, row.imported_at],
        )?;
    }
    Ok(())
}

fn synced(appid: &str) -> bool {
    !appid.contains(moth_core::events::sets::KEY_SEPARATOR)
}

/// Undo: removes the rows an import wrote and puts back the ones it replaced. A game whose number another device
/// changed since is left as it is.
pub fn restore(conn: &Connection, uuid: &str, written: &[String], before: &[ImportedRow]) -> Result<()> {
    crate::db::write(conn, |tx| {
        for appid in written {
            if !synced(appid) {
                tx.execute("DELETE FROM imported_hours WHERE uuid = ?1 AND appid = ?2", params![uuid, appid])?;
                continue;
            }
            let old = before.iter().find(|r| &r.appid == appid).map(|r| serde_json::json!([r.hours, r.source, r.imported_at]));
            crate::set_events::put_unless_changed_elsewhere(tx, uuid, "imported_hours", &[appid], old)?;
        }
        for row in before.iter().filter(|r| !written.contains(&r.appid) || !synced(&r.appid)) {
            upsert(tx, uuid, row)?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> (Connection, String) {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let uuid = crate::repo::current_user(&conn).unwrap();
        (conn, uuid)
    }

    fn row(appid: &str, hours: f64) -> ImportedRow {
        ImportedRow { appid: appid.into(), hours, source: "csv".into(), imported_at: "2026-10-14".into() }
    }

    #[test]
    fn importing_again_replaces_and_restore_puts_the_old_number_back() {
        let (conn, uuid) = conn();
        upsert(&conn, &uuid, &row("local:a", 5.0)).unwrap();
        upsert(&conn, &uuid, &row("local:a", 8.0)).unwrap();
        assert_eq!(load_by_appid(&conn, &uuid).unwrap()["local:a"], 8.0);
        upsert(&conn, &uuid, &row("local:b", 1.0)).unwrap();
        restore(&conn, &uuid, &["local:a".into(), "local:b".into()], &[row("local:a", 5.0)]).unwrap();
        let now = load_by_appid(&conn, &uuid).unwrap();
        assert_eq!((now.len(), now["local:a"]), (1, 5.0));
    }

    #[test]
    fn a_steam_shortcuts_hours_count_once_on_the_game_it_names() {
        let (conn, uuid) = conn();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:celeste', 'Celeste'), ('local:hades', 'Hades')", []).unwrap();
        let session = crate::repo::NewSession { appid: "local:celeste", start: "2026-12-01T20:00:00+00:00", end: "2026-12-01T21:00:00+00:00", minutes: 60.0, source: Some("manual"), edited: false, kind: crate::repo::KIND_MANUAL, device: None };
        crate::repo::append_session(&conn, &session).unwrap();
        upsert(&conn, &uuid, &row("local:hades", 2.0)).unwrap();
        let shortcut = |name: &str, minutes: u64| LocalShortcut {
            shortcut: moth_core::installed::steam_shortcuts::Shortcut { appid: 0x8000_0001, name: name.into(), exe: String::new(), start_dir: String::new(), launch_options: String::new(), last_played: None },
            minutes,
            last_played: None,
        };
        let shortcuts = [shortcut("Celeste", 300), shortcut("Hades", 600), shortcut("RetroArch", 900)];
        assert_eq!(record_steam_shortcuts(&conn, &shortcuts, None, "2026-12-11").unwrap(), 1);
        let rows = load_all(&conn, &uuid).unwrap();
        assert_eq!(rows.iter().map(|r| (r.appid.as_str(), r.hours, r.source.as_str())).collect::<Vec<_>>(), [("local:celeste", 4.0, STEAM_SHORTCUT_SOURCE), ("local:hades", 2.0, "csv")]);
        let world = crate::library::World::load(&conn, std::path::Path::new("/nonexistent-moth-test")).unwrap();
        assert_eq!(world.card("local:celeste").unwrap().played_hours, 5.0, "Steam's five hours hold Moth's one recorded hour");
        assert_eq!(record_steam_shortcuts(&conn, &[shortcut("Celeste", 900)], None, "2026-12-12").unwrap(), 0, "written once; later play counts through Moth's sessions");
    }

    #[test]
    fn lutris_hours_count_once_on_library_games_with_no_store_total_or_number() {
        let (conn, uuid) = conn();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:celeste', 'Celeste'), ('local:hades', 'Hades'), ('local:short', 'Short')", []).unwrap();
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('s', 'gog:1', 'Owned', 120)", []).unwrap();
        for (appid, minutes) in [("local:celeste", 60.0), ("local:short", 90.0)] {
            let session = crate::repo::NewSession { appid, start: "2026-12-01T20:00:00+00:00", end: "2026-12-01T21:00:00+00:00", minutes, source: Some("manual"), edited: false, kind: crate::repo::KIND_MANUAL, device: None };
            crate::repo::append_session(&conn, &session).unwrap();
        }
        upsert(&conn, &uuid, &row("local:hades", 2.0)).unwrap();
        let played: HashMap<String, f64> = [("local:celeste", 300.0), ("local:hades", 600.0), ("local:short", 60.0), ("gog:1", 900.0), ("local:unknown", 900.0)].into_iter().map(|(a, m)| (a.to_string(), m)).collect();
        assert_eq!(record_local(&conn, &played, LUTRIS_SOURCE, "2026-12-11").unwrap(), 1);
        let rows = load_all(&conn, &uuid).unwrap();
        assert_eq!(rows.iter().map(|r| (r.appid.as_str(), r.hours, r.source.as_str())).collect::<Vec<_>>(), [("local:celeste", 4.0, LUTRIS_SOURCE), ("local:hades", 2.0, "csv")]);
        let world = crate::library::World::load(&conn, std::path::Path::new("/nonexistent-moth-test")).unwrap();
        assert_eq!(world.card("local:celeste").unwrap().played_hours, 5.0, "Lutris's five hours hold Moth's one recorded hour");
        let later: HashMap<String, f64> = [("local:celeste".to_string(), 900.0)].into();
        assert_eq!(record_local(&conn, &later, LUTRIS_SOURCE, "2026-12-12").unwrap(), 0, "written once; later play counts through Moth's sessions");
    }
}
