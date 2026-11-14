//! Updates: a daily, rate-limited look at one manifest, and an Update button that downloads the file
//! for this install, checks its sha256 and hands it over. Nothing installs without the person pressing
//! Update. The pure half (manifest, versions, wording) is `moth_core::update`; this file reaches the
//! network and the disk. Failures show a short sentence with no address. Signing the manifest is P18.
//! See src-tauri/README.md "Updates".

use rusqlite::Connection;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use moth_core::update::{self, Asset, InstallKind, Manifest, ReleaseNotes, Source, UpdateIn, UpdateView};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, State};

use crate::commands::AppState;
use crate::ipc::IpcResult;
use crate::wiping::Wiping;

const STATE_FILE: &str = "update_state.json";
const DOWNLOADS: &str = "updates";
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
pub const CHECK_KEY: &str = "check_for_updates";
const VERSION: &str = env!("CARGO_PKG_VERSION");

static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
struct State_ {
    last_checked: Option<i64>,
    latest: Option<Manifest>,
    failed: Option<String>,
    last_seen_version: Option<String>,
    #[serde(default)]
    later_at: Option<i64>,
    /// `latest` came from the GitHub fallback: shown as a notice, never installed.
    #[serde(default)]
    latest_from_fallback: bool,
    /// What the last Update put on disk; it runs after the next restart.
    #[serde(default)]
    installed_version: Option<String>,
}

static REMOTE_OFF: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Whether Moth's manifest has paused this store's source for everyone.
pub fn remote_off(store: &str) -> bool {
    REMOTE_OFF.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|s| s.eq_ignore_ascii_case(store))
}

fn set_remote_off(list: &[String]) {
    *REMOTE_OFF.lock().unwrap_or_else(|e| e.into_inner()) = list.to_vec();
}

/// Reads the last manifest from disk so a pause that was already announced holds from the first second of this run.
pub fn prime(dir: &Path) {
    if let Some(m) = load(dir).latest {
        set_remote_off(&m.disabled_connectors);
    }
}

