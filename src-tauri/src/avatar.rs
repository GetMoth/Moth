//! The profile picture: one 256x256 PNG, `avatar.png` in the data folder, made from a picture the
//! person picks. The webview never names a path (Rust opens the dialog), the file is re-encoded so
//! nothing of the original survives, and `art://localhost/avatar` serves exactly this one file.
//! See src-tauri/README.md "Profile picture".

use crate::ipc::IpcResult;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use moth_core::art_image::{sniff_extension, MAX_PICKED_BYTES};
use tauri::{AppHandle, State};

use crate::commands::AppState;
use crate::settings::{self, SettingsChange};
use crate::undo::{UndoEntry, UndoStore};
use crate::wiping::Wiping;

pub const FILE: &str = "avatar.png";
pub const ROUTE: &str = "/avatar";
pub const SIZE: u32 = 256;
const MIN_SIDE: u32 = 32;
const MAX_SIDE: u32 = 8000;
const MAX_DECODE_BYTES: u64 = 320 * 1024 * 1024;
const MAX_STORED_BYTES: u64 = 2 * 1024 * 1024;

pub const NOT_A_PICTURE: &str = "That file isn't a PNG, JPEG or WebP picture.";
pub const TOO_LARGE: &str = "Picture is too large. Use one under 8 MB.";
pub const TOO_SMALL: &str = moth_core::i18n::i18n_key("That picture is too small. Pick one at least 32 pixels wide and tall.");
pub const TOO_BIG_SIDES: &str = moth_core::i18n::i18n_key("That picture is too large. Pick one under 8000 pixels wide and tall.");
pub const WEBP_UNSUPPORTED: &str = moth_core::i18n::i18n_key("WebP pictures can't be used for a profile picture yet. Pick a PNG or JPEG.");
const COULD_NOT_SAVE: &str = moth_core::i18n::i18n_key("Couldn't save the picture.");
const PICTURE_CHANGED: &str = moth_core::i18n::i18n_key("Profile picture changed.");
const PICTURE_REMOVED: &str = moth_core::i18n::i18n_key("Profile picture removed.");
const NOTHING_TO_REMOVE: &str = moth_core::i18n::i18n_key("There is no profile picture to remove.");

pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

fn refusal(e: image::ImageError) -> &'static str {
    match e {
        image::ImageError::Limits(_) => TOO_BIG_SIDES,
        _ => NOT_A_PICTURE,
    }
}

/// Checks and re-encodes a picked picture: magic bytes, size, a real decode within limits, then a
/// centred square crop at 256x256 as a fresh PNG (no metadata).
pub fn process_english(bytes: &[u8]) -> Result<Vec<u8>, String> {
    process(bytes).map_err(str::to_string)
}

pub fn process(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    let ext = sniff_extension(bytes).ok_or(NOT_A_PICTURE)?;
    if bytes.len() > MAX_PICKED_BYTES {
        return Err(TOO_LARGE);
    }
    let format = match ext {
        "png" => ImageFormat::Png,
        "jpg" => ImageFormat::Jpeg,
        _ => return Err(WEBP_UNSUPPORTED),
    };
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(refusal)?;
    let (w, h) = decoder.dimensions();
    if w < MIN_SIDE || h < MIN_SIDE {
        return Err(TOO_SMALL);
    }
    let orientation = decoder.orientation().map_err(|_| NOT_A_PICTURE)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(refusal)?;
    picture.apply_orientation(orientation);
    let side = picture.width().min(picture.height());
    let (x, y) = ((picture.width() - side) / 2, (picture.height() - side) / 2);
    let square = picture.crop_imm(x, y, side, side).resize_exact(SIZE, SIZE, image::imageops::FilterType::Lanczos3);
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(square.to_rgba8()).write_to(&mut out, ImageFormat::Png).map_err(|_| COULD_NOT_SAVE)?;
    Ok(out.into_inner())
}

/// Temp file in the same folder, owner-only on unix, renamed into place.
fn write_private(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = dest.with_extension("png.part");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options.open(&tmp).and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()));
    written.and_then(|()| std::fs::rename(&tmp, dest)).inspect_err(|_| {
        std::fs::remove_file(&tmp).ok();
    })
}

pub fn current(data_dir: &Path) -> Option<Vec<u8>> {
    let file = path(data_dir);
    let meta = std::fs::symlink_metadata(&file).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_STORED_BYTES {
        return None;
    }
    std::fs::read(file).ok()
}

