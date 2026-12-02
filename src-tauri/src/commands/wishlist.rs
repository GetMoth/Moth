
use rusqlite::Connection;


use crate::repo;

use super::*;

/// Extensions serve_art (lib.rs) maps to a Content-Type; keep both lists in sync.
pub const ART_EXTENSIONS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

// MOTH_V2_SPEC.md Phase 8 review: a malformed Steam App ID must surface a validation error, not silently downgrade to a name-only local: entry.
pub(super) fn validate_wishlist_appid(appid: Option<String>) -> Result<Option<String>, String> {
    let appid = appid.map(|a| a.trim().to_string()).filter(|a| !a.is_empty());
    if let Some(raw) = &appid {
        if !raw.chars().all(|c| c.is_ascii_digit()) {
            return Err("Steam App ID must be numeric".to_string());
        }
    }
    Ok(appid)
}

pub(crate) fn add_to_wishlist_cmd(conn: &Connection, prefs: &mut crate::prefs::Prefs, name: &str, appid: Option<String>, today: &str) -> Result<String, String> {
    let appid = validate_wishlist_appid(appid)?;
    if name.is_empty() && appid.is_none() {
        return Err("name or appid is required".to_string());
    }
    let resolved = resolve_or_create_appid(conn, name, appid.as_deref())?;
    // MOTH_V2_SPEC.md Phase 8 review: a Steam appid the user doesn't own yet has no local_games row and isn't in owned_games either, so views::merged_owned never turns it into a GameCard -- register its name the same way a hand-added local: game gets one, so it renders in "Coming soon".
    if appid.is_some() && !name.is_empty() {
        repo::insert_local_game(conn, &resolved, name).map_err(|e| e.to_string())?;
    }
    if !prefs.wishlist.contains(&resolved) {
        prefs.wishlist.push(resolved.clone());
    }
    prefs.wishlist_added.entry(resolved.clone()).or_insert_with(|| today.to_string());
    Ok(resolved)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_support::*;

    #[test]
    fn validate_wishlist_appid_rejects_non_numeric() {
        // MOTH_V2_SPEC.md Phase 8 review: must be a validation error, not a silent downgrade to a local: entry.
        let err = validate_wishlist_appid(Some("abc123".to_string())).unwrap_err();
        assert!(err.contains("numeric"), "unexpected message: {err}");
    }

    #[test]
    fn validate_wishlist_appid_accepts_numeric_and_trims_blank_to_none() {
        assert_eq!(validate_wishlist_appid(Some(" 570 ".to_string())).unwrap(), Some("570".to_string()));
        assert_eq!(validate_wishlist_appid(Some("".to_string())).unwrap(), None);
        assert_eq!(validate_wishlist_appid(None).unwrap(), None);
    }

    #[test]
    fn add_to_wishlist_cmd_with_a_steam_appid_registers_a_name_so_it_can_render() {
        // MOTH_V2_SPEC.md Phase 8 review: a wishlisted-but-unowned Steam appid has no owned_games row and (before this fix) no local_games row either, so views::merged_owned never turned it into a GameCard.
        let conn = mem_conn();
        let uuid = repo::current_user(&conn).unwrap();
        let mut prefs = repo::load_prefs(&conn, &uuid).unwrap();
        let resolved = add_to_wishlist_cmd(&conn, &mut prefs, "Hollow Knight: Silksong", Some("1145350".to_string()), "2026-11-28").unwrap();
        assert_eq!(resolved, "1145350");
        assert!(prefs.wishlist.contains(&"1145350".to_string()));
        assert_eq!(repo::load_local_games(&conn).unwrap().get("1145350"), Some(&"Hollow Knight: Silksong".to_string()));
    }

    #[test]
    fn add_to_wishlist_cmd_without_appid_keeps_the_existing_local_path() {
        let conn = mem_conn();
        let uuid = repo::current_user(&conn).unwrap();
        let mut prefs = repo::load_prefs(&conn, &uuid).unwrap();
        let resolved = add_to_wishlist_cmd(&conn, &mut prefs, "Some Unreleased Thing", None, "2026-11-28").unwrap();
        assert!(resolved.starts_with("local:"));
        assert!(prefs.wishlist.contains(&resolved));
    }

    #[test]
    fn add_to_wishlist_cmd_rejects_malformed_appid_without_touching_prefs() {
        let conn = mem_conn();
        let uuid = repo::current_user(&conn).unwrap();
        let mut prefs = repo::load_prefs(&conn, &uuid).unwrap();
        let err = add_to_wishlist_cmd(&conn, &mut prefs, "Weird Game", Some("gog:123".to_string()), "2026-11-28").unwrap_err();
        assert!(err.contains("numeric"));
        assert!(prefs.wishlist.is_empty());
    }
}
