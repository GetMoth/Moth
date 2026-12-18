//! "Test this device" (A78 R4): takes the readings the pure rules in `moth_core::self_check` judge. It
//! reads the install and this device and writes nothing to the library or the event log. The only files it
//! touches are a throwaway secret it writes and removes and `logs/self-check.json`, the last result kept
//! for the developer export. See src-tauri/README.md "Test this device and the developer export".

use std::path::Path;
use std::sync::Mutex;

use moth_core::stores::Store;
use moth_core::i18n::{tr, tr_with, Lang};
use moth_core::self_check::{self as sc, CheckLine, CheckResult, CheckView, Group, OnlineReading, SecretState, TransportState};
use rusqlite::Connection;
use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::ipc::IpcResult;
use crate::wiping::Wiping;

const RESULT_FILE: &str = "self-check.json";
const PROBE: &str = "moth_self_check_probe";
const PROBE_VALUE: &[u8] = b"moth-self-check";

static LAST: Mutex<Option<CheckResult>> = Mutex::new(None);

pub(crate) fn last(logs_dir: &Path) -> Option<CheckResult> {
    let kept = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
    kept.or_else(|| std::fs::read_to_string(logs_dir.join(RESULT_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()))
}

fn remember(logs_dir: &Path, result: &CheckResult) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(result.clone());
    let _ = std::fs::create_dir_all(logs_dir);
    if let Ok(text) = serde_json::to_string_pretty(result) {
        let _ = std::fs::write(logs_dir.join(RESULT_FILE), text);
    }
}

fn plain(text: &str, data_dir: &Path) -> String {
    let local = text.replace(&data_dir.display().to_string(), "<data>");
    moth_core::problem_report::scrub(&local, &moth_core::problem_report::ScrubContext::default()).chars().take(160).collect()
}

fn core(lang: Lang, state: &AppState, conn: &Connection) -> Vec<CheckLine> {
    let mut out = vec![sc::database_line(lang, Ok(()))];
    out.push(sc::schema_line(lang, crate::schema::stored_version(conn).ok(), crate::schema::VERSION));
    let rows: Vec<String> = conn.prepare("PRAGMA quick_check").and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()).unwrap_or_default();
    out.push(sc::quick_check_line(lang, &rows));
    out.push(sc::repair_line(lang, crate::needs_repair::is_set(conn)));
    let verify = crate::session_events::verify(conn).ok();
    out.push(sc::diff_line(lang, "verify", &tr(lang, "Sessions match the event log"), verify.as_deref()));
    match crate::set_events::drift(conn) {
        Ok(areas) => {
            for (area, diffs) in areas {
                out.push(sc::diff_line(lang, &format!("drift_{area}"), &tr_with(lang, "Synced {} match the event log", &[area]), Some(&diffs)));
            }
        }
        Err(_) => out.push(sc::diff_line(lang, "drift", &tr(lang, "Synced tables match the event log"), None)),
    }
    out.push(sc::disk_line(lang, crate::proton_run::free_bytes(&state.data_dir)));
    out
}

fn secrets(lang: Lang, data_dir: &Path) -> Vec<CheckLine> {
    let backend = crate::secrets::backend();
    let probe = data_dir.join(PROBE);
    let round = crate::secrets::save(&probe, PROBE_VALUE)
        .and_then(|()| match crate::secrets::load(&probe)? {
            Some(v) if v == PROBE_VALUE => Ok(()),
            _ => Err(anyhow::anyhow!("read back something else")),
        })
        .map_err(|e| plain(&format!("{e:#}"), data_dir));
    let _ = crate::secrets::remove(&probe);
    let mut out = vec![sc::round_trip_line(lang, backend, round)];
    for name in crate::secrets::KEPT_IN_KEYCHAIN {
        let state = match crate::secrets::state(&data_dir.join(name)) {
            SecretState::Locked(why) => SecretState::Locked(plain(&why, data_dir)),
            other => other,
        };
        out.push(sc::secret_line(lang, name, &state));
    }
    out
}

fn transport(configured: bool, name: &str) -> TransportState {
    let last = crate::device_sync::last_pass(name);
    TransportState { configured, last_at: last.as_ref().map(|l| l.at.clone()), last_ok: last.as_ref().map(|l| l.ok), last_detail: last.map(|l| l.detail) }
}

fn sync(lang: Lang, state: &AppState, conn: &Connection) -> Vec<CheckLine> {
    let fingerprint = crate::reports::gather::secrets_fingerprint(&state.data_dir);
    let own = crate::session_events::device_id(conn).ok().map(|d| d.as_str().to_string());
    let folder = crate::device_sync::chosen_folder(conn).ok().flatten();
    let listening = crate::lan_sync::listening(conn).unwrap_or(false);
    let lan_peers = !crate::lan_sync::peers(conn).unwrap_or_default().is_empty();
    vec![
        sc::fingerprint_line(lang, fingerprint.as_deref()),
        sc::heads_line(lang, &crate::reports::gather::event_log_heads(conn), own.as_deref()),
        sc::transport_line(lang, "folder", &transport(folder.is_some(), "folder")),
        sc::transport_line(lang, "drive", &transport(crate::drive_sync::connected(&state.data_dir), "drive")),
        sc::transport_line(lang, "lan", &transport(listening || lan_peers, "lan")),
        sc::folder_line(lang, folder.as_ref().map(|p| (p.is_dir(), std::fs::metadata(p).is_ok_and(|m| !m.permissions().readonly())))),
        sc::lan_line(lang, listening, crate::lan_sync::bound_address().as_deref()),
    ]
}

