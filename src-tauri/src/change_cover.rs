//! Change cover on the game card: a picture from this device (Rust opens the native dialog and
//! reads the file; the webview never names a path), a pick from the lutris.net or SteamGridDB search dialog, and
//! removing the custom cover. The chosen picture is stored as `{key}_custom.{ext}`, the top of the
//! resolution order, and every change can be undone by restoring the previous custom file (or none).
//! See src-tauri/README.md "Art for every game".

use crate::ipc::IpcResult;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use moth_core::art_image::{check, Refusal, MAX_PICKED_BYTES};
use moth_core::art_sources::{picker_games, round_robin, sgdb_picker_games};
use moth_core::cover_view::{self, CoverControls, CoverOption, CoverSearchView};
use moth_core::covers::ArtKind;
use moth_core::stores::Store;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_fs::{FsExt, OpenOptions};

use crate::art_fetch::{self, Endpoints, Net};
use crate::art_net::HttpFetcher;
use crate::commands::AppState;
use crate::cover_files::{self as files, key_of, ArtIndex, CoverSearches, PickerSource, SearchTicket, PICKER_SLOTS};
use crate::covers::{current_kind, SGDB_PACE};
use crate::library_commands::{load, name_of, respond, Change};
use crate::undo::{UndoEntry, UndoStore};
use crate::wiping::Wiping;

const SEARCH_PACE: Duration = Duration::from_millis(300);
/// Extra results tried in case some pictures cannot be downloaded.
const SPARE_RESULTS: usize = 4;
/// When SteamGridDB has no clear match for the name, the picker shows pictures of its first few results (each labelled with its game).
const PICKER_CANDIDATES: usize = 3;
const SAVE_FAILED: &str = moth_core::i18n::i18n_key("Couldn't save the pictures.");
const SUPERSEDED: &str = moth_core::i18n::i18n_key("A newer search replaced this one.");

/// Stops a search that a wipe or a newer search has overtaken; an error, so the answer is never kept as "no covers".
fn still_wanted(wiping: &Wiping, ticket: &SearchTicket) -> Result<(), String> {
    wiping.check()?;
    if ticket.is_current() { Ok(()) } else { Err(SUPERSEDED.to_string()) }
}

/// The custom cover a game had before a change: its extension and bytes, or none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Previous(pub Option<(String, Vec<u8>)>);

fn current_custom(art_dir: &Path, key: &str) -> Previous {
    let index = ArtIndex::scan(art_dir);
    let Some(file) = index.file(key, ArtKind::Custom) else { return Previous(None) };
    let ext = file.name.rsplit('.').next().unwrap_or("jpg").to_string();
    Previous(std::fs::read(art_dir.join(&file.name)).ok().map(|bytes| (ext, bytes)))
}

/// Replaces the custom cover with `bytes` (checked first); the previous one is returned for undo.
pub fn set_custom(lang: moth_core::i18n::Lang, art_dir: &Path, key: &str, bytes: &[u8]) -> Result<Previous, String> {
    let probe = check(bytes, MAX_PICKED_BYTES).map_err(|r: Refusal| r.sentence(lang))?;
    std::fs::create_dir_all(art_dir).map_err(|_| moth_core::i18n::tr(lang, "Couldn't save the cover."))?;
    let before = current_custom(art_dir, key);
    if !files::store_kind(art_dir, key, ArtKind::Custom, probe.ext, bytes) {
        return Err(moth_core::i18n::tr(lang, "Couldn't save the cover."));
    }
    Ok(before)
}

pub fn remove_custom(art_dir: &Path, key: &str) -> Result<Previous, String> {
    let before = current_custom(art_dir, key);
    if before.0.is_none() {
        return Err(moth_core::i18n::i18n_key("This game has no custom cover.").to_string());
    }
    files::remove_kind(art_dir, key, ArtKind::Custom);
    Ok(before)
}

/// Undo: whatever custom cover exists now goes, and the previous one (if any) comes back.
pub fn restore_custom(art_dir: &Path, key: &str, before: &Previous) -> std::io::Result<()> {
    files::remove_kind(art_dir, key, ArtKind::Custom);
    match &before.0 {
        Some((ext, bytes)) if files::store_kind(art_dir, key, ArtKind::Custom, ext, bytes) => Ok(()),
        Some(_) => Err(std::io::Error::other("could not restore the previous cover")),
        None => Ok(()),
    }
}

/// Reads at most the picture cap plus one byte, so an over-cap file is seen without reading the rest.
pub(crate) fn read_capped(reader: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader.take(MAX_PICKED_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|_| moth_core::i18n::i18n_key("Couldn't read that file.").to_string())?;
    Ok(bytes)
}

/// Reads a picture the dialog returned (a path, or an Android `content://` URI) through the fs plugin.
pub(crate) fn read_picked_file(app: &AppHandle, picked: &FilePath) -> Result<Vec<u8>, String> {
    let file = app.fs().open(picked.clone(), OpenOptions::new().read(true).to_owned()).map_err(|_| moth_core::i18n::i18n_key("Couldn't open that file.").to_string())?;
    read_capped(file)
}

fn read_checked(lang: moth_core::i18n::Lang, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    check(&bytes, MAX_PICKED_BYTES).map_err(|r| r.sentence(lang))?;
    Ok(bytes)
}

fn art_dir(state: &AppState) -> PathBuf {
    state.data_dir.join("art")
}

fn cover_key(appid: &str) -> Result<String, String> {
    key_of(appid).ok_or_else(|| moth_core::i18n::i18n_key("That game can't have a custom cover.").to_string())
}

/// A cover is only written for a game Moth knows (owned, hand-added, played or wished for), so the
/// art folder never fills with files for appids the page made up.
pub(crate) fn ensure_known(conn: &rusqlite::Connection, appid: &str) -> Result<(), String> {
    let known = crate::covers::known_appids(conn).map_err(|e| e.to_string())?;
    if known.iter().any(|a| a == appid) { Ok(()) } else { Err(moth_core::i18n::i18n_key("That game isn't in your Library.").to_string()) }
}

/// The cover key for `appid`, after the wipe flag and the library have been checked.
fn checked_key(state: &AppState, wiping: &Wiping, appid: &str) -> Result<String, String> {
    wiping.check()?;
    let key = cover_key(appid)?;
    ensure_known(&state.open()?, appid)?;
    Ok(key)
}

fn announce(app: &AppHandle) {
    app.emit(crate::events::COVERS_CHANGED, ()).ok();
}

/// Records the change for undo and answers with the fresh card and toast.
fn finish(app: &AppHandle, state: &AppState, undo: &UndoStore, appid: &str, key: &str, before: Previous, toast: impl FnOnce(moth_core::i18n::Lang, &str) -> String) -> Change {
    let (mut conn, world) = load(state)?;
    let entry = UndoEntry::Cover { art_dir: art_dir(state), key: key.to_string(), before };
    let change = respond(state, &mut conn, undo, entry, Some(appid), toast(world.lang(), &name_of(&world, appid)))?;
    announce(app);
    Ok(change)
}

pub(crate) async fn pick_file(app: &AppHandle) -> Result<Option<FilePath>, String> {
    let handle = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || handle.dialog().file().add_filter("Pictures", &["png", "jpg", "jpeg", "webp"]).blocking_pick_file())
        .await
        .map_err(|e| e.to_string())?;
    Ok(picked)
}

