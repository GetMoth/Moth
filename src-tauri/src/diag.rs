use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};

use moth_core::diag_log::{self as dl, LineContext, TestingView};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::AppState;

const FILE: &str = "diagnostics.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    developer: bool,
    #[serde(default)]
    label: Option<String>,
}

static RUN: OnceLock<String> = OnceLock::new();
static DEVICE: RwLock<Option<String>> = RwLock::new(None);
static SAVED: RwLock<Saved> = RwLock::new(Saved { developer: false, label: None });
static DEBUG: AtomicBool = AtomicBool::new(false);
static OPS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    #[allow(clippy::missing_const_for_thread_local)]
    static OP: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn read_saved(dir: &Path) -> Saved {
    std::fs::read_to_string(dir.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_saved(dir: &Path, saved: &Saved) {
    if let Ok(text) = serde_json::to_string(saved) {
        let _ = std::fs::write(dir.join(FILE), text);
    }
}

fn publish(saved: Saved) {
    DEBUG.store(saved.developer || saved.label.is_some(), Ordering::Relaxed);
    *SAVED.write().unwrap_or_else(|e| e.into_inner()) = saved;
}

/// Mints this launch's run id and reads the saved developer switch and test label.
pub fn init(logs_dir: &Path) {
    let now_ms = chrono::Utc::now().timestamp_millis().unsigned_abs();
    let _ = RUN.set(dl::run_id(now_ms, std::process::id()));
    publish(read_saved(logs_dir));
}

/// What `app_log` stamps on a line made by this thread right now.
pub fn context() -> LineContext {
    let saved = SAVED.read().unwrap_or_else(|e| e.into_inner());
    LineContext {
        dev: DEVICE.read().unwrap_or_else(|e| e.into_inner()).clone(),
        run: RUN.get().cloned().unwrap_or_else(|| "none".into()),
        op: OP.with(|op| op.borrow().clone()),
        test: saved.label.clone(),
    }
}

/// Remembers this install's device id (short form) for the line prefix.
pub fn note_device(id: &str) {
    let short = dl::short_id(id);
    if DEVICE.read().unwrap_or_else(|e| e.into_inner()).as_deref() != Some(short.as_str()) {
        *DEVICE.write().unwrap_or_else(|e| e.into_inner()) = Some(short);
    }
}

/// This install's device id in the short form the log prefix uses, once it is known.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn device_short() -> Option<String> {
    DEVICE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// True while per-item `debug` lines are wanted: the developer switch is on or a test label is set.
pub fn debug_on() -> bool {
    DEBUG.load(Ordering::Relaxed)
}

/// The operation a thread's lines belong to until the guard is dropped.
pub struct Op {
    previous: Option<String>,
    id: String,
}

impl Op {
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl Drop for Op {
    fn drop(&mut self) {
        OP.with(|op| *op.borrow_mut() = self.previous.take());
    }
}

pub fn op(kind: &str) -> Op {
    let id = dl::op_id(kind, OPS.fetch_add(1, Ordering::Relaxed) + 1);
    let previous = OP.with(|op| op.borrow_mut().replace(id.clone()));
    Op { previous, id }
}

pub fn testing_view(lang: moth_core::i18n::Lang) -> TestingView {
    let saved = SAVED.read().unwrap_or_else(|e| e.into_inner()).clone();
    dl::testing_view(lang, saved.developer, saved.label.as_deref())
}

fn change(logs_dir: &Path, lang: moth_core::i18n::Lang, edit: impl FnOnce(&mut Saved)) -> TestingView {
    let mut saved = SAVED.read().unwrap_or_else(|e| e.into_inner()).clone();
    edit(&mut saved);
    write_saved(logs_dir, &saved);
    publish(saved);
    testing_view(lang)
}

fn logs_dir(state: &AppState) -> PathBuf {
    crate::problems::logs_dir_for(&state.repo_root)
}

pub fn set_developer(logs_dir: &Path, lang: moth_core::i18n::Lang, on: bool) -> TestingView {
    let view = change(logs_dir, lang, |s| {
        s.developer = on;
        if !on {
            s.label = None;
        }
    });
    log::info!("testing tools {}", if on { "on" } else { "off" });
    view
}

pub fn set_label(logs_dir: &Path, lang: moth_core::i18n::Lang, raw: &str) -> TestingView {
    let label = dl::clean_label(raw);
    let view = change(logs_dir, lang, |s| s.label = label.clone());
    match label {
        Some(l) => log::info!("test label set label={}", dl::value(&l)),
        None => log::info!("test label cleared"),
    }
    view
}

pub fn mark(note: &str) {
    log::info!("{}", dl::mark_message(note));
}

fn locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_else(|| "unknown".into())
}

/// The first lines of a launch: what runs where, then the database's version before and after opening it.
pub fn startup(webview: Option<String>, repo_root: &Path, data_dir: &Path) {
    let build = option_env!("MOTH_BUILD_COMMIT").unwrap_or("none");
    let os = sysinfo::System::long_os_version().unwrap_or_else(|_| std::env::consts::OS.into());
    let offset_min = chrono::Local::now().offset().local_minus_utc() / 60;
    let data_kind = if data_dir == repo_root { "repo" } else { "app_data" };
    log::info!(
        "start {}",
        dl::fields(&[
            ("version", env!("CARGO_PKG_VERSION")),
            ("commit", build),
            ("os", &os),
            ("platform", std::env::consts::OS),
            ("arch", std::env::consts::ARCH),
            ("webview", webview.as_deref().unwrap_or("unknown")),
            ("locale", &locale()),
            ("tz_offset_min", &offset_min.to_string()),
            ("data_dir", data_kind),
        ])
    );
    crate::android_log::fold_pending(&repo_root.join("logs"));
    let path = data_dir.join("moth.sqlite3");
    let before = rusqlite::Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok().and_then(|c| crate::schema::stored_version(&c).ok());
    match crate::db::open(&path) {
        Ok(conn) => {
            let _ = crate::session_events::device_id(&conn);
            log::info!("start schema before={} after={} current={} needs_repair={}", before.map_or_else(|| "none".to_string(), |v| v.to_string()), crate::schema::stored_version(&conn).unwrap_or(-1), crate::schema::VERSION, crate::needs_repair::is_set(&conn));
        }
        Err(e) => log::warn!("start database did not open reason={}", dl::value(&format!("{e:#}"))),
    }
}

#[tauri::command(async)]
pub fn get_testing_view(state: State<AppState>) -> TestingView {
    testing_view(crate::change_cover::lang_of(&state))
}

#[tauri::command(async)]
pub fn set_developer_tools(state: State<AppState>, on: bool) -> TestingView {
    set_developer(&logs_dir(&state), crate::change_cover::lang_of(&state), on)
}

#[tauri::command(async)]
pub fn set_test_label(state: State<AppState>, label: String) -> TestingView {
    set_label(&logs_dir(&state), crate::change_cover::lang_of(&state), &label)
}

#[tauri::command(async)]
pub fn mark_test(note: String) {
    mark(&note);
}

#[cfg(test)]
pub(crate) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moth-diag-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_operation_id_marks_this_threads_lines_until_it_ends_and_nests() {
        assert_eq!(context().op, None);
        let outer = op("sync");
        assert_eq!(context().op.as_deref(), Some(outer.id()));
        {
            let inner = op("fetch");
            assert_eq!(context().op.as_deref(), Some(inner.id()));
            assert_ne!(inner.id(), outer.id());
        }
        assert_eq!(context().op.as_deref(), Some(outer.id()));
        drop(outer);
        assert_eq!(context().op, None);
        std::thread::spawn(|| assert_eq!(context().op, None)).join().unwrap();
    }

    #[test]
    fn the_label_stays_on_every_line_until_cleared_and_survives_a_restart() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = scratch("label");
        init(&dir);
        assert_eq!(context().test, None);
        assert!(!debug_on());
        let view = set_label(&dir, moth_core::i18n::Lang::English, "  W5 ");
        assert_eq!(view.label.as_deref(), Some("W5"));
        assert_eq!(context().test.as_deref(), Some("W5"));
        assert!(debug_on());
        *SAVED.write().unwrap() = Saved::default();
        init(&dir);
        assert_eq!(context().test.as_deref(), Some("W5"));
        assert_eq!(set_label(&dir, moth_core::i18n::Lang::English, "").label, None);
        assert_eq!(context().test, None);
        assert!(!debug_on());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn turning_testing_tools_off_clears_the_label_and_the_debug_lines() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = scratch("switch");
        init(&dir);
        assert!(set_developer(&dir, moth_core::i18n::Lang::English, true).developer && debug_on());
        set_label(&dir, moth_core::i18n::Lang::English, "S2");
        let view = set_developer(&dir, moth_core::i18n::Lang::English, false);
        assert!(!view.developer && view.label.is_none() && !debug_on());
        assert_eq!(read_saved(&dir), Saved::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_device_shows_as_its_short_id() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        note_device("0123456789abcdef-device");
        let dev = context().dev.unwrap();
        assert_eq!(dev.len(), 8);
    }
}

#[cfg(test)]
mod leak_tests {
    use super::*;
    use std::io::Write;
    use std::sync::Mutex;

    static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

    struct ToFile;

    impl log::Log for ToFile {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }

        fn log(&self, record: &log::Record) {
            let Some(path) = FILE.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
            let now = dl::timestamp(chrono::Utc::now().timestamp_millis());
            let line = crate::app_log::format_line(&now, record.level().as_str(), record.target(), &context(), &record.args().to_string(), std::env::var("HOME").ok().as_deref());
            if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(file, "{line}");
            }
        }

        fn flush(&self) {}
    }

    #[test]
    fn a_sync_pass_a_connector_fetch_and_a_phone_import_leave_no_secret_in_the_log_file() {
        use moth_core::events::chunk::SyncKey;
        use moth_core::phone_usage::{UsageEvent, UsageKind};

        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("moth-leak-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shared")).unwrap();
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        let log_file = dir.join("logs").join("moth.log");
        *FILE.lock().unwrap() = Some(log_file.clone());
        let _ = log::set_logger(&ToFile);
        log::set_max_level(log::LevelFilter::Debug);
        init(&dir);
        set_developer(&dir, moth_core::i18n::Lang::English, true);
        set_label(&dir, moth_core::i18n::Lang::English, "LEAK1");

        let key = SyncKey::from_bytes([7; 32]);
        let mut markers: Vec<String> = crate::secrets::KEPT_IN_KEYCHAIN.iter().map(|n| format!("leak-marker-{n}")).collect();
        for name in crate::secrets::KEPT_IN_KEYCHAIN {
            let value = if name == "sync_key" { key.to_code() } else { format!("leak-marker-{name}") };
            crate::secrets::save(&dir.join(name), value.as_bytes()).unwrap();
            assert!(crate::secrets::load(&dir.join(name)).unwrap().is_some());
            if name == "sync_key" {
                markers.push(value);
            }
        }
        let steam_key = "leak-marker-steam-web-api-key";
        let itch_key = "leak-marker-itch-api-key";
        markers.extend([steam_key.to_string(), itch_key.to_string()]);

        let a = crate::db::open(Path::new(":memory:")).unwrap();
        let b = crate::db::open(Path::new(":memory:")).unwrap();
        crate::repo::append_session(&a, &crate::repo::NewSession { appid: "730", start: "2026-10-01T20:00:00+02:00", end: "2026-10-01T21:00:00+02:00", minutes: 60.0, source: Some("manual"), edited: false, kind: crate::repo::KIND_MANUAL, device: Some("PC") }).unwrap();
        let shared = dir.join("shared");
        crate::device_sync::sync_folder(&a, &shared, &key).unwrap();
        crate::device_sync::sync_folder(&b, &shared, &key).unwrap();
        let tampered = crate::device_sync::sync_folder(&b, &shared, &SyncKey::from_bytes([8; 32]));
        assert!(tampered.is_ok() || tampered.is_err());

        let stub = crate::stub_http::serve(|t| if t.starts_with("/fail") { (500, "{}".to_string()) } else { (200, r#"{"response":{"games":[{"appid":10,"name":"A","playtime_forever":5}]}}"#.to_string()) });
        crate::fetch::fetch_owned_games_from(&format!("{}/owned", stub.base), steam_key, "76561198000000000").unwrap();
        let _ = crate::fetch::fetch_owned_games_from(&format!("{}/fail", stub.base), steam_key, "76561198000000000");
        let client = crate::key_http::client(std::time::Duration::from_secs(5)).unwrap();
        let _ = crate::key_http::get_json(&client, moth_core::stores::Store::Itch, &format!("{}/profile", stub.base), itch_key);

        struct Fake;
        impl crate::phone_usage::UsageProvider for Fake {
            fn events(&self, _: i64, _: i64) -> anyhow::Result<Vec<UsageEvent>> {
                Ok(vec![UsageEvent { package: "game.a".into(), at_ms: 1_000_000, kind: UsageKind::Resumed }, UsageEvent { package: "game.a".into(), at_ms: 1_600_000, kind: UsageKind::Paused }])
            }
        }
        a.execute("INSERT INTO local_games (appid, name) VALUES ('local:a', 'A')", []).unwrap();
        crate::phone_usage::map_package(&a, "game.a", "local:a").unwrap();
        let make = |_: Vec<String>| -> Box<dyn crate::phone_usage::UsageProvider> { Box::new(Fake) };
        crate::phone_usage::run_import(&a, &make, 2_000_000, &0).unwrap();

        let github_token = "leak-marker-github-token";
        markers.push(github_token.to_string());
        let github = crate::stub_http::serve(move |t| match t {
            "/login/oauth/access_token" => (200, format!(r#"{{"access_token":"{github_token}"}}"#)),
            _ => (204, String::new()),
        });
        let device = moth_core::star_nudge::DeviceCode { device_code: "d".into(), user_code: "U".into(), verification_uri: "https://github.com/login/device".into(), expires_in: 900, interval: 1 };
        let hosts = crate::github_star::Hosts { login: github.base.clone(), api: github.base.clone() };
        assert_eq!(crate::github_star::run(&crate::github_star::client().unwrap(), &hosts, "Iv1.test", &device, || true, |_| {}), Some(moth_core::star_nudge::StarFlow::Done));

        let state = crate::commands::AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let checked = crate::reports::check_device::gather(moth_core::i18n::Lang::English, &state, &crate::wiping::Wiping::default(), false).unwrap();
        let archives = [true, false].map(|titles| crate::reports::dev_export::archive(&state, titles).unwrap());
        std::fs::write(dir.join("logs").join("android-pending.log"), format!("{}\n", moth_core::diag_log::pending_line(1_000, "INFO", "usage", "scheduled")) ).unwrap();
        let mut surfaces: Vec<(String, String)> = vec![("check result".into(), serde_json::to_string(&checked).unwrap())];
        for (n, built) in archives.iter().enumerate() {
            for (name, bytes) in moth_core::zip_store::unzip(&built.bytes).unwrap() {
                surfaces.push((format!("export {n} {name}"), String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
        let text = std::fs::read_to_string(&log_file).unwrap();
        assert!(surfaces.iter().any(|(n, _)| n.ends_with("report.json")) && surfaces.iter().any(|(n, _)| n.ends_with("moth.log")));
        for (name, body) in &surfaces {
            for marker in &markers {
                assert!(!body.contains(marker.as_str()), "{name} holds {marker}");
            }
        }
        for expected in ["pass end transport=folder", "request store=steam", "request store=itch", "usage import end", "secret write name=sync_key", "test=LEAK1"] {
            assert!(text.contains(expected), "the log should hold {expected:?}:\n{text}");
        }
        for marker in &markers {
            assert!(!text.contains(marker.as_str()), "the log file holds {marker}");
        }
        assert!(!text.contains("api_key=") && !text.contains("?key="), "a query string reached the log");

        set_developer(&dir, moth_core::i18n::Lang::English, false);
        *FILE.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
