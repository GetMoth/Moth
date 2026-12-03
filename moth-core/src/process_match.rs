use std::collections::{HashMap, HashSet};

pub struct ProcessList {
    entries: Vec<Entry>,
}

struct Entry {
    pid: i32,
    raw: String,
    low: String,
    norm: String,
}

impl ProcessList {
    pub fn new(cmdlines: &HashMap<i32, String>) -> Self {
        Self::from_pairs(cmdlines.iter().map(|(pid, cmd)| (*pid, cmd.clone())))
    }

    pub fn from_pairs(pairs: impl IntoIterator<Item = (i32, String)>) -> Self {
        let mut entries: Vec<Entry> = pairs
            .into_iter()
            .map(|(pid, raw)| {
                let low = raw.to_lowercase();
                let norm = raw.replace('\\', "/").to_lowercase();
                Entry { pid, raw, low, norm }
            })
            .collect();
        entries.sort_by_key(|e| e.pid);
        ProcessList { entries }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (i32, &str)> {
        self.entries.iter().map(|e| (e.pid, e.raw.as_str()))
    }
}

pub fn exe_basename(path: &str) -> Option<String> {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).map(str::to_lowercase)
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '_' | '-')
}

pub fn names_program(cmdline_low: &str, name_low: &str) -> bool {
    !name_low.is_empty()
        && cmdline_low.match_indices(name_low).any(|(i, _)| {
            let before = cmdline_low[..i].chars().next_back();
            let after = cmdline_low[i + name_low.len()..].chars().next();
            !before.is_some_and(is_name_char) && !after.is_some_and(is_name_char)
        })
}

struct NameIndex {
    appids: HashMap<String, Vec<String>>,
    by_first: HashMap<char, Vec<String>>,
}

impl NameIndex {
    fn new(exe_paths: &HashMap<String, String>) -> Self {
        let mut appids: HashMap<String, Vec<String>> = HashMap::new();
        for (appid, path) in exe_paths {
            if let Some(name) = exe_basename(path) {
                appids.entry(name).or_default().push(appid.clone());
            }
        }
        let mut by_first: HashMap<char, Vec<String>> = HashMap::new();
        for ids in appids.values_mut() {
            ids.sort();
        }
        for name in appids.keys() {
            if let Some(first) = name.chars().next() {
                by_first.entry(first).or_default().push(name.clone());
            }
        }
        NameIndex { appids, by_first }
    }

    fn names_in<'a>(&'a self, low: &str) -> Vec<&'a str> {
        let mut found: Vec<&str> = Vec::new();
        let mut before: Option<char> = None;
        for (i, c) in low.char_indices() {
            if !before.is_some_and(is_name_char) {
                if let Some(bucket) = self.by_first.get(&c) {
                    for name in bucket {
                        if low[i..].starts_with(name.as_str()) && !found.contains(&name.as_str()) && names_program(low, name) {
                            found.push(name);
                        }
                    }
                }
            }
            before = Some(c);
        }
        found
    }
}

pub fn match_running(exe_paths: &HashMap<String, String>, processes: &ProcessList) -> HashSet<String> {
    let index = NameIndex::new(exe_paths);
    let mut running = HashSet::new();
    for entry in &processes.entries {
        for name in index.names_in(&entry.low) {
            running.extend(index.appids[name].iter().cloned());
        }
        if running.len() == exe_paths.len() {
            break;
        }
    }
    running
}

pub fn match_by_directory(game_dirs: &HashMap<String, String>, processes: &ProcessList) -> HashSet<String> {
    directory_owners(game_dirs, processes).into_values().collect()
}

fn directory_owners(game_dirs: &HashMap<String, String>, processes: &ProcessList) -> HashMap<i32, String> {
    let mut winners: HashMap<i32, (usize, String)> = HashMap::new();
    for (appid, dir) in game_dirs {
        let norm = dir.replace('\\', "/").to_lowercase().trim_end_matches('/').to_string();
        if norm.is_empty() {
            continue;
        }
        let tail = dir_tail(&norm);
        for entry in &processes.entries {
            let matched = path_contains_dir(&entry.norm, &norm) || tail.as_deref().is_some_and(|t| path_contains_tail(&entry.norm, t));
            if !matched {
                continue;
            }
            winners
                .entry(entry.pid)
                .and_modify(|(best_len, best_appid)| {
                    if norm.len() > *best_len || (norm.len() == *best_len && *appid < *best_appid) {
                        *best_len = norm.len();
                        *best_appid = appid.clone();
                    }
                })
                .or_insert_with(|| (norm.len(), appid.clone()));
        }
    }
    winners.into_iter().map(|(pid, (_, appid))| (pid, appid)).collect()
}

fn path_contains_dir(cmdline: &str, dir: &str) -> bool {
    cmdline.match_indices(dir).any(|(i, _)| {
        let rest = &cmdline[i + dir.len()..];
        rest.is_empty() || rest.starts_with('/')
    })
}

fn dir_tail(norm_dir: &str) -> Option<String> {
    let parts: Vec<&str> = norm_dir.split('/').filter(|p| !p.is_empty()).collect();
    (parts.len() >= 2).then(|| parts[parts.len() - 2..].join("/"))
}

