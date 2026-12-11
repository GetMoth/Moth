//! Non-Steam games added to Steam ("Add a Non-Steam Game"), the pure half: the binary
//! `userdata/<account>/config/shortcuts.vdf` in, plain rows out, with the play time Steam keeps for
//! them in the same account's `localconfig.vdf`. Bytes and text in, never a panic on a damaged file.
//! See src-tauri/README.md, "Steam library from the PC".

use std::collections::HashMap;

use super::steam_local::{key_values, Cursor, Played, SHORTCUT_GAME_ID_LOW};
use super::vdf::Node;

/// Real files hold a few hundred shortcuts at most.
const MAX_SHORTCUTS: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    /// Steam's 32-bit id for the shortcut (high bit set).
    pub appid: u32,
    pub name: String,
    /// The program, without the quotes Steam writes round it.
    pub exe: String,
    pub start_dir: String,
    pub launch_options: String,
    /// Unix seconds, from the shortcut's own `LastPlayTime`.
    pub last_played: Option<i64>,
}

impl Shortcut {
    /// The 64-bit id `steam://rungameid/` takes and `localconfig.vdf` may key the shortcut by.
    pub fn game_id(&self) -> u64 {
        (u64::from(self.appid) << 32) | SHORTCUT_GAME_ID_LOW
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalShortcut {
    pub shortcut: Shortcut,
    /// Steam's play total for the shortcut; 0 when `localconfig.vdf` has no entry for it.
    pub minutes: u64,
    /// The later of the two last-played times Steam keeps.
    pub last_played: Option<i64>,
}

/// A child by key, ignoring case: Steam has written both `AppName` and `appname` over the years.
fn field<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
    node.children().iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).and_then(|(_, v)| v.str())
}

fn unquoted(text: &str) -> String {
    let t = text.trim();
    t.strip_prefix('"').and_then(|r| r.strip_suffix('"')).unwrap_or(t).to_string()
}

/// CRC-32 (IEEE), the checksum Steam's old shortcut ids were made from.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for b in bytes {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// The id Steam gave a shortcut before the file stored one: CRC-32 of the quoted program and the
/// name, with the high bit set.
pub fn legacy_appid(exe_as_written: &str, name: &str) -> u32 {
    crc32(format!("{exe_as_written}{name}").as_bytes()) | 0x8000_0000
}

fn shortcut(node: &Node) -> Option<Shortcut> {
    let name = field(node, "AppName").map(str::trim).filter(|n| !n.is_empty())?.to_string();
    if field(node, "IsHidden").is_some_and(|h| h.trim() != "0") {
        return None;
    }
    let exe_raw = field(node, "Exe").unwrap_or("");
    let appid = match field(node, "appid").and_then(|a| a.trim().parse::<i64>().ok()) {
        Some(id) if id != 0 => u32::try_from(id & 0xFFFF_FFFF).ok()?,
        _ => legacy_appid(exe_raw, &name),
    };
    let last_played = field(node, "LastPlayTime").and_then(|t| t.trim().parse::<i64>().ok()).map(|t| t & 0xFFFF_FFFF).filter(|t| *t > 0);
    Some(Shortcut {
        appid,
        name,
        exe: unquoted(exe_raw),
        start_dir: unquoted(field(node, "StartDir").unwrap_or("")),
        launch_options: field(node, "LaunchOptions").unwrap_or("").trim().to_string(),
        last_played,
    })
}

/// The visible shortcuts in `shortcuts.vdf`, in the file's order. `None` when the file is not one
/// (no `shortcuts` block, cut short, unknown value type): the caller then reads nothing. An empty
/// file Steam wrote for an account with no shortcuts gives `Some(vec![])`.
pub fn shortcuts(bytes: &[u8]) -> Option<Vec<Shortcut>> {
    let mut cur = Cursor { bytes, pos: 0 };
    let root = Node::Obj(key_values(&mut cur, None, 0)?);
    let list = root.children().iter().find(|(k, _)| k.eq_ignore_ascii_case("shortcuts")).map(|(_, v)| v)?;
    if let Node::Str(_) = list {
        return None;
    }
    Some(list.children().iter().take(MAX_SHORTCUTS).filter_map(|(_, node)| shortcut(node)).collect())
}

/// Each shortcut with the play time `localconfig.vdf` holds for it (from `steam_local::playtimes`,
/// which reads both the 32-bit id and the 64-bit game id as the same key).
pub fn with_playtime(shortcuts: Vec<Shortcut>, played: &HashMap<u32, Played>) -> Vec<LocalShortcut> {
    shortcuts
        .into_iter()
        .map(|s| {
            let p = played.get(&s.appid).copied().unwrap_or_default();
            let last_played = p.last_played.max(s.last_played);
            LocalShortcut { minutes: p.minutes, last_played, shortcut: s }
        })
        .collect()
}

