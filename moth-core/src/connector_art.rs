//! Pictures the store connectors already receive in answers Moth fetches anyway: PlayStation's play
//! history (`imageUrl`), Xbox's title history (`displayImage`, OpenXBL and the Microsoft-account
//! connector read the same titlehub shape), itch.io's owned keys (`game.cover_url`) and Nintendo's daily
//! summaries (`playedApps[].imageUri`). No request is made to find them. Each address must pass
//! `art_hosts`; the cover cache keeps the picture as `ArtKind::Connector`, the last real picture before
//! the generated placeholder. Plain data in, plain data out.

use serde_json::Value;

use crate::art_hosts::is_allowed_art_url;
use crate::stores::Store;

/// The longest address kept.
const MAX_URL_LEN: usize = 2048;
/// Xbox's titlehub still writes some store-image addresses as `http://`; that host serves the same
/// path over https, so only this host is moved to https. Every other plain-http address is dropped.
const HTTPS_UPGRADE: &[&str] = &["store-images.s-microsoft.com"];

/// The address as it may be fetched, or `None`.
pub fn usable(url: &str) -> Option<String> {
    let url = url.trim();
    if url.len() > MAX_URL_LEN {
        return None;
    }
    let url = match url.strip_prefix("http://") {
        Some(rest) if HTTPS_UPGRADE.iter().any(|h| rest.starts_with(&format!("{h}/"))) => format!("https://{rest}"),
        _ => url.to_string(),
    };
    is_allowed_art_url(&url).then_some(url)
}

fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn pair(appid: String, url: Option<&str>) -> Option<(String, String)> {
    Some((appid, usable(url?)?))
}

/// `{"titles": [{"titleId", "imageUrl" | "localizedImageUrl"}]}` from PlayStation's play history.
pub fn psn_images(body: &str) -> Vec<(String, String)> {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return vec![] };
    let rows = v.get("titles").and_then(Value::as_array).cloned().unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let id = r.get("titleId")?.as_str().filter(|id| id_ok(id))?;
            let url = ["imageUrl", "localizedImageUrl"].iter().find_map(|k| r.get(*k).and_then(Value::as_str));
            pair(format!("ps:{}", id.to_ascii_lowercase()), url)
        })
        .collect()
}

/// `{"titles": [{"titleId", "displayImage"}]}` from Xbox's title history (a bare list, or one inside
/// `content`, is read too).
pub fn xbox_images(body: &Value) -> Vec<(String, String)> {
    let body = body.get("content").filter(|c| c.is_object() || c.is_array()).unwrap_or(body);
    let Some(rows) = body.get("titles").and_then(Value::as_array).or_else(|| body.as_array()) else { return vec![] };
    rows.iter()
        .filter_map(|r| {
            let id = match r.get("titleId")? {
                Value::String(s) => s.trim().to_string(),
                Value::Number(n) => n.to_string(),
                _ => return None,
            };
            pair(Store::Xbox.appid(&id), r.get("displayImage").and_then(Value::as_str)).filter(|_| id_ok(&id))
        })
        .collect()
}

/// `{"owned_keys": [{"game": {"id", "cover_url"}}]}` from itch.io.
pub fn itch_images(body: &Value) -> Vec<(String, String)> {
    let Some(keys) = body.get("owned_keys").and_then(Value::as_array) else { return vec![] };
    keys.iter()
        .filter_map(|k| {
            let game = k.get("game")?;
            let id = match game.get("id")? {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.trim().to_string(),
                _ => return None,
            };
            pair(Store::Itch.appid(&id), game.get("cover_url").and_then(Value::as_str)).filter(|_| id_ok(&id))
        })
        .collect()
}

