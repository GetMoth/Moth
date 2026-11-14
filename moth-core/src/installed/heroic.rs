//! Heroic's Amazon and sideloaded games, read from Heroic's own files. Pure: the caller reads the
//! text. Checked against Heroic's source (`src/backend/storeManagers/nile/` and `sideload/`):
//! - Amazon: `nile_config/nile/installed.json` is an array of `{id, version, path, size}`, and
//!   `nile_config/nile/library.json` an array of `{id, product: {id, title}}`; the two meet on the
//!   product id, which is also the app name `heroic://launch?appName=…&runner=nile` takes.
//! - Sideloaded: `sideload_apps/library.json` is `{"games": [GameInfo]}`, each with `app_name`,
//!   `title`, `is_installed` and `install.executable` (a full path). Web apps have no executable.

use std::collections::HashMap;

use serde_json::Value;

/// One game Heroic installed outside Epic and GOG.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroicApp {
    /// Heroic's runner name: `nile` (Amazon) or `sideload`.
    pub runner: &'static str,
    pub app_name: String,
    pub title: String,
    pub folder: Option<String>,
    /// The program, a full path, when Heroic records one (sideloaded apps).
    pub program: Option<String>,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// Amazon titles by product id, from `nile_config/nile/library.json`.
fn amazon_titles(library: Option<&str>) -> HashMap<String, String> {
    let Some(doc) = library.and_then(|t| serde_json::from_str::<Value>(t).ok()) else { return HashMap::new() };
    let Some(games) = doc.as_array() else { return HashMap::new() };
    games
        .iter()
        .filter_map(|g| {
            let product = g.get("product")?;
            let id = text(product, "id").or_else(|| text(g, "id"))?;
            Some((id, text(product, "title")?))
        })
        .collect()
}

/// Amazon games Heroic installed. A game the library doesn't name keeps its id as its name.
pub fn amazon(installed: &str, library: Option<&str>) -> Vec<HeroicApp> {
    let Ok(doc) = serde_json::from_str::<Value>(installed) else { return vec![] };
    let Some(rows) = doc.as_array() else { return vec![] };
    let titles = amazon_titles(library);
    rows.iter()
        .filter_map(|r| {
            let id = text(r, "id")?;
            let title = titles.get(&id).cloned().unwrap_or_else(|| id.clone());
            Some(HeroicApp { runner: "nile", folder: text(r, "path"), program: None, title, app_name: id })
        })
        .collect()
}

/// Folder of a full program path, on either kind of separator.
fn parent(path: &str) -> Option<String> {
    let cut = path.rfind(['/', '\\'])?;
    let drive_root = cut == 2 && path.as_bytes()[1] == b':';
    if drive_root {
        return Some(path[..=cut].to_string());
    }
    (cut > 0).then(|| path[..cut].to_string())
}

/// Sideloaded apps Heroic has installed with a program; web apps (no program) are left out.
pub fn sideload(library: &str) -> Vec<HeroicApp> {
    let Ok(doc) = serde_json::from_str::<Value>(library) else { return vec![] };
    let Some(games) = doc.get("games").and_then(Value::as_array) else { return vec![] };
    games
        .iter()
        .filter(|g| g.get("is_installed").and_then(Value::as_bool).unwrap_or(true))
        .filter_map(|g| {
            let app_name = text(g, "app_name")?;
            let program = g.get("install").and_then(|i| text(i, "executable"))?;
            let title = text(g, "title").unwrap_or_else(|| app_name.clone());
            Some(HeroicApp { runner: "sideload", folder: parent(&program), program: Some(program), title, app_name })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amazon_games_take_their_title_from_the_library() {
        let installed = r#"[{"id":"amzn1.adg.product.1","version":"v","path":"/games/heroic/Amazon/Quell","size":12},{"id":"amzn1.adg.product.2","path":"/g/x"}]"#;
        let library = r#"[{"id":"e1","product":{"id":"amzn1.adg.product.1","title":"Quell","productDetail":{}}}]"#;
        let games = amazon(installed, Some(library));
        assert_eq!(games.len(), 2);
        assert_eq!((games[0].title.as_str(), games[0].runner, games[0].folder.as_deref()), ("Quell", "nile", Some("/games/heroic/Amazon/Quell")));
        assert_eq!(games[1].title, "amzn1.adg.product.2", "no title: the id stands in");
        assert!(amazon("{}", None).is_empty() && amazon("not json", None).is_empty());
    }

    #[test]
    fn a_program_at_a_drive_root_has_the_drive_root_as_its_folder() {
        assert_eq!(parent(r"C:\Game.exe").as_deref(), Some(r"C:\"));
        assert_eq!(parent("D:/Game.exe").as_deref(), Some("D:/"));
        assert_eq!(parent(r"C:\Games\Game.exe").as_deref(), Some(r"C:\Games"));
        assert_eq!(parent("/game.exe"), None);
    }

    #[test]
    fn sideloaded_apps_need_a_program_and_to_be_installed() {
        let library = r#"{"games":[
            {"runner":"sideload","app_name":"a1","title":"Genshin Impact","install":{"executable":"/games/genshin/GenshinImpact.exe","platform":"Windows"},"is_installed":true},
            {"runner":"sideload","app_name":"a2","title":"A web app","install":{"platform":"Browser"},"browserUrl":"https://x","is_installed":true},
            {"runner":"sideload","app_name":"a3","title":"Gone","install":{"executable":"/g/gone.exe"},"is_installed":false},
            {"runner":"sideload","app_name":"a4","install":{"executable":"C:\\Games\\Celeste\\Celeste.exe"}}
        ]}"#;
        let apps = sideload(library);
        assert_eq!(apps.iter().map(|a| a.app_name.as_str()).collect::<Vec<_>>(), ["a1", "a4"]);
        assert_eq!(apps[0].folder.as_deref(), Some("/games/genshin"));
        assert_eq!(apps[1].folder.as_deref(), Some(r"C:\Games\Celeste"));
        assert_eq!(apps[1].title, "a4");
        assert!(sideload("[]").is_empty());
    }
}
