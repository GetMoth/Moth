//! Emulated games (Phase 14e): retro and console games the person owns as files, started through
//! the emulator they already use and tracked as the game. Pure: the caller lists folders and finds
//! emulators; this says which files are games, what they're called, which emulator starts them and
//! with which arguments (never a shell line), and where libretro keeps their covers.
//!
//! Presets checked against each emulator's own source: RetroArch `-L <core> <file>`; DuckStation and
//! PCSX2 `-batch -- <file>` (`CHECK_ARG("-batch")`, `CHECK_ARG("--")`); Dolphin `-b -e <file>`
//! (`--batch`, `--exec`); melonDS, mGBA and PPSSPP take the file as their argument; RPCS3 `--no-gui <file>`
//! (`arg_no_gui`, `parser.positionalArguments()` in `rpcs3.cpp`).
//!
//! Rules: Moth never downloads games, BIOS files or cores, and only starts files inside folders the
//! person added.

use crate::i18n::{tr, tr_plural, tr_with, Lang};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// The systems Moth knows, first wave (Nenad, 2026-10-16). GameCube and Wii share one folder kind:
/// the same emulator and file types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum System {
    Snes,
    Ps1,
    Ps2,
    Gc,
    Psp,
    Gba,
    Nds,
    Ps3,
}

impl System {
    pub const ALL: [System; 8] = [System::Snes, System::Ps1, System::Ps2, System::Ps3, System::Gc, System::Psp, System::Gba, System::Nds];

    pub fn id(self) -> &'static str {
        match self {
            System::Snes => "snes",
            System::Ps1 => "ps1",
            System::Ps2 => "ps2",
            System::Gc => "gc",
            System::Psp => "psp",
            System::Gba => "gba",
            System::Nds => "nds",
            System::Ps3 => "ps3",
        }
    }

    pub fn from_id(id: &str) -> Option<System> {
        System::ALL.into_iter().find(|s| s.id() == id)
    }

    /// Words, not logos (Phase 13's logo question is open).
    pub fn name(self) -> &'static str {
        match self {
            System::Snes => "SNES",
            System::Ps1 => "PlayStation",
            System::Ps2 => "PlayStation 2",
            System::Gc => "GameCube / Wii",
            System::Psp => "PSP",
            System::Gba => "Game Boy Advance",
            System::Nds => "Nintendo DS",
            System::Ps3 => "PlayStation 3",
        }
    }

    /// File types that hold a game. A PS1 `.bin` is reached through its `.cue`, so it isn't listed.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            System::Snes => &["sfc", "smc", "zip", "7z"],
            System::Ps1 => &["cue", "chd", "pbp", "m3u"],
            System::Ps2 => &["iso", "chd", "cso", "m3u"],
            System::Gc => &["iso", "rvz", "gcm", "gcz", "ciso", "wbfs", "wia"],
            System::Psp => &["iso", "cso", "pbp", "chd"],
            System::Gba => &["gba", "zip", "7z"],
            System::Nds => &["nds", "zip", "7z"],
            System::Ps3 => &["iso"],
        }
    }

    /// libretro-thumbnails' folder names for the system, in the order to try.
    pub fn libretro_names(self) -> &'static [&'static str] {
        match self {
            System::Snes => &["Nintendo - Super Nintendo Entertainment System"],
            System::Ps1 => &["Sony - PlayStation"],
            System::Ps2 => &["Sony - PlayStation 2"],
            System::Gc => &["Nintendo - GameCube", "Nintendo - Wii"],
            System::Psp => &["Sony - PlayStation Portable"],
            System::Gba => &["Nintendo - Game Boy Advance"],
            System::Nds => &["Nintendo - Nintendo DS"],
            System::Ps3 => &["Sony - PlayStation 3"],
        }
    }

    /// The emulators that run it, the usual choice first.
    pub fn emulators(self) -> &'static [Emulator] {
        match self {
            System::Snes => &[Emulator::RetroArch],
            System::Ps1 => &[Emulator::DuckStation, Emulator::RetroArch],
            System::Ps2 => &[Emulator::Pcsx2],
            System::Gc => &[Emulator::Dolphin],
            System::Psp => &[Emulator::Ppsspp, Emulator::RetroArch],
            System::Gba => &[Emulator::Mgba, Emulator::RetroArch],
            System::Nds => &[Emulator::MelonDs, Emulator::RetroArch],
            System::Ps3 => &[Emulator::Rpcs3],
        }
    }

    /// RetroArch cores for the system, best first (file stem before `_libretro`).
    pub fn cores(self) -> &'static [&'static str] {
        match self {
            System::Snes => &["snes9x", "bsnes", "bsnes_hd_beta", "snes9x2010"],
            System::Ps1 => &["swanstation", "mednafen_psx_hw", "mednafen_psx", "pcsx_rearmed"],
            System::Ps2 => &["pcsx2"],
            System::Gc => &["dolphin"],
            System::Psp => &["ppsspp"],
            System::Gba => &["mgba", "vba_next", "gpsp"],
            System::Nds => &["melonds", "melondsds", "desmume"],
            System::Ps3 => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Emulator {
    RetroArch,
    DuckStation,
    Pcsx2,
    Dolphin,
    Ppsspp,
    Mgba,
    MelonDs,
    Rpcs3,
}

impl Emulator {
    pub const ALL: [Emulator; 8] = [Emulator::RetroArch, Emulator::DuckStation, Emulator::Pcsx2, Emulator::Dolphin, Emulator::Ppsspp, Emulator::Mgba, Emulator::MelonDs, Emulator::Rpcs3];

    pub fn id(self) -> &'static str {
        match self {
            Emulator::RetroArch => "retroarch",
            Emulator::DuckStation => "duckstation",
            Emulator::Pcsx2 => "pcsx2",
            Emulator::Dolphin => "dolphin",
            Emulator::Ppsspp => "ppsspp",
            Emulator::Mgba => "mgba",
            Emulator::MelonDs => "melonds",
            Emulator::Rpcs3 => "rpcs3",
        }
    }

    pub fn from_id(id: &str) -> Option<Emulator> {
        Emulator::ALL.into_iter().find(|e| e.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Emulator::RetroArch => "RetroArch",
            Emulator::DuckStation => "DuckStation",
            Emulator::Pcsx2 => "PCSX2",
            Emulator::Dolphin => "Dolphin",
            Emulator::Ppsspp => "PPSSPP",
            Emulator::Mgba => "mGBA",
            Emulator::MelonDs => "melonDS",
            Emulator::Rpcs3 => "RPCS3",
        }
    }

    /// Program names on PATH (Linux, macOS).
    pub fn programs(self) -> &'static [&'static str] {
        match self {
            Emulator::RetroArch => &["retroarch"],
            Emulator::DuckStation => &["duckstation-qt", "duckstation"],
            Emulator::Pcsx2 => &["pcsx2-qt"],
            Emulator::Dolphin => &["dolphin-emu"],
            Emulator::Ppsspp => &["PPSSPPSDL", "ppsspp", "PPSSPPQt"],
            Emulator::Mgba => &["mgba-qt", "mgba"],
            Emulator::MelonDs => &["melonDS", "melonds"],
            Emulator::Rpcs3 => &["rpcs3"],
        }
    }

    pub fn flatpak(self) -> &'static str {
        match self {
            Emulator::RetroArch => "org.libretro.RetroArch",
            Emulator::DuckStation => "org.duckstation.DuckStation",
            Emulator::Pcsx2 => "net.pcsx2.PCSX2",
            Emulator::Dolphin => "org.DolphinEmu.dolphin-emu",
            Emulator::Ppsspp => "org.ppsspp.PPSSPP",
            Emulator::Mgba => "io.mgba.mGBA",
            Emulator::MelonDs => "net.kuribo64.melonDS",
            Emulator::Rpcs3 => "net.rpcs3.RPCS3",
        }
    }

    /// Where the Windows installers put it by default.
    pub fn windows_paths(self) -> &'static [&'static str] {
        match self {
            Emulator::RetroArch => &[r"C:\RetroArch-Win64\retroarch.exe", r"C:\Program Files\RetroArch\retroarch.exe"],
            Emulator::DuckStation => &[],
            Emulator::Pcsx2 => &[r"C:\Program Files\PCSX2\pcsx2-qt.exe"],
            Emulator::Dolphin => &[r"C:\Program Files\Dolphin\Dolphin.exe", r"C:\Program Files\Dolphin-x64\Dolphin.exe"],
            Emulator::Ppsspp => &[r"C:\Program Files\PPSSPP\PPSSPPWindows64.exe"],
            Emulator::Mgba => &[r"C:\Program Files\mGBA\mGBA.exe"],
            Emulator::MelonDs | Emulator::Rpcs3 => &[],
        }
    }

    /// The argument list, with `{core}` and `{file}` filled in by `arguments`.
    fn template(self) -> &'static [&'static str] {
        match self {
            Emulator::RetroArch => &["-L", "{core}", "{file}"],
            Emulator::DuckStation | Emulator::Pcsx2 => &["-batch", "--", "{file}"],
            Emulator::Dolphin => &["-b", "-e", "{file}"],
            Emulator::Rpcs3 => &["--no-gui", "{file}"],
            Emulator::Ppsspp | Emulator::Mgba | Emulator::MelonDs => &["{file}"],
        }
    }

    pub fn needs_core(self) -> bool {
        self == Emulator::RetroArch
    }
}

