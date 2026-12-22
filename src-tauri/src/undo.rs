use std::collections::VecDeque;
use std::sync::Mutex;

use anyhow::Result;
use rusqlite::Connection;

use crate::prefs::Prefs;
use crate::repo::{self, SessionRow};

const CAPACITY: usize = 50;

pub enum UndoEntry {
    Prefs { uuid: String, before: Box<Prefs>, after: Box<Prefs> },
    /// Session edits keyed by row id: the rows put back keep their ids, and only the named rows go.
    SessionsById { before: Vec<SessionRow>, after_ids: Vec<i64> },
    Import { session_ids: Vec<i64>, local_games: Vec<String> },
    /// A store-hours answer (by delta id) goes back to what it was: a question, or the answer it replaced.
    Placement { id: String, answer: moth_core::placement::Answer, before: Option<Box<moth_core::placement::Decision>> },
    /// An import's pre-Moth hours: the rows it wrote go, the rows it replaced come back.
    ImportedHours { uuid: String, written: Vec<String>, before: Vec<crate::imported_hours::ImportedRow> },
    /// Settings a backup restore filled in (None) or merged forward (Some(previous)).
    SettingsAdded { uuid: String, toggles: Vec<String>, values: Vec<(String, Option<String>)> },
    /// Programs a backup restore added to the ignored list (they were not ignored before).
    IgnoredProcesses { keys: Vec<String> },
    /// Dismissed fill-in-hours questions and kept long sessions (by event id) a backup restore added.
    Dismissals { uuid: String, fills: Vec<String>, checks: Vec<String> },
    ChoiceRules { added: Vec<(String, String)> },
    /// One Settings switch or choice goes back to its old value (a toggle holds "true"/"false").
    Setting { uuid: String, key: String, before: String, after: String },
    /// A local account action or name edit: the profile name and the account row go back. `first_run`: the name goes back as a seed while nobody chose one (`profile::restore_as`).
    Identity { before: Box<crate::profile::IdentitySnapshot>, first_run: bool },
    /// An unmatched program's Add or Ignore: the mapping, session and new game go, and it is waiting again.
    Unmatched(Box<crate::pending_matches::Reverse>),
    /// "Same game as…" or "Not the same game": the identity rows go back to what they were, unless they changed again since (`after` is what the action wrote).
    GameIdentity { before: crate::library_identity::IdentityBefore, after: crate::library_identity::IdentityBefore },
    /// A custom cover was set, replaced or removed: the previous custom file (or none) comes back.
    Cover { art_dir: std::path::PathBuf, key: String, before: crate::change_cover::Previous },
    /// The profile picture was set, replaced or removed: the previous file (or none) comes back. `first_run`: as a seed while nobody chose one.
    Avatar { data_dir: std::path::PathBuf, before: Option<Vec<u8>>, first_run: bool },
    /// "How it starts": a game's chosen program goes back to what it was (a choice, or none).
    LaunchConfig { appid: String, before: Option<crate::launch_setup::StoredConfig> },
    /// A launcher's switch and chosen folder in Settings → Stores (Phase 14a2).
    LauncherPref { launcher: String, enabled: bool, folder: Option<String> },
    /// "New" moved a game's Proton prefix aside (Phase 14c); undo puts it back.
    Prefix { prefix: std::path::PathBuf, aside: std::path::PathBuf },
    /// First run's row goes back to what it was (open again, or removed).
    FirstRun { uuid: String, before: Option<crate::first_run_state::Row> },
    /// "Stop and save": the saved session goes and the recording comes back, paused where it stopped.
    LiveStop { prior: Box<moth_core::live::Live>, stopped_at: chrono::DateTime<chrono::Utc>, saved_row: Option<i64>, device: Option<String>, removed_row: Option<i64> },
    /// An add that attached a program, folder or installed mark to an existing game: they go back to what they were.
    GameLocation { appid: String, before: Box<crate::installed_store::LocationState>, after: Box<crate::installed_store::LocationState> },
    /// "Remove from installed": the install row and the hand-picked program and folder come back as they were.
    RemovedInstall { appid: String, removed: Box<crate::installed_store::Removed> },
    /// "Rebuild" replaced a saved Rewind: the copy it replaced (or none) comes back.
    SavedRewind { uuid: String, scope_key: String, before: Option<Box<crate::rewind_saved::Saved>> },
    /// A file import, game by game: its token takes back every game left, `{token}:{appid}` that one game.
    ImportedGames { uuid: String, games: Vec<crate::data_io::GameUndo> },
    /// Identical twin sessions merged after sync: undo restores each reverted session via `Fact::Restored` while leaving the pair decided so it is not re-merged.
    MergedTwins { targets: Vec<moth_core::events::EventId> },
    /// An inline CSV match decision: restores previous `csv_settled`, `choice_rules`, and `choice_questions` rows.
    CsvMatchDecision {
        key: String,
        prev_settled: Option<String>,
        rule: Option<(String, String, Option<String>)>,
        prev_question: Option<(String, String, String, String, String)>,
    },
    /// One user action that touched several kinds of storage; undone last-in first-out.
    Many(Vec<UndoEntry>),
}