fn load(dir: &Path) -> State_ {
    std::fs::read_to_string(dir.join(STATE_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(dir: &Path, state: &State_) {
    if let Ok(text) = serde_json::to_vec_pretty(state) {
        if let Err(e) = crate::cover_files::write_atomic(&dir.join(STATE_FILE), &text) {
            log::warn!("update state not saved reason={}", moth_core::diag_log::value(&e.to_string()));
        }
    }
}

/// Saves unless Moth is deleting its data, so a late click cannot bring the file back.
fn save_unless_wiping(dir: &Path, state: &State_, wiping: &Wiping) -> bool {
    if wiping.active() {
        return false;
    }
    save(dir, state);
    true
}

/// How this copy was installed: where the executable lives and whether it is an AppImage.
pub fn install_kind() -> Option<InstallKind> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.to_string_lossy();
    let appimage = running_appimage(&exe);
    update::classify(std::env::consts::OS, &exe, appimage.as_deref(), Path::new("/var/lib/dpkg/status").exists())
}

/// The AppImage file this process runs from, or `None` when `$APPIMAGE` was only inherited.
pub fn running_appimage(exe: &str) -> Option<String> {
    let env = std::env::var("APPIMAGE").ok();
    let is_file = env.as_deref().is_some_and(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file()));
    update::running_appimage(exe, std::env::var("APPDIR").ok().as_deref(), env.as_deref(), is_file)
}

fn http() -> Result<reqwest::blocking::Client, String> {
    let follow = reqwest::redirect::Policy::custom(|a| if a.previous().len() < 5 && a.url().scheme() == "https" { a.follow() } else { a.stop() });
    reqwest::blocking::Client::builder().redirect(follow).user_agent(format!("Moth/{VERSION}")).build().map_err(|_| "Couldn't start the update check.".to_string())
}

pub fn fetch_manifest_from(url: &str) -> Result<Manifest, String> {
    let unreachable = || "Couldn't reach the update server. Moth tries again later.".to_string();
    let response = http()?.get(url).timeout(CHECK_TIMEOUT).send().map_err(|_| unreachable())?;
    if !response.status().is_success() {
        return Err(format!("The update server answered {}.", response.status().as_u16()));
    }
    let mut body = Vec::new();
    response.take(update::MAX_MANIFEST_BYTES as u64 + 1).read_to_end(&mut body).map_err(|_| unreachable())?;
    update::parse_manifest(&String::from_utf8_lossy(&body))
}

/// The check's manifest: the main address first, then the GitHub release only if that failed. Both are read with
/// the same `parse_manifest`; the second is skipped while Moth is deleting its data.
fn fetch_manifest(dir: &Path, wiping: &Wiping) -> Result<(Manifest, Source), String> {
    fetch_sources(dir, wiping, update::MANIFEST_URL, update::MANIFEST_FALLBACK_URL)
}

fn fetch_sources(dir: &Path, wiping: &Wiping, primary: &str, fallback: &str) -> Result<(Manifest, Source), String> {
    let known = load(dir).latest;
    update::manifest_from_sources(
        fetch_manifest_from(primary),
        || {
            wiping.check()?;
            fetch_manifest_from(fallback)
        },
        known.as_ref(),
    )
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

fn ago(last: Option<i64>, now: i64) -> Option<String> {
    last.map(|t| moth_core::sync::ago((now - t).max(0)))
}

fn build_view(dir: &Path, conn: &Connection, auto_check: bool, now: i64) -> UpdateView {
    let s = load(dir);
    let later = update::still_later(s.later_at, now);
    update::view(crate::repo::language(conn), &UpdateIn { current: VERSION.into(), kind: install_kind(), checked: ago(s.last_checked, now), latest: s.latest, failed: s.failed, auto_check, later, from_fallback: s.latest_from_fallback, installed: s.installed_version, sync_version: 0, peers_newest_sync: crate::sync_peers::peers_newest_sync(conn) })
}

fn auto_check_on(conn: &rusqlite::Connection) -> bool {
    crate::repo::current_user(conn).and_then(|u| crate::repo::load_settings_toggles(conn, &u)).ok().and_then(|t| t.get(CHECK_KEY).copied()).unwrap_or(true)
}

/// Asks `fetch` once when the gap since the last check has passed, and records what came back. The state is read again
/// after the fetch, so a "Later" pressed meanwhile is kept: only the check's own fields are written. A failed
/// check keeps the last good manifest.
fn check_with(dir: &Path, wiping: &Wiping, now: i64, gap: i64, fetch: impl FnOnce() -> Result<(Manifest, Source), String>) -> bool {
    if !update::check_due(load(dir).last_checked, now, gap) {
        return false;
    }
    let outcome = fetch();
    let mut s = load(dir);
    match outcome {
        Ok((m, source)) => {
            set_remote_off(&m.disabled_connectors);
            s.latest = Some(m);
            if source != Source::Known {
                s.latest_from_fallback = source == Source::Fallback;
            }
            s.failed = None;
        }
        Err(why) => s.failed = Some(why),
    }
    s.last_checked = Some(now);
    save_unless_wiping(dir, &s, wiping);
    true
}

struct Busy;

impl Busy {
    fn take() -> Option<Busy> {
        (!BUSY.swap(true, Ordering::SeqCst)).then_some(Busy)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

/// The routines thread's daily look; does nothing while the switch is off, a delete is running or the gap has not passed.
pub fn maybe_check(state: &AppState, wiping: &Wiping) {
    if wiping.active() || state.open().map(|c| !auto_check_on(&c)).unwrap_or(true) {
        return;
    }
    let Some(_busy) = Busy::take() else { return };
    if check_with(&state.data_dir, wiping, now_secs(), update::AUTO_CHECK_EVERY_SECS, || fetch_manifest(&state.data_dir, wiping)) {
        log::info!("update check done");
    }
}

#[tauri::command(async)]
pub fn get_update_view(state: State<AppState>) -> IpcResult<UpdateView> {
    let conn = state.open_read()?;
    let auto = auto_check_on(&conn);
    Ok(build_view(&state.data_dir, &conn, auto, now_secs()))
}

/// The button: a check at most once a minute.
#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> IpcResult<UpdateView> {
    tauri::async_runtime::spawn_blocking(move || {
        let (state, wiping) = (app.state::<AppState>(), app.state::<Wiping>());
        wiping.check()?;
        let conn = state.open_read()?;
        let auto = auto_check_on(&conn);
        if let Some(_busy) = Busy::take() {
            check_with(&state.data_dir, &wiping, now_secs(), update::MANUAL_GAP_SECS, || fetch_manifest(&state.data_dir, &wiping));
        }
        Ok(build_view(&state.data_dir, &conn, auto, now_secs()))
    })
    .await
    .map_err(|e| format!("The update check did not finish: {e}"))?
}

/// Streams `url` into `dest`, stopping past `max` bytes, and keeps the file only when its sha256 is the expected one.
pub fn download_verified(url: &str, dest: &Path, expected_sha: &str, max: u64, wiping: &Wiping) -> Result<(), String> {
    let part = dest.with_extension("part");
    let outcome = (|| -> Result<(), String> {
        let mut response = http()?.get(url).timeout(DOWNLOAD_TIMEOUT).send().map_err(|_| "Couldn't download the update. Check your connection.".to_string())?;
        if !response.status().is_success() {
            return Err(format!("The update server answered {}.", response.status().as_u16()));
        }
        let mut file = std::fs::File::create(&part).map_err(|e| format!("Couldn't save the update: {e}"))?;
        let (mut hash, mut total, mut buf) = (Sha256::new(), 0u64, vec![0u8; 64 * 1024]);
        loop {
            wiping.check()?;
            let n = response.read(&mut buf).map_err(|_| "The download was interrupted.".to_string())?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > max {
                return Err("The update is larger than expected, so Moth stopped.".into());
            }
            hash.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| format!("Couldn't save the update: {e}"))?;
        }
        wiping.check()?;
        file.sync_all().map_err(|e| format!("Couldn't save the update: {e}"))?;
        if !update::sha256_matches(&format!("{:x}", hash.finalize()), expected_sha) {
            return Err("The download didn't match its checksum, so Moth threw it away and installed nothing.".into());
        }
        place_part(&part, dest, wiping)
    })();
    if outcome.is_err() {
        std::fs::remove_file(&part).ok();
    }
    outcome
}

fn place_part(part: &Path, dest: &Path, wiping: &Wiping) -> Result<(), String> {
    wiping.check()?;
    std::fs::rename(part, dest).map_err(|e| format!("Couldn't save the update: {e}"))
}

fn downloads_dir(data_dir: &Path) -> Result<PathBuf, String> {
    let dir = data_dir.join(DOWNLOADS);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make room for the update: {e}"))?;
    Ok(dir)
}

fn file_name(kind: InstallKind, version: &str) -> String {
    match kind {
        InstallKind::WindowsExe => format!("moth-{version}-setup.exe"),
        InstallKind::AppImage => format!("moth-{version}.AppImage"),
        InstallKind::Deb => format!("moth-{version}.deb"),
        InstallKind::Apk => format!("moth-{version}.apk"),
    }
}

/// Replaces the running AppImage: the new file is written beside it and renamed over it.
fn place_appimage(downloaded: &Path, target: &Path) -> Result<(), String> {
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or("Couldn't find where Moth is installed.")?;
    let beside = target.with_file_name(format!("{name}.new"));
    std::fs::copy(downloaded, &beside).map_err(|e| format!("Couldn't write next to the current Moth: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&beside, std::fs::Permissions::from_mode(0o755)).map_err(|e| format!("Couldn't make the update runnable: {e}"))?;
    }
    std::fs::rename(&beside, target).inspect_err(|_| {
        std::fs::remove_file(&beside).ok();
    })
    .map_err(|e| format!("Couldn't replace the current Moth: {e}"))
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct InstallOutcome {
    pub toast: String,
    /// Moth closes itself right after, so the installer can replace its files.
    pub quitting: bool,
    /// The new version is on disk and runs after a restart: true only when Moth replaced its own file
    /// (an AppImage). A `.deb` or APK only opens the system installer, so nothing is installed yet.
    pub restart_pending: bool,
}

fn hand_over(app: &AppHandle, kind: InstallKind, file: &Path) -> Result<InstallOutcome, String> {
    let toast = update::installed_toast(app.state::<crate::commands::AppState>().open_read().map(|c| crate::repo::language(&c)).unwrap_or_default(), kind);
    match kind {
        InstallKind::WindowsExe => {
            std::process::Command::new(file).spawn().map_err(|e| format!("Couldn't start the installer: {e}"))?;
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500));
                app.exit(0);
            });
            Ok(InstallOutcome { toast, quitting: true, restart_pending: false })
        }
        InstallKind::AppImage => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let target = running_appimage(&exe.to_string_lossy()).map(PathBuf::from).ok_or("Couldn't find where Moth is installed.")?;
            place_appimage(file, &target)?;
            Ok(InstallOutcome { toast, quitting: false, restart_pending: true })
        }
        InstallKind::Deb => {
            crate::outer_env::open_url(&file.to_string_lossy())?;
            Ok(InstallOutcome { toast, quitting: false, restart_pending: false })
        }
        InstallKind::Apk => {
            #[cfg(target_os = "android")]
            crate::android_bridge::install_apk(file).map_err(|e| format!("Couldn't open the installer: {e}"))?;
            #[cfg(not(target_os = "android"))]
            return Err("Installing an APK only works on Android.".to_string());
            #[cfg(target_os = "android")]
            Ok(InstallOutcome { toast, quitting: false, restart_pending: false })
        }
    }
}

