use crate::ipc::IpcResult;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, State};

use crate::commands::AppState;

/// Adds a theme key: a pasted licence token, or a redeem code, which is first exchanged for a token at the licence service (outside the writer, since it waits on the network).
#[tauri::command]
pub async fn import_licence(app: tauri::AppHandle, token: String) -> IpcResult<String> {
    add_key(&app, token).await
}

/// The key in a text the person pasted or loaded (`licence_upkeep::token_for`), stored as `licences::import` does.
async fn add_key(app: &tauri::AppHandle, text: String) -> IpcResult<String> {
    let lang = lang_of(app)?;
    let token = tauri::async_runtime::spawn_blocking(move || crate::licences::upkeep::token_for(&text, lang, &crate::licences::net::redeem))
        .await
        .map_err(|e| crate::ipc::IpcError::from(e.to_string()))??;
    crate::writer::run(app, "import_licence", move |app| {
        let state: State<AppState> = tauri::Manager::state(app);
        let conn = state.open()?;
        let lang = crate::repo::language(&conn);
        let public = crate::licences::public_key().ok_or_else(|| moth_core::i18n::tr(lang, "Keys aren't available in this build."))?;
        crate::licences::import(&conn, &token, &public, chrono::Local::now().date_naive(), lang)
    })
    .await
}

fn lang_of(app: &tauri::AppHandle) -> IpcResult<moth_core::i18n::Lang> {
    let state: State<AppState> = tauri::Manager::state(app);
    Ok(crate::repo::language(&*state.open_read()?))
}