/// A change is already saved: hands out its undo token before the response is built, so the change never
/// exists without one. When building the response fails, the change is undone again (the retry that
/// follows would otherwise apply it twice) and the error says nothing was changed.
pub fn push_then_build<T>(conn: &mut Connection, undo: &UndoStore, entry: UndoEntry, build: impl FnOnce(&Connection) -> std::result::Result<T, String>) -> std::result::Result<(T, String), String> {
    let token = undo.push(entry);
    match build(conn) {
        Ok(built) => Ok((built, token)),
        Err(e) => {
            let lang = crate::repo::language(conn);
            let e = moth_core::i18n::tr(lang, &e);
            if let Some(entry) = undo.take(&token) {
                if let Err(back) = apply(conn, entry) {
                    log::warn!("undo: the change could not be taken back reason={}", moth_core::diag_log::value(&format!("{back:#}")));
                    return Err(moth_core::i18n::tr_with(lang, "{} The change could not be taken back.", &[&e]));
                }
            }
            Err(moth_core::i18n::tr_with(lang, "{} Nothing was changed.", &[&e]))
        }
    }
}

/// The last `CAPACITY` changes, each behind a one-shot token handed to the UI
/// with the change's toast. Lives in memory only: undo is for "oops, not that",
/// not history.
#[derive(Default)]
pub struct UndoStore {
    entries: Mutex<VecDeque<(String, UndoEntry)>>,
    /// Tokens Notifications › Recent changes still shows: a full store drops the oldest other entry first.
    kept: Mutex<Vec<String>>,
    /// Child tokens (e.g., inline CSV match resolutions) that should also be undone when their parent import is undone.
    linked: Mutex<std::collections::HashMap<String, Vec<String>>>,
}

/// At most this many tokens are kept from being dropped, however many the page names.
const KEPT_MAX: usize = 20;

impl UndoStore {
    pub fn push(&self, entry: UndoEntry) -> String {
        let token = uuid::Uuid::new_v4().simple().to_string();
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        self.make_room(&mut entries);
        entries.push_back((token.clone(), entry));
        token
    }

    /// Associates a child undo token with a parent token so undoing the parent also takes and undoes any
    /// still-active child entries in reverse order.
    pub fn link_child(&self, parent: &str, child: &str) {
        if parent.is_empty() || child.is_empty() || parent == child {
            return;
        }
        self.linked.lock().unwrap_or_else(|e| e.into_inner()).entry(parent.to_string()).or_default().push(child.to_string());
    }

    fn make_room(&self, entries: &mut VecDeque<(String, UndoEntry)>) {
        if entries.len() < CAPACITY {
            return;
        }
        let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let oldest_free = entries.iter().position(|(t, _)| !kept.contains(t)).unwrap_or(0);
        if let Some((evicted, _)) = entries.remove(oldest_free) {
            self.linked.lock().unwrap_or_else(|e| e.into_inner()).remove(&evicted);
        }
    }

    /// Names the tokens the Recent changes list shows, so they stay valid while it shows them.
    pub fn keep(&self, tokens: Vec<String>) {
        let mut tokens = tokens;
        tokens.truncate(KEPT_MAX);
        *self.kept.lock().unwrap_or_else(|e| e.into_inner()) = tokens;
    }