fn asset_for(lang: moth_core::i18n::Lang, dir: &Path, kind: InstallKind) -> Result<(String, Asset), String> {
    let s = load(dir);
    if s.latest_from_fallback && s.latest.as_ref().is_some_and(|m| update::is_newer(VERSION, &m.version)) {
        return Err(update::fallback_notice(lang));
    }
    let m = s.latest.filter(|m| update::is_newer(VERSION, &m.version)).ok_or_else(|| moth_core::i18n::tr(lang, "There is no newer version to install."))?;
    let asset = update::pick(&m, kind).cloned().ok_or_else(|| moth_core::i18n::tr(lang, "There is no installer for this device yet."))?;
    Ok((m.version, asset))
}

/// Downloads, verifies and hands over the update for this install. Package-managed installs refuse.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> IpcResult<InstallOutcome> {
    tauri::async_runtime::spawn_blocking(move || install_update_blocking(app))
        .await
        .map_err(|e| format!("The update did not finish: {e}"))?
}

fn install_update_blocking(app: AppHandle) -> IpcResult<InstallOutcome> {
    let (state, wiping) = (app.state::<AppState>(), app.state::<Wiping>());
    wiping.check()?;
    let kind = install_kind().ok_or("This copy of Moth is managed by a package manager. Update it there.")?;
    let (version, asset) = asset_for(crate::repo::language(&state.open_read().map_err(|e| e.to_string())?), &state.data_dir, kind)?;
    let _busy = Busy::take().ok_or("An update check or download is already running.")?;
    let dir = downloads_dir(&state.data_dir)?;
    wiping.check().inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&dir);
    })?;
    let file = dir.join(file_name(kind, &version));
    log::info!("update download starts version={version}");
    download_verified(&asset.url, &file, &asset.sha256, asset.size.min(update::MAX_INSTALLER_BYTES), &wiping)?;
    log::info!("update download verified");
    let outcome = hand_over(&app, kind, &file)?;
    if outcome.restart_pending {
        let mut s = load(&state.data_dir);
        s.installed_version = Some(version);
        save_unless_wiping(&state.data_dir, &s, &wiping);
    }
    Ok(outcome)
}