/// The arguments that start `file` in `emulator`; `None` when RetroArch has no core for the system.
pub fn arguments(emulator: Emulator, core: Option<&str>, file: &str) -> Option<Vec<String>> {
    if emulator.needs_core() && core.is_none() {
        return None;
    }
    Some(emulator.template().iter().map(|a| a.replace("{core}", core.unwrap_or("")).replace("{file}", file)).collect())
}

/// The best RetroArch core for the system among the core files found (`snes9x_libretro.so`...).
pub fn pick_core(system: System, core_files: &[String]) -> Option<&String> {
    let stem = |f: &str| -> String {
        let name = f.rsplit(['/', '\\']).next().unwrap_or(f).to_ascii_lowercase();
        name.split("_libretro").next().unwrap_or("").to_string()
    };
    system.cores().iter().find_map(|want| core_files.iter().find(|f| stem(f) == *want))
}

const REGIONS: [&str; 22] = [
    "USA", "Europe", "Japan", "World", "Germany", "France", "Spain", "Italy", "Korea", "Asia", "Australia", "Brazil", "Canada", "China", "Netherlands", "Sweden", "Russia", "UK", "En", "Fr", "De", "Es",
];

/// A No-Intro / Redump file name made readable: tags in `()` and `[]` dropped, a trailing article
/// put back in front ("Legend of Zelda, The - …" is "The Legend of Zelda - …"), and the region kept
/// as a detail.
pub fn clean_name(stem: &str) -> (String, Option<String>) {
    let mut name = String::new();
    let mut region = None;
    let mut depth = 0usize;
    let mut tag = String::new();
    for c in stem.chars() {
        match c {
            '(' | '[' => {
                depth += 1;
                tag.clear();
            }
            ')' | ']' if depth > 0 => {
                depth -= 1;
                if region.is_none() && c == ')' && tag.split(',').map(str::trim).any(|t| REGIONS.contains(&t)) {
                    region = Some(tag.trim().to_string());
                }
            }
            _ if depth > 0 => tag.push(c),
            _ => name.push(c),
        }
    }
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.replace('_', " ");
    let fixed = ["The", "A", "An"].iter().find_map(|article| {
        let mark = format!(", {article}");
        if let Some(rest) = name.strip_suffix(&mark) {
            return Some(format!("{article} {rest}"));
        }
        name.find(&format!("{mark} - ")).map(|at| format!("{article} {}{}", &name[..at], &name[at + mark.len()..]))
    });
    (fixed.unwrap_or(name).trim().to_string(), region)
}

/// The disc number a Redump name carries ("(Disc 2)"), if any.
fn disc_of(stem: &str) -> Option<u32> {
    let lower = stem.to_ascii_lowercase();
    let at = lower.find("(disc ")? + 6;
    lower[at..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

fn without_disc(stem: &str) -> String {
    let lower = stem.to_ascii_lowercase();
    match lower.find("(disc ") {
        Some(at) => {
            let end = stem[at..].find(')').map_or(stem.len(), |e| at + e + 1);
            format!("{}{}", &stem[..at], &stem[end..]).split_whitespace().collect::<Vec<_>>().join(" ")
        }
        None => stem.to_string(),
    }
}

const SLUG_MAX: usize = 60;

/// The name as compared for identity: trimmed, lower-case, Unicode NFC.
pub fn name_key(name: &str) -> String {
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(&name.trim().to_lowercase()).into_owned()
}

/// A short stable hash (FNV-1a 64, low 32 bits) of the name's key: eight hex digits.
pub fn short_hash(name: &str) -> String {
    let h = name_key(name).bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    format!("{:08x}", h & 0xffff_ffff)
}

/// Whether the ASCII slug of this name would stand for other names too: it dropped letters (CJK,
/// accents), symbols that tell titles apart (`C++` and `C#`), or cut a long name short.
pub fn slug_is_lossy(name: &str, ascii_len: usize, cap: usize) -> bool {
    ascii_len > cap || name.chars().any(|c| (c.is_alphanumeric() && !c.is_ascii()) || "+#@$%*=<>~".contains(c))
}

/// The ASCII letters and digits of the name joined by dashes, no cap.
pub fn ascii_slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// A slug for the appid: lower-case letters and digits joined by dashes, at most 60 characters. A
/// name whose slug would not be its own (see `slug_is_lossy`) gets `-<hash of the whole name>`, so
/// `ゲーム A` and `ゲーム B`, or two long names that differ only at the end, stay two games. Names
/// that were already unique keep the slug they always had.
pub fn slug(name: &str) -> String {
    slug_capped(name, SLUG_MAX)
}

/// The slug earlier Moths minted, spelled as they did (no Unicode normalisation): `hash_non_ascii`
/// is what local games did for names with letters outside ASCII; emulated games never hashed. Used to
/// find the id a game already has before minting a new one.
pub fn legacy_slug(name: &str, cap: usize, hash_non_ascii: bool) -> String {
    let lower = name.trim().to_lowercase();
    let ascii = ascii_slug(&lower);
    let base: String = if ascii.is_empty() { "game".into() } else { ascii.chars().take(cap).collect::<String>().trim_end_matches('-').to_string() };
    if hash_non_ascii && lower.chars().any(|c| c.is_alphanumeric() && !c.is_ascii()) {
        let h = lower.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
        format!("{base}-{:08x}", h & 0xffff_ffff)
    } else {
        base
    }
}

/// `slug` with another length cap (`usize::MAX` for none).
pub fn slug_capped(name: &str, cap: usize) -> String {
    let composed = icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(name).into_owned();
    let name = composed.as_str();
    let ascii = ascii_slug(name);
    let lossy = slug_is_lossy(name, ascii.chars().count(), cap) || (ascii.is_empty() && !name.trim().is_empty());
    let base: String = if ascii.is_empty() { "game".into() } else { ascii.chars().take(cap).collect::<String>().trim_end_matches('-').to_string() };
    if lossy {
        format!("{base}-{}", short_hash(name))
    } else {
        base
    }
}

pub fn appid(system: System, slug: &str) -> String {
    format!("emu:{}:{slug}", system.id())
}

/// The system an `emu:` appid names.
pub fn system_of(appid: &str) -> Option<System> {
    System::from_id(appid.strip_prefix("emu:")?.split(':').next()?)
}

/// One game found in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmuGame {
    pub appid: String,
    pub system: System,
    pub name: String,
    pub region: Option<String>,
    /// The file to start, relative to the folder: the `.m3u` of a multi-disc set when there is one,
    /// else its first disc.
    pub file: String,
    /// The file's stem as found, for the libretro thumbnail ("Chrono Trigger (USA)").
    pub original: String,
    pub discs: u32,
    /// The other revisions of this game found beside the chosen file ("(Rev 1)", "(v1.1)"), sorted.
    pub others: Vec<String>,
}

/// File-name tags that mark a different release of a title, not another revision of it.
const VARIANT_TAGS: [&str; 13] = ["demo", "beta", "proto", "prototype", "sample", "hack", "unl", "unlicensed", "pirate", "kiosk", "promo", "alt", "bootleg"];

/// The variant tags of a file name ("Demo", "Beta 3"), in order, joined; none for a normal release.
fn variant_label(stem: &str) -> Option<String> {
    let mut found: Vec<&str> = Vec::new();
    let mut rest = stem;
    while let Some(open) = rest.find(['(', '[']) {
        let after = &rest[open + 1..];
        let close = after.find([')', ']']).unwrap_or(after.len());
        let tag = after[..close].trim();
        if tag.split(|c: char| !c.is_alphanumeric()).next().is_some_and(|w| VARIANT_TAGS.contains(&w.to_ascii_lowercase().as_str())) {
            found.push(tag);
        }
        rest = &after[close.min(after.len())..];
    }
    (!found.is_empty()).then(|| found.join(", "))
}

/// A revision tag in a file name as a comparable number: "(Rev 2)" is 2, "(Rev A)" is 1, "(v1.1)" is
/// 1.1; no tag is lowest.
fn revision_of(stem: &str) -> (u32, u32) {
    let mut best = (0, 0);
    let mut rest = stem;
    while let Some(open) = rest.find(['(', '[']) {
        let after = &rest[open + 1..];
        let close = after.find([')', ']']).unwrap_or(after.len());
        let tag = after[..close].trim().to_ascii_lowercase();
        let found = if let Some(r) = tag.strip_prefix("rev ") {
            let r = r.trim();
            r.parse().ok().map(|n| (n, 0)).or_else(|| (r.len() == 1).then(|| r.as_bytes()[0]).filter(u8::is_ascii_lowercase).map(|b| (u32::from(b - b'a') + 1, 0)))
        } else if let Some(v) = tag.strip_prefix('v') {
            let (major, minor) = v.split_once('.').unwrap_or((v, "0"));
            major.parse().ok().zip(minor.split(|c: char| !c.is_ascii_digit()).next().and_then(|m| m.parse().ok()))
        } else {
            None
        };
        best = best.max(found.unwrap_or((0, 0)));
        rest = &after[close.min(after.len())..];
    }
    best
}

fn split_ext(rel: &str) -> Option<(&str, String)> {
    let name = rel.rsplit(['/', '\\']).next()?;
    let (stem, ext) = name.rsplit_once('.')?;
    Some((stem, ext.to_ascii_lowercase()))
}

/// The games in a folder of one system, from its files' relative paths. Multi-disc sets become one
/// game; two regions of one title stay two games, and so do a demo, beta, prototype or hack of it; the revisions of one title in one region ("(USA)",
/// "(USA) (Rev 1)") are one game that starts from the highest revision (then the first file by name),
/// the rest listed in `others`.
pub fn games_in(system: System, files: &[String]) -> Vec<EmuGame> {
    use std::collections::BTreeMap;
    type Member<'a> = (&'a String, String, Option<u32>);
    let mut groups: BTreeMap<String, Vec<Member>> = BTreeMap::new();
    for f in files {
        let Some((stem, ext)) = split_ext(f) else { continue };
        if !system.extensions().contains(&ext.as_str()) {
            continue;
        }
        groups.entry(without_disc(stem).to_lowercase()).or_default().push((f, ext, disc_of(stem)));
    }
    let mut games: BTreeMap<String, ((u32, u32), EmuGame)> = BTreeMap::new();
    for mut members in groups.into_values() {
        members.sort_by_key(|(f, ext, disc)| (ext != "m3u", disc.unwrap_or(0), (*f).clone()));
        let Some((file, _, _)) = members.first() else { continue };
        let Some((stem, _)) = split_ext(file) else { continue };
        let original = without_disc(stem);
        let (name, region) = clean_name(&original);
        let name = match variant_label(&original) {
            Some(label) => format!("{name} ({label})"),
            None => name,
        };
        let discs = members.iter().filter(|(_, ext, _)| ext != "m3u").count().max(1) as u32;
        let tail = region.as_deref().map(|r| format!(" {r}")).unwrap_or_default();
        let game = EmuGame { appid: appid(system, &slug(&format!("{name}{tail}"))), system, name, region, file: (*file).clone(), original: original.clone(), discs, others: Vec::new() };
        let rank = revision_of(&original);
        match games.get_mut(&game.appid) {
            None => {
                games.insert(game.appid.clone(), (rank, game));
            }
            Some((best, kept)) => {
                let better = rank > *best || (rank == *best && game.file < kept.file);
                let (winner, loser) = if better { (game, std::mem::replace(kept, EmuGame { appid: String::new(), system, name: String::new(), region: None, file: String::new(), original: String::new(), discs: 0, others: Vec::new() })) } else { (kept.clone(), game) };
                let mut others = winner.others.clone();
                others.push(loser.file.clone());
                others.extend(loser.others);
                others.sort();
                *kept = EmuGame { others, ..winner };
                if better {
                    *best = rank;
                }
            }
        }
    }
    games.into_values().map(|(_, g)| g).collect()
}