    /// Forgets every token; the data they referred to is gone (after Delete all data).
    pub fn clear(&self) {
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.linked.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    #[cfg(test)]
    pub fn held(&self) -> usize {
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Puts back an entry whose undo failed, under its own token, so a retry can find it.
    pub fn put_back(&self, token: &str, entry: UndoEntry) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        self.make_room(&mut entries);
        entries.push_back((token.to_string(), entry));
    }

    pub fn take(&self, token: &str) -> Option<UndoEntry> {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = entries.iter().position(|(t, _)| t == token) {
            let (_, parent) = entries.remove(i)?;
            let child_tokens = self.linked.lock().unwrap_or_else(|e| e.into_inner()).remove(token).unwrap_or_default();
            if child_tokens.is_empty() {
                return Some(parent);
            }
            let mut all = vec![parent];
            for ct in child_tokens {
                if let Some(ci) = entries.iter().position(|(t, _)| t == &ct) {
                    if let Some((_, child)) = entries.remove(ci) {
                        all.push(child);
                    }
                }
            }
            return Some(if all.len() == 1 { all.pop()? } else { UndoEntry::Many(all) });
        }
        let (whole, appid) = token.split_once(':')?;
        let i = entries.iter().position(|(t, _)| t == whole)?;
        let UndoEntry::ImportedGames { uuid, games } = &mut entries[i].1 else { return None };
        let game = games.remove(games.iter().position(|g| g.appid == appid)?);
        let uuid = uuid.clone();
        if games.is_empty() {
            let mut linked = self.linked.lock().unwrap_or_else(|e| e.into_inner());
            let has_live_children = linked
                .get(whole)
                .is_some_and(|children| children.iter().any(|ct| entries.iter().any(|(t, _)| t == ct)));
            if !has_live_children {
                linked.remove(whole);
                entries.remove(i);
            }
        }
        Some(UndoEntry::ImportedGames { uuid, games: vec![game] })
    }
}

impl UndoEntry {
    /// The games an import can take back one by one, under `{token}:{appid}`.
    pub fn imported_games(&self) -> Vec<&str> {
        match self {
            UndoEntry::ImportedGames { games, .. } => games.iter().map(|g| g.appid.as_str()).collect(),
            _ => Vec::new(),
        }
    }

    /// Undoing this changes the live session, so the webview and the tray must hear about it.
    pub fn changes_live(&self) -> bool {
        matches!(self, UndoEntry::LiveStop { .. })
    }

    /// Undoing this changes which cover a game shows, so the webview must refresh its cover map.
    pub fn changes_covers(&self) -> bool {
        matches!(self, UndoEntry::Cover { .. })
    }