/// Opens the native image dialog and stores the chosen picture; `None` when the dialog was closed.
#[tauri::command]
pub async fn change_cover(app: AppHandle, state: State<'_, AppState>, wiping: State<'_, Wiping>, appid: String) -> IpcResult<Option<crate::library_commands::LibraryChange>> {
    checked_key(&state, &wiping, &appid)?;
    let Some(picked) = pick_file(&app).await? else { return Ok(None) };
    let read_app = app.clone();
    let lang = lang_of(&state);
    let bytes = tauri::async_runtime::spawn_blocking(move || read_checked(lang, read_picked_file(&read_app, &picked)?)).await.map_err(|e| e.to_string())??;
    crate::writer::run(&app, "change_cover", move |app| {
        use tauri::Manager;
        let (state, undo, wiping) = (app.state::<AppState>(), app.state::<UndoStore>(), app.state::<Wiping>());
        let (key, before) = store_picked(lang_of(&state), &state, &wiping, &appid, &bytes)?;
        finish(app, &state, &undo, &appid, &key, before, cover_view::changed_toast)
    })
    .await
    .map(Some)
}

/// The store step after the dialog, in the writer queue: the wipe flag and the library are checked again, since the dialog can stay open for any length of time.
fn store_picked(lang: moth_core::i18n::Lang, state: &AppState, wiping: &Wiping, appid: &str, bytes: &[u8]) -> Result<(String, Previous), String> {
    let key = checked_key(state, wiping, appid)?;
    let before = set_custom(lang, &art_dir(state), &key, bytes)?;
    Ok((key, before))
}

#[tauri::command]
pub async fn remove_custom_cover(app: tauri::AppHandle, appid: String) -> IpcResult<crate::library_commands::LibraryChange> {
    crate::writer::run(&app, "remove_custom_cover", move |app| remove_custom_cover_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid)).await
}

pub fn remove_custom_cover_now(app: AppHandle, state: State<AppState>, undo: State<UndoStore>, wiping: State<Wiping>, appid: String) -> Change {
    let key = checked_key(&state, &wiping, &appid)?;
    let before = remove_custom(&art_dir(&state), &key)?;
    finish(&app, &state, &undo, &appid, &key, before, cover_view::removed_toast)
}

#[tauri::command(async)]
pub(crate) fn lang_of(state: &AppState) -> moth_core::i18n::Lang {
    state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default()
}

#[tauri::command(async)]
pub fn get_cover_controls(state: State<AppState>, appid: String) -> IpcResult<CoverControls> {
    let index = ArtIndex::scan(&art_dir(&state));
    Ok(cover_view::controls(lang_of(&state), current_kind(&index, &appid), Store::of(&appid).name()))
}

fn thumb_url(art_dir: &Path, file_name: &str) -> Option<String> {
    let stamp = std::fs::metadata(art_dir.join(file_name)).ok()?.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_millis();
    Some(format!("{}/{file_name}?v={stamp}", crate::covers::art_base()))
}

/// Searches lutris.net by `name` and downloads up to six thumbnails into the art folder.
#[allow(clippy::too_many_arguments)]
pub fn search_options(lang: moth_core::i18n::Lang, art_dir: &Path, name: &str, ep: &Endpoints, fetcher: &dyn crate::art_net::Fetcher, pace: Duration, ticket: &SearchTicket, wiping: &Wiping) -> Result<Vec<CoverOption>, String> {
    still_wanted(wiping, ticket)?;
    let games = match art_fetch::lutris_search(fetcher, ep, name) {
        Net::Got(games) => games,
        Net::Nothing => Vec::new(),
        Net::Transient => return Err(cover_view::SEARCH_UNREACHABLE.to_string()),
    };
    still_wanted(wiping, ticket)?;
    std::fs::create_dir_all(art_dir).map_err(|_| SAVE_FAILED.to_string())?;
    let mut options = Vec::new();
    let mut unreachable = false;
    let mut store_failed = false;
    for game in picker_games(&games, PICKER_SLOTS + SPARE_RESULTS) {
        if options.len() >= PICKER_SLOTS {
            break;
        }
        still_wanted(wiping, ticket)?;
        let Some(url) = game.coverart.as_deref().or(game.banner.as_deref()) else { continue };
        std::thread::sleep(pace);
        still_wanted(wiping, ticket)?;
        let found = match art_fetch::get_image(fetcher, url) {
            Net::Got(found) => found,
            Net::Transient => {
                unreachable = true;
                continue;
            }
            Net::Nothing => continue,
        };
        if check(&found.bytes, MAX_PICKED_BYTES).is_err() {
            continue;
        }
        let slot = options.len();
        let Some(address) = ticket.store(wiping, art_dir, slot, found.ext, &found.bytes).and_then(|file| thumb_url(art_dir, &file)) else {
            store_failed = true;
            continue;
        };
        options.push(CoverOption { index: slot as u32, title: game.name.clone(), meta: cover_view::option_meta(lang, game.year, found.wide), url: address, wide: found.wide });
    }
    still_wanted(wiping, ticket)?;
    if options.is_empty() && store_failed {
        return Err(SAVE_FAILED.to_string());
    }
    if options.is_empty() && unreachable {
        return Err(cover_view::SEARCH_UNREACHABLE.to_string());
    }
    Ok(options)
}

/// SteamGridDB's covers for `name` as picker thumbnails (the full pictures, so a pick stores what was shown), and whether `name` had one clear match.
#[allow(clippy::too_many_arguments)]
pub fn sgdb_options(lang: moth_core::i18n::Lang, art_dir: &Path, name: &str, ep: &Endpoints, fetcher: &dyn crate::art_net::Fetcher, pace: Duration, ticket: &SearchTicket, wiping: &Wiping) -> Result<(bool, Vec<CoverOption>), String> {
    still_wanted(wiping, ticket)?;
    let games = art_fetch::sgdb_search(fetcher, ep, name);
    if fetcher.key_rejected() {
        return Err(cover_view::SGDB_KEY_REJECTED.to_string());
    }
    let games = match games {
        Net::Got(games) => games,
        Net::Nothing => Vec::new(),
        Net::Transient => return Err(cover_view::SGDB_UNREACHABLE.to_string()),
    };
    let (clear, candidates) = sgdb_picker_games(name, &games, PICKER_CANDIDATES);
    still_wanted(wiping, ticket)?;
    std::fs::create_dir_all(art_dir).map_err(|_| SAVE_FAILED.to_string())?;
    let mut lists = Vec::new();
    let mut unreachable = false;
    let mut store_failed = false;
    for game in &candidates {
        std::thread::sleep(pace);
        still_wanted(wiping, ticket)?;
        let grids = art_fetch::sgdb_grids(fetcher, ep, game.id);
        if fetcher.key_rejected() {
            return Err(cover_view::SGDB_KEY_REJECTED.to_string());
        }
        match grids {
            Net::Got(grids) => lists.push(grids.into_iter().map(|grid| (*game, grid)).collect::<Vec<_>>()),
            Net::Nothing => {}
            Net::Transient => {
                unreachable = true;
                break;
            }
        }
    }
    still_wanted(wiping, ticket)?;
    let mut options = Vec::new();
    for (game, grid) in round_robin(lists).into_iter().take(PICKER_SLOTS + SPARE_RESULTS) {
        if options.len() >= PICKER_SLOTS {
            break;
        }
        std::thread::sleep(pace);
        still_wanted(wiping, ticket)?;
        let found = match art_fetch::get_image(fetcher, &grid.url) {
            Net::Got(found) => found,
            Net::Transient => {
                unreachable = true;
                continue;
            }
            Net::Nothing => continue,
        };
        if found.wide {
            continue;
        }
        if check(&found.bytes, MAX_PICKED_BYTES).is_err() {
            continue;
        }
        let slot = options.len();
        let Some(address) = ticket.store(wiping, art_dir, slot, found.ext, &found.bytes).and_then(|file| thumb_url(art_dir, &file)) else {
            store_failed = true;
            continue;
        };
        options.push(CoverOption { index: slot as u32, title: game.name.clone(), meta: cover_view::option_meta(lang, game.year, false), url: address, wide: false });
    }
    still_wanted(wiping, ticket)?;
    if options.is_empty() && store_failed {
        return Err(SAVE_FAILED.to_string());
    }
    if options.is_empty() && unreachable {
        return Err(cover_view::SGDB_UNREACHABLE.to_string());
    }
    Ok((clear, options))
}

