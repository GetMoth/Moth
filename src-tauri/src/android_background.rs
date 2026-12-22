//! The Rust half of the phone's background job (G2, G6). Android's periodic job (`UsageWorker` in
//! `UsageOutbox.kt`) runs without Moth's window, so Tauri, its plugins and Moth's loops are not there.
//! Kotlin loads this library and calls two plain JNI functions:
//!
//! - `MothNative.backgroundPass(dataDir, keystore, widgets, unmetered)`: checks the consoles and runs
//!   sync when the phone's rule says so (`moth_core::phone_consoles`, `device_sync::phone_pass`),
//!   skipping network work (consoles, Drive, LAN) while `unmetered` is false so metered mobile data is
//!   not spent in the background, then makes the widget snapshot again when it is old or new data arrived.
//!   Secrets are opened through `keystore` (`MothKeystore.kt`, the same Android Keystore key the app
//!   uses), called back over JNI.
//! - `MothNative.playingNote(dataDir, events, readFromMs, nowMs, keystore, unmetered)`: the "Playing"
//!   line for the latest snapshot and the usage events Kotlin just read from `readFromMs`
//!   (`moth_core::phone_glance::note`), plus one "Playing <game> on <device>" line per paired device
//!   recording a game (`playing_elsewhere.rs`), for which it may ask the saved LAN peers for their hello
//!   first when `unmetered` is true; the sync key is opened through `keystore`.
//!
//! Both answer JSON text and never throw into Java: a Rust panic becomes an answer with a log line.
//! See src-tauri/README.md "Phone widget and playing line" and "Consoles from the phone".

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine};
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jlong, jstring, JNI_FALSE};
use jni::{JNIEnv, JavaVM};
use serde::{Deserialize, Serialize};

use crate::secrets::{OpenError, Sealer};

/// What `backgroundPass` answers.
#[derive(Serialize, Default)]
struct PassAnswer {
    /// `LEVEL|area|message` lines for the pending log (`android_log`).
    log: Vec<String>,
    /// The snapshot was written: Kotlin redraws the widgets.
    widget: bool,
    /// Whether the job still has work besides usage and the widget: the consoles
    /// (`unofficial_connectors::background_wanted`), the lines for other devices' games
    /// (`playing_elsewhere::job_wanted`), or device sync (`device_sync::background_wanted`).
    /// Kotlin keeps it as `consoles`. `None` when this pass could not tell.
    consoles: Option<bool>,
}

fn text(env: &mut JNIEnv, s: &JString) -> Option<String> {
    env.get_string(s).ok().map(Into::into)
}

fn answer(env: &mut JNIEnv, json: String) -> jstring {
    env.new_string(json).map(JString::into_raw).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_app_getmoth_moth_MothNative_backgroundPass<'local>(mut env: JNIEnv<'local>, _class: JClass<'local>, data_dir: JString<'local>, keystore: JObject<'local>, widgets: jboolean, unmetered: jboolean) -> jstring {
    let out = catch_unwind(AssertUnwindSafe(|| {
        let Some(dir) = text(&mut env, &data_dir) else { return PassAnswer { log: vec!["WARN|background|pass skipped reason=no_data_dir".into()], ..Default::default() } };
        let sealer = env.get_java_vm().ok().zip(env.new_global_ref(&keystore).ok()).map(|(vm, keystore)| JniSealer { vm, keystore });
        pass(Path::new(&dir), sealer, widgets != JNI_FALSE, unmetered != JNI_FALSE)
    }))
    .unwrap_or_else(|_| PassAnswer { log: vec!["WARN|background|pass failed reason=panic".into()], ..Default::default() });
    let json = serde_json::to_string(&out).unwrap_or_else(|_| "{}".into());
    answer(&mut env, json)
}

fn pass(dir: &Path, sealer: Option<JniSealer>, widgets: bool, unmetered: bool) -> PassAnswer {
    let mut out = PassAnswer::default();
    let db = dir.join("moth.sqlite3");
    if !db.is_file() {
        out.log.push("INFO|background|pass skipped reason=no_database".into());
        return out;
    }
    let Ok(mut conn) = crate::db::open(&db) else {
        out.log.push("WARN|background|pass skipped reason=database_not_opened".into());
        return out;
    };
    let now = chrono::Utc::now();
    let mut new_data = false;
    if crate::android_bridge::app_running() {
        out.log.push("INFO|consoles|background check left to the open app".into());
    } else {
        if let Some(logs_dir) = crate::paths::logs_dir_for_data(dir) {
            crate::problems::attach_logs(logs_dir);
        }
        if let Some(sealer) = sealer {
            crate::secrets::set_sealer(Box::new(sealer));
        }
        if unmetered {
            crate::updates::prime(dir);
            for (connector, outcome) in crate::unofficial_connectors::phone_pass(&mut conn, dir, now) {
                new_data |= outcome == "ok";
                out.log.push(format!("INFO|consoles|background check connector={connector} result={outcome}"));
            }
        } else if crate::unofficial_connectors::background_wanted(&conn) {
            out.log.push("INFO|consoles|background check skipped reason=metered_network".into());
        }
        let sync = crate::device_sync::phone_pass(&conn, dir, unmetered);
        new_data |= sync.changed;
        out.log.extend(sync.log);
    }
    out.consoles = Some(
        crate::unofficial_connectors::background_wanted(&conn)
            || crate::playing_elsewhere::job_wanted(&conn)
            || crate::device_sync::background_wanted(&conn, dir),
    );
    let now_ms = now.timestamp_millis();
    let today = chrono::Local::now().date_naive().to_string();
    if widgets && (new_data || moth_core::phone_glance::needs_refresh(crate::phone_glance::read(dir).as_ref(), now_ms, &today)) {
        match crate::phone_glance::write(&conn, dir, now_ms) {
            Ok(_) => out.widget = true,
            Err(e) => out.log.push(format!("WARN|widget|snapshot not written reason={}", moth_core::diag_log::value(&format!("{e:#}")))),
        }
    }
    out
}

