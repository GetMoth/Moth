//! Steam's own files on the PC, the pure half: which accounts signed in here, which apps the
//! account's library holds and how long each was played. Bytes and text in, plain data out; the
//! scanner in src-tauri reads the files. Never given `config.vdf`, `ssfn*` or `licensecache`, and
//! the account login name in `loginusers.vdf` is never copied out. See src-tauri/README.md,
//! "Steam library from the PC".

use std::collections::{HashMap, HashSet};

use super::vdf::{parse, Node};

const MAGIC_V28: u32 = 0x0756_4428;
const MAGIC_V29: u32 = 0x0756_4429;
/// infoState, lastUpdated, token, sha1, changeNumber and the binary sha1 before each entry's data.
const ENTRY_HEADER: usize = 60;
const MAX_DEPTH: usize = 32;
const STEAM_ID_BASE: u64 = 76_561_197_960_265_728;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalAccount {
    pub steam_id: String,
    pub display_name: String,
    pub last_seen: i64,
}

/// The accounts that signed in on this PC, most recent first. Newer Steam has no `MostRecent`
/// flag, so the order comes from `Timestamp`. The login name field is never read.
pub fn accounts(loginusers: &str) -> Vec<LocalAccount> {
    let doc = parse(loginusers);
    let Some(users) = doc.get("users") else { return vec![] };
    let mut out: Vec<LocalAccount> = users
        .children()
        .iter()
        .filter(|(id, _)| id.len() == 17 && id.bytes().all(|b| b.is_ascii_digit()))
        .map(|(id, node)| LocalAccount {
            steam_id: id.clone(),
            display_name: node.text("PersonaName").unwrap_or("").trim().to_string(),
            last_seen: node.text("Timestamp").and_then(|t| t.trim().parse().ok()).unwrap_or(0),
        })
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.last_seen));
    out
}

/// The folder name under `userdata/` for a 64-bit SteamID.
pub fn account_folder(steam_id: &str) -> Option<String> {
    let id: u64 = steam_id.trim().parse().ok()?;
    id.checked_sub(STEAM_ID_BASE).filter(|n| *n > 0).map(|n| n.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Played {
    pub minutes: u64,
    pub last_played: Option<i64>,
}

/// Per-app play time from `userdata/<account>/config/localconfig.vdf`. `Playtime` is the account's
/// total in minutes (measured against the key-based numbers); an app with no entry was never played.
pub fn playtimes(localconfig: &str) -> HashMap<u32, Played> {
    let doc = parse(localconfig);
    let apps = doc
        .get("UserLocalConfigStore")
        .and_then(|n| n.get("Software"))
        .and_then(|n| n.get("Valve"))
        .and_then(|n| n.get("Steam"))
        .and_then(|n| n.get("apps"));
    let Some(apps) = apps else { return HashMap::new() };
    apps.children()
        .iter()
        .filter_map(|(id, node)| {
            let id = app_key(id)?;
            let minutes = node.text("Playtime").and_then(|t| t.trim().parse::<u64>().ok()).unwrap_or(0).min(MAX_MINUTES);
            let last_played = node.text("LastPlayed").and_then(|t| t.trim().parse().ok()).filter(|t| *t > 0);
            Some((id, Played { minutes, last_played }))
        })
        .collect()
}

/// An `apps` key: a plain app id, or the 64-bit game id Steam gives a non-Steam shortcut
/// (`appid << 32 | 0x0200_0000`), which reads back as the shortcut's 32-bit app id.
fn app_key(id: &str) -> Option<u32> {
    let n: u64 = id.trim().parse().ok()?;
    match u32::try_from(n) {
        Ok(small) => Some(small),
        Err(_) => (n & 0xFFFF_FFFF == SHORTCUT_GAME_ID_LOW).then_some((n >> 32) as u32),
    }
}

/// The low half of a non-Steam shortcut's 64-bit game id.
pub const SHORTCUT_GAME_ID_LOW: u64 = 0x0200_0000;

/// A play total beyond a thousand years of minutes is a damaged file, not play.
const MAX_MINUTES: u64 = 1_000_000_000;

pub(super) struct Cursor<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let out = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(out)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn cstr(&mut self) -> Option<String> {
        let rest = self.bytes.get(self.pos..)?;
        let len = rest.iter().position(|b| *b == 0)?;
        let text = String::from_utf8_lossy(&rest[..len]).into_owned();
        self.pos += len + 1;
        Some(text)
    }
}

pub(super) fn key_values(cur: &mut Cursor, strings: Option<&[String]>, depth: usize) -> Option<Vec<(String, Node)>> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut items = Vec::new();
    loop {
        let kind = cur.u8()?;
        if kind == 8 {
            return Some(items);
        }
        let key = match strings {
            Some(table) => table.get(cur.u32()? as usize)?.clone(),
            None => cur.cstr()?,
        };
        let value = match kind {
            0 => Node::Obj(key_values(cur, strings, depth + 1)?),
            1 => Node::Str(cur.cstr()?),
            2 | 4 | 6 => Node::Str(i32::from_le_bytes(cur.take(4)?.try_into().ok()?).to_string()),
            3 => {
                cur.take(4)?;
                Node::Str(String::new())
            }
            7 => Node::Str(u64::from_le_bytes(cur.take(8)?.try_into().ok()?).to_string()),
            0x0a => Node::Str(i64::from_le_bytes(cur.take(8)?.try_into().ok()?).to_string()),
            5 => {
                while cur.take(2)? != [0, 0] {}
                Node::Str(String::new())
            }
            _ => return None,
        };
        items.push((key, value));
    }
}

