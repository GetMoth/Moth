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
    crate::db::write(conn, |c| {
        for (appid, hours) in &found {
            upsert(c, &uuid, &ImportedRow { appid: appid.clone(), hours: *hours, source: STEAM_SHORTCUT_SOURCE.into(), imported_at: today.into() })?;
        }
        Ok(found.len())
    })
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
}
