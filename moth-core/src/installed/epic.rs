//! Epic Games Launcher manifests: `Data/Manifests/<id>.item`, one JSON file per installed game.

use serde_json::Value;

use super::Found;
use super::Source;
use crate::stores::Store;

/// A separately installed add-on (its `MainGameAppName` is another app) or an Unreal Engine install
/// has a manifest next to the games'; neither is a game in the library.
fn is_add_on_or_engine(doc: &Value) -> bool {
    let field = |key: &str| doc.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let app = field("AppName");
    if let (Some(main), Some(app)) = (field("MainGameAppName"), app) {
        if main != app {
            return true;
        }
    }
    let engine_name = app.is_some_and(|a| a.starts_with("UE_"));
    let categories = doc.get("AppCategories").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    engine_name || categories.into_iter().any(|c| matches!(c.to_ascii_lowercase().as_str(), "engines" | "addons" | "digitalextras") || c.to_ascii_lowercase().starts_with("addons/"))
}

/// One `.item` file as an install. `None` for a manifest that is not a finished install of a game:
/// unreadable JSON, no location, or `bIsIncompleteInstall`.
pub fn item(text: &str) -> Option<Found> {
    let doc: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    if doc.get("bIsIncompleteInstall").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    if is_add_on_or_engine(&doc) {
        return None;
    }
    let field = |key: &str| doc.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let location = field("InstallLocation")?;
    let mut ids: Vec<String> = Vec::new();
    for id in [field("CatalogItemId"), field("AppName")].into_iter().flatten() {
        if !ids.iter().any(|i| i == id) {
            ids.push(id.to_string());
        }
    }
    let name = field("DisplayName").or_else(|| field("AppName"))?;
    Some(Found { source: Source::Epic, store: Some(Store::Epic), ids, name: name.to_string(), path: Some(location.to_string()), exe: None })
}

/// The newest part of `installations.jsonl` the parser looks at: the last bytes and lines of the
/// append-only log. A caller reading the file should read at most `NATIVE_MAX_BYTES` from its end.
pub const NATIVE_MAX_BYTES: usize = 4 * 1024 * 1024;
pub const NATIVE_MAX_LINES: usize = 20_000;

/// The last `max_lines` lines of `input` that fit in its last `max_bytes` bytes, never starting
/// mid-line: a cut that lands inside a line drops that partial line.
pub fn tail_lines(input: &str, max_bytes: usize, max_lines: usize) -> &str {
    let mut start = 0;
    if input.len() > max_bytes {
        start = input.len() - max_bytes;
        while !input.is_char_boundary(start) {
            start += 1;
        }
        let cut_mid_line = input.as_bytes()[start - 1] != b'\n';
        if cut_mid_line {
            start = input[start..].find('\n').map_or(input.len(), |i| start + i + 1);
        }
    }
    let mut kept = &input[start..];
    let lines = kept.lines().count();
    if lines > max_lines {
        let skip = lines - max_lines;
        let offset = kept.split_inclusive('\n').take(skip).map(str::len).sum::<usize>();
        kept = &kept[offset..];
    }
    kept
}

/// One install of Epic's native Linux launcher, from its `installations.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeInstall {
    /// Epic's catalog item id: the same id as Moth's `epic:<id>` library games.
    pub item_id: String,
    pub dir: String,
    /// File name only; `None` when the record has none or it was not a plain file name.
    pub executable: Option<String>,
    pub platform: Option<String>,
}

impl NativeInstall {
    pub fn found(&self) -> Found {
        let name = self.dir.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or(&self.item_id).to_string();
        Found { exe: self.executable.clone(), ..Found::with_id(Source::Epic, Store::Epic, self.item_id.clone(), name, Some(self.dir.clone())) }
    }
}

fn plain_file_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty() && name != "." && !name.contains("..") && !name.contains(['/', '\\', '\0'])).then(|| name.to_string())
}

fn is_removal(doc: &Value) -> bool {
    let flag = |key: &str| doc.get(key).and_then(Value::as_bool).unwrap_or(false);
    let state = doc.get("state").and_then(Value::as_str).map(str::to_ascii_lowercase).unwrap_or_default();
    flag("removed") || flag("deleted") || flag("uninstalled") || state.contains("uninstall") || state == "removed" || state == "deleted"
}

