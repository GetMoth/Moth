//! The local profile: the one display name in `profiles.display_name` and the handle in
//! `account.handle`. The `account` table holds only `uuid` and
//! `handle`. Both travel between paired devices as the synced list `profile`, newest edit wins; every
//! local change records itself with `sync_lists`. `schema_v20::migrate` drops the old columns (see README, "Account table").

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

use moth_core::profile::{self, FieldError};
use moth_core::settings_view::ProfileIn;

use crate::repo;
use crate::undo::{UndoEntry, UndoStore};

/// What a profile change replaced, so Undo can put it back.
#[derive(Debug, Clone)]
pub struct IdentitySnapshot {
    pub uuid: String,
    pub display_name: Option<String>,
    pub handle: Option<String>,
}

pub fn load_handle(conn: &Connection, uuid: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT handle FROM account WHERE uuid = ?1", params![uuid], |r| r.get(0)).optional()?.flatten())
}

pub(crate) fn save_handle(conn: &Connection, uuid: &str, handle: Option<&str>) -> Result<()> {
    conn.execute("INSERT INTO account (uuid, handle) VALUES (?1, ?2) ON CONFLICT(uuid) DO UPDATE SET handle = excluded.handle", params![uuid, handle])?;
    Ok(())
}

fn set_display_name_sql(conn: &Connection, uuid: &str, name: Option<&str>) -> Result<()> {
    conn.execute("UPDATE profiles SET display_name = ?2 WHERE uuid = ?1", params![uuid, name])?;
    Ok(())
}

pub fn snapshot(conn: &Connection) -> Result<IdentitySnapshot> {
    let profile = repo::load_profile(conn)?;
    Ok(IdentitySnapshot { handle: load_handle(conn, &profile.uuid)?, uuid: profile.uuid, display_name: profile.display_name })
}

pub fn restore(conn: &Connection, before: &IdentitySnapshot) -> Result<()> {
    restore_as(conn, before, false)
}

/// `restore`; with `first_run` (Undo of a finished setup) the name goes back as a seed while no chosen name holds it
/// (`set_events::record_profile_seed`), so an Undo never sends a newer "no name" that wipes another device's.
pub fn restore_as(conn: &Connection, before: &IdentitySnapshot, first_run: bool) -> Result<()> {
    set_display_name_sql(conn, &before.uuid, before.display_name.as_deref())?;
    if before.handle.is_some() || load_handle(conn, &before.uuid)?.is_some() {
        save_handle(conn, &before.uuid, before.handle.as_deref())?;
    }
    if first_run {
        crate::set_events::record_profile_seed(conn, "name", true)?;
    } else {
        crate::set_events::sync_lists(conn)?;
    }
    Ok(())
}

/// The profile as Settings shows it.
pub fn profile_in(conn: &Connection, data_dir: &std::path::Path) -> Result<ProfileIn> {
    let profile = repo::load_profile(conn)?;
    Ok(ProfileIn { handle: load_handle(conn, &profile.uuid)?, name: profile.display_name, avatar_url: crate::avatar::url(data_dir) })
}

/// A name and handle saved together, for tests that need a finished profile. A refused pair writes
/// nothing; an accepted one answers with the snapshot of what it replaced.
#[cfg(test)]
pub fn save_local_profile(conn: &Connection, name: &str, handle: &str) -> Result<Result<IdentitySnapshot, FieldError>> {
    let name = match profile::check_name(moth_core::i18n::Lang::default(), name) {
        Ok(n) => n,
        Err(e) => return Ok(Err(e)),
    };
    let typed = if handle.trim().is_empty() { profile::suggest_handle(&name) } else { handle.to_string() };
    let handle = match profile::check_handle(&typed) {
        Ok(h) => h,
        Err(e) => return Ok(Err(e)),
    };
    let before = snapshot(conn)?;
    save_handle(conn, &before.uuid, Some(&handle))?;
    set_display_name_sql(conn, &before.uuid, Some(&name))?;
    crate::set_events::sync_lists(conn)?;
    Ok(Ok(before))
}

/// Edits the one display name.
pub fn set_name(conn: &Connection, undo: &UndoStore, name: &str) -> Result<Result<(String, String), FieldError>> {
    set_name_as(conn, undo, name, false)
}