pub fn store(data_dir: &Path, png: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).and_then(|()| write_private(&path(data_dir), png)).map_err(|_| COULD_NOT_SAVE.to_string())
}

pub fn remove(data_dir: &Path) {
    std::fs::remove_file(path(data_dir)).ok();
}

/// Undo: whatever picture exists now goes, and the previous one (if any) comes back.
pub fn restore(data_dir: &Path, before: &Option<Vec<u8>>) -> std::io::Result<()> {
    remove(data_dir);
    match before {
        Some(png) => std::fs::create_dir_all(data_dir).and_then(|()| write_private(&path(data_dir), png)),
        None => Ok(()),
    }
}

/// The sides the copy that travels to paired devices may have, largest first: the picture itself (`SIZE`), then half of it
/// for a busy picture whose full copy would not fit.
const SYNCED_SIDES: [u32; 2] = [SIZE, SIZE / 2];
const MAX_SYNCED_B64: usize = 512 * 1024;

/// The copy of the picture that is recorded for sync: a PNG as base64 at `SIZE`, or at half of it when the full copy would
/// exceed `MAX_SYNCED_B64`; None when neither fits or the picture cannot be read.
pub fn synced_copy(png: &[u8]) -> Option<String> {
    let picture = image::load_from_memory_with_format(png, ImageFormat::Png).ok()?;
    SYNCED_SIDES.iter().find_map(|&side| {
        let resized = if picture.width() == side && picture.height() == side { picture.clone() } else { picture.resize_exact(side, side, image::imageops::FilterType::Lanczos3) };
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(resized.to_rgba8()).write_to(&mut out, ImageFormat::Png).ok()?;
        let text = BASE64.encode(out.into_inner());
        (text.len() <= MAX_SYNCED_B64).then_some(text)
    })
}

fn synced_bytes(text: &str) -> Option<Vec<u8>> {
    if text.len() > MAX_SYNCED_B64 {
        return None;
    }
    let bytes = BASE64.decode(text).ok()?;
    if !bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(512);
    limits.max_image_height = Some(512);
    limits.max_alloc = Some(8 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), ImageFormat::Png);
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if w < 16 || h < 16 {
        return None;
    }
    DynamicImage::from_decoder(decoder).ok()?;
    Some(bytes)
}

/// Whether a synced avatar value can be stored: empty (the picture was removed) or a small valid PNG.
pub fn synced_valid(text: &str) -> bool {
    text.is_empty() || synced_bytes(text).is_some()
}

/// Records the picture on disk as this device's own edit: the synced copy goes in `profile_avatar`
/// (marked as already on disk, so it is never written back over the original) and the log.
pub fn record(conn: &rusqlite::Connection, data_dir: &Path) -> anyhow::Result<()> {
    record_as(conn, data_dir, false, false)
}

/// `record`, or with `first_run` the picture chosen on first run's Profile step, kept as a seed
/// (`set_events::record_profile_seed`) so a picture chosen on another device wins over it.
pub fn record_as(conn: &rusqlite::Connection, data_dir: &Path, first_run: bool, undoing: bool) -> anyhow::Result<()> {
    let uuid = crate::repo::current_user(conn)?;
    let held: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM profile_avatar WHERE uuid = ?1)", [&uuid], |r| r.get(0))?;
    let data = match current(data_dir) {
        Some(png) => synced_copy(&png),
        None => held.then(String::new),
    };
    if let Some(data) = data {
        conn.execute("INSERT INTO profile_avatar (uuid, data, applied) VALUES (?1, ?2, ?2) ON CONFLICT(uuid) DO UPDATE SET data = excluded.data, applied = excluded.applied", rusqlite::params![uuid, data])?;
    }
    if first_run {
        crate::set_events::record_profile_seed(conn, "avatar", undoing)?;
        materialize_in(conn, data_dir)?;
    } else {
        crate::set_events::sync_lists(conn)?;
    }
    Ok(())
}

