use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use moth_core::stores::Store;
use serde_json::Value;

use crate::bounded;
use crate::sync_control::Gate;

use super::{access_token, http_client, library_body, scrub, traced};

/// Where a Windows path (`D:\Games\X`, any drive letter in either case) sits in a Wine prefix:
/// `C:` is `drive_c`, any other letter is whatever the prefix's `dosdevices/<letter>:` link points
/// at. `None` when the path has no drive or the letter is not mapped.
pub(super) fn wine_install_dir(prefix: &Path, windows_path: &str) -> Option<PathBuf> {
    let mut chars = windows_path.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?.to_ascii_lowercase();
    let rest = chars.as_str().strip_prefix(':')?.trim_start_matches(['\\', '/']).replace('\\', "/");
    if rest.split('/').any(|part| part == "..") {
        return None;
    }
    let root = if letter == 'c' { prefix.join("drive_c") } else { std::fs::read_link(prefix.join("dosdevices").join(format!("{letter}:"))).ok().map(|t| if t.is_absolute() { t } else { prefix.join("dosdevices").join(t) })? };
    Some(root.join(rest))
}

fn manifest_path(prefix: &str) -> PathBuf {
    Path::new(prefix).join("drive_c").join("ProgramData").join("Epic").join("UnrealEngineLauncher").join("LauncherInstalled.dat")
}

/// {ItemId: install_dir} straight from LauncherInstalled.dat in the given
/// Wine prefix -- every entry the manifest lists, real purchase or not (some
/// third-party launchers register a fake entry to satisfy a game's Epic Online
/// Services SDK). No network, nothing to break -- just doesn't know about
/// anything not installed here.
pub fn epic_installed_dirs(wine_prefix: Option<&str>) -> HashMap<String, PathBuf> {
    epic_installed_dirs_read(wine_prefix).unwrap_or_default()
}

/// `epic_installed_dirs`, or `None` when the manifest is there but larger than `bounded::LAUNCHER_FILE`,
/// unreadable or not JSON (Epic rewriting it): what it holds is unknown, so nothing may be taken as
/// uninstalled from it.
pub(crate) fn epic_installed_dirs_read(wine_prefix: Option<&str>) -> Option<HashMap<String, PathBuf>> {
    let Some(prefix) = wine_prefix else { return Some(HashMap::new()) };
    let manifest = manifest_path(prefix);
    let text = match bounded::read_file_text(&manifest, bounded::LAUNCHER_FILE) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(HashMap::new()),
        Err(e) => {
            log::warn!("Epic install manifest could not be read, installs are treated as unknown: {}", moth_core::diag_log::value(&e.to_string()));
            return None;
        }
    };
    let Ok(doc) = serde_json::from_str::<Value>(&text) else {
        log::warn!("Epic install manifest is not valid JSON, installs are treated as unknown");
        return None;
    };
    let Some(list) = doc.get("InstallationList").and_then(Value::as_array) else { return Some(HashMap::new()) };

    let mut out = HashMap::new();
    for entry in list {
        let Some(item_id) = entry.get("ItemId").and_then(Value::as_str) else { continue };
        let install_location = entry.get("InstallLocation").and_then(Value::as_str).unwrap_or("");
        let Some(install_dir) = wine_install_dir(Path::new(prefix), install_location) else { continue };
        if install_dir.is_dir() {
            out.insert(item_id.to_string(), install_dir);
        }
    }
    Some(out)
}

/// ItemIds Epic's local manifest says are installed. `None` means there's
/// no prefix configured or no manifest found, which the caller should treat
/// as "unknown", not "nothing installed".
pub fn epic_installed_ids(wine_prefix: Option<&str>) -> Option<HashSet<String>> {
    let prefix = wine_prefix?;
    if !manifest_path(prefix).exists() {
        return None;
    }
    Some(epic_installed_dirs_read(wine_prefix)?.into_keys().collect())
}

pub struct EpicOwnedGame {
    pub name: String,
    pub installed: Option<bool>,
    pub meta: moth_core::game_kind::StoreMeta,
}

/// The two Epic hosts the library fetch talks to; tests point them at `stub_http`.
pub struct EpicEndpoints {
    pub library: String,
    pub catalog: String,
}

impl EpicEndpoints {
    pub fn production() -> Self {
        Self { library: "https://library-service.live.use1a.on.epicgames.com".to_string(), catalog: "https://catalog-public-service-prod06.ol.epicgames.com".to_string() }
    }
}

const EPIC_PAGE_SIZE: &str = "100";
pub(super) const EPIC_MAX_PAGES: usize = 50;

pub(crate) fn epic_url(base: &str, segments: &[&str]) -> Result<reqwest::Url> {
    let mut url = reqwest::Url::parse(base).map_err(|_| anyhow!("Epic endpoint is not a valid address"))?;
    url.path_segments_mut().map_err(|_| anyhow!("Epic endpoint is not a valid address"))?.pop_if_empty().extend(segments);
    Ok(url)
}

