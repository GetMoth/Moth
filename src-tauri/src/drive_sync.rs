use crate::ipc::IpcResult;
use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, ensure, Context, Result};
use moth_core::events::chunk::{chunk_name, open, parse_chunk_name, seal, SyncKey, MAX_CHUNK_BYTES, NONCE_LEN};
use moth_core::events::DeviceId;
use rusqlite::Connection;
use serde::Deserialize;
use tauri::{Manager, State};

use crate::commands::AppState;
use crate::device_sync::{begin, guard_own_id, repair_stream, Mend, exported_up_to, import_chunks, out_key, finish, load_or_create_key, pending_events, random_bytes, record_export, Report, at};
use moth_core::sync_compat::{self, SyncLevel};
use moth_core::sync_failure::{SyncReason, SyncStep};
use crate::loopback::{b64url, pkce};
use crate::{secrets, session_events};

const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";
const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
const DRIVE: &str = "https://www.googleapis.com/drive/v3/files";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
const OUT_KEY: &str = "sync_out_drive";
const EVERY: Duration = Duration::from_secs(120);
pub const ENABLED: bool = cfg!(feature = "google-drive");

const SIGN_IN_WAIT: Duration = Duration::from_secs(180);
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct Client {
    client_id: String,
    client_secret: Option<String>,
}

/// Where the OAuth client file may be: the data folder's copy, and in a debug build also the one beside the source.
fn client_paths(data_dir: &Path, release: bool) -> Vec<PathBuf> {
    let mut paths = vec![data_dir.join("google_client.json")];
    if !release {
        paths.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("google_client.json"));
    }
    paths
}

/// The OAuth client Moth signs in with.
fn load_client(data_dir: &Path) -> Result<Client> {
    let path = client_paths(data_dir, !cfg!(debug_assertions)).into_iter().find(|p| p.is_file()).ok_or_else(|| anyhow!("Google Drive is not set up in this build"))?;
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?).context("google_client.json is not valid JSON")?;
    let inner = value.get("installed").unwrap_or(&value).clone();
    let client: Client = serde_json::from_value(inner).context("google_client.json needs a client_id")?;
    ensure!(client.client_id.ends_with(".apps.googleusercontent.com"), "google_client.json has no real client_id");
    Ok(client)
}

fn token_path(data_dir: &Path) -> PathBuf {
    data_dir.join("google_token")
}

fn authorize_url(client_id: &str, redirect: &str, state: &str, challenge: &str) -> Result<String> {
    let mut url = reqwest::Url::parse(AUTH_URL)?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect)
        .append_pair("response_type", "code")
        .append_pair("scope", SCOPE)
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent");
    Ok(url.into())
}

/// What the browser sent to the loopback address (`loopback::code_from_request`, as Google's).
#[cfg(test)]
fn code_from_request(head: &str, state: &str) -> Option<Result<String>> {
    crate::loopback::code_from_request(head, state, "Google")
}

fn wait_for_code(lang: moth_core::i18n::Lang, listener: &TcpListener, state: &str) -> Result<String> {
    let (ok, not_ours) = (moth_core::i18n::tr(lang, "Moth is connected to Google Drive. You can close this tab."), moth_core::i18n::tr(lang, "Moth did not get a sign-in here."));
    let pages = crate::loopback::Pages { ok: &ok, not_ours: &not_ours };
    crate::loopback::wait_for_code(listener, state, "Google", &pages, SIGN_IN_WAIT, &|| false)
}

fn http() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder().timeout(TIMEOUT).redirect(reqwest::redirect::Policy::none()).build()?)
}

fn failed(what: &str, e: reqwest::Error) -> anyhow::Error {
    anyhow!("{what}: {}", if e.is_timeout() { "timed out" } else if e.is_connect() { "cannot reach Google" } else { "request failed" })
}

#[derive(Deserialize)]
struct TokenReply {
    access_token: String,
    refresh_token: Option<String>,
    scope: Option<String>,
}

fn token_call(client: &Client, form: &[(&str, &str)]) -> Result<TokenReply> {
    let mut fields = form.to_vec();
    fields.push(("client_id", &client.client_id));
    if let Some(secret) = &client.client_secret {
        fields.push(("client_secret", secret));
    }
    let reply = http()?.post(TOKEN_URL).form(&fields).send().map_err(|e| failed("Google sign-in", e))?;
    let status = reply.status();
    if !status.is_success() {
        bail!("Google sign-in was refused ({})", status.as_u16());
    }
    crate::bounded::json(reply, crate::bounded::SIGN_IN).map_err(|_| anyhow!("Google sign-in gave an unreadable answer"))
}

/// Signs in through the browser and keeps the refresh token; blocks until the person finishes or time runs out.
pub fn connect_account(lang: moth_core::i18n::Lang, data_dir: &Path, wiping: &crate::wiping::Wiping) -> Result<()> {
    ensure!(ENABLED, "Google Drive is not part of this build");
    let client = load_client(data_dir)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let (verifier, challenge) = pkce();
    let state = b64url(&random_bytes::<16>());
    crate::outer_env::open_url(&authorize_url(&client.client_id, &redirect, &state, &challenge)?).map_err(|e| anyhow!("cannot open the browser: {e}"))?;
    let code = wait_for_code(lang, &listener, &state)?;
    let reply = token_call(&client, &[("grant_type", "authorization_code"), ("code", &code), ("code_verifier", &verifier), ("redirect_uri", &redirect)])?;
    ensure!(reply.scope.as_deref().is_some_and(|s| s.split(' ').any(|p| p == SCOPE)), "Google Drive access was not granted");
    let refresh = reply.refresh_token.ok_or_else(|| anyhow!("Google gave no long-lived sign-in"))?;
    save_refresh_token(data_dir, wiping, &refresh)
}

/// The sign-in can outlast a Delete all data, so the flag is checked again before the token is stored.
fn save_refresh_token(data_dir: &Path, wiping: &crate::wiping::Wiping, refresh: &str) -> Result<()> {
    wiping.check().map_err(|e| anyhow!(e))?;
    secrets::save(&token_path(data_dir), refresh.as_bytes())
}

