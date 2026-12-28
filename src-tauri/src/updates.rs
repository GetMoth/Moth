//! Updates: a daily, rate-limited look at one manifest, and an Update button that downloads the file
//! for this install, checks its sha256 and hands it over. Nothing installs without the person pressing
//! Update. The pure half (manifest, versions, wording) is `moth_core::update`; this file reaches the
//! network and the disk. Failures show a short sentence with no address. A manifest is trusted only with a valid
//! detached Ed25519 signature (`manifest.json.sig`) by the compiled-in update key.
//! See src-tauri/README.md "Updates".

use rusqlite::Connection;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::Duration;

use moth_core::i18n::{tr, tr_with, Lang};
use moth_core::update::{self, answered, Asset, CountStored, InstallError, InstallKind, Manifest, PendingInstall, ReleaseNotes, Settled, Source, UpdateIn, UpdateNotice, UpdateView};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager, State};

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
static STATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static COUNT_TRIED_DAY: AtomicI32 = AtomicI32::new(0);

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
    /// Written before the Windows installer starts; `update::settle` reads it at the next start.
    #[serde(default)]
    pending_install: Option<PendingInstall>,
    /// The Windows installer stopped with an error while Moth was still open; cleared by the next Update.
    #[serde(default)]
    install_error: Option<InstallError>,
    #[serde(default)]
    count_off: bool,
    #[serde(default)]
    count_note_seen: bool,
    #[serde(default)]
    count: CountStored,
}

static REMOTE_OFF: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
std::thread_local! {
    static TEST_REMOTE_OFF: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(crate) fn with_remote_off<T>(list: &[&str], f: impl FnOnce() -> T) -> T {
    struct Reset(Vec<String>);
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_REMOTE_OFF.with(|t| *t.borrow_mut() = std::mem::take(&mut self.0));
        }
    }
    let prev = TEST_REMOTE_OFF.with(|t| std::mem::replace(&mut *t.borrow_mut(), list.iter().map(|s| (*s).to_string()).collect()));
    let _reset = Reset(prev);
    f()
}

/// Whether Moth's manifest has paused this store's source for everyone.
pub fn remote_off(store: &str) -> bool {
    #[cfg(test)]
    if TEST_REMOTE_OFF.with(|t| t.borrow().iter().any(|s| s.eq_ignore_ascii_case(store))) {
        return true;
    }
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

/// The sync floor (`min_sync_version`) of the last good manifest, for Settings > Devices.
pub fn sync_floor(dir: &Path) -> Option<u32> {
    update::sync_floor(load(dir).latest.as_ref())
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

/// Loads the update state, applies `change` and saves it, all under `STATE_LOCK`, so two threads changing different
/// fields cannot overwrite each other. Nothing is written when `change` left the state as it was; `None` means the
/// change was dropped because Moth is deleting its data.
fn edit<R>(dir: &Path, wiping: &Wiping, change: impl FnOnce(&mut State_) -> R) -> Option<R> {
    let _held = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = load(dir);
    let before = s.clone();
    let out = change(&mut s);
    (s == before || save_unless_wiping(dir, &s, wiping)).then_some(out)
}

/// How this copy was installed: where the executable lives and whether it is an AppImage.
pub fn install_kind() -> Option<InstallKind> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.to_string_lossy();
    let appimage = running_appimage(&exe);
    update::classify(std::env::consts::OS, &exe, appimage.as_deref(), Path::new("/var/lib/dpkg/status").exists(), Path::new("/usr/bin/rpm").exists())
}

/// The AppImage file this process runs from, or `None` when `$APPIMAGE` was only inherited.
pub fn running_appimage(exe: &str) -> Option<String> {
    let env = std::env::var("APPIMAGE").ok();
    let is_file = env.as_deref().is_some_and(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file()));
    update::running_appimage(exe, std::env::var("APPDIR").ok().as_deref(), env.as_deref(), is_file)
}

fn http() -> Result<reqwest::blocking::Client, String> {
    let follow = reqwest::redirect::Policy::custom(|a| if a.previous().len() < 5 && a.url().scheme() == "https" { a.follow() } else { a.stop() });
    reqwest::blocking::Client::builder().redirect(follow).user_agent(format!("Moth/{VERSION}")).build().map_err(|_| update::CANT_START.to_string())
}

fn unreachable() -> String {
    update::UNREACHABLE.to_string()
}

/// The body of `url` (at most `cap` + 1 bytes, so the reader can refuse an oversized one), or the status it
/// answered instead. The error is the one unreachable sentence, with no address.
fn get_body(url: &str, cap: usize) -> Result<Result<Vec<u8>, u16>, String> {
    let response = http()?.get(url).timeout(CHECK_TIMEOUT).send().map_err(|_| unreachable())?;
    if !response.status().is_success() {
        return Ok(Err(response.status().as_u16()));
    }
    let mut body = Vec::new();
    response.take(cap as u64 + 1).read_to_end(&mut body).map_err(|_| unreachable())?;
    Ok(Ok(body))
}

/// verifies against `key` over the exact bytes. With no key (the placeholder) nothing is fetched. A missing
/// signature is a refusal, never a pass.
pub fn fetch_manifest_from(url: &str, key: Option<&[u8; 32]>) -> Result<Manifest, String> {
    let Some(key) = key else { return Err(update::NO_KEY.into()) };
    let manifest = get_body(url, update::MAX_MANIFEST_BYTES)?.map_err(answered)?;
    let sig = get_body(&format!("{}{}", url.split('?').next().unwrap_or(url), update::SIG_SUFFIX), update::MAX_SIG_BYTES)?.unwrap_or_default();
    update::read_signed_manifest(&manifest, &sig, Some(key)).map_err(|why| {
        if why == update::NO_KEY || why == update::BAD_SIG {
            return why;
        }
        log::warn!("update list unreadable reason={}", moth_core::diag_log::value(&why));
        update::UNREADABLE.to_string()
    })
}