/// An Epic catalog item as far as Moth reads it: the title and what the store says it is.
struct CatalogItem {
    title: String,
    meta: moth_core::game_kind::StoreMeta,
}

pub(super) fn catalog_items(client: &reqwest::blocking::Client, catalog: &str, access_token: &str, batch: &[String]) -> Result<reqwest::blocking::Response> {
    let mut query: Vec<(&str, &str)> = batch.iter().map(|id| ("id", id.as_str())).collect();
    query.extend([("includeDLCDetails", "false"), ("includeMainGameDetails", "true"), ("country", "US"), ("locale", "en")]);
    client.get(epic_url(catalog, &["catalog", "api", "shared", "bulk", "items"])?).bearer_auth(access_token).query(&query).timeout(Duration::from_secs(30)).send().map_err(scrub)
}

fn fetch_catalog_titles(client: &reqwest::blocking::Client, ep: &EpicEndpoints, access_token: &str, batch: &[String]) -> Result<HashMap<String, CatalogItem>> {
    let resp = catalog_items(client, &ep.catalog, access_token, batch)?;
    if !resp.status().is_success() {
        bail!("Epic's catalog title lookup failed ({}), so the reload was stopped.", resp.status());
    }
    let catalog: HashMap<String, Value> = bounded::json(resp, bounded::PAGE)?;
    Ok(catalog.into_iter().filter_map(|(id, v)| Some((id, CatalogItem { title: v.get("title").and_then(Value::as_str)?.to_string(), meta: moth_core::game_kind::epic_meta(&v) }))).collect())
}

pub struct EpicFetch {
    pub games: HashMap<String, EpicOwnedGame>,
    /// appName to catalogItemId: the play time answer names games by appName.
    pub app_names: HashMap<String, String>,
    /// The library's state token, when the first page carried one.
    pub state_token: Option<String>,
    /// Games (`epic:<id>`) whose catalog batch failed: their names are the stored ones or a placeholder,
    /// and the next sync must read them again.
    pub unconfirmed: HashSet<String>,
}

struct LibraryScan {
    ids: Vec<String>,
    app_names: HashMap<String, String>,
    state_token: Option<String>,
}

/// Every library page, or an error: a partial set must never come back, because the caller replaces
/// the stored games with it. Neither the cursor nor the token appears in any error text.
fn fetch_library_page(client: &reqwest::blocking::Client, url: &reqwest::Url, access_token: &str, cursor: Option<&str>) -> Result<moth_core::store_answer::EpicPage> {
    let mut query: Vec<(&str, &str)> = vec![("includeMetadata", "true"), ("count", EPIC_PAGE_SIZE)];
    if let Some(c) = cursor {
        query.push(("cursor", c));
    }
    let resp = client
        .get(url.clone())
        .bearer_auth(access_token)
        .query(&query)
        .timeout(Duration::from_secs(30))
        .send().map_err(scrub)?
        .error_for_status().map_err(scrub)?;
    let body = library_body(resp, url.as_str(), Store::Epic)?;
    moth_core::store_answer::epic_library_page(&body).map_err(crate::store_unreadable::from_answer)
}

fn fetch_library_ids(client: &reqwest::blocking::Client, ep: &EpicEndpoints, access_token: &str, gate: &Gate) -> Result<LibraryScan> {
    let url = epic_url(&ep.library, &["library", "api", "public", "items"])?;
    let mut ids: Vec<String> = vec![];
    let mut seen: HashSet<String> = HashSet::new();
    let mut app_names: HashMap<String, String> = HashMap::new();
    let (mut cursor, mut state_token): (Option<String>, Option<String>) = (None, None);
    for page in 0..EPIC_MAX_PAGES {
        gate.check().map_err(|_| anyhow!("Epic library read stopped"))?;
        let library = fetch_library_page(client, &url, access_token, cursor.as_deref())?;
        for r in library.records {
            let Some(item) = r.catalog_item_id else { continue };
            if let Some(app) = r.app_name.filter(|a| !a.is_empty()) {
                app_names.insert(app, item.clone());
            }
            ids.push(item);
        }
        if page == 0 {
            state_token = library.state_token;
        }
        let Some(next) = library.next_cursor else {
            ids.sort();
            ids.dedup();
            return Ok(LibraryScan { ids, app_names, state_token });
        };
        if !seen.insert(next.clone()) {
            return Err(crate::store_unreadable::from_answer(moth_core::store_answer::epic_repeated_cursor()));
        }
        cursor = Some(next);
    }
    bail!("Epic's library has more than {EPIC_MAX_PAGES} pages, so the reload was stopped.")
}