fn native_entry(doc: &Value) -> Option<NativeInstall> {
    let text = |key: &str| doc.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let dir = text("dir").filter(|d| !d.contains('\0'))?;
    Some(NativeInstall {
        item_id: text("itemId")?.to_string(),
        dir: dir.to_string(),
        executable: text("launchExecutable").and_then(plain_file_name),
        platform: text("platform").map(String::from),
    })
}

/// The installs recorded by the native launcher's append-only `installations.jsonl`. Lines are
/// read in order and the last one per `installationId` decides: a `complete: true` line makes the
/// install current, a later `complete: false` line (an update in progress) leaves the last complete
/// one in force, and a line that looks like a removal (unverified field names) drops it. Header,
/// malformed, id-less and unknown lines are skipped; unknown fields are ignored. Order is by first
/// appearance of the installation. A long log is read from its tail (`tail_lines`), so the newest
/// lines always win.
pub fn native_installations(jsonl: &str) -> Vec<NativeInstall> {
    let mut order: Vec<String> = Vec::new();
    let mut current: std::collections::HashMap<String, Option<NativeInstall>> = std::collections::HashMap::new();
    for line in tail_lines(jsonl.trim_start_matches('\u{feff}'), NATIVE_MAX_BYTES, NATIVE_MAX_LINES).lines() {
        let Ok(doc) = serde_json::from_str::<Value>(line) else { continue };
        let Some(id) = doc.get("installationId").and_then(Value::as_str).filter(|i| !i.is_empty()) else { continue };
        if !current.contains_key(id) {
            order.push(id.to_string());
            current.insert(id.to_string(), None);
        }
        if is_removal(&doc) {
            current.insert(id.to_string(), None);
        } else if doc.get("complete").and_then(Value::as_bool) == Some(true) {
            if let Some(entry) = native_entry(&doc) {
                current.insert(id.to_string(), Some(entry));
            }
        }
    }
    order.iter().filter_map(|id| current.remove(id).flatten()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: &str = r#"{
  "FormatVersion": 0,
  "bIsIncompleteInstall": false,
  "LauncherInstallationGuid": "7B1E4A8C4F4E0B0C2B2B2A9F9C3C0D11",
  "DisplayName": "Hades II",
  "InstallLocation": "C:\\Program Files\\Epic Games\\HadesII",
  "InstallSize": 12345678901,
  "CatalogItemId": "9c1b5f3e8f4d4f2d9d6b6a7b8c9d0e1f",
  "CatalogNamespace": "abc",
  "AppName": "Sparrow",
  "MainGameAppName": "Sparrow"
}"#;

    #[test]
    fn a_finished_install_gives_both_ids_its_name_and_folder() {
        let found = item(ITEM).unwrap();
        assert_eq!(found.ids, ["9c1b5f3e8f4d4f2d9d6b6a7b8c9d0e1f", "Sparrow"]);
        assert_eq!((found.name.as_str(), found.store, found.source), ("Hades II", Some(Store::Epic), Source::Epic));
        assert_eq!(found.path.as_deref(), Some(r"C:\Program Files\Epic Games\HadesII"));
    }

    #[test]
    fn incomplete_broken_and_locationless_manifests_are_not_installs() {
        assert!(item(&ITEM.replace("\"bIsIncompleteInstall\": false", "\"bIsIncompleteInstall\": true")).is_none());
        assert!(item(&ITEM[..80]).is_none(), "truncated JSON");
        assert!(item("").is_none() && item("[]").is_none() && item("null").is_none());
        assert!(item(&ITEM.replace("InstallLocation", "Elsewhere")).is_none());
    }

    #[test]
    fn separately_installed_add_ons_and_engines_are_not_games() {
        let dlc = ITEM.replace("\"MainGameAppName\": \"Sparrow\"", "\"MainGameAppName\": \"Base\"");
        assert!(item(&dlc).is_none());
        let engine = ITEM.replace("\"AppName\": \"Sparrow\",", "\"AppName\": \"UE_5.4\",").replace("\"MainGameAppName\": \"Sparrow\"", "\"MainGameAppName\": \"UE_5.4\"");
        assert!(item(&engine).is_none());
        let by_category = ITEM.replace("\"AppName\": \"Sparrow\",", "\"AppName\": \"Sparrow\", \"AppCategories\": [\"public\", \"engines\"],");
        assert!(item(&by_category).is_none());
        let addon_category = ITEM.replace("\"AppName\": \"Sparrow\",", "\"AppName\": \"Sparrow\", \"AppCategories\": [\"public\", \"addons/durable\"],");
        assert!(item(&addon_category).is_none());
        let game = ITEM.replace("\"AppName\": \"Sparrow\",", "\"AppName\": \"Sparrow\", \"AppCategories\": [\"public\", \"games\", \"applications\"],");
        assert!(item(&game).is_some());
    }

    #[test]
    fn missing_name_falls_back_to_app_name_and_equal_ids_are_listed_once() {
        let found = item(&ITEM.replace("\"DisplayName\": \"Hades II\",", "").replace("9c1b5f3e8f4d4f2d9d6b6a7b8c9d0e1f", "Sparrow")).unwrap();
        assert_eq!((found.name.as_str(), found.ids.len()), ("Sparrow", 1));
        assert!(item(&ITEM.replace("\"DisplayName\": \"Hades II\",", "").replace("AppName", "Other")).is_none(), "no name anywhere");
    }

    const LOG: &str = concat!(
        r#"{"version":1,"writtenAt":"2026-10-15T07:39:38Z","entries":0}"#, "\n",
        r#"{"installationId":"E1","complete":false,"dir":"/home/u/Games/DeathStranding","platform":"Windows","namespace":"f4a9","itemId":"761fe09295aa422e8199cebaacf51675","artifactId":"Boga","tags":[""],"pendingVersion":"2742586.206.1","sidecar":{"revision":0},"launchCommand":"","launchExecutable":"DeathStranding.exe","writtenAt":"2026-10-15T07:39:38Z"}"#, "\n",
        r#"{"installationId":"E1","complete":true,"dir":"/home/u/Games/DeathStranding","platform":"Windows","namespace":"f4a9","itemId":"761fe09295aa422e8199cebaacf51675","artifactId":"Boga","version":"2742586.206.1","tags":[""],"sidecar":{"revision":0},"launchCommand":"","launchExecutable":"DeathStranding.exe","writtenAt":"2026-10-15T08:02:37Z"}"#, "\n",
    );

    fn line(id: &str, complete: bool, extra: &str) -> String {
        format!(r#"{{"installationId":"{id}","complete":{complete},"dir":"/g/{id}","platform":"Windows","itemId":"item-{id}","launchExecutable":"{id}.exe"{extra}}}"#) + "\n"
    }

    #[test]
    fn the_real_sample_is_one_installed_death_stranding() {
        let installs = native_installations(LOG);
        assert_eq!(installs.len(), 1);
        assert_eq!(installs[0].item_id, "761fe09295aa422e8199cebaacf51675");
        assert_eq!((installs[0].dir.as_str(), installs[0].executable.as_deref(), installs[0].platform.as_deref()), ("/home/u/Games/DeathStranding", Some("DeathStranding.exe"), Some("Windows")));
        let found = installs[0].found();
        assert_eq!(found.exe.as_deref(), Some("DeathStranding.exe"));
        assert_eq!((found.name.as_str(), found.ids.as_slice(), found.source, found.store), ("DeathStranding", ["761fe09295aa422e8199cebaacf51675".to_string()].as_slice(), Source::Epic, Some(Store::Epic)));
    }

    #[test]
    fn an_install_that_never_completed_is_not_installed() {
        assert!(native_installations(&line("a", false, "")).is_empty());
    }

    #[test]
    fn a_later_incomplete_line_is_an_update_and_keeps_the_install() {
        let log = line("a", true, "") + &line("a", false, r#","pendingVersion":"2""#);
        assert_eq!(native_installations(&log).len(), 1);
    }

    #[test]
    fn removal_markers_drop_the_install_and_a_reinstall_brings_it_back() {
        for marker in [r#","removed":true"#, r#","deleted":true"#, r#","uninstalled":true"#, r#","state":"Uninstalled""#] {
            assert!(native_installations(&(line("a", true, "") + &line("a", false, marker))).is_empty(), "{marker}");
        }
        assert_eq!(native_installations(&(line("a", true, "") + &line("a", true, r#","removed":true"#) + &line("a", true, ""))).len(), 1);
        assert_eq!(native_installations(&(line("a", true, "") + &line("a", false, r#","removed":false"#))).len(), 1);
    }

    #[test]
    fn broken_unknown_and_header_only_input_gives_nothing_and_never_panics() {
        assert!(native_installations("").is_empty());
        assert!(native_installations(r#"{"version":1,"writtenAt":"x","entries":0}"#).is_empty());
        let log = "not json\n[]\nnull\n42\n{\"installationId\":7,\"complete\":true}\n{\"installationId\":\"\",\"complete\":true,\"dir\":\"/x\",\"itemId\":\"i\"}\n{\"installationId\":\"nodir\",\"complete\":true,\"itemId\":\"i\"}\n{\"installationId\":\"noitem\",\"complete\":true,\"dir\":\"/x\"}\n\n{\"installationId\":\"trunc\",\"comp\n".to_string() + &line("ok", true, r#","brandNew":{"a":[1]}"#);
        let installs = native_installations(&log);
        assert_eq!(installs.iter().map(|i| i.item_id.as_str()).collect::<Vec<_>>(), ["item-ok"]);
    }

    #[test]
    fn the_last_line_per_installation_id_wins_and_ids_are_independent() {
        let log = line("a", true, "") + &line("b", true, "") + &line("a", true, "").replace("/g/a", "/g/a2");
        let installs = native_installations(&log);
        assert_eq!(installs.iter().map(|i| (i.item_id.as_str(), i.dir.as_str())).collect::<Vec<_>>(), [("item-a", "/g/a2"), ("item-b", "/g/b")]);
    }

    #[test]
    fn an_executable_that_is_not_a_plain_file_name_is_dropped_but_the_install_stays() {
        for bad in ["../../bin/sh", "a/b.exe", "a\\b.exe", "..", ".", "", "x..y\u{0}"] {
            let log = line("a", true, "").replace("a.exe", &bad.replace('\\', "\\\\").replace('\u{0}', "\\u0000"));
            let installs = native_installations(&log);
            assert_eq!(installs.len(), 1, "{bad:?}");
            assert_eq!(installs[0].executable, None, "{bad:?}");
        }
    }

    #[test]
    fn a_long_log_is_read_from_its_tail_so_the_newest_lines_win() {
        let filler = line("old", true, "").repeat(NATIVE_MAX_LINES + 100);
        let long = line("a", true, "") + &filler + &line("late", true, "") + &line("old", true, r#","removed":true"#);
        let ids: Vec<String> = native_installations(&long).into_iter().map(|i| i.item_id).collect();
        assert_eq!(ids, ["item-late"], "the oldest install fell off the tail and the removal at the end applies");
        let big = " ".repeat(NATIVE_MAX_BYTES + 1) + "\n" + &line("a", true, "");
        assert_eq!(native_installations(&big).len(), 1, "a log past the byte cap still yields its newest lines");
    }

    #[test]
    fn tail_lines_drops_a_partial_first_line_and_stays_on_char_boundaries() {
        assert_eq!(tail_lines("a\nb\nc\n", 100, 100), "a\nb\nc\n");
        assert_eq!(tail_lines("a\nb\nc\n", 100, 2), "b\nc\n");
        assert_eq!(tail_lines("aaaa\nbb\ncc\n", 8, 100), "bb\ncc\n");
        assert_eq!(tail_lines("aaaa\nbb\ncc\n", 5, 100), "cc\n");
        assert_eq!(tail_lines("ééé\nx\n", 4, 100), "x\n");
        assert_eq!(tail_lines("no newline at all", 4, 100), "");
        assert_eq!(tail_lines("", 4, 4), "");
    }
}