pub fn sharpen_synced_copy(conn: &rusqlite::Connection) -> anyhow::Result<()> {
    let Some(dir) = conn.path().filter(|p| !p.is_empty()).and_then(|p| Path::new(p).parent()) else { return Ok(()) };
    let Some(png) = current(dir) else { return Ok(()) };
    if crate::set_events::profile_writer(conn, "avatar")?.is_some() {
        return Ok(());
    }
    let uuid = crate::repo::current_user(conn)?;
    let stored: Option<String> = rusqlite::OptionalExtension::optional(conn.query_row("SELECT data FROM profile_avatar WHERE uuid = ?1", [&uuid], |r| r.get(0)))?;
    let Some(stored) = stored.filter(|s| !s.is_empty()) else { return Ok(()) };
    let width = |bytes: &[u8]| image::load_from_memory_with_format(bytes, ImageFormat::Png).ok().map(|i| i.width());
    let (Some(held), Some(file)) = (synced_bytes(&stored).and_then(|b| width(&b)), width(&png)) else { return Ok(()) };
    if file <= held {
        return Ok(());
    }
    match synced_copy(&png) {
        Some(copy) if copy != stored => record(conn, dir),
        _ => Ok(()),
    }
}

/// A picture already on this device when the profile started to sync becomes its synced copy.
pub(crate) fn seed_from_file(conn: &rusqlite::Connection, uuid: &str, data_dir: &Path) -> anyhow::Result<()> {
    if let Some(data) = current(data_dir).and_then(|png| synced_copy(&png)) {
        conn.execute("INSERT OR IGNORE INTO profile_avatar (uuid, data, applied) VALUES (?1, ?2, ?2)", rusqlite::params![uuid, data])?;
    }
    Ok(())
}

/// Puts a picture that arrived from another device on disk (or removes it), once per change. The
/// file is the arrived copy, written whole and renamed into place; `applied` then names what is on
/// disk, so the same copy is never written twice and a local original is never replaced by its own
/// synced copy.
pub fn materialize(conn: &rusqlite::Connection) -> anyhow::Result<()> {
    match data_dir_of(conn) {
        Some(dir) => materialize_in(conn, dir),
        None => Ok(()),
    }
}

fn data_dir_of(conn: &rusqlite::Connection) -> Option<&Path> {
    conn.path().filter(|p| !p.is_empty()).and_then(|p| Path::new(p).parent())
}

/// The log holds no picture for this profile: the synced copy and the file go. No row is left, so nothing reads as a
/// removal somebody chose.
pub(crate) fn forget(conn: &rusqlite::Connection, uuid: &str) -> anyhow::Result<()> {
    conn.execute("DELETE FROM profile_avatar WHERE uuid = ?1", [uuid])?;
    if let Some(dir) = data_dir_of(conn) {
        remove(dir);
    }
    Ok(())
}

pub(crate) fn materialize_in(conn: &rusqlite::Connection, data_dir: &Path) -> anyhow::Result<()> {
    let uuid = crate::repo::current_user(conn)?;
    let row: Option<(String, Option<String>)> = rusqlite::OptionalExtension::optional(conn.query_row("SELECT data, applied FROM profile_avatar WHERE uuid = ?1", [&uuid], |r| Ok((r.get(0)?, r.get(1)?))))?;
    let Some((data, applied)) = row else { return Ok(()) };
    if applied.as_deref() == Some(data.as_str()) {
        return Ok(());
    }
    if data.is_empty() {
        remove(data_dir);
    } else {
        let bytes = synced_bytes(&data).ok_or_else(|| anyhow::anyhow!("the synced picture is not a small PNG"))?;
        store(data_dir, &bytes).map_err(|e| anyhow::anyhow!(e))?;
    }
    conn.execute("UPDATE profile_avatar SET applied = ?2 WHERE uuid = ?1", rusqlite::params![uuid, data])?;
    Ok(())
}

/// The address the page loads the picture from; the stamp changes with the file so a new picture
/// is never shown stale. None when there is no picture.
pub fn url(data_dir: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path(data_dir)).ok()?;
    if !meta.is_file() || meta.len() == 0 {
        return None;
    }
    let stamp = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis();
    Some(format!("{}{ROUTE}?v={stamp}", crate::covers::art_base()))
}

/// The `art://localhost/avatar` answer: the one file, or 404. No part of the request chooses a path.
pub fn serve(data_dir: &Path, request: &tauri::http::Request<Vec<u8>>) -> tauri::http::Response<std::borrow::Cow<'static, [u8]>> {
    match current(data_dir) {
        Some(bytes) => crate::art_response(bytes, "image/png", request.headers().get("origin").and_then(|v| v.to_str().ok())),
        None => tauri::http::Response::builder().status(tauri::http::StatusCode::NOT_FOUND).body(std::borrow::Cow::Borrowed(&[][..])).unwrap(),
    }
}

