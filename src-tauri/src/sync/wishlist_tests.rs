//! The wishlist step inside a whole sync, against a local stub server (no real network).

use super::tests::{steam_answer, sync, world, STEAM_ID};
use super::*;
use crate::stub_http::serve;

fn prefs(w: &super::tests::World) -> crate::prefs::Prefs {
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    repo::load_prefs(&conn, &repo::current_user(&conn).unwrap()).unwrap()
}

fn log(w: &super::tests::World) -> String {
    std::fs::read_to_string(w.repo.join("logs").join(crate::store_playtime::LOG_NAME)).unwrap_or_default()
}

fn stub(wishlist: (u16, &'static str)) -> crate::stub_http::Stub {
    serve(move |t| {
        if t.contains("GetWishlist") {
            (wishlist.0, wishlist.1.into())
        } else if t.starts_with("/api/appdetails") {
            let id = t.split("appids=").nth(1).and_then(|r| r.split('&').next()).unwrap_or_default().to_string();
            (200, format!(r#"{{"{id}":{{"success":true,"data":{{"name":"Wish {id}","steam_appid":{id}}}}}}}"#))
        } else {
            steam_answer(t)
        }
    })
}

#[test]
fn a_full_sync_imports_the_steam_wishlist_after_the_library_and_skips_what_is_owned() {
    let w = world();
    let s = stub((200, r#"{"response":{"items":[{"appid":10,"priority":1,"date_added":1},{"appid":777,"priority":2,"date_added":2}]}}"#));
    let out = sync(&w, &s.base, &Gate::default(), None, &|_| {}).unwrap();
    assert_eq!(out.outcome, SyncOutcome::Done);
    let p = prefs(&w);
    assert_eq!(p.wishlist, ["777"], "10 is owned");
    assert_eq!(p.wishlist_origin["777"], "steam");
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    assert_eq!(repo::load_local_games(&conn).unwrap()["777"], "Wish 777");
    let text = log(&w);
    assert!(text.contains("steam wishlist: 2 items (1 new, 0 existing)"), "{text}");
    assert!(!text.contains(super::tests::KEY) && !text.contains(STEAM_ID));
}

#[test]
fn a_refused_wishlist_never_fails_or_changes_the_sync() {
    let w = world();
    let s = stub((403, "{}"));
    let out = sync(&w, &s.base, &Gate::default(), None, &|_| {}).unwrap();
    assert_eq!(out.outcome, SyncOutcome::Done);
    assert!(out.failures.is_empty());
    assert!(prefs(&w).wishlist.is_empty());
    assert!(log(&w).contains("steam wishlist: no import (HTTP 403)"));
    assert_eq!(repo::load_owned_games(&crate::db::open(&w.data.join("moth.sqlite3")).unwrap(), STEAM_ID).unwrap().len(), 3);
}

#[test]
fn a_single_store_sync_for_another_store_does_not_ask_steam() {
    let w = world();
    let s = stub((200, r#"{"response":{"items":[{"appid":777}]}}"#));
    let _ = sync(&w, &s.base, &Gate::default(), Some(Store::Gog), &|_| {});
    assert_eq!(s.count("GetWishlist"), 0);
}