#[derive(Deserialize)]
struct EventRow {
    package: String,
    at: i64,
    kind: String,
}

#[no_mangle]
pub extern "system" fn Java_app_getmoth_moth_MothNative_playingNote<'local>(mut env: JNIEnv<'local>, _class: JClass<'local>, data_dir: JString<'local>, events: JString<'local>, read_from_ms: jlong, now_ms: jlong, keystore: JObject<'local>, unmetered: jboolean) -> jstring {
    let dir = text(&mut env, &data_dir).map(PathBuf::from);
    let events = text(&mut env, &events).unwrap_or_default();
    let was_read = !events.is_empty();
    let unmetered = unmetered != JNI_FALSE;
    let sealer = if crate::android_bridge::app_running() { None } else { env.get_java_vm().ok().zip(env.new_global_ref(&keystore).ok()).map(|(vm, keystore)| JniSealer { vm, keystore }) };
    let json = catch_unwind(AssertUnwindSafe(|| {
        let rows: Vec<EventRow> = serde_json::from_str(&events).unwrap_or_default();
        let events = moth_core::phone_usage::to_events(rows.into_iter().map(|r| (r.package, r.at, r.kind)));
        let plan = match dir.as_deref() {
            Some(dir) if was_read => crate::phone_glance::playing_note(dir, &events, read_from_ms, now_ms),
            _ => moth_core::phone_glance::note(dir.as_deref().and_then(crate::phone_glance::read).as_ref(), &events, now_ms),
        };
        let plan = match dir.as_deref().and_then(|dir| elsewhere(dir, sealer, now_ms, unmetered)) {
            Some(other) => moth_core::playing_elsewhere::with_elsewhere(plan, other),
            None => plan,
        };
        serde_json::to_string(&plan).unwrap_or_default()
    }))
    .unwrap_or_default();
    answer(&mut env, json)
}

/// The lines for games on the paired devices; `None` (Kotlin leaves those lines alone) when there is no
/// database yet or it does not open.
fn elsewhere(dir: &Path, sealer: Option<JniSealer>, now_ms: i64, unmetered: bool) -> Option<moth_core::playing_elsewhere::ElsewherePlan> {
    let db = dir.join("moth.sqlite3");
    if !db.is_file() {
        return None;
    }
    let conn = crate::db::open(&db).ok()?;
    if let Some(sealer) = sealer {
        crate::secrets::set_sealer(Box::new(sealer));
    }
    Some(crate::playing_elsewhere::look(&conn, dir, now_ms, unmetered))
}

/// The Android Keystore through `MothKeystore.kt`, for a pass with no Tauri plugin to ask. Each call
/// attaches the current thread to Java; the methods take and give base64 text, and an answer starting
/// with `!` is the failure ("!key gone" when the key that sealed the secret no longer exists).
struct JniSealer {
    vm: JavaVM,
    keystore: GlobalRef,
}

impl JniSealer {
    fn call(&self, method: &str, arg: &str) -> Result<String, String> {
        let mut env = self.vm.attach_current_thread().map_err(|e| e.to_string())?;
        let arg = env.new_string(arg).map_err(|e| e.to_string())?;
        let back = env.call_method(self.keystore.as_obj(), method, "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&arg)]);
        let back = match back.and_then(|v| v.l()) {
            Ok(back) => back,
            Err(e) => {
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_clear();
                }
                return Err(format!("{method}: {e}"));
            }
        };
        let back = JString::from(back);
        let text: String = env.get_string(&back).map_err(|e| e.to_string())?.into();
        Ok(text)
    }
}

impl Sealer for JniSealer {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        let back = self.call("sealForRust", &STANDARD.encode(plain))?;
        if let Some(why) = back.strip_prefix('!') {
            return Err(why.to_string());
        }
        STANDARD.decode(back).map_err(|e| e.to_string())
    }

    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, OpenError> {
        let back = self.call("openForRust", &STANDARD.encode(sealed)).map_err(OpenError::Other)?;
        if let Some(why) = back.strip_prefix('!') {
            return Err(OpenError::from_message(why.to_string()));
        }
        STANDARD.decode(back).map_err(|e| OpenError::Other(e.to_string()))
    }
}
