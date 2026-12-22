use std::collections::HashSet;

use crate::data_io::{name_key, MAX_NAME_CHARS};
use crate::library_import::bottles::{is_too_large, BottleFile, BottlesFiles};
use crate::library_import::yaml::{self, Node};
use crate::library_import::{is_launcher, MAX_GAMES};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BottlesGame {
    pub id: String,
    pub name: String,
    pub directory: Option<String>,
    pub executable: Option<String>,
}

fn text(node: Option<&Node>) -> Option<String> {
    let t = node?.as_str()?.trim();
    (!t.is_empty()).then(|| t.chars().take(MAX_NAME_CHARS).collect())
}

fn path_text(node: Option<&Node>) -> Option<String> {
    let t = node?.as_str()?.trim();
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

fn resolve_unix_path(raw: &str, base: &str, bottle_folder: Option<&str>) -> Option<String> {
    let raw = raw.trim();
    if raw.starts_with('/') {
        return Some(raw.to_string());
    }
    let rest = raw.strip_prefix("C:\\").or_else(|| raw.strip_prefix("c:\\")).or_else(|| raw.strip_prefix("C:/")).or_else(|| raw.strip_prefix("c:/"))?;
    let bottle = bottle_folder.filter(|b| !b.is_empty())?;
    let rest = rest.replace('\\', "/");
    let rest = rest.trim_start_matches('/');
    if rest.is_empty() {
        return None;
    }
    if bottle.starts_with('/') {
        return Some(format!("{}/drive_c/{rest}", bottle.trim_end_matches('/')));
    }
    let base = base.trim_end_matches('/');
    Some(format!("{base}/bottles/{bottle}/drive_c/{rest}"))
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

struct Reader<'a> {
    base: &'a str,
    seen_ids: HashSet<String>,
    seen_names: HashSet<(String, String)>,
    out: Vec<BottlesGame>,
}

impl<'a> Reader<'a> {
    fn program(&mut self, bottle: &str, bottle_folder: Option<&str>, program: &Node) {
        if self.out.len() >= MAX_GAMES {
            return;
        }
        let exe_field = path_text(program.get("executable"));
        let path_field = path_text(program.get("path"));
        let folder_field = path_text(program.get("folder"));
        let exe_name = exe_field.as_deref().map(file_name).or_else(|| path_field.as_deref().map(file_name));
        let Some(name) = text(program.get("name")).or_else(|| exe_name.map(|e| e.rsplit_once('.').map_or(e, |(stem, _)| stem).to_string())) else {
            return;
        };
        let raw_id = text(program.get("id"));
        if let Some(id) = &raw_id {
            self.seen_ids.insert(id.clone());
        }
        let key = name_key(&name);
        if key.is_empty() || !self.seen_names.insert((name_key(bottle), key.clone())) {
            return;
        }
        if program.get("removed").is_some_and(Node::is_true) {
            return;
        }
        if is_launcher(&name, exe_name.unwrap_or("")) {
            return;
        }
        let resolved_exe = path_field.as_deref().and_then(|p| resolve_unix_path(p, self.base, bottle_folder));
        let resolved_dir = folder_field
            .as_deref()
            .and_then(|f| resolve_unix_path(f, self.base, bottle_folder))
            .or_else(|| resolved_exe.as_deref().and_then(parent_unix));
        let executable = resolved_exe.or_else(|| match (&resolved_dir, exe_name) {
            (Some(dir), Some(exe)) if !exe.is_empty() => Some(format!("{}/{exe}", dir.trim_end_matches('/'))),
            _ => None,
        });
        let id = raw_id.as_deref().map(slug).filter(|s| !s.is_empty()).unwrap_or(key);
        self.out.push(BottlesGame { id, name, directory: resolved_dir, executable });
    }

    fn bottle(&mut self, file: &BottleFile) {
        if is_too_large(&file.text) {
            return;
        }
        let Ok(config) = yaml::parse(&file.text) else { return };
        let bottle = text(config.get("Name")).unwrap_or_else(|| file.folder.clone());
        let mut programs: Vec<&Node> = config.get("External_Programs").map(Node::entries).unwrap_or_default().iter().map(|(_, p)| p).collect();
        programs.sort_by_key(|p| text(p.get("name")).unwrap_or_default().to_lowercase());
        for program in programs {
            self.program(&bottle, Some(&file.folder), program);
        }
    }

    fn library(&mut self, library_text: &str) {
        if is_too_large(library_text) {
            return;
        }
        let Ok(library) = yaml::parse(library_text) else { return };
        let mut entries: Vec<&Node> = library.entries().iter().map(|(_, e)| e).collect();
        entries.sort_by_key(|e| text(e.get("name")).unwrap_or_default().to_lowercase());
        for entry in entries {
            if text(entry.get("id")).is_some_and(|id| self.seen_ids.contains(&id)) {
                continue;
            }
            let bottle = entry.get("bottle").and_then(|b| text(b.get("name"))).unwrap_or_default();
            let bottle_folder = entry.get("bottle").and_then(|b| path_text(b.get("path")));
            self.program(&bottle, bottle_folder.as_deref(), entry);
        }
    }
}

pub fn games(files: &BottlesFiles, base: &str) -> Vec<BottlesGame> {
    let mut reader = Reader { base, seen_ids: HashSet::new(), seen_names: HashSet::new(), out: Vec::new() };
    for file in &files.bottles {
        reader.bottle(file);
    }
    if let Some(library) = &files.library {
        reader.library(library);
    }
    reader.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_unix_and_drive_c_folders_and_skips_launchers_and_removed() {
        let files = BottlesFiles {
            bottles: vec![BottleFile {
                folder: "Games".into(),
                text: r#"Name: Games
External_Programs:
    p1:
        id: hades-id
        name: Hades
        folder: /home/mira/Games/Hades
        path: /home/mira/Games/Hades/x64/Hades.exe
        executable: Hades.exe
    p2:
        id: celeste-id
        name: Celeste
        path: C:\Games\Celeste\Celeste.exe
        executable: Celeste.exe
    p3:
        id: old-id
        name: Old Game
        path: C:\Games\Old\Old.exe
        removed: true
    p4:
        id: bnet-id
        name: Battle.net Launcher
        executable: Battle.net.exe
"#
                .into(),
            }],
            ..BottlesFiles::default()
        };
        let found = games(&files, "/home/mira/.local/share/bottles");
        assert_eq!(
            found,
            vec![
                BottlesGame {
                    id: "celeste-id".into(),
                    name: "Celeste".into(),
                    directory: Some("/home/mira/.local/share/bottles/bottles/Games/drive_c/Games/Celeste".into()),
                    executable: Some("/home/mira/.local/share/bottles/bottles/Games/drive_c/Games/Celeste/Celeste.exe".into()),
                },
                BottlesGame {
                    id: "hades-id".into(),
                    name: "Hades".into(),
                    directory: Some("/home/mira/Games/Hades".into()),
                    executable: Some("/home/mira/Games/Hades/x64/Hades.exe".into()),
                },
            ]
        );
    }

    #[test]
    fn resolves_absolute_custom_bottle_paths_and_rejects_bare_drive_root() {
        let files = BottlesFiles {
            bottles: vec![BottleFile {
                folder: "/mnt/games/CustomBottle".into(),
                text: r#"Name: Custom
External_Programs:
    p1:
        id: hollow-id
        name: Hollow Knight
        path: C:\Games\Hollow\hollow.exe
        executable: hollow.exe
    p2:
        id: root-id
        name: Root Only
        path: C:\
"#
                .into(),
            }],
            ..BottlesFiles::default()
        };
        let found = games(&files, "/home/mira/.local/share/bottles");
        assert_eq!(
            found,
            vec![
                BottlesGame {
                    id: "hollow-id".into(),
                    name: "Hollow Knight".into(),
                    directory: Some("/mnt/games/CustomBottle/drive_c/Games/Hollow".into()),
                    executable: Some("/mnt/games/CustomBottle/drive_c/Games/Hollow/hollow.exe".into()),
                },
                BottlesGame {
                    id: "root-id".into(),
                    name: "Root Only".into(),
                    directory: None,
                    executable: None,
                },
            ]
        );
    }
}