/// The check's manifest: the main address first, then the GitHub release only if that failed. Both are read with
/// the same `fetch_manifest_from` (signature, then `parse_manifest`); the second is skipped while Moth is deleting its data.
fn fetch_manifest(dir: &Path, wiping: &Wiping) -> Result<(Manifest, Source), String> {
    fetch_sources(dir, wiping, update::MANIFEST_URL, update::MANIFEST_FALLBACK_URL, update::update_key().as_ref())
}

fn fetch_sources(dir: &Path, wiping: &Wiping, primary: &str, fallback: &str, key: Option<&[u8; 32]>) -> Result<(Manifest, Source), String> {
    let known = load(dir).latest;
    update::manifest_from_sources(
        fetch_manifest_from(primary, key),
        || {
            wiping.check()?;
            fetch_manifest_from(fallback, key)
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
    let failed_install = match update::settle(VERSION, s.pending_install.as_ref()) {
        Settled::Failed(v) => Some(v),
        _ => None,
    };
    update::view(crate::repo::language(conn), &UpdateIn { current: VERSION.into(), kind: install_kind(), checked: ago(s.last_checked, now), latest: s.latest, failed: s.failed, auto_check, count_me: !s.count_off, count_note_seen: s.count_note_seen, later, from_fallback: s.latest_from_fallback, installed: s.installed_version, this_sync: None, peers: crate::sync_peers::peer_syncs(conn), failed_install, install_error: s.install_error })
}

fn auto_check_on(conn: &rusqlite::Connection) -> bool {
    crate::repo::current_user(conn).and_then(|u| crate::repo::load_settings_toggles(conn, &u)).ok().and_then(|t| t.get(CHECK_KEY).copied()).unwrap_or(true)
}

/// A failed check is tried again after this long instead of waiting out the whole gap.
const RETRY_AFTER_FAILURE_SECS: i64 = 1800;

/// Asks `fetch` once when the gap since the last check has passed, and records what came back. The state is read again
/// after the fetch, so a "Later" pressed meanwhile is kept: only the check's own fields are written. A failed
/// check keeps the last good manifest.
fn check_with(dir: &Path, wiping: &Wiping, now: i64, gap: i64, fetch: impl FnOnce() -> Result<(Manifest, Source), String>) -> bool {
    let before = load(dir);
    let gap = if before.failed.is_some() { gap.min(RETRY_AFTER_FAILURE_SECS) } else { gap };
    if !update::check_due(before.last_checked, now, gap) {
        return false;
    }
    let outcome = fetch();
    edit(dir, wiping, |s| {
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
    });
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

struct Endpoints<'a> {
    manifest: &'a str,
    fallback: &'a str,
    count: &'a str,
}

const LIVE: Endpoints<'static> = Endpoints { manifest: update::MANIFEST_URL, fallback: update::MANIFEST_FALLBACK_URL, count: update::COUNT_URL };

struct CountPlan {
    query: String,
    after: CountStored,
    day: i32,
}

fn platform() -> &'static str {
    update::platform_name(install_kind(), crate::flatpak::sandboxed())
}

fn devices(conn: &Connection) -> usize {
    crate::sync_peers::peer_ids(conn).map_or(1, |peers| peers.len() + 1)
}

fn count_plan(state: &State_, platform: &str, devices: usize, now: chrono::DateTime<chrono::Utc>) -> Option<CountPlan> {
    use chrono::Datelike;
    let day = now.date_naive().num_days_from_ce();
    if state.count_off || !state.count_note_seen || COUNT_TRIED_DAY.load(Ordering::SeqCst) == day {
        return None;
    }
    let (flags, after) = update::count_flags(now, &state.count, devices)?;
    Some(CountPlan { query: update::count_query(platform, &flags), after, day })
}

fn with_query(url: &str, query: &str) -> String {
    format!("{url}?{query}")
}

fn send_count(url: &str) -> bool {
    let client = reqwest::blocking::Client::builder().redirect(reqwest::redirect::Policy::none()).user_agent(format!("Moth/{VERSION}")).timeout(CHECK_TIMEOUT).build();
    client.and_then(|c| c.get(url).send()).is_ok_and(|r| r.status().is_success())
}

fn record_count(dir: &Path, wiping: &Wiping, after: CountStored) {
    edit(dir, wiping, |s| s.count = after);
}

fn tick(dir: &Path, wiping: &Wiping, auto: bool, plan: Option<CountPlan>, now: i64, e: &Endpoints, key: Option<&[u8; 32]>) -> bool {
    let mut counted = false;
    let checked = auto
        && check_with(dir, wiping, now, update::AUTO_CHECK_EVERY_SECS, || {
            let primary = plan.as_ref().map_or_else(|| e.manifest.to_string(), |p| with_query(e.manifest, &p.query));
            if let Some(p) = &plan {
                COUNT_TRIED_DAY.store(p.day, Ordering::SeqCst);
            }
            let found = fetch_sources(dir, wiping, &primary, e.fallback, key);
            counted = plan.is_some() && matches!(found, Ok((_, Source::Primary)));
            found
        });
    let Some(plan) = plan else { return checked };
    if !checked && !wiping.active() {
        COUNT_TRIED_DAY.store(plan.day, Ordering::SeqCst);
        counted = send_count(&with_query(e.count, &plan.query));
    }
    if counted {
        record_count(dir, wiping, plan.after);
    }
    checked
}

pub fn maybe_check(state: &AppState, wiping: &Wiping, counting: bool) {
    if wiping.active() {
        return;
    }
    let Ok(conn) = state.open() else { return };
    let auto = auto_check_on(&conn);
    let now = chrono::Utc::now();
    let plan = counting.then(|| count_plan(&load(&state.data_dir), platform(), devices(&conn), now)).flatten();
    drop(conn);
    if !auto && plan.is_none() {
        return;
    }
    let Some(_busy) = Busy::take() else { return };
    if tick(&state.data_dir, wiping, auto, plan, now.timestamp(), &LIVE, update::update_key().as_ref()) {
        log::info!("update check done");
    }
}

pub fn on_resume(app: &AppHandle) {
    if !cfg!(target_os = "android") {
        return;
    }
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let app = app.clone();
    tasks.spawn_job("count_resume", move |_| {
        if let (Some(state), Some(wiping)) = (app.try_state::<AppState>(), app.try_state::<Wiping>()) {
            maybe_check(&state, &wiping, true);
        }
    });
}

fn request_line(state: &State_, auto: bool, platform: &str, devices: usize, now: chrono::DateTime<chrono::Utc>) -> Option<String> {
    if state.count_off {
        return None;
    }
    let (at, (flags, _)) = [now, now + chrono::Duration::days(1)].into_iter().find_map(|at| update::count_flags(at, &state.count, devices).map(|f| (at, f)))?;
    let base = if auto && update::check_due(state.last_checked, at.timestamp(), update::AUTO_CHECK_EVERY_SECS) { update::MANIFEST_URL } else { update::COUNT_URL };
    Some(with_query(base, &update::count_query(platform, &flags)))
}

#[tauri::command(async)]
pub fn get_count_request(state: State<AppState>) -> IpcResult<Option<String>> {
    let conn = state.open_read()?;
    Ok(request_line(&load(&state.data_dir), auto_check_on(&conn), platform(), devices(&conn), chrono::Utc::now()))
}

/// The person's answer to the count question: the switch, and the one-time note counts as answered.
#[tauri::command(async)]
pub fn answer_count(state: State<AppState>, wiping: State<Wiping>, on: bool) -> IpcResult<()> {
    edit(&state.data_dir, &wiping, |s| {
        s.count_off = !on;
        s.count_note_seen = true;
    });
    Ok(())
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
    let handle = app.clone();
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
    .map_err(|e| tr_with(lang_of(&handle), "Looking for updates did not finish: {}", &[&e.to_string()]))?
}

/// Streams `url` into `dest`, stopping past `max` bytes, and keeps the file only when its sha256 is the expected one.
pub fn download_verified(lang: Lang, url: &str, dest: &Path, expected_sha: &str, max: u64, wiping: &Wiping) -> Result<(), String> {
    let part = dest.with_extension("part");
    let outcome = (|| -> Result<(), String> {
        let mut response = http().map_err(|why| tr(lang, &why))?.get(url).timeout(DOWNLOAD_TIMEOUT).send().map_err(|_| tr(lang, "Couldn't download the update. Make sure you're online."))?;
        if !response.status().is_success() {
            return Err(update::failure_in(lang, &answered(response.status().as_u16())));
        }
        let mut file = std::fs::File::create(&part).map_err(|e| save_failed(lang, &e))?;
        let (mut hash, mut total, mut buf) = (Sha256::new(), 0u64, vec![0u8; 64 * 1024]);
        loop {
            wiping.check()?;
            let n = response.read(&mut buf).map_err(|_| tr(lang, "The download was interrupted."))?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > max {
                return Err(tr(lang, "The update is larger than expected, so Moth stopped."));
            }
            hash.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| save_failed(lang, &e))?;
        }
        wiping.check()?;
        file.sync_all().map_err(|e| save_failed(lang, &e))?;
        if !update::sha256_matches(&hash.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>(), expected_sha) {
            return Err(tr(lang, "The download was damaged, so Moth deleted it and installed nothing. Try again."));
        }
        place_part(lang, &part, dest, wiping)
    })();
    if outcome.is_err() {
        std::fs::remove_file(&part).ok();
    }
    outcome
}

