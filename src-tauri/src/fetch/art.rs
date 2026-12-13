use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use moth_core::art_image::{accept_download, sniff_extension, MAX_ART_BYTES, MIN_ART_BYTES};
use moth_core::covers::{sanitize_art_key, ArtKind, RETRY_MISS_AFTER_DAYS};
use moth_core::stores::{external_id, Store};
use moth_core::sync::{SyncPhase, SyncProgress};
use serde_json::Value;

use crate::art_net::{Fetcher, HttpFetcher, Reply, Want};
use crate::bounded;
use crate::commands::ART_EXTENSIONS;
use crate::cover_files::{clear_miss, days_since, mark_miss, path_for, store_kind, ArtIndex, MissKind};
use crate::sync_control::{Gate, Stop};

use super::{access_token, catalog_items, http_client, read_map, EpicEndpoints};

/// Tall store art is saved under the store kind (`cover`), never `portrait`, which the cover cache
/// treats as a picture the person's account or the person chose.
const STORE_ART: ArtKind = ArtKind::Cover;

enum ArtOutcome {
    Saved,
    /// The server answered and had nothing usable; asked again after `RETRY_MISS_AFTER_DAYS`.
    Nothing,
    Retry,
}

fn art_file_is_usable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    if meta.len() == 0 {
        return true;
    }
    let mut head = [0u8; 12];
    let readable = std::fs::File::open(path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)).is_ok();
    readable && sniff_extension(&head).is_some() && (MIN_ART_BYTES as u64..=MAX_ART_BYTES as u64).contains(&meta.len())
}

/// Whether this store art is settled: a usable file of the cover or portrait kind (an empty one is
/// an older "nothing there" marker), or a miss newer than `RETRY_MISS_AFTER_DAYS`. A file that is
/// not a picture (an error page saved as art) is removed so it can be fetched again.
fn store_art_settled(art_dir: &Path, key: &str, index: &ArtIndex) -> bool {
    let mut settled = false;
    for kind in [ArtKind::Cover, ArtKind::Portrait] {
        for ext in ART_EXTENSIONS {
            let path = path_for(art_dir, key, kind, ext);
            if path.exists() {
                if art_file_is_usable(&path) {
                    settled = true;
                } else {
                    if let Err(e) = std::fs::remove_file(&path) {
                        log::warn!("could not remove the unusable art file {}: {e}", path.display());
                    }
                }
            }
        }
    }
    settled || index.miss(key, MissKind::Store).is_some_and(|t| days_since(t, std::time::SystemTime::now()) < RETRY_MISS_AFTER_DAYS)
}

/// One validated download: allow-listed address, image content type, size cap, magic bytes and a
/// plausible shape, then a temp file renamed into place.
fn download_store_art(fetcher: &dyn Fetcher, url: &str, art_dir: &Path, key: &str) -> ArtOutcome {
    match fetcher.get(url, Want::Image) {
        Reply::Transient => ArtOutcome::Retry,
        Reply::NotFound | Reply::Declined | Reply::Unusable => ArtOutcome::Nothing,
        Reply::Body(bytes) => match accept_download(&bytes) {
            Some(found) if store_kind(art_dir, key, STORE_ART, found.ext, &bytes) => {
                clear_miss(art_dir, key, MissKind::Store);
                ArtOutcome::Saved
            }
            Some(_) => ArtOutcome::Retry,
            None => ArtOutcome::Nothing,
        },
    }
}

fn settle_store_art(fetcher: &dyn Fetcher, url: &str, art_dir: &Path, key: &str) -> bool {
    match download_store_art(fetcher, url, art_dir, key) {
        ArtOutcome::Saved => true,
        ArtOutcome::Nothing => {
            mark_miss(art_dir, key, MissKind::Store);
            true
        }
        ArtOutcome::Retry => false,
    }
}

pub struct ArtSummary {
    pub checked: usize,
    pub fully_cached: usize,
    pub left: usize,
    pub stop: Option<Stop>,
}