/// The changelog to show once after an update; a first launch only records the version.
#[tauri::command(async)]
pub fn get_whats_new(state: State<AppState>, wiping: State<Wiping>) -> IpcResult<Option<ReleaseNotes>> {
    let mut s = load(&state.data_dir);
    let notes = update::whats_new(VERSION, s.last_seen_version.as_deref());
    if s.last_seen_version.is_none() {
        s.last_seen_version = Some(VERSION.into());
        save_unless_wiping(&state.data_dir, &s, &wiping);
    }
    Ok(notes)
}

/// Later on the update item: it returns with the next daily check, at most once a day.
#[tauri::command(async)]
pub fn defer_update(state: State<AppState>, wiping: State<Wiping>) -> IpcResult<()> {
    let mut s = load(&state.data_dir);
    s.later_at = Some(now_secs());
    save_unless_wiping(&state.data_dir, &s, &wiping);
    Ok(())
}

#[tauri::command(async)]
pub fn dismiss_whats_new(state: State<AppState>, wiping: State<Wiping>) -> IpcResult<()> {
    let mut s = load(&state.data_dir);
    s.last_seen_version = Some(VERSION.into());
    save_unless_wiping(&state.data_dir, &s, &wiping);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// `REMOTE_OFF` is one static: every test that checks, primes or sets it holds this.
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }
    use crate::stub_http::{serve_raw, Answer};

    #[test]
    fn a_finished_download_is_not_put_in_place_while_the_data_is_being_deleted() {
        let d = dir("wipe-place");
        std::fs::create_dir_all(&d).unwrap();
        let (part, dest) = (d.join("u.part"), d.join("u.exe"));
        std::fs::write(&part, b"x").unwrap();
        let wiping = Wiping::default();
        wiping.begin();
        assert!(place_part(&part, &dest, &wiping).is_err());
        assert!(!dest.exists());
        wiping.end();
        place_part(&part, &dest, &wiping).unwrap();
        assert!(dest.is_file());
    }

    #[test]
    fn the_update_state_is_not_saved_while_the_data_is_being_deleted() {
        let d = dir("wipe-save");
        let wiping = Wiping::default();
        wiping.begin();
        assert!(!save_unless_wiping(&d, &State_ { later_at: Some(1), ..State_::default() }, &wiping));
        assert!(!d.join(STATE_FILE).exists());
        wiping.end();
        assert!(save_unless_wiping(&d, &State_ { later_at: Some(1), ..State_::default() }, &wiping));
        assert_eq!(load(&d).later_at, Some(1));
    }

    #[test]
    fn a_check_that_finishes_during_a_delete_leaves_no_state_file() {
        let _g = serial();
        let d = dir("wipe-check");
        let wiping = Wiping::default();
        let during = wiping.clone();
        assert!(check_with(&d, &wiping, 1_000, 3_600, move || {
            during.begin();
            Err("no connection".into())
        }));
        assert!(!d.join(STATE_FILE).exists());
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-updates-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sha(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn manifest_json(version: &str, hash: &str) -> String {
        format!(
            r#"{{"version":"{version}","notes":{{"version":"{version}","date":"2026-11-01","summary":"Fixes.","changes":["One thing."]}},"assets":[{{"kind":"app_image","url":"https://updates.getmoth.app/x","sha256":"{hash}","size":10}}]}}"#
        )
    }

    #[test]
    fn a_manifest_is_read_from_the_server_and_a_page_that_is_not_one_is_refused() {
        let good = manifest_json("0.2.0", &sha(b"x"));
        let stub = serve_raw(move |_| Answer::json(&good));
        assert_eq!(fetch_manifest_from(&format!("{}/v1/manifest.json", stub.base)).unwrap().version, "0.2.0");
        let portal = serve_raw(|_| Answer::json("<html>sign in to the wifi</html>"));
        assert!(fetch_manifest_from(&portal.base).unwrap_err().contains("not valid"));
        let down = serve_raw(|_| Answer::status(503));
        let why = fetch_manifest_from(&down.base).unwrap_err();
        assert!(why.contains("503") && !why.contains("127.0.0.1"), "{why}");
    }

    #[test]
    fn a_failing_primary_falls_back_and_the_fallback_gets_the_same_checks() {
        let d = dir("sources");
        let wiping = Wiping::default();
        let down = serve_raw(|_| Answer::status(503));
        let good_body = manifest_json("0.2.0", &sha(b"x"));
        let good = serve_raw(move |_| Answer::json(&good_body));
        assert_eq!(fetch_sources(&d, &wiping, &down.base, &good.base).unwrap().0.version, "0.2.0");
        let portal = serve_raw(|_| Answer::json("<html>wifi</html>"));
        assert_eq!(fetch_sources(&d, &wiping, &good.base, &portal.base).unwrap().1, Source::Primary);
        let bad_hash = serve_raw(|_| Answer::json(&manifest_json("0.2.0", "nothex")));
        let why = fetch_sources(&d, &wiping, &down.base, &bad_hash.base).unwrap_err();
        assert!(why.contains("503") && !why.contains("127.0.0.1"), "{why}");
        let both = fetch_sources(&d, &wiping, &down.base, &portal.base).unwrap_err();
        assert!(both.contains("503"), "{both}");
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_fallback_older_than_the_last_good_manifest_is_refused_and_the_check_still_counts_one_failure() {
        let _g = serial();
        let d = dir("sources-old");
        let m: Manifest = serde_json::from_str(&manifest_json("0.3.0", &sha(b"x"))).unwrap();
        let first = m.clone();
        assert!(check_with(&d, &Wiping::default(), 1_000, 3_600, move || Ok((first, Source::Primary))));
        let down = serve_raw(|_| Answer::status(503));
        let old_body = manifest_json("0.2.0", &sha(b"x"));
        let old = serve_raw(move |_| Answer::json(&old_body));
        let wiping = Wiping::default();
        assert!(check_with(&d, &wiping, 10_000, 3_600, || fetch_sources(&d, &wiping, &down.base, &old.base)));
        let s = load(&d);
        assert_eq!((s.last_checked, s.failed.is_some(), s.latest.as_ref().map(|m| m.version.as_str())), (Some(10_000), true, Some("0.3.0")));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_fallback_snapshot_keeps_the_pause_the_live_manifest_set_and_is_a_notice_only() {
        let _g = serial();
        let d = dir("sources-merge");
        let wiping = Wiping::default();
        let mut live: Manifest = serde_json::from_str(&manifest_json("0.2.0", &sha(b"x"))).unwrap();
        live.disabled_connectors = vec!["zz_merge".into()];
        live.min_sync_version = Some(4);
        let first = live.clone();
        assert!(check_with(&d, &wiping, 1_000, 3_600, move || Ok((first, Source::Primary))));
        assert!(!load(&d).latest_from_fallback);
        let down = serve_raw(|_| Answer::status(503));
        let snap_body = manifest_json("0.3.0", &sha(b"x"));
        let snap = serve_raw(move |_| Answer::json(&snap_body));
        assert!(check_with(&d, &wiping, 10_000, 3_600, || fetch_sources(&d, &wiping, &down.base, &snap.base)));
        let s = load(&d);
        let m = s.latest.unwrap();
        assert!(s.latest_from_fallback && s.failed.is_none());
        assert_eq!((m.disabled_connectors, m.min_sync_version), (vec!["zz_merge".to_string()], Some(4)));
        assert!(remote_off("zz_merge"));
        set_remote_off(&[]);
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_fallback_of_the_known_version_keeps_the_known_manifest_and_its_flag() {
        let _g = serial();
        let d = dir("sources-same");
        let wiping = Wiping::default();
        let live: Manifest = serde_json::from_str(&manifest_json("0.2.0", &sha(b"x"))).unwrap();
        let first = live.clone();
        assert!(check_with(&d, &wiping, 1_000, 3_600, move || Ok((first, Source::Primary))));
        let down = serve_raw(|_| Answer::status(503));
        let snap_body = manifest_json("0.2.0", &sha(b"x"));
        let snap = serve_raw(move |_| Answer::json(&snap_body));
        assert!(check_with(&d, &wiping, 10_000, 3_600, || fetch_sources(&d, &wiping, &down.base, &snap.base)));
        let s = load(&d);
        assert_eq!((s.latest, s.latest_from_fallback, s.failed, s.last_checked), (Some(live), false, None, Some(10_000)));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_check_keeps_a_later_pressed_while_it_was_fetching() {
        let _g = serial();
        let d = dir("check-later");
        let m: Manifest = serde_json::from_str(&manifest_json("0.2.0", &sha(b"x"))).unwrap();
        check_with(&d, &Wiping::default(), 1_000, 3_600, || {
            let mut mid = load(&d);
            mid.later_at = Some(1_500);
            mid.last_seen_version = Some("0.1.0".into());
            save(&d, &mid);
            Ok((m, Source::Primary))
        });
        let s = load(&d);
        assert_eq!((s.later_at, s.last_seen_version.as_deref(), s.last_checked, s.latest.is_some()), (Some(1_500), Some("0.1.0"), Some(1_000), true));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn install_refuses_a_manifest_that_came_from_the_fallback() {
        let d = dir("fallback-install");
        let newer: Manifest = serde_json::from_str(&manifest_json("99.0.0", &sha(b"x"))).unwrap();
        save(&d, &State_ { latest: Some(newer.clone()), latest_from_fallback: true, ..Default::default() });
        assert_eq!(asset_for(moth_core::i18n::Lang::English, &d, InstallKind::AppImage).unwrap_err(), update::fallback_notice(moth_core::i18n::Lang::English));
        save(&d, &State_ { latest: Some(newer), latest_from_fallback: false, ..Default::default() });
        assert_eq!(asset_for(moth_core::i18n::Lang::English, &d, InstallKind::AppImage).unwrap().0, "99.0.0");
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn the_fallback_is_not_asked_while_data_is_being_deleted() {
        let d = dir("sources-wipe");
        let wiping = Wiping::default();
        wiping.begin();
        let down = serve_raw(|_| Answer::status(503));
        let good_body = manifest_json("0.2.0", &sha(b"x"));
        let good = serve_raw(move |_| Answer::json(&good_body));
        assert!(fetch_sources(&d, &wiping, &down.base, &good.base).is_err());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_check_runs_once_per_gap_keeps_the_last_good_manifest_on_failure_and_records_when() {
        let _g = serial();
        let d = dir("check");
        let m: Manifest = serde_json::from_str(&manifest_json("0.2.0", &sha(b"x"))).unwrap();
        let first = m.clone();
        assert!(check_with(&d, &Wiping::default(), 1_000, 3_600, move || Ok((first, Source::Primary))));
        assert!(!check_with(&d, &Wiping::default(), 1_100, 3_600, || panic!("rate limited: no second call")));
        assert!(check_with(&d, &Wiping::default(), 5_000, 3_600, || Err("no connection".into())));
        let s = load(&d);
        assert_eq!((s.last_checked, s.failed.as_deref(), s.latest.as_ref().map(|m| m.version.as_str())), (Some(5_000), Some("no connection"), Some("0.2.0")));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_manifest_pause_turns_a_connector_off_for_everyone_and_survives_a_restart() {
        let _g = serial();
        let d = dir("remote");
        let mut m: Manifest = serde_json::from_str(&manifest_json("0.2.0", &sha(b"x"))).unwrap();
        m.disabled_connectors = vec!["zz_paused".into()];
        assert!(!remote_off("zz_paused"));
        assert!(check_with(&d, &Wiping::default(), 1_000, 3_600, move || Ok((m, Source::Primary))));
        assert!(remote_off("zz_paused") && remote_off("ZZ_PAUSED") && !remote_off("steam"));
        set_remote_off(&[]);
        prime(&d);
        assert!(remote_off("zz_paused"));
        set_remote_off(&[]);
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn later_is_remembered_and_the_update_item_returns_after_a_day() {
        let d = dir("later");
        let mut s = State_ { latest: Some(serde_json::from_str(&manifest_json("99.0.0", &sha(b"x"))).unwrap()), ..Default::default() };
        s.later_at = Some(1_000);
        save(&d, &s);
        assert_eq!(load(&d).later_at, Some(1_000));
        assert!(update::still_later(load(&d).later_at, 1_000 + 3_600) && !update::still_later(load(&d).later_at, 1_000 + 90_000));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_download_is_kept_only_when_its_sha256_matches_and_a_wrong_or_oversized_one_leaves_no_file() {
        let d = dir("download");
        let body = b"installer bytes".to_vec();
        let served = body.clone();
        let stub = serve_raw(move |_| Answer { status: 200, body: served.clone(), content_type: "application/octet-stream", location: None });
        let (dest, wiping) = (d.join("moth.AppImage"), Wiping::default());
        download_verified(&stub.base, &dest, &sha(&body), 1000, &wiping).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), body);
        let bad = d.join("bad.AppImage");
        let why = download_verified(&stub.base, &bad, &sha(b"something else"), 1000, &wiping).unwrap_err();
        assert!(why.contains("checksum") && !bad.exists() && !bad.with_extension("part").exists(), "{why}");
        let big = d.join("big.AppImage");
        assert!(download_verified(&stub.base, &big, &sha(&body), 4, &wiping).unwrap_err().contains("larger"));
        assert!(!big.exists() && !big.with_extension("part").exists());
        std::fs::remove_dir_all(d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn an_appimage_is_replaced_in_place_and_stays_runnable() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("place");
        let (new, current) = (d.join("new"), d.join("Moth.AppImage"));
        std::fs::write(&new, b"v2").unwrap();
        std::fs::write(&current, b"v1").unwrap();
        place_appimage(&new, &current).unwrap();
        assert_eq!(std::fs::read(&current).unwrap(), b"v2");
        assert_eq!(std::fs::metadata(&current).unwrap().permissions().mode() & 0o111, 0o111);
        assert!(!d.join("Moth.AppImage.new").exists());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn the_installer_is_only_picked_from_a_newer_manifest_with_a_file_for_this_install() {
        let d = dir("asset");
        assert!(asset_for(moth_core::i18n::Lang::English, &d, InstallKind::AppImage).unwrap_err().contains("no newer"));
        let mut s = State_ { latest: Some(serde_json::from_str(&manifest_json("0.0.9", &sha(b"x"))).unwrap()), ..Default::default() };
        save(&d, &s);
        assert!(asset_for(moth_core::i18n::Lang::English, &d, InstallKind::AppImage).unwrap_err().contains("no newer"), "older is not an update");
        s.latest = Some(serde_json::from_str(&manifest_json("99.0.0", &sha(b"x"))).unwrap());
        save(&d, &s);
        assert_eq!(asset_for(moth_core::i18n::Lang::English, &d, InstallKind::AppImage).unwrap().0, "99.0.0");
        assert!(asset_for(moth_core::i18n::Lang::English, &d, InstallKind::Deb).unwrap_err().contains("no installer"));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn the_names_of_downloaded_files_carry_the_version_and_the_right_extension() {
        assert_eq!(file_name(InstallKind::WindowsExe, "1.2.3"), "moth-1.2.3-setup.exe");
        assert!(file_name(InstallKind::Apk, "1.2.3").ends_with(".apk") && file_name(InstallKind::Deb, "1.2.3").ends_with(".deb"));
    }
}