#[cfg(not(target_os = "android"))]
fn platform(lang: Lang, _conn: &Connection) -> Vec<(Group, CheckLine)> {
    let (focus, idle) = crate::problems::detection().unwrap_or_else(|| (tr(lang, "recording hasn't started yet"), tr(lang, "recording hasn't started yet")));
    let health = crate::watch_health::current();
    let failed = health.state == moth_core::watcher_health::WatcherState::Failed;
    let awaiting = crate::launcher::awaiting().len();
    vec![
        (Group::Desktop, sc::focus_line(lang, focus.starts_with("on"), &focus)),
        (Group::Desktop, sc::idle_line(lang, &idle)),
        (Group::Desktop, sc::watcher_line(lang, &format!("{:?}", health.state).to_lowercase(), failed, health.restarts)),
        (Group::Desktop, sc::follow_line(lang, true, &moth_core::i18n::tr_plural(lang, awaiting as i64, "process tree and launch marker; {} launch awaited", "process tree and launch marker; {} launches awaited"))),
    ]
}

#[cfg(target_os = "android")]
fn platform(lang: Lang, conn: &Connection) -> Vec<(Group, CheckLine)> {
    let mapped = crate::phone_usage::mapped_packages(conn).map(|m| m.len()).unwrap_or(0);
    let readings = crate::android_bridge::device_state();
    sc::android_lines(lang, readings.as_ref(), mapped, crate::phone_usage::last_import_ms(), chrono::Utc::now().timestamp_millis()).into_iter().map(|l| (Group::Android, l)).collect()
}

fn reading(count: impl FnOnce() -> anyhow::Result<usize>, data_dir: &Path) -> OnlineReading {
    match count() {
        Ok(n) => OnlineReading { token_valid: Some(true), call_error: None, items: Some(n as u64) },
        Err(e) => OnlineReading { token_valid: Some(true), call_error: Some(plain(&format!("{e:#}"), data_dir)), items: None },
    }
}

fn online(lang: Lang, state: &AppState, conn: &Connection, wiping: &Wiping) -> Vec<CheckLine> {
    let mut out = vec![];
    let data_dir = &state.data_dir;
    if crate::repo::connector_off(conn, "steam") {
        out.push(sc::line("connector_steam", &sc::connector_label(lang, "steam"), sc::CheckStatus::Pass, tr(lang, "Steam is turned off on this device; no call was made")));
    } else if let Some(key) = crate::steam_setup::steam_key(&state.repo_root, data_dir) {
        let id = crate::repo::linked_steam_id(conn).ok().flatten();
        out.push(match id {
            Some(id) => sc::connector_line(lang, "steam", &reading(|| crate::fetch::fetch_owned_games(&key, &id).map(|g| g.len()), data_dir)),
            None => sc::line("connector_steam", &sc::connector_label(lang, "steam"), sc::CheckStatus::Warn, tr(lang, "a key is saved, but no Steam account is linked")),
        });
    }
    if !crate::repo::connector_off(conn, "gog") && crate::secrets::exists(&data_dir.join("gog_auth.json")) {
        out.push(sc::connector_line(lang, "gog", &match crate::fetch::gog_refresh(data_dir, wiping) {
            Ok(Some(auth)) => reading(|| crate::fetch::fetch_gog_library(&auth, &crate::sync_control::Gate::default()).map(|g| g.len()), data_dir),
            Ok(None) => OnlineReading { token_valid: Some(false), call_error: None, items: None },
            Err(e) => OnlineReading { token_valid: None, call_error: Some(plain(&format!("{e:#}"), data_dir)), items: None },
        }));
    }
    if !crate::repo::connector_off(conn, "epic") && crate::secrets::exists(&data_dir.join("epic_auth.json")) {
        out.push(sc::connector_line(lang, "epic", &match crate::fetch::epic_refresh(data_dir, wiping) {
            Ok(Some(auth)) => reading(|| crate::fetch::fetch_epic_library(&auth, None).map(|g| g.len()), data_dir),
            Ok(None) => OnlineReading { token_valid: Some(false), call_error: None, items: None },
            Err(e) => OnlineReading { token_valid: None, call_error: Some(plain(&format!("{e:#}"), data_dir)), items: None },
        }));
    }
    for (id, name) in [("gog", "GOG"), ("epic", "Epic")] {
        if crate::repo::connector_off(conn, id) {
            out.push(sc::line(&format!("connector_{id}"), &sc::connector_label(lang, id), sc::CheckStatus::Pass, tr_with(lang, "{} is turned off on this device; no call was made", &[name])));
        }
    }
    if [Store::Itch, Store::Xbox].into_iter().any(|s| crate::key_connector::is_connected(data_dir, s)) {
        out.push(sc::line("connector_others", &tr(lang, "Stores: itch.io, Xbox"), sc::CheckStatus::Pass, tr(lang, "no call made yet; the next refresh reports their state")));
    }
    if out.is_empty() {
        out.push(sc::line("connector_none", &tr(lang, "Stores"), sc::CheckStatus::Pass, tr(lang, "no store is connected")));
    }
    out
}

