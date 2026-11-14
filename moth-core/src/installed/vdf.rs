//! Valve's text key-value format, enough for `libraryfolders.vdf` and `appmanifest_<appid>.acf`.
//! Tolerant of truncated and malformed files: it returns what it could read and never panics.

const MAX_DEPTH: usize = 16;

/// `StateFlags` bit 4: Steam considers the game fully installed (an update in flight keeps it set).
const FULLY_INSTALLED: u64 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Str(String),
    Obj(Vec<(String, Node)>),
}

impl Node {
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Obj(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Node::Str(_) => None,
        }
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            Node::Str(s) => Some(s),
            Node::Obj(_) => None,
        }
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.get(key)?.str()
    }

    pub fn children(&self) -> &[(String, Node)] {
        match self {
            Node::Obj(items) => items,
            Node::Str(_) => &[],
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Text(String),
    Open,
    Close,
}

fn quoted(chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => break,
            },
            c => out.push(c),
        }
    }
    out
}

fn bare(first: char, chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut out = String::from(first);
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || matches!(c, '"' | '{' | '}') {
            break;
        }
        out.push(c);
        chars.next();
    }
    out
}

fn skip_comment(chars: &mut std::iter::Peekable<std::str::Chars>) {
    for c in chars.by_ref() {
        if c == '\n' {
            break;
        }
    }
}

fn tokens(text: &str) -> Vec<Token> {
    let mut chars = text.chars().peekable();
    let mut out = Vec::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => out.push(Token::Text(quoted(&mut chars))),
            '{' => out.push(Token::Open),
            '}' => out.push(Token::Close),
            '/' if chars.peek() == Some(&'/') => skip_comment(&mut chars),
            c if c.is_whitespace() => {}
            c => out.push(Token::Text(bare(c, &mut chars))),
        }
    }
    out
}

fn object(tokens: &[Token], pos: &mut usize, depth: usize) -> Vec<(String, Node)> {
    let mut items = Vec::new();
    while let Some(token) = tokens.get(*pos) {
        *pos += 1;
        match token {
            Token::Close => break,
            Token::Open => {}
            Token::Text(key) => match tokens.get(*pos) {
                Some(Token::Open) if depth < MAX_DEPTH => {
                    *pos += 1;
                    items.push((key.clone(), Node::Obj(object(tokens, pos, depth + 1))));
                }
                Some(Token::Text(value)) => {
                    *pos += 1;
                    items.push((key.clone(), Node::Str(value.clone())));
                }
                _ => {}
            },
        }
    }
    items
}

pub fn parse(text: &str) -> Node {
    let tokens = tokens(text.trim_start_matches('\u{feff}'));
    let mut pos = 0;
    Node::Obj(object(&tokens, &mut pos, 0))
}