fn save_failed(lang: Lang, e: &std::io::Error) -> String {
    tr_with(lang, "Couldn't save the update: {}", &[&e.to_string()])
}

fn place_part(lang: Lang, part: &Path, dest: &Path, wiping: &Wiping) -> Result<(), String> {
    wiping.check()?;
    std::fs::rename(part, dest).map_err(|e| save_failed(lang, &e))
}

fn downloads_dir(lang: Lang, data_dir: &Path) -> Result<PathBuf, String> {
    let dir = data_dir.join(DOWNLOADS);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| save_failed(lang, &e))?;
    Ok(dir)
}

fn file_name(kind: InstallKind, version: &str) -> String {
    match kind {
        InstallKind::WindowsExe => format!("moth-{version}-setup.exe"),
        InstallKind::AppImage => format!("moth-{version}.AppImage"),
        InstallKind::Deb => format!("moth-{version}.deb"),
        InstallKind::Rpm => format!("moth-{version}.rpm"),
        InstallKind::Apk => format!("moth-{version}.apk"),
    }
}

/// Replaces the running AppImage: the new file is written beside it and renamed over it.
fn place_appimage(lang: Lang, downloaded: &Path, target: &Path) -> Result<(), String> {
    let replace_failed = |e: std::io::Error| tr_with(lang, "Couldn't replace the current Moth: {}", &[&e.to_string()]);
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| not_found(lang))?;
    let beside = target.with_file_name(format!("{name}.new"));
    std::fs::copy(downloaded, &beside).map_err(replace_failed)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&beside, std::fs::Permissions::from_mode(0o755)).map_err(replace_failed)?;
    }
    std::fs::rename(&beside, target).inspect_err(|_| {
        std::fs::remove_file(&beside).ok();
    })
    .map_err(replace_failed)
}

fn not_found(lang: Lang) -> String {
    tr(lang, "Couldn't find where Moth is installed.")
}