    /// Undoing this turns the cover lookup switch back on, which asks for a cover fill.
    pub fn restores_lookup(&self) -> bool {
        matches!(self, UndoEntry::Setting { key, before, .. } if key == moth_core::cover_view::LOOKUP_KEY && before == "true")
    }
}

pub fn apply(conn: &mut Connection, entry: UndoEntry) -> Result<()> {
    apply_retryable(conn, entry).map_err(|b| b.0)
}

/// Undoes the entry. When it fails, answers what is still to undo (the entry itself, or for a
/// `Many` the steps from the failed one on) so the caller can keep it behind its token.
pub fn apply_retryable(conn: &mut Connection, entry: UndoEntry) -> std::result::Result<(), Box<(anyhow::Error, UndoEntry)>> {
    match entry {
        UndoEntry::Many(nested) => {
            let mut entries = Vec::new();
            for e in nested {
                flatten(e, &mut entries);
            }
            let (mut applied, mut stale) = (0, Vec::new());
            while let Some(step) = entries.pop() {
                match apply_ref(conn, &step) {
                    Ok(()) => applied += 1,
                    Err(e) if e.is::<NothingToUndo>() => stale.push(step),
                    Err(e) => {
                        entries.push(step);
                        entries.extend(stale.into_iter().rev());
                        return Err(Box::new((e, UndoEntry::Many(entries))));
                    }
                }
            }
            if applied == 0 && !stale.is_empty() {
                stale.reverse();
                return Err(Box::new((NothingToUndo.into(), UndoEntry::Many(stale))));
            }
            Ok(())
        }
        other => apply_ref(conn, &other).map_err(|e| Box::new((e, other))),
    }
}

fn flatten(entry: UndoEntry, out: &mut Vec<UndoEntry>) {
    match entry {
        UndoEntry::Many(inner) => inner.into_iter().for_each(|e| flatten(e, out)),
        other => out.push(other),
    }
}

fn apply_ref(conn: &mut Connection, entry: &UndoEntry) -> Result<()> {
    match entry {
        UndoEntry::Prefs { uuid, before, after } => {
            let undone = crate::set_events::revert_prefs(conn, uuid, before, after)?;
            if undone.flipped == 0 && undone.blocked > 0 {
                return Err(NothingToUndo.into());
            }
            Ok(())
        }
        UndoEntry::SessionsById { before, after_ids } => repo::restore_sessions_by_id(conn, after_ids, before),
        UndoEntry::Import { session_ids, local_games } => {
            repo::remove_sessions_by_id(conn, session_ids)?;
            repo::remove_local_games(conn, local_games)
        }
        UndoEntry::ImportedHours { uuid, written, before } => crate::imported_hours::restore(conn, uuid, written, before),
        UndoEntry::ImportedGames { uuid, games } => crate::data_io::undo_games(conn, uuid, games),
        UndoEntry::Setting { uuid, key, before, after } => crate::settings::restore_setting_with(conn, uuid, key, before, after, &crate::desktop::reconcile),
        UndoEntry::Identity { before, first_run } => crate::profile::restore_as(conn, before, *first_run),
        UndoEntry::SettingsAdded { uuid, toggles, values } => crate::backup::remove_settings(conn, uuid, toggles, values),
        UndoEntry::Dismissals { uuid, fills, checks } => crate::backup::remove_dismissals(conn, uuid, fills, checks),
        UndoEntry::IgnoredProcesses { keys } => crate::backup::remove_ignored(conn, keys),
        UndoEntry::ChoiceRules { added } => crate::backup::remove_choices(conn, added),
        UndoEntry::Placement { id, answer, before } => crate::placement::restore_decision(conn, id, *answer, before.as_deref()),
        UndoEntry::Unmatched(reverse) => crate::pending_matches::revert(conn, (**reverse).clone()),
        UndoEntry::GameIdentity { before, after } => crate::library_identity::restore(conn, before, after),
        UndoEntry::Cover { art_dir, key, before } => Ok(crate::change_cover::restore_custom(art_dir, key, before)?),
        UndoEntry::Avatar { data_dir, before, first_run } => {
            crate::avatar::restore(data_dir, before)?;
            crate::avatar::record_as(conn, data_dir, *first_run, true)
        }
        UndoEntry::LaunchConfig { appid, before } => crate::launch_setup::restore(conn, appid, before.as_ref()),
        UndoEntry::LauncherPref { launcher, enabled, folder } => crate::launcher_places::restore(conn, launcher, *enabled, folder.clone()),
        UndoEntry::Prefix { prefix, aside } => crate::proton_run::put_back(prefix, aside),
        UndoEntry::FirstRun { uuid, before } => crate::first_run_state::restore(conn, uuid, before),
        UndoEntry::LiveStop { prior, stopped_at, saved_row, device, removed_row } => crate::live::restore_stopped(conn, prior, *stopped_at, *saved_row, device.as_deref(), *removed_row),
        UndoEntry::GameLocation { appid, before, after } => crate::installed_store::restore_location(conn, appid, before, after),
        UndoEntry::RemovedInstall { appid, removed } => crate::installed_store::restore_removed(conn, appid, removed),
        UndoEntry::SavedRewind { uuid, scope_key, before } => crate::rewind_saved::restore(conn, uuid, scope_key, before.as_deref()),
        UndoEntry::MergedTwins { targets } => crate::session_twins::restore_merged(conn, targets),
        UndoEntry::CsvMatchDecision { key, prev_settled, rule, prev_question } => crate::db::write(conn, |tx| {
            match prev_settled {
                Some(choice) => {
                    tx.execute("INSERT OR REPLACE INTO csv_settled (key, choice) VALUES (?1, ?2)", [key, choice])?;
                }
                None => {
                    tx.execute("DELETE FROM csv_settled WHERE key = ?1", [key])?;
                }
            }
            if let Some((kind, scope, prev_choice)) = rule {
                crate::set_events::put(
                    tx,
                    "",
                    "choice_rules",
                    &[kind.as_str(), scope.as_str()],
                    prev_choice.as_deref().map(serde_json::Value::from),
                )?;
            }
            if let Some((id, kind, question, context, raised_at)) = prev_question {
                tx.execute(
                    "INSERT OR REPLACE INTO choice_questions (id, kind, question, context, raised_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                    [id, kind, question, context, raised_at],
                )?;
            }
            Ok(())
        }),
        UndoEntry::Many(entries) => entries.iter().rev().try_for_each(|e| apply_ref(conn, e)),
    }
}

/// Undo found nothing it could put back: what the change touched has been changed again since.
#[derive(Debug)]
pub struct NothingToUndo;

impl std::fmt::Display for NothingToUndo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(moth_core::i18n::i18n_key("Nothing to undo \u{2014} it changed again."))
    }
}

