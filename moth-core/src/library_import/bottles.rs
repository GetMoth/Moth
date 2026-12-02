//! Bottles (Linux): the programs in each bottle (`bottles/<name>/bottle.yml`,
//! `External_Programs`) and the entries of its Library (`library.yml`), with play time from its
//! own tracker (`process_metrics.sqlite`, read by src-tauri) when it has some.

use std::collections::{HashMap, HashSet};

use super::yaml::{self, Node};
use super::{hours_from_seconds, is_launcher, MAX_GAMES};
use crate::data_io::{name_key, ImportRow, ParsedImport, SkippedRow, MAX_NAME_CHARS};
use crate::i18n::{tr, tr_plural_with, tr_with, Lang};

/// A Bottles file larger than this many bytes is not read; exactly this many still is. Bottles'
/// own files are a few KB, and the YAML reader's memory grows with the file (about 32 bytes per
/// line or empty item), so a 64 MiB file of newlines would take about 2 GB to read.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Whether a file's text is over `MAX_FILE_BYTES`.
pub fn is_too_large(text: &str) -> bool {
    text.len() as u64 > MAX_FILE_BYTES
}

/// One bottle's `bottle.yml`, with the name of the folder it was found in.
#[derive(Debug, Clone, PartialEq)]
pub struct BottleFile {
    pub folder: String,
    pub text: String,
}

/// Bottles' own play time for one program (`playtime_totals`), by bottle and program name.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayTotal {
    pub bottle: String,
    pub program: String,
    pub seconds: f64,
}

/// What src-tauri found in a Bottles folder.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BottlesFiles {
    pub library: Option<String>,
    pub bottles: Vec<BottleFile>,
    pub play: Vec<PlayTotal>,
    /// `library.yml` was there but over `MAX_FILE_BYTES`, so it was not read.
    pub library_too_large: bool,
    /// Bottles whose `bottle.yml` was over `MAX_FILE_BYTES`, by folder name; they were not read.
    pub too_large: Vec<String>,
}

/// Whether a picked `.yml` is the Library (entries with a `bottle` and an `id`) rather than one
/// bottle's config.
pub fn is_library(text: &str) -> bool {
    !text.lines().any(|l| l.starts_with("External_Programs:") || l.starts_with("Name:"))
}

fn text(node: Option<&Node>) -> Option<String> {
    let t = node?.as_str()?.trim();
    (!t.is_empty()).then(|| t.chars().take(MAX_NAME_CHARS).collect())
}

/// The executable's name without its folder, from a Windows or a Linux path.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Rows from these files have no line of their own: `line` 0, and the report names the game.
struct Reader {
    lang: Lang,
    out: ParsedImport,
    play: HashMap<(String, String), f64>,
    seen_ids: HashSet<String>,
    seen_names: HashSet<(String, String)>,
}

impl Reader {
    fn skip(&mut self, name: &str, reason: String) {
        self.out.skipped.push(SkippedRow { line: 0, name: name.to_string(), reason });
    }

    fn hours(&self, bottle: &str, program: &str) -> Option<f64> {
        self.play.get(&(name_key(bottle), name_key(program))).copied().and_then(hours_from_seconds)
    }

    /// One program: kept as a game unless it was removed or is a launcher.
    fn program(&mut self, bottle: &str, program: &Node) {
        let executable = text(program.get("executable")).or_else(|| text(program.get("path")).map(|p| file_name(&p).to_string()));
        let Some(name) = text(program.get("name")).or_else(|| executable.as_deref().map(|e| e.rsplit_once('.').map_or(e, |(stem, _)| stem).to_string())) else {
            self.skip("", tr_with(self.lang, "A program in the bottle {} has no name.", &[bottle]));
            return;
        };
        if let Some(id) = text(program.get("id")) {
            self.seen_ids.insert(id);
        }
        if name_key(&name).is_empty() {
            self.skip(&name, tr(self.lang, "No game name"));
            return;
        }
        if !self.seen_names.insert((name_key(bottle), name_key(&name))) {
            return;
        }
        if program.get("removed").is_some_and(Node::is_true) {
            self.skip(&name, tr(self.lang, "Removed from its bottle in Bottles."));
        } else if is_launcher(&name, executable.as_deref().unwrap_or("")) {
            self.skip(&name, tr(self.lang, "A launcher or installer, not a game."));
        } else {
            let hours = self.hours(bottle, &name);
            self.out.rows.push(ImportRow { line: 0, name, hours, status: None });
        }
    }

