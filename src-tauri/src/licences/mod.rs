//! The theme keys this profile holds. Each licence is its own `settings_values` row, `licence:<id>` with the
//! token as the value, written through `set_events::put` so it is a synced row: keys reach paired devices
//! (THEMES_SPEC decision 3), and a renewal (a newer token for the same id) replaces the older copy everywhere.
//! A copy that runs shorter never replaces a longer one: not on import, and not when sync applies one
//! (`keeps_current`, called by `set_events::apply_row`). Before 2026-11-14 every token sat in one device-only
//! row, `licences`; it is still read, and moved to per-id rows on the first write (`migrate`).

pub mod commands;
pub mod net;
pub mod theme_packs;
pub mod upkeep;

pub use commands::*;

use chrono::NaiveDate;
use moth_core::device_settings::LICENCE_KEY_PREFIX;
use moth_core::i18n::{tr, tr_with, Lang};
use moth_core::licence::{self, KeyProblem, Licence, Verdict};
use rusqlite::{params, Connection};
use std::io::{ErrorKind, Read};
use std::path::Path;

use crate::repo;

/// The old one-row store: every token in one value, separated by whitespace.
const OLD_KEY: &str = "licences";
const MAX_ID: usize = 128;
const PUBLIC_KEY_HEX: &str = include_str!("../../licence_public_key.hex");
/// A key file is read under the cap a paste is looked at under (`licence::MAX_PASTE`, 64 KiB).
pub const KEY_FILE_CAP: u64 = licence::MAX_PASTE as u64;

#[cfg(test)]
thread_local! {
    static TEST_KEY: std::cell::Cell<Option<[u8; 32]>> = const { std::cell::Cell::new(None) };
}

/// Tests sign with their own seed; this makes `public_key` answer with its public half on this thread.
#[cfg(test)]
pub fn use_test_key(seed: &[u8; 32]) {
    TEST_KEY.with(|k| k.set(Some(licence::public_key(seed))));
}