fn lang_of(app: &AppHandle) -> Lang {
    app.state::<AppState>().open_read().map(|c| crate::repo::language(&c)).unwrap_or_default()
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct InstallOutcome {
    pub toast: String,
    /// Moth closes itself right after, so the installer can replace its files.
    pub quitting: bool,
    /// The new version is on disk and runs after a restart: true only when Moth replaced its own file
    /// (an AppImage). A `.deb`, `.rpm` or APK only opens the system installer, so nothing is installed yet.
    pub restart_pending: bool,
}

/// The exit code of an installer that stopped with an error before `grace` ran out; none while it still runs or
/// after it finished cleanly. `poll` is `Child::try_wait`.
fn early_failure(mut poll: impl FnMut() -> std::io::Result<Option<std::process::ExitStatus>>, grace: Duration) -> Option<i32> {
    let until = std::time::Instant::now() + grace;
    loop {
        match poll() {
            Ok(Some(status)) => return (!status.success()).then(|| status.code().unwrap_or(-1)),
            Ok(None) if std::time::Instant::now() < until => std::thread::sleep(Duration::from_millis(100)),
            _ => return None,
        }
    }
}

/// Saves the pending-install marker, starts the passive installer and watches it for the grace period: Moth closes
/// unless the installer stops with an error first, which is then kept for the row and sent as `UPDATE_FAILED`.
fn start_windows_installer(lang: Lang, app: &AppHandle, file: &Path, version: &str) -> Result<(), String> {
    let (dir, wiping) = (app.state::<AppState>().data_dir.clone(), app.state::<Wiping>());
    wiping.check()?;
    edit(&dir, &wiping, |s| s.pending_install = Some(PendingInstall { from: VERSION.into(), to: version.into(), shown: false }));
    let mut child = match std::process::Command::new(file).args(update::WINDOWS_UPDATE_ARGS).spawn() {
        Ok(child) => child,
        Err(e) => {
            edit(&dir, &wiping, |s| s.pending_install = None);
            return Err(tr_with(lang, "Couldn't open the installer: {}", &[&e.to_string()]));
        }
    };
    log::info!("update installer started version={version}");
    let (app, version) = (app.clone(), version.to_string());
    std::thread::spawn(move || match early_failure(|| child.try_wait(), Duration::from_millis(update::INSTALLER_GRACE_MS)) {
        None => app.exit(0),
        Some(code) => {
            log::warn!("update installer stopped code={code}");
            let (dir, wiping) = (app.state::<AppState>().data_dir.clone(), app.state::<Wiping>());
            edit(&dir, &wiping, |s| {
                s.pending_install = None;
                s.install_error = Some(InstallError { version, code });
            });
            let _ = app.emit(crate::events::UPDATE_FAILED, update::installer_error(lang_of(&app), code));
        }
    });
    Ok(())
}

fn hand_over(lang: Lang, app: &AppHandle, kind: InstallKind, file: &Path, version: &str) -> Result<InstallOutcome, String> {
    let toast = update::installed_toast(lang, kind);
    let installer_failed = |e: &dyn std::fmt::Display| tr_with(lang, "Couldn't open the installer: {}", &[&e.to_string()]);
    match kind {
        InstallKind::WindowsExe => {
            start_windows_installer(lang, app, file, version)?;
            Ok(InstallOutcome { toast, quitting: true, restart_pending: false })
        }
        InstallKind::AppImage => {
            let exe = std::env::current_exe().map_err(|_| not_found(lang))?;
            let target = running_appimage(&exe.to_string_lossy()).map(PathBuf::from).ok_or_else(|| not_found(lang))?;
            place_appimage(lang, file, &target)?;
            Ok(InstallOutcome { toast, quitting: false, restart_pending: true })
        }
        InstallKind::Deb | InstallKind::Rpm => {
            crate::outer_env::open_url(&file.to_string_lossy()).map_err(|e| installer_failed(&e))?;
            Ok(InstallOutcome { toast, quitting: false, restart_pending: false })
        }
        InstallKind::Apk => {
            #[cfg(target_os = "android")]
            crate::android_bridge::install_apk(file).map_err(|e| installer_failed(&e))?;
            #[cfg(not(target_os = "android"))]
            return Err(tr(lang, "Installing an APK only works on Android."));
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
    let m = s.latest.filter(|m| update::is_newer(VERSION, &m.version)).ok_or_else(|| moth_core::i18n::tr(lang, "There's no newer version to install."))?;
    let asset = update::pick(&m, kind).cloned().ok_or_else(|| moth_core::i18n::tr(lang, "There's no installer for this device yet."))?;
    Ok((m.version, asset))
}

/// Downloads, verifies and hands over the update for this install. Package-managed installs refuse.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> IpcResult<InstallOutcome> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || install_update_blocking(app))
        .await
        .map_err(|e| tr_with(lang_of(&handle), "The update did not finish: {}", &[&e.to_string()]))?
}

fn install_update_blocking(app: AppHandle) -> IpcResult<InstallOutcome> {
    let (state, wiping) = (app.state::<AppState>(), app.state::<Wiping>());
    wiping.check()?;
    let lang = crate::repo::language(&*state.open_read().map_err(|e| e.to_string())?);
    let kind = install_kind().ok_or_else(|| tr(lang, "Managed by a package manager. Update it there."))?;
    let (version, asset) = asset_for(lang, &state.data_dir, kind)?;
    let _busy = Busy::take().ok_or_else(|| tr(lang, "Moth is already looking for updates or downloading one."))?;
    edit(&state.data_dir, &wiping, |s| s.install_error = None);
    let dir = downloads_dir(lang, &state.data_dir)?;
    wiping.check().inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&dir);
    })?;
    let file = dir.join(file_name(kind, &version));
    log::info!("update download starts version={version}");
    download_verified(lang, &asset.url, &file, &asset.sha256, asset.size.min(update::MAX_INSTALLER_BYTES), &wiping)?;
    log::info!("update download verified");
    let outcome = hand_over(lang, &app, kind, &file, &version)?;
    if outcome.restart_pending {
        edit(&state.data_dir, &wiping, |s| s.installed_version = Some(version));
    }
    Ok(outcome)
}

