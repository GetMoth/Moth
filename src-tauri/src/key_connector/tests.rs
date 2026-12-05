use super::*;
use crate::stub_http::serve;

const KEY: &str = "ITCHKEY0123456789abcdefghijkl0123456789";
const XKEY: &str = "xbl-0123456789-abcdefghijklmnop-123456";

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("moth-keyconn-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn net(base: &str) -> ConnectorNet {
    ConnectorNet { itch: base.into(), xbox: base.into(), timeout: std::time::Duration::from_secs(5) }
}

fn itch_ok() -> crate::stub_http::Stub {
    serve(|t| if t == "/profile" { (200, r#"{"user":{"id":4242,"username":"mothfan"}}"#.into()) } else { (404, "{}".into()) })
}

fn xbox_ok() -> crate::stub_http::Stub {
    serve(|t| if t == "/account" { (200, r#"{"profileUsers":[{"id":"2533274800000000","settings":[{"id":"Gamertag","value":"MothTag"}]}]}"#.into()) } else { (404, "{}".into()) })
}

#[test]
fn a_good_itch_key_is_tested_once_saved_private_and_only_the_mask_comes_back() {
    let (d, stub) = (dir(), itch_ok());
    let setup = connect(moth_core::i18n::Lang::English, &d, &net(&stub.base), &Wiping::default(), Store::Itch, &format!("  {KEY} ")).unwrap();
    assert_eq!((setup.connected, setup.masked_key.as_deref(), setup.account.as_deref()), (true, Some("•••• 6789"), Some("mothfan")));
    assert_eq!(setup.dialog.saved.as_deref(), Some("itch.io is connected with key •••• 6789 for mothfan."));
    assert!(!serde_json::to_string(&setup).unwrap().contains(KEY) && !format!("{setup:?}").contains(KEY));
    assert_eq!(stub.requests(), ["/profile"]);
    let auth = read_auth(&d, Store::Itch).unwrap();
    assert_eq!((auth.key(), auth.user_id.as_str(), auth.bucket(Store::Itch).as_str()), (KEY, "4242", "itch:4242"));
    assert!(!format!("{auth:?}").contains(KEY));
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(auth_path(&d, Store::Itch)).unwrap().permissions()) & 0o777, 0o600);
    assert!(!d.join("itch_auth.json.tmp").exists());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_good_openxbl_key_gives_the_gamertag_and_replacing_it_keeps_one_file() {
    let (d, stub) = (dir(), xbox_ok());
    let setup = connect(moth_core::i18n::Lang::English, &d, &net(&stub.base), &Wiping::default(), Store::Xbox, XKEY).unwrap();
    assert_eq!((setup.account.as_deref(), setup.dialog.title.as_str()), (Some("MothTag"), "Change Xbox key"));
    connect(moth_core::i18n::Lang::English, &d, &net(&stub.base), &Wiping::default(), Store::Xbox, "another-key-0123456789abcdef").unwrap();
    assert_eq!(read_auth(&d, Store::Xbox).unwrap().key(), "another-key-0123456789abcdef");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_rejected_malformed_or_unreadable_key_writes_nothing_and_leaks_nothing() {
    let d = dir();
    let reject = serve(|_| (401, "{}".into()));
    let e = connect(moth_core::i18n::Lang::English, &d, &net(&reject.base), &Wiping::default(), Store::Itch, KEY).unwrap_err();
    assert_eq!(e, "itch.io didn't accept this key. Copy the whole key and paste it again.");
    let junk = serve(|_| (200, r#"{"user":{}}"#.into()));
    assert!(connect(moth_core::i18n::Lang::English, &d, &net(&junk.base), &Wiping::default(), Store::Itch, KEY).unwrap_err().contains("didn't say whose it is"));
    let e = connect(moth_core::i18n::Lang::English, &d, &net("http://127.0.0.1:1"), &Wiping::default(), Store::Xbox, XKEY).unwrap_err();
    assert!(e.starts_with("Couldn't reach OpenXBL") && !e.contains(XKEY) && !e.contains("127.0.0.1"), "{e}");
    let calls = reject.requests().len() + junk.requests().len();
    assert!(connect(moth_core::i18n::Lang::English, &d, &net(&reject.base), &Wiping::default(), Store::Itch, "short").unwrap_err().contains("That isn't a"));
    assert_eq!(reject.requests().len() + junk.requests().len(), calls, "a badly shaped key makes no call");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
    let idle = read_setup(moth_core::i18n::Lang::English, &d, Store::Itch);
    assert!(!idle.connected && idle.masked_key.is_none() && idle.dialog.saved.is_none());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_running_wipe_refuses_before_any_call() {
    let (d, stub) = (dir(), itch_ok());
    let wiping = Wiping::default();
    wiping.begin();
    assert!(connect(moth_core::i18n::Lang::English, &d, &net(&stub.base), &wiping, Store::Itch, KEY).unwrap_err().contains("deleting its data"));
    assert!(stub.requests().is_empty() && !auth_path(&d, Store::Itch).exists());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn disconnecting_removes_the_key_and_the_link_and_keeps_every_row_of_the_library() {
    let (d, stub) = (dir(), itch_ok());
    let conn = crate::db::open(&d.join("moth.sqlite3")).unwrap();
    connect(moth_core::i18n::Lang::English, &d, &net(&stub.base), &Wiping::default(), Store::Itch, KEY).unwrap();
    link_account(&conn, Store::Itch, "4242").unwrap();
    link_account(&conn, Store::Itch, "4242").unwrap();
    conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('itch:4242', 'itch:1', 'Celeste Classic', 0)", []).unwrap();
    let linked = || conn.query_row("SELECT COUNT(*) FROM linked_accounts WHERE platform = 'itch'", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(linked(), 1);
    disconnect(&d, &conn, Store::Itch).unwrap();
    assert!(!is_connected(&d, Store::Itch) && !auth_path(&d, Store::Itch).exists());
    assert_eq!(linked(), 0);
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM owned_games", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    disconnect(&d, &conn, Store::Itch).unwrap();
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn only_key_stores_are_accepted_by_the_commands() {
    assert!(store_of("itch").is_ok() && store_of("xbox").is_ok());
    for other in ["steam", "gog", "epic", "../x"] {
        assert!(store_of(other).is_err(), "{other}");
    }
}

#[test]
fn an_unreadable_auth_file_reads_as_not_connected() {
    let d = dir();
    std::fs::write(auth_path(&d, Store::Xbox), "{ not json").unwrap();
    assert!(!is_connected(&d, Store::Xbox));
    std::fs::write(auth_path(&d, Store::Xbox), r#"{"api_key":"","user_id":"1","username":"x"}"#).unwrap();
    assert!(!is_connected(&d, Store::Xbox));
    std::fs::remove_dir_all(&d).ok();
}