impl std::error::Error for NothingToUndo {}

#[cfg(test)]
mod tests {
    use super::*;

    fn gone_prefix() -> UndoEntry {
        let dir = std::env::temp_dir().join(format!("moth-undo-{}", uuid::Uuid::new_v4()));
        UndoEntry::Prefix { prefix: dir.join("prefix"), aside: dir.join("aside-that-is-gone") }
    }

    #[test]
    fn a_token_the_recent_list_shows_outlives_a_full_store() {
        let store = UndoStore::default();
        let shown = store.push(gone_prefix());
        let dropped = store.push(gone_prefix());
        store.keep(vec![shown.clone()]);
        for _ in 0..CAPACITY {
            store.push(gone_prefix());
        }
        assert_eq!(store.held(), CAPACITY);
        assert!(store.take(&shown).is_some(), "the shown change can still be undone");
        assert!(store.take(&dropped).is_none(), "an unshown older change made room");
    }

    #[test]
    fn keep_holds_the_newest_tokens_the_list_sends_first() {
        let store = UndoStore::default();
        let newest_first: Vec<String> = (0..KEPT_MAX + 5).map(|i| format!("t{i}")).collect();
        store.keep(newest_first.clone());
        assert_eq!(*store.kept.lock().unwrap(), newest_first[..KEPT_MAX]);
    }

    #[test]
    fn a_failed_undo_hands_the_entry_back_and_a_retry_finds_it_under_the_same_token() {
        let mut conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let store = UndoStore::default();
        let token = store.push(gone_prefix());
        let entry = store.take(&token).unwrap();
        let (_, back) = *apply_retryable(&mut conn, entry).unwrap_err();
        store.put_back(&token, back);
        assert_eq!(store.held(), 1);
        assert!(store.take(&token).is_some(), "the second click still finds it");
    }

    #[test]
    fn a_nested_many_resumes_where_it_stopped() {
        let mut conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let uuid = repo::current_user(&conn).unwrap();
        let ok = |key: &str| UndoEntry::Setting { uuid: uuid.clone(), key: key.into(), before: "false".into(), after: repo::toggle_default("art_lookup").unwrap().to_string() };
        let nested = UndoEntry::Many(vec![gone_prefix(), UndoEntry::Many(vec![gone_prefix(), ok("art_lookup")]), ok("auto_sync")]);
        let (_, left) = *apply_retryable(&mut conn, nested).unwrap_err();
        let UndoEntry::Many(rest) = left else { panic!("a Many comes back") };
        assert_eq!(rest.len(), 2, "both prefixes remain, the settings steps that worked are not repeated");
        assert!(rest.iter().all(|e| matches!(e, UndoEntry::Prefix { .. })));
    }

    #[test]
    fn a_many_that_fails_halfway_keeps_only_the_steps_not_yet_undone() {
        let mut conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let uuid = repo::current_user(&conn).unwrap();
        let ok = UndoEntry::Setting { uuid, key: "art_lookup".into(), before: "false".into(), after: repo::toggle_default("art_lookup").unwrap().to_string() };
        let many = UndoEntry::Many(vec![gone_prefix(), ok]);
        let (_, left) = *apply_retryable(&mut conn, many).unwrap_err();
        let UndoEntry::Many(rest) = left else { panic!("a Many comes back") };
        assert_eq!(rest.len(), 1, "the step that worked is not done twice");
        assert!(matches!(rest[0], UndoEntry::Prefix { .. }));
        assert!(apply(&mut conn, UndoEntry::Many(rest)).is_err(), "and the failing one still fails");
    }