/// The saved key, or why there is none: a locked keychain is said so rather than "add a key".
fn sgdb_key_or_reason(data_dir: &Path, wiping: &Wiping) -> Result<String, String> {
    wiping.check()?;
    if let Some(key) = crate::sgdb_key::load(data_dir) {
        return Ok(key);
    }
    crate::sgdb_key::saved(data_dir)?;
    Err(cover_view::SGDB_NO_KEY.to_string())
}

/// The SteamGridDB tab of the picker; only with a saved key. `choose_cover` then picks one of that source's slots.
#[tauri::command]
pub async fn search_sgdb_cover_options(state: State<'_, AppState>, wiping: State<'_, Wiping>, searches: State<'_, CoverSearches>, appid: String, query: Option<String>) -> IpcResult<CoverSearchView> {
    let key = checked_key(&state, &wiping, &appid).map_err(|e| cover_view::error_text(lang_of(&state), &e))?;
    let dir = art_dir(&state);
    let ticket = searches.begin(&dir, &key, PickerSource::Sgdb);
    let (_, world) = load(&state)?;
    let lang = world.lang();
    let term = query.as_deref().map(str::trim).filter(|q| !q.is_empty()).map(str::to_string).unwrap_or_else(|| name_of(&world, &appid));
    let view_name = term.clone();
    let data_dir = state.data_dir.clone();
    let wiping = wiping.inner().clone();
    let (clear, options) = tauri::async_runtime::spawn_blocking(move || {
        let sgdb_key = sgdb_key_or_reason(&data_dir, &wiping)?;
        sgdb_options(lang, &dir, &term, &Endpoints::default(), &HttpFetcher::new().with_sgdb_key(Some(sgdb_key)), SGDB_PACE, &ticket, &wiping)
    })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| cover_view::error_text(lang, &e))?;
    Ok(cover_view::sgdb_search_view(lang, &view_name, clear, options))
}

/// The "Choose from search" dialog's content. Searching sends the game's name (or edited query) to lutris.net.
#[tauri::command]
pub async fn search_cover_options(state: State<'_, AppState>, wiping: State<'_, Wiping>, searches: State<'_, CoverSearches>, appid: String, query: Option<String>) -> IpcResult<CoverSearchView> {
    let key = checked_key(&state, &wiping, &appid).map_err(|e| cover_view::error_text(lang_of(&state), &e))?;
    let dir = art_dir(&state);
    let ticket = searches.begin(&dir, &key, PickerSource::Lutris);
    let (_, world) = load(&state)?;
    let lang = world.lang();
    let term = query.as_deref().map(str::trim).filter(|q| !q.is_empty()).map(str::to_string).unwrap_or_else(|| name_of(&world, &appid));
    let view_name = term.clone();
    let wiping = wiping.inner().clone();
    let options = tauri::async_runtime::spawn_blocking(move || {
        search_options(lang, &dir, &term, &Endpoints::default(), &HttpFetcher::new(), SEARCH_PACE, &ticket, &wiping)
    })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| cover_view::error_text(lang, &e))?;
    Ok(cover_view::search_view(lang, &view_name, options))
}

/// Makes search result `index` (0 to 5) of one source the custom cover. The page sends a source name and a number, never a path.
#[tauri::command]
pub async fn choose_cover(app: tauri::AppHandle, appid: String, source: PickerSource, index: u32) -> IpcResult<crate::library_commands::LibraryChange> {
    crate::writer::run(&app, "choose_cover", move |app| choose_cover_now(app.clone(), tauri::Manager::state(app), tauri::Manager::state(app), tauri::Manager::state(app), appid, source, index)).await
}

/// Copies that source's thumbnail `index` over the custom cover, then cancels every search of the game and clears its thumbnails.
pub(crate) fn choose(lang: moth_core::i18n::Lang, searches: &CoverSearches, dir: &Path, key: &str, source: PickerSource, index: usize) -> Result<Previous, String> {
    let (_, bytes) = files::read_try(dir, key, source, index).ok_or(cover_view::PICTURE_GONE)?;
    let before = set_custom(lang, dir, key, &bytes)?;
    searches.cancel(dir, key);
    Ok(before)
}

