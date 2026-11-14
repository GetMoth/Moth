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
use crate::key_http::{client, get_json, ConnectorNet, Failure};
use crate::sync_control::Gate;

/// The account's titles. `Ok(None)` when Cancel or a wipe came before the call. An answer that is
/// not a title list (an error object, `{}`) is a failure, never an empty library.
pub fn read_titles(lang: Lang, net: &ConnectorNet, auth: &KeyAuth, gate: &Gate) -> Result<Option<XboxList>, String> {
    let http = client(net.timeout).map_err(|f| f.sentence(lang, Store::Xbox))?;
    if gate.check().is_err() {
        return Ok(None);
    }
    let body = get_json(&http, Store::Xbox, &format!("{}/achievements", net.xbox), auth.key()).map_err(|f| f.sentence(lang, Store::Xbox))?;
    parse_titles(&body).map(Some).ok_or_else(|| Failure::Unreadable.sentence(lang, Store::Xbox))
}

fn history_of(store: &serde_json::Map<String, Value>, appid: &str) -> Vec<Value> {
    store.get(appid).and_then(|e| e.get("history")).and_then(Value::as_array).cloned().unwrap_or_default()
}

/// Writes each title's counts into `achievements.json` in the shape the other stores use:
/// `unlocked`, `total`, `fetched_at`, `history`, and an empty `list` (OpenXBL's title list has no
/// per-achievement detail). Titles without a count are left out. Returns how many were written.
pub fn save_achievements(data_dir: &Path, titles: &[XboxTitle], today: &str) -> Result<usize> {
    let path = data_dir.join("achievements.json");
    let mut store: serde_json::Map<String, Value> = crate::json_io::read_json(&path)?.as_object().cloned().unwrap_or_default();
    let mut written = 0;
    for title in titles {
        let Some(a) = &title.achievements else { continue };
        let id = appid(title);
        let history = crate::fetch::push_history_entry(&history_of(&store, &id), today, a.unlocked as usize);
        store.insert(id, json!({"unlocked": a.unlocked, "total": a.total, "fetched_at": today, "history": history, "list": []}));
        written += 1;
    }
    if written > 0 {
        crate::json_io::write_json(&path, &Value::Object(store))?;
    }
    Ok(written)
}