/// libretro-thumbnails' box art address for a game, per system folder name to try. The project
/// names files after the No-Intro name with `&*/:\`<>?\\|"` replaced by `_`.
pub fn thumbnail_urls(system: System, original: &str) -> Vec<String> {
    let name: String = original.chars().map(|c| if "&*/:`<>?\\|\"".contains(c) { '_' } else { c }).collect();
    let enc = |s: &str| -> String {
        s.bytes()
            .map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect()
    };
    system.libretro_names().iter().map(|sys| format!("https://thumbnails.libretro.com/{}/Named_Boxarts/{}.png", enc(sys), enc(&name))).collect()
}

/// "Starts in RetroArch (snes9x)." for the card's How it starts line.
pub fn starts_in(lang: Lang, emulator: Option<Emulator>, core: Option<&str>) -> String {
    match (emulator, core) {
        (Some(e), Some(c)) if e.needs_core() => tr_with(lang, "Starts in {} ({}).", &[e.name(), c]),
        (Some(e), _) => tr_with(lang, "Starts in {}.", &[e.name()]),
        (None, _) => tr(lang, "No emulator for this system was found on this computer. Play uses a timer."),
    }
}

/// One folder of games the person added, with its system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderIn {
    pub path: String,
    pub system: System,
    pub games: u32,
}

/// What this computer has for one system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemIn {
    pub system: System,
    /// The emulators found that run it, in the system's order.
    pub found: Vec<Emulator>,
    /// The person's choice, when they made one.
    pub chosen: Option<Emulator>,
    /// RetroArch's core for it, when RetroArch is the one used.
    pub core: Option<String>,
}

impl SystemIn {
    /// The emulator Play uses: the person's choice if it is still here, else the first found.
    pub fn used(&self) -> Option<Emulator> {
        self.chosen.filter(|c| self.found.contains(c)).or_else(|| self.found.first().copied())
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct EmuChoice {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct EmuFolderRow {
    pub path: String,
    pub system: String,
    /// "SNES · 42 games"
    pub sub: String,
    pub remove_label: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct EmuSystemRow {
    pub id: String,
    pub name: String,
    /// "Starts in RetroArch (snes9x)." or why it can't start.
    pub line: String,
    pub emulators: Vec<EmuChoice>,
    pub chosen: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct EmulationView {
    pub title: String,
    pub sub: String,
    pub folders: Vec<EmuFolderRow>,
    pub empty: String,
    pub add_label: String,
    pub system_label: String,
    /// Every system, for the add-folder choice.
    pub systems: Vec<EmuChoice>,
    /// The systems that have a folder: which emulator starts them.
    pub used: Vec<EmuSystemRow>,
    pub scan_label: String,
    pub rules: String,
}

/// The "How it starts" line for one system on this computer.
pub fn system_line(lang: Lang, s: &SystemIn) -> String {
    match s.used() {
        Some(Emulator::RetroArch) if s.core.is_none() => tr_with(lang, "RetroArch has no core for {}. Install one or choose another emulator.", &[s.system.name()]),
        used => starts_in(lang, used, s.core.as_deref().map(|c| c.rsplit(['/', '\\']).next().unwrap_or(c).split("_libretro").next().unwrap_or(c))),
    }
}

pub fn view(lang: Lang, folders: &[FolderIn], systems: &[SystemIn]) -> EmulationView {
    let rows = folders
        .iter()
        .map(|f| EmuFolderRow { path: f.path.clone(), system: f.system.id().into(), sub: tr_with(lang, "{} · {}", &[f.system.name(), &tr_plural(lang, f.games as i64, "{} game", "{} games")]), remove_label: tr(lang, "Remove") })
        .collect();
    let in_use: Vec<System> = System::ALL.into_iter().filter(|s| folders.iter().any(|f| f.system == *s)).collect();
    let used = in_use
        .iter()
        .filter_map(|sys| systems.iter().find(|s| s.system == *sys))
        .map(|s| EmuSystemRow {
            id: s.system.id().into(),
            name: s.system.name().into(),
            line: system_line(lang, s),
            emulators: s.found.iter().map(|e| EmuChoice { id: e.id().into(), label: e.name().into() }).collect(),
            chosen: s.used().map(|e| e.id().into()),
        })
        .collect();
    EmulationView {
        title: tr(lang, "Emulated games"),
        sub: tr(lang, "Files started in your emulator count as the game. Add a folder per system."),
        folders: rows,
        empty: tr(lang, "No folders yet."),
        add_label: tr(lang, "Add a folder…"),
        system_label: tr(lang, "System"),
        systems: System::ALL.iter().map(|s| EmuChoice { id: s.id().into(), label: s.name().into() }).collect(),
        used,
        scan_label: tr(lang, "Look again"),
        rules: tr(lang, "Moth only starts files in these folders. It never downloads games, BIOS files or cores."),
    }
}

pub fn scan_toast(lang: Lang, games: u32, folders: u32) -> String {
    tr_with(lang, "{} found in {}.", &[&tr_plural(lang, games as i64, "{} emulated game", "{} emulated games"), &tr_plural(lang, folders as i64, "{} folder", "{} folders")])
}

/// Each key that names exactly one game, to that game: a key two games share says nothing about either.
pub fn unique_keys(pairs: impl IntoIterator<Item = (String, String)>) -> HashMap<String, String> {
    let mut seen: HashMap<String, Option<String>> = HashMap::new();
    for (key, appid) in pairs {
        seen.entry(key).and_modify(|have| if have.as_deref() != Some(appid.as_str()) { *have = None }).or_insert(Some(appid));
    }
    seen.into_iter().filter_map(|(key, appid)| Some((key, appid?))).collect()
}

/// The name RetroArch gives a content file's runtime log, without `.lrtl`: the file name with its last extension
/// cut (`runtime_file.c`: `fill_pathname(path_basename(content_path), ".lrtl")`).
pub fn retroarch_log_stem(file: &str) -> &str {
    let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
    base.rsplit_once('.').map_or(base, |(stem, _)| stem)
}

/// Minutes in one RetroArch runtime log: JSON whose `runtime` is `H:MM:SS` (`runtime_file.c`, `"%u:%02u:%02u"`).
/// `None` for anything else.
pub fn retroarch_minutes(text: &str) -> Option<f64> {
    let doc: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut parts = doc.get("runtime")?.as_str()?.split(':').map(|p| p.parse::<u32>().ok());
    let (h, m, s) = (parts.next()??, parts.next()??, parts.next()??);
    (parts.next().is_none() && m < 60 && s < 60).then(|| f64::from(h) * 60.0 + f64::from(m) + f64::from(s) / 60.0)
}

/// Minutes per game ID in Dolphin's `TimePlayed.ini`: section `[TimePlayed]`, `GALE01 = <milliseconds>`
/// (`Core/TimePlayed.cpp`). Zero and unreadable values are left out.
pub fn dolphin_minutes(ini: &str) -> HashMap<String, f64> {
    let mut in_section = false;
    let mut out = HashMap::new();
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line == "[TimePlayed]";
            continue;
        }
        let Some((id, ms)) = line.split_once('=').filter(|_| in_section) else { continue };
        if let Ok(ms @ 1..) = ms.trim().parse::<u64>() {
            out.insert(id.trim().to_string(), ms as f64 / 60_000.0);
        }
    }
    out
}

/// Minutes per game ID in PPSSPP's `ppsspp.ini`: section `[PlayTime]`, `ULUS10336 = <seconds>,<last played>`
/// (`PlayTimeTracker::Load` in `Core/Config.cpp` takes only a value of both numbers). Zero and unreadable values are
/// left out.
pub fn ppsspp_minutes(ini: &str) -> HashMap<String, f64> {
    let mut in_section = false;
    let mut out = HashMap::new();
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line == "[PlayTime]";
            continue;
        }
        let Some((id, value)) = line.split_once('=').filter(|_| in_section) else { continue };
        let Some((secs, last)) = value.split_once(',') else { continue };
        if let (Ok(secs @ 1..), Ok(_)) = (secs.trim().parse::<u32>(), last.trim().parse::<u64>()) {
            out.insert(id.trim().to_string(), f64::from(secs) / 60.0);
        }
    }
    out
}

/// Minutes per serial in RPCS3's `GuiConfigs/persistent_settings.dat` (a Qt INI): section `[Playtime]`,
/// `BLUS30443 = <milliseconds>` (`gui_application.cpp` adds `QElapsedTimer::restart()`). Zero and unreadable values
/// are left out.
pub fn rpcs3_minutes(ini: &str) -> HashMap<String, f64> {
    let mut in_section = false;
    let mut out = HashMap::new();
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line == "[Playtime]";
            continue;
        }
        let Some((serial, ms)) = line.split_once('=').filter(|_| in_section) else { continue };
        if let Ok(ms @ 1..) = ms.trim().parse::<u64>() {
            out.insert(serial.trim().to_string(), ms as f64 / 60_000.0);
        }
    }
    out
}