pub fn choose_cover_now(app: AppHandle, state: State<AppState>, undo: State<UndoStore>, wiping: State<Wiping>, appid: String, source: PickerSource, index: u32) -> Change {
    let key = checked_key(&state, &wiping, &appid)?;
    let before = choose(lang_of(&state), &tauri::Manager::state::<CoverSearches>(&app), &art_dir(&state), &key, source, index as usize)?;
    finish(&app, &state, &undo, &appid, &key, before, cover_view::picked_toast)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::{serve_raw, Answer};
    use moth_core::art_image::samples::{jpeg, png, webp_lossless};
    use std::sync::{Arc, Mutex};

    fn read_picked(path: &Path) -> Result<Vec<u8>, String> {
        let file = std::fs::File::open(path).map_err(|_| "Couldn't open that file.".to_string())?;
        read_checked(moth_core::i18n::Lang::English, read_capped(file)?)
    }

    const L: PickerSource = PickerSource::Lutris;
    const G: PickerSource = PickerSource::Sgdb;

    fn ticket(dir: &Path, key: &str, source: PickerSource) -> SearchTicket {
        CoverSearches::default().begin(dir, key, source)
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-change-cover-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_thumbnail_address_carries_the_modified_time_in_milliseconds() {
        let dir = scratch("thumb-url");
        let file = std::fs::File::create(dir.join("t.jpg")).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_millis(1_234_567)).unwrap();
        assert_eq!(thumb_url(&dir, "t.jpg").unwrap(), format!("{}/t.jpg?v=1234567", crate::covers::art_base()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_cover_is_only_written_for_a_game_in_the_library() {
        let conn = crate::db::open(Path::new(":memory:")).unwrap();
        conn.execute("INSERT INTO local_games (appid, name) VALUES ('local:real', 'Real')", []).unwrap();
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('s', '10', 'Owned', 0)", []).unwrap();
        assert!(ensure_known(&conn, "local:real").is_ok() && ensure_known(&conn, "10").is_ok());
        for made_up in ["999", "local:ghost", "../etc/passwd", "", "gog:1"] {
            assert_eq!(ensure_known(&conn, made_up).unwrap_err(), "That game isn't in your Library.", "{made_up}");
        }
    }

    #[test]
    fn a_wipe_stops_cover_changes_before_anything_is_checked_or_written() {
        let dir = scratch("wipe");
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let wiping = Wiping::default();
        wiping.begin();
        assert_eq!(checked_key(&state, &wiping, "10").unwrap_err(), "Moth is deleting its data, so this was stopped.");
        assert!(!dir.join("moth.sqlite3").exists(), "the database was not even opened");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_wipe_that_begins_while_the_dialog_is_open_stops_the_store_step_before_any_write() {
        let dir = scratch("wipe-store");
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let wiping = Wiping::default();
        wiping.begin();
        assert_eq!(store_picked(moth_core::i18n::Lang::English, &state, &wiping, "10", &png(600, 900)).unwrap_err(), "Moth is deleting its data, so this was stopped.");
        assert!(!art_dir(&state).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_picture_becomes_the_custom_cover_and_undo_removes_it() {
        let dir = scratch("set");
        let before = set_custom(moth_core::i18n::Lang::English, &dir, "gog_1", &png(600, 900)).unwrap();
        assert_eq!(before, Previous(None));
        assert!(dir.join("gog_1_custom.png").exists());
        restore_custom(&dir, "gog_1", &before).unwrap();
        assert!(!dir.join("gog_1_custom.png").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn replacing_a_custom_cover_and_undoing_brings_the_old_one_back_with_its_format() {
        let dir = scratch("replace");
        set_custom(moth_core::i18n::Lang::English, &dir, "10", &png(600, 900)).unwrap();
        let before = set_custom(moth_core::i18n::Lang::English, &dir, "10", &webp_lossless(500, 700)).unwrap();
        assert!(dir.join("10_custom.webp").exists() && !dir.join("10_custom.png").exists());
        restore_custom(&dir, "10", &before).unwrap();
        assert_eq!(std::fs::read(dir.join("10_custom.png")).unwrap(), png(600, 900));
        assert!(!dir.join("10_custom.webp").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn removing_the_custom_cover_undoes_back_to_it_and_refuses_when_there_is_none() {
        let dir = scratch("remove");
        assert_eq!(remove_custom(&dir, "10").unwrap_err(), "This game has no custom cover.");
        set_custom(moth_core::i18n::Lang::English, &dir, "10", &jpeg(600, 900)).unwrap();
        let before = remove_custom(&dir, "10").unwrap();
        assert!(!dir.join("10_custom.jpg").exists());
        restore_custom(&dir, "10", &before).unwrap();
        assert_eq!(std::fs::read(dir.join("10_custom.jpg")).unwrap(), jpeg(600, 900));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn store_art_is_left_alone_so_removing_the_custom_cover_shows_it_again() {
        let dir = scratch("keep");
        std::fs::write(dir.join("10_cover.jpg"), jpeg(600, 900)).unwrap();
        set_custom(moth_core::i18n::Lang::English, &dir, "10", &png(600, 900)).unwrap();
        assert!(crate::covers::cover_urls(&dir, &["10".to_string()])["10"].contains("10_custom.png"));
        remove_custom(&dir, "10").unwrap();
        assert!(crate::covers::cover_urls(&dir, &["10".to_string()])["10"].contains("10_cover.jpg"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn files_that_are_not_pictures_or_are_odd_are_refused_and_change_nothing() {
        let dir = scratch("refuse");
        set_custom(moth_core::i18n::Lang::English, &dir, "10", &png(600, 900)).unwrap();
        for (bytes, expect) in [
            (b"MZ\x90\x00 an exe".to_vec(), Refusal::NotAPicture),
            (png(10, 10), Refusal::TooSmall),
            (png(5000, 100), Refusal::OddShape),
            (png(9000, 6000), Refusal::TooManyPixels),
            ({ let mut b = png(600, 900); b.resize(MAX_PICKED_BYTES + 1, 0); b }, Refusal::TooLarge),
        ] {
            assert_eq!(set_custom(moth_core::i18n::Lang::English, &dir, "10", &bytes).unwrap_err(), expect.sentence(moth_core::i18n::Lang::English));
        }
        assert_eq!(std::fs::read(dir.join("10_custom.png")).unwrap(), png(600, 900), "the existing cover survives a refused one");
        assert!(std::fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".part")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_picked_file_is_read_with_the_cap_and_the_checks() {
        let dir = scratch("picked");
        let good = dir.join("pick.jpeg");
        std::fs::write(&good, jpeg(600, 900)).unwrap();
        assert_eq!(read_picked(&good).unwrap(), jpeg(600, 900));
        let renamed = dir.join("notes.png");
        std::fs::write(&renamed, b"just text, not a picture").unwrap();
        assert_eq!(read_picked(&renamed).unwrap_err(), Refusal::NotAPicture.sentence(moth_core::i18n::Lang::English));
        let huge = dir.join("huge.png");
        let mut big = png(600, 900);
        big.resize(MAX_PICKED_BYTES + 10, 0);
        std::fs::write(&huge, big).unwrap();
        assert_eq!(read_picked(&huge).unwrap_err(), Refusal::TooLarge.sentence(moth_core::i18n::Lang::English));
        assert_eq!(read_picked(&dir.join("missing.png")).unwrap_err(), "Couldn't open that file.");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_game_without_a_safe_file_name_cannot_have_a_custom_cover() {
        assert!(cover_key("../x").is_err());
        assert_eq!(cover_key("gog:5").unwrap(), "gog_5");
    }

    fn search_stub(titles: &'static [&'static str]) -> crate::stub_http::Stub {
        let origin = Arc::new(Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            if t.starts_with("/api/games") {
                let rows: Vec<String> = titles.iter().enumerate().map(|(i, n)| format!(r#"{{"name":"{n}","slug":"s{i}","year":{},"coverart":"{base}/m/{i}.jpg"}}"#, 2020 + i)).collect();
                return Answer::json(&format!(r#"{{"results":[{}]}}"#, rows.join(",")));
            }
            if t == "/m/1.jpg" { Answer::status(404) } else if t.starts_with("/m/") { Answer::image(jpeg(600, 900)) } else { Answer::status(404) }
        });
        *origin.lock().unwrap() = stub.base.clone();
        stub
    }

    #[test]
    fn the_search_lists_at_most_six_results_with_local_thumbnails_and_skips_broken_ones() {
        let dir = scratch("search");
        let stub = search_stub(&["Hades", "Hades Two", "Hades III", "Hades IV", "Hades V", "Hades VI", "Hades VII", "Hades VIII"]);
        let options = search_options(moth_core::i18n::Lang::English, &dir, "Hades", &Endpoints::for_stub(&stub.base), &HttpFetcher::for_stub(&stub.base), Duration::ZERO, &ticket(&dir, "10", L), &Wiping::default()).unwrap();
        assert_eq!(options.len(), 6);
        assert_eq!(options.iter().map(|o| o.index).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5], "numbers stay contiguous after the broken second result");
        assert_eq!(options[1].title, "Hades III");
        assert!(options.iter().all(|o| o.url.starts_with(&format!("{}/10_try", crate::covers::art_base()))), "{:?}", options[0].url);
        assert!(options[0].meta.contains("2020"));
        assert_eq!(files::read_try(&dir, "10", L, 0).map(|(e, _)| e), Some("jpg".to_string()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_download_the_pick_would_refuse_is_never_offered() {
        let dir = scratch("unpickable");
        let mut headerless = png(600, 900);
        headerless[12..16].copy_from_slice(b"XXXX");
        let body = headerless.clone();
        let origin = Arc::new(Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            if t.starts_with("/api/games") {
                Answer::json(&format!(r#"{{"results":[{{"name":"Hades","slug":"a","year":2020,"coverart":"{base}/m/a.png"}}]}}"#))
            } else {
                Answer::image(body.clone())
            }
        });
        *origin.lock().unwrap() = stub.base.clone();
        assert!(moth_core::art_image::accept_download(&headerless).is_some());
        let options = search_options(moth_core::i18n::Lang::English, &dir, "Hades", &Endpoints::for_stub(&stub.base), &HttpFetcher::for_stub(&stub.base), Duration::ZERO, &ticket(&dir, "10", L), &Wiping::default()).unwrap();
        assert!(options.is_empty());
        assert!(files::read_try(&dir, "10", L, 0).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_steamgriddb_download_the_pick_would_refuse_is_never_offered() {
        fn headerless(_: &str) -> Answer {
            let mut b = png(600, 900);
            b[12..16].copy_from_slice(b"XXXX");
            Answer::image(b)
        }
        let dir = scratch("sgdb-unpickable");
        let mut sample = png(600, 900);
        sample[12..16].copy_from_slice(b"XXXX");
        assert!(moth_core::art_image::accept_download(&sample).is_some());
        let stub = games_stub_with_images(r#"{"success":true,"data":[{"id":7,"name":"Hades"}]}"#, &[(7, 1)], headerless);
        assert!(run_sgdb(&dir, "Hades", &stub).unwrap().is_empty());
        assert!(files::read_try(&dir, "10", G, 0).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_dead_network_says_so_and_an_empty_search_is_an_empty_list() {
        let dir = scratch("search-fail");
        let down = crate::stub_http::serve(|_| (503, "{}".into()));
        let err = search_options(moth_core::i18n::Lang::English, &dir, "Hades", &Endpoints::for_stub(&down.base), &HttpFetcher::for_stub(&down.base), Duration::ZERO, &ticket(&dir, "10", L), &Wiping::default()).unwrap_err();
        assert_eq!(err, cover_view::SEARCH_UNREACHABLE);
        let empty = search_stub(&[]);
        assert!(search_options(moth_core::i18n::Lang::English, &dir, "Hades", &Endpoints::for_stub(&empty.base), &HttpFetcher::for_stub(&empty.base), Duration::ZERO, &ticket(&dir, "10", L), &Wiping::default()).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn without_a_clear_match_the_sgdb_tab_offers_the_first_results_each_labelled_with_its_game() {
        let dir = scratch("sgdb-loose");
        let origin = Arc::new(Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            match t {
                t if t.starts_with("/api/v2/search/autocomplete/") => Answer::json(r#"{"success":true,"data":[{"id":7,"name":"Hades Remastered"},{"id":8,"name":"Hades Classic"}]}"#),
                t if t.starts_with("/api/v2/grids/game/7") => Answer::json(&format!(r#"{{"success":true,"data":[{{"id":1,"url":"{base}/g/a.png","width":600,"height":900,"score":5}}]}}"#)),
                t if t.starts_with("/api/v2/grids/game/8") => Answer::json(&format!(r#"{{"success":true,"data":[{{"id":2,"url":"{base}/g/b.png","width":600,"height":900,"score":5}}]}}"#)),
                t if t.starts_with("/g/") => Answer::image(png(600, 900)),
                _ => Answer::status(404),
            }
        });
        *origin.lock().unwrap() = stub.base.clone();
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        let options = sgdb_options(moth_core::i18n::Lang::English, &dir, "Hadez", &Endpoints::for_stub(&stub.base), &net, Duration::ZERO, &ticket(&dir, "10", G), &Wiping::default()).map(|r| r.1).unwrap();
        assert_eq!(options.iter().map(|o| o.title.as_str()).collect::<Vec<_>>(), ["Hades Remastered", "Hades Classic"]);
        assert_eq!(options.iter().map(|o| o.index).collect::<Vec<_>>(), [0, 1]);
        std::fs::remove_dir_all(&dir).ok();
    }

    fn grid_rows(base: &str, game: u32, count: u32) -> String {
        let rows: Vec<String> = (0..count).map(|i| format!(r#"{{"id":{i},"url":"{base}/g/{game}-{i}.png","width":600,"height":900,"score":{}}}"#, 100 - i)).collect();
        format!(r#"{{"success":true,"data":[{}]}}"#, rows.join(","))
    }

    fn games_stub(autocomplete: &'static str, grids: &'static [(u32, u32)]) -> crate::stub_http::Stub {
        games_stub_with_images(autocomplete, grids, |_| Answer::image(png(600, 900)))
    }

    fn games_stub_with_images(autocomplete: &'static str, grids: &'static [(u32, u32)], image: fn(&str) -> Answer) -> crate::stub_http::Stub {
        let origin = Arc::new(Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            if t.starts_with("/api/v2/search/autocomplete/") {
                return Answer::json(autocomplete);
            }
            if let Some(id) = t.strip_prefix("/api/v2/grids/game/") {
                let id: u32 = id.split('?').next().unwrap_or("").parse().unwrap_or(0);
                return match grids.iter().find(|(g, _)| *g == id) {
                    Some((_, count)) => Answer::json(&grid_rows(&base, id, *count)),
                    None => Answer::json(r#"{"success":true,"data":[]}"#),
                };
            }
            if t.starts_with("/g/") { image(t) } else { Answer::status(404) }
        });
        *origin.lock().unwrap() = stub.base.clone();
        stub
    }

    fn run_sgdb(dir: &Path, name: &str, stub: &crate::stub_http::Stub) -> Result<Vec<CoverOption>, String> {
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        sgdb_options(moth_core::i18n::Lang::English, dir, name, &Endpoints::for_stub(&stub.base), &net, Duration::ZERO, &ticket(dir, "10", G), &Wiping::default()).map(|r| r.1)
    }

    #[test]
    fn a_game_with_many_covers_cannot_starve_the_others_and_gets_the_slots_they_leave() {
        let dir = scratch("sgdb-share");
        let stub = games_stub(r#"{"success":true,"data":[{"id":7,"name":"Alpha One"},{"id":8,"name":"Alpha Two"}]}"#, &[(7, 8), (8, 1)]);
        let options = run_sgdb(&dir, "Alphx", &stub).unwrap();
        let titles: Vec<&str> = options.iter().map(|o| o.title.as_str()).collect();
        assert_eq!(titles, ["Alpha One", "Alpha Two", "Alpha One", "Alpha One", "Alpha One", "Alpha One"]);
        assert_eq!(options.iter().map(|o| o.index).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_sgdb_picker_makes_at_most_ten_downloads_even_when_every_cover_is_unusable() {
        let dir = scratch("sgdb-ten");
        let stub = games_stub_with_images(r#"{"success":true,"data":[{"id":1,"name":"Aa"},{"id":2,"name":"Bb"},{"id":3,"name":"Cc"}]}"#, &[(1, 5), (2, 5), (3, 5)], |_| Answer::status(404));
        assert!(run_sgdb(&dir, "Zzzz", &stub).unwrap().is_empty());
        assert_eq!(stub.requests().iter().filter(|r| r.contains("/g/")).count(), 10);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn slots_a_game_leaves_unused_go_to_the_games_that_have_covers() {
        let dir = scratch("sgdb-leftover");
        let stub = games_stub(r#"{"success":true,"data":[{"id":7,"name":"Hades Remastered"},{"id":8,"name":"Hades Classic"}]}"#, &[(7, 1), (8, 8)]);
        let options = run_sgdb(&dir, "Hadez", &stub).unwrap();
        let titles: Vec<&str> = options.iter().map(|o| o.title.as_str()).collect();
        assert_eq!(titles, ["Hades Remastered", "Hades Classic", "Hades Classic", "Hades Classic", "Hades Classic", "Hades Classic"]);
        assert_eq!(options.iter().map(|o| o.index).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_failed_thumbnail_of_one_game_does_not_stop_the_next_games_covers() {
        let dir = scratch("sgdb-thumb");
        let stub = games_stub_with_images(r#"{"success":true,"data":[{"id":7,"name":"Hades Remastered"},{"id":8,"name":"Hades Classic"}]}"#, &[(7, 2), (8, 2)], |t| if t.starts_with("/g/7-") { Answer::status(503) } else { Answer::image(png(600, 900)) });
        let options = run_sgdb(&dir, "Hadez", &stub).unwrap();
        assert_eq!(options.iter().map(|o| o.title.as_str()).collect::<Vec<_>>(), ["Hades Classic", "Hades Classic"]);
        assert_eq!(options.iter().map(|o| o.index).collect::<Vec<_>>(), [0, 1]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn two_results_with_the_same_name_are_no_clear_match() {
        let dir = scratch("sgdb-tie");
        let stub = games_stub(r#"{"success":true,"data":[{"id":7,"name":"Hades"},{"id":8,"name":"Hades"}]}"#, &[(7, 1), (8, 1)]);
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        let (clear, options) = sgdb_options(moth_core::i18n::Lang::English, &dir, "Hades", &Endpoints::for_stub(&stub.base), &net, Duration::ZERO, &ticket(&dir, "10", G), &Wiping::default()).unwrap();
        assert!(!clear);
        assert_eq!(options.len(), 2);
        assert!(cover_view::sgdb_search_view(moth_core::i18n::Lang::English, "Hades", clear, options).body.contains("closest results"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_clear_match_uses_only_that_game_and_never_asks_for_the_others() {
        let dir = scratch("sgdb-clear");
        let stub = games_stub(r#"{"success":true,"data":[{"id":8,"name":"Hades II"},{"id":7,"name":"Hades"}]}"#, &[(7, 8), (8, 8)]);
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        let (clear, options) = sgdb_options(moth_core::i18n::Lang::English, &dir, "Hades", &Endpoints::for_stub(&stub.base), &net, Duration::ZERO, &ticket(&dir, "10", G), &Wiping::default()).unwrap();
        assert!(clear);
        assert_eq!(options.len(), PICKER_SLOTS);
        assert!(options.iter().all(|o| o.title == "Hades"));
        assert!(stub.requests().iter().all(|r| !r.contains("/grids/game/8")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_the_first_three_results_are_asked_for_covers() {
        let dir = scratch("sgdb-cap");
        let stub = games_stub(r#"{"success":true,"data":[{"id":1,"name":"Aa"},{"id":2,"name":"Bb"},{"id":3,"name":"Cc"},{"id":4,"name":"Dd"}]}"#, &[(1, 1), (2, 1), (3, 1), (4, 1)]);
        let options = run_sgdb(&dir, "Zzzz", &stub).unwrap();
        assert_eq!(options.len(), 3);
        assert!(stub.requests().iter().all(|r| !r.contains("/grids/game/4")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_failed_grids_answer_stops_the_calls_and_keeps_earlier_lists() {
        let dir = scratch("sgdb-budget");
        let origin = Arc::new(Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            if t.starts_with("/api/v2/search/autocomplete/") {
                return Answer::json(r#"{"success":true,"data":[{"id":1,"name":"Aa"},{"id":2,"name":"Bb"},{"id":3,"name":"Cc"}]}"#);
            }
            if t.starts_with("/api/v2/grids/game/1") {
                return Answer::json(&grid_rows(&base, 1, 3));
            }
            if t.starts_with("/api/v2/grids/game/2") {
                return Answer::status(503);
            }
            if t.starts_with("/g/") { Answer::image(png(600, 900)) } else { Answer::status(404) }
        });
        *origin.lock().unwrap() = stub.base.clone();
        let options = run_sgdb(&dir, "Zzzz", &stub).unwrap();
        assert_eq!(options.len(), 3, "the first game's list, kept and downloaded after the second game's answer failed");
        assert!(stub.requests().iter().all(|r| !r.contains("/grids/game/3")));

        let down = serve_raw(|t| if t.starts_with("/api/v2/search/autocomplete/") { Answer::json(r#"{"success":true,"data":[{"id":1,"name":"Aa"}]}"#) } else { Answer::status(503) });
        assert_eq!(run_sgdb(&dir, "Aa", &down).unwrap_err(), cover_view::SGDB_UNREACHABLE);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sgdb_options_carry_the_release_year() {
        let dir = scratch("sgdb-year");
        let stub = games_stub(r#"{"success":true,"data":[{"id":7,"name":"Hades","release_date":1600387200}]}"#, &[(7, 1)]);
        let options = run_sgdb(&dir, "Hades", &stub).unwrap();
        assert!(options[0].meta.contains("2020"), "{}", options[0].meta);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_sgdb_tab_lists_the_matched_games_covers_and_skips_wide_ones() {
        let dir = scratch("sgdb");
        let origin = Arc::new(Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            match t {
                t if t.starts_with("/api/v2/search/autocomplete/") => Answer::json(r#"{"success":true,"data":[{"id":7,"name":"Hades"}]}"#),
                t if t.starts_with("/api/v2/grids/game/") => Answer::json(&format!(
                    r#"{{"success":true,"data":[{{"id":1,"url":"{base}/g/wide.png","width":600,"height":900,"score":9}},{{"id":2,"url":"{base}/g/a.png","width":600,"height":900,"score":5}},{{"id":3,"url":"{base}/g/b.png","width":600,"height":900,"score":4}}]}}"#
                )),
                "/g/wide.png" => Answer::image(png(920, 430)),
                t if t.starts_with("/g/") => Answer::image(png(600, 900)),
                _ => Answer::status(404),
            }
        });
        *origin.lock().unwrap() = stub.base.clone();
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        let options = sgdb_options(moth_core::i18n::Lang::English, &dir, "Hades", &Endpoints::for_stub(&stub.base), &net, Duration::ZERO, &ticket(&dir, "10", G), &Wiping::default()).map(|r| r.1).unwrap();
        assert_eq!(options.iter().map(|o| o.index).collect::<Vec<_>>(), [0, 1]);
        assert!(options.iter().all(|o| o.title == "Hades" && !o.wide && o.url.starts_with(&format!("{}/10_sgdbtry", crate::covers::art_base()))));
        assert!(files::read_try(&dir, "10", G, 1).is_some());
        let heads = stub.heads();
        assert!(heads.iter().any(|h| h.contains("/api/v2/")));
        for head in &heads {
            let bearer = head.to_lowercase().contains("authorization: bearer");
            assert_eq!(bearer, head.contains("/api/v2/"), "only API calls carry the key: {head}");
        }
        assert!(heads.iter().any(|h| h.contains("/g/wide.png")), "the wide picture was downloaded and then judged by its real shape");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_sgdb_tab_names_a_refused_key() {
        let dir = scratch("sgdb-401");
        let stub = serve_raw(|_| Answer::status(401));
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        assert_eq!(sgdb_options(moth_core::i18n::Lang::English, &dir, "Hades", &Endpoints::for_stub(&stub.base), &net, Duration::ZERO, &ticket(&dir, "10", G), &Wiping::default()).map(|r| r.1).unwrap_err(), cover_view::SGDB_KEY_REJECTED);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_superseded_search_is_an_error_and_stores_nothing_and_leaves_the_newer_ones_pictures() {
        let dir = scratch("superseded");
        let stub = search_stub(&["Hades", "Hades Two"]);
        let searches = CoverSearches::default();
        let old = searches.begin(&dir, "10", L);
        let new = searches.begin(&dir, "10", L);
        let ep = Endpoints::for_stub(&stub.base);
        let net = HttpFetcher::for_stub(&stub.base);
        let wiping = Wiping::default();
        assert_eq!(search_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &net, Duration::ZERO, &old, &wiping).unwrap_err(), SUPERSEDED);
        assert!(files::read_try(&dir, "10", L, 0).is_none());
        assert_eq!(search_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &net, Duration::ZERO, &new, &wiping).unwrap().len(), 1);
        assert_eq!(search_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &net, Duration::ZERO, &old, &wiping).unwrap_err(), SUPERSEDED);
        assert!(files::read_try(&dir, "10", L, 0).is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_wipe_stops_a_search_before_any_request_or_folder_or_file() {
        let dir = scratch("search-wipe");
        let art = dir.join("art");
        let stub = search_stub(&["Hades"]);
        let wiping = Wiping::default();
        wiping.begin();
        let ep = Endpoints::for_stub(&stub.base);
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        assert_eq!(search_options(moth_core::i18n::Lang::English, &art, "Hades", &ep, &net, Duration::ZERO, &ticket(&art, "10", L), &wiping).unwrap_err(), "Moth is deleting its data, so this was stopped.");
        assert!(sgdb_options(moth_core::i18n::Lang::English, &art, "Hades", &ep, &net, Duration::ZERO, &ticket(&art, "10", G), &wiping).map(|r| r.1).is_err());
        assert_eq!(sgdb_key_or_reason(&dir, &wiping).unwrap_err(), "Moth is deleting its data, so this was stopped.");
        assert!(stub.requests().is_empty() && !art.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A stub for both pickers that runs `on_image` on its first image request; its own base address is filled in once it binds.
    fn picker_stub(on_image: impl Fn() + Send + Sync + 'static) -> crate::stub_http::Stub {
        let origin = Arc::new(Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            match t {
                t if t.starts_with("/api/games") => Answer::json(&format!(r#"{{"results":[{{"name":"Hades","slug":"h","coverart":"{base}/m/0.jpg"}}]}}"#)),
                t if t.starts_with("/api/v2/search/autocomplete/") => Answer::json(r#"{"success":true,"data":[{"id":7,"name":"Hades"}]}"#),
                t if t.starts_with("/api/v2/grids/game/") => Answer::json(&format!(r#"{{"success":true,"data":[{{"id":1,"url":"{base}/m/0.jpg","width":600,"height":900,"score":1}}]}}"#)),
                "/m/0.jpg" => {
                    on_image();
                    Answer::image(jpeg(600, 900))
                }
                _ => Answer::status(404),
            }
        });
        *origin.lock().unwrap() = stub.base.clone();
        stub
    }

    fn no_files(dir: &Path) -> bool {
        std::fs::read_dir(dir).map(|mut d| d.next().is_none()).unwrap_or(true)
    }

    #[test]
    fn a_search_superseded_while_it_runs_ends_with_the_newer_message_and_leaves_no_files() {
        for source in [L, G] {
            let dir = scratch("superseded-midway");
            let searches = CoverSearches::default();
            let (inner, art) = (searches.clone(), dir.clone());
            let stub = picker_stub(move || {
                inner.begin(&art, "10", source);
            });
            let (ep, net, wiping) = (Endpoints::for_stub(&stub.base), HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into())), Wiping::default());
            let first = searches.begin(&dir, "10", source);
            let result = match source {
                PickerSource::Lutris => search_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &net, Duration::ZERO, &first, &wiping),
                PickerSource::Sgdb => sgdb_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &net, Duration::ZERO, &first, &wiping).map(|r| r.1),
            };
            assert_eq!(result.unwrap_err(), SUPERSEDED);
            assert!(no_files(&dir), "{:?}", std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>());
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn a_wipe_that_begins_during_a_search_stops_it_after_the_request_in_flight() {
        for source in [L, G] {
            let dir = scratch("wipe-midway");
            let art = dir.join("art");
            let wiping = Wiping::default();
            let inner = wiping.clone();
            let stub = serve_raw(move |_| {
                inner.begin();
                Answer::json(r#"{"success":true,"data":[{"id":7,"name":"Hades"}],"results":[{"name":"Hades","slug":"h","coverart":"http://127.0.0.1:9/m.jpg"}]}"#)
            });
            let (ep, net) = (Endpoints::for_stub(&stub.base), HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into())));
            let result = match source {
                PickerSource::Lutris => search_options(moth_core::i18n::Lang::English, &art, "Hades", &ep, &net, Duration::ZERO, &ticket(&art, "10", source), &wiping),
                PickerSource::Sgdb => sgdb_options(moth_core::i18n::Lang::English, &art, "Hades", &ep, &net, Duration::ZERO, &ticket(&art, "10", source), &wiping).map(|r| r.1),
            };
            assert_eq!(result.unwrap_err(), "Moth is deleting its data, so this was stopped.");
            assert_eq!(stub.requests().len(), 1);
            assert!(!art.exists());
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn cancelling_stops_a_running_search_in_either_source_and_removes_both_sources_pictures() {
        let dir = scratch("cancel");
        let stub = search_stub(&["Hades"]);
        let searches = CoverSearches::default();
        let (ep, net, wiping) = (Endpoints::for_stub(&stub.base), HttpFetcher::for_stub(&stub.base), Wiping::default());
        let lutris = searches.begin(&dir, "10", L);
        let sgdb = searches.begin(&dir, "10", G);
        files::store_try(&dir, "10", L, 0, "png", &png(600, 900)).unwrap();
        files::store_try(&dir, "10", G, 0, "png", &png(600, 900)).unwrap();
        files::store_try(&dir, "11", L, 0, "png", &png(600, 900)).unwrap();
        searches.cancel(&dir, "10");
        assert!(!lutris.is_current() && !sgdb.is_current());
        assert!(files::read_try(&dir, "10", L, 0).is_none() && files::read_try(&dir, "10", G, 0).is_none() && files::read_try(&dir, "11", L, 0).is_some(), "only that game's pictures go");
        assert_eq!(search_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &net, Duration::ZERO, &lutris, &wiping).unwrap_err(), SUPERSEDED);
        assert!(searches.begin(&dir, "10", L).is_current(), "a search started after the cancel works");
        searches.cancel(&dir, "12");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_sgdb_tab_says_so_when_unreachable_and_is_empty_for_an_unknown_game() {
        let dir = scratch("sgdb-fail");
        let down = crate::stub_http::serve(|_| (503, "{}".into()));
        let net = HttpFetcher::for_stub(&down.base).with_sgdb_key(Some("k".into()));
        assert_eq!(sgdb_options(moth_core::i18n::Lang::English, &dir, "Hades", &Endpoints::for_stub(&down.base), &net, Duration::ZERO, &ticket(&dir, "10", G), &Wiping::default()).map(|r| r.1).unwrap_err(), cover_view::SGDB_UNREACHABLE);
        let none = crate::stub_http::serve(|_| (200, r#"{"success":true,"data":[]}"#.into()));
        let net = HttpFetcher::for_stub(&none.base).with_sgdb_key(Some("k".into()));
        assert!(sgdb_options(moth_core::i18n::Lang::English, &dir, "Hades", &Endpoints::for_stub(&none.base), &net, Duration::ZERO, &ticket(&dir, "10", G), &Wiping::default()).map(|r| r.1).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_picker_whose_every_picture_failed_to_download_says_unreachable_but_a_404_is_just_empty() {
        for (status, unreachable) in [(503u16, true), (404, false)] {
            let dir = scratch("pictures-down");
            let origin = Arc::new(Mutex::new(String::new()));
            let seen = origin.clone();
            let stub = serve_raw(move |t| {
                let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
                match t {
                    t if t.starts_with("/api/games") => Answer::json(&format!(r#"{{"results":[{{"name":"Hades","slug":"s","year":2020,"coverart":"{base}/m/0.jpg"}}]}}"#)),
                    t if t.starts_with("/api/v2/search/autocomplete/") => Answer::json(r#"{"success":true,"data":[{"id":7,"name":"Hades"}]}"#),
                    t if t.starts_with("/api/v2/grids/game/") => Answer::json(&format!(r#"{{"success":true,"data":[{{"id":1,"url":"{base}/g/a.png","width":600,"height":900,"score":5}}]}}"#)),
                    _ => Answer::status(status),
                }
            });
            *origin.lock().unwrap() = stub.base.clone();
            let (ep, wiping) = (Endpoints::for_stub(&stub.base), Wiping::default());
            let lutris = search_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &HttpFetcher::for_stub(&stub.base), Duration::ZERO, &ticket(&dir, "10", L), &wiping);
            let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
            let sgdb = sgdb_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &net, Duration::ZERO, &ticket(&dir, "10", G), &wiping).map(|r| r.1);
            if unreachable {
                assert_eq!(lutris.unwrap_err(), cover_view::SEARCH_UNREACHABLE);
                assert_eq!(sgdb.unwrap_err(), cover_view::SGDB_UNREACHABLE);
            } else {
                assert!(lutris.unwrap().is_empty() && sgdb.unwrap().is_empty());
            }
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn a_picker_whose_every_thumbnail_failed_to_save_says_so_instead_of_no_covers() {
        let dir = scratch("save-fails");
        let stub = search_stub(&["Hades"]);
        let sgdb_stub = games_stub(r#"{"success":true,"data":[{"id":7,"name":"Hades"}]}"#, &[(7, 1)]);
        let (ep, net) = (Endpoints::for_stub(&stub.base), HttpFetcher::for_stub(&stub.base));
        let (sep, snet) = (Endpoints::for_stub(&sgdb_stub.base), HttpFetcher::for_stub(&sgdb_stub.base).with_sgdb_key(Some("k".into())));
        search_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &net, Duration::ZERO, &ticket(&dir, "10", L), &Wiping::default()).unwrap();
        sgdb_options(moth_core::i18n::Lang::English, &dir, "Hades", &sep, &snet, Duration::ZERO, &ticket(&dir, "10", G), &Wiping::default()).unwrap();
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            std::fs::remove_file(&path).unwrap();
            std::fs::create_dir(&path).unwrap();
        }
        let lutris = search_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &net, Duration::ZERO, &ticket(&dir, "10", L), &Wiping::default());
        let sgdb = sgdb_options(moth_core::i18n::Lang::English, &dir, "Hades", &sep, &snet, Duration::ZERO, &ticket(&dir, "10", G), &Wiping::default()).map(|r| r.1);
        assert_eq!(lutris.unwrap_err(), SAVE_FAILED);
        assert_eq!(sgdb.unwrap_err(), SAVE_FAILED);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_download_that_worked_but_could_not_be_saved_outranks_a_failed_one_elsewhere() {
        let dir = scratch("save-fails-and-503");
        let origin = Arc::new(Mutex::new(String::new()));
        let seen = origin.clone();
        let stub = serve_raw(move |t| {
            let base = seen.lock().map(|o| o.clone()).unwrap_or_default();
            match t {
                t if t.starts_with("/api/games") => Answer::json(&format!(r#"{{"results":[{{"name":"Hades","slug":"a","year":2020,"coverart":"{base}/m/ok.jpg"}},{{"name":"Hades Two","slug":"b","year":2021,"coverart":"{base}/m/down.jpg"}}]}}"#)),
                t if t.starts_with("/api/v2/search/autocomplete/") => Answer::json(r#"{"success":true,"data":[{"id":7,"name":"Hades"}]}"#),
                t if t.starts_with("/api/v2/grids/game/") => Answer::json(&format!(r#"{{"success":true,"data":[{{"id":1,"url":"{base}/g/ok.png","width":600,"height":900,"score":5}},{{"id":2,"url":"{base}/g/down.png","width":600,"height":900,"score":4}}]}}"#)),
                "/m/ok.jpg" => Answer::image(jpeg(600, 900)),
                "/g/ok.png" => Answer::image(png(600, 900)),
                _ => Answer::status(503),
            }
        });
        *origin.lock().unwrap() = stub.base.clone();
        std::fs::create_dir_all(dir.join("10_try0.jpg")).unwrap();
        std::fs::create_dir_all(dir.join("10_sgdbtry0.png")).unwrap();
        let ep = Endpoints::for_stub(&stub.base);
        let lutris = search_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &HttpFetcher::for_stub(&stub.base), Duration::ZERO, &ticket(&dir, "10", L), &Wiping::default());
        let net = HttpFetcher::for_stub(&stub.base).with_sgdb_key(Some("k".into()));
        let sgdb = sgdb_options(moth_core::i18n::Lang::English, &dir, "Hades", &ep, &net, Duration::ZERO, &ticket(&dir, "10", G), &Wiping::default()).map(|r| r.1);
        assert_eq!(lutris.unwrap_err(), SAVE_FAILED);
        assert_eq!(sgdb.unwrap_err(), SAVE_FAILED);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_store_step_for_an_unknown_game_is_refused_before_any_write() {
        let dir = scratch("store-unknown");
        let state = AppState { data_dir: dir.clone(), repo_root: dir.clone() };
        let wiping = Wiping::default();
        assert_eq!(store_picked(moth_core::i18n::Lang::English, &state, &wiping, "made-up", &png(600, 900)).unwrap_err(), "That game isn't in your Library.");
        assert!(!art_dir(&state).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn choosing_a_search_result_copies_it_as_the_custom_cover_and_clears_the_thumbnails() {
        let dir = scratch("choose");
        let stub = search_stub(&["Hades"]);
        let searches = CoverSearches::default();
        let (lutris, sgdb) = (searches.begin(&dir, "10", L), searches.begin(&dir, "10", G));
        search_options(moth_core::i18n::Lang::English, &dir, "Hades", &Endpoints::for_stub(&stub.base), &HttpFetcher::for_stub(&stub.base), Duration::ZERO, &lutris, &Wiping::default()).unwrap();
        assert!(sgdb.store(&Wiping::default(), &dir, 0, "png", &png(600, 900)).is_some());
        let before = choose(moth_core::i18n::Lang::English, &searches, &dir, "10", L, 0).unwrap();
        assert!(!lutris.is_current() && !sgdb.is_current());
        assert!(sgdb.store(&Wiping::default(), &dir, 0, "png", &png(600, 900)).is_none(), "a ticket taken before the pick can no longer store");
        assert_eq!(std::fs::read(dir.join("10_custom.jpg")).unwrap(), jpeg(600, 900));
        assert!(files::read_try(&dir, "10", L, 0).is_none() && files::read_try(&dir, "10", G, 0).is_none());
        assert_eq!(choose(moth_core::i18n::Lang::English, &searches, &dir, "10", L, 0).unwrap_err(), cover_view::PICTURE_GONE);
        restore_custom(&dir, "10", &before).unwrap();
        assert!(!dir.join("10_custom.jpg").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn choosing_reads_only_the_named_sources_slot() {
        let dir = scratch("choose-source");
        let searches = CoverSearches::default();
        files::store_try(&dir, "10", L, 0, "jpg", &jpeg(600, 900)).unwrap();
        files::store_try(&dir, "10", G, 0, "png", &png(600, 900)).unwrap();
        choose(moth_core::i18n::Lang::English, &searches, &dir, "10", L, 0).unwrap();
        assert!(dir.join("10_custom.jpg").exists() && !dir.join("10_custom.png").exists());
        files::store_try(&dir, "10", L, 1, "jpg", &jpeg(600, 900)).unwrap();
        assert!(choose(moth_core::i18n::Lang::English, &searches, &dir, "10", G, 1).is_err(), "SteamGridDB has nothing in slot 1 even though lutris.net does");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn undo_through_the_undo_store_restores_the_previous_cover() {
        let dir = scratch("undo-entry");
        set_custom(moth_core::i18n::Lang::English, &dir, "10", &png(600, 900)).unwrap();
        let before = set_custom(moth_core::i18n::Lang::English, &dir, "10", &jpeg(600, 900)).unwrap();
        let undo = UndoStore::default();
        let token = undo.push(UndoEntry::Cover { art_dir: dir.clone(), key: "10".into(), before });
        let mut conn = crate::db::open(Path::new(":memory:")).unwrap();
        crate::undo::apply(&mut conn, undo.take(&token).unwrap()).unwrap();
        assert_eq!(std::fs::read(dir.join("10_custom.png")).unwrap(), png(600, 900));
        assert!(!dir.join("10_custom.jpg").exists());
        assert!(undo.take(&token).is_none(), "an undo token works once");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_picture_gone_sentence_is_the_same_in_rust_the_catalogue_and_the_fixture() {
        for (name, text) in [
            ("the German views catalogue", include_str!("../../moth-core/src/i18n/catalogues/views/de.json")),
            ("fixtureCovers.ts", include_str!("../../app/src/api/fixtureCovers.ts")),
        ] {
            assert!(text.contains(moth_core::cover_view::PICTURE_GONE), "{name} must contain the cover_view::PICTURE_GONE sentence");
        }
    }
}