/// Reads the state-token status answer. Only a clear "valid / unchanged" counts; see
/// src-tauri/README.md "Epic library paging and the state token".
pub fn epic_state_answer_is_valid(answer: &Value) -> bool {
    let flag = |k: &str| answer.get(k).and_then(Value::as_bool);
    if let Some(v) = flag("valid").or_else(|| flag("isValid")).or_else(|| flag("stateValid")) {
        return v;
    }
    ["status", "state"].iter().filter_map(|k| answer.get(*k).and_then(Value::as_str)).any(|s| matches!(s.to_ascii_lowercase().as_str(), "valid" | "unchanged"))
}

/// appName to catalogItemId from the library pages alone (no catalog lookups), for the play time answer when the full reload was skipped.
pub fn fetch_epic_app_names(ep: &EpicEndpoints, auth: &Value, gate: &Gate) -> Result<HashMap<String, String>> {
    Ok(fetch_library_ids(&http_client(), ep, access_token(auth, "epic")?, gate)?.app_names)
}

/// Asks Epic whether the library changed since `token`. Any failure is "don't know", which callers treat as changed.
pub fn epic_state_token_valid(ep: &EpicEndpoints, auth: &Value, token: &str) -> bool {
    let Some(access_token) = auth.get("access_token").and_then(Value::as_str) else { return false };
    let Ok(url) = epic_url(&ep.library, &["library", "api", "public", "stateToken", token, "status"]) else { return false };
    let Ok(resp) = http_client().get(url).bearer_auth(access_token).timeout(Duration::from_secs(15)).send() else { return false };
    if !resp.status().is_success() {
        return false;
    }
    bounded::json::<Value>(resp, bounded::ANSWER).map(|v| epic_state_answer_is_valid(&v)).unwrap_or(false)
}

/// Owned Epic games (+ install status, if wine_prefix is configured).
pub fn fetch_epic_library(auth: &Value, wine_prefix: Option<&str>) -> Result<HashMap<String, EpicOwnedGame>> {
    Ok(fetch_epic_library_from(&EpicEndpoints::production(), auth, wine_prefix)?.games)
}

pub fn fetch_epic_library_from(ep: &EpicEndpoints, auth: &Value, wine_prefix: Option<&str>) -> Result<EpicFetch> {
    fetch_epic_library_keeping(ep, auth, wine_prefix, &HashMap::new(), &Gate::default())
}

/// `fetch_epic_library_from`, where an id the catalog did not name keeps the name in `known`
/// (keyed `epic:<id>`) and only a never-seen id gets the `Epic <id>` placeholder.
pub fn fetch_epic_library_keeping(ep: &EpicEndpoints, auth: &Value, wine_prefix: Option<&str>, known: &HashMap<String, String>, gate: &Gate) -> Result<EpicFetch> {
    traced("epic", "epic library and catalog", |f: &EpicFetch| f.games.len(), || epic_library_request(ep, auth, wine_prefix, known, gate))
}

fn epic_library_request(ep: &EpicEndpoints, auth: &Value, wine_prefix: Option<&str>, known: &HashMap<String, String>, gate: &Gate) -> Result<EpicFetch> {
    let access_token = access_token(auth, "epic")?;
    let client = http_client();
    let LibraryScan { ids, app_names, state_token } = fetch_library_ids(&client, ep, access_token, gate)?;
    if ids.is_empty() {
        return Ok(EpicFetch { games: HashMap::new(), app_names, state_token, unconfirmed: HashSet::new() });
    }

    let mut titles: HashMap<String, CatalogItem> = HashMap::new();
    let mut unconfirmed: HashSet<String> = HashSet::new();
    let mut failed_batches = 0usize;
    for batch in ids.chunks(40) {
        gate.check().map_err(|_| anyhow!("Epic catalog read stopped"))?;
        match fetch_catalog_titles(&client, ep, access_token, batch) {
            Ok(found) => titles.extend(found),
            Err(e) => {
                failed_batches += 1;
                log::warn!("Epic catalog lookup failed for a batch of {}: {}", batch.len(), moth_core::diag_log::value(&format!("{e:#}")));
                unconfirmed.extend(batch.iter().map(|id| format!("epic:{id}")));
            }
        }
    }
    if failed_batches > 0 {
        log::warn!("Epic's catalog lookup failed for {failed_batches} batch(es); stored names are kept and those games are read again next sync");
    }

    let installed = epic_installed_ids(wine_prefix);
    let games = ids
        .into_iter()
        .map(|item_id| {
            let item = titles.remove(&item_id);
            let key = format!("epic:{item_id}");
            let name = item.as_ref().map(|i| i.title.clone()).or_else(|| known.get(&key).filter(|n| !n.is_empty()).cloned()).unwrap_or_else(|| format!("Epic {item_id}"));
            let is_installed = installed.as_ref().map(|set| set.contains(&item_id));
            (key, EpicOwnedGame { name, installed: is_installed, meta: item.map(|i| i.meta).unwrap_or_default() })
        })
        .collect();
    Ok(EpicFetch { games, app_names, state_token, unconfirmed })
}
