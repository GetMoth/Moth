use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use moth_core::phone_usage::{dedupe_apps, merge_events, InstalledApp, UsageEvent};
use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::Wry;

use crate::phone_usage::{ForegroundTotal, UsageProvider};
use crate::secrets::{OpenError, Sealer};

static HANDLE: OnceLock<PluginHandle<Wry>> = OnceLock::new();

/// Set once the app (its window and Rust loops) has started in this process. The background job's
/// Rust pass (`android_background`) then leaves the consoles to the app's own routines thread.
static APP_RUNNING: AtomicBool = AtomicBool::new(false);

pub fn app_running() -> bool {
    APP_RUNNING.load(Ordering::Relaxed)
}

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("moth")
        .setup(|_app, api| {
            let handle = api.register_android_plugin("app.getmoth.moth", "MothPlugin")?;
            let _ = HANDLE.set(handle);
            crate::secrets::set_sealer(Box::new(Keystore));
            APP_RUNNING.store(true, Ordering::Relaxed);
            Ok(())
        })
        .build()
}

/// Runs a plugin command. The lines the plugin wrote while it ran come back in the answer's `log` list
/// and are written to the app log here.
fn call<A: Serialize, T: serde::de::DeserializeOwned>(command: &str, args: A) -> Result<T> {
    let answer: serde_json::Value = HANDLE.get().ok_or_else(|| anyhow!("the Android plugin is not ready"))?.run_mobile_plugin(command, args).map_err(|e| anyhow!("{command}: {e}"))?;
    if let Some(lines) = answer.get("log").and_then(|l| l.as_array()) {
        let lines: Vec<String> = lines.iter().filter_map(|l| l.as_str().map(String::from)).collect();
        crate::android_log::relay(&lines);
    }
    serde_json::from_value(answer).map_err(|e| anyhow!("{command}: {e}"))
}

#[derive(Serialize)]
struct None_ {}

#[derive(Deserialize)]
struct Granted {
    granted: bool,
}

pub fn has_usage_access() -> Result<bool> {
    Ok(call::<_, Granted>("hasUsageAccess", None_ {})?.granted)
}

pub fn open_usage_settings() -> Result<()> {
    call::<_, serde_json::Value>("openUsageSettings", None_ {}).map(|_| ())
}

pub fn launch_app(package: &str) -> Result<()> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        package_name: &'a str,
    }
    call::<_, serde_json::Value>("launchApp", Args { package_name: package }).map(|_| ())
}

pub fn share_image(cache_file: &std::path::Path) -> Result<()> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
    }
    let path = cache_file.to_str().ok_or_else(|| anyhow!("path is not text"))?;
    call::<_, serde_json::Value>("shareImage", Args { path }).map(|_| ())
}

#[derive(Deserialize)]
struct AppRow {
    package: String,
    label: String,
    #[serde(default)]
    game: bool,
}

#[derive(Deserialize)]
struct Apps {
    apps: Vec<AppRow>,
}

pub fn installed_apps() -> Result<Vec<InstalledApp>> {
    Ok(dedupe_apps(call::<_, Apps>("installedApps", None_ {})?.apps.into_iter().map(|a| InstalledApp { package: a.package, label: a.label, game: a.game }).collect()))
}

/// One installed app's launcher icon as a PNG on a dark portrait tile; `None` when the app is gone or the plugin fails.
pub fn app_icon(package: &str) -> Option<Vec<u8>> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        package_name: &'a str,
    }
    #[derive(Deserialize)]
    struct Icon {
        png: String,
    }
    let icon: Icon = call("appIcon", Args { package_name: package }).ok()?;
    STANDARD.decode(icon.png).ok()
}

/// Reads usage for the packages Moth was told about; the plugin skips every other app.
pub struct AndroidUsage {
    pub packages: Vec<String>,
}

#[derive(Deserialize)]
struct EventRow {
    package: String,
    at: i64,
    kind: String,
}

#[derive(Deserialize)]
struct Events {
    events: Vec<EventRow>,
}

#[derive(Deserialize)]
struct TotalRow {
    package: String,
    interval: String,
    ms: i64,
}

#[derive(Deserialize)]
struct Totals {
    totals: Vec<TotalRow>,
}

fn to_events(rows: Vec<EventRow>) -> Vec<UsageEvent> {
    moth_core::phone_usage::to_events(rows.into_iter().map(|e| (e.package, e.at, e.kind)))
}

/// Tells the plugin which packages the background job may keep; an empty list stops the job.
pub fn watch_packages(packages: &[String]) -> Result<()> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        packages: &'a [String],
        pending_log: Option<String>,
    }
    let pending_log = crate::problems::logs().map(|d| d.join(crate::android_log::PENDING).display().to_string());
    call::<_, serde_json::Value>("watchPackages", Args { packages, pending_log }).map(|_| ())
}

/// The widget snapshot was written: Kotlin keeps the data folder for the background job and the widget,
/// redraws the widgets when `changed`, and keeps the periodic job for the consoles when `consoles` (G6).
pub fn glance_written(data_dir: &std::path::Path, changed: bool, consoles: bool) -> Result<()> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Args<'a> {
        data_dir: &'a str,
        changed: bool,
        consoles: bool,
        pending_log: Option<String>,
    }
    let data_dir = data_dir.to_str().ok_or_else(|| anyhow!("path is not text"))?;
    let pending_log = crate::problems::logs().map(|d| d.join(crate::android_log::PENDING).display().to_string());
    call::<_, serde_json::Value>("glanceWritten", Args { data_dir, changed, consoles, pending_log }).map(|_| ())
}