fn string_table(bytes: &[u8], offset: u64) -> Option<Vec<String>> {
    let mut cur = Cursor { bytes, pos: usize::try_from(offset).ok()? };
    let count = cur.u32()? as usize;
    if count > bytes.len().saturating_sub(cur.pos) {
        return None;
    }
    (0..count).map(|_| cur.cstr()).collect()
}

/// Names of the apps `appcache/appinfo.vdf` calls games (the type compares without case: Steam
/// writes both `Game` and `game`). `None` for any format other than 28 and 29, or a file that does
/// not hold together: the caller then falls back to the key, and nothing is guessed.
pub fn game_names(appinfo: &[u8]) -> Option<HashMap<u32, String>> {
    let mut head = Cursor { bytes: appinfo, pos: 0 };
    let magic = head.u32()?;
    head.u32()?;
    let (strings, start) = match magic {
        MAGIC_V29 => {
            let offset = u64::from_le_bytes(head.take(8)?.try_into().ok()?);
            (Some(string_table(appinfo, offset)?), 16)
        }
        MAGIC_V28 => (None, 8),
        _ => return None,
    };
    let mut cur = Cursor { bytes: appinfo, pos: start };
    let mut out = HashMap::new();
    loop {
        let appid = cur.u32()?;
        if appid == 0 {
            return Some(out);
        }
        let size = cur.u32()? as usize;
        let entry = cur.take(size)?;
        let Some(data) = entry.get(ENTRY_HEADER..) else { continue };
        let mut inner = Cursor { bytes: data, pos: 0 };
        let Some(tree) = key_values(&mut inner, strings.as_deref(), 0) else { continue };
        let root = Node::Obj(tree);
        let app = root.get("appinfo").unwrap_or(&root);
        let Some(common) = app.get("common") else { continue };
        let is_game = common.text("type").is_some_and(|t| t.trim().eq_ignore_ascii_case("game"));
        let name = common.text("name").map(str::trim).unwrap_or("");
        if is_game && !name.is_empty() {
            out.insert(appid, name.to_string());
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalGame {
    pub appid: u32,
    pub name: String,
    pub minutes: u64,
    pub last_played: Option<i64>,
}

/// The account's library: apps with a folder in `appcache/librarycache/` that appinfo calls games.
/// That folder lists owned and family-shared apps alike; nothing local tells them apart. Sorted by
/// name so the result is the same on every read.
pub fn library(names: &HashMap<u32, String>, cached: &HashSet<u32>, played: &HashMap<u32, Played>) -> Vec<LocalGame> {
    let mut out: Vec<LocalGame> = cached
        .iter()
        .filter_map(|id| {
            let name = names.get(id)?;
            let p = played.get(id).copied().unwrap_or_default();
            Some(LocalGame { appid: *id, name: name.clone(), minutes: p.minutes, last_played: p.last_played })
        })
        .collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.appid.cmp(&b.appid)));
    out
}

/// `librarycache` folder names to app ids; anything not a plain number is ignored.
pub fn cached_ids<'a>(folder_names: impl IntoIterator<Item = &'a str>) -> HashSet<u32> {
    folder_names.into_iter().filter_map(|n| n.parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kv_str(strings: Option<&mut Vec<String>>, key: &str, value: &str, out: &mut Vec<u8>) {
        out.push(1);
        push_key(strings, key, out);
        out.extend(value.as_bytes());
        out.push(0);
    }

    fn push_key(strings: Option<&mut Vec<String>>, key: &str, out: &mut Vec<u8>) {
        match strings {
            Some(table) => {
                let at = table.iter().position(|s| s == key).unwrap_or_else(|| {
                    table.push(key.to_string());
                    table.len() - 1
                });
                out.extend((at as u32).to_le_bytes());
            }
            None => {
                out.extend(key.as_bytes());
                out.push(0);
            }
        }
    }

    fn entry(strings: &mut Option<Vec<String>>, appid: u32, kind: &str, name: &str) -> Vec<u8> {
        let mut data = vec![0u8; ENTRY_HEADER];
        let sub = |key: &str, out: &mut Vec<u8>, open: bool, strings: &mut Option<Vec<String>>| {
            out.push(0);
            push_key(strings.as_mut(), key, out);
            let _ = open;
        };
        sub("appinfo", &mut data, true, strings);
        sub("common", &mut data, true, strings);
        kv_str(strings.as_mut(), "type", kind, &mut data);
        kv_str(strings.as_mut(), "name", name, &mut data);
        data.extend([8, 8, 8]);
        let mut out = Vec::new();
        out.extend(appid.to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }

    fn file(magic: u32, rows: &[(u32, &str, &str)]) -> Vec<u8> {
        let mut strings = (magic == MAGIC_V29).then(Vec::new);
        let mut body = Vec::new();
        for (id, kind, name) in rows {
            body.extend(entry(&mut strings, *id, kind, name));
        }
        body.extend(0u32.to_le_bytes());
        let mut out = Vec::new();
        out.extend(magic.to_le_bytes());
        out.extend(1u32.to_le_bytes());
        if let Some(table) = strings {
            let offset = 16 + body.len() as u64;
            out.extend(offset.to_le_bytes());
            out.extend(body);
            out.extend((table.len() as u32).to_le_bytes());
            for s in table {
                out.extend(s.as_bytes());
                out.push(0);
            }
        } else {
            out.extend(body);
        }
        out
    }

    const ROWS: [(u32, &str, &str); 4] = [(10, "Game", "Hades"), (11, "game", "Blue Prince"), (12, "DLC", "Hades Soundtrack"), (13, "Tool", "Proton")];

    #[test]
    fn both_known_formats_give_the_games_and_skip_dlc_and_tools_whatever_the_case() {
        for magic in [MAGIC_V29, MAGIC_V28] {
            let names = game_names(&file(magic, &ROWS)).expect("known format");
            assert_eq!(names.len(), 2);
            assert_eq!(names[&10], "Hades");
            assert_eq!(names[&11], "Blue Prince");
        }
    }

    #[test]
    fn an_unknown_version_a_cut_file_and_nonsense_give_nothing_and_never_panic() {
        let mut other = file(MAGIC_V29, &ROWS);
        other[..4].copy_from_slice(&0x0756_4430u32.to_le_bytes());
        assert!(game_names(&other).is_none());
        let whole = file(MAGIC_V29, &ROWS);
        for cut in 0..whole.len() {
            let _ = game_names(&whole[..cut]);
        }
        assert!(game_names(&[]).is_none());
        assert!(game_names(&[0xff; 64]).is_none());
        let mut bad_table = file(MAGIC_V29, &ROWS);
        bad_table[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(game_names(&bad_table).is_none());
    }

    #[test]
    fn one_broken_entry_is_skipped_and_the_rest_still_read() {
        let mut bytes = file(MAGIC_V28, &ROWS);
        bytes[8 + 8 + ENTRY_HEADER] = 0x7f;
        let names = game_names(&bytes).expect("structure intact");
        assert!(!names.contains_key(&10));
        assert_eq!(names[&11], "Blue Prince");
    }

    #[test]
    fn deeply_nested_data_stops_at_the_limit() {
        let mut data = vec![0u8; ENTRY_HEADER];
        for _ in 0..200 {
            data.push(0);
            data.extend(b"a\0");
        }
        let mut bytes = Vec::new();
        bytes.extend(MAGIC_V28.to_le_bytes());
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(1u32.to_le_bytes());
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        bytes.extend(0u32.to_le_bytes());
        assert_eq!(game_names(&bytes).map(|n| n.len()), Some(0));
    }

    const LOGINUSERS: &str = r#""users"
{
	"76561198000000001"
	{
		"AccountName"		"never-copied"
		"PersonaName"		"Mira"
		"Timestamp"		"1700000000"
	}
	"76561198000000002"
	{
		"AccountName"		"never-copied-either"
		"PersonaName"		"Mira's other"
		"Timestamp"		"1800000000"
	}
	"junk" { "PersonaName" "x" }
}"#;

    #[test]
    fn accounts_come_most_recent_first_and_carry_no_login_name() {
        let found = accounts(LOGINUSERS);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].display_name, "Mira's other");
        assert_eq!(found[1].steam_id, "76561198000000001");
        assert!(!format!("{found:?}").contains("never-copied"));
        assert!(accounts("").is_empty());
        assert!(accounts("garbage {{").is_empty());
    }

    #[test]
    fn the_userdata_folder_is_the_steam_id_minus_the_base() {
        assert_eq!(account_folder("76561198000000001").as_deref(), Some("39734273"));
        assert!(account_folder("not a number").is_none());
        assert!(account_folder("1").is_none());
    }

    const LOCALCONFIG: &str = r#""UserLocalConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"apps"
				{
					"10" { "LastPlayed" "1700000500" "Playtime" "125" }
					"11" { "LastPlayed" "0" }
					"x" { "Playtime" "9" }
				}
			}
		}
	}
}"#;

    #[test]
    fn playtime_is_minutes_and_a_missing_entry_reads_as_zero() {
        let played = playtimes(LOCALCONFIG);
        assert_eq!(played[&10], Played { minutes: 125, last_played: Some(1_700_000_500) });
        assert_eq!(played[&11], Played { minutes: 0, last_played: None });
        assert_eq!(played.len(), 2);
        assert!(playtimes("").is_empty());
    }

    #[test]
    fn the_library_is_the_cached_games_with_their_minutes_in_name_order() {
        let names = game_names(&file(MAGIC_V29, &ROWS)).unwrap();
        let cached = cached_ids(["10", "11", "12", "13", "99", "librarycache", "10"]);
        let games = library(&names, &cached, &playtimes(LOCALCONFIG));
        let shown: Vec<_> = games.iter().map(|g| (g.name.as_str(), g.minutes)).collect();
        assert_eq!(shown, [("Blue Prince", 0), ("Hades", 125)]);
    }
}
