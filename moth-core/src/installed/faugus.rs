use std::collections::HashSet;

use serde_json::Value;

use crate::data_io::{name_key, MAX_NAME_CHARS};
use crate::library_import::{is_launcher, MAX_GAMES};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaugusGame {
    pub id: String,
    pub name: String,
    pub directory: Option<String>,
    pub executable: Option<String>,
}

fn text(value: Option<&Value>) -> Option<String> {
    let t = value?.as_str()?.trim();
    (!t.is_empty()).then(|| t.chars().take(MAX_NAME_CHARS).collect())
}

fn path_text(value: Option<&Value>) -> Option<String> {
    let t = value?.as_str()?.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn parent_unix(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('/');
    let (dir, _) = trimmed.rsplit_once('/')?;
    (!dir.is_empty()).then(|| dir.to_string())
}

fn resolve_exe(raw: &str, prefix: Option<&str>) -> Option<String> {
    let raw = raw.trim();
    if raw.starts_with('/') {
        return Some(raw.to_string());
    }
    let rest = raw.strip_prefix("C:\\").or_else(|| raw.strip_prefix("c:\\")).or_else(|| raw.strip_prefix("C:/")).or_else(|| raw.strip_prefix("c:/"))?;
    let prefix = prefix.filter(|p| p.starts_with('/'))?;
    let rest = rest.replace('\\', "/");
    let rest = rest.trim_start_matches('/');
    if rest.is_empty() {
        return None;
    }
    Some(format!("{}/drive_c/{rest}", prefix.trim_end_matches('/')))
}

fn slug(raw: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

pub fn games(text_in: &str) -> Option<Vec<FaugusGame>> {
    let doc: Value = serde_json::from_str(text_in).ok()?;
    let list = doc.as_array()?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for entry in list.iter().take(MAX_GAMES) {
        let Some(name) = text(entry.get("title")).or_else(|| text(entry.get("name"))) else {
            continue;
        };
        let key = name_key(&name);
        if key.is_empty() || !seen.insert(key.clone()) {
            continue;
        }
        let path = path_text(entry.get("path"));
        let prefix = path_text(entry.get("prefix"));
        let exe_name = path.as_deref().map(file_name).unwrap_or("");
        if is_launcher(&name, exe_name) {
            continue;
        }
        let executable = path.as_deref().and_then(|p| resolve_exe(p, prefix.as_deref()));
        let directory = executable.as_deref().and_then(parent_unix).or_else(|| prefix.filter(|p| p.starts_with('/')));
        let id = text(entry.get("gameid")).as_deref().map(slug).filter(|s| !s.is_empty()).unwrap_or(key);
        out.push(FaugusGame { id, name, directory, executable });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_unix_and_wine_paths_and_skips_launchers() {
        let json = r#"[
            {"gameid": "hades", "title": "Hades", "path": "/home/mira/Games/Hades/x64/Hades.exe", "prefix": "/home/mira/Faugus/hades"},
            {"gameid": "celeste", "title": "Celeste", "path": "C:\\Games\\Celeste\\Celeste.exe", "prefix": "/home/mira/Faugus/celeste"},
            {"gameid": "battle-net", "title": "Battle.net", "path": "/home/mira/Faugus/bnet/drive_c/Battle.net.exe"},
            {"gameid": "only-prefix", "title": "Signalis", "path": "", "prefix": "/home/mira/Faugus/signalis"},
            "not-an-object"
        ]"#;
        let found = games(json).unwrap();
        assert_eq!(
            found,
            vec![
                FaugusGame {
                    id: "hades".into(),
                    name: "Hades".into(),
                    directory: Some("/home/mira/Games/Hades/x64".into()),
                    executable: Some("/home/mira/Games/Hades/x64/Hades.exe".into()),
                },
                FaugusGame {
                    id: "celeste".into(),
                    name: "Celeste".into(),
                    directory: Some("/home/mira/Faugus/celeste/drive_c/Games/Celeste".into()),
                    executable: Some("/home/mira/Faugus/celeste/drive_c/Games/Celeste/Celeste.exe".into()),
                },
                FaugusGame {
                    id: "only-prefix".into(),
                    name: "Signalis".into(),
                    directory: Some("/home/mira/Faugus/signalis".into()),
                    executable: None,
                },
            ]
        );
    }

    #[test]
    fn rejects_invalid_json_or_non_array() {
        assert_eq!(games("nope"), None);
        assert_eq!(games("{\"games\": []}"), None);
        assert_eq!(games("[]"), Some(vec![]));
    }

    #[test]
    fn ignores_bare_drive_root_as_executable() {
        let json = r#"[{"gameid": "root", "title": "Root Game", "path": "C:\\", "prefix": "/home/mira/Faugus/root"}]"#;
        let found = games(json).unwrap();
        assert_eq!(
            found,
            vec![FaugusGame {
                id: "root".into(),
                name: "Root Game".into(),
                directory: Some("/home/mira/Faugus/root".into()),
                executable: None,
            }]
        );
    }
}