pub fn connected(data_dir: &Path) -> bool {
    secrets::exists(&token_path(data_dir))
}

pub fn token_state(data_dir: &Path) -> moth_core::secrets::SecretState {
    secrets::state(&token_path(data_dir))
}

/// The saved sign-in, for a caller that wants to revoke it after the file is gone.
pub fn saved_token(data_dir: &Path) -> Option<String> {
    secrets::load_text(&token_path(data_dir)).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// Asks Google to end the sign-in; best effort, since the device may be offline.
pub fn revoke(token: &str) {
    if let Ok(client) = http() {
        let _ = client.post(REVOKE_URL).form(&[("token", token)]).send();
    }
}

/// Forgets the sign-in on this device and asks Google to revoke it.
pub fn disconnect_account(data_dir: &Path) -> Result<()> {
    if let Some(token) = saved_token(data_dir) {
        revoke(&token);
    }
    secrets::remove(&token_path(data_dir))
}

fn access_token(data_dir: &Path) -> Result<String> {
    let client = load_client(data_dir)?;
    let refresh = secrets::load(&token_path(data_dir))?.and_then(|b| String::from_utf8(b).ok()).ok_or_else(|| anyhow!("not signed in to Google Drive"))?;
    token_call(&client, &[("grant_type", "refresh_token"), ("refresh_token", refresh.trim())]).map(|r| r.access_token)
}

/// One chunk file in the app's Drive folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    /// The file's size in bytes, when Drive says.
    pub size: Option<u64>,
}

/// What a pass needs from Drive; the real one is `Google`, tests use a map.
pub trait Store {
    fn list(&self) -> Result<Vec<Entry>>;
    fn download(&self, id: &str) -> Result<Vec<u8>>;
    fn upload(&self, name: &str, bytes: &[u8]) -> Result<()>;
    /// Removes one file by id; a file that is already gone counts as removed.
    fn delete(&self, id: &str) -> Result<()>;
}

pub fn file_name(device: &DeviceId, first: u64, last: u64) -> String {
    format!("{}.{}", device.as_str(), chunk_name(first, last))
}

pub fn parse_file_name(name: &str) -> Option<(DeviceId, u64, u64)> {
    let (device, rest) = name.split_once('.')?;
    let (first, last) = parse_chunk_name(rest)?;
    Some((DeviceId::new(device).ok()?, first, last))
}

pub struct Google {
    token: String,
    http: reqwest::blocking::Client,
}

impl Google {
    pub fn new(data_dir: &Path) -> Result<Self> {
        Ok(Self { token: access_token(data_dir)?, http: http()? })
    }

    fn get(&self, url: &str, query: &[(&str, &str)]) -> Result<reqwest::blocking::Response> {
        let reply = self.http.get(url).bearer_auth(&self.token).query(query).send().map_err(|e| failed("Google Drive", e))?;
        ensure!(reply.status().is_success(), "Google Drive answered {}", reply.status().as_u16());
        Ok(reply)
    }
}

#[derive(Deserialize)]
struct Page {
    #[serde(rename = "nextPageToken")]
    next: Option<String>,
    files: Vec<File>,
}

#[derive(Deserialize)]
struct File {
    id: String,
    name: String,
    size: Option<String>,
}

