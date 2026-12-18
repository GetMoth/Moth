//! What Moth does by itself for the licences it holds: fetching the sealed pack of every theme a licence
//! opens and that is not on this device yet (or no longer opens: another key, a bad signature, or a format-1 pack). Runs after a key
//! is added by hand, after sync brings a new or renewed licence, and in the routines pass. A theme whose
//! download failed waits a day (`moth_core::licence::pack_retry_due`) unless the person adds a key by hand; with no
//! connection the next pass tries again. A pass also runs at every start, so a pack format an update no longer reads is replaced at once.
//! And renewing membership keys near their end (`moth_core::licence::renewal_due`): at most once a day per key,
//! and not for a week after the service said the membership lapsed.
//! The when-to-try rules are pure in `moth_core::licence::upkeep`; this file reads and writes the device-local
//! `licence_state.json` and calls `licence_net`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use chrono::NaiveDate;
use moth_core::i18n::{tr, tr_with, Lang};
use moth_core::licence::{self, Licence};
use serde::{Deserialize, Serialize};

use crate::licences::net::NetError;

pub const STATE_FILE: &str = "licence_state.json";

/// One pass at a time over the state file: a manual add waits for a background pass instead of fetching twice.
static RUNNING: Mutex<()> = Mutex::new(());

/// Device-local memory of the licence service: when each theme's pack last failed to download, and each
/// membership key's renewal tries (unix seconds, keyed by licence id).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct UpkeepState {
    #[serde(default)]
    pack_failed: BTreeMap<String, i64>,
    #[serde(default)]
    renew: BTreeMap<String, licence::RenewState>,
}