/// Opens the native Open dialog (the page never supplies a path) and adds the key in the chosen file, read up to
/// `licences::KEY_FILE_CAP`; `None` when the dialog was closed.
#[tauri::command]
pub async fn load_licence_file(app: tauri::AppHandle) -> IpcResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    use tauri_plugin_fs::{FsExt, OpenOptions};
    let handle = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || handle.dialog().file().blocking_pick_file()).await.map_err(|e| e.to_string())?;
    let Some(picked) = picked else { return Ok(None) };
    let (lang, read_app) = (lang_of(&app)?, app.clone());
    let text = tauri::async_runtime::spawn_blocking(move || match picked {
        tauri_plugin_dialog::FilePath::Path(path) => crate::licences::read_key_file(&path, lang),
        url => {
            let file = read_app.fs().open(url, OpenOptions::new().read(true).to_owned()).map_err(|_| moth_core::i18n::tr(lang, "Couldn't read that file."))?;
            crate::licences::read_key_from(file, lang)
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    add_key(&app, text).await.map(Some)
}

/// How long a dropped file waits for the page to say it landed on the key field.
const DROP_KEPT: Duration = Duration::from_secs(10);

/// The file last dropped on the main window, for `import_dropped_licence`. Rust takes it from the system's drop
/// event; the page only says the drop landed on the key field, never which file.
#[derive(Default)]
pub struct DroppedFiles(Mutex<Option<(PathBuf, Instant)>>);

impl DroppedFiles {
    /// Keeps the first of the dropped files.
    fn put(&self, paths: &[PathBuf], at: Instant) {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = paths.first().map(|p| (p.clone(), at));
    }

    /// The dropped file, once, while it is fresh.
    fn take(&self, now: Instant) -> Option<PathBuf> {
        let dropped = self.0.lock().unwrap_or_else(|p| p.into_inner()).take()?;
        (now.saturating_duration_since(dropped.1) <= DROP_KEPT).then_some(dropped.0)
    }
}

/// Adds the key in the file just dropped on the window (`DroppedFiles`), read up to `licences::KEY_FILE_CAP`;
/// `None` when nothing was dropped in the last few seconds.
#[tauri::command]
pub async fn import_dropped_licence(app: tauri::AppHandle) -> IpcResult<Option<String>> {
    let Some(path) = app.state::<DroppedFiles>().take(Instant::now()) else { return Ok(None) };
    let lang = lang_of(&app)?;
    let text = tauri::async_runtime::spawn_blocking(move || crate::licences::read_key_file(&path, lang)).await.map_err(|e| e.to_string())??;
    add_key(&app, text).await.map(Some)
}

/// Where files dragged over the window are, in page pixels, for the key field to light up and take a drop.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct FileDrag {
    pub kind: FileDragKind,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub enum FileDragKind {
    Over,
    Drop,
    Leave,
}

/// The main window's drag-and-drop event as the page sees it: no paths, a position in page pixels. Windows
/// reports physical pixels; WebKitGTK (Linux) already reports logical ones. A drop also keeps the file.
pub fn on_drag_drop(window: &tauri::Window, event: &tauri::DragDropEvent) {
    let scale = if cfg!(target_os = "linux") { 1.0 } else { window.scale_factor().unwrap_or(1.0) };
    let at = |kind, p: &tauri::PhysicalPosition<f64>| FileDrag { kind, x: p.x / scale, y: p.y / scale };
    let drag = match event {
        tauri::DragDropEvent::Enter { position, .. } | tauri::DragDropEvent::Over { position } => at(FileDragKind::Over, position),
        tauri::DragDropEvent::Drop { paths, position } => {
            if let Some(dropped) = window.try_state::<DroppedFiles>() {
                dropped.put(paths, Instant::now());
            }
            at(FileDragKind::Drop, position)
        }
        tauri::DragDropEvent::Leave => FileDrag { kind: FileDragKind::Leave, x: 0.0, y: 0.0 },
        _ => return,
    };
    let _ = window.emit_to(window.label(), crate::events::FILE_DRAG, drag);
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LicenceInfo {
    pub kind: String,
    pub holder: String,
    pub until: Option<String>,
    pub themes: Vec<String>,
    /// The themes this licence carries a pack key for (a member's `themes` is just `all`): the packs the page registers.
    pub packs: Vec<String>,
    /// One per entry of `packs`, same order: whether that pack is here and opens, so a missing or refused pack can be shown.
    pub pack_status: Vec<crate::licences::theme_packs::PackStatus>,
}

#[tauri::command(async)]
pub fn list_licences(state: State<AppState>) -> IpcResult<Vec<LicenceInfo>> {
    let conn = state.open()?;
    let today = chrono::Local::now().date_naive();
    let held = crate::licences::held_here(&conn);
    Ok(held
        .iter()
        .filter(|l| matches!(moth_core::licence::judge(l, today), moth_core::licence::Verdict::Valid { .. }))
        .map(|l| {
            let packs: Vec<String> = l.packs.iter().filter(|p| l.covers(&p.theme)).map(|p| p.theme.clone()).collect();
            LicenceInfo {
                kind: serde_json::to_value(l.kind).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default(),
                until: (!l.lifetime).then(|| l.expires.to_string()),
                pack_status: packs.iter().map(|t| crate::licences::theme_packs::status(&state.data_dir, &held, t, today)).collect(),
                packs,
                holder: l.holder.clone(),
                themes: l.themes.clone(),
            }
        })
        .collect())
}

/// What fetching the theme packs did, for the Theme key row: the themes now here, the ones that failed, and the sentence to show (none when nothing needed fetching).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PackDownload {
    pub added: Vec<String>,
    pub failed: Vec<String>,
    pub message: Option<String>,
}

/// After a key is added by hand: fetches every pack the held licences open that is not here yet or no longer opens (a format-1 pack included), trying a theme that failed earlier straight away.
#[tauri::command]
pub async fn download_theme_packs(app: tauri::AppHandle) -> IpcResult<PackDownload> {
    tauri::async_runtime::spawn_blocking(move || {
        let (state, wiping) = (tauri::Manager::state::<AppState>(&app), tauri::Manager::state::<crate::wiping::Wiping>(&app));
        wiping.check()?;
        let conn = state.open()?;
        let lang = crate::repo::language(&conn);
        let done = crate::licences::upkeep::run(&state.data_dir, &conn, true, &wiping);
        Ok(PackDownload { message: crate::licences::upkeep::message(lang, &done), added: done.added, failed: done.failed })
    })
    .await
    .map_err(|e| crate::ipc::IpcError::from(e.to_string()))?
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ThemePackView {
    pub css: String,
    pub spec: String,
    pub effect: Option<String>,
}

#[tauri::command]
pub async fn import_theme_pack(app: tauri::AppHandle, theme: String, pack: String) -> IpcResult<String> {
    crate::writer::run(&app, "import_theme_pack", move |app| {
        use base64::{engine::general_purpose::STANDARD, Engine};
        use crate::licences::theme_packs::ImportError;
        use moth_core::theme_pack::PackError;
        let state: State<AppState> = tauri::Manager::state(app);
        let conn = state.open()?;
        let lang = crate::repo::language(&conn);
        let bytes = STANDARD.decode(pack.trim()).map_err(|_| moth_core::i18n::tr(lang, "Not a Moth theme pack."))?;
        let held = crate::licences::held_here(&conn);
        crate::licences::theme_packs::import(&state.data_dir, &held, &theme, &bytes, chrono::Local::now().date_naive())
            .map(|()| moth_core::i18n::tr(lang, "Theme pack added."))
            .map_err(|e| match e {
                ImportError::NoKey => moth_core::i18n::tr(lang, "Add a theme key first. This pack needs one."),
                ImportError::Write => moth_core::i18n::tr(lang, "The theme pack couldn't be saved."),
                ImportError::Pack(PackError::Outdated) => moth_core::i18n::tr(lang, "This theme pack is out of date. Download it again."),
                ImportError::Pack(PackError::Newer) => moth_core::i18n::tr(lang, "Update Moth to use this theme."),
                ImportError::Pack(PackError::Unverified) => moth_core::i18n::tr(lang, "This theme file couldn't be verified."),
                ImportError::Pack(PackError::Wrong) => moth_core::i18n::tr(lang, "This pack doesn't match this theme or its key."),
                ImportError::BadTheme | ImportError::Pack(PackError::NotAPack | PackError::BadKey) => moth_core::i18n::tr(lang, "Not a Moth theme pack."),
            })
    })
    .await
}

#[tauri::command(async)]
pub fn theme_pack(state: State<AppState>, theme: String) -> IpcResult<Option<ThemePackView>> {
    let conn = state.open()?;
    let held = crate::licences::held_here(&conn);
    Ok(crate::licences::theme_packs::load(&state.data_dir, &held, &theme, chrono::Local::now().date_naive()).map(|c| ThemePackView { css: c.css, spec: c.spec.to_string(), effect: c.effect }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_file_is_taken_once_and_only_while_fresh() {
        let dropped = DroppedFiles::default();
        let at = Instant::now();
        assert_eq!(dropped.take(at), None, "nothing dropped");
        dropped.put(&[PathBuf::from("/a/key.mothlicence"), PathBuf::from("/a/other.txt")], at);
        assert_eq!(dropped.take(at + Duration::from_secs(2)), Some(PathBuf::from("/a/key.mothlicence")), "the first file");
        assert_eq!(dropped.take(at + Duration::from_secs(2)), None, "once");
        dropped.put(&[PathBuf::from("/a/key.mothlicence")], at);
        assert_eq!(dropped.take(at + DROP_KEPT + Duration::from_secs(1)), None, "a drop the page never asked for goes stale");
        dropped.put(&[], at);
        assert_eq!(dropped.take(at), None, "a drop with no file");
    }
}
