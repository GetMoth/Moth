//! Reading an Xbox library through OpenXBL: one call to `GET <base>/achievements`, which lists the
//! account's titles with their achievement counts (and any play time OpenXBL includes). The key is
//! sent as `X-Authorization`. The response shape is unverified against the live service; see
//! src-tauri/README.md "itch.io and Xbox connectors".

use std::path::Path;

use anyhow::Result;
use moth_core::stores::Store;
use moth_core::xbox::{appid, parse_titles, XboxList, XboxTitle};
use serde_json::{json, Value};

use crate::key_connector::KeyAuth;
use moth_core::i18n::Lang;
use crate::key_http::{client, get_json, get_json_capped, ConnectorNet, Failure};
use crate::sync_control::Gate;

/// The account's titles. `Ok(None)` when Cancel or a wipe came before the call. An answer that is
/// not a title list (an error object, `{}`) is a failure, never an empty library.
pub fn read_titles(lang: Lang, net: &ConnectorNet, auth: &KeyAuth, gate: &Gate) -> Result<Option<XboxList>, String> {
    let http = client(net.timeout).map_err(|f| f.sentence(lang, Store::Xbox))?;
    if gate.check().is_err() {
        return Ok(None);
    }
    let body = get_json_capped(&http, Store::Xbox, &format!("{}/achievements", net.xbox), auth.key(), crate::bounded::LIBRARY).map_err(|f| f.sentence(lang, Store::Xbox))?;
    parse_titles(&body).map(Some).ok_or_else(|| Failure::Unreadable.sentence(lang, Store::Xbox))
}

fn history_of(store: &serde_json::Map<String, Value>, appid: &str) -> Vec<Value> {
    store.get(appid).and_then(|e| e.get("history")).and_then(Value::as_array).cloned().unwrap_or_default()
}

/// Writes each title's counts into `achievements.json` in the shape the other stores use:
/// `unlocked`, `total`, `fetched_at`, `history`. The per-achievement `list` a title fetch stored
/// (`fetch_title_lists`) is kept, so a count refresh never empties the card's list. Titles without a
/// count are left out. Returns how many were written.
pub fn save_achievements(data_dir: &Path, titles: &[XboxTitle], today: &str) -> Result<usize> {
    let path = data_dir.join("achievements.json");
    let mut store: serde_json::Map<String, Value> = crate::json_io::read_json(&path)?.as_object().cloned().unwrap_or_default();
    let mut written = 0;
    for title in titles {
        let Some(a) = &title.achievements else { continue };
        let id = appid(title);
        let history = crate::fetch::push_history_entry(&history_of(&store, &id), today, a.unlocked as usize);
        let mut entry = store.get(&id).and_then(Value::as_object).cloned().unwrap_or_default();
        for (k, v) in [("unlocked", json!(a.unlocked)), ("total", json!(a.total)), ("fetched_at", json!(today)), ("history", json!(history))] {
            entry.insert(k.into(), v);
        }
        entry.entry("list").or_insert_with(|| json!([]));
        store.insert(id, Value::Object(entry));
        written += 1;
    }
    if written > 0 {
        crate::json_io::write_json(&path, &Value::Object(store))?;
    }
    Ok(written)
}

/// OpenXBL's per-title achievements for the signed-in account. UNVERIFIED path: OpenXBL's documentation
/// could not be read from here; `/achievements/player/{xuid}/{titleId}` is its "player achievements for
/// a title" route as remembered, passing Xbox Live's contract-2 answer through.
pub const TITLE_ACHIEVEMENTS: &str = "/achievements/player/{xuid}/{titleId}";

/// One page of a title's achievements. OpenXBL's paging token goes into the query percent-encoded,
/// so a token holding `+`, `/`, `=` or `&` reaches OpenXBL as it was sent.
fn title_page_url(base: &str, xuid: &str, title_id: &str, next: Option<&str>) -> Option<reqwest::Url> {
    let path = TITLE_ACHIEVEMENTS.replace("{xuid}", xuid).replace("{titleId}", title_id);
    let mut url = reqwest::Url::parse(&format!("{base}{path}")).ok()?;
    if let Some(token) = next {
        url.query_pairs_mut().append_pair("continuationToken", token);
    }
    Some(url)
}

/// The per-achievement lists of the titles whose counts moved (G4), through OpenXBL with the key, at
/// OpenXBL's gentle pace. Best effort: it never fails the sync.
pub fn fetch_title_lists(net: &ConnectorNet, auth: &KeyAuth, data_dir: &Path, titles: &[XboxTitle], today: &str, gate: &Gate) -> crate::console_achievements::Outcome {
    use crate::console_achievements::{miss_of, Miss, Pace};
    let Ok(http) = client(net.timeout) else { return Default::default() };
    let page = |title_id: &str, next: Option<&str>| -> Result<Value, Miss> {
        let url = title_page_url(&net.xbox, &auth.user_id, title_id, next).ok_or(Miss::Failed)?;
        get_json(&http, Store::Xbox, url.as_str(), auth.key()).map_err(|f| match f {
            Failure::Status(code) => miss_of(code),
            _ => Miss::Failed,
        })
    };
    match crate::console_achievements::xbox(&page, data_dir, titles, today, Pace::OPENXBL, &|| gate.check().is_err()) {
        Ok(out) => {
            log::info!("xbox achievements (OpenXBL): {} lists, {} failed{}", out.written, out.failed, out.stopped.map(|s| format!(", stopped: {s}")).unwrap_or_default());
            out
        }
        Err(e) => {
            log::warn!("xbox achievements (OpenXBL) not saved: {e:#}");
            Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_openxbl_paging_token_is_sent_percent_encoded_and_reads_back_whole() {
        let base = "https://xbl.io/api/v2";
        let first = title_page_url(base, "2533", "1001", None).unwrap();
        assert_eq!(first.as_str(), "https://xbl.io/api/v2/achievements/player/2533/1001");
        let token = "a+b/c=d&e f#g";
        let next = title_page_url(base, "2533", "1001", Some(token)).unwrap();
        assert_eq!(next.as_str(), "https://xbl.io/api/v2/achievements/player/2533/1001?continuationToken=a%2Bb%2Fc%3Dd%26e+f%23g");
        let pairs: Vec<(String, String)> = next.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
        assert_eq!(pairs, [("continuationToken".to_string(), token.to_string())], "one pair, the token as OpenXBL sent it");
        assert!(title_page_url("not a base", "2533", "1001", None).is_none(), "an unusable address is a failed page, not a panic");
    }
}