fn changed(app: &AppHandle, state: &AppState, undo: &UndoStore, before: Option<Vec<u8>>, toast: &str, first_run: bool) -> Result<SettingsChange, String> {
    let recorded = std::cell::Cell::new(false);
    let out = changed_with(crate::change_cover::lang_of(state), &state.data_dir, undo, before, toast, first_run, || {
        let conn = state.open()?;
        record_as(&conn, &state.data_dir, first_run, false).map_err(|e| e.to_string())?;
        recorded.set(true);
        let permission = crate::notify_permission::current(app, &conn).map_err(|e| e.to_string())?;
        settings::build_view(&conn, &state.data_dir, &state.repo_root, permission).map_err(|e| e.to_string())
    });
    if out.is_err() && recorded.get() {
        if let Err(e) = state.open().map_err(|e| anyhow::anyhow!(e)).and_then(|conn| record_as(&conn, &state.data_dir, first_run, false)) {
            log::warn!("avatar: could not record the picture put back after a failed change: {e:#}");
        }
    }
    out
}

/// The picture on disk has already changed from `before`. The undo entry holding `before` is made
/// first; if the view cannot then be built, the entry is dropped and `before` goes back on disk, so
/// a failure never leaves a lost picture with no way back.
fn changed_with(lang: moth_core::i18n::Lang, data_dir: &Path, undo: &UndoStore, before: Option<Vec<u8>>, toast: &str, first_run: bool, build: impl FnOnce() -> Result<moth_core::settings_view::SettingsView, String>) -> Result<SettingsChange, String> {
    let token = undo.push(UndoEntry::Avatar { data_dir: data_dir.to_path_buf(), before: before.clone(), first_run });
    match build() {
        Ok(view) => Ok(SettingsChange { view, toast: toast.to_string(), undo: Some(token) }),
        Err(e) => {
            undo.take(&token);
            restore(data_dir, &before).map_err(|_| moth_core::i18n::tr_with(lang, "{} The previous picture could not be put back.", &[&moth_core::i18n::tr(lang, &e)]))?;
            Err(e)
        }
    }
}

/// Opens the native dialog and sets the chosen picture; `None` when the dialog was closed. `first_run`: picked on
/// first run's Profile step, recorded as a seed (`record_as`).
#[tauri::command]
pub async fn choose_avatar(app: AppHandle, state: State<'_, AppState>, wiping: State<'_, Wiping>, first_run: Option<bool>) -> IpcResult<Option<SettingsChange>> {
    let first_run = first_run.unwrap_or(false);
    wiping.check()?;
    let Some(picked) = crate::change_cover::pick_file(&app).await? else { return Ok(None) };
    wiping.check()?;
    let read_app = app.clone();
    let png = tauri::async_runtime::spawn_blocking(move || process_english(&crate::change_cover::read_picked_file(&read_app, &picked)?))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| crate::ipc::IpcError::localized(crate::change_cover::lang_of(&state), e))?;
    crate::writer::run(&app, "choose_avatar", move |app| {
        let state: State<AppState> = tauri::Manager::state(app);
        let wiping: State<Wiping> = tauri::Manager::state(app);
        wiping.check()?;
        let before = current(&state.data_dir);
        store(&state.data_dir, &png)?;
        changed(app, &state, &tauri::Manager::state(app), before, &moth_core::i18n::tr(crate::change_cover::lang_of(&state), PICTURE_CHANGED), first_run).map(Some)
    })
    .await
    .map_err(|e| e.translated(crate::change_cover::lang_of(&tauri::Manager::state(&app))))
}

#[tauri::command]
pub async fn clear_avatar(app: tauri::AppHandle, first_run: Option<bool>) -> IpcResult<SettingsChange> {
    crate::writer::run(&app, "clear_avatar", move |app| clear_avatar_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), first_run.unwrap_or(false))).await.map_err(|e| e.translated(crate::change_cover::lang_of(&tauri::Manager::state(&app))))
}

pub fn clear_avatar_now(app: AppHandle, state: State<AppState>, undo: State<UndoStore>, wiping: State<Wiping>, first_run: bool) -> Result<SettingsChange, String> {
    wiping.check()?;
    let before = current(&state.data_dir).ok_or(NOTHING_TO_REMOVE)?;
    remove(&state.data_dir);
    changed(&app, &state, &undo, Some(before), &moth_core::i18n::tr(crate::change_cover::lang_of(&state), PICTURE_REMOVED), first_run)
}

#[cfg(test)]
mod tests;
