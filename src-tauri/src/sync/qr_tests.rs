//! A sync with a Steam app sign-in saved. While the QR sign-in is off (`moth_core::steam_qr::STEAM_QR_SHIPPED`) the
//! sync deletes it without asking Steam anything and reads with the key or the public profile; what an access token
//! does to the sync's Steam credential is checked on `apply_session` directly.

use super::tests::{owned, steam_answer, sync, sync_state, world, KEY, STEAM_ID};
use super::*;
use crate::steam_qr::Access;
use crate::stub_http::{serve_posted_raw, Answer, Headers};
use moth_core::steam_qr::wire;

const NOW: i64 = 1_800_000_000;

/// Steam's Web API, answering the sign-in calls too, so a test can show they are never made.
fn steam_with_auth(eresult: i32, access: String) -> crate::stub_http::Stub {
    serve_posted_raw(move |target, _| {
        if target.contains("GenerateAccessTokenForApp") {
            let body = if eresult == 1 { wire::access_reply(&access, None) } else { Vec::new() };
            return (Answer::bytes(body, "application/octet-stream"), vec![("X-eresult", eresult.to_string())]);
        }
        let (status, body) = steam_answer(target);
        (Answer { status, ..Answer::json(&body) }, Headers::new())
    })
}

fn session_saved(w: &super::tests::World) -> bool {
    crate::secrets::exists(&crate::steam_qr::session_path(&w.data))
}

#[test]
fn with_the_qr_sign_in_off_a_saved_sign_in_is_deleted_unasked_and_the_key_reads_the_library() {
    let w = world();
    let now = chrono::Utc::now().timestamp().max(NOW);
    crate::steam_qr::save_session(&w.data, &wire::token(STEAM_ID, now + 200 * 86_400)).unwrap();
    let stub = steam_with_auth(1, wire::token(STEAM_ID, now + 3600));
    let s = sync(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap();
    assert_eq!(s.outcome, SyncOutcome::Done);
    assert_eq!(owned(&w), ["10", "20", "30"]);
    let requests = stub.requests();
    assert!(requests.iter().all(|r| !r.contains("IAuthenticationService")), "no token is minted or revoked: {requests:?}");
    assert!(requests.iter().any(|r| r.contains("GetOwnedGames") && r.contains(&format!("key={KEY}"))), "{requests:?}");
    assert!(requests.iter().all(|r| !r.contains("access_token=")), "{requests:?}");
    assert!(!session_saved(&w), "the saved sign-in is deleted");
    assert!(sync_state(&w).get("steam").is_some_and(|s| s.last_error.is_none()));
}

#[test]
fn with_the_qr_sign_in_off_a_steam_signed_in_only_with_the_app_reads_as_not_connected_not_expired() {
    let w = world();
    crate::secrets::remove(&crate::steam_setup::key_path(&w.data)).unwrap();
    let now = chrono::Utc::now().timestamp().max(NOW);
    crate::steam_qr::save_session(&w.data, &wire::token(STEAM_ID, now + 86_400)).unwrap();
    let conn = crate::db::open(&w.data.join("moth.sqlite3")).unwrap();
    crate::sync_state::record_error(&conn, "steam", crate::steam_qr::EXPIRED).unwrap();
    let stub = steam_with_auth(26, String::new());
    let e = sync(&w, &stub.base, &Gate::default(), Some(Store::Steam), &|_| {}).unwrap_err();
    assert_eq!(e, "Steam isn't connected yet.");
    assert!(stub.requests().is_empty(), "nothing is asked of Steam");
    assert!(!session_saved(&w));
    let state = sync_state(&w);
    assert_eq!(state["steam"].last_error, None, "the old \"sign-in expired\" is not shown");
    let line = moth_core::connector_state::derive(&moth_core::connector_state::StateIn { connected: true, last_error: state["steam"].last_error.clone(), ..Default::default() });
    assert_ne!(line, moth_core::connector_state::ConnectorState::LoginExpired);
}

fn config(key: Option<&str>) -> Config {
    Config { key: key.map(String::from), signed_in: false, session_failure: None, steam_id: Some(STEAM_ID.into()), linked: true, public_id: None, lookup: None, genres: None, achievements: None, art: None, epic_art: None }
}

#[test]
fn an_access_token_takes_the_keys_place_and_a_sign_in_steam_no_longer_takes_fails_as_expired() {
    let mut c = config(Some(KEY));
    apply_session(&mut c, Access::Token("a.b.c".into()));
    assert_eq!((c.key.as_deref(), c.signed_in, c.session_failure.as_deref()), (Some("a.b.c"), true, None));
    let mut c = config(None);
    apply_session(&mut c, Access::Expired);
    assert_eq!((c.key, c.signed_in, c.session_failure.as_deref()), (None, true, Some(crate::steam_qr::EXPIRED)));
    let mut c = config(Some(KEY));
    apply_session(&mut c, Access::Unavailable("Steam did not answer".into()));
    assert_eq!((c.key.as_deref(), c.session_failure), (Some(KEY), None), "the key reads meanwhile");
    let mut c = config(None);
    apply_session(&mut c, Access::Unavailable("Steam did not answer".into()));
    assert_eq!(c.session_failure.as_deref(), Some("Steam did not answer"));
    let mut c = config(Some(KEY));
    apply_session(&mut c, Access::None);
    assert_eq!((c.key.as_deref(), c.signed_in, c.session_failure), (Some(KEY), false, None));
}