/// The changelog to show once after an update; a first launch only records the version.
#[tauri::command(async)]
pub fn get_whats_new(state: State<AppState>, wiping: State<Wiping>) -> IpcResult<Option<ReleaseNotes>> {
    let notes = edit(&state.data_dir, &wiping, |s| {
        let notes = update::whats_new(VERSION, s.last_seen_version.as_deref());
        s.last_seen_version.get_or_insert_with(|| VERSION.into());
        notes
    });
    Ok(notes.flatten())
}

/// What the start after a Windows update says: "Moth updated to …" once, or the failed install once (with Update)
/// while an installer is still there for it. The marker is cleared unless the install failed.
fn take_notice(dir: &Path, lang: Lang, can_retry: bool, wiping: &Wiping) -> Option<UpdateNotice> {
    edit(dir, wiping, |s| {
        let pending = s.pending_install.as_mut()?;
        match update::settle(VERSION, Some(pending)) {
            Settled::Failed(v) if !pending.shown && can_retry => {
                pending.shown = true;
                Some(update::failed_notice(lang, &v))
            }
            Settled::Failed(_) => None,
            Settled::Updated(v) => {
                s.pending_install = None;
                Some(update::updated_notice(lang, &v))
            }
            Settled::Nothing => {
                s.pending_install = None;
                None
            }
        }
    })
    .flatten()
}

#[tauri::command(async)]
pub fn take_update_notice(state: State<AppState>, wiping: State<Wiping>) -> IpcResult<Option<UpdateNotice>> {
    let lang = crate::repo::language(&*state.open_read().map_err(|e| e.to_string())?);
    let can_retry = install_kind().is_some_and(|k| asset_for(lang, &state.data_dir, k).is_ok());
    Ok(take_notice(&state.data_dir, lang, can_retry, &wiping))
}

/// Later on the update item: it returns with the next daily check, at most once a day. On a failed install it also
/// drops the marker, so that item is gone for good.
#[tauri::command(async)]
pub fn defer_update(state: State<AppState>, wiping: State<Wiping>) -> IpcResult<()> {
    edit(&state.data_dir, &wiping, |s| {
        s.later_at = Some(now_secs());
        s.pending_install = None;
    });
    Ok(())
}