    fn bottle_too_large(&mut self, folder: &str) {
        self.skip(folder, tr(self.lang, "This bottle's bottle.yml is too large to read."));
    }

    fn bottle(&mut self, file: &BottleFile) {
        if is_too_large(&file.text) {
            self.bottle_too_large(&file.folder);
            return;
        }
        let config = match yaml::parse(&file.text) {
            Ok(config) => config,
            Err(e) => {
                self.skip(&file.folder, tr_with(self.lang, "This bottle's bottle.yml could not be read ({}).", &[&e]));
                return;
            }
        };
        let bottle = text(config.get("Name")).unwrap_or_else(|| file.folder.clone());
        let mut programs: Vec<&Node> = config.get("External_Programs").map(Node::entries).unwrap_or_default().iter().map(|(_, p)| p).collect();
        programs.sort_by_key(|p| text(p.get("name")).unwrap_or_default().to_lowercase());
        for program in programs {
            self.program(&bottle, program);
        }
    }

    fn library_too_large(&mut self) {
        self.skip("", tr(self.lang, "Bottles' library.yml is too large to read."));
    }

    fn library(&mut self, text_of_library: &str) -> Result<(), String> {
        if is_too_large(text_of_library) {
            self.library_too_large();
            return Ok(());
        }
        let library = yaml::parse(text_of_library).map_err(|e| tr_with(self.lang, "Bottles' library.yml could not be read ({}).", &[&e]))?;
        let mut entries: Vec<&Node> = library.entries().iter().map(|(_, e)| e).collect();
        entries.sort_by_key(|e| text(e.get("name")).unwrap_or_default().to_lowercase());
        for entry in entries {
            if text(entry.get("id")).is_some_and(|id| self.seen_ids.contains(&id)) {
                continue;
            }
            let bottle = entry.get("bottle").and_then(|b| text(b.get("name"))).unwrap_or_default();
            self.program(&bottle, entry);
        }
        Ok(())
    }
}