/// The most of a `PARAM.SFO` read from a disc image.
pub const SFO_CAP: u32 = 64 << 10;
const SFO_ENTRIES: usize = 256;

fn le16(b: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?)))
}

/// The text value of `key` in a `PARAM.SFO` (PSF: `\0PSF`, version, key table and data table offsets, entry count,
/// then 16-byte entries of key offset, format, length, maximum length, data offset; little-endian). Only the text
/// formats (0x0004, 0x0204) count; a trailing NUL is cut. `None` for anything cut short or not shaped like a PSF.
pub fn sfo_text(sfo: &[u8], key: &str) -> Option<String> {
    (sfo.get(..4)? == b"\0PSF").then_some(())?;
    let (keys, data) = (usize::try_from(le32(sfo, 8)?).ok()?, usize::try_from(le32(sfo, 12)?).ok()?);
    let count = usize::try_from(le32(sfo, 16)?).ok()?.min(SFO_ENTRIES);
    for n in 0..count {
        let entry = 20 + n * 16;
        let name = sfo.get(keys.checked_add(le16(sfo, entry)?)?..)?;
        if name.split(|b| *b == 0).next()? != key.as_bytes() {
            continue;
        }
        if !matches!(le16(sfo, entry + 2)?, 0x0004 | 0x0204) {
            return None;
        }
        let at = data.checked_add(usize::try_from(le32(sfo, entry + 12)?).ok()?)?;
        let value = sfo.get(at..at.checked_add(usize::try_from(le32(sfo, entry + 4)?).ok()?)?)?;
        let value = value.split(|b| *b == 0).next()?;
        return Some(String::from_utf8_lossy(value).into_owned()).filter(|v| !v.is_empty());
    }
    None
}

/// How many bytes from the start of a disc image `dolphin_game_id` needs.
pub const DOLPHIN_HEAD: u64 = 0x78;
const WIA_DISC_HEADER: usize = 0x58;

/// The six-character game ID Dolphin keys play time by, from the start of a disc image: a plain GameCube or Wii
/// image (`.iso`, `.gcm`) begins with its disc header; WIA and RVZ copy it at 0x58. `None` for any other format or
/// a header without the GameCube or Wii magic.
pub fn dolphin_game_id(head: &[u8]) -> Option<String> {
    let at = match head.get(..4)? {
        b"WIA\x01" | b"RVZ\x01" => WIA_DISC_HEADER,
        _ => 0,
    };
    let disc = head.get(at..at + 0x20)?;
    let magic = disc[0x18..0x1C] == [0x5D, 0x1C, 0x9E, 0xA3] || disc[0x1C..0x20] == [0xC2, 0x33, 0x9F, 0x3D];
    let id = &disc[..6];
    (magic && id.iter().all(u8::is_ascii_alphanumeric)).then(|| String::from_utf8_lossy(id).into_owned())
}

/// Minutes per disc serial in PCSX2's `inis/playtime.dat` and DuckStation's `playtime.dat` (`GameList.cpp`):
/// fixed-width lines of a 32-character serial, a space, the total in seconds (20 characters), a space and the
/// last-played time (20 characters). A line of any other length is skipped as both emulators skip it; the first
/// line of a serial wins.
pub fn pcsx2_minutes(text: &str) -> HashMap<String, f64> {
    let mut out = HashMap::new();
    for line in text.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| l.len() == 74) {
        let (Some(serial), Some(total)) = (line.get(..32).map(str::trim), line.get(33..53).map(str::trim)) else { continue };
        if serial.is_empty() || out.contains_key(serial) {
            continue;
        }
        if let Ok(secs @ 1..) = total.parse::<u64>() {
            out.insert(serial.to_string(), secs as f64 / 60.0);
        }
    }
    out
}

/// One file or folder on an ISO 9660 disc: where its bytes start in the image and how many there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsoExtent {
    pub at: u64,
    pub len: u32,
}

/// How an ISO 9660 disc's 2048-byte user-data sectors sit inside the image file: cooked `.iso` (2048, offset 0),
/// raw CD Mode 2/XA Form 1 `.bin` (2352, offset 24 — standard PS1), or raw CD Mode 1 `.bin` (2352, offset 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsoLayout {
    pub sector: u64,
    pub offset: u64,
}

pub const ISO_SECTOR: u64 = 2048;
/// Where the primary volume descriptor sits: sector 16.
pub const ISO_PVD_AT: u64 = 16 * ISO_SECTOR;
pub const ISO_PVD_LBA: u64 = 16;
pub const ISO_LAYOUTS: [IsoLayout; 3] = [
    IsoLayout { sector: 2048, offset: 0 },
    IsoLayout { sector: 2352, offset: 24 },
    IsoLayout { sector: 2352, offset: 16 },
];
/// The most of a root folder or of `SYSTEM.CNF` read from a PS1/PS2 image.
pub const PS2_DIR_CAP: u32 = 64 << 10;
pub const PS2_CNF_CAP: u32 = 4 << 10;

/// Byte offset of logical sector `lba`'s 2048-byte user data under `layout`.
pub fn iso_sector_at(layout: IsoLayout, lba: u64) -> Option<u64> {
    lba.checked_mul(layout.sector)?.checked_add(layout.offset)
}

/// The first track file named by a `.cue` sheet (`FILE "Disc 1.bin" BINARY` or unquoted `FILE disc.bin BINARY`).
pub fn cue_first_file(text: &str) -> Option<&str> {
    for raw in text.lines() {
        let line = raw.trim_start_matches('\u{feff}').trim();
        let Some(rest) = line.get(..4).filter(|h| h.eq_ignore_ascii_case("FILE")).and_then(|_| line.get(4..)) else {
            continue;
        };
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let rest = rest.trim_start();
        let name = if let Some(quoted) = rest.strip_prefix('"') {
            let Some((inside, _)) = quoted.split_once('"') else { continue };
            inside.trim()
        } else {
            rest.split_whitespace().next().unwrap_or("")
        };
        if !name.is_empty() {
            return Some(name);
        }
    }
    None
}