/// `{"items": [{"playedApps": [{"applicationId", "imageUri": {"large", ...}}]}]}` from Nintendo's
/// daily summaries; the largest size given.
pub fn nintendo_images(body: &str) -> Vec<(String, String)> {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return vec![] };
    let mut out: Vec<(String, String)> = Vec::new();
    for day in v.get("items").and_then(Value::as_array).into_iter().flatten() {
        for app in day.get("playedApps").and_then(Value::as_array).into_iter().flatten() {
            let Some(id) = app.get("applicationId").and_then(Value::as_str).filter(|id| id_ok(id)) else { continue };
            let uri = app.get("imageUri");
            let url = ["extraLarge", "large", "medium", "small"].iter().find_map(|k| uri.and_then(|u| u.get(*k)).and_then(Value::as_str)).or_else(|| uri.and_then(Value::as_str));
            if let Some(p) = pair(format!("switch:{}", id.to_ascii_lowercase()), url) {
                if !out.iter().any(|(a, _)| *a == p.0) {
                    out.push(p);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_https_addresses_on_the_listed_hosts_are_kept() {
        assert_eq!(usable("https://image.api.playstation.com/vulcan/ap/rnd/1.png").as_deref(), Some("https://image.api.playstation.com/vulcan/ap/rnd/1.png"));
        assert_eq!(usable("http://store-images.s-microsoft.com/image/apps.1").as_deref(), Some("https://store-images.s-microsoft.com/image/apps.1"), "the one host moved to https");
        for bad in ["http://image.api.playstation.com/x.png", "https://evil.example/x.png", "https://image.api.playstation.com.evil.example/x.png", "https://user:pw@img.itch.zone/a.png", "", "nope"] {
            assert_eq!(usable(bad), None, "{bad}");
        }
        assert_eq!(usable(&format!("https://img.itch.zone/{}", "a".repeat(MAX_URL_LEN))), None);
    }

    #[test]
    fn playstation_titles_give_their_image_by_appid() {
        let body = r#"{"titles":[{"titleId":"PPSA01234_00","name":"Elden Ring","imageUrl":"https://image.api.playstation.com/vulcan/a.png"},{"titleId":"CUSA1_00","localizedImageUrl":"https://image.api.playstation.com/cdn/b.png"},{"titleId":"../x","imageUrl":"https://image.api.playstation.com/c.png"},{"titleId":"CUSA2_00","imageUrl":"https://evil.example/d.png"}]}"#;
        assert_eq!(psn_images(body), [("ps:ppsa01234_00".to_string(), "https://image.api.playstation.com/vulcan/a.png".to_string()), ("ps:cusa1_00".to_string(), "https://image.api.playstation.com/cdn/b.png".to_string())]);
        assert!(psn_images("<html>").is_empty());
    }

    #[test]
    fn xbox_titles_give_their_display_image() {
        let body = json!({"titles": [
            {"titleId": "1001", "name": "Halo", "displayImage": "http://store-images.s-microsoft.com/image/apps.9"},
            {"titleId": 1002, "displayImage": "https://images-eds-ssl.xboxlive.com/image?url=abc"},
            {"titleId": "1003", "displayImage": "https://example.invalid/x.png"},
            {"titleId": "bad id", "displayImage": "https://store-images.s-microsoft.com/image/apps.1"}
        ]});
        assert_eq!(xbox_images(&body), [("xbox:1001".to_string(), "https://store-images.s-microsoft.com/image/apps.9".to_string()), ("xbox:1002".to_string(), "https://images-eds-ssl.xboxlive.com/image?url=abc".to_string())]);
        assert_eq!(xbox_images(&json!({"content": {"titles": [{"titleId": "7", "displayImage": "https://store-images.s-microsoft.com/i"}]}})).len(), 1);
    }

    #[test]
    fn itch_keys_give_their_game_cover() {
        let body = json!({"owned_keys": [{"game": {"id": 5, "title": "A", "cover_url": "https://img.itch.zone/aW1n/315x250%23c/a.png"}}, {"game": {"id": 6, "cover_url": null}}, {"game_id": 7}]});
        assert_eq!(itch_images(&body), [("itch:5".to_string(), "https://img.itch.zone/aW1n/315x250%23c/a.png".to_string())]);
    }

    #[test]
    fn nintendo_days_give_each_game_once_at_its_largest_size() {
        let host = "https://cdn-image-e0d67c509fb203858ebcb2fe3f88c2aa.baas.nintendo.com";
        let body = json!({"items": [
            {"playedApps": [{"applicationId": "0100F2C0115B6000", "title": "Zelda", "imageUri": {"small": format!("{host}/s"), "large": format!("{host}/l")}}]},
            {"playedApps": [{"applicationId": "0100F2C0115B6000", "imageUri": {"small": format!("{host}/other")}}, {"applicationId": "01", "imageUri": {"large": "https://evil.example/x"}}]}
        ]})
        .to_string();
        assert_eq!(nintendo_images(&body), [("switch:0100f2c0115b6000".to_string(), format!("{host}/l"))]);
    }
}