/// Library thumbnail (saved as the store `cover`) for owned Steam games (no hero art: nothing reads it), cached
/// to data_dir/art/ so the UI never hot-links Steam's CDN. Undocumented
/// but long-stable asset paths -- every third-party Steam tool relies on
/// them the same way. Fetch-once, like genres, since art doesn't change.
pub fn fetch_art(data_dir: &Path, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>, gate: &Gate, progress: &dyn Fn(SyncProgress)) -> Result<ArtSummary> {
    fetch_art_from(&HttpFetcher::new(), "https://cdn.cloudflare.steamstatic.com", data_dir, games, limit, gate, progress)
}

pub(super) fn fetch_art_from(fetcher: &dyn Fetcher, cdn: &str, data_dir: &Path, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>, gate: &Gate, progress: &dyn Fn(SyncProgress)) -> Result<ArtSummary> {
    let art_dir = data_dir.join("art");
    std::fs::create_dir_all(&art_dir)?;

    let index = ArtIndex::scan(&art_dir);
    let mut pending: Vec<(&String, &crate::repo::OwnedGame)> = games
        .iter()
        .filter(|(appid, _)| Store::of(appid) == Store::Steam && sanitize_art_key(appid).is_some_and(|key| !store_art_settled(&art_dir, &key, &index)))
        .collect();
    pending.sort_by_key(|a| std::cmp::Reverse(a.1.playtime_minutes));
    let pending_count = pending.len();
    pending.truncate(limit.unwrap_or(usize::MAX));

    let mut checked = 0;
    let mut incomplete = 0;
    let mut stop = None;
    for (appid, _) in &pending {
        if let Err(s) = gate.check() {
            stop = Some(s);
            break;
        }
        if !download_game_art(fetcher, cdn, &art_dir, appid) {
            incomplete += 1;
        }
        checked += 1;
        progress(moth_core::sync::progress("steam", SyncPhase::Art, checked as u32, pending.len() as u32));
    }

    Ok(ArtSummary { checked, fully_cached: checked - incomplete, left: pending_count - checked, stop })
}

fn download_game_art(fetcher: &dyn Fetcher, cdn: &str, art_dir: &Path, appid: &str) -> bool {
    let Some(key) = sanitize_art_key(appid) else { return false };
    match download_store_art(fetcher, &format!("{cdn}/steam/apps/{appid}/library_600x900_2x.jpg"), art_dir, &key) {
        ArtOutcome::Saved => true,
        ArtOutcome::Retry => false,
        ArtOutcome::Nothing => settle_store_art(fetcher, &format!("{cdn}/steam/apps/{appid}/library_600x900.jpg"), art_dir, &key),
    }
}

pub(super) const EPIC_IMAGE_TYPES: [&str; 3] = ["DieselGameBoxTall", "DieselGameBox", "Thumbnail"];

pub(super) fn needs_epic_image_lookup(item_id: &str, cache: &serde_json::Map<String, Value>) -> bool {
    !cache.get(item_id).is_some_and(Value::is_string)
}

pub(super) fn fetch_catalog_images(client: &reqwest::blocking::Client, catalog: &str, access_token: &str, batch: &[String]) -> Result<HashMap<String, Option<String>>> {
    let resp = catalog_items(client, catalog, access_token, batch)?;
    if !resp.status().is_success() {
        log::warn!("Epic art: catalog image lookup answered {}, left for next run", resp.status());
        return Ok(HashMap::new());
    }
    let catalog: HashMap<String, Value> = bounded::json(resp, bounded::PAGE)?;
    Ok(catalog
        .into_iter()
        .map(|(item_id, entry)| {
            let images: HashMap<String, String> = entry
                .get("keyImages")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(|img| Some((img.get("type")?.as_str()?.to_string(), img.get("url")?.as_str()?.to_string()))).collect())
                .unwrap_or_default();
            let url = EPIC_IMAGE_TYPES.iter().find_map(|t| images.get(*t).cloned());
            (item_id, url)
        })
        .collect())
}