/// Every disc entry in a `.m3u` playlist (non-empty, non-comment lines), bounded to 16 discs.
pub fn m3u_discs(text: &str) -> Vec<&str> {
    text.lines()
        .map(|l| l.trim_start_matches('\u{feff}').trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .take(16)
        .collect()
}

/// The first disc entry in a `.m3u` playlist (first non-empty, non-comment line).
pub fn m3u_first_disc(text: &str) -> Option<&str> {
    m3u_discs(text).into_iter().next()
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The root folder named by a primary volume descriptor (type 1, `CD001`, its root record at byte 156).
pub fn iso_root(pvd: &[u8]) -> Option<IsoExtent> {
    (pvd.first() == Some(&1) && pvd.get(1..6) == Some(b"CD001")).then_some(())?;
    Some(IsoExtent { at: u64::from(le32(pvd, 158)?) * ISO_SECTOR, len: le32(pvd, 166)? })
}

/// The file called `name` in one ISO 9660 folder's records, compared without case and without the `;1` version.
/// Records never cross a sector; a zero length byte pads to the next one.
pub fn iso_find(dir: &[u8], name: &str) -> Option<IsoExtent> {
    iso_entry(dir, name, false)
}

/// Like `iso_find`, for the folder called `name`.
pub fn iso_find_folder(dir: &[u8], name: &str) -> Option<IsoExtent> {
    iso_entry(dir, name, true)
}

fn iso_entry(dir: &[u8], name: &str, folder: bool) -> Option<IsoExtent> {
    let mut i = 0;
    while i < dir.len() {
        let len = usize::from(dir[i]);
        if len == 0 {
            i = (i / ISO_SECTOR as usize + 1) * ISO_SECTOR as usize;
            continue;
        }
        let record = dir.get(i..i + len)?;
        let id_len = usize::from(*record.get(32)?);
        let id = record.get(33..33 + id_len)?;
        let id = id.split(|b| *b == b';').next().unwrap_or(id);
        if (record[25] & 2 != 0) == folder && id.eq_ignore_ascii_case(name.as_bytes()) {
            return Some(IsoExtent { at: u64::from(le32(record, 2)?) * ISO_SECTOR, len: le32(record, 10)? });
        }
        i += len;
    }
    None
}

/// The serial PCSX2 keys a PS2 disc's play time by, from its `SYSTEM.CNF` (`CDVD.cpp`, `GetPS2ElfName` and
/// `ExecutablePathToSerial`): the last `BOOT2` (or PS1 `BOOT`) line's program name after its last `\` (else `:`),
/// without its `;1`, shaped `????_???.??*`; dots dropped, `_` made `-`, upper case. `cdrom0:\SLUS_209.46;1` is
/// `SLUS-20946`.
pub fn ps2_serial(system_cnf: &str) -> Option<String> {
    let boot = system_cnf
        .split('\n')
        .filter_map(|line| line.trim().split_once('='))
        .filter(|(key, _)| matches!(key.trim(), "BOOT2" | "BOOT"))
        .map(|(_, value)| value.trim())
        .next_back()?;
    let name = boot.rsplit_once('\\').or_else(|| boot.rsplit_once(':')).map_or(boot, |(_, n)| n);
    let name = name.rsplit_once(';').map_or(name, |(n, _)| n);
    let b = name.as_bytes();
    (b.len() >= 11 && matches!(b[4], b'_' | b'-') && b[8] == b'.').then_some(())?;
    Some(name.chars().filter(|c| *c != '.').map(|c| if c == '_' { '-' } else { c.to_ascii_uppercase() }).collect())
}

pub fn system_from_libretro_name(name: &str) -> Option<System> {
    let trimmed = name.trim();
    let stem = trimmed.strip_suffix(".lpl").or_else(|| trimmed.strip_suffix(".LPL")).unwrap_or(trimmed).trim();
    if stem.is_empty() {
        return None;
    }
    System::ALL.into_iter().find(|s| s.libretro_names().iter().any(|n| n.eq_ignore_ascii_case(stem)))
}

pub fn system_from_core_path(core_path: &str) -> Option<System> {
    let trimmed = core_path.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("DETECT") {
        return None;
    }
    let file = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    let stem = file
        .strip_suffix(".so")
        .or_else(|| file.strip_suffix(".dll"))
        .or_else(|| file.strip_suffix(".dylib"))
        .or_else(|| file.strip_suffix(".SO"))
        .or_else(|| file.strip_suffix(".DLL"))
        .unwrap_or(file);
    let core = stem.strip_suffix("_libretro").or_else(|| stem.strip_suffix("_LIBRETRO")).unwrap_or(stem);
    System::ALL.into_iter().find(|s| s.cores().iter().any(|c| c.eq_ignore_ascii_case(core)))
}

fn strip_retroarch_archive_member(raw_path: &str) -> &str {
    let mut search_from = 0;
    while let Some(rel) = raw_path[search_from..].find('#') {
        let idx = search_from + rel;
        let before = &raw_path[..idx];
        let tail = before.rsplit(['/', '\\']).next().unwrap_or(before).to_ascii_lowercase();
        if tail.ends_with(".zip") || tail.ends_with(".7z") || tail.ends_with(".apk") {
            return before;
        }
        search_from = idx + 1;
    }
    raw_path
}

fn playlist_parent_dir(raw_path: &str) -> Option<String> {
    let without_archive = strip_retroarch_archive_member(raw_path).trim();
    if without_archive.is_empty() {
        return None;
    }
    let trimmed = without_archive.trim_end_matches(['/', '\\']);
    let idx = trimmed.rfind(['/', '\\'])?;
    let parent = &trimmed[..idx];
    if parent.is_empty() || (parent.len() == 2 && parent.ends_with(':')) {
        return None;
    }
    Some(parent.to_string())
}

pub fn retroarch_playlist_folders(playlist_stem: &str, text: &str) -> Vec<(String, System)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let from_stem = system_from_libretro_name(playlist_stem);
    let mut push = |raw_path: &str, db_name: Option<&str>, core_path: Option<&str>, default_core: Option<&str>| {
        let db = db_name.map(str::trim).filter(|s| !s.is_empty());
        let from_db = db.and_then(system_from_libretro_name);
        if from_db.is_none() && (db.is_some_and(|s| s.contains(" - ")) || (from_stem.is_none() && playlist_stem.contains(" - "))) {
            return;
        }
        let Some(system) = from_db
            .or(from_stem)
            .or_else(|| core_path.and_then(system_from_core_path))
            .or_else(|| default_core.and_then(system_from_core_path))
        else {
            return;
        };
        let Some(dir) = playlist_parent_dir(raw_path) else { return };
        if seen.insert((dir.clone(), system)) {
            out.push((dir, system));
        }
    };

    if let Ok(doc) = serde_json::from_str::<serde_json::Value>(text) {
        if let Some(items) = doc.get("items").and_then(|v| v.as_array()) {
            let default_core = doc.get("default_core_path").and_then(|v| v.as_str());
            for item in items {
                let Some(path) = item.get("path").and_then(|v| v.as_str()) else { continue };
                let db_name = item.get("db_name").and_then(|v| v.as_str());
                let core_path = item.get("core_path").and_then(|v| v.as_str());
                push(path, db_name, core_path, default_core);
            }
            return out;
        }
    }

    let lines: Vec<&str> = text.lines().collect();
    for chunk in lines.chunks_exact(6) {
        push(chunk[0], Some(chunk[5]), Some(chunk[2]), None);
    }
    out
}

pub fn system_from_folder_name(name: &str) -> Option<System> {
    match name.trim().to_ascii_lowercase().as_str() {
        "snes" | "sfc" | "superfamicom" | "snesna" | "sneshd" => Some(System::Snes),
        "psx" | "ps1" => Some(System::Ps1),
        "ps2" => Some(System::Ps2),
        "gc" | "gamecube" | "wii" => Some(System::Gc),
        "psp" => Some(System::Psp),
        "gba" => Some(System::Gba),
        "nds" => Some(System::Nds),
        "ps3" => Some(System::Ps3),
        _ => None,
    }
}

pub fn expand_home_path(raw: &str, home: Option<&str>) -> Option<String> {
    let mut s = raw.trim().to_string();
    if s.is_empty() {
        return None;
    }
    if let Some(h) = home {
        let h_trimmed = h.trim_end_matches(['/', '\\']);
        if s == "~" {
            s = h_trimmed.to_string();
        } else if let Some(rest) = s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")) {
            let sep = if h.contains('\\') { '\\' } else { '/' };
            s = format!("{h_trimmed}{sep}{rest}");
        }
        for token in ["$HOME", "${HOME}", "%HOME%", "%USERPROFILE%", "$env:USERPROFILE", "${env:USERPROFILE}"] {
            if s.contains(token) {
                s = s.replace(token, h_trimmed);
            }
        }
    }
    if s == "~" || s.starts_with("~/") || s.starts_with("~\\") || s.starts_with('$') || s.starts_with('%') {
        return None;
    }
    Some(s)
}

pub fn emudeck_roms_path(settings_text: &str, home: Option<&str>) -> Option<String> {
    let mut found = None;
    for raw_line in settings_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map(str::trim_start).unwrap_or(line);
        let Some((lhs, rhs)) = line.split_once('=') else { continue };
        let key = lhs.trim().trim_start_matches('$');
        if !key.eq_ignore_ascii_case("romsPath") {
            continue;
        }
        let val = rhs.trim();
        let unquoted = if let Some(rest) = val.strip_prefix('"') {
            let Some((inside, after)) = rest.split_once('"') else { continue };
            let after = after.trim();
            if !after.is_empty() && !after.starts_with('#') {
                continue;
            }
            inside
        } else if let Some(rest) = val.strip_prefix('\'') {
            let Some((inside, after)) = rest.split_once('\'') else { continue };
            let after = after.trim();
            if !after.is_empty() && !after.starts_with('#') {
                continue;
            }
            inside
        } else {
            val.split('#').next().unwrap_or(val).trim()
        };
        if let Some(expanded) = expand_home_path(unquoted, home) {
            found = Some(expanded);
        }
    }
    found
}

fn xml_unescape(raw: &str) -> String {
    raw.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn xml_attr<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(pos) = rest.find('=') {
        let before = rest[..pos].trim_end();
        let name = before.rsplit(|c: char| c.is_ascii_whitespace() || c == '<').next().unwrap_or("");
        let after = rest[pos + 1..].trim_start();
        let Some(quote) = after.chars().next().filter(|&c| c == '"' || c == '\'') else {
            rest = after;
            continue;
        };
        let body = &after[quote.len_utf8()..];
        let end = body.find(quote)?;
        let val = &body[..end];
        if name.eq_ignore_ascii_case(key) {
            return Some(val);
        }
        rest = &body[end + quote.len_utf8()..];
    }
    None
}