/// The library folders `libraryfolders.vdf` lists. Newer Steam writes `"0" { "path" "..." }`; older
/// Steam wrote `"1" "D:\\Games"`. Both are read; empty and repeated paths are dropped.
pub fn library_paths(text: &str) -> Vec<String> {
    let doc = parse(text);
    let Some(folders) = doc.get("libraryfolders") else { return vec![] };
    let mut out: Vec<String> = Vec::new();
    for (key, node) in folders.children() {
        if !key.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let path = node.str().or_else(|| node.text("path")).map(str::trim).unwrap_or("");
        if !path.is_empty() && !out.iter().any(|p| p == path) {
            out.push(path.to_string());
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamApp {
    pub appid: String,
    pub name: String,
    pub installdir: String,
    pub state_flags: u64,
    pub size_on_disk: Option<u64>,
}

impl SteamApp {
    pub fn fully_installed(&self) -> bool {
        self.state_flags & FULLY_INSTALLED != 0
    }

    /// Proton, the Linux runtimes and redistributables have manifests too, and are not games.
    pub fn is_tool(&self) -> bool {
        let name = self.name.to_lowercase();
        ["proton ", "proton-", "steam linux runtime", "steamworks common redistributables", "steam controller configs"].iter().any(|t| name.starts_with(t)) || name == "proton"
    }
}

/// One `appmanifest_<appid>.acf`; `None` when it has no usable appid or install folder.
pub fn app_manifest(text: &str) -> Option<SteamApp> {
    let doc = parse(text);
    let state = doc.get("AppState")?;
    let appid = state.text("appid")?.trim();
    let installdir = state.text("installdir")?.trim();
    if appid.is_empty() || !appid.bytes().all(|b| b.is_ascii_digit()) || installdir.is_empty() {
        return None;
    }
    Some(SteamApp {
        appid: appid.to_string(),
        name: state.text("name").map(str::trim).filter(|n| !n.is_empty()).map_or_else(|| installdir.to_string(), String::from),
        installdir: installdir.to_string(),
        state_flags: state.text("StateFlags").and_then(|f| f.trim().parse().ok()).unwrap_or(0),
        size_on_disk: state.text("SizeOnDisk").and_then(|s| s.trim().parse().ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW_FOLDERS: &str = r#""libraryfolders"
{
	"0"
	{
		"path"		"/home/mira/.local/share/Steam"
		"label"		""
		"contentid"		"4403466428233421347"
		"apps"
		{
			"228980"		"280553741"
			"1245620"		"58392011776"
		}
	}
	"1"
	{
		"path"		"/mnt/games/SteamLibrary"
		"apps"
		{
			"1030300"		"9000"
		}
	}
}
"#;

    #[test]
    fn new_style_library_folders_list_each_path_once() {
        assert_eq!(library_paths(NEW_FOLDERS), ["/home/mira/.local/share/Steam", "/mnt/games/SteamLibrary"]);
        let dup = NEW_FOLDERS.replace("/mnt/games/SteamLibrary", "/home/mira/.local/share/Steam");
        assert_eq!(library_paths(&dup).len(), 1);
    }

    #[test]
    fn old_style_library_folders_use_plain_strings_and_escaped_backslashes() {
        let old = "\"LibraryFolders\"\n{\n\t\"TimeNextStatsReport\"\t\"1700000000\"\n\t\"ContentStatsID\"\t\"123\"\n\t\"1\"\t\"D:\\\\Games\\\\Steam\"\n\t\"2\"\t\"\"\n}\n";
        assert_eq!(library_paths(old), [r"D:\Games\Steam"]);
    }

    #[test]
    fn broken_library_folders_give_what_was_readable_or_nothing() {
        assert!(library_paths("").is_empty());
        assert!(library_paths("not vdf at all").is_empty());
        assert!(library_paths(&NEW_FOLDERS[..120]).len() <= 1);
        assert_eq!(library_paths("\"libraryfolders\" { \"0\" { \"path\" \"/a\" ").len(), 1, "truncated after the first path");
        assert!(library_paths("\u{feff}\"libraryfolders\" { \"0\" { \"path\" \"/bom\" } }").contains(&"/bom".to_string()));
    }

    const ACF: &str = r#""AppState"
{
	"appid"		"1245620"
	"Universe"		"1"
	"name"		"ELDEN RING"
	"StateFlags"		"4"
	"installdir"		"ELDEN RING"
	"LastUpdated"		"1730000000"
	"SizeOnDisk"		"58392011776"
	"UserConfig"
	{
		"language"		"english"
	}
}
"#;

    #[test]
    fn an_app_manifest_gives_the_fields_moth_needs() {
        let app = app_manifest(ACF).unwrap();
        assert_eq!((app.appid.as_str(), app.name.as_str(), app.installdir.as_str()), ("1245620", "ELDEN RING", "ELDEN RING"));
        assert_eq!(app.size_on_disk, Some(58_392_011_776));
        assert!(app.fully_installed() && !app.is_tool());
    }

    #[test]
    fn state_flags_are_a_bit_check_not_an_equality() {
        let with = |flags: &str| app_manifest(&ACF.replace("\"StateFlags\"\t\t\"4\"", &format!("\"StateFlags\"\t\t\"{flags}\""))).unwrap();
        for (flags, installed) in [("4", true), ("6", true), ("1028", true), ("1026", false), ("2", false), ("0", false), ("1", false), ("1048576", false)] {
            assert_eq!(with(flags).fully_installed(), installed, "StateFlags {flags}");
        }
    }

    #[test]
    fn a_manifest_without_an_appid_or_folder_is_skipped() {
        assert!(app_manifest("").is_none());
        assert!(app_manifest(&ACF.replace("\"appid\"\t\t\"1245620\"", "")).is_none());
        assert!(app_manifest(&ACF.replace("\"installdir\"\t\t\"ELDEN RING\"", "")).is_none());
        assert!(app_manifest(&ACF.replace("1245620", "../../x")).is_none(), "an appid is digits");
        assert!(app_manifest(&ACF[..60]).is_none(), "truncated before the installdir");
    }

    #[test]
    fn a_manifest_without_a_name_falls_back_to_its_folder() {
        let app = app_manifest(&ACF.replace("\"name\"\t\t\"ELDEN RING\"", "")).unwrap();
        assert_eq!(app.name, "ELDEN RING");
    }

    #[test]
    fn steam_tools_are_recognised_by_name() {
        let tool = |name: &str| app_manifest(&ACF.replace("ELDEN RING\"\n\t\"StateFlags", &format!("{name}\"\n\t\"StateFlags"))).unwrap().is_tool();
        assert!(tool("Proton 9.0") && tool("Proton Experimental") && tool("Steam Linux Runtime 3.0 (sniper)") && tool("Steamworks Common Redistributables"));
        assert!(!tool("Protonmail Simulator"));
    }

    #[test]
    fn comments_escapes_and_deep_nesting_do_not_break_the_reader() {
        let text = "// header\n\"AppState\" { \"appid\" \"7\" \"installdir\" \"A \\\"B\\\"\" // trailing\n \"name\" \"N\" }";
        let app = app_manifest(text).unwrap();
        assert_eq!(app.installdir, "A \"B\"");
        let deep = "\"a\" {".repeat(500);
        assert_eq!(parse(&deep).children().len(), 1);
    }
}