    #[test]
    fn store_hands_out_each_token_once_and_forgets_the_oldest() {
        let store = UndoStore::default();
        let first = store.push(UndoEntry::Import { session_ids: vec![], local_games: vec![] });
        for _ in 0..CAPACITY {
            store.push(UndoEntry::Import { session_ids: vec![], local_games: vec![] });
        }
        assert!(store.take(&first).is_none());
        let token = store.push(UndoEntry::Import { session_ids: vec![], local_games: vec![] });
        assert!(store.take(&token).is_some());
        assert!(store.take(&token).is_none());
    }

    fn round_trip(change: impl Fn(&mut Prefs), seed: impl Fn(&mut Prefs)) -> (Prefs, Prefs) {
        let mut conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let uuid = repo::current_user(&conn).unwrap();
        let mut start = repo::load_prefs(&conn, &uuid).unwrap();
        seed(&mut start);
        repo::save_prefs(&conn, &uuid, &start).unwrap();
        let before = repo::load_prefs(&conn, &uuid).unwrap();
        let mut after = before.clone();
        change(&mut after);
        repo::save_prefs(&conn, &uuid, &after).unwrap();
        apply(&mut conn, UndoEntry::Prefs { uuid: uuid.clone(), before: Box::new(before.clone()), after: Box::new(after) }).unwrap();
        (before, repo::load_prefs(&conn, &uuid).unwrap())
    }

    macro_rules! set_like_undo {
        ($name:ident, $field:ident) => {
            #[test]
            fn $name() {
                let (before, undone) = round_trip(|p| p.$field.push("100".into()), |p| p.$field = vec!["300".into()]);
                assert_eq!(undone.$field, before.$field);
                assert_eq!(undone.$field, vec!["300".to_string()]);
            }
        };
    }
    set_like_undo!(undo_a_hide_whose_appid_sorts_first, hidden);
    set_like_undo!(undo_a_wishlist_add_whose_appid_sorts_first, wishlist);
    set_like_undo!(undo_a_wishlist_alert_whose_appid_sorts_first, wishlist_alerts);
    set_like_undo!(undo_an_endless_add_whose_appid_sorts_first, endless);
    set_like_undo!(undo_a_dismissed_gap_whose_key_sorts_first, dismissed_gaps);
    set_like_undo!(undo_a_dismissed_import_whose_appid_sorts_first, dismissed_wishlist_import);

    #[test]
    fn undo_a_finished_before_moth_add_whose_appid_sorts_first() {
        let seed = |p: &mut Prefs| {
            p.completed.insert("300".into(), "2026-01-01".into());
            p.completed.insert("100".into(), "2026-01-02".into());
            p.finished_before_moth = vec!["300".into()];
        };
        let (_, undone) = round_trip(|p| p.finished_before_moth.push("100".into()), seed);
        assert_eq!(undone.finished_before_moth, vec!["300".to_string()]);
    }

    #[test]
    fn undo_a_shelf_tag_whose_shelf_name_sorts_first() {
        let seed = |p: &mut Prefs| p.tags.insert("9".into(), vec!["Zeta".into()]).map(|_| ()).unwrap_or(());
        let (_, undone) = round_trip(|p| p.tags.get_mut("9").unwrap().push("Alpha".into()), seed);
        assert_eq!(undone.tags.get("9"), Some(&vec!["Zeta".to_string()]));
    }

    #[test]
    fn undo_keeps_the_order_of_up_next() {
        let (before, undone) = round_trip(|p| p.selected.push("100".into()), |p| p.selected = vec!["300".into(), "200".into()]);
        assert_eq!(undone.selected, before.selected);
        assert_eq!(undone.selected, vec!["300".to_string(), "200".to_string()]);
    }



    fn db_with(edit: impl Fn(&mut Prefs)) -> (Connection, String, Prefs) {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let uuid = repo::current_user(&conn).unwrap();
        let mut p = repo::load_prefs(&conn, &uuid).unwrap();
        edit(&mut p);
        repo::save_prefs(&conn, &uuid, &p).unwrap();
        (conn, uuid, p)
    }