pub(crate) fn gather(lang: Lang, state: &AppState, wiping: &Wiping, with_online: bool) -> Result<CheckResult, String> {
    let _op = crate::diag::op("check");
    log::info!("check start online={with_online}");
    let started = std::time::Instant::now();
    let mut findings: Vec<(Group, CheckLine)> = vec![];
    let at = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    match state.open_read() {
        Err(e) => findings.push((Group::Core, sc::database_line(lang, Err(plain(&e, &state.data_dir))))),
        Ok(conn) => {
            findings.extend(core(lang, state, &conn).into_iter().map(|l| (Group::Core, l)));
            wiping.check()?;
            findings.extend(secrets(lang, &state.data_dir).into_iter().map(|l| (Group::Secrets, l)));
            findings.extend(sync(lang, state, &conn).into_iter().map(|l| (Group::Sync, l)));
            findings.extend(platform(lang, &conn));
            wiping.check()?;
            if with_online {
                findings.extend(online(lang, state, &conn, wiping).into_iter().map(|l| (Group::Connectors, l)));
            } else {
                findings.push((Group::Connectors, sc::connectors_skipped_line(lang)));
            }
        }
    }
    let result = sc::assemble(lang, &at, with_online, findings);
    log::info!("check end pass={} warn={} fail={} ms={}", result.pass, result.warn, result.fail, started.elapsed().as_millis());
    for l in result.groups.iter().flat_map(|g| g.lines.iter()).filter(|l| l.status != sc::CheckStatus::Pass) {
        log::info!("check line id={} status={:?} reason={}", l.id, l.status, moth_core::diag_log::value(&l.reason));
    }
    remember(&crate::problems::logs_dir_for(&state.repo_root), &result);
    Ok(result)
}

#[tauri::command(async)]
pub fn get_self_check_view(state: tauri::State<AppState>) -> CheckView {
    sc::view(state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default(), last(&crate::problems::logs_dir_for(&state.repo_root)))
}

#[tauri::command]
pub async fn run_self_check(app: AppHandle, online: bool) -> IpcResult<CheckView> {
    let state = app.state::<AppState>();
    let wiping = app.state::<Wiping>().inner().clone();
    let lang = state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default();
    let work = match crate::tasks::Tasks::of(&app).map(|t| t.enter("self_check")).transpose() {
        Ok(work) => work,
        Err(moth_core::background::Refusal::Wiping) => return Err(wiping.check().err().unwrap_or_default().into()),
        Err(_) => return Err(sc::view(lang, None).busy.into()),
    };
    let owned = AppState { data_dir: state.data_dir.clone(), repo_root: state.repo_root.clone() };
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _work = work;
        gather(lang, &owned, &wiping, online)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(sc::view(lang, Some(result)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-check-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn event_count(state: &AppState) -> i64 {
        state.open().unwrap().query_row("SELECT count(*) FROM event_log", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_fresh_install_checks_clean_and_the_check_writes_no_events() {
        let dir = scratch("fresh");
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let before = event_count(&state);
        let result = gather(moth_core::i18n::Lang::English, &state, &Wiping::default(), false).unwrap();
        assert_eq!(result.fail, 0, "{result:#?}");
        let ids: Vec<&str> = result.groups.iter().flat_map(|g| g.lines.iter()).map(|l| l.id.as_str()).collect();
        for want in ["database", "schema", "quick_check", "needs_repair", "verify", "drift_lists", "drift_settings", "drift_identities", "disk", "secret_round_trip", "secret_sync_key", "key_fingerprint", "heads", "lan_listener"] {
            assert!(ids.contains(&want), "missing {want}: {ids:?}");
        }
        assert_eq!(event_count(&state), before);
        assert!(!dir.join(PROBE).exists());
        assert_eq!(last(&dir).map(|r| r.at), Some(result.at));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stopped_wipe_stops_the_check() {
        let dir = scratch("wipe");
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let wiping = Wiping::default();
        wiping.begin();
        assert!(gather(moth_core::i18n::Lang::English, &state, &wiping, false).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_locked_secret_is_reported_without_the_data_folder_path() {
        let dir = scratch("path");
        assert_eq!(plain(&format!("{}/gog_auth.json: denied", dir.display()), &dir), "<data>/gog_auth.json: denied");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