/// A game was just opened from Moth: the background job looks for it in front soon, so the playing line
/// shows without waiting for the next periodic run.
pub fn check_playing_soon() -> Result<()> {
    call::<_, serde_json::Value>("checkPlayingSoon", None_ {}).map(|_| ())
}

/// Delete all: cancels the background read and removes the usage outbox and the plugin's settings.
pub fn forget_usage() -> Result<()> {
    call::<_, serde_json::Value>("forgetUsage", None_ {}).map(|_| ())
}

/// What the phone says about itself for "Check this device"; `None` when the plugin does not answer.
pub fn device_state() -> Option<moth_core::self_check::AndroidReadings> {
    call("deviceState", None_ {}).ok()
}

/// Hands a file in the app's cache folder to the share sheet.
pub fn share_file(cache_file: &std::path::Path, mime: &str) -> Result<()> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
        mime: &'a str,
    }
    let path = cache_file.to_str().ok_or_else(|| anyhow!("path is not text"))?;
    call::<_, serde_json::Value>("shareFile", Args { path, mime }).map(|_| ())
}

/// Opens a web link in the phone's browser.
pub fn open_url(url: &str) -> Result<()> {
    #[derive(Serialize)]
    struct Args<'a> {
        url: &'a str,
    }
    call::<_, serde_json::Value>("openUrl", Args { url }).map(|_| ())
}

/// Hands a downloaded APK to Android's package installer.
pub fn install_apk(file: &std::path::Path) -> Result<()> {
    #[derive(Serialize)]
    struct Args<'a> {
        path: &'a str,
    }
    let path = file.to_str().ok_or_else(|| anyhow!("path is not text"))?;
    call::<_, serde_json::Value>("installApk", Args { path }).map(|_| ())
}

fn outbox_events(since_ms: i64) -> Result<Vec<UsageEvent>> {
    #[derive(Serialize)]
    struct Args {
        since: i64,
    }
    Ok(to_events(call::<_, Events>("outboxEvents", Args { since: since_ms })?.events))
}

impl UsageProvider for AndroidUsage {
    fn events(&self, since_ms: i64, until_ms: i64) -> Result<Vec<UsageEvent>> {
        #[derive(Serialize)]
        struct Args<'a> {
            packages: &'a [String],
            since: i64,
            until: i64,
        }
        let fresh = to_events(call::<_, Events>("usageEvents", Args { packages: &self.packages, since: since_ms, until: until_ms })?.events);
        let kept = outbox_events(since_ms)?;
        Ok(merge_events([kept, fresh].concat()))
    }

    fn foreground_totals(&self) -> Result<Vec<ForegroundTotal>> {
        #[derive(Serialize)]
        struct Args<'a> {
            packages: &'a [String],
            since: i64,
            until: i64,
        }
        let until = chrono::Utc::now().timestamp_millis();
        let rows = call::<_, Totals>("usageTotals", Args { packages: &self.packages, since: 0, until })?.totals;
        Ok(rows.into_iter().map(|r| ForegroundTotal { package: r.package, interval: r.interval, ms: r.ms }).collect())
    }

    fn acknowledge(&self, before_ms: i64) {
        #[derive(Serialize)]
        struct Args {
            before: i64,
        }
        let _ = call::<_, serde_json::Value>("trimOutbox", Args { before: before_ms });
    }
}

struct Keystore;

#[derive(Serialize)]
struct Data {
    data: String,
}

#[derive(Deserialize)]
struct DataBack {
    data: String,
}

impl Sealer for Keystore {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        let back: DataBack = call("sealSecret", Data { data: STANDARD.encode(plain) }).map_err(|e| e.to_string())?;
        STANDARD.decode(back.data).map_err(|e| e.to_string())
    }

    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, OpenError> {
        let back: DataBack = call("openSecret", Data { data: STANDARD.encode(sealed) }).map_err(|e| OpenError::from_message(e.to_string()))?;
        STANDARD.decode(back.data).map_err(|e| OpenError::Other(e.to_string()))
    }
}

/// What the camera scan came back with: the text of a code, nothing when the person closed it, or `denied`.
pub struct Scanned {
    pub text: Option<String>,
    pub denied: bool,
}

pub fn scan_pairing_code() -> Result<Scanned> {
    #[derive(Deserialize)]
    struct Answer {
        text: Option<String>,
        #[serde(default)]
        denied: bool,
    }
    let answer: Answer = call("scanPairingCode", None_ {})?;
    Ok(Scanned { text: answer.text, denied: answer.denied })
}

pub fn open_camera_settings() -> Result<()> {
    call::<_, serde_json::Value>("openCameraSettings", None_ {}).map(|_| ())
}

/// True when the phone's active network is Wi-Fi or Ethernet; if Android cannot say, true, so pairing is never blocked by a guess.
pub fn on_wifi() -> Result<bool> {
    #[derive(Deserialize)]
    struct Answer {
        on: bool,
    }
    let answer: Answer = call("onWifi", None_ {})?;
    Ok(answer.on)
}

pub fn open_wifi_settings() -> Result<()> {
    call::<_, serde_json::Value>("openWifiSettings", None_ {}).map(|_| ())
}

/// Android drops multicast packets unless the app holds a lock; it is held only while a pairing screen looks or listens.
pub fn multicast_lock(on: bool) -> Result<()> {
    #[derive(Serialize)]
    struct Args {
        on: bool,
    }
    call::<_, serde_json::Value>("multicastLock", Args { on }).map(|_| ())
}