    fn change_again(conn: &mut Connection, uuid: &str, edit: impl Fn(&mut Prefs)) -> Prefs {
        let mut p = repo::load_prefs(conn, uuid).unwrap();
        edit(&mut p);
        repo::save_prefs(conn, uuid, &p).unwrap();
        p
    }

    #[test]
    fn hide_a_hide_b_undo_a_shows_only_a() {
        let (mut conn, uuid, before) = db_with(|_| {});
        let after_a = change_again(&mut conn, &uuid, |p| p.hidden.push("A".into()));
        change_again(&mut conn, &uuid, |p| p.hidden.push("B".into()));
        apply(&mut conn, UndoEntry::Prefs { uuid: uuid.clone(), before: Box::new(before), after: Box::new(after_a) }).unwrap();
        assert_eq!(repo::load_prefs(&conn, &uuid).unwrap().hidden, vec!["B".to_string()]);
    }


    #[test]
    fn finish_a_then_b_undo_a_keeps_b_finished() {
        let (mut conn, uuid, before) = db_with(|_| {});
        let after_a = change_again(&mut conn, &uuid, |p| {
            p.completed.insert("A".into(), "2026-01-01".into());
        });
        change_again(&mut conn, &uuid, |p| {
            p.completed.insert("B".into(), "2026-01-02".into());
        });
        apply(&mut conn, UndoEntry::Prefs { uuid: uuid.clone(), before: Box::new(before), after: Box::new(after_a) }).unwrap();
        let now = repo::load_prefs(&conn, &uuid).unwrap();
        assert_eq!(now.completed.keys().collect::<Vec<_>>(), vec!["B"]);
    }

    #[test]
    fn undoing_an_older_removal_adds_back_only_that_element() {
        let (mut conn, uuid, _) = db_with(|p| p.hidden = vec!["A".into(), "B".into()]);
        let before = repo::load_prefs(&conn, &uuid).unwrap();
        let after_a = change_again(&mut conn, &uuid, |p| p.hidden.retain(|a| a != "A"));
        change_again(&mut conn, &uuid, |p| p.hidden.retain(|a| a != "B"));
        apply(&mut conn, UndoEntry::Prefs { uuid: uuid.clone(), before: Box::new(before), after: Box::new(after_a) }).unwrap();
        assert_eq!(repo::load_prefs(&conn, &uuid).unwrap().hidden, vec!["A".to_string()]);
    }

    #[test]
    fn a_conflicting_undo_errors_and_keeps_its_token() {
        let (mut conn, uuid, before) = db_with(|_| {});
        let after = change_again(&mut conn, &uuid, |p| p.selected = vec!["1".into()]);
        change_again(&mut conn, &uuid, |p| p.selected = vec!["2".into(), "1".into()]);
        let store = UndoStore::default();
        let token = store.push(UndoEntry::Prefs { uuid: uuid.clone(), before: Box::new(before), after: Box::new(after) });
        let entry = store.take(&token).unwrap();
        let (err, back) = *apply_retryable(&mut conn, entry).unwrap_err();
        assert!(err.is::<NothingToUndo>());
        assert!(err.to_string().starts_with("Nothing to undo"));
        store.put_back(&token, back);
        assert!(store.take(&token).is_some(), "the token is still there");
        assert_eq!(repo::load_prefs(&conn, &uuid).unwrap().selected, vec!["2".to_string(), "1".to_string()]);
    }

    #[test]
    fn undo_reverts_the_events_it_made_and_the_log_matches_the_table() {
        let (mut conn, uuid, before) = db_with(|_| {});
        let after = change_again(&mut conn, &uuid, |p| {
            p.hidden.push("A".into());
            p.plan_pins.insert("A".into(), 1);
        });
        let reverted = |c: &Connection| c.query_row::<i64, _, _>("SELECT count(*) FROM event_log WHERE kind = 'reverted'", [], |r| r.get(0)).unwrap();
        assert_eq!(reverted(&conn), 0);
        apply(&mut conn, UndoEntry::Prefs { uuid: uuid.clone(), before: Box::new(before), after: Box::new(after) }).unwrap();
        assert_eq!(reverted(&conn), 2, "one revert per row the change set");
        let now = repo::load_prefs(&conn, &uuid).unwrap();
        assert!(now.hidden.is_empty() && now.plan_pins.is_empty());
        assert!(crate::set_events::recorded_matches_lists(&conn).unwrap());
    }