pub fn public_key() -> Option<[u8; 32]> {
    #[cfg(test)]
    if let Some(key) = TEST_KEY.with(std::cell::Cell::get) {
        return Some(key);
    }
    let hex = PUBLIC_KEY_HEX.trim();
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The row key of one licence, or None for an id a row key cannot carry (empty, too long, a control character).
fn row_key(id: &str) -> Option<String> {
    (!id.is_empty() && id.len() <= MAX_ID && !id.chars().any(char::is_control)).then(|| format!("{LICENCE_KEY_PREFIX}{id}"))
}

/// The per-id rows (`licence:<id>`).
fn rows(conn: &Connection, user: &str) -> Vec<String> {
    let Ok(mut stmt) = conn.prepare("SELECT value FROM settings_values WHERE uuid = ?1 AND substr(key, 1, ?2) = ?3 ORDER BY key") else { return Vec::new() };
    stmt.query_map(params![user, LICENCE_KEY_PREFIX.len() as i64, LICENCE_KEY_PREFIX], |r| r.get::<_, String>(0)).map(|rows| rows.flatten().collect()).unwrap_or_default()
}

/// The tokens of the old one-row store, until `migrate` has moved them.
fn old_row(conn: &Connection, user: &str) -> Option<Vec<String>> {
    conn.query_row("SELECT value FROM settings_values WHERE uuid = ?1 AND key = ?2", params![user, OLD_KEY], |r| r.get::<_, String>(0)).ok().map(|text| text.split_whitespace().map(String::from).collect())
}

pub fn held(conn: &Connection, public: &[u8; 32]) -> Vec<Licence> {
    held_tokens(conn, public).into_iter().map(|(l, _)| l).collect()
}

/// The held licences with the token each was read from (a renewal sends the token back to the service): the
/// union of the per-id rows and the old one-row store, one copy per id, the longest-running.
pub fn held_tokens(conn: &Connection, public: &[u8; 32]) -> Vec<(Licence, String)> {
    let Ok(user) = repo::current_user(conn) else { return Vec::new() };
    let tokens = rows(conn, &user).into_iter().chain(old_row(conn, &user).unwrap_or_default());
    licence::one_per_id(tokens.filter_map(|t| licence::read(&t, public).map(|l| (l, t))).collect())
}

pub fn held_here(conn: &Connection) -> Vec<Licence> {
    public_key().map(|p| held(conn, &p)).unwrap_or_default()
}

/// Writes one token as its licence's own synced row.
fn put_row(conn: &Connection, user: &str, key: &str, token: &str) -> anyhow::Result<()> {
    crate::set_events::put(conn, user, "settings_values", &[key], Some(serde_json::Value::from(token)))?;
    Ok(())
}

/// Moves the old one-row store to one row per licence id (a row that already runs longer is kept) and removes
/// the old row. Answers how many rows it wrote. Nothing to do once it has run.
pub fn migrate(conn: &Connection, public: &[u8; 32]) -> anyhow::Result<usize> {
    let user = repo::current_user(conn)?;
    let Some(old) = old_row(conn, &user) else { return Ok(0) };
    crate::db::write(conn, |conn| {
        let current: Vec<Licence> = rows(conn, &user).iter().filter_map(|t| licence::read(t, public)).collect();
        let mut wrote = 0;
        for (l, token) in licence::one_per_id(old.into_iter().filter_map(|t| licence::read(&t, public).map(|l| (l, t))).collect()) {
            let Some(key) = row_key(&l.id) else { continue };
            if current.iter().find(|c| c.id == l.id).is_none_or(|c| licence::replaces(c, &l)) {
                put_row(conn, &user, &key, &token)?;
                wrote += 1;
            }
        }
        conn.execute("DELETE FROM settings_values WHERE uuid = ?1 AND key = ?2", params![user, OLD_KEY])?;
        Ok(wrote)
    })
}

/// For sync: whether the row this device holds should stay rather than take a copy another device sent, because
/// both are the same licence and the one here runs longer. Anything that does not read as a licence is left to
/// the log's order.
pub fn keeps_current(current: &str, incoming: &str) -> bool {
    let Some(public) = public_key() else { return false };
    match (licence::read(current, &public), licence::read(incoming, &public)) {
        (Some(here), Some(sent)) => here.id == sent.id && !licence::replaces(&here, &sent),
        _ => false,
    }
}

/// What the Theme key row says when no key was found in the text (`licence::find_key`).
pub fn problem_text(lang: Lang, problem: KeyProblem) -> String {
    match problem {
        KeyProblem::Empty => tr(lang, "That's empty. Paste the key from the email."),
        KeyProblem::TooLong => tr(lang, "That's too long to be a key."),
        KeyProblem::Path => tr(lang, "That's where the file is, not the key. Use Load from file."),
        KeyProblem::CutOff => tr(lang, "This key is cut off. Copy the whole key from the email."),
        KeyProblem::BadCode => tr(lang, "That code doesn't look right. Codes look like MOTH-XXXX-XXXX-XXXX-XXXX."),
        KeyProblem::Several => tr(lang, "There's more than one key here. Add them one at a time."),
        KeyProblem::NotAKey => tr(lang, "Not a Moth key. Paste the whole text from the email."),
    }
}

/// The text of a key file dropped on the window, at most `KEY_FILE_CAP` bytes. Only a regular file is read
/// (`bounded::read_file`): a folder, FIFO or device is refused unread.
pub fn read_key_file(path: &Path, lang: Lang) -> Result<String, String> {
    key_text(crate::bounded::read_file(path, KEY_FILE_CAP).map_err(|e| e.kind() == ErrorKind::FileTooLarge), lang)
}

/// The text of a key file the Open dialog handed back (on a phone a `content://` file, which has no path),
/// at most `KEY_FILE_CAP` bytes.
pub fn read_key_from(file: impl Read, lang: Lang) -> Result<String, String> {
    key_text(crate::bounded::read(file, KEY_FILE_CAP).map_err(|e| matches!(e, crate::bounded::Refused::TooLarge(_))), lang)
}

/// Bytes that are not UTF-8 are replaced, so a file that is not text is "Not a Moth key" like any other.
fn key_text(read: Result<Vec<u8>, bool>, lang: Lang) -> Result<String, String> {
    match read {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Err(true) => Err(problem_text(lang, KeyProblem::TooLong)),
        Err(false) => Err(tr(lang, "Couldn't read that file.")),
    }
}

pub fn import(conn: &Connection, token: &str, public: &[u8; 32], today: NaiveDate, lang: Lang) -> Result<String, String> {
    let wrong = || tr(lang, "Not a Moth key. Paste the whole text from the email.");
    let l = licence::read(token, public).ok_or_else(wrong)?;
    match licence::judge(&l, today) {
        Verdict::Wrong => return Err(wrong()),
        Verdict::NotYet { on } => return Err(tr_with(lang, "This key starts on {}.", &[&on.to_string()])),
        Verdict::Expired { on } => return Err(tr_with(lang, "This key ended on {}.", &[&on.to_string()])),
        Verdict::Valid { .. } => {}
    }
    let key = row_key(&l.id).ok_or_else(wrong)?;
    let user = repo::current_user(conn).map_err(|e| e.to_string())?;
    migrate(conn, public).map_err(|e| e.to_string())?;
    if held(conn, public).iter().any(|o| o.id == l.id && !licence::replaces(o, &l)) {
        return Ok(tr(lang, "You already have a newer version of this key."));
    }
    let clean: String = token.chars().filter(|c| !c.is_whitespace()).collect();
    put_row(conn, &user, &key, &clean).map_err(|e| e.to_string())?;
    Ok(tr(lang, "Key added. Your themes are unlocked."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use moth_core::licence::{member_licence, pack_licence, sign, PackKey};

    const SEED: [u8; 32] = [7; 32];

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn conn() -> Connection {
        crate::db::open(std::path::Path::new(":memory:")).unwrap()
    }

    fn token(l: &Licence) -> String {
        sign(l, &SEED)
    }

    fn keys() -> Vec<PackKey> {
        vec![PackKey { theme: "void".into(), key: "k".into() }]
    }

    #[test]
    fn a_valid_key_is_stored_and_read_back_and_a_second_one_with_the_same_id_replaces_it() {
        let conn = conn();
        let public = licence::public_key(&SEED);
        let first = member_licence("M", "a", keys(), day("2026-11-01"));
        assert!(import(&conn, &token(&first), &public, day("2026-11-02"), Lang::English).is_ok());
        let renewed = member_licence("M", "a", keys(), day("2026-12-01"));
        assert!(import(&conn, &token(&renewed), &public, day("2026-12-02"), Lang::English).is_ok());
        let held = held(&conn, &public);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].issued, day("2026-12-01"));
    }

    #[test]
    fn an_older_key_never_replaces_a_newer_one_with_the_same_id() {
        let conn = conn();
        let public = licence::public_key(&SEED);
        let newer = member_licence("M", "a", keys(), day("2026-12-01"));
        import(&conn, &token(&newer), &public, day("2026-12-02"), Lang::English).unwrap();
        let older = member_licence("M", "a", keys(), day("2026-11-01"));
        let said = import(&conn, &token(&older), &public, day("2026-12-02"), Lang::English).unwrap();
        assert!(said.contains("newer version"));
        assert_eq!(held(&conn, &public)[0].issued, day("2026-12-01"));
    }

    #[test]
    fn junk_a_foreign_key_and_an_ended_key_are_refused_with_a_reason() {
        let conn = conn();
        let public = licence::public_key(&SEED);
        assert!(import(&conn, "junk", &public, day("2026-11-02"), Lang::English).unwrap_err().contains("Not a Moth key"));
        let other = sign(&pack_licence("P", "a", vec!["void".into()], keys(), day("2026-11-01")), &[9; 32]);
        assert!(import(&conn, &other, &public, day("2026-11-02"), Lang::English).is_err());
        let ended = member_licence("M", "a", keys(), day("2026-01-01"));
        assert!(import(&conn, &token(&ended), &public, day("2026-11-02"), Lang::English).unwrap_err().contains("ended on 2026-02-08"));
        assert!(held(&conn, &public).is_empty());
    }

    #[test]
    fn this_build_without_a_public_key_holds_nothing() {
        if public_key().is_none() {
            assert!(held_here(&conn()).is_empty());
        }
    }

    fn user(conn: &Connection) -> String {
        repo::current_user(conn).unwrap()
    }

    fn row_keys(conn: &Connection) -> Vec<String> {
        let mut stmt = conn.prepare("SELECT key FROM settings_values WHERE key LIKE 'licence%' ORDER BY key").unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().flatten().collect()
    }

    fn put_old_row(conn: &Connection, tokens: &[String]) {
        conn.execute("INSERT INTO settings_values (uuid, key, value) VALUES (?1, 'licences', ?2)", params![user(conn), tokens.join("\n")]).unwrap();
    }

    #[test]
    fn each_key_is_its_own_synced_row_recorded_in_the_log() {
        let conn = conn();
        let public = licence::public_key(&SEED);
        let member = member_licence("M-1", "a", keys(), day("2026-11-01"));
        let pack = pack_licence("P-1", "a", vec!["void".into()], keys(), day("2026-11-01"));
        import(&conn, &token(&member), &public, day("2026-11-02"), Lang::English).unwrap();
        import(&conn, &token(&pack), &public, day("2026-11-02"), Lang::English).unwrap();
        assert_eq!(row_keys(&conn), ["licence:M-1", "licence:P-1"]);
        let logged = crate::set_events::rows(&conn, "settings_values").unwrap();
        assert!(logged.iter().any(|(k, v)| k.last().map(String::as_str) == Some("licence:M-1") && v.as_str() == Some(token(&member).as_str())));
        assert_eq!(held(&conn, &public).len(), 2);
    }

    #[test]
    fn the_old_one_row_store_is_read_until_moved_and_held_is_the_union_one_copy_per_id() {
        let conn = conn();
        let public = licence::public_key(&SEED);
        let old_member = member_licence("M", "a", keys(), day("2026-11-01"));
        let new_member = member_licence("M", "a", keys(), day("2026-12-01"));
        let pack = pack_licence("P", "a", vec!["void".into()], keys(), day("2026-11-01"));
        put_old_row(&conn, &[token(&old_member), token(&pack), "junk".into()]);
        crate::set_events::put(&conn, &user(&conn), "settings_values", &["licence:M"], Some(serde_json::Value::from(token(&new_member)))).unwrap();
        let mut ids: Vec<(String, NaiveDate)> = held(&conn, &public).into_iter().map(|l| (l.id, l.expires)).collect();
        ids.sort();
        assert_eq!(ids, [("M".to_string(), new_member.expires), ("P".to_string(), pack.expires)], "the old row still counts, and the longer copy of M wins");

        assert_eq!(migrate(&conn, &public).unwrap(), 1, "only P is written: the row for M already runs longer");
        assert_eq!(row_keys(&conn), ["licence:M", "licence:P"], "the old row is gone");
        assert_eq!(held(&conn, &public).iter().find(|l| l.id == "M").unwrap().expires, new_member.expires);
        assert_eq!(migrate(&conn, &public).unwrap(), 0, "nothing left to move");
    }

    #[test]
    fn the_first_import_moves_the_old_row() {
        let conn = conn();
        let public = licence::public_key(&SEED);
        let pack = pack_licence("P", "a", vec!["void".into()], keys(), day("2026-11-01"));
        put_old_row(&conn, &[token(&pack)]);
        let member = member_licence("M", "a", keys(), day("2026-11-01"));
        import(&conn, &token(&member), &public, day("2026-11-02"), Lang::English).unwrap();
        assert_eq!(row_keys(&conn), ["licence:M", "licence:P"]);
    }

    #[test]
    fn sync_keeps_the_longer_copy_of_the_same_key() {
        use_test_key(&SEED);
        let old = token(&member_licence("M", "a", keys(), day("2026-11-01")));
        let new = token(&member_licence("M", "a", keys(), day("2026-12-01")));
        let other = token(&member_licence("N", "a", keys(), day("2026-11-01")));
        assert!(keeps_current(&new, &old));
        assert!(!keeps_current(&old, &new));
        assert!(!keeps_current(&new, &new));
        assert!(!keeps_current(&new, &other), "another licence is not compared");
        assert!(!keeps_current("junk", &old));
        assert!(!keeps_current(&new, "junk"), "what does not read as a licence follows the log");
    }

    fn temp_file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-licences-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_key_file_is_read_whole_up_to_the_cap_and_its_key_imports_like_a_paste() {
        let conn = conn();
        let public = licence::public_key(&SEED);
        let t = token(&pack_licence("P", "a", vec!["void".into()], keys(), day("2026-11-01")));
        let email = format!("Your Moth key\r\n\r\nKey: {}\r\n> {}\r\n", &t[..80], &t[80..]);
        let path = temp_file("moth.mothlicence", email.as_bytes());
        let text = read_key_file(&path, Lang::English).unwrap();
        assert_eq!(text, email);
        let found = crate::licences::upkeep::token_for(&text, Lang::English, &|_| panic!("a token is not sent anywhere")).unwrap();
        assert_eq!(found, t, "the clean token is what is stored");
        assert!(import(&conn, &found, &public, day("2026-11-02"), Lang::English).is_ok());
        assert_eq!(held(&conn, &public).len(), 1);
        let filled = format!("{t}{}", " ".repeat(KEY_FILE_CAP as usize - t.len()));
        assert_eq!(read_key_from(filled.as_bytes(), Lang::English).as_deref(), Ok(filled.as_str()), "exactly the cap is read");
    }

    #[test]
    fn a_key_file_over_the_cap_is_refused_unread_and_says_so() {
        let big = vec![b'a'; KEY_FILE_CAP as usize + 1];
        let path = temp_file("big.mothlicence", &big);
        let too_long = "That's too long to be a key.";
        assert_eq!(read_key_file(&path, Lang::English).unwrap_err(), too_long);
        assert_eq!(read_key_from(&big[..], Lang::English).unwrap_err(), too_long);
        let endless = std::io::repeat(b'M');
        assert_eq!(read_key_from(endless, Lang::English).unwrap_err(), too_long, "a source that never ends stops at the cap");
    }

    #[test]
    fn a_missing_file_a_folder_or_one_that_is_not_text_says_what_happened() {
        let path = temp_file("x.mothlicence", b"");
        let couldnt = "Couldn't read that file.";
        assert_eq!(read_key_file(&path.with_file_name("gone.mothlicence"), Lang::English).unwrap_err(), couldnt);
        assert_eq!(read_key_file(path.parent().unwrap(), Lang::English).unwrap_err(), couldnt, "a folder is not read");
        assert_eq!(read_key_file(&path, Lang::English).as_deref(), Ok(""), "an empty file reads as empty text");
        assert_eq!(problem_text(Lang::English, licence::find_key("").unwrap_err()), "That's empty. Paste the key from the email.");
        let binary = temp_file("x.png", &[0x89, b'P', b'N', b'G', 0xff, 0xfe, 0]);
        let text = read_key_file(&binary, Lang::English).unwrap();
        assert_eq!(problem_text(Lang::English, licence::find_key(&text).unwrap_err()), "Not a Moth key. Paste the whole text from the email.");
    }

    #[test]
    fn each_problem_has_its_own_sentence_in_the_persons_language() {
        use KeyProblem::*;
        let all = [Empty, TooLong, Path, CutOff, BadCode, Several, NotAKey];
        let english: Vec<String> = all.iter().map(|p| problem_text(Lang::English, *p)).collect();
        let mut unique = english.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), all.len(), "{english:?}");
        assert_eq!(problem_text(Lang::English, NotAKey), "Not a Moth key. Paste the whole text from the email.", "anything else keeps today's sentence");
        assert_ne!(problem_text(Lang::German, NotAKey), english[6]);
    }

    #[test]
    fn an_id_a_row_key_cannot_carry_is_refused() {
        let conn = conn();
        let public = licence::public_key(&SEED);
        for id in ["", "a\u{1f}b", &"x".repeat(MAX_ID + 1)] {
            let l = pack_licence(id, "a", vec!["void".into()], keys(), day("2026-11-01"));
            assert!(import(&conn, &token(&l), &public, day("2026-11-02"), Lang::English).unwrap_err().contains("Not a Moth key"), "{id:?}");
        }
        assert!(row_keys(&conn).is_empty());
    }
}
