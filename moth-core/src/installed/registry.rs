//! GOG Galaxy's install records live in the Windows registry
//! (`HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\<id>`). The impure scanner asks `reg query` and hands
//! the text here, so reading the records stays pure and testable on any OS.

use std::collections::BTreeMap;

use super::{Found, Source};
use crate::stores::Store;

pub const GOG_KEY: &str = r"HKLM\SOFTWARE\WOW6432Node\GOG.com\Games";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RegKey {
    pub path: String,
    pub values: BTreeMap<String, String>,
}

/// The output of `reg query <key> /s`: a key line, then `    name    REG_SZ    value` lines.
pub fn parse_reg_query(text: &str) -> Vec<RegKey> {
    let mut keys: Vec<RegKey> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.trim().is_empty() {
            continue;
        }
        if !trimmed.starts_with(char::is_whitespace) {
            keys.push(RegKey { path: trimmed.trim().to_string(), values: BTreeMap::new() });
        } else if let (Some(key), Some((name, value))) = (keys.last_mut(), value_line(trimmed)) {
            key.values.insert(name, value);
        }
    }
    keys
}

fn value_line(line: &str) -> Option<(String, String)> {
    let body = line.trim_start();
    let kind_at = ["REG_SZ", "REG_EXPAND_SZ"].iter().filter_map(|k| body.find(&format!("    {k}    ")).map(|at| (at, k.len()))).min()?;
    let (at, kind_len) = kind_at;
    let name = body[..at].trim();
    let value = body[at + 4 + kind_len + 4..].trim();
    (!name.is_empty()).then(|| (name.to_string(), value.to_string()))
}

/// The value of one named entry in `reg query <key> /v <name>` output.
pub fn single_value(text: &str, name: &str) -> Option<String> {
    parse_reg_query(text).into_iter().find_map(|k| k.values.into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v)).filter(|v| !v.is_empty())
}

/// GOG Galaxy game records. `gameID` is the product id (the `gog:` appid); an entry with no folder is skipped.
pub fn gog_games(keys: &[RegKey]) -> Vec<Found> {
    keys.iter()
        .filter_map(|key| {
            let get = |n: &str| key.values.get(n).map(|v| v.trim()).filter(|v| !v.is_empty());
            let id = get("gameID").or_else(|| key.path.rsplit('\\').next().filter(|s| s.bytes().all(|b| b.is_ascii_digit())))?;
            let path = get("path")?;
            let name = get("gameName").unwrap_or(id);
            Some(Found::with_id(Source::Gog, Store::Gog, id, name, Some(path.to_string())))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOG: &str = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\GOG.com\\Games\\1207658924\r\n    gameID    REG_SZ    1207658924\r\n    gameName    REG_SZ    Cyberpunk 2077\r\n    path    REG_SZ    C:\\GOG Games\\Cyberpunk 2077\r\n    exe    REG_SZ    C:\\GOG Games\\Cyberpunk 2077\\bin\\x64\\Cyberpunk2077.exe\r\n    dependsOn    REG_SZ    \r\n\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\GOG.com\\Games\\1207658930\r\n    gameName    REG_SZ    Broken Record\r\n\r\n";

    #[test]
    fn registry_text_becomes_keys_with_their_values() {
        let keys = parse_reg_query(GOG);
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].values["gameName"], "Cyberpunk 2077");
        assert_eq!(keys[0].values["exe"], r"C:\GOG Games\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe");
        assert_eq!(keys[0].values["dependsOn"], "");
    }

    #[test]
    fn gog_games_need_a_folder_and_take_the_id_from_the_record_or_the_key() {
        let games = gog_games(&parse_reg_query(GOG));
        assert_eq!(games.len(), 1, "the record without a path is skipped");
        assert_eq!((games[0].ids.as_slice(), games[0].name.as_str()), (&["1207658924".to_string()][..], "Cyberpunk 2077"));
        let no_id = GOG.replace("    gameID    REG_SZ    1207658924\r\n", "");
        assert_eq!(gog_games(&parse_reg_query(&no_id))[0].ids, ["1207658924"], "falls back to the key name");
    }

    #[test]
    fn single_values_are_found_by_name_and_garbage_is_ignored() {
        let steam = "\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\n    SteamPath    REG_SZ    c:/program files (x86)/steam\n";
        assert_eq!(single_value(steam, "steampath").as_deref(), Some("c:/program files (x86)/steam"));
        assert_eq!(single_value("ERROR: The system was unable to find the specified registry key or value.", "SteamPath"), None);
        assert!(parse_reg_query("").is_empty() && parse_reg_query("    orphan    REG_SZ    x").is_empty());
    }
}
