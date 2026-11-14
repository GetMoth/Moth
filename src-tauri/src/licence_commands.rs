use crate::ipc::IpcResult;
use serde::Serialize;
use tauri::State;

use crate::commands::AppState;

#[tauri::command]
pub async fn import_licence(app: tauri::AppHandle, token: String) -> IpcResult<String> {
    crate::writer::run(&app, "import_licence", move |app| {
        let state: State<AppState> = tauri::Manager::state(app);
        let conn = state.open()?;
        let lang = crate::repo::language(&conn);
        let public = crate::licences::public_key().ok_or_else(|| moth_core::i18n::tr(lang, "Keys are not available in this build."))?;
        crate::licences::import(&conn, &token, &public, chrono::Local::now().date_naive(), lang)
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct LicenceInfo {
    pub kind: String,
    pub holder: String,
    pub until: Option<String>,
    pub themes: Vec<String>,
}

#[tauri::command(async)]
pub fn list_licences(state: State<AppState>) -> IpcResult<Vec<LicenceInfo>> {
    let conn = state.open()?;
    let today = chrono::Local::now().date_naive();
    Ok(crate::licences::held_here(&conn)
        .into_iter()
        .filter(|l| matches!(moth_core::licence::judge(l, today), moth_core::licence::Verdict::Valid { .. }))
        .map(|l| LicenceInfo {
            kind: serde_json::to_value(l.kind).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default(),
            holder: l.holder,
            until: (!l.lifetime).then(|| l.expires.to_string()),
            themes: l.themes,
        })
        .collect())
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ThemePackView {
    pub css: String,
    pub spec: String,
}

#[tauri::command]
pub async fn import_theme_pack(app: tauri::AppHandle, theme: String, pack: String) -> IpcResult<String> {
    crate::writer::run(&app, "import_theme_pack", move |app| {
        use base64::{engine::general_purpose::STANDARD, Engine};
        use crate::theme_packs::ImportError;
        let state: State<AppState> = tauri::Manager::state(app);
        let conn = state.open()?;
        let lang = crate::repo::language(&conn);
        let bytes = STANDARD.decode(pack.trim()).map_err(|_| moth_core::i18n::tr(lang, "That file is not a Moth theme pack."))?;
        let held = crate::licences::held_here(&conn);
        crate::theme_packs::import(&state.data_dir, &held, &theme, &bytes, chrono::Local::now().date_naive())
            .map(|()| moth_core::i18n::tr(lang, "Theme pack added."))
            .map_err(|e| match e {
                ImportError::NoKey => moth_core::i18n::tr(lang, "Add a theme key first. This pack needs one."),
                ImportError::Write => moth_core::i18n::tr(lang, "The theme pack could not be saved."),
                _ => moth_core::i18n::tr(lang, "That file is not a Moth theme pack."),
            })
    })
    .await
}

#[tauri::command(async)]
pub fn theme_pack(state: State<AppState>, theme: String) -> IpcResult<Option<ThemePackView>> {
    let conn = state.open()?;
    let held = crate::licences::held_here(&conn);
    Ok(crate::theme_packs::load(&state.data_dir, &held, &theme, chrono::Local::now().date_naive()).map(|c| ThemePackView { css: c.css, spec: c.spec.to_string() }))
}