fn load(dir: &Path) -> UpkeepState {
    std::fs::read_to_string(dir.join(STATE_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(dir: &Path, state: &UpkeepState, wiping: bool) {
    if wiping {
        return;
    }
    if let Ok(text) = serde_json::to_vec_pretty(state) {
        if let Err(e) = crate::cover_files::write_atomic(&dir.join(STATE_FILE), &text) {
            log::warn!("licence state not saved reason={}", moth_core::diag_log::value(&e.to_string()));
        }
    }
}

/// What a download pass did: themes whose pack is now here, and themes whose download failed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Downloaded {
    pub added: Vec<String>,
    pub failed: Vec<String>,
}

/// Fetches the pack of every theme the licences open that has no pack here, or whose stored pack no
/// longer opens (another key, a bad signature, an older format). `manual` (a key added by hand) ignores the day's wait after a failure.
pub fn download_missing(data_dir: &Path, held: &[Licence], today: NaiveDate, now: i64, manual: bool, wiping: &dyn Fn() -> bool, fetch: &dyn Fn(&str) -> Result<Vec<u8>, NetError>) -> Downloaded {
    let _alone = RUNNING.lock().unwrap_or_else(|p| p.into_inner());
    let before = load(data_dir);
    let mut state = before.clone();
    let mut done = Downloaded::default();
    for theme in licence::pack_themes(held, today) {
        if crate::licences::theme_packs::load(data_dir, held, &theme, today).is_some() {
            state.pack_failed.remove(&theme);
            continue;
        }
        if wiping() || !licence::pack_retry_due(state.pack_failed.get(&theme).copied(), now, manual) {
            continue;
        }
        let fetched = fetch(&theme);
        let offline = fetched == Err(NetError::Unreachable);
        let outcome = fetched.map_err(|e| format!("{e:?}")).and_then(|bytes| crate::licences::theme_packs::import(data_dir, held, &theme, &bytes, today).map_err(|e| format!("{e:?}")));
        match outcome {
            Ok(()) => {
                log::info!("theme pack downloaded theme={theme}");
                state.pack_failed.remove(&theme);
                done.added.push(theme);
            }
            Err(why) => {
                log::warn!("theme pack download failed theme={theme} reason={}", moth_core::diag_log::value(&why));
                if !offline {
                    state.pack_failed.insert(theme.clone(), now);
                }
                done.failed.push(theme);
            }
        }
    }
    if state != before {
        save(data_dir, &state, wiping());
    }
    done
}

fn theme_name(id: &str) -> String {
    let mut chars = id.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The sentence for the person after a download pass; nothing when there was nothing to fetch.
pub fn message(lang: Lang, done: &Downloaded) -> Option<String> {
    if !done.failed.is_empty() {
        let names: Vec<String> = done.failed.iter().map(|t| theme_name(t)).collect();
        return Some(tr_with(lang, "Couldn't download {}. Moth will try again later.", &[&names.join(", ")]));
    }
    (!done.added.is_empty()).then(|| tr(lang, "Themes added."))
}

/// The licence token for what the person put in the Theme key field or loaded from a file: the token found in
/// the text (`moth_core::licence::find_key`), or for a redeem code the token the licence service gives for one
/// use of it. Text with no key says why (`licences::problem_text`), and nothing is sent. The refusals of a code
/// are told apart: an unknown code, a code used up, and no answer from the service.
pub fn token_for(text: &str, lang: Lang, redeem: &dyn Fn(&str) -> Result<crate::licences::net::Redeemed, NetError>) -> Result<String, crate::ipc::IpcError> {
    use crate::licences::net::Redeemed;
    let code = match licence::find_key(text).map_err(|p| crate::ipc::IpcError::invalid(crate::licences::problem_text(lang, p)))? {
        licence::Found::Token(token) => return Ok(token),
        licence::Found::Code(code) => code,
    };
    match redeem(&code) {
        Ok(Redeemed::Token(token)) => Ok(token),
        Ok(Redeemed::Unknown) => Err(crate::ipc::IpcError::not_found(tr(lang, "That code wasn't found. Copy the whole code and paste it again."))),
        Ok(Redeemed::UsedUp) => Err(crate::ipc::IpcError::invalid(tr(lang, "That code has been used up."))),
        Err(e) => {
            log::warn!("redeem failed reason={}", moth_core::diag_log::value(&format!("{e:?}")));
            Err(moth_core::ipc_error::unreachable(lang, "getmoth.app").into())
        }
    }
}

/// Asks the licence service for a renewed copy of every membership key that is due (`licence::renewal_due`).
/// A renewed token is imported like a pasted one (the same id replaces the old copy); a 402 marks the key
/// lapsed for a week, no connection leaves the next pass free to try, any other failure waits a day. Answers how many keys now run longer.
#[allow(clippy::too_many_arguments)]
pub fn renew_due(conn: &rusqlite::Connection, data_dir: &Path, public: &[u8; 32], today: NaiveDate, now: i64, lang: Lang, wiping: &dyn Fn() -> bool, refresh: &dyn Fn(&str) -> Result<crate::licences::net::Refreshed, NetError>) -> usize {
    use crate::licences::net::Refreshed;
    let _alone = RUNNING.lock().unwrap_or_else(|p| p.into_inner());
    let before = load(data_dir);
    let mut state = before.clone();
    let held = crate::licences::held_tokens(conn, public);
    state.renew.retain(|id, _| held.iter().any(|(l, _)| &l.id == id));
    let mut renewed = 0;
    for (l, token) in &held {
        let tries = state.renew.entry(l.id.clone()).or_default();
        if wiping() || !licence::renewal_due(l, today, now, tries) {
            continue;
        }
        let last_try = tries.tried_at.replace(now);
        match refresh(token) {
            Ok(Refreshed::Token(fresh)) => {
                let longer = licence::read(&fresh, public).is_some_and(|n| n.id == l.id && n.expires > l.expires);
                match crate::licences::import(conn, &fresh, public, today, lang) {
                    Ok(_) => {
                        tries.lapsed_at = None;
                        renewed += usize::from(longer);
                        log::info!("membership key renewed longer={longer}");
                    }
                    Err(why) => log::warn!("renewed membership key not stored reason={}", moth_core::diag_log::value(&why)),
                }
            }
            Ok(Refreshed::Lapsed) => {
                log::info!("membership lapsed; not asking again for a week");
                tries.lapsed_at = Some(now);
            }
            Err(e) => {
                if e == NetError::Unreachable {
                    tries.tried_at = last_try;
                }
                log::warn!("membership renewal failed reason={}", moth_core::diag_log::value(&format!("{e:?}")));
            }
        }
    }
    if state != before {
        save(data_dir, &state, wiping());
    }
    renewed
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

/// One pass for this device's data folder, against the live licence service.
pub fn run(data_dir: &Path, conn: &rusqlite::Connection, manual: bool, wiping: &crate::wiping::Wiping) -> Downloaded {
    let held = crate::licences::held_here(conn);
    download_missing(data_dir, &held, chrono::Local::now().date_naive(), now_secs(), manual, &|| wiping.active(), &crate::licences::net::fetch_pack)
}

/// The routines pass (first about 90 s after start, then every 30 minutes): membership keys near their end
/// are renewed, then packs still missing are fetched; the page hears about either.
pub fn routine(state: &crate::commands::AppState, wiping: &crate::wiping::Wiping) {
    if wiping.active() || crate::licences::net::paused() {
        return;
    }
    let Ok(conn) = state.open() else { return };
    if let Some(public) = crate::licences::public_key() {
        if let Err(e) = crate::licences::migrate(&conn, &public) {
            log::warn!("theme keys not moved to their own rows reason={}", moth_core::diag_log::value(&format!("{e:#}")));
        }
    }
    let renewed = match crate::licences::public_key() {
        Some(public) => renew_due(&conn, &state.data_dir, &public, chrono::Local::now().date_naive(), now_secs(), crate::repo::language(&conn), &|| wiping.active(), &crate::licences::net::refresh),
        None => 0,
    };
    let added = run(&state.data_dir, &conn, false, wiping).added;
    if renewed > 0 || !added.is_empty() {
        crate::data_changed::announce(vec![moth_core::data_changed::DataArea::Themes]);
    }
}

/// Sync brought a new or renewed theme key (run after the write that applied it is saved): the page registers
/// its packs again at once, and a background job fetches the packs it opens that are not here yet.
pub fn licences_arrived() {
    crate::data_changed::announce(vec![moth_core::data_changed::DataArea::Themes]);
    if let Some(app) = crate::data_changed::app() {
        spawn(&app);
    }
}

/// A background pass, for when sync brought a new or renewed licence.
pub fn spawn(app: &tauri::AppHandle) {
    use tauri::Manager;
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let app = app.clone();
    tasks.spawn_job("theme-packs", move |_work| {
        let (Some(state), Some(wiping)) = (app.try_state::<crate::commands::AppState>(), app.try_state::<crate::wiping::Wiping>()) else { return };
        routine(&state, &wiping);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use moth_core::licence::{member_licence, pack_licence, PackKey};
    use moth_core::theme_pack::{self, PackContents};
    use std::cell::RefCell;
    use std::path::PathBuf;

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn key(n: u8) -> String {
        URL_SAFE_NO_PAD.encode([n; 32])
    }

    fn pack(theme: &str, n: u8) -> Vec<u8> {
        let c = PackContents { theme: theme.into(), css: format!(".{theme}{{}}"), spec: serde_json::json!({}), images: vec![], effect: None };
        theme_pack::seal(&c, &key(n), &[3; 24], &crate::licences::theme_packs::TEST_PACK_SEED).unwrap()
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-upkeep-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn held() -> Vec<Licence> {
        vec![member_licence("M", "a", vec![PackKey { theme: "void".into(), key: key(1) }, PackKey { theme: "arctic".into(), key: key(2) }], day("2026-11-10"))]
    }

    const TODAY: &str = "2026-11-14";
    const NOW: i64 = 1_800_000_000;
    const NOT_WIPING: &dyn Fn() -> bool = &|| false;

    #[test]
    fn every_missing_pack_is_fetched_checked_and_stored_and_a_second_pass_asks_for_nothing() {
        let d = dir("fetch");
        let asked = RefCell::new(Vec::new());
        let fetch = |t: &str| {
            asked.borrow_mut().push(t.to_string());
            Ok(pack(t, if t == "void" { 1 } else { 2 }))
        };
        let done = download_missing(&d, &held(), day(TODAY), NOW, false, NOT_WIPING, &fetch);
        assert_eq!(done, Downloaded { added: vec!["arctic".into(), "void".into()], failed: vec![] });
        assert!(crate::licences::theme_packs::present(&d, "void") && crate::licences::theme_packs::present(&d, "arctic"));
        assert_eq!(message(Lang::English, &done).as_deref(), Some("Themes added."));
        asked.borrow_mut().clear();
        let again = download_missing(&d, &held(), day(TODAY), NOW, true, NOT_WIPING, &fetch);
        assert_eq!(again, Downloaded::default());
        assert!(asked.borrow().is_empty());
        assert_eq!(message(Lang::English, &again), None);
    }

    #[test]
    fn a_start_without_a_connection_does_not_hold_the_next_try_back() {
        let d = dir("offline");
        assert_eq!(download_missing(&d, &held(), day(TODAY), NOW, false, NOT_WIPING, &|_| Err(NetError::Unreachable)).added, Vec::<String>::new());
        assert_eq!(download_missing(&d, &held(), day(TODAY), NOW + 90, false, NOT_WIPING, &|t| Ok(pack(t, if t == "void" { 1 } else { 2 }))).added, ["arctic", "void"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_failed_theme_waits_a_day_unless_a_key_is_added_by_hand_and_the_others_still_arrive() {
        let d = dir("backoff");
        let asked = RefCell::new(0);
        let fetch = |t: &str| {
            *asked.borrow_mut() += 1;
            if t == "void" { Err(NetError::Status(500)) } else { Ok(pack(t, 2)) }
        };
        let done = download_missing(&d, &held(), day(TODAY), NOW, false, NOT_WIPING, &fetch);
        assert_eq!(done.added, ["arctic"]);
        assert_eq!(done.failed, ["void"]);
        assert_eq!(message(Lang::English, &done).as_deref(), Some("Couldn't download Void. Moth will try again later."));
        *asked.borrow_mut() = 0;
        assert_eq!(download_missing(&d, &held(), day(TODAY), NOW + 3600, false, NOT_WIPING, &fetch), Downloaded::default());
        assert_eq!(*asked.borrow(), 0, "within the day nothing is asked");
        assert_eq!(download_missing(&d, &held(), day(TODAY), NOW + 3600, true, NOT_WIPING, &fetch).failed, ["void"], "a key added by hand tries now");
        assert_eq!(*asked.borrow(), 1);
        assert_eq!(download_missing(&d, &held(), day(TODAY), NOW + 3600 + licence::PACK_RETRY_SECS, false, NOT_WIPING, &fetch).failed, ["void"]);
    }

    #[test]
    fn a_pack_that_does_not_open_with_the_key_is_refused_and_a_stale_stored_one_is_replaced() {
        let d = dir("stale");
        let only_void = vec![pack_licence("P", "a", vec!["void".into()], vec![PackKey { theme: "void".into(), key: key(1) }], day("2026-11-01"))];
        let wrong = download_missing(&d, &only_void, day(TODAY), NOW, false, NOT_WIPING, &|_| Ok(pack("void", 9)));
        assert_eq!(wrong.failed, ["void"]);
        assert!(!crate::licences::theme_packs::present(&d, "void"));
        std::fs::create_dir_all(d.join("theme_packs")).unwrap();
        std::fs::write(d.join("theme_packs/void.moththeme"), pack("void", 9)).unwrap();
        let fixed = download_missing(&d, &only_void, day(TODAY), NOW, true, NOT_WIPING, &|_| Ok(pack("void", 1)));
        assert_eq!(fixed.added, ["void"], "a stored pack that no longer opens is fetched again");
        assert!(crate::licences::theme_packs::load(&d, &only_void, "void", day(TODAY)).is_some());
    }

    #[test]
    fn a_held_format_1_pack_is_replaced_by_a_signed_one_by_itself() {
        let d = dir("v1");
        std::fs::create_dir_all(d.join("theme_packs")).unwrap();
        std::fs::write(d.join("theme_packs/void.moththeme"), b"MOTH-PACK-1\nsealed-by-0.1.4-without-a-signature").unwrap();
        let only_void = vec![pack_licence("P", "a", vec!["void".into()], vec![PackKey { theme: "void".into(), key: key(1) }], day("2026-11-01"))];
        assert_eq!(crate::licences::theme_packs::status(&d, &only_void, "void", day(TODAY)), crate::licences::theme_packs::PackStatus::Outdated);
        let done = download_missing(&d, &only_void, day(TODAY), NOW, false, NOT_WIPING, &|_| Ok(pack("void", 1)));
        assert_eq!(done.added, ["void"]);
        assert_eq!(crate::licences::theme_packs::status(&d, &only_void, "void", day(TODAY)), crate::licences::theme_packs::PackStatus::Ready);
    }

    #[test]
    fn a_token_passes_through_and_a_code_is_redeemed_with_each_refusal_told_apart() {
        use crate::licences::net::Redeemed;
        let never = |_: &str| -> Result<Redeemed, NetError> { panic!("a token is not sent anywhere") };
        let token = licence::sign(&member_paid("2026-11-01"), &SEED);
        assert_eq!(token_for(&token, Lang::English, &never), Ok(token.clone()));
        let wrapped = format!("Your key:\n> {}\n> {}\nThanks!", &token[..70], &token[70..]);
        assert_eq!(token_for(&wrapped, Lang::English, &never), Ok(token.clone()), "the token is taken out of the text, clean");
        assert_eq!(token_for(&token[..token.len() - 5], Lang::English, &never).unwrap_err().message, "This key is cut off. Copy the whole key from the email.");
        assert_eq!(token_for("/home/mira/moth.mothlicence", Lang::English, &never).unwrap_err().message, "That's where the file is, not the key. Use Load from file.");
        assert_eq!(token_for("MOTH-ABCD-EFGH-JKMN", Lang::English, &never).unwrap_err().message, "That code doesn't look right. Codes look like MOTH-XXXX-XXXX-XXXX-XXXX.", "a code missing a group is not sent");
        let asked = RefCell::new(String::new());
        let ok = |c: &str| {
            *asked.borrow_mut() = c.to_string();
            Ok(Redeemed::Token("MOTH-LICENCE-1.t.s".into()))
        };
        assert_eq!(token_for(" moth abcd efgh jkmn pqrs ", Lang::English, &ok).as_deref(), Ok("MOTH-LICENCE-1.t.s"));
        assert_eq!(*asked.borrow(), "MOTH-ABCD-EFGH-JKMN-PQRS", "the code is sent normalised");
        let code = "MOTH-ABCD-EFGH-JKMN-PQRS";
        assert_eq!(token_for(code, Lang::English, &|_| Ok(Redeemed::Unknown)).unwrap_err().message, "That code wasn't found. Copy the whole code and paste it again.");
        assert_eq!(token_for(code, Lang::English, &|_| Ok(Redeemed::UsedUp)).unwrap_err().message, "That code has been used up.");
        let offline = token_for(code, Lang::English, &|_| Err(NetError::Unreachable)).unwrap_err();
        assert_eq!((offline.code, offline.message.as_str()), (moth_core::ipc_error::ErrorCode::Network, "Couldn't reach getmoth.app. Make sure you're online, then try again."));
        assert_eq!(token_for(code, Lang::English, &|_| Err(NetError::Paused)).unwrap_err(), offline);
        assert_ne!(token_for(code, Lang::German, &|_| Ok(Redeemed::UsedUp)).unwrap_err().message, "That code has been used up.");
        let de = token_for(code, Lang::German, &|_| Err(NetError::Unreachable)).unwrap_err();
        assert_eq!(de.code, moth_core::ipc_error::ErrorCode::Network);
        assert!(de.message.contains("getmoth.app") && !de.message.contains("Couldn't"), "{}", de.message);
    }

    const SEED: [u8; 32] = [7; 32];

    fn conn_holding(l: &Licence, today: NaiveDate) -> (rusqlite::Connection, [u8; 32]) {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        let public = licence::public_key(&SEED);
        crate::licences::import(&conn, &licence::sign(l, &SEED), &public, today, Lang::English).unwrap();
        (conn, public)
    }

    fn member_paid(on: &str) -> Licence {
        member_licence("M", "a", vec![PackKey { theme: "void".into(), key: key(1) }], day(on))
    }

    #[test]
    fn a_membership_near_its_end_is_renewed_and_the_newer_copy_replaces_the_old_one() {
        use crate::licences::net::Refreshed;
        let d = dir("renew");
        let today = day("2026-12-01");
        let (conn, public) = conn_holding(&member_paid("2026-11-01"), today);
        let sent = RefCell::new(Vec::new());
        let refresh = |t: &str| {
            sent.borrow_mut().push(t.to_string());
            Ok(Refreshed::Token(licence::sign(&member_paid("2026-11-30"), &SEED)))
        };
        assert_eq!(renew_due(&conn, &d, &public, today, NOW, Lang::English, NOT_WIPING, &refresh), 1);
        assert_eq!(sent.borrow().len(), 1);
        assert_eq!(licence::read(&sent.borrow()[0], &public).unwrap().issued, day("2026-11-01"), "the held token is what is sent");
        let held = crate::licences::held(&conn, &public);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].expires, day("2027-01-07"));
        assert_eq!(renew_due(&conn, &d, &public, day("2026-12-02"), NOW + 3600, Lang::English, NOT_WIPING, &refresh), 0);
        assert_eq!(sent.borrow().len(), 1, "no longer near its end");
    }

    #[test]
    fn a_lapsed_membership_waits_a_week_and_an_error_waits_a_day() {
        use crate::licences::net::Refreshed;
        let d = dir("lapsed");
        let today = day("2026-12-01");
        let (conn, public) = conn_holding(&member_paid("2026-11-01"), today);
        let asked = RefCell::new(0);
        let lapsed = |_: &str| {
            *asked.borrow_mut() += 1;
            Ok(Refreshed::Lapsed)
        };
        assert_eq!(renew_due(&conn, &d, &public, today, NOW, Lang::English, NOT_WIPING, &lapsed), 0);
        assert_eq!(renew_due(&conn, &d, &public, day("2026-12-03"), NOW + 2 * licence::RENEW_EVERY_SECS, Lang::English, NOT_WIPING, &lapsed), 0);
        assert_eq!(*asked.borrow(), 1, "lapsed: nothing asked for a week");
        renew_due(&conn, &d, &public, day("2026-12-08"), NOW + licence::LAPSED_WAIT_SECS, Lang::English, NOT_WIPING, &lapsed);
        assert_eq!(*asked.borrow(), 2);
        assert_eq!(crate::licences::held(&conn, &public)[0].expires, day("2026-12-09"), "the key itself is untouched");

        let d = dir("offline");
        let failing = |_: &str| {
            *asked.borrow_mut() += 1;
            Err(NetError::Status(500))
        };
        let offline = |_: &str| -> Result<crate::licences::net::Refreshed, NetError> { Err(NetError::Unreachable) };
        renew_due(&conn, &d, &public, today, NOW, Lang::English, NOT_WIPING, &offline);
        *asked.borrow_mut() = 0;
        renew_due(&conn, &d, &public, today, NOW, Lang::English, NOT_WIPING, &failing);
        renew_due(&conn, &d, &public, today, NOW + 3600, Lang::English, NOT_WIPING, &failing);
        assert_eq!(*asked.borrow(), 1, "an error waits a day");
        renew_due(&conn, &d, &public, day("2026-12-02"), NOW + licence::RENEW_EVERY_SECS, Lang::English, NOT_WIPING, &failing);
        assert_eq!(*asked.borrow(), 2);
    }

    #[test]
    fn a_pack_or_a_membership_far_from_its_end_is_never_sent() {
        let d = dir("never");
        let never = |_: &str| -> Result<crate::licences::net::Refreshed, NetError> { panic!("nothing should be asked") };
        let (conn, public) = conn_holding(&member_paid("2026-11-20"), day("2026-11-21"));
        assert_eq!(renew_due(&conn, &d, &public, day("2026-11-21"), NOW, Lang::English, NOT_WIPING, &never), 0);
        let pack = pack_licence("P", "a", vec!["void".into()], vec![PackKey { theme: "void".into(), key: key(1) }], day("2026-11-01"));
        let (conn, public) = conn_holding(&pack, day("2026-11-21"));
        assert_eq!(renew_due(&conn, &d, &public, day("2026-11-21"), NOW, Lang::English, NOT_WIPING, &never), 0);
        assert_eq!(renew_due(&conn, &d, &public, day("2026-12-01"), NOW, Lang::English, &|| true, &never), 0);
    }

    #[test]
    fn nothing_is_fetched_without_a_licence_or_while_moth_deletes_its_data() {
        let d = dir("none");
        let fetch = |_: &str| -> Result<Vec<u8>, NetError> { panic!("nothing should be asked") };
        assert_eq!(download_missing(&d, &[], day(TODAY), NOW, true, NOT_WIPING, &fetch), Downloaded::default());
        assert_eq!(download_missing(&d, &held(), day(TODAY), NOW, true, &|| true, &fetch), Downloaded::default());
        assert!(!d.join(STATE_FILE).exists(), "the state file is not written while wiping");
    }
}