    #[test]
    fn a_remote_value_set_after_the_change_is_not_undone() {
        let (mut conn, uuid, before) = db_with(|p| {
            p.completed.insert("A".into(), "2026-01-01".into());
        });
        let after = change_again(&mut conn, &uuid, |p| {
            p.completed.insert("A".into(), "2026-02-02".into());
        });
        change_again(&mut conn, &uuid, |p| {
            p.completed.insert("A".into(), "2026-03-03".into());
        });
        let err = apply(&mut conn, UndoEntry::Prefs { uuid: uuid.clone(), before: Box::new(before), after: Box::new(after) }).unwrap_err();
        assert!(err.is::<NothingToUndo>());
        assert_eq!(repo::load_prefs(&conn, &uuid).unwrap().completed["A"], "2026-03-03");
    }

    #[test]
    fn a_many_skips_a_stale_step_and_still_undoes_the_rest() {
        let (mut conn, uuid, before) = db_with(|_| {});
        let after = change_again(&mut conn, &uuid, |p| p.selected = vec!["1".into()]);
        change_again(&mut conn, &uuid, |p| p.selected = vec!["2".into()]);
        let stale = UndoEntry::Prefs { uuid: uuid.clone(), before: Box::new(before), after: Box::new(after) };
        let fine = UndoEntry::Setting { uuid: uuid.clone(), key: "art_lookup".into(), before: "false".into(), after: repo::toggle_default("art_lookup").unwrap().to_string() };
        apply(&mut conn, UndoEntry::Many(vec![stale, fine])).unwrap();
        assert_eq!(repo::load_prefs(&conn, &uuid).unwrap().selected, vec!["2".to_string()]);
    }

    #[test]
    fn a_response_that_cannot_be_built_takes_the_saved_change_back() {
        let (mut conn, uuid, before) = db_with(|_| {});
        let after = change_again(&mut conn, &uuid, |p| p.hidden.push("A".into()));
        let undo = UndoStore::default();
        let entry = || UndoEntry::Prefs { uuid: uuid.clone(), before: Box::new(before.clone()), after: Box::new(after.clone()) };
        let err = push_then_build(&mut conn, &undo, entry(), |_| Err::<(), _>("The view broke.".to_string())).unwrap_err();
        assert!(err.contains("Nothing was changed"), "{err}");
        assert!(repo::load_prefs(&conn, &uuid).unwrap().hidden.is_empty());
        assert_eq!(undo.held(), 0);

        let (_, token) = push_then_build(&mut conn, &undo, entry(), |_| Ok(())).unwrap();
        assert!(undo.take(&token).is_some(), "the token exists as soon as the change does");
    }

    #[test]
    fn undoing_a_setting_another_device_changed_since_is_refused() {
        let (conn, uuid, _) = db_with(|_| {});
        repo::set_settings_toggle(&conn, &uuid, "art_lookup", false).unwrap();
        let err = crate::settings::restore_setting_with(&conn, &uuid, "art_lookup", "false", "true", &|_: &Connection| {}).unwrap_err();
        assert!(err.is::<NothingToUndo>());
        assert!(!repo::load_settings_toggles(&conn, &uuid).unwrap()["art_lookup"]);
    }

    #[test]
    fn undoing_start_at_login_reconciles_the_login_entry() {
        let (conn, uuid, _) = db_with(|_| {});
        let calls = std::cell::Cell::new(0);
        let hook = |_: &Connection| calls.set(calls.get() + 1);
        let now = |key: &str| repo::toggle_default(key).unwrap().to_string();
        crate::settings::restore_setting_with(&conn, &uuid, crate::desktop::START_AT_LOGIN_KEY, "false", &now(crate::desktop::START_AT_LOGIN_KEY), &hook).unwrap();
        assert_eq!(calls.get(), 1);
        crate::settings::restore_setting_with(&conn, &uuid, "art_lookup", "false", &now("art_lookup"), &hook).unwrap();
        assert_eq!(calls.get(), 1, "a setting with no outside effect does not touch the login entry");
    }
}