/// Cover art for owned Epic games. Epic has no simple CDN-by-id convention
/// the way Steam does, so this goes through the same catalog API
/// fetch_epic_library uses for titles, reading each item's keyImages --
/// cached forever to data_dir/epic_images.json (a URL, or null for
/// "checked, nothing usable"), same fetch-once spirit as Steam's art.
pub fn fetch_epic_art(data_dir: &Path, endpoints: &EpicEndpoints, auth: Option<&Value>, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>, gate: &Gate, progress: &dyn Fn(SyncProgress)) -> Result<usize> {
    fetch_epic_art_with((&HttpFetcher::new(), endpoints), data_dir, auth, games, limit, gate, progress)
}

pub(super) fn fetch_epic_art_with((fetcher, endpoints): (&dyn Fetcher, &EpicEndpoints), data_dir: &Path, auth: Option<&Value>, games: &HashMap<String, crate::repo::OwnedGame>, limit: Option<usize>, gate: &Gate, progress: &dyn Fn(SyncProgress)) -> Result<usize> {
    let Some(auth) = auth else { return Ok(0) };
    let access_token = access_token(auth, "epic")?;

    let mut ids: Vec<String> = games.keys().filter(|appid| Store::of(appid) == Store::Epic).map(|appid| external_id(appid).to_string()).collect();
    ids.sort();
    if ids.is_empty() {
        return Ok(0);
    }

    let art_dir = data_dir.join("art");
    std::fs::create_dir_all(&art_dir)?;
    let pending = unsettled_epic_ids(ids, &art_dir, limit);
    if pending.is_empty() {
        return Ok(0);
    }

    let images_path = data_dir.join("epic_images.json");
    let mut cache = read_map(&images_path)?;
    let to_look_up: Vec<String> = pending.iter().filter(|i| needs_epic_image_lookup(i, &cache)).cloned().collect();

    let client = http_client();
    refresh_epic_image_cache(&client, &endpoints.catalog, access_token, &to_look_up, &mut cache, gate);
    if gate.check() != Err(Stop::Wiping) {
        crate::json_io::write_json(&images_path, &Value::Object(cache.clone()))?;
    }

    let mut checked = 0;
    for (n, item_id) in pending.iter().enumerate() {
        if gate.check().is_err() {
            break;
        }
        if let Some(key) = epic_art_key(item_id) {
            if download_epic_art_item(fetcher, &art_dir, &key, item_id, &cache) {
                checked += 1;
            }
        }
        progress(moth_core::sync::progress("epic", SyncPhase::Art, (n + 1) as u32, pending.len() as u32));
    }
    Ok(checked)
}

fn epic_art_key(item_id: &str) -> Option<String> {
    sanitize_art_key(&format!("epic:{item_id}"))
}

pub(super) fn unsettled_epic_ids(ids: Vec<String>, art_dir: &Path, limit: Option<usize>) -> Vec<String> {
    let index = ArtIndex::scan(art_dir);
    let mut pending: Vec<String> = ids.into_iter().filter(|i| epic_art_key(i).is_some_and(|key| !store_art_settled(art_dir, &key, &index))).collect();
    pending.truncate(limit.unwrap_or(usize::MAX));
    pending
}

fn merge_images_into_cache(images: HashMap<String, Option<String>>, cache: &mut serde_json::Map<String, Value>) {
    for (item_id, url) in images {
        cache.insert(item_id, url.map(Value::String).unwrap_or(Value::Null));
    }
}

fn refresh_epic_image_cache(client: &reqwest::blocking::Client, catalog: &str, access_token: &str, to_look_up: &[String], cache: &mut serde_json::Map<String, Value>, gate: &Gate) {
    for batch in to_look_up.chunks(40) {
        if gate.check().is_err() {
            break;
        }
        match fetch_catalog_images(client, catalog, access_token, batch) {
            Ok(images) => merge_images_into_cache(images, cache),
            Err(e) => log::warn!("Epic art: catalog lookup failed for a batch ({e}), left for next run"),
        }
    }
}

fn download_epic_art_item(fetcher: &dyn Fetcher, art_dir: &Path, key: &str, item_id: &str, cache: &serde_json::Map<String, Value>) -> bool {
    match cache.get(item_id) {
        Some(Value::String(url)) => settle_store_art(fetcher, url, art_dir, key),
        Some(Value::Null) => {
            mark_miss(art_dir, key, MissKind::Store);
            true
        }
        _ => false,
    }
}