fn path_contains_tail(cmdline: &str, tail: &str) -> bool {
    cmdline.match_indices(tail).any(|(i, _)| {
        let left_ok = i == 0 || cmdline.as_bytes()[i - 1] == b'/';
        let rest = &cmdline[i + tail.len()..];
        left_ok && (rest.is_empty() || rest.starts_with('/'))
    })
}

pub fn resolve_running_matches(exe_paths: &HashMap<String, String>, game_dirs: &HashMap<String, String>, processes: &ProcessList) -> HashMap<String, String> {
    match_running(exe_paths, processes)
        .into_iter()
        .chain(match_by_directory(game_dirs, processes))
        .map(|appid| {
            let path_basename = exe_paths.get(&appid).or_else(|| game_dirs.get(&appid));
            let cmdline = path_basename
                .and_then(|needle| {
                    let low_needle = exe_basename(needle).unwrap_or_else(|| needle.to_lowercase());
                    processes.entries.iter().find(|e| names_program(&e.low, &low_needle)).map(|e| e.raw.clone())
                })
                .unwrap_or_default();
            (appid, cmdline)
        })
        .collect()
}

pub fn pid_appid_map(exe_paths: &HashMap<String, String>, game_dirs: &HashMap<String, String>, processes: &ProcessList) -> HashMap<i32, String> {
    let index = NameIndex::new(exe_paths);
    let mut mapping = directory_owners(game_dirs, processes);
    for entry in &processes.entries {
        let owner = index.names_in(&entry.low).into_iter().filter_map(|name| index.appids[name].first()).min();
        if let Some(appid) = owner {
            mapping.insert(entry.pid, appid.clone());
        }
    }
    mapping
}

pub fn with_launched_pids(mut detected: HashMap<i32, String>, launched: HashMap<i32, String>) -> HashMap<i32, String> {
    for (pid, appid) in launched {
        detected.entry(pid).or_insert(appid);
    }
    detected
}

pub fn owning_appid<'a>(pid: i32, pid_parent: &HashMap<i32, i32>, pid_appid: &'a HashMap<i32, String>) -> Option<&'a str> {
    let mut cur = pid;
    for _ in 0..25 {
        if let Some(appid) = pid_appid.get(&cur) {
            return Some(appid.as_str());
        }
        let &parent = pid_parent.get(&cur)?;
        if parent == 1 || parent == cur {
            return None;
        }
        cur = parent;
    }
    None
}

pub fn game_cpu_scores(running: &[String], pid_cpu: &HashMap<i32, f32>, pid_parent: &HashMap<i32, i32>, pid_appid: &HashMap<i32, String>) -> Vec<(String, f32)> {
    let mut totals: HashMap<&str, f32> = running.iter().map(|a| (a.as_str(), 0.0)).collect();
    for (&pid, &cpu) in pid_cpu {
        let Some(total) = owning_appid(pid, pid_parent, pid_appid).and_then(|appid| totals.get_mut(appid)) else { continue };
        *total += cpu;
    }
    let mut scores: Vec<(String, f32)> = totals.into_iter().map(|(a, c)| (a.to_string(), c)).collect();
    scores.sort_by(|a, b| a.0.cmp(&b.0));
    scores
}

pub(crate) fn ci_prefix_len(hay: &str, needle_low: &[char]) -> Option<usize> {
    let mut matched = 0;
    for (offset, c) in hay.char_indices() {
        if matched == needle_low.len() {
            return Some(offset);
        }
        for low in c.to_lowercase() {
            if needle_low.get(matched) != Some(&low) {
                return None;
            }
            matched += 1;
        }
    }
    (matched == needle_low.len()).then_some(hay.len())
}

fn ci_find_end(hay: &str, needle: &str) -> Option<usize> {
    let needle_low: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    hay.char_indices().find_map(|(i, _)| ci_prefix_len(&hay[i..], &needle_low).map(|len| i + len))
}

pub fn game_root_key(cmdline: &str, game_roots: &[String]) -> Option<String> {
    let slashed = cmdline.replace('\\', "/");
    game_roots.iter().find_map(|root| {
        let root = root.replace('\\', "/");
        let trimmed = root.trim_end_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        let norm = format!("{trimmed}/");
        let end = ci_find_end(&slashed, &norm)?;
        let rest = &cmdline[end..];
        let stop = rest.find(['/', '\\']);
        let segment = &rest[..stop.unwrap_or(rest.len())];
        let first = match stop {
            Some(_) => cut_at_flag(segment).trim(),
            None => segment.split(' ').next().unwrap_or(""),
        };
        (!first.is_empty()).then(|| format!("{norm}{first}"))
    })
}

fn cut_at_flag(segment: &str) -> &str {
    let end = segment.match_indices(" -").map(|(i, _)| i).find(|&i| segment[i + 2..].chars().next().is_some_and(|c| !c.is_whitespace()));
    &segment[..end.unwrap_or(segment.len())]
}

fn contains_dir_at_boundary(low_cmdline: &str, dir: &str) -> bool {
    low_cmdline.match_indices(dir).any(|(i, _)| {
        let rest = &low_cmdline[i + dir.len()..];
        rest.is_empty() || rest.starts_with(['/', '\\'])
    })
}