impl Store for Google {
    fn list(&self) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut query = vec![("spaces", "appDataFolder"), ("pageSize", "1000"), ("fields", "nextPageToken,files(id,name,size)")];
            if let Some(t) = &token {
                query.push(("pageToken", t));
            }
            let page: Page = crate::bounded::json(self.get(DRIVE, &query)?, MAX_CHUNK_BYTES as u64).map_err(|_| anyhow!("Google Drive gave an unreadable list"))?;
            out.extend(page.files.into_iter().filter(|f| f.size.as_deref().and_then(|s| s.parse::<usize>().ok()).is_some_and(|n| n <= MAX_CHUNK_BYTES)).map(|f| Entry { size: f.size.as_deref().and_then(|s| s.parse().ok()), id: f.id, name: f.name }));
            match page.next {
                Some(next) => token = Some(next),
                None => return Ok(out),
            }
        }
    }

    fn download(&self, id: &str) -> Result<Vec<u8>> {
        ensure!(good_id(id), "bad file id");
        let mut bytes = Vec::new();
        self.get(&format!("{DRIVE}/{id}"), &[("alt", "media")])?.take(MAX_CHUNK_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    fn upload(&self, name: &str, bytes: &[u8]) -> Result<()> {
        let boundary = b64url(&random_bytes::<12>());
        let meta = serde_json::json!({"name": name, "parents": ["appDataFolder"]});
        let mut body = format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--").as_bytes());
        let reply = self
            .http
            .post(UPLOAD)
            .bearer_auth(&self.token)
            .query(&[("uploadType", "multipart")])
            .header("Content-Type", format!("multipart/related; boundary={boundary}"))
            .body(body)
            .send()
            .map_err(|e| failed("Google Drive", e))?;
        ensure!(reply.status().is_success(), "Google Drive refused the upload ({})", reply.status().as_u16());
        Ok(())
    }

    fn delete(&self, id: &str) -> Result<()> {
        ensure!(good_id(id), "bad file id");
        let reply = self.http.delete(format!("{DRIVE}/{id}")).bearer_auth(&self.token).send().map_err(|e| failed("Google Drive", e))?;
        let status = reply.status();
        ensure!(status.is_success() || status.as_u16() == 404, "Google Drive refused the delete ({})", status.as_u16());
        Ok(())
    }
}

/// A Drive file id as Drive makes them, so it can go into a URL path as it is.
fn good_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

const PRELOG_OUT_KEY: &str = "sync_out_drive_prelog";

fn export_all(conn: &Connection, store: &dyn Store, key: &SyncKey, own: &DeviceId, listed: &[Entry]) -> Result<usize> {
    let sent = export(conn, store, key, own, listed, OUT_KEY)?;
    let Some(stream) = session_events::existing_prelog_stream(conn)? else { return Ok(sent) };
    let history = export(conn, store, key, &stream, listed, PRELOG_OUT_KEY)?;
    if history > 0 {
        log::info!("pre-log history sent stream={} events={history}", moth_core::diag_log::short_id(stream.as_str()));
    }
    Ok(sent + history)
}

fn export(conn: &Connection, store: &dyn Store, key: &SyncKey, own: &DeviceId, listed: &[Entry], base: &str) -> Result<usize> {
    let out_key = out_key(base, key);
    let mut out = exported_up_to(conn, &out_key)?;
    if out > 0 && !listed.iter().any(|e| parse_file_name(&e.name).is_some_and(|(device, _, last)| &device == own && last == out)) {
        out = 0;
    }
    let events = pending_events(conn, own, out)?;
    let Some(last) = events.last().map(|e| e.id.seq) else { return Ok(0) };
    let name = file_name(own, out + 1, last);
    let readable_here = |e: &Entry| e.name == name && store.download(&e.id).is_ok_and(|bytes| open(key, own, out + 1, last, &bytes).is_ok());
    let uploaded = !listed.iter().any(readable_here);
    if uploaded {
        let bytes = seal(key, random_bytes::<NONCE_LEN>(), own, out + 1, last, &events).map_err(|e| anyhow!("{e}"))?;
        store.upload(&name, &bytes)?;
    }
    record_export(conn, &out_key, last)?;
    log::debug!("chunk {} range={} events={}", if uploaded { "uploaded" } else { "already there" }, moth_core::diag_log::range(out + 1, last), events.len());
    Ok(if uploaded { events.len() } else { 0 })
}

fn about_name(device: &DeviceId) -> String {
    format!("{}.{}", device.as_str(), sync_compat::ABOUT_FILE)
}

/// Keeps one sealed `moth-about` file (this device's sync level) on Drive, as the folder transport does: written
/// when missing, unreadable under this key or of another level, and older copies removed after the new one is up.
/// Never fails the pass: it only feeds the version notice.
fn write_about(store: &dyn Store, key: &SyncKey, own: &DeviceId, listed: &[Entry]) {
    let level = SyncLevel::THIS_BUILD;
    let name = about_name(own);
    let mine: Vec<&Entry> = listed.iter().filter(|e| e.name == name).collect();
    let written = (|| -> Result<()> {
        if let [only] = mine[..] {
            if store.download(&only.id).ok().and_then(|bytes| sync_compat::open_about(key, own, &bytes)) == Some(level) {
                return Ok(());
            }
        }
        store.upload(&name, &sync_compat::seal_about(key, random_bytes::<NONCE_LEN>(), own, level))?;
        for old in mine {
            store.delete(&old.id)?;
        }
        Ok(())
    })();
    if let Err(e) = written {
        log::debug!("sync level not written transport=drive reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
}

/// Reads the other devices' `moth-about` files that open under this key into the peer ledger; the highest level
/// wins when a device left more than one. A missing or unreadable file changes nothing.
fn read_abouts(conn: &Connection, store: &dyn Store, key: &SyncKey, own: &DeviceId, listed: &[Entry]) {
    let mut levels: std::collections::BTreeMap<DeviceId, SyncLevel> = Default::default();
    for entry in listed {
        let Some(device) = entry.name.strip_suffix(sync_compat::ABOUT_FILE).and_then(|d| d.strip_suffix('.')).and_then(|d| DeviceId::new(d).ok()) else { continue };
        if crate::device_sync::is_ours(conn, own, &device) || crate::sync_peers::is_forgotten(conn, device.as_str()) {
            continue;
        }
        let Some(level) = store.download(&entry.id).ok().and_then(|bytes| sync_compat::open_about(key, &device, &bytes)) else { continue };
        let higher = levels.get(&device).is_none_or(|have| (level.version, level.min_reader) > (have.version, have.min_reader));
        if higher {
            levels.insert(device, level);
        }
    }
    for (device, level) in levels {
        crate::sync_peers::note_level(conn, device.as_str(), Some(level));
    }
}

fn import(conn: &Connection, store: &dyn Store, key: &SyncKey, own: &DeviceId, listed: &[Entry], report: &mut Report) -> Result<()> {
    read_abouts(conn, store, key, own, listed);
    let mut by_device: std::collections::BTreeMap<DeviceId, Vec<(u64, u64, &Entry)>> = Default::default();
    for entry in listed {
        if let Some((device, first, last)) = parse_file_name(&entry.name) {
            if !crate::device_sync::is_ours(conn, own, &device) {
                by_device.entry(device).or_default().push((first, last, entry));
            }
        }
    }
    for (device, chunks) in by_device {
        import_chunks(conn, key, &device, chunks, |entry| store.download(&entry.id).map_err(|e| e.to_string()), report)?;
    }
    Ok(())
}

/// One pass: this device's new events up, other devices' chunks down.
pub fn sync_drive(conn: &Connection, store: &dyn Store, key: &SyncKey) -> Result<Report> {
    sync_drive_until(conn, store, key, &|| false)
}

/// `sync_drive` whose compaction and packing stop between steps once `stop` answers true (a delete, the exit).
pub fn sync_drive_until(conn: &Connection, store: &dyn Store, key: &SyncKey, stop: &dyn Fn() -> bool) -> Result<Report> {
    let _op = crate::diag::op("sync");
    let started = std::time::Instant::now();
    log::debug!("pass start transport=drive");
    let result = drive_pass(conn, store, key, stop);
    crate::device_sync::log_pass("drive", &result, started);
    result
}

fn drive_pass(conn: &Connection, store: &dyn Store, key: &SyncKey, stop: &dyn Fn() -> bool) -> Result<Report> {
    let _pass = begin(conn)?;
    let listed = at(store.list(), SyncStep::Reach, SyncReason::CloudUnreachable, None)?;
    log::debug!("listed files={}", listed.len());
    let own = session_events::device_id(conn)?;
    let mine: Vec<(u64, u64, &Entry)> = listed.iter().filter_map(|e| parse_file_name(&e.name).filter(|(device, _, _)| *device == own).map(|(_, first, last)| (first, last, e))).collect();
    let reupload = |first, last, bytes: &[u8]| store.upload(&file_name(&own, first, last), bytes);
    let own = guard_own_id(conn, key, own.clone(), &mine, |entry| store.download(&entry.id).map_err(|e| e.to_string()), Mend { sent_key: OUT_KEY, rewrite: &reupload })?;
    if let Ok(Some(stream)) = session_events::existing_prelog_stream(conn) {
        let history: Vec<(u64, u64, &Entry)> = listed.iter().filter_map(|e| parse_file_name(&e.name).filter(|(device, _, _)| *device == stream).map(|(_, first, last)| (first, last, e))).collect();
        let upload = |first, last, bytes: &[u8]| store.upload(&file_name(&stream, first, last), bytes);
        repair_stream(conn, key, &stream, &history, |entry| store.download(&entry.id).map_err(|e| e.to_string()), Mend { sent_key: PRELOG_OUT_KEY, rewrite: &upload });
    }
    write_about(store, key, &own, &listed);
    let exported = export_all(conn, store, key, &own, &listed);
    let mut report = Report { exported: *exported.as_ref().unwrap_or(&0), ..Report::default() };
    let imported = import(conn, store, key, &own, &listed, &mut report);
    crate::compaction::after_pass(conn, stop);
    if exported.is_ok() {
        if let Err(e) = repack_at(conn, store, key, &own, &listed, stop, session_events::now_ms()) {
            log::warn!("own chunks could not be packed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
        }
    }
    at(finish(conn, &report), SyncStep::Merge, SyncReason::NotApplied, None)?;
    at(exported, SyncStep::Send, SyncReason::NotWritten, None)?;
    at(imported, SyncStep::Receive, SyncReason::FileUnreadable, None)?;
    Ok(report)
}

/// Packs this device's old chunks on Drive into pieces (`repack.rs`) from the pass's listing: a new piece is
/// uploaded, then every listed copy inside its range is deleted by id.
fn repack_at(conn: &Connection, store: &dyn Store, key: &SyncKey, own: &DeviceId, listed: &[Entry], stop: &dyn Fn() -> bool, now_ms: u64) -> Result<crate::repack::Repacked> {
    let mine: Vec<(u64, u64, &Entry)> = listed.iter().filter_map(|e| parse_file_name(&e.name).filter(|(device, _, _)| device == own).map(|(_, first, last)| (first, last, e))).collect();
    let write = |first, last, bytes: &[u8]| store.upload(&file_name(own, first, last), bytes);
    let size = |entry: &&Entry| entry.size;
    let read = |entry: &&Entry| store.download(&entry.id).map_err(|e| e.to_string());
    let remove = |entry: &&Entry| store.delete(&entry.id);
    let place = crate::repack::Place { sent_key: OUT_KEY, chunks: &mine, size: &size, read: &read, write: &write, remove: &remove, overwrites: false };
    crate::repack::run_if_due(conn, key, own, &place, stop, now_ms)
}

pub fn available(data_dir: &Path) -> bool {
    ENABLED && load_client(data_dir).is_ok()
}

/// Opens the browser sign-in and waits for it to finish.
#[tauri::command]
pub async fn drive_connect(app: tauri::AppHandle) -> IpcResult<crate::device_sync::SyncView> {
    let lang = crate::steam_login_window::app_lang(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let (state, wiping) = (app.state::<AppState>(), app.state::<crate::wiping::Wiping>());
        wiping.check()?;
        connect_account(lang, &state.data_dir, &wiping).map_err(|e| format!("{e:#}"))?;
        crate::phone_glance::nudge(&app);
        Ok(crate::device_sync::view(&state)?)
    })
    .await
    .map_err(|e| crate::ipc::IpcError::with_detail(moth_core::ipc_error::ErrorCode::Internal, moth_core::i18n::tr(lang, "The sign-in did not finish."), e.to_string()))?
}

#[tauri::command(async)]
pub fn drive_disconnect(app: tauri::AppHandle, state: State<AppState>) -> IpcResult<crate::device_sync::SyncView> {
    disconnect_account(&state.data_dir).map_err(|e| e.to_string())?;
    crate::phone_glance::nudge(&app);
    Ok(crate::device_sync::view(&state)?)
}

fn run_connected_in(conn: &Connection, data_dir: &Path, stop: &dyn Fn() -> bool) -> Result<Option<Report>> {
    let key = load_or_create_key(&data_dir.join("sync_key"))?;
    Ok(Some(sync_drive_until(conn, &Google::new(data_dir)?, &key, stop)?))
}

pub(crate) fn run_if_connected_in(conn: &Connection, data_dir: &Path, stop: &dyn Fn() -> bool) -> Result<Option<Report>> {
    if !ENABLED {
        return Ok(None);
    }
    match token_state(data_dir) {
        moth_core::secrets::SecretState::Absent => return Ok(None),
        moth_core::secrets::SecretState::Locked(why) => return at(Err(anyhow!("the secret store is locked: {why}")), SyncStep::Reach, SyncReason::SignInNeeded, None),
        moth_core::secrets::SecretState::Present => {}
    }
    run_connected_in(conn, data_dir, stop)
}

pub(crate) fn run_if_connected(state: &AppState, stop: &dyn Fn() -> bool) -> Result<Option<Report>> {
    if !ENABLED {
        return Ok(None);
    }
    match token_state(&state.data_dir) {
        moth_core::secrets::SecretState::Absent => return Ok(None),
        moth_core::secrets::SecretState::Locked(why) => return at(Err(anyhow!("the secret store is locked: {why}")), SyncStep::Reach, SyncReason::SignInNeeded, None),
        moth_core::secrets::SecretState::Present => {}
    }
    let conn = state.open().map_err(|e| anyhow!(e))?;
    run_connected_in(&conn, &state.data_dir, stop)
}

pub fn start(app: &tauri::AppHandle) {
    if !ENABLED {
        return;
    }
    let Some(tasks) = crate::tasks::Tasks::of(app) else { return };
    let app = app.clone();
    tasks.spawn_loop("drive_sync", EVERY, EVERY, move |work| {
        let Some(state) = app.try_state::<AppState>() else { return };
        if secrets::background_paused() {
            log::debug!("drive pass skipped: the keychain was locked a short while ago");
            return;
        }
        let result = run_if_connected(&state, &|| work.cancelled());
        if let Ok(conn) = state.open() {
            crate::sync_problems::record(&conn, &[moth_core::sync_failure::SyncVia::Drive], crate::device_sync::failures_of(moth_core::sync_failure::SyncVia::Drive, &result));
        }
        match result {
            Ok(Some(r)) => {
                if r.rejected > 0 || r.failed > 0 {
                    log::warn!("drive pass had refusals rejected={} failed={}", r.rejected, r.failed);
                }
                crate::problems::mark_fixed(moth_core::error_catalog::CatalogKind::DriveSignInExpired, None);
            }
            Ok(None) => {}
            Err(e) => {
                log::warn!("drive pass failed reason={}", moth_core::diag_log::value(&format!("{e:#}")));
                crate::problems::record_known(moth_core::problem_report::ProblemKind::Sync, &format!("{e:#}"), moth_core::error_catalog::Source::Other);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use crate::repo::{self, NewSession, KIND_MANUAL};
    use std::cell::RefCell;

    #[derive(Default)]
    /// Chunks in `.0`, `moth-about` files in `.2`, so chunk tests count and index only chunks.
    struct Fake(RefCell<Vec<(String, String, Vec<u8>)>>, std::cell::Cell<usize>, RefCell<Vec<(String, String, Vec<u8>)>>);

    impl Fake {
        fn shelf(&self, name: &str) -> &RefCell<Vec<(String, String, Vec<u8>)>> {
            if name.ends_with(sync_compat::ABOUT_FILE) { &self.2 } else { &self.0 }
        }
    }

    impl Store for Fake {
        fn list(&self) -> Result<Vec<Entry>> {
            Ok(self.0.borrow().iter().chain(self.2.borrow().iter()).map(|(id, name, bytes)| Entry { id: id.clone(), name: name.clone(), size: Some(bytes.len() as u64) }).collect())
        }
        fn download(&self, id: &str) -> Result<Vec<u8>> {
            self.0.borrow().iter().chain(self.2.borrow().iter()).find(|f| f.0 == id).map(|f| f.2.clone()).ok_or_else(|| anyhow!("gone"))
        }
        fn upload(&self, name: &str, bytes: &[u8]) -> Result<()> {
            let id = format!("id{}", self.1.replace(self.1.get() + 1));
            self.shelf(name).borrow_mut().push((id, name.into(), bytes.to_vec()));
            Ok(())
        }
        fn delete(&self, id: &str) -> Result<()> {
            self.0.borrow_mut().retain(|f| f.0 != id);
            self.2.borrow_mut().retain(|f| f.0 != id);
            Ok(())
        }
    }

    fn mem() -> Connection {
        crate::db::open(Path::new(":memory:")).unwrap()
    }

    fn key(n: u8) -> SyncKey {
        SyncKey::from_bytes([n; 32])
    }

    fn manual(conn: &Connection, appid: &str, start: &str) {
        repo::append_session(conn, &NewSession { appid, start, end: "2026-10-01T21:00:00+02:00", minutes: 60.0, source: Some("manual"), edited: false, kind: KIND_MANUAL, device: Some("PC") }).unwrap();
    }

    fn sessions(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn each_device_leaves_one_sync_level_file_on_drive_and_learns_the_others() {
        let (a, b, drive) = (mem(), mem(), Fake::default());
        let (id_a, id_b) = (session_events::device_id(&a).unwrap(), session_events::device_id(&b).unwrap());
        sync_drive(&a, &drive, &key(1)).unwrap();
        sync_drive(&b, &drive, &key(1)).unwrap();
        sync_drive(&a, &drive, &key(1)).unwrap();
        let abouts = |id: &DeviceId| drive.2.borrow().iter().filter(|f| f.1 == about_name(id)).count();
        assert_eq!((abouts(&id_a), abouts(&id_b)), (1, 1), "one each, never listed as a chunk");
        assert!(parse_file_name(&about_name(&id_a)).is_none());
        assert_eq!(crate::sync_peers::peer_sync(&a, id_b.as_str(), "B").level, Some(SyncLevel::THIS_BUILD));
        assert_eq!(crate::sync_peers::peer_sync(&b, id_a.as_str(), "A").level, Some(SyncLevel::THIS_BUILD));
        let uploads = drive.1.get();
        sync_drive(&a, &drive, &key(1)).unwrap();
        assert_eq!(drive.1.get(), uploads, "an unchanged level is not uploaded again");
        drive.2.borrow_mut().iter_mut().filter(|f| f.1 == about_name(&id_a)).for_each(|f| f.2 = b"garbage".to_vec());
        sync_drive(&a, &drive, &key(1)).unwrap();
        assert_eq!(abouts(&id_a), 1, "a damaged file is replaced, not added to");
        let bytes = drive.2.borrow().iter().find(|f| f.1 == about_name(&id_a)).unwrap().2.clone();
        assert_eq!(sync_compat::open_about(&key(1), &id_a, &bytes), Some(SyncLevel::THIS_BUILD));
    }

    #[test]
    fn two_devices_meet_through_the_drive_folder_and_a_repeat_changes_nothing() {
        let (a, b, drive) = (mem(), mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        manual(&b, "440", "2026-10-02T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        sync_drive(&b, &drive, &key(1)).unwrap();
        sync_drive(&a, &drive, &key(1)).unwrap();
        assert_eq!((sessions(&a), sessions(&b)), (2, 2));
        let uploads = drive.0.borrow().len();
        assert_eq!(sync_drive(&a, &drive, &key(1)).unwrap(), Report::default());
        assert_eq!(sync_drive(&b, &drive, &key(1)).unwrap(), Report::default());
        assert_eq!(drive.0.borrow().len(), uploads);
    }

    #[test]
    fn pre_log_history_goes_up_once_as_its_own_stream_and_comes_down_once() {
        let (mut a, b, drive) = (mem(), mem(), Fake::default());
        a.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('730', '2026-09-01T20:00:00+02:00', '2026-09-01T21:00:00+02:00', 60.0)", []).unwrap();
        session_events::migrate(&mut a).unwrap();
        let stream = session_events::existing_prelog_stream(&a).unwrap().unwrap();
        sync_drive(&a, &drive, &key(1)).unwrap();
        assert!(drive.0.borrow().iter().any(|f| f.1.starts_with(stream.as_str())));
        sync_drive(&b, &drive, &key(1)).unwrap();
        assert_eq!(sessions(&b), 1);
        let uploads = drive.0.borrow().len();
        for _ in 0..2 {
            sync_drive(&a, &drive, &key(1)).unwrap();
            sync_drive(&b, &drive, &key(1)).unwrap();
        }
        assert_eq!((sessions(&a), sessions(&b), drive.0.borrow().len()), (1, 1, uploads));
    }

    #[test]
    fn on_drive_old_chunks_become_one_piece_every_copy_goes_and_a_new_device_reads_it() {
        let (a, b, drive) = (mem(), mem(), Fake::default());
        let uuid = repo::current_user(&a).unwrap();
        for n in 0..20u32 {
            manual(&a, "730", &format!("2026-10-{:02}T20:00:00+02:00", n + 1));
            let mut prefs = repo::load_prefs(&a, &uuid).unwrap();
            prefs.hour_fixes.insert("730".into(), f64::from(n));
            repo::save_prefs(&a, &uuid, &prefs).unwrap();
            sync_drive(&a, &drive, &key(1)).unwrap();
            if n == 3 {
                sync_drive(&b, &drive, &key(1)).unwrap();
            }
        }
        sync_drive(&a, &drive, &key(1)).unwrap();
        let own = session_events::device_id(&a).unwrap();
        let mine = |d: &Fake| d.0.borrow().iter().filter(|f| parse_file_name(&f.1).is_some_and(|(device, _, _)| device == own)).count();
        let first = drive.0.borrow().iter().find(|f| parse_file_name(&f.1).is_some_and(|(device, first, _)| device == own && first == 1)).cloned().unwrap();
        drive.upload(&first.1, &first.2).unwrap();
        let before = mine(&drive);
        let at = session_events::now_ms() + 100 * 86_400_000;
        assert!(crate::compaction::run_at(&a, at, &|| false).unwrap().removed > 0);
        let packed = repack_at(&a, &drive, &key(1), &own, &drive.list().unwrap(), &|| false, at).unwrap();
        assert_eq!((packed.pieces, packed.removed, packed.left), (1, before, 0), "both copies of the first range go too");
        assert_eq!(mine(&drive), 1);
        let c = mem();
        for conn in [&b, &c, &a, &b, &c] {
            sync_drive(conn, &drive, &key(1)).unwrap();
        }
        assert_eq!((sessions(&a), sessions(&b), sessions(&c)), (20, 20, 20));
        let latest = |conn: &Connection| -> Vec<String> {
            conn.prepare("SELECT key || '|' || device || '|' || seq || '|' || value FROM set_latest ORDER BY key").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        assert_eq!(latest(&a), latest(&b));
        assert_eq!(latest(&c), latest(&b));
        assert_eq!(repo::load_prefs(&c, &repo::current_user(&c).unwrap()).unwrap().hour_fixes.get("730"), Some(&19.0));
    }

    #[test]
    fn a_chunk_under_another_key_is_rejected_and_nothing_is_stored() {
        let (a, b, drive) = (mem(), mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        let report = sync_drive(&b, &drive, &key(2)).unwrap();
        assert!(report.rejected > 0);
        assert_eq!(sessions(&b), 0);
    }

    #[test]
    fn an_unreadable_chunk_is_counted_and_holds_back_later_chunks_until_it_is_whole_again() {
        let (a, b, drive) = (mem(), mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        manual(&a, "440", "2026-10-02T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        assert_eq!(drive.0.borrow().len(), 2);
        let whole = std::mem::replace(&mut drive.0.borrow_mut()[0].2, b"garbage".to_vec());
        let report = sync_drive(&b, &drive, &key(1)).unwrap();
        assert_eq!(report.rejected, 1);
        assert_eq!(sessions(&b), 0, "the later chunk is not taken past a refused one");
        drive.0.borrow_mut()[0].2 = whole;
        sync_drive(&b, &drive, &key(1)).unwrap();
        assert_eq!(sessions(&b), 2);
    }

    fn sweep_due(conn: &Connection) {
        conn.execute("DELETE FROM install WHERE key LIKE 'own_recheck_at%'", []).unwrap();
    }

    #[test]
    fn a_damaged_own_chunk_is_uploaded_again_under_the_same_name_and_the_reader_imports_it() {
        let (a, b, drive) = (mem(), mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        let name = drive.0.borrow()[0].1.clone();
        drive.0.borrow_mut()[0].2 = b"garbage".to_vec();
        let report = sync_drive(&a, &drive, &key(1)).unwrap();
        assert_eq!(report.exported, 0);
        assert_eq!(drive.0.borrow().len(), 2, "a copy was added; the bad one is not deleted");
        assert_eq!(drive.0.borrow()[1].1, name);
        for _ in 0..2 {
            sweep_due(&a);
            sync_drive(&a, &drive, &key(1)).unwrap();
        }
        assert_eq!(drive.0.borrow().len(), 2, "mended once: a copy that opens covers the range");
        sync_drive(&b, &drive, &key(1)).unwrap();
        assert_eq!(sessions(&b), 1, "the reader moves on to the next copy after a refusal");
    }

    #[test]
    fn a_range_with_a_whole_copy_beside_a_bad_one_is_left_alone_and_a_reader_still_imports_it() {
        let (a, b, drive) = (mem(), mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        let (name, whole) = {
            let files = drive.0.borrow();
            (files[0].1.clone(), files[0].2.clone())
        };
        drive.0.borrow_mut().insert(0, ("bad".into(), name, b"garbage".to_vec()));
        for _ in 0..3 {
            sweep_due(&a);
            sync_drive(&a, &drive, &key(1)).unwrap();
        }
        assert_eq!(drive.0.borrow().len(), 2, "nothing uploaded and nothing removed");
        assert_eq!(drive.0.borrow()[1].2, whole);
        sync_drive(&b, &drive, &key(1)).unwrap();
        assert_eq!(sessions(&b), 1);
    }

    #[test]
    fn the_same_range_under_two_codes_on_drive_is_left_alone_whichever_code_is_current() {
        let (a, drive) = (mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        sync_drive(&a, &drive, &key(2)).unwrap();
        let before = drive.0.borrow().clone();
        assert_eq!(before.len(), 2, "one file per code under the same name");
        assert_eq!(before[0].1, before[1].1);
        for k in [2, 1, 2] {
            sweep_due(&a);
            sync_drive(&a, &drive, &key(k)).unwrap();
        }
        assert_eq!(*drive.0.borrow(), before);
    }

    #[test]
    fn a_reseal_that_cannot_upload_is_tried_again_by_the_sweep() {
        let (a, drive) = (mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        drive.0.borrow_mut()[0].2 = b"garbage".to_vec();
        let broken = NoUpload(&drive);
        sync_drive(&a, &broken, &key(1)).unwrap();
        assert_eq!(drive.0.borrow().len(), 1, "the upload failed and the pass went on");
        sync_drive(&a, &drive, &key(1)).unwrap();
        assert_eq!(drive.0.borrow().len(), 1, "not tried on every pass");
        sweep_due(&a);
        sync_drive(&a, &drive, &key(1)).unwrap();
        assert_eq!(drive.0.borrow().len(), 2);
    }

    struct NoUpload<'a>(&'a Fake);

    impl Store for NoUpload<'_> {
        fn list(&self) -> Result<Vec<Entry>> {
            self.0.list()
        }
        fn download(&self, id: &str) -> Result<Vec<u8>> {
            self.0.download(id)
        }
        fn upload(&self, _: &str, _: &[u8]) -> Result<()> {
            anyhow::bail!("Google Drive refused the upload")
        }
        fn delete(&self, id: &str) -> Result<()> {
            self.0.delete(id)
        }
    }

    struct NoDownload<'a>(&'a Fake, String);

    impl Store for NoDownload<'_> {
        fn list(&self) -> Result<Vec<Entry>> {
            self.0.list()
        }
        fn download(&self, id: &str) -> Result<Vec<u8>> {
            if id == self.1 {
                anyhow::bail!("Google Drive answered 500")
            }
            self.0.download(id)
        }
        fn upload(&self, name: &str, bytes: &[u8]) -> Result<()> {
            self.0.upload(name, bytes)
        }
        fn delete(&self, id: &str) -> Result<()> {
            self.0.delete(id)
        }
    }

    #[test]
    fn a_resealed_copy_that_fails_to_download_does_not_cause_another_reseal() {
        let (a, drive) = (mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        drive.0.borrow_mut()[0].2 = b"garbage".to_vec();
        sync_drive(&a, &drive, &key(1)).unwrap();
        assert_eq!(drive.0.borrow().len(), 2);
        let second = drive.0.borrow()[1].0.clone();
        sweep_due(&a);
        sync_drive(&a, &NoDownload(&drive, second), &key(1)).unwrap();
        assert_eq!(drive.0.borrow().len(), 2, "a failed download is unknown, not a missing copy");
    }

    #[test]
    fn a_pre_log_copy_under_an_earlier_code_that_is_gone_is_sealed_again_when_going_back_on_drive() {
        let (mut a, drive) = (mem(), Fake::default());
        a.execute("INSERT INTO sessions (appid, start, end, minutes) VALUES ('730', '2026-09-01T20:00:00+02:00', '2026-09-01T21:00:00+02:00', 60.0)", []).unwrap();
        session_events::migrate(&mut a).unwrap();
        let stream = session_events::existing_prelog_stream(&a).unwrap().unwrap();
        sync_drive(&a, &drive, &key(1)).unwrap();
        sync_drive(&a, &drive, &key(2)).unwrap();
        let under = |k: u8| {
            drive.0.borrow().iter().filter(|f| f.1.starts_with(stream.as_str())).any(|f| parse_file_name(&f.1).is_some_and(|(d, first, last)| open(&key(k), &d, first, last, &f.2).is_ok()))
        };
        assert!(under(1) && under(2), "one copy per code");
        drive.0.borrow_mut().retain(|f| !(f.1.starts_with(stream.as_str()) && parse_file_name(&f.1).is_some_and(|(d, first, last)| open(&key(1), &d, first, last, &f.2).is_ok())));
        assert!(!under(1));
        sweep_due(&a);
        sync_drive(&a, &drive, &key(1)).unwrap();
        assert!(under(1), "sealed again under the code it went back to");
    }

    #[test]
    fn the_drive_and_the_folder_keep_separate_checked_positions() {
        let (a, drive) = (mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        sync_drive(&a, &drive, &key(1)).unwrap();
        let rows = |like: &str| -> i64 { a.query_row("SELECT count(*) FROM install WHERE key LIKE ?1", [like], |r| r.get(0)).unwrap() };
        assert_eq!((rows("own_verified@sync_out_drive:%"), rows("own_verified@sync_out:%")), (1, 0));
    }

    #[test]
    fn after_adopting_another_code_the_old_codes_chunk_is_left_on_drive_and_a_bad_current_one_is_mended() {
        let (a, drive) = (mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        manual(&a, "440", "2026-10-02T20:00:00+02:00");
        sync_drive(&a, &drive, &key(2)).unwrap();
        let before = drive.0.borrow().clone();
        assert_eq!(before.len(), 2);
        for _ in 0..2 {
            sweep_due(&a);
            sync_drive(&a, &drive, &key(2)).unwrap();
        }
        assert_eq!(*drive.0.borrow(), before, "the old chunk is covered by the current code's export and nothing changed");
        drive.0.borrow_mut()[1].2 = b"garbage".to_vec();
        sweep_due(&a);
        sync_drive(&a, &drive, &key(2)).unwrap();
        let files = drive.0.borrow();
        assert_eq!(files.len(), 3, "a sealed copy was added beside the bad one");
        assert_eq!(files[0], before[0]);
        let (last_name, last_bytes) = (&files[2].1, &files[2].2);
        let (device, first, last) = parse_file_name(last_name).unwrap();
        assert!(open(&key(2), &device, first, last, last_bytes).is_ok());
    }

    #[test]
    fn a_copy_that_cannot_be_downloaded_does_not_stop_the_reader_when_another_copy_of_the_range_reads() {
        let (a, b, drive) = (mem(), mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        let name = drive.0.borrow()[0].1.clone();
        let own = session_events::device_id(&a).unwrap();
        let (first, last) = parse_file_name(&name).map(|(_, f, l)| (f, l)).unwrap();
        let bytes = drive.0.borrow()[0].2.clone();
        let chunks = vec![(first, last, 0usize), (first, last, 1usize)];
        let read = |i: &usize| if *i == 0 { Err("Google Drive answered 500".to_string()) } else { Ok(bytes.clone()) };
        let mut report = Report::default();
        import_chunks(&b, &key(1), &own, chunks, read, &mut report).unwrap();
        assert_eq!((sessions(&b), report.rejected), (1, 0));
    }

    #[test]
    fn adopting_another_code_exports_everything_again_and_the_new_group_reads_past_the_old_chunk() {
        let (a, b, drive) = (mem(), mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        manual(&a, "440", "2026-10-02T20:00:00+02:00");
        let report = sync_drive(&a, &drive, &key(2)).unwrap();
        assert!(report.exported >= 2, "a full export under the new key");
        let got = sync_drive(&b, &drive, &key(2)).unwrap();
        assert!(got.rejected > 0);
        assert_eq!(sessions(&b), 2);
    }

    #[test]
    fn an_upload_that_was_not_recorded_is_not_repeated() {
        let (a, drive) = (mem(), Fake::default());
        manual(&a, "730", "2026-10-01T20:00:00+02:00");
        sync_drive(&a, &drive, &key(1)).unwrap();
        a.execute("DELETE FROM install WHERE key LIKE ?1", [format!("{OUT_KEY}%")]).unwrap();
        let again = sync_drive(&a, &drive, &key(1)).unwrap();
        assert_eq!(drive.0.borrow().len(), 1);
        assert_eq!(again.exported, 0, "a skipped upload is not counted as sent");
    }

    #[test]
    fn file_names_round_trip_and_strays_are_ignored() {
        let device = DeviceId::new("pc-1").unwrap();
        let name = file_name(&device, 1, 9);
        assert_eq!(parse_file_name(&name), Some((device, 1, 9)));
        for bad in ["pc-1", "pc-1.chunk-1-2", "PC.chunk-000000000001-000000000002", ".chunk-000000000001-000000000002", "notes.txt"] {
            assert_eq!(parse_file_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn pkce_challenge_is_the_hash_of_the_verifier() {
        let (verifier, challenge) = pkce();
        assert_eq!(challenge, b64url(&Sha256::digest(verifier.as_bytes())));
        assert!(verifier.len() >= 43);
    }

    #[test]
    fn the_sign_in_link_asks_for_the_app_folder_only_and_carries_state_and_challenge() {
        let url = reqwest::Url::parse(&authorize_url("id.apps.googleusercontent.com", "http://127.0.0.1:5000", "st", "ch").unwrap()).unwrap();
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["scope"], SCOPE);
        assert_eq!((q["state"].as_str(), q["code_challenge"].as_str(), q["code_challenge_method"].as_str()), ("st", "ch", "S256"));
        assert_eq!(url.host_str(), Some("accounts.google.com"));
    }

    #[test]
    fn only_a_request_with_the_right_state_gives_a_code() {
        assert_eq!(code_from_request("GET /?code=abc&state=st HTTP/1.1\r\n", "st").unwrap().unwrap(), "abc");
        assert!(code_from_request("GET /?code=abc&state=other HTTP/1.1\r\n", "st").is_none());
        assert!(code_from_request("GET /?error=access_denied&state=st HTTP/1.1\r\n", "st").unwrap().is_err());
        assert!(code_from_request("GET /favicon.ico HTTP/1.1\r\n", "st").is_none());
    }

    #[test]
    fn a_wrong_state_request_is_answered_and_ignored_and_the_sign_in_keeps_waiting() {
        use std::io::{Read, Write};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = std::thread::spawn(move || {
            let ask = |target: &str| {
                let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                write!(s, "GET {target} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
                let mut reply = String::new();
                s.read_to_string(&mut reply).unwrap();
                reply
            };
            let wrong = ask("/?code=evil&state=other");
            let right = ask("/?code=abc&state=st");
            (wrong, right)
        });
        assert_eq!(wait_for_code(moth_core::i18n::Lang::English, &listener, "st").unwrap(), "abc");
        let (wrong, right) = client.join().unwrap();
        assert!(wrong.contains("did not get a sign-in"), "{wrong}");
        assert!(right.contains("connected to Google Drive"), "{right}");
    }

    #[test]
    fn a_release_build_reads_the_client_file_only_from_the_data_folder() {
        let dir = Path::new("/data");
        assert_eq!(client_paths(dir, true), vec![dir.join("google_client.json")]);
        assert_eq!(client_paths(dir, false).len(), 2);
    }

    #[test]
    fn a_refresh_token_is_not_stored_while_data_is_being_deleted() {
        let dir = std::env::temp_dir().join(format!("moth-gtoken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wiping = crate::wiping::Wiping::default();
        wiping.begin();
        assert!(save_refresh_token(&dir, &wiping, "tok").is_err());
        assert!(!connected(&dir));
        wiping.end();
        save_refresh_token(&dir, &wiping, "tok").unwrap();
        assert!(connected(&dir));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_client_file_may_be_google_s_download_or_the_flat_form() {
        let dir = std::env::temp_dir().join(format!("moth-gclient-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("google_client.json"), r#"{"installed":{"client_id":"x.apps.googleusercontent.com","client_secret":"s"}}"#).unwrap();
        assert_eq!(load_client(&dir).unwrap().client_id, "x.apps.googleusercontent.com");
        std::fs::write(dir.join("google_client.json"), r#"{"client_id":"PASTE","client_secret":"s"}"#).unwrap();
        assert!(load_client(&dir).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