/// Every program in the bottles and every Library entry, one row each; a program in the Library
/// and in its bottle counts once. A file over `MAX_FILE_BYTES` is one skipped row and the rest
/// still reads.
pub fn parse(lang: Lang, files: &BottlesFiles) -> Result<ParsedImport, String> {
    if files.library.is_none() && !files.library_too_large && files.bottles.is_empty() && files.too_large.is_empty() {
        return Err(tr(lang, "No Bottles library or bottles were found there."));
    }
    let mut play = HashMap::new();
    for p in &files.play {
        *play.entry((name_key(&p.bottle), name_key(&p.program))).or_insert(0.0) += p.seconds.max(0.0);
    }
    let mut reader = Reader { lang, out: ParsedImport::default(), play, seen_ids: HashSet::new(), seen_names: HashSet::new() };
    for folder in &files.too_large {
        reader.bottle_too_large(folder);
    }
    for file in &files.bottles {
        reader.bottle(file);
    }
    if files.library_too_large {
        reader.library_too_large();
    }
    if let Some(library) = &files.library {
        reader.library(library)?;
    }
    if reader.out.rows.len() > MAX_GAMES {
        return Err(tr_plural_with(lang, reader.out.rows.len() as i64, "This file lists {} game, more than Moth reads in one import ({}).", "This file lists {} games, more than Moth reads in one import ({}).", &[&MAX_GAMES.to_string()]));
    }
    Ok(reader.out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_io::ImportStatus;

    const EN: Lang = Lang::English;

    /// A bottle.yml as Bottles writes it (`BottleConfig.dump`: PyYAML, indent 4, keys sorted),
    /// cut to the keys that matter around `External_Programs`.
    const GAMES_BOTTLE: &str = r#"Arch: win64
Creation_Date: '2025-02-11 19:02:33.516093'
Custom_Path: false
DLL_Overrides: {}
Environment: Gaming
External_Programs:
    0d9a3ea1-25b6-4b1e-9c71-1f0e8a3b7c11:
        arguments: ''
        executable: Battle.net Launcher.exe
        folder: /home/mira/.local/share/bottles/bottles/Games/drive_c/Program Files (x86)/Battle.net
        id: 0d9a3ea1-25b6-4b1e-9c71-1f0e8a3b7c11
        name: Battle.net Launcher
        path: /home/mira/.local/share/bottles/bottles/Games/drive_c/Program Files (x86)/Battle.net/Battle.net
            Launcher.exe
    5f1c2b7e-8f3a-4d2e-b0aa-0e6f3c9d1e22:
        executable: Hades.exe
        folder: /home/mira/Games/Hades
        id: 5f1c2b7e-8f3a-4d2e-b0aa-0e6f3c9d1e22
        name: Hades
        path: /home/mira/Games/Hades/x64/Hades.exe
    9b8e7d6c-1111-4c2e-9f00-aa0bb1cc2d33:
        executable: Old.exe
        id: 9b8e7d6c-1111-4c2e-9f00-aa0bb1cc2d33
        name: Old Game
        path: C:\Games\Old\Old.exe
        removed: true
    c3d4e5f6-2222-4c2e-9f00-aa0bb1cc2d44:
        executable: "Pok\xE9mon Insurgence.exe"
        id: c3d4e5f6-2222-4c2e-9f00-aa0bb1cc2d44
        name: "Pok\xE9mon Insurgence"
        path: C:\Games\Insurgence\Game.exe
    d4e5f6a7-3333-4c2e-9f00-aa0bb1cc2d55:
        executable: unins000.exe
        id: d4e5f6a7-3333-4c2e-9f00-aa0bb1cc2d55
        name: unins000
        path: C:\Games\Hades\unins000.exe
Installed_Dependencies:
- vcredist2019
- dotnet48
Name: Games
Parameters:
    dxvk: true
Path: Games
Runner: soda-9.0-1
Uninstallers: {}
Versioning: false
Windows: win10
"#;

    /// library.yml as `LibraryManager.save_library` writes it: entries by uuid, indent 2.
    const LIBRARY: &str = r#"6a1b2c3d-aaaa-4bbb-8ccc-000000000001:
  bottle:
    name: Games
    path: Games
  icon: /home/mira/.local/share/bottles/bottles/Games/icons/hades.png
  id: 5f1c2b7e-8f3a-4d2e-b0aa-0e6f3c9d1e22
  name: Hades
  thumbnail: grid:7a0c1f.png
6a1b2c3d-aaaa-4bbb-8ccc-000000000002:
  bottle:
    name: Office
    path: Office
  id: 77777777-0000-4000-8000-000000000007
  name: Disco Elysium
6a1b2c3d-aaaa-4bbb-8ccc-000000000003:
  id: umu-1145360
  name: Tunic
  source: umu
  source_id: '1145360'
  store: steam
"#;

    fn files() -> BottlesFiles {
        BottlesFiles {
            library: Some(LIBRARY.into()),
            bottles: vec![BottleFile { folder: "Games".into(), text: GAMES_BOTTLE.into() }],
            play: vec![PlayTotal { bottle: "Games".into(), program: "Hades".into(), seconds: 9000.0 }, PlayTotal { bottle: "Office".into(), program: "Disco Elysium".into(), seconds: 3600.0 }],
            ..BottlesFiles::default()
        }
    }

    #[test]
    fn reads_bottle_programs_and_library_entries_once_each_with_bottles_play_time() {
        let p = parse(EN, &files()).unwrap();
        let rows: Vec<_> = p.rows.iter().map(|r| (r.name.as_str(), r.hours, r.status)).collect();
        assert_eq!(rows, [("Hades", Some(2.5), None), ("Pokémon Insurgence", None, None), ("Disco Elysium", Some(1.0), None), ("Tunic", None, None)]);
        let skipped: Vec<_> = p.skipped.iter().map(|s| (s.name.as_str(), s.reason.as_str())).collect();
        assert_eq!(skipped, [("Battle.net Launcher", "A launcher or installer, not a game."), ("Old Game", "Removed from its bottle in Bottles."), ("unins000", "A launcher or installer, not a game.")]);
        assert!(p.rows.iter().all(|r| r.status != Some(ImportStatus::Finished)));
    }

    #[test]
    fn a_broken_bottle_is_one_skipped_row_and_the_rest_still_reads() {
        let mut f = files();
        f.bottles.push(BottleFile { folder: "Broken".into(), text: "Name: Broken\nExternal_Programs:\n  a: \"never closed\n".into() });
        let p = parse(EN, &f).unwrap();
        assert_eq!(p.rows.len(), 4);
        assert!(p.skipped.iter().any(|s| s.name == "Broken" && s.reason.contains("could not be read")));
    }

    #[test]
    fn nothing_found_or_a_broken_library_is_an_error() {
        assert!(parse(EN, &BottlesFiles::default()).is_err());
        let f = BottlesFiles { library: Some("a: [".into()), ..BottlesFiles::default() };
        assert!(parse(EN, &f).unwrap_err().contains("library.yml"));
    }

    /// A valid bottle.yml of exactly `len` bytes: one program, padded with a comment line.
    fn bottle_of_len(name: &str, len: usize) -> String {
        let mut text = format!("External_Programs:\n    p:\n        id: p-{name}\n        name: {name}\nName: {name}\n#");
        text.push_str(&"x".repeat(len - text.len() - 1));
        text.push('\n');
        assert_eq!(text.len(), len);
        text
    }

    #[test]
    fn a_bottle_over_the_size_cap_is_one_skipped_row_and_the_rest_still_reads() {
        let mut f = files();
        f.bottles.push(BottleFile { folder: "Huge".into(), text: bottle_of_len("Celeste", 2 * MAX_FILE_BYTES as usize) });
        f.too_large.push("Left on disk".into());
        let p = parse(EN, &f).unwrap();
        assert_eq!(p.rows.len(), 4, "the other bottles and the Library still import");
        assert!(!p.rows.iter().any(|r| r.name == "Celeste"));
        let too_large: Vec<_> = p.skipped.iter().filter(|s| s.reason.contains("too large")).map(|s| (s.name.as_str(), s.reason.as_str())).collect();
        assert_eq!(too_large, [("Left on disk", "This bottle's bottle.yml is too large to read."), ("Huge", "This bottle's bottle.yml is too large to read.")]);
    }

    #[test]
    fn a_bottle_at_or_just_under_the_cap_reads_and_one_byte_over_does_not() {
        let cap = MAX_FILE_BYTES as usize;
        for (len, reads) in [(cap - 1, true), (cap, true), (cap + 1, false)] {
            let f = BottlesFiles { bottles: vec![BottleFile { folder: "B".into(), text: bottle_of_len("Celeste", len) }], ..BottlesFiles::default() };
            let p = parse(EN, &f).unwrap();
            assert_eq!(p.rows.iter().any(|r| r.name == "Celeste"), reads, "{len} bytes");
            assert_eq!(p.skipped.is_empty(), reads, "{len} bytes");
        }
    }

    #[test]
    fn a_library_over_the_size_cap_is_skipped_and_the_bottles_still_read() {
        let f = BottlesFiles { library: None, library_too_large: true, ..files() };
        let p = parse(EN, &f).unwrap();
        let rows: Vec<_> = p.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(rows, ["Hades", "Pokémon Insurgence"]);
        assert!(p.skipped.iter().any(|s| s.name.is_empty() && s.reason == "Bottles' library.yml is too large to read."));
        let big = BottlesFiles { library: Some(format!("{LIBRARY}#{}\n", "x".repeat(MAX_FILE_BYTES as usize))), ..files() };
        assert!(parse(EN, &big).unwrap().skipped.iter().any(|s| s.reason == "Bottles' library.yml is too large to read."));
    }

    #[test]
    fn a_lone_file_over_the_cap_is_a_report_line_not_an_error() {
        let p = parse(EN, &BottlesFiles { too_large: vec!["Games".into()], ..BottlesFiles::default() }).unwrap();
        assert_eq!((p.rows.len(), p.skipped.len()), (0, 1));
        let p = parse(EN, &BottlesFiles { library_too_large: true, ..BottlesFiles::default() }).unwrap();
        assert_eq!((p.rows.len(), p.skipped.len()), (0, 1));
    }

    #[test]
    fn a_name_with_no_letter_or_digit_is_skipped_and_other_scripts_import() {
        let bottle = "External_Programs:\n    a:\n        id: a\n        name: '???'\n    b:\n        id: b\n        name: '-'\n    c:\n        id: c\n        name: \"\\u30DE\\u30EA\\u30AA\"\n    d:\n        id: d\n        name: \"\\u0412\\u0435\\u0434\\u044C\\u043C\\u0430\\u043A\"\nName: Games\n";
        let library = "x:\n  bottle:\n    name: Office\n  id: x\n  name: '...'\n";
        let f = BottlesFiles { library: Some(library.into()), bottles: vec![BottleFile { folder: "Games".into(), text: bottle.into() }], play: vec![PlayTotal { bottle: "Games".into(), program: "???".into(), seconds: 3600.0 }], ..BottlesFiles::default() };
        let p = parse(EN, &f).unwrap();
        let rows: Vec<_> = p.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(rows, ["Ведьмак", "マリオ"]);
        let skipped: Vec<_> = p.skipped.iter().map(|s| (s.name.as_str(), s.reason.as_str())).collect();
        assert_eq!(skipped, [("-", "No game name"), ("???", "No game name"), ("...", "No game name")]);
    }

    #[test]
    fn tells_a_library_from_a_bottle_config() {
        assert!(is_library(LIBRARY));
        assert!(!is_library(GAMES_BOTTLE));
    }
}