/// A library game a shortcut's hours may go to.
pub struct ShortcutTarget<'a> {
    pub appid: &'a str,
    pub name: &'a str,
    /// The game's own store total; a game with one keeps it and takes no shortcut hours.
    pub store_minutes: i64,
    /// Moth's own sessions of the game, which Steam's total already holds when they were played through the shortcut.
    pub recorded_minutes: f64,
    /// The game already has an imported number (a spreadsheet, a backup, the phone, an earlier shortcut read).
    pub has_number: bool,
}

/// The before-Moth hours each shortcut's play gives the library game it names: Steam's total less Moth's own
/// sessions of that game, so no hour counts twice. Only a shortcut whose name is the name of exactly one library
/// game (and of no other shortcut) counts, and only for a game with no store total and no number yet.
pub fn baselines(shortcuts: &[LocalShortcut], games: &[ShortcutTarget]) -> Vec<(String, f64)> {
    let key = |name: &str| crate::emulation::name_key(name);
    let mut out: Vec<(String, f64)> = shortcuts
        .iter()
        .filter(|s| s.minutes > 0 && shortcuts.iter().filter(|o| key(&o.shortcut.name) == key(&s.shortcut.name)).count() == 1)
        .filter_map(|s| {
            let mut named = games.iter().filter(|g| key(g.name) == key(&s.shortcut.name));
            let game = named.next().filter(|_| named.next().is_none())?;
            let hours = (s.minutes as f64 - game.recorded_minutes.max(0.0)) / 60.0;
            (game.store_minutes <= 0 && !game.has_number && hours > 0.0 && crate::data_io::hours_ok(hours)).then(|| (game.appid.to_string(), (hours * 100.0).round() / 100.0))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[cfg(test)]
mod tests {
    use super::super::steam_local::playtimes;
    use super::*;

    enum V<'a> {
        S(&'a str),
        I(i32),
    }

    fn key(out: &mut Vec<u8>, kind: u8, key: &str) {
        out.push(kind);
        out.extend(key.as_bytes());
        out.push(0);
    }

    fn entry(out: &mut Vec<u8>, index: usize, fields: &[(&str, V)]) {
        key(out, 0, &index.to_string());
        for (k, v) in fields {
            match v {
                V::S(text) => {
                    key(out, 1, k);
                    out.extend(text.as_bytes());
                    out.push(0);
                }
                V::I(n) => {
                    key(out, 2, k);
                    out.extend(n.to_le_bytes());
                }
            }
        }
        key(out, 0, "tags");
        key(out, 1, "0");
        out.extend(b"favorite\0");
        out.push(8);
        out.push(8);
    }

    fn file(entries: &[Vec<(&str, V)>]) -> Vec<u8> {
        let mut out = Vec::new();
        key(&mut out, 0, "shortcuts");
        for (i, e) in entries.iter().enumerate() {
            entry(&mut out, i, e);
        }
        out.extend([8, 8]);
        out
    }

    fn sample() -> Vec<u8> {
        file(&[
            vec![
                ("appid", V::I(-1_234_567_890)),
                ("AppName", V::S("Celeste")),
                ("Exe", V::S("\"/usr/bin/flatpak\"")),
                ("StartDir", V::S("\"/usr/bin/\"")),
                ("LaunchOptions", V::S("run com.heroicgameslauncher.hgl --no-gui")),
                ("IsHidden", V::I(0)),
                ("LastPlayTime", V::I(1_733_000_000)),
            ],
            vec![("appid", V::I(-5)), ("AppName", V::S("Hidden thing")), ("Exe", V::S("\"/x\"")), ("IsHidden", V::I(1))],
            vec![("appname", V::S("Old Emulator")), ("exe", V::S("\"C:\\Emu\\emu.exe\"")), ("StartDir", V::S("\"C:\\Emu\\\""))],
            vec![("appid", V::I(-77)), ("AppName", V::S("  ")), ("Exe", V::S("\"/nameless\""))],
        ])
    }

    #[test]
    fn the_visible_named_shortcuts_are_read_with_unquoted_paths() {
        let list = shortcuts(&sample()).expect("a shortcuts file");
        let names: Vec<_> = list.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Celeste", "Old Emulator"], "hidden and nameless entries are left out");
        let celeste = &list[0];
        assert_eq!(celeste.appid, (-1_234_567_890i32) as u32);
        assert_eq!((celeste.exe.as_str(), celeste.start_dir.as_str()), ("/usr/bin/flatpak", "/usr/bin/"));
        assert_eq!(celeste.launch_options, "run com.heroicgameslauncher.hgl --no-gui");
        assert_eq!(celeste.last_played, Some(1_733_000_000));
        assert_eq!(list[1].exe, "C:\\Emu\\emu.exe");
    }

    #[test]
    fn an_entry_without_an_id_gets_the_id_steam_made_from_program_and_name() {
        let list = shortcuts(&sample()).unwrap();
        assert_eq!(list[1].appid, legacy_appid("\"C:\\Emu\\emu.exe\"", "Old Emulator"));
        assert!(list[1].appid & 0x8000_0000 != 0);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926, "the standard CRC-32 check value");
    }

    #[test]
    fn the_game_id_is_the_app_id_in_the_high_half() {
        let s = &shortcuts(&sample()).unwrap()[0];
        assert_eq!(s.game_id() >> 32, u64::from(s.appid));
        assert_eq!(s.game_id() & 0xFFFF_FFFF, 0x0200_0000);
    }

    #[test]
    fn play_time_is_matched_by_the_32_bit_id_or_the_64_bit_game_id() {
        let list = shortcuts(&sample()).unwrap();
        let (celeste, emu) = (list[0].clone(), list[1].clone());
        let localconfig = format!(
            r#""UserLocalConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{
                "{}" {{ "Playtime" "95" "LastPlayed" "1733100000" }}
                "{}" {{ "Playtime" "40" }}
                "10" {{ "Playtime" "5" }}
            }} }} }} }} }}"#,
            celeste.appid,
            emu.game_id()
        );
        let played = playtimes(&localconfig);
        assert_eq!(played[&10].minutes, 5, "plain Steam apps read as before");
        let out = with_playtime(list, &played);
        assert_eq!((out[0].minutes, out[0].last_played), (95, Some(1_733_100_000)), "the later last-played wins");
        assert_eq!((out[1].minutes, out[1].last_played), (40, None));
        let none = with_playtime(vec![celeste.clone()], &HashMap::new());
        assert_eq!((none[0].minutes, none[0].last_played), (0, celeste.last_played), "no entry: 0 minutes, the shortcut's own date");
    }

    #[test]
    fn an_empty_list_a_cut_file_and_nonsense_never_panic() {
        assert_eq!(shortcuts(&file(&[])), Some(vec![]));
        let whole = sample();
        for cut in 0..whole.len() {
            assert!(shortcuts(&whole[..cut]).is_none(), "cut at {cut}");
        }
        assert!(shortcuts(b"").is_none());
        assert!(shortcuts(&[0x42, 0, 1, 2]).is_none());
        let mut wrong_root = Vec::new();
        key(&mut wrong_root, 1, "shortcuts");
        wrong_root.extend(b"text\0");
        wrong_root.push(8);
        assert!(shortcuts(&wrong_root).is_none(), "a value where the list should be");
    }

    fn played(name: &str, minutes: u64) -> LocalShortcut {
        LocalShortcut { shortcut: Shortcut { appid: 0x8000_0001, name: name.into(), exe: String::new(), start_dir: String::new(), launch_options: String::new(), last_played: None }, minutes, last_played: None }
    }

    fn game<'a>(appid: &'a str, name: &'a str, recorded_minutes: f64) -> ShortcutTarget<'a> {
        ShortcutTarget { appid, name, store_minutes: 0, recorded_minutes, has_number: false }
    }

    #[test]
    fn a_shortcut_gives_the_game_it_names_its_hours_less_what_moth_recorded() {
        let games = [game("gog:1", "Hades", 60.0), game("local:celeste", "Celeste", 0.0)];
        let got = baselines(&[played("  HADES ", 300), played("RetroArch", 900)], &games);
        assert_eq!(got, [("gog:1".to_string(), 4.0)], "five hours in Steam, one of them recorded by Moth; an unmatched shortcut gives nothing");
        assert!(baselines(&[played("Hades", 50)], &games).is_empty(), "Moth recorded more than Steam counted");
    }

    #[test]
    fn a_shortcut_that_could_be_two_games_or_a_game_with_its_own_total_gives_nothing() {
        let two = [game("gog:1", "Hades", 0.0), game("epic:1", "Hades", 0.0)];
        assert!(baselines(&[played("Hades", 300)], &two).is_empty());
        assert!(baselines(&[played("Hades", 300), played("hades", 60)], &two[..1]).is_empty(), "two shortcuts of one name");
        let store = [ShortcutTarget { store_minutes: 600, ..game("gog:1", "Hades", 0.0) }];
        assert!(baselines(&[played("Hades", 300)], &store).is_empty());
        let numbered = [ShortcutTarget { has_number: true, ..game("gog:1", "Hades", 0.0) }];
        assert!(baselines(&[played("Hades", 300)], &numbered).is_empty(), "a number already there is kept");
    }
}