pub fn es_de_rom_directory(xml: &str, home: Option<&str>) -> Option<String> {
    let mut rest = xml;
    let mut found = None;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt..];
        if let Some(after_comment) = rest.strip_prefix("<!--") {
            if let Some(end) = after_comment.find("-->") {
                rest = &after_comment[end + 3..];
                continue;
            }
            break;
        }
        let Some(gt) = rest.find('>') else { break };
        let tag = &rest[..=gt];
        rest = &rest[gt + 1..];
        if !tag.starts_with("<string") || !tag[7..].starts_with(|c: char| c.is_ascii_whitespace()) {
            continue;
        }
        if xml_attr(tag, "name").is_some_and(|n| n.eq_ignore_ascii_case("ROMDirectory")) {
            if let Some(val) = xml_attr(tag, "value") {
                if let Some(expanded) = expand_home_path(&xml_unescape(val), home) {
                    found = Some(expanded);
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn names_are_cleaned_the_no_intro_way_and_keep_the_region() {
        assert_eq!(clean_name("Chrono Trigger (USA)"), ("Chrono Trigger".into(), Some("USA".into())));
        assert_eq!(clean_name("Legend of Zelda, The - A Link to the Past (USA) [!]"), ("The Legend of Zelda - A Link to the Past".into(), Some("USA".into())));
        assert_eq!(clean_name("Pokemon - Emerald Version (USA, Europe) (Rev 1)"), ("Pokemon - Emerald Version".into(), Some("USA, Europe".into())));
        assert_eq!(clean_name("Super_Metroid"), ("Super Metroid".into(), None));
    }

    #[test]
    fn multi_disc_sets_become_one_game_started_from_the_m3u() {
        let found = games_in(
            System::Ps1,
            &files(&["Final Fantasy VII (USA) (Disc 1).cue", "Final Fantasy VII (USA) (Disc 1).bin", "Final Fantasy VII (USA) (Disc 2).cue", "Final Fantasy VII (USA) (Disc 3).cue", "Final Fantasy VII (USA).m3u", "readme.txt"]),
        );
        assert_eq!(found.len(), 1);
        let g = &found[0];
        assert_eq!((g.name.as_str(), g.file.as_str(), g.discs), ("Final Fantasy VII", "Final Fantasy VII (USA).m3u", 3));
        assert_eq!(g.appid, "emu:ps1:final-fantasy-vii-usa");
        let no_m3u = games_in(System::Ps1, &files(&["sub/Xenogears (USA) (Disc 2).cue", "sub/Xenogears (USA) (Disc 1).cue"]));
        assert_eq!(no_m3u[0].file, "sub/Xenogears (USA) (Disc 1).cue", "no playlist: the first disc");
    }

    #[test]
    fn only_the_systems_file_types_count_and_regions_stay_apart() {
        let found = games_in(System::Snes, &files(&["Chrono Trigger (USA).sfc", "Chrono Trigger (Japan).sfc", "Chrono Trigger (USA).srm", "cover.png"]));
        let ids: Vec<&str> = found.iter().map(|g| g.appid.as_str()).collect();
        assert_eq!(ids, ["emu:snes:chrono-trigger-japan", "emu:snes:chrono-trigger-usa"]);
        assert_eq!(system_of("emu:snes:chrono-trigger-usa"), Some(System::Snes));
        assert_eq!(system_of("local:x"), None);
    }

    #[test]
    fn revisions_of_one_title_in_one_region_are_one_game_starting_from_the_highest() {
        let found = games_in(System::Snes, &files(&["Chrono Trigger (USA).sfc", "Chrono Trigger (USA) (Rev 1).sfc", "Chrono Trigger (USA) (Rev 2).sfc", "Chrono Trigger (Europe).sfc"]));
        assert_eq!(found.len(), 2, "USA and Europe stay two games");
        let usa = found.iter().find(|g| g.appid == "emu:snes:chrono-trigger-usa").unwrap();
        assert_eq!(usa.file, "Chrono Trigger (USA) (Rev 2).sfc");
        assert_eq!(usa.others, ["Chrono Trigger (USA) (Rev 1).sfc", "Chrono Trigger (USA).sfc"]);
        let again = games_in(System::Snes, &files(&["Chrono Trigger (USA) (Rev 2).sfc", "Chrono Trigger (USA) (Rev 1).sfc", "Chrono Trigger (USA).sfc"]));
        assert_eq!(again[0].file, usa.file, "the same whatever the order");
        let v = games_in(System::Snes, &files(&["Game (USA) (v1.1).sfc", "Game (USA) (v1.0).sfc", "Game (USA) (Rev A).sfc"]));
        assert_eq!((v.len(), v[0].file.as_str()), (1, "Game (USA) (v1.1).sfc"));
        let tie = games_in(System::Snes, &files(&["b/Game (USA).sfc", "a/Game (USA).sfc"]));
        assert_eq!((tie.len(), tie[0].file.as_str()), (1, "a/Game (USA).sfc"), "alphabetical when nothing tells them apart");
    }

    #[test]
    fn a_demo_beta_or_hack_is_its_own_game_and_never_the_file_the_real_game_starts() {
        for tag in ["Demo", "Beta", "Beta 3", "Proto", "Prototype", "Sample", "Hack", "Unl", "Pirate", "Kiosk", "Promo", "Alt"] {
            let tagged = format!("a/Game (USA) ({tag}).sfc");
            for list in [files(&["Game (USA).sfc", &tagged]), files(&[&tagged, "b/Game (USA).sfc"]), files(&[&tagged, "Game (USA).sfc", &format!("Game (USA) ({tag}) (Rev 1).sfc")])] {
                let found = games_in(System::Snes, &list);
                assert_eq!(found.len(), 2, "{tag}: {found:?}");
                let real = found.iter().find(|g| g.name == "Game").unwrap();
                assert!(!real.file.contains(&format!("({tag}")) && real.others.is_empty(), "{tag}: {real:?}");
                let variant = found.iter().find(|g| g.name == format!("Game ({tag})")).unwrap();
                assert_ne!(variant.appid, real.appid);
                assert!(variant.file.contains(&format!("({tag}")));
            }
        }
        let plain = games_in(System::Snes, &files(&["Game (USA).sfc"]));
        assert_eq!(plain[0].appid, "emu:snes:game-usa", "an untagged game keeps its id");
    }

    #[test]
    fn presets_are_argument_lists_never_shell_lines() {
        assert_eq!(arguments(Emulator::RetroArch, Some("/c/snes9x_libretro.so"), "/g/Chrono Trigger (USA).sfc").unwrap(), ["-L", "/c/snes9x_libretro.so", "/g/Chrono Trigger (USA).sfc"]);
        assert_eq!(arguments(Emulator::RetroArch, None, "/g/x.sfc"), None, "RetroArch needs a core");
        assert_eq!(arguments(Emulator::DuckStation, None, "/g/ff7.m3u").unwrap(), ["-batch", "--", "/g/ff7.m3u"]);
        assert_eq!(arguments(Emulator::Dolphin, None, "/g/x.rvz").unwrap(), ["-b", "-e", "/g/x.rvz"]);
        assert_eq!(arguments(Emulator::MelonDs, None, "/g/x.nds").unwrap(), ["/g/x.nds"]);
    }

    #[test]
    fn the_best_core_is_picked_from_what_is_installed() {
        let cores = files(&["/c/bsnes_libretro.so", "/c/snes9x_libretro.so", "/c/mgba_libretro.so"]);
        assert_eq!(pick_core(System::Snes, &cores).map(String::as_str), Some("/c/snes9x_libretro.so"));
        assert_eq!(pick_core(System::Gba, &cores).map(String::as_str), Some("/c/mgba_libretro.so"));
        assert_eq!(pick_core(System::Ps2, &cores), None);
        assert_eq!(starts_in(Lang::English, Some(Emulator::RetroArch), Some("snes9x")), "Starts in RetroArch (snes9x).");
    }

    #[test]
    fn the_view_says_which_emulator_starts_each_system_in_use() {
        let folders = [FolderIn { path: "/g/snes".into(), system: System::Snes, games: 42 }, FolderIn { path: "/g/ps1".into(), system: System::Ps1, games: 1 }];
        let systems = [
            SystemIn { system: System::Snes, found: vec![Emulator::RetroArch], chosen: None, core: Some("/c/snes9x_libretro.so".into()) },
            SystemIn { system: System::Ps1, found: vec![Emulator::DuckStation, Emulator::RetroArch], chosen: Some(Emulator::RetroArch), core: None },
            SystemIn { system: System::Gba, found: vec![Emulator::Mgba], chosen: None, core: None },
        ];
        let v = view(Lang::English, &folders, &systems);
        assert_eq!(v.folders[0].sub, "SNES · 42 games");
        assert_eq!(v.used.len(), 2, "only systems with a folder");
        assert_eq!(v.used[0].line, "Starts in RetroArch (snes9x).");
        assert!(v.used[1].line.contains("no core"), "{}", v.used[1].line);
        assert_eq!(v.used[1].chosen.as_deref(), Some("retroarch"));
        let none = SystemIn { system: System::Ps2, found: vec![], chosen: Some(Emulator::Pcsx2), core: None };
        assert_eq!(none.used(), None, "a chosen emulator that's gone isn't used");
        assert!(system_line(Lang::English, &none).contains("No emulator"));
        assert_eq!(scan_toast(Lang::English, 1, 2), "1 emulated game found in 2 folders.");
    }

    #[test]
    fn names_that_were_already_unique_keep_their_slug_and_the_rest_get_a_hash_of_the_whole_name() {
        assert_eq!(slug("Chrono Trigger USA"), "chrono-trigger-usa");
        assert_eq!(slug("Pokemon - Emerald Version"), "pokemon-emerald-version");
        let (a, b) = (slug("ゲーム A Japan"), slug("ゲーム B Japan"));
        assert_ne!(a, b);
        assert!(a.starts_with("a-japan-") && slug("ゲーム A Japan") == a, "stable");
        let long_a = format!("{} one", "very long title ".repeat(6));
        let long_b = format!("{} two", "very long title ".repeat(6));
        let (la, lb) = (slug(&long_a), slug(&long_b));
        assert_ne!(la, lb, "differing only after 60 characters");
        assert!(la.chars().count() <= SLUG_MAX + 9);
        assert_ne!(slug("C++"), slug("C#"));
        assert_ne!(slug("!!!"), slug("???"));
        assert_eq!(slug("Cafe\u{301} Game"), slug("Caf\u{e9} Game"), "NFC and NFD spellings are one name");
        assert_eq!(slug_capped("Half-Life 2", usize::MAX), "half-life-2");
    }

    #[test]
    fn two_japanese_roms_are_two_games() {
        let found = games_in(System::Snes, &files(&["ゲーム A (Japan).sfc", "ゲーム B (Japan).sfc"]));
        assert_eq!(found.len(), 2);
        assert_ne!(found[0].appid, found[1].appid);
        let again = games_in(System::Snes, &files(&["ゲーム B (Japan).sfc", "ゲーム A (Japan).sfc"]));
        let ids = |g: &[EmuGame]| g.iter().map(|x| (x.name.clone(), x.appid.clone())).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(ids(&found), ids(&again), "idempotent");
    }

    #[test]
    fn thumbnails_follow_libretros_naming() {
        assert_eq!(thumbnail_urls(System::Snes, "Chrono Trigger (USA)"), ["https://thumbnails.libretro.com/Nintendo%20-%20Super%20Nintendo%20Entertainment%20System/Named_Boxarts/Chrono%20Trigger%20%28USA%29.png"]);
        let gc = thumbnail_urls(System::Gc, "Metroid Prime: Echoes (USA)");
        assert_eq!(gc.len(), 2);
        assert!(gc[0].ends_with("/Named_Boxarts/Metroid%20Prime_%20Echoes%20%28USA%29.png"));
        assert!(gc.iter().all(|u| crate::art_hosts::is_allowed_art_url(u)), "on the art allow-list");
    }

    fn disc(id: &[u8; 6], wii: bool) -> Vec<u8> {
        let mut d = vec![0u8; 0x20];
        d[..6].copy_from_slice(id);
        if wii {
            d[0x18..0x1C].copy_from_slice(&[0x5D, 0x1C, 0x9E, 0xA3]);
        } else {
            d[0x1C..0x20].copy_from_slice(&[0xC2, 0x33, 0x9F, 0x3D]);
        }
        d
    }

    #[test]
    fn dolphin_reads_the_game_id_from_plain_and_rvz_images_only() {
        assert_eq!(dolphin_game_id(&disc(b"GALE01", false)).as_deref(), Some("GALE01"));
        assert_eq!(dolphin_game_id(&disc(b"RSPE01", true)).as_deref(), Some("RSPE01"));
        let mut rvz = b"RVZ\x01".to_vec();
        rvz.resize(0x58, 0);
        rvz.extend(disc(b"GM4P01", false));
        assert_eq!(rvz.len() as u64, DOLPHIN_HEAD);
        assert_eq!(dolphin_game_id(&rvz).as_deref(), Some("GM4P01"));
        assert_eq!(dolphin_game_id(&[0x43; 0x78]), None, "no disc magic: a .gcz, .ciso or .wbfs");
        assert_eq!(dolphin_game_id(&rvz[..0x60]), None, "cut short");
        let ini = "[General]\nGALE01 = 9\n[TimePlayed]\nGALE01 = 5400000\nRSPE01 = 0\nGM4P01 = soon\n";
        assert_eq!(dolphin_minutes(ini), HashMap::from([("GALE01".to_string(), 90.0)]));
    }

    fn iso_record(name: &str, lba: u32, size: u32, dir: bool) -> Vec<u8> {
        let mut r = vec![0u8; 33];
        r[2..6].copy_from_slice(&lba.to_le_bytes());
        r[10..14].copy_from_slice(&size.to_le_bytes());
        r[25] = if dir { 2 } else { 0 };
        r[32] = name.len() as u8;
        r.extend(name.as_bytes());
        if r.len() % 2 == 1 {
            r.push(0);
        }
        r[0] = r.len() as u8;
        r
    }

    #[test]
    fn pcsx2_time_is_found_through_the_serial_in_the_discs_system_cnf() {
        let mut pvd = vec![0u8; 2048];
        pvd[0] = 1;
        pvd[1..6].copy_from_slice(b"CD001");
        pvd[156..156 + 34].copy_from_slice(&iso_record("\0", 20, 2048, true)[..34]);
        assert_eq!(iso_root(&pvd), Some(IsoExtent { at: 20 * 2048, len: 2048 }));
        assert_eq!(iso_root(&pvd[1..]), None, "no CD001: not an ISO 9660 image");

        let mut dir = [iso_record("\0", 20, 2048, true), iso_record("SYSTEM.CNF", 99, 1, true)].concat();
        dir.resize(2048, 0);
        dir.extend(iso_record("system.cnf;1", 300, 60, false));
        assert_eq!(iso_find(&dir, "SYSTEM.CNF"), Some(IsoExtent { at: 300 * 2048, len: 60 }), "a folder of the same name is passed over; the record after the sector padding is read");
        assert_eq!(iso_find(&dir[..2048], "SYSTEM.CNF"), None);

        let cnf = "BOOT2 = cdrom0:\\SLUS_209.46;1\r\nVER = 1.00\r\nVMODE = NTSC\r\n";
        assert_eq!(ps2_serial(cnf).as_deref(), Some("SLUS-20946"));
        assert_eq!(ps2_serial("BOOT2 = cdrom0:\\SCES_524.60;1\nBOOT2 = cdrom0:slps_250.50;1\n").as_deref(), Some("SLPS-25050"), "the last line wins; no backslash cuts at the colon");
        assert_eq!(ps2_serial("BOOT2 = cdrom0:\\GAME.ELF;1\n"), None, "not shaped like a serial");
        assert_eq!(ps2_serial("boot2 = cdrom0:\\SLUS_209.46;1\n"), None, "the key is case-sensitive in PCSX2");

        let line = |serial: &str, total: &str| format!("{serial:<32} {total:<20} {:<20}\n", "1765500000");
        let dat = [line("SLUS-20946", "5400"), line("SLUS-20946", "60"), line("SCES-52460", "0"), "short line\n".into(), line("", "60")].concat();
        assert_eq!(pcsx2_minutes(&dat), HashMap::from([("SLUS-20946".to_string(), 90.0)]), "the first line of a serial wins; zero, empty and short lines are skipped");

        let crlf = format!("{:<32} {:<20} {:<20}\r\n", "SLUS-00594", "7200", "1765500000");
        assert_eq!(pcsx2_minutes(&crlf), HashMap::from([("SLUS-00594".to_string(), 120.0)]), "Windows CRLF playtime.dat is read");
        assert_eq!(ps2_serial("BOOT = cdrom:\\SLUS_005.94;1\r\nTCB = 4\r\n").as_deref(), Some("SLUS-00594"));
        assert_eq!(ps2_serial("BOOT=cdrom:SCES_000.01;1\n").as_deref(), Some("SCES-00001"));

        let cue = "\u{feff}REM COMMENT\r\nCATALOG 0000000000000\r\nFILE \"Metal Gear Solid (USA) (Disc 1).bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n";
        assert_eq!(cue_first_file(cue), Some("Metal Gear Solid (USA) (Disc 1).bin"));
        assert_eq!(cue_first_file("file track01.bin BINARY\n"), Some("track01.bin"));
        assert_eq!(cue_first_file("REM empty\n"), None);
        assert_eq!(m3u_first_disc("# multi-disc\n\nDisc 1.cue\nDisc 2.cue\n"), Some("Disc 1.cue"));
        assert_eq!(iso_sector_at(ISO_LAYOUTS[1], ISO_PVD_LBA), Some(16 * 2352 + 24));
    }

    fn param_sfo(entries: &[(&str, u16, &str)]) -> Vec<u8> {
        let keys_at = 20 + entries.len() * 16;
        let keys_len: usize = entries.iter().map(|(k, _, _)| k.len() + 1).sum();
        let data_at = keys_at + keys_len;
        let mut out = [b"\0PSF".as_slice(), &[1, 1, 0, 0]].concat();
        for v in [keys_at, data_at, entries.len()] {
            out.extend((v as u32).to_le_bytes());
        }
        let (mut key_off, mut data_off) = (0u16, 0u32);
        for (k, fmt, v) in entries {
            out.extend(key_off.to_le_bytes());
            out.extend(fmt.to_le_bytes());
            out.extend((v.len() as u32 + 1).to_le_bytes());
            out.extend(16u32.to_le_bytes());
            out.extend(data_off.to_le_bytes());
            key_off += k.len() as u16 + 1;
            data_off += 16;
        }
        for (k, _, _) in entries {
            out.extend(k.as_bytes());
            out.push(0);
        }
        for (_, _, v) in entries {
            let mut field = v.as_bytes().to_vec();
            field.resize(16, 0);
            out.extend(field);
        }
        out
    }

    #[test]
    fn ppsspp_and_rpcs3_time_is_found_through_the_id_in_the_discs_param_sfo() {
        let sfo = param_sfo(&[("CATEGORY", 0x0204, "UG"), ("DISC_ID", 0x0204, "ULUS10336"), ("PARENTAL_LEVEL", 0x0404, "5")]);
        assert_eq!(sfo_text(&sfo, "DISC_ID").as_deref(), Some("ULUS10336"));
        assert_eq!(sfo_text(&sfo, "PARENTAL_LEVEL"), None, "an integer entry is not text");
        assert_eq!(sfo_text(&sfo, "TITLE_ID"), None);
        assert_eq!(sfo_text(&sfo[..sfo.len() - 40], "DISC_ID"), None, "a value cut short is not read");
        assert_eq!(sfo_text(&sfo[1..], "DISC_ID"), None, "no magic");

        let mut dir = [iso_record("\0", 20, 2048, true), iso_record("PSP_GAME", 30, 2048, true), iso_record("PSP_GAME", 31, 5, false)].concat();
        dir.resize(2048, 0);
        assert_eq!(iso_find_folder(&dir, "psp_game"), Some(IsoExtent { at: 30 * 2048, len: 2048 }), "the folder, not the file of the same name");
        assert_eq!(iso_find(&dir, "PSP_GAME"), Some(IsoExtent { at: 31 * 2048, len: 5 }));

        let ini = "[General]\nULUS10336 = 9,1\n[PlayTime]\nULUS10336 = 5400,1765500000\nULES00151 = 0,1765500000\nNPJH50000 = 60\nULJM05000 = soon,1\n";
        assert_eq!(ppsspp_minutes(ini), HashMap::from([("ULUS10336".to_string(), 90.0)]), "other sections, zero, a missing last-played and garbage are skipped");
        let dat = "[General]\nBLUS30443 = 9\n[Playtime]\nBLUS30443=5400000\nBLES00000 = 0\nBLJM60000 = soon\n[last_played]\nBLES00001 = 60000\n";
        assert_eq!(rpcs3_minutes(dat), HashMap::from([("BLUS30443".to_string(), 90.0)]), "milliseconds; zero, garbage and other sections are skipped");
    }

    #[test]
    fn retroarch_logs_are_named_by_the_file_and_hold_hours_minutes_seconds() {
        assert_eq!(retroarch_log_stem("/roms/snes/Super Mario Bros. 3 (USA).sfc"), "Super Mario Bros. 3 (USA)");
        assert_eq!(retroarch_log_stem(r"D:\roms\Chrono Trigger.zip"), "Chrono Trigger");
        let log = r#"{"version": "1.0", "runtime": "12:34:30", "last_played": "2026-01-02 03:04:05", "play_count": "3"}"#;
        assert_eq!(retroarch_minutes(log), Some(12.0 * 60.0 + 34.5));
        assert_eq!(retroarch_minutes(r#"{"runtime": "1:75:00"}"#), None);
        assert_eq!(retroarch_minutes(r#"{"runtime": "1:00"}"#), None);
        assert_eq!(retroarch_minutes("runtime 1:00:00"), None);
        let keys = unique_keys([("Tetris".into(), "emu:gba:a".into()), ("Tetris".into(), "emu:nds:b".into()), ("Zelda".into(), "emu:snes:z".into()), ("Zelda".into(), "emu:snes:z".into())]);
        assert_eq!(keys, HashMap::from([("Zelda".to_string(), "emu:snes:z".to_string())]), "a name two games share counts for neither");
    }

    #[test]
    fn retroarch_playlists_extract_folders_from_json_and_legacy_formats() {
        let json = r#"{
            "version": "1.5",
            "default_core_path": "C:\\RetroArch\\cores\\snes9x_libretro.dll",
            "items": [
                {"path": "/home/deck/ROMs/snes/Chrono Trigger.sfc", "db_name": "Nintendo - Super Nintendo Entertainment System.lpl", "core_path": "DETECT"},
                {"path": "/home/deck/ROMs/snes/EarthBound.zip#EarthBound.sfc", "db_name": "Nintendo - Super Nintendo Entertainment System.lpl", "core_path": "DETECT"},
                {"path": "D:\\ROMs\\PS1\\FF7.chd", "db_name": "Sony - PlayStation.lpl", "core_path": "DETECT"},
                {"path": "/home/deck/ROMs/unknown/Other.bin", "db_name": "Atari - 2600.lpl", "core_path": "DETECT"}
            ]
        }"#;
        assert_eq!(
            retroarch_playlist_folders("Custom", json),
            vec![
                ("/home/deck/ROMs/snes".to_string(), System::Snes),
                (r"D:\ROMs\PS1".to_string(), System::Ps1),
            ]
        );
        let legacy = "/home/deck/ROMs/gba/Metroid.zip#Metroid.gba\nMetroid\n/usr/lib/libretro/mgba_libretro.so\nmGBA\nDETECT\nCustom.lpl\n";
        assert_eq!(retroarch_playlist_folders("Custom", legacy), vec![("/home/deck/ROMs/gba".to_string(), System::Gba)]);
        assert_eq!(retroarch_playlist_folders("Nintendo - GameCube", "{\"items\": [{\"path\": \"/roms/gc/Melee.rvz\"}]}"), vec![("/roms/gc".to_string(), System::Gc)]);
    }

    #[test]
    fn emudeck_settings_and_system_subfolders_are_parsed() {
        assert_eq!(emudeck_roms_path("export romsPath=\"$HOME/Emulation/roms\"\n", Some("/home/deck")), Some("/home/deck/Emulation/roms".into()));
        assert_eq!(emudeck_roms_path("romsPath='/run/media/mmcblk0p1/Emulation/roms'\n", Some("/home/deck")), Some("/run/media/mmcblk0p1/Emulation/roms".into()));
        assert_eq!(emudeck_roms_path("$romsPath = \"%USERPROFILE%\\Emulation\\roms\"\n", Some(r"C:\Users\mira")), Some(r"C:\Users\mira\Emulation\roms".into()));
        assert_eq!(emudeck_roms_path("# romsPath=\"/ignored\"\n", Some("/home/deck")), None);
        assert_eq!(system_from_folder_name("snes"), Some(System::Snes));
        assert_eq!(system_from_folder_name("psx"), Some(System::Ps1));
        assert_eq!(system_from_folder_name("gamecube"), Some(System::Gc));
        assert_eq!(system_from_folder_name("wii"), Some(System::Gc));
        assert_eq!(system_from_folder_name("atari2600"), None);
    }

    #[test]
    fn es_de_settings_xml_extracts_rom_directory() {
        let xml = r#"<?xml version="1.0"?>
<!-- <string name="ROMDirectory" value="/commented/out" /> -->
<bool name="CheckBios" value="true" />
<string name="ROMDirectory" value="~/My &amp; Retro/ROMs" />
"#;
        assert_eq!(es_de_rom_directory(xml, Some("/home/deck")), Some("/home/deck/My & Retro/ROMs".into()));
        let win = r#"<string value='%USERPROFILE%\ROMs' name='ROMDirectory' />"#;
        assert_eq!(es_de_rom_directory(win, Some(r"C:\Users\mira")), Some(r"C:\Users\mira\ROMs".into()));
        assert_eq!(es_de_rom_directory("<string name=\"Other\" value=\"/x\" />", Some("/home/deck")), None);
        assert_eq!(es_de_rom_directory(r#"<string name="ROMDirectory" value="/roms/A &amp;quot; B" />"#, None), Some(r#"/roms/A &quot; B"#.into()));
        assert_eq!(expand_home_path("~/ROMs", None), None);
        assert_eq!(emudeck_roms_path("romsPath=\"$HOME/Emulation/roms\" # default\n", Some("/home/deck")), Some("/home/deck/Emulation/roms".into()));
    }

    #[test]
    fn retroarch_playlists_preserve_hash_folders_and_skip_unknown_system_playlists() {
        let json = r#"{
            "default_core_path": "/usr/lib/libretro/mgba_libretro.so",
            "items": [
                {"path": "/home/mira/Games #1/SNES/Chrono.sfc", "db_name": "Nintendo - Super Nintendo Entertainment System.lpl", "core_path": "DETECT"},
                {"path": "/home/mira/Games #1/GBA/Minish.zip#Minish.gba", "db_name": "Nintendo - Game Boy Advance.lpl", "core_path": "DETECT"}
            ]
        }"#;
        assert_eq!(
            retroarch_playlist_folders("Favorites", json),
            vec![
                ("/home/mira/Games #1/SNES".to_string(), System::Snes),
                ("/home/mira/Games #1/GBA".to_string(), System::Gba),
            ]
        );
        let gb_json = r#"{"default_core_path": "/usr/lib/libretro/mgba_libretro.so", "items": [{"path": "/roms/gb/Tetris.gb"}]}"#;
        assert!(retroarch_playlist_folders("Nintendo - Game Boy", gb_json).is_empty());
        assert_eq!(m3u_discs("\u{feff}  Disc 1.cue\n# comment\nDisc 2.cue\n"), vec!["Disc 1.cue", "Disc 2.cue"]);
    }
}