#[tauri::command(async)]
pub fn dismiss_whats_new(state: State<AppState>, wiping: State<Wiping>) -> IpcResult<()> {
    edit(&state.data_dir, &wiping, |s| s.last_seen_version = Some(VERSION.into()));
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
        assert!(place_part(Lang::English, &part, &dest, &wiping).is_err());
        assert!(!dest.exists());
        wiping.end();
        place_part(Lang::English, &part, &dest, &wiping).unwrap();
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
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn manifest_json(version: &str, hash: &str) -> String {
        format!(
            r#"{{"version":"{version}","notes":{{"version":"{version}","date":"2026-11-01","summary":"Fixes.","changes":["One thing."]}},"assets":[{{"kind":"app_image","url":"https://updates.getmoth.app/x","sha256":"{hash}","size":10}}]}}"#
        )
    }

    /// A throwaway signing seed made in the test: never a release key.
    fn test_seed() -> [u8; 32] {
        Sha256::digest(b"throwaway update key for the updates.rs tests").into()
    }

    fn test_key() -> [u8; 32] {
        moth_core::licence::public_key(&test_seed())
    }

    fn key() -> Option<&'static [u8; 32]> {
        static K: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
        Some(K.get_or_init(test_key))
    }

    /// Serves `body` and, at the same address plus `.sig`, its signature by the test key.
    fn signed(body: String) -> crate::stub_http::Stub {
        let sig = update::sign_manifest(body.as_bytes(), &test_seed());
        serve_raw(move |target| if target.ends_with(update::SIG_SUFFIX) { Answer::json(&sig) } else { Answer::json(&body) })
    }

    /// The manifest address on a stub, shaped like the real one (the signature is that address plus `.sig`).
    fn at(stub: &crate::stub_http::Stub) -> String {
        format!("{}/v1/manifest.json", stub.base)
    }

    #[test]
    fn a_manifest_is_read_from_the_server_and_a_page_that_is_not_one_is_refused() {
        let stub = signed(manifest_json("0.2.0", &sha(b"x")));
        assert_eq!(fetch_manifest_from(&format!("{}/v1/manifest.json", stub.base), key()).unwrap().version, "0.2.0");
        assert!(stub.requests().iter().any(|r| r.ends_with("/v1/manifest.json.sig")), "{:?}", stub.requests());
        let portal = signed("<html>sign in to the wifi</html>".into());
        assert_eq!(fetch_manifest_from(&at(&portal), key()).unwrap_err(), update::UNREADABLE, "the parse detail goes to the log, the row gets one sentence");
        let down = serve_raw(|_| Answer::status(503));
        let why = fetch_manifest_from(&at(&down), key()).unwrap_err();
        assert!(why.contains("503") && !why.contains("127.0.0.1"), "{why}");
    }

    #[test]
    fn a_manifest_without_a_valid_signature_is_refused_and_with_no_key_nothing_is_asked() {
        let body = manifest_json("0.2.0", &sha(b"x"));
        let unsigned_body = body.clone();
        let unsigned = serve_raw(move |target| if target.ends_with(".sig") { Answer::status(404) } else { Answer::json(&unsigned_body) });
        assert_eq!(fetch_manifest_from(&at(&unsigned), key()).unwrap_err(), update::BAD_SIG);
        let other_seed: [u8; 32] = Sha256::digest(b"another throwaway key").into();
        let wrong_sig = update::sign_manifest(body.as_bytes(), &other_seed);
        let wrong_body = body.clone();
        let wrong = serve_raw(move |target| if target.ends_with(".sig") { Answer::json(&wrong_sig) } else { Answer::json(&wrong_body) });
        assert_eq!(fetch_manifest_from(&at(&wrong), key()).unwrap_err(), update::BAD_SIG);
        let sig_for_other = update::sign_manifest(manifest_json("0.3.0", &sha(b"x")).as_bytes(), &test_seed());
        let swapped_body = body.clone();
        let swapped = serve_raw(move |target| if target.ends_with(".sig") { Answer::json(&sig_for_other) } else { Answer::json(&swapped_body) });
        assert_eq!(fetch_manifest_from(&at(&swapped), key()).unwrap_err(), update::BAD_SIG, "a real signature of another manifest");
        let good = signed(body);
        assert_eq!(fetch_manifest_from(&at(&good), None).unwrap_err(), update::NO_KEY);
        assert!(good.requests().is_empty(), "the placeholder key fails before any request");
        let why = fetch_manifest_from(&at(&unsigned), key()).unwrap_err();
        assert!(!why.contains("127.0.0.1") && !why.contains("http"), "{why}");
    }

    #[test]
    fn the_placeholder_key_makes_every_check_fail_closed() {
        if update::update_key().is_none() {
            let d = dir("placeholder");
            let good = signed(manifest_json("99.0.0", &sha(b"x")));
            let both = fetch_sources(&d, &Wiping::default(), &at(&good), &at(&good), update::update_key().as_ref()).unwrap_err();
            assert_eq!((both.as_str(), good.requests().len()), (update::NO_KEY, 0));
            std::fs::remove_dir_all(d).ok();
        }
    }

    #[test]
    fn a_failing_primary_falls_back_and_the_fallback_gets_the_same_checks() {
        let d = dir("sources");
        let wiping = Wiping::default();
        let down = serve_raw(|_| Answer::status(503));
        let good = signed(manifest_json("0.2.0", &sha(b"x")));
        assert_eq!(fetch_sources(&d, &wiping, &at(&down), &at(&good), key()).unwrap().0.version, "0.2.0");
        let portal = signed("<html>wifi</html>".into());
        assert_eq!(fetch_sources(&d, &wiping, &at(&good), &at(&portal), key()).unwrap().1, Source::Primary);
        let bad_hash = signed(manifest_json("0.2.0", "nothex"));
        let (m, from) = fetch_sources(&d, &wiping, &at(&down), &at(&bad_hash), key()).unwrap();
        assert!(m.assets.is_empty() && from == Source::Fallback, "the fallback drops an installer without a sha256 the way the primary does, so nothing installs from it");
        let both = fetch_sources(&d, &wiping, &at(&down), &at(&portal), key()).unwrap_err();
        assert!(both.contains("503"), "{both}");
        let unsigned_body = manifest_json("0.2.0", &sha(b"x"));
        let unsigned = serve_raw(move |target| if target.ends_with(".sig") { Answer::status(404) } else { Answer::json(&unsigned_body) });
        assert_eq!(fetch_sources(&d, &wiping, &at(&unsigned), &at(&good), key()).unwrap().1, Source::Fallback, "an unsigned primary counts as failed");
        assert_eq!(fetch_sources(&d, &wiping, &at(&down), &at(&unsigned), key()).unwrap_err(), answered(503), "an unsigned fallback is refused too");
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
        let old = signed(manifest_json("0.2.0", &sha(b"x")));
        let wiping = Wiping::default();
        assert!(check_with(&d, &wiping, 10_000, 3_600, || fetch_sources(&d, &wiping, &at(&down), &at(&old), key())));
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
        let snap = signed(manifest_json("0.3.0", &sha(b"x")));
        assert!(check_with(&d, &wiping, 10_000, 3_600, || fetch_sources(&d, &wiping, &at(&down), &at(&snap), key())));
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
        let snap = signed(manifest_json("0.2.0", &sha(b"x")));
        assert!(check_with(&d, &wiping, 10_000, 3_600, || fetch_sources(&d, &wiping, &at(&down), &at(&snap), key())));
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
        let good = signed(manifest_json("0.2.0", &sha(b"x")));
        assert!(fetch_sources(&d, &wiping, &at(&down), &at(&good), key()).is_err());
        assert!(good.requests().is_empty());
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
    fn a_failed_check_stores_the_english_key_and_the_row_reads_it_in_the_users_language() {
        let _g = serial();
        let d = dir("check-lang");
        assert!(check_with(&d, &Wiping::default(), 1_000, 3_600, || Err(unreachable())));
        let row = |lang: Lang| update::view(lang, &UpdateIn { current: VERSION.into(), failed: load(&d).failed, ..Default::default() }).sub;
        assert_eq!(load(&d).failed.as_deref(), Some(update::UNREACHABLE), "the state keeps English");
        assert_eq!(row(Lang::Arabic), tr(Lang::Arabic, update::UNREACHABLE));
        assert_ne!(row(Lang::Arabic), update::UNREACHABLE);
        std::fs::write(d.join(STATE_FILE), r#"{"last_checked":1000,"latest":null,"failed":"The update server answered 503.","last_seen_version":null}"#).unwrap();
        assert_eq!(row(Lang::Arabic), tr_with(Lang::Arabic, update::ANSWERED, &["503"]), "a failure an older build stored still translates");
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_failed_check_is_retried_after_half_an_hour_not_a_whole_gap() {
        let _g = serial();
        let d = dir("retry");
        assert!(check_with(&d, &Wiping::default(), 1_000, 86_400, || Err("no connection".into())));
        assert!(!check_with(&d, &Wiping::default(), 1_000 + RETRY_AFTER_FAILURE_SECS - 1, 86_400, || panic!("too soon")));
        let m: Manifest = serde_json::from_str(&manifest_json("0.2.0", &sha(b"x"))).unwrap();
        assert!(check_with(&d, &Wiping::default(), 1_000 + RETRY_AFTER_FAILURE_SECS, 86_400, move || Ok((m, Source::Primary))));
        assert!(!check_with(&d, &Wiping::default(), 2_000 + RETRY_AFTER_FAILURE_SECS, 86_400, || panic!("a good check waits the whole gap")));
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

    #[cfg(unix)]
    #[test]
    fn an_installer_that_stops_with_an_error_inside_the_grace_is_caught_and_a_running_or_clean_one_is_not() {
        let run = |script: &str| {
            let mut child = std::process::Command::new("sh").args(["-c", script]).spawn().unwrap();
            let code = early_failure(|| child.try_wait(), Duration::from_millis(600));
            let _ = child.kill();
            let _ = child.wait();
            code
        };
        assert_eq!(run("exit 3"), Some(3), "a cancelled or refused install");
        assert_eq!(run("exit 0"), None, "finished cleanly");
        let started = std::time::Instant::now();
        assert_eq!(run("sleep 5"), None, "still installing: Moth closes");
        assert!(started.elapsed() < Duration::from_secs(3), "waits only the grace period");
    }

    #[test]
    fn the_start_after_a_windows_update_says_updated_once_or_failed_once_and_later_drops_the_marker() {
        let wiping = Wiping::default();
        let d = dir("notice");
        let pending = |from: &str, to: &str| State_ { pending_install: Some(PendingInstall { from: from.into(), to: to.into(), shown: false }), ..State_::default() };
        assert_eq!(take_notice(&d, Lang::English, true, &wiping), None, "no marker, nothing");

        save(&d, &pending("0.0.1", VERSION));
        assert_eq!(take_notice(&d, Lang::English, true, &wiping).map(|n| n.text), Some(format!("Moth updated to {VERSION}.")));
        assert_eq!(load(&d).pending_install, None, "cleared after it showed");

        save(&d, &pending(VERSION, "99.0.0"));
        assert_eq!(take_notice(&d, Lang::English, false, &wiping), None, "no installer to retry with: no toast yet");
        let failed = take_notice(&d, Lang::English, true, &wiping).unwrap();
        assert_eq!((failed.text.as_str(), failed.retry), ("Moth 99.0.0 didn't install. Press Update to try again.", true));
        assert_eq!(take_notice(&d, Lang::English, true, &wiping), None, "the toast shows once");
        assert!(load(&d).pending_install.is_some_and(|p| p.shown), "the Notifications entry stays");

        save(&d, &pending("0.0.1", "99.0.0"));
        assert_eq!(take_notice(&d, Lang::English, true, &wiping), None);
        assert_eq!(load(&d).pending_install, None, "a marker this version has nothing to say about is dropped");

        wiping.begin();
        save(&d, &pending("0.0.1", VERSION));
        assert_eq!(take_notice(&d, Lang::English, true, &wiping), None, "nothing while the data is being deleted");
        wiping.end();
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn an_old_state_file_reads_without_the_marker_or_the_error() {
        let d = dir("old-state");
        std::fs::write(d.join(STATE_FILE), r#"{"last_checked":1000,"latest":null,"failed":null,"last_seen_version":"0.1.0"}"#).unwrap();
        let s = load(&d);
        assert_eq!((s.last_checked, s.pending_install, s.install_error), (Some(1000), None, None));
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
        download_verified(Lang::English, &stub.base, &dest, &sha(&body), 1000, &wiping).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), body);
        let bad = d.join("bad.AppImage");
        let why = download_verified(Lang::English, &stub.base, &bad, &sha(b"something else"), 1000, &wiping).unwrap_err();
        assert!(why.contains("was damaged") && !bad.exists() && !bad.with_extension("part").exists(), "{why}");
        let arabic = download_verified(Lang::Arabic, &stub.base, &bad, &sha(b"something else"), 1000, &wiping).unwrap_err();
        assert_eq!(arabic, tr(Lang::Arabic, "The download was damaged, so Moth deleted it and installed nothing. Try again."));
        assert_ne!(arabic, why, "install errors are in the user's language");
        let big = d.join("big.AppImage");
        assert!(download_verified(Lang::English, &stub.base, &big, &sha(&body), 4, &wiping).unwrap_err().contains("larger"));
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
        place_appimage(Lang::English, &new, &current).unwrap();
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

    fn day(rfc: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(rfc).unwrap().with_timezone(&chrono::Utc)
    }

    fn counting() -> State_ {
        State_ { count_note_seen: true, ..State_::default() }
    }

    fn counted_tick(d: &Path, state: &State_, auto: bool, e: &Endpoints, at: chrono::DateTime<chrono::Utc>) -> bool {
        let plan = count_plan(state, "deb", 1, at);
        tick(d, &Wiping::default(), auto, plan, at.timestamp(), e, key())
    }

    #[test]
    fn the_count_rides_on_the_manifest_request_and_never_on_the_signature_request() {
        let _g = serial();
        COUNT_TRIED_DAY.store(0, Ordering::SeqCst);
        let d = dir("count-manifest");
        let good = signed(manifest_json("0.2.0", &sha(b"x")));
        let e = Endpoints { manifest: &at(&good), fallback: &at(&good), count: "http://127.0.0.1:1/v1/count" };
        save(&d, &counting());
        assert!(counted_tick(&d, &counting(), true, &e, day("2026-12-16T09:00:00Z")));
        assert_eq!(good.requests(), ["/v1/manifest.json?p=deb&d=1&w=1&m=1&n=1&g=1", "/v1/manifest.json.sig"]);
        assert_eq!(load(&d).count.last_day.as_deref(), Some("2026-12-16"));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn with_no_check_due_or_updates_off_the_count_goes_alone_and_a_failure_is_dropped() {
        let _g = serial();
        COUNT_TRIED_DAY.store(0, Ordering::SeqCst);
        let d = dir("count-alone");
        let at_nine = day("2026-12-16T09:00:00Z");
        save(&d, &State_ { last_checked: Some(at_nine.timestamp() - 60), ..counting() });
        let counter = serve_raw(|_| Answer::status(204));
        let e = Endpoints { manifest: "http://127.0.0.1:1/v1/manifest.json", fallback: "http://127.0.0.1:1/x", count: &format!("{}/v1/count", counter.base) };
        assert!(!counted_tick(&d, &load(&d), true, &e, at_nine), "no check was due");
        assert_eq!(counter.requests(), ["/v1/count?p=deb&d=1&w=1&m=1&n=1&g=1"]);
        assert!(load(&d).count.sent_ever);

        COUNT_TRIED_DAY.store(0, Ordering::SeqCst);
        let switched_off = dir("count-alone-off");
        let broken = serve_raw(|_| Answer::status(503));
        let e = Endpoints { manifest: "http://127.0.0.1:1/v1/manifest.json", fallback: "http://127.0.0.1:1/x", count: &format!("{}/v1/count", broken.base) };
        assert!(!counted_tick(&switched_off, &counting(), false, &e, at_nine), "updates are off");
        assert_eq!(load(&switched_off).count, CountStored::default(), "a failed count keeps nothing");
        assert!(count_plan(&counting(), "deb", 1, at_nine).is_none(), "and is not tried again the same UTC day");
        assert!(count_plan(&counting(), "deb", 1, day("2026-12-17T00:00:00Z")).is_some());
        assert_eq!(broken.requests().len(), 1);
        std::fs::remove_dir_all(d).ok();
        std::fs::remove_dir_all(switched_off).ok();
    }

    #[test]
    fn a_day_the_github_fallback_served_is_not_counted_and_the_fallback_never_carries_flags() {
        let _g = serial();
        COUNT_TRIED_DAY.store(0, Ordering::SeqCst);
        let d = dir("count-fallback");
        let down = serve_raw(|_| Answer::status(503));
        let github = signed(manifest_json("0.2.0", &sha(b"x")));
        let e = Endpoints { manifest: &at(&down), fallback: &at(&github), count: "http://127.0.0.1:1/v1/count" };
        assert!(counted_tick(&d, &counting(), true, &e, day("2026-12-16T09:00:00Z")));
        assert!(down.requests()[0].contains("?p=deb&d=1"));
        assert!(github.requests().iter().all(|r| !r.contains('?')), "{:?}", github.requests());
        assert_eq!(load(&d).count, CountStored::default());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn nothing_is_counted_with_the_switch_off_or_before_the_note_was_seen() {
        let _g = serial();
        COUNT_TRIED_DAY.store(0, Ordering::SeqCst);
        let at_nine = day("2026-12-16T09:00:00Z");
        assert!(count_plan(&State_ { count_off: true, ..counting() }, "deb", 1, at_nine).is_none());
        assert!(count_plan(&State_::default(), "deb", 1, at_nine).is_none());
        let d = dir("count-none");
        let good = signed(manifest_json("0.2.0", &sha(b"x")));
        let e = Endpoints { manifest: &at(&good), fallback: &at(&good), count: &format!("{}/v1/count", good.base) };
        assert!(counted_tick(&d, &State_::default(), true, &e, at_nine));
        assert_eq!(good.requests(), ["/v1/manifest.json", "/v1/manifest.json.sig"], "the plain check, no flags");
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn the_request_line_is_the_one_the_next_count_sends() {
        let at_nine = day("2026-12-16T09:00:00Z");
        let fresh = request_line(&State_::default(), true, "appimage", 1, at_nine).unwrap();
        assert_eq!(fresh, "https://updates.getmoth.app/v1/manifest.json?p=appimage&d=1&w=1&m=1&n=1&g=1");
        let counted_today = State_ { count: update::count_flags(at_nine, &CountStored::default(), 1).unwrap().1, last_checked: Some(at_nine.timestamp()), ..State_::default() };
        assert_eq!(request_line(&counted_today, true, "appimage", 1, at_nine).unwrap(), "https://updates.getmoth.app/v1/manifest.json?p=appimage&d=1&w=0&m=0&n=0&g=0", "tomorrow's");
        assert_eq!(request_line(&counted_today, false, "appimage", 3, at_nine).unwrap(), "https://updates.getmoth.app/v1/count?p=appimage&d=1&w=0&m=0&n=0&g=0");
        assert_eq!(request_line(&State_ { count_off: true, ..State_::default() }, true, "appimage", 1, at_nine), None, "switched off: nothing is sent");
    }

    #[test]
    fn changes_to_the_state_from_two_threads_do_not_overwrite_each_other() {
        let d = dir("edit-race");
        let wiping = Wiping::default();
        std::thread::scope(|scope| {
            scope.spawn(|| (0..100).for_each(|_| { edit(&d, &wiping, |s| s.later_at = Some(s.later_at.unwrap_or(0) + 1)); }));
            scope.spawn(|| (0..100).for_each(|_| { edit(&d, &wiping, |s| s.last_checked = Some(s.last_checked.unwrap_or(0) + 1)); }));
        });
        let s = load(&d);
        assert_eq!((s.later_at, s.last_checked), (Some(100), Some(100)));
        std::fs::remove_dir_all(d).ok();
    }
}
