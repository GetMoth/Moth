use chrono::NaiveDate;
use moth_core::i18n::{tr, tr_with, Lang};
use moth_core::licence::{self, Licence, Verdict};
use rusqlite::{params, Connection};

use crate::repo;

const KEY: &str = "licences";
const PUBLIC_KEY_HEX: &str = include_str!("../licence_public_key.hex");

pub fn public_key() -> Option<[u8; 32]> {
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

fn stored(conn: &Connection, user: &str) -> Vec<String> {
    conn.query_row("SELECT value FROM settings_values WHERE uuid = ?1 AND key = ?2", params![user, KEY], |r| r.get::<_, String>(0))
        .map(|text| text.split_whitespace().map(String::from).collect())
        .unwrap_or_default()
}

pub fn held(conn: &Connection, public: &[u8; 32]) -> Vec<Licence> {
    let Ok(user) = repo::current_user(conn) else { return Vec::new() };
    stored(conn, &user).iter().filter_map(|t| licence::read(t, public)).collect()
}

pub fn held_here(conn: &Connection) -> Vec<Licence> {
    public_key().map(|p| held(conn, &p)).unwrap_or_default()
}

pub fn import(conn: &Connection, token: &str, public: &[u8; 32], today: NaiveDate, lang: Lang) -> Result<String, String> {
    let wrong = || tr(lang, "That key is not a Moth key. Paste the whole text from the email.");
    let l = licence::read(token, public).ok_or_else(wrong)?;
    match licence::judge(&l, today) {
        Verdict::Wrong => return Err(wrong()),
        Verdict::NotYet { on } => return Err(tr_with(lang, "This key starts on {}.", &[&on.to_string()])),
        Verdict::Expired { on } => return Err(tr_with(lang, "This key ended on {}.", &[&on.to_string()])),
        Verdict::Valid { .. } => {}
    }
    let user = repo::current_user(conn).map_err(|e| e.to_string())?;
    let already = stored(conn, &user).iter().filter_map(|t| licence::read(t, public)).find(|o| o.id == l.id);
    if already.is_some_and(|o| o.expires > l.expires) {
        return Ok(tr(lang, "You already have a newer version of this key."));
    }
    let clean: String = token.chars().filter(|c| !c.is_whitespace()).collect();
    let mut kept: Vec<String> = stored(conn, &user).into_iter().filter(|t| licence::read(t, public).is_some_and(|o| o.id != l.id)).collect();
    kept.push(clean);
    conn.execute("INSERT INTO settings_values (uuid, key, value) VALUES (?1, ?2, ?3) ON CONFLICT(uuid, key) DO UPDATE SET value = excluded.value", params![user, KEY, kept.join("\n")])
        .map_err(|e| e.to_string())?;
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
        assert!(import(&conn, "junk", &public, day("2026-11-02"), Lang::English).unwrap_err().contains("not a Moth key"));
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
}
