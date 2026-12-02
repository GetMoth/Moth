//! The picture addresses the store connectors found in answers they fetched anyway
//! (`moth_core::connector_art`), kept in `connector_art.json` by appid. The cover cache downloads one
//! only for a game with no other picture (`ArtKind::Connector`, just before the placeholder). An
//! address is replaced when a store gives a new one and never removed by a sync that gave none, so a
//! failed or partial read never loses a picture Moth already knew about. See src-tauri/README.md
//! "Art for every game".

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

pub const FILE: &str = "connector_art.json";
/// More addresses than this are not kept: no library is that big, and the file stays small.
const MAX_ENTRIES: usize = 20_000;

/// Every known address, by appid; only ones that still pass the allow-list.
pub fn load(data_dir: &Path) -> HashMap<String, String> {
    let doc = crate::json_io::read_json(&data_dir.join(FILE)).unwrap_or_default();
    doc.as_object()
        .map(|m| m.iter().filter_map(|(appid, url)| Some((appid.clone(), moth_core::connector_art::usable(url.as_str()?)?))).collect())
        .unwrap_or_default()
}

/// Adds or updates the addresses a connector just read. A failure to write is logged and ignored:
/// the picture is a nicety, the sync goes on.
pub fn remember(data_dir: &Path, found: &[(String, String)]) {
    if found.is_empty() {
        return;
    }
    let path = data_dir.join(FILE);
    let mut doc = crate::json_io::read_json(&path).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let before = doc.clone();
    for (appid, url) in found {
        if doc.len() >= MAX_ENTRIES && !doc.contains_key(appid) {
            continue;
        }
        if let Some(url) = moth_core::connector_art::usable(url) {
            doc.insert(appid.clone(), Value::String(url));
        }
    }
    if doc != before {
        if let Err(e) = crate::json_io::write_json(&path, &Value::Object(doc)) {
            log::warn!("connector art not saved reason={}", moth_core::diag_log::value(&e.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_added_updated_and_never_dropped_by_a_read_without_them() {
        let dir = std::env::temp_dir().join(format!("moth-connector-art-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let ps = "https://image.api.playstation.com/vulcan/a.png".to_string();
        remember(&dir, &[("ps:a".into(), ps.clone()), ("ps:b".into(), "https://evil.example/x.png".into())]);
        assert_eq!(load(&dir), HashMap::from([("ps:a".to_string(), ps)]));
        let newer = "https://image.api.playstation.com/vulcan/b.png".to_string();
        remember(&dir, &[("ps:a".into(), newer.clone())]);
        remember(&dir, &[]);
        assert_eq!(load(&dir)["ps:a"], newer);
        std::fs::write(dir.join(FILE), r#"{"ps:a": "https://evil.example/x.png", "ps:c": 5}"#).unwrap();
        assert!(load(&dir).is_empty(), "an address edited into the file is checked again");
        std::fs::remove_dir_all(&dir).ok();
    }
}