pub fn inside_any_dir(cmdline: &str, dirs: &[String]) -> bool {
    let norm = cmdline.replace('\\', "/").to_lowercase();
    dirs.iter().map(|d| d.replace('\\', "/").to_lowercase()).filter(|d| !d.trim().is_empty()).any(|d| contains_dir_at_boundary(&norm, d.trim_end_matches('/')))
}

pub fn known_dirs(registered: &HashMap<String, String>, game_dirs: &HashMap<String, String>) -> HashSet<String> {
    registered.values().filter_map(|p| std::path::Path::new(p).parent().map(|d| d.to_string_lossy().to_string())).chain(game_dirs.values().cloned()).collect()
}

pub fn unrecognized_keys(processes: &ProcessList, known_dirs: &HashSet<String>, game_roots: &[String]) -> HashMap<String, String> {
    let known_low: Vec<String> = known_dirs.iter().filter(|d| !d.trim().is_empty()).map(|d| d.to_lowercase()).collect();
    let mut keys = HashMap::new();
    for entry in &processes.entries {
        if known_low.iter().any(|d| contains_dir_at_boundary(&entry.low, d)) {
            continue;
        }
        if let Some(key) = game_root_key(&entry.raw, game_roots) {
            keys.insert(key, entry.raw.clone());
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dirs_are_each_programs_folder_and_each_game_folder() {
        let registered: HashMap<String, String> = [("1".to_string(), "/games/Hades/Hades.exe".to_string()), ("2".to_string(), "bare.exe".to_string()), ("3".to_string(), "/".to_string())].into();
        let game_dirs: HashMap<String, String> = [("local:x".to_string(), "/games/X".to_string()), ("local:y".to_string(), "/games/Hades".to_string())].into();
        let mut dirs: Vec<String> = known_dirs(&registered, &game_dirs).into_iter().collect();
        dirs.sort();
        assert_eq!(dirs, ["", "/games/Hades", "/games/X"], "a bare name's folder is empty and the root has none");
        assert!(known_dirs(&HashMap::new(), &HashMap::new()).is_empty());
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn pl(m: &HashMap<i32, String>) -> ProcessList {
        ProcessList::new(m)
    }

    #[test]
    fn cpu_scores_sum_a_games_child_processes() {
        let pid_appid: HashMap<i32, String> = [(10, "zzz".to_string()), (20, "witcher".to_string())].into();
        let pid_cpu: HashMap<i32, f32> = [(10, 5.0), (11, 30.0), (12, 20.0), (20, 1.0), (99, 80.0)].into();
        let pid_parent: HashMap<i32, i32> = [(11, 10), (12, 11), (20, 1), (99, 1)].into();
        let scores = game_cpu_scores(&ids(&["witcher", "zzz"]), &pid_cpu, &pid_parent, &pid_appid);
        assert_eq!(scores, vec![("witcher".to_string(), 1.0), ("zzz".to_string(), 55.0)]);
        assert_eq!(crate::live_busy::busiest_game(&scores).as_deref(), Some("zzz"));
    }

    #[test]
    fn cpu_scores_ignore_unrelated_and_cyclic_processes() {
        let pid_appid: HashMap<i32, String> = [(10, "a".to_string())].into();
        let pid_cpu: HashMap<i32, f32> = [(10, 2.0), (50, 90.0), (51, 90.0)].into();
        let pid_parent: HashMap<i32, i32> = [(50, 51), (51, 50)].into();
        let scores = game_cpu_scores(&ids(&["a", "b"]), &pid_cpu, &pid_parent, &pid_appid);
        assert_eq!(scores, vec![("a".to_string(), 2.0), ("b".to_string(), 0.0)]);
        assert_eq!(crate::live_busy::busiest_game(&scores), None);
    }

    #[test]
    fn a_game_that_is_not_running_gets_no_score() {
        let pid_appid: HashMap<i32, String> = [(10, "gone".to_string())].into();
        let scores = game_cpu_scores(&ids(&["a"]), &[(10, 50.0)].into(), &HashMap::new(), &pid_appid);
        assert_eq!(scores, vec![("a".to_string(), 0.0)]);
    }

    const ZZZ_EXE: &str = "/games/lutris/zenless-zone-zero-sleepy-launcher/Zenless Zone Zero/ZenlessZoneZero.exe";

    fn zzz_cmdlines() -> HashMap<i32, String> {
        HashMap::from([
            (1, "/nix/store/x-python3/bin/python3 /nix/store/y-lutris/share/lutris/bin/lutris-wrapper Zenless Zone Zero (Sleepy Launcher) 0 0 ./run.sh".to_string()),
            (2, "/nix/store/x-bubblewrap/bin/bwrap --dev-bind /dev /dev --chdir /games/lutris/zenless-zone-zero-sleepy-launcher --die-with-parent".to_string()),
            (3, "steam.exe ZenlessZoneZero.exe -window-mode exclusive".to_string()),
            (4, "/games/lutris/zenless-zone-zero-sleepy-launcher/runners/wine/bin/wineserver".to_string()),
            (5, "ZenlessZoneZero.exe -window-mode exclusive".to_string()),
        ])
    }

    #[test]
    fn a_native_epic_game_under_proton_matches_from_either_cmdline_shape_and_the_wrapper() {
        let exe_paths = HashMap::from([("epic:ds".to_string(), "/home/u/Games/DeathStranding/DeathStranding.exe".to_string())]);
        let game_dirs = HashMap::from([("epic:ds".to_string(), "/home/u/Games/DeathStranding".to_string()), ("epic:other".to_string(), "/home/u/Games/Other".to_string())]);
        let shapes = [
            r"Z:\home\u\Games\DeathStranding\DeathStranding.exe -eglv2 -epicapp=Boga",
            r"c:\windows\system32\steam.exe /home/u/Games/DeathStranding/DeathStranding.exe -eglv2 -epicapp=Boga",
            "/nix/store/x-proton/proton waitforexitandrun /home/u/Games/DeathStranding/DeathStranding.exe",
        ];
        for shape in shapes {
            let matches = resolve_running_matches(&exe_paths, &game_dirs, &pl(&HashMap::from([(1, shape.to_string())])));
            assert_eq!(matches.keys().collect::<Vec<_>>(), vec!["epic:ds"], "{shape}");
        }
        let all: HashMap<i32, String> = shapes.iter().enumerate().map(|(i, s)| (i as i32, s.to_string())).collect();
        assert_eq!(resolve_running_matches(&exe_paths, &game_dirs, &pl(&all)).len(), 1, "one game, however many processes");
    }

    #[test]
    fn zzz_under_wine_matches_by_bare_exe_name_against_a_registered_path() {
        let exe_paths = HashMap::from([("local:zenless-zone-zero".to_string(), ZZZ_EXE.to_string())]);
        let matches = resolve_running_matches(&exe_paths, &HashMap::new(), &pl(&zzz_cmdlines()));
        assert_eq!(matches.keys().collect::<Vec<_>>(), vec!["local:zenless-zone-zero"]);
        assert!(matches["local:zenless-zone-zero"].contains("ZenlessZoneZero.exe"));
    }

    #[test]
    fn zzz_matches_by_exe_when_the_wine_style_path_is_registered() {
        let exe_paths = HashMap::from([("local:zenless-zone-zero".to_string(), r"G:\ZenlessZoneZero.EXE".to_string())]);
        assert_eq!(match_running(&exe_paths, &pl(&zzz_cmdlines())), HashSet::from(["local:zenless-zone-zero".to_string()]));
    }

    #[test]
    fn the_launcher_and_bwrap_processes_alone_do_not_start_a_game_bound_to_the_exe() {
        let only_wrappers: HashMap<i32, String> = zzz_cmdlines().into_iter().filter(|(pid, _)| [1, 2, 4].contains(pid)).collect();
        let exe_paths = HashMap::from([("local:zenless-zone-zero".to_string(), ZZZ_EXE.to_string())]);
        assert!(match_running(&exe_paths, &pl(&only_wrappers)).is_empty());
    }

    #[test]
    fn a_dropped_run_sh_path_cannot_match_every_wrapper_but_a_directory_binding_still_finds_the_game() {
        let game_dirs = HashMap::from([("local:zenless-zone-zero".to_string(), "/games/lutris/zenless-zone-zero-sleepy-launcher".to_string())]);
        let matches = resolve_running_matches(&HashMap::new(), &game_dirs, &pl(&zzz_cmdlines()));
        assert_eq!(matches.keys().collect::<Vec<_>>(), vec!["local:zenless-zone-zero"]);
    }

    #[test]
    fn match_running_by_exe_basename() {
        let exe_paths = HashMap::from([
            ("100".to_string(), "/games/lutris/foo/Foo.exe".to_string()),
            ("200".to_string(), "ssr-stove-shield.exe".to_string()),
        ]);
        let cmdlines = HashMap::from([
            (1, "wine64-preloader /games/lutris/foo/Foo.exe -someflag".to_string()),
            (2, "/usr/bin/unrelated-process".to_string()),
        ]);
        let running = match_running(&exe_paths, &pl(&cmdlines));
        assert_eq!(running, HashSet::from(["100".to_string()]));
    }

    #[test]
    fn a_program_name_matches_only_on_a_path_component_boundary() {
        let exe_paths = HashMap::from([("1".to_string(), "C:\\Games\\Launcher.exe".to_string())]);
        let epic = HashMap::from([(1, "wine C:\\Program Files\\Epic\\EpicGamesLauncher.exe".to_string()), (2, "/opt/x/MyLauncher.exe".to_string()), (3, "/opt/x/Launcher.exe.bak".to_string())]);
        assert!(match_running(&exe_paths, &pl(&epic)).is_empty());
        assert!(pid_appid_map(&exe_paths, &HashMap::new(), &pl(&epic)).is_empty());
        for ok in ["wine /games/Launcher.exe -x", "Z:\\games\\Launcher.exe", "launcher.exe", "'/g/Launcher.exe' --a", "/g/Launcher.exe"] {
            let one = HashMap::from([(1, ok.to_string())]);
            assert_eq!(match_running(&exe_paths, &pl(&one)), HashSet::from(["1".to_string()]), "{ok}");
        }
        assert!(names_program("/usr/bin/hades", "hades") && !names_program("/usr/bin/hadesii", "hades") && !names_program("/usr/bin/xhades", "hades"));
    }

    #[test]
    fn match_running_is_case_insensitive() {
        let exe_paths = HashMap::from([("100".to_string(), "Foo.EXE".to_string())]);
        let cmdlines = HashMap::from([(1, "/path/to/foo.exe".to_string())]);
        assert_eq!(match_running(&exe_paths, &pl(&cmdlines)), HashSet::from(["100".to_string()]));
    }

    #[test]
    fn match_by_directory_matches_process_running_under_install_dir() {
        let game_dirs = HashMap::from([("local:chaos-zero-nightmare--1".to_string(), "/games/lutris/chaos-zero-nightmare--1".to_string())]);
        let cmdlines = HashMap::from([
            (1, "wine64 /games/lutris/chaos-zero-nightmare--1/game.exe".to_string()),
            (2, "/usr/bin/unrelated-process".to_string()),
        ]);
        assert_eq!(match_by_directory(&game_dirs, &pl(&cmdlines)), HashSet::from(["local:chaos-zero-nightmare--1".to_string()]));
    }

    // The real duplicate this guard exists for: one install dir registered under
    // two appids logged every session twice (MOTH_V2_SPEC.md Phase 5 note).
    #[test]
    fn match_by_directory_returns_one_appid_when_two_share_a_directory() {
        let dir = "/games/lutris/chaos-zero-nightmare--1";
        let game_dirs = HashMap::from([
            ("local:chaos-zero-nightmare--1".to_string(), dir.to_string()),
            ("local:chaos-zero-nightmare".to_string(), dir.to_string()),
        ]);
        let cmdlines = HashMap::from([(1, format!("wine64 {dir}/game.exe"))]);
        let matched = match_by_directory(&game_dirs, &pl(&cmdlines));
        assert_eq!(matched.len(), 1, "one running process must not open two sessions");
        // Lexicographic tiebreak: arbitrary, but it keeps sessions landing on the
        // appid that already owns this game's history rather than splitting it.
        assert_eq!(matched, HashSet::from(["local:chaos-zero-nightmare".to_string()]));
    }

    #[test]
    fn match_by_directory_still_matches_two_genuinely_different_directories() {
        let game_dirs = HashMap::from([
            ("local:zenless-zone-zero".to_string(), "/games/zzz".to_string()),
            ("local:zenless-zone-zero-sleepy".to_string(), "/games/zzz-sleepy".to_string()),
        ]);
        let cmdlines = HashMap::from([(1, "/games/zzz/game.exe".to_string()), (2, "/games/zzz-sleepy/game.exe".to_string())]);
        assert_eq!(match_by_directory(&game_dirs, &pl(&cmdlines)).len(), 2);
    }

    // Only the SUFFIXED game is running. A plain `contains` also matched the
    // shorter directory, so one process opened two sessions.
    #[test]
    fn match_by_directory_does_not_match_a_directory_that_is_only_a_path_prefix() {
        let game_dirs = HashMap::from([
            ("local:zenless-zone-zero".to_string(), "/games/zzz".to_string()),
            ("local:zenless-zone-zero-sleepy".to_string(), "/games/zzz-sleepy".to_string()),
        ]);
        let cmdlines = HashMap::from([(1, "wine64 /games/zzz-sleepy/launcher.exe".to_string())]);
        assert_eq!(
            match_by_directory(&game_dirs, &pl(&cmdlines)),
            HashSet::from(["local:zenless-zone-zero-sleepy".to_string()]),
            "the prefix directory must not also match"
        );
    }

    // Two appids on the SAME directory: still one session, and the tiebreak must
    // not depend on HashMap iteration order.
    #[test]
    fn match_by_directory_collapse_is_deterministic_across_iterations() {
        let dir = "/games/lutris/chaos-zero-nightmare--1";
        let game_dirs = HashMap::from([
            ("local:chaos-zero-nightmare--1".to_string(), dir.to_string()),
            ("local:chaos-zero-nightmare".to_string(), dir.to_string()),
        ]);
        let cmdlines = HashMap::from([(1, format!("wine64 {dir}/game.exe"))]);
        for _ in 0..50 {
            assert_eq!(match_by_directory(&game_dirs, &pl(&cmdlines)), HashSet::from(["local:chaos-zero-nightmare".to_string()]));
        }
    }

    #[test]
    fn match_by_directory_is_case_insensitive() {
        let game_dirs = HashMap::from([("100".to_string(), "/Games/Foo".to_string())]);
        let cmdlines = HashMap::from([(1, "/games/foo/bin/run".to_string())]);
        assert_eq!(match_by_directory(&game_dirs, &pl(&cmdlines)), HashSet::from(["100".to_string()]));
    }

    // The Core Keeper / Heroic case: install_path is a Unix path, but the process shows up
    // running under a translated Wine drive letter with backslashes.
    #[test]
    fn match_by_directory_matches_wine_translated_drive_path() {
        let game_dirs = HashMap::from([("gog:1084933262".to_string(), "/games/heroic/CoreKeeper".to_string())]);
        let cmdlines = HashMap::from([(1, r"S:\heroic\CoreKeeper\CoreKeeper.exe".to_string())]);
        assert_eq!(match_by_directory(&game_dirs, &pl(&cmdlines)), HashSet::from(["gog:1084933262".to_string()]));
    }

    // A single trailing component ("corekeeper") must not be enough to match --
    // that would false-positive against any other game sharing a generic folder name.
    #[test]
    fn match_by_directory_wine_path_needs_two_tail_components() {
        let game_dirs = HashMap::from([("local:some-game".to_string(), "/games/data".to_string())]);
        let cmdlines = HashMap::from([(1, r"S:\other\data\other.exe".to_string())]);
        assert!(match_by_directory(&game_dirs, &pl(&cmdlines)).is_empty());
    }

    // The tail must land on a path boundary too, or "heroic/corekeeper" would match inside
    // "newheroic/corekeeper" the same way the full-path boundary guard protects "zzz" vs "zzz-sleepy".
    #[test]
    fn match_by_directory_wine_tail_respects_left_boundary() {
        let game_dirs = HashMap::from([("gog:1".to_string(), "/games/heroic/CoreKeeper".to_string())]);
        let cmdlines = HashMap::from([(1, r"S:\newheroic\CoreKeeper\CoreKeeper.exe".to_string())]);
        assert!(match_by_directory(&game_dirs, &pl(&cmdlines)).is_empty());
    }

    #[test]
    fn pid_appid_map_includes_games_matched_by_folder() {
        let exe_paths = HashMap::from([("100".to_string(), "Foo.exe".to_string())]);
        let game_dirs = HashMap::from([("gog:1".to_string(), "/games/heroic/CoreKeeper".to_string())]);
        let cmdlines = HashMap::from([(42, "/games/foo.exe".to_string()), (43, r"S:\heroic\CoreKeeper\CoreKeeper.exe".to_string())]);
        let mapping = pid_appid_map(&exe_paths, &game_dirs, &pl(&cmdlines));
        assert_eq!(mapping.get(&42), Some(&"100".to_string()));
        assert_eq!(mapping.get(&43), Some(&"gog:1".to_string()));
        let running = vec!["100".to_string(), "gog:1".to_string()];
        let pid_cpu = HashMap::from([(42, 1.0f32), (43, 80.0)]);
        let scores = game_cpu_scores(&running, &pid_cpu, &HashMap::new(), &mapping);
        assert_eq!(crate::live_busy::busiest_game(&scores).as_deref(), Some("gog:1"));
    }

    #[test]
    fn pid_appid_map_matches_by_basename() {
        let exe_paths = HashMap::from([("100".to_string(), "Foo.exe".to_string())]);
        let cmdlines = HashMap::from([(42, "/games/foo.exe".to_string()), (43, "/games/bar.exe".to_string())]);
        let mapping = pid_appid_map(&exe_paths, &HashMap::new(), &pl(&cmdlines));
        assert_eq!(mapping.get(&42), Some(&"100".to_string()));
        assert_eq!(mapping.get(&43), None);
    }

    fn roots(r: &[&str]) -> Vec<String> {
        r.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn game_root_key_checks_every_root_not_just_the_first() {
        let r = roots(&["/games/lutris", "/games/heroic"]);
        assert_eq!(game_root_key("wine /games/heroic/CoreKeeper/CoreKeeper.exe", &r).as_deref(), Some("/games/heroic/CoreKeeper"));
        assert_eq!(game_root_key("wine /games/lutris/Hades/Hades.exe", &r).as_deref(), Some("/games/lutris/Hades"));
        assert_eq!(game_root_key("wine /elsewhere/x.exe", &r), None);
    }

    #[test]
    fn game_root_key_never_panics_on_characters_whose_lowercase_is_longer() {
        let r = roots(&["/games/heroic", "/GAMES/Épic"]);
        let cmd = "İİİ launcher --path /games/heroic/Hades II/Hades.exe";
        assert_eq!(game_root_key(cmd, &r).as_deref(), Some("/games/heroic/Hades II"));
        assert_eq!(game_root_key("İ /GAMES/épic/Iğdır\\game.exe", &r).as_deref(), Some("/GAMES/Épic/Iğdır"));
        assert_eq!(game_root_key("ẞ ǅ İ", &r), None);
        assert_eq!(game_root_key("/games/İ/x", &roots(&["/games/i\u{307}"])).as_deref(), Some("/games/i\u{307}/x"), "İ folds to i + a combining dot, matched without byte-offset mixing");
        assert_eq!(game_root_key("wine /GAMES/HEROIC/Core/x.exe", &roots(&["/games/heroic"])).as_deref(), Some("/games/heroic/Core"));
    }

    #[test]
    fn game_root_key_keeps_a_folder_name_with_spaces_and_cuts_a_file_at_its_arguments() {
        let r = roots(&["/home/u/Games"]);
        assert_eq!(game_root_key("/home/u/Games/Hollow Knight/hollow_knight.x86_64", &r).as_deref(), Some("/home/u/Games/Hollow Knight"));
        assert_eq!(game_root_key("/home/u/Games/The Witcher 3/bin/w3.exe -windowed", &r).as_deref(), Some("/home/u/Games/The Witcher 3"));
        assert_eq!(game_root_key("/home/u/Games/game.exe --path /x", &r).as_deref(), Some("/home/u/Games/game.exe"));
        assert_eq!(game_root_key("/home/u/Games/game.exe level2", &r).as_deref(), Some("/home/u/Games/game.exe"));
        assert_eq!(game_root_key("/home/u/Games/Hollow Knight/hk -x /y", &r).as_deref(), Some("/home/u/Games/Hollow Knight"));
    }

    #[test]
    fn a_dash_between_spaces_belongs_to_the_folder_name() {
        let r = roots(&["/home/u/Games"]);
        assert_eq!(game_root_key("wine /home/u/Games/Batman - Arkham Knight/Binaries/BatmanAK.exe", &r).as_deref(), Some("/home/u/Games/Batman - Arkham Knight"));
        assert_eq!(game_root_key("/home/u/Games/Game Dir/x.exe -windowed", &r).as_deref(), Some("/home/u/Games/Game Dir"));
    }

    #[test]
    fn a_command_line_is_inside_a_folder_only_at_a_path_boundary() {
        let dirs = vec!["/Home/u/Games/Hades".to_string(), String::new()];
        assert!(inside_any_dir("wine /home/u/games/hades/Hades.exe", &dirs));
        assert!(inside_any_dir("C:\\x /HOME/U/GAMES/HADES\\Hades.exe", &dirs));
        assert!(!inside_any_dir("wine /home/u/games/hades ii/x.exe", &dirs));
        assert!(!inside_any_dir("wine /elsewhere/x.exe", &dirs));
    }

    #[test]
    fn a_known_folder_hides_only_its_own_processes_not_a_sibling_with_a_longer_name() {
        let r = roots(&["/home/u/games"]);
        let known: HashSet<String> = ["/home/u/games/hades".to_string()].into();
        let list = |cmd: &str| ProcessList::new(&HashMap::from([(1, cmd.to_string())]));
        assert!(unrecognized_keys(&list("wine /home/u/games/Hades/Hades.exe"), &known, &r).is_empty());
        assert_eq!(unrecognized_keys(&list("wine /home/u/games/Hades II/Hades2.exe"), &known, &r).len(), 1);
    }

    #[test]
    fn game_root_key_ignores_empty_roots_and_tries_the_next_when_nothing_follows() {
        assert_eq!(game_root_key("x /a/b", &roots(&["", "/"])), None, "an empty root names no game");
        assert_eq!(game_root_key("/games/heroic/", &roots(&["/games/heroic", "/games"])).as_deref(), Some("/games/heroic"), "nothing after the first root: the second matches");
        assert_eq!(game_root_key("x /games/heroic/Core/y", &roots(&["/games", "/games/heroic"])).as_deref(), Some("/games/heroic"), "overlapping roots: the first listed wins");
        assert_eq!(game_root_key("", &roots(&["/a"])), None);
        assert_eq!(game_root_key("/a/", &[]), None);
    }

    #[test]
    fn a_process_counts_for_its_nearest_game_ancestor_only_within_reach() {
        let pid_appid: HashMap<i32, String> = [(10, "g".to_string())].into();
        let parents: HashMap<i32, i32> = [(11, 10), (12, 11), (20, 1), (30, 30)].into();
        assert_eq!(owning_appid(10, &parents, &pid_appid), Some("g"));
        assert_eq!(owning_appid(12, &parents, &pid_appid), Some("g"));
        assert_eq!((owning_appid(20, &parents, &pid_appid), owning_appid(30, &parents, &pid_appid), owning_appid(99, &parents, &pid_appid)), (None, None, None));
    }

    #[test]
    fn game_root_key_matches_a_windows_root_against_a_backslash_command_line() {
        let r = roots(&["C:\\Games"]);
        assert_eq!(game_root_key("\"C:\\games\\Hades\\Hades.exe\" -x", &r).as_deref(), Some("C:/Games/Hades"));
    }

    #[test]
    fn game_root_key_extracts_install_folder() {
        let roots = vec!["/games/lutris".to_string()];
        let cmdline = "/games/lutris/some-game/bin/launcher --flag";
        assert_eq!(game_root_key(cmdline, &roots), Some("/games/lutris/some-game".to_string()));
    }

    #[test]
    fn game_root_key_none_outside_roots() {
        let roots = vec!["/games/lutris".to_string()];
        assert_eq!(game_root_key("/opt/other/thing", &roots), None);
    }

    #[test]
    fn unrecognized_keys_skips_known_dirs() {
        let cmdlines = HashMap::from([
            (1, "/games/lutris/known-game/bin/x".to_string()),
            (2, "/games/lutris/new-game/bin/y".to_string()),
        ]);
        let known_dirs = HashSet::from(["/games/lutris/known-game/bin".to_string()]);
        let roots = vec!["/games/lutris".to_string()];
        let keys = unrecognized_keys(&pl(&cmdlines), &known_dirs, &roots);
        assert_eq!(keys.len(), 1);
        assert!(keys.contains_key("/games/lutris/new-game"));
    }

    #[test]
    fn an_empty_known_dir_does_not_hide_unrecognized_games() {
        let cmdlines = HashMap::from([(2, "/games/lutris/new-game/bin/y".to_string())]);
        let known_dirs = HashSet::from([String::new(), "  ".to_string()]);
        let keys = unrecognized_keys(&pl(&cmdlines), &known_dirs, &["/games/lutris".to_string()]);
        assert!(keys.contains_key("/games/lutris/new-game"));
    }

    mod old {
        use std::collections::{HashMap, HashSet};

        pub fn match_running(exe_paths: &HashMap<String, String>, cmdlines: &HashMap<i32, String>) -> HashSet<String> {
            let mut running = HashSet::new();
            for (appid, path) in exe_paths {
                let Some(basename) = super::exe_basename(path) else { continue };
                if cmdlines.values().any(|c| super::names_program(&c.to_lowercase(), &basename)) {
                    running.insert(appid.clone());
                }
            }
            running
        }

        pub fn names_by_pid(exe_paths: &HashMap<String, String>, cmdlines: &HashMap<i32, String>) -> HashMap<i32, Vec<String>> {
            let mut out = HashMap::new();
            for (pid, cmdline) in cmdlines {
                let low = cmdline.to_lowercase();
                let mut ids: Vec<String> = exe_paths
                    .iter()
                    .filter(|(_, path)| super::exe_basename(path).is_some_and(|n| super::names_program(&low, &n)))
                    .map(|(a, _)| a.clone())
                    .collect();
                ids.sort();
                out.insert(*pid, ids);
            }
            out
        }
    }

    fn fixture_exes() -> HashMap<String, String> {
        [
            ("1", "/games/Foo/Foo.exe"),
            ("2", r"G:\Games\Bar Game\Bar.EXE"),
            ("3", "launcher.exe"),
            ("4", "/opt/hades/Hades"),
            ("5", "/other/Hades"),
            ("6", "/x/my game.exe"),
            ("7", "aa"),
            ("8", "/x/İstanbul.exe"),
            ("9", "/trailing/slash/"),
            ("10", ""),
        ]
        .iter()
        .map(|(a, p)| (a.to_string(), p.to_string()))
        .collect()
    }

    fn fixture_cmdlines() -> HashMap<i32, String> {
        [
            "wine64-preloader /games/foo/foo.exe -x",
            "Z:\\games\\bar game\\bar.exe",
            "wine C:\\Program Files\\Epic\\EpicGamesLauncher.exe",
            "/opt/x/launcher.exe --a",
            "/usr/bin/hades -w",
            "/usr/bin/hadesii",
            "wine /x/my game.exe /s",
            "my game.exe",
            "aa aaa aa.exe a-aa",
            "İSTANBUL.EXE and /x/istanbul.exe",
            "/usr/bin/unrelated-process",
            "slash",
            "",
            "Foo.exe.bak /x/xfoo.exe",
        ]
        .iter()
        .enumerate()
        .map(|(i, c)| (i as i32 + 10, c.to_string()))
        .collect()
    }

    #[test]
    fn the_indexed_matcher_finds_the_same_games_as_the_old_scan_on_a_fixture_set() {
        let exes = fixture_exes();
        let cmdlines = fixture_cmdlines();
        assert_eq!(match_running(&exes, &pl(&cmdlines)), old::match_running(&exes, &cmdlines));
        for (pid, cmdline) in &cmdlines {
            let one = HashMap::from([(*pid, cmdline.clone())]);
            assert_eq!(match_running(&exes, &pl(&one)), old::match_running(&exes, &one), "{cmdline}");
        }
        for skip in 0..exes.len() {
            let mut fewer = exes.clone();
            let key = fewer.keys().nth(skip).cloned().unwrap();
            fewer.remove(&key);
            assert_eq!(match_running(&fewer, &pl(&cmdlines)), old::match_running(&fewer, &cmdlines));
        }
    }

    #[test]
    fn the_per_process_map_agrees_with_the_old_scan_wherever_the_old_answer_was_unique() {
        let exes = fixture_exes();
        let cmdlines = fixture_cmdlines();
        let old_names = old::names_by_pid(&exes, &cmdlines);
        let mapping = pid_appid_map(&exes, &HashMap::new(), &pl(&cmdlines));
        for (pid, ids) in &old_names {
            match ids.len() {
                0 => assert_eq!(mapping.get(pid), None),
                1 => assert_eq!(mapping.get(pid), Some(&ids[0])),
                _ => assert_eq!(mapping.get(pid), Some(&ids[0]), "a tie takes the smallest appid"),
            }
        }
    }

    #[test]
    fn a_game_matched_by_two_registered_names_with_the_same_program_maps_to_the_smaller_appid() {
        let exes = HashMap::from([("b".to_string(), "/x/Same.exe".to_string()), ("a".to_string(), "/y/same.exe".to_string())]);
        let cmdlines = HashMap::from([(1, "wine /z/same.exe".to_string())]);
        assert_eq!(pid_appid_map(&exes, &HashMap::new(), &pl(&cmdlines)).get(&1), Some(&"a".to_string()));
        assert_eq!(match_running(&exes, &pl(&cmdlines)), HashSet::from(["a".to_string(), "b".to_string()]));
    }
}