/// Edits the display name; `first_run` records it as a seed (`set_events::record_profile_seed`), so a name chosen on
/// another device is never replaced by one typed on first run.
pub fn set_name_as(conn: &Connection, undo: &UndoStore, name: &str, first_run: bool) -> Result<Result<(String, String), FieldError>> {
    let name = match profile::check_name(repo::language(conn), name) {
        Ok(n) => n,
        Err(e) => return Ok(Err(e)),
    };
    let before = snapshot(conn)?;
    set_display_name_sql(conn, &before.uuid, Some(&name))?;
    if first_run {
        crate::set_events::record_profile_seed(conn, "name", false)?;
    } else {
        crate::set_events::sync_lists(conn)?;
    }
    let token = undo.push(UndoEntry::Identity { before: Box::new(before), first_run });
    Ok(Ok((profile::name_saved_toast(repo::language(conn), &name), token)))
}

/// Edits the handle. A refused one writes nothing and comes back as the field's message.
pub fn set_handle(conn: &Connection, undo: &UndoStore, handle: &str) -> Result<Result<(String, String), FieldError>> {
    let handle = match profile::check_handle_in(repo::language(conn), handle) {
        Ok(h) => h,
        Err(e) => return Ok(Err(e)),
    };
    let before = snapshot(conn)?;
    save_handle(conn, &before.uuid, Some(&handle))?;
    crate::set_events::sync_lists(conn)?;
    let token = undo.push(UndoEntry::Identity { before: Box::new(before), first_run: false });
    Ok(Ok((profile::handle_saved_toast(repo::language(conn), &handle), token)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn name_of(conn: &Connection) -> Option<String> {
        repo::load_profile(conn).unwrap().display_name
    }

    #[test]
    fn the_handle_edits_with_the_v22_rules_and_undo_restores_it() {
        let (c, undo) = (conn(), UndoStore::default());
        let (toast, token) = set_handle(&c, &undo, " @Mira.Plays_99 ").unwrap().unwrap();
        assert_eq!(toast, "Your handle is now @mira.plays_99.");
        let uuid = repo::load_profile(&c).unwrap().uuid;
        assert_eq!(load_handle(&c, &uuid).unwrap().as_deref(), Some("mira.plays_99"));
        for bad in ["ab", "has space", "dash-ed", &"x".repeat(31)] {
            assert_eq!(set_handle(&c, &undo, bad).unwrap().unwrap_err().field, "handle", "{bad}");
        }
        assert_eq!(load_handle(&c, &uuid).unwrap().as_deref(), Some("mira.plays_99"));
        let mut c = c;
        crate::undo::apply(&mut c, undo.take(&token).unwrap()).unwrap();
        assert_eq!(load_handle(&c, &uuid).unwrap(), None);
    }

    #[test]
    fn the_name_edits_and_undo_restores_it() {
        let (c, undo) = (conn(), UndoStore::default());
        let (toast, token) = set_name(&c, &undo, "  Mira ").unwrap().unwrap();
        assert_eq!(toast, "Your monthly recap card now says Mira.");
        assert_eq!(name_of(&c).as_deref(), Some("Mira"));
        assert!(set_name(&c, &undo, "").unwrap().is_err() && set_name(&c, &undo, &"x".repeat(41)).unwrap().is_err());
        let mut c = c;
        crate::undo::apply(&mut c, undo.take(&token).unwrap()).unwrap();
        assert_eq!(name_of(&c), None);
    }

    #[test]
    fn a_saved_profile_has_a_name_and_handle_and_undo_removes_both() {
        let mut c = conn();
        let before = save_local_profile(&c, " Mira ", "Mira.Plays").unwrap().unwrap();
        let p = profile_in(&c, std::path::Path::new(".")).unwrap();
        assert_eq!((p.name.as_deref(), p.handle.as_deref()), (Some("Mira"), Some("mira.plays")));
        restore(&c, &before).unwrap();
        let p = profile_in(&c, std::path::Path::new(".")).unwrap();
        assert!(p.name.is_none() && p.handle.is_none());
        let refused = save_local_profile(&c, "", "x").unwrap();
        assert!(refused.is_err());
        assert!(load_handle(&c, &repo::current_user(&c).unwrap()).unwrap().is_none());
        let _ = &mut c;
    }

    #[test]
    fn an_existing_handle_survives_the_account_column_drop() {
        let c = conn();
        let uuid = repo::current_user(&c).unwrap();
        c.execute("INSERT INTO account (uuid, handle) VALUES (?1, 'old')", [&uuid]).unwrap();
        save_local_profile(&c, "Mira", "mira").unwrap().unwrap();
        assert_eq!(load_handle(&c, &uuid).unwrap().as_deref(), Some("mira"));
    }
}
