//! Importers that write to the database, fed garbage (truncated and mistyped files, empty, huge, invalid
//! UTF-8, deep nesting, random text from a fixed seed) on a database that already holds games, sessions,
//! lists, settings and store totals: none may panic, and none may remove what is there.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use moth_core::data_io::ImportKind;
use moth_core::stores::Store;
use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::repo::{self, NewSession, KIND_MANUAL};

const TODAY: &str = "2026-11-24";

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("moth-garbage-{name}-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn psn_list(titles: &[(&str, i64)], complete: bool) -> crate::unofficial_connectors::PsnList {
    let titles = titles.iter().map(|(id, minutes)| moth_core::psn::Title { title_id: (*id).into(), name: format!("Title {id}"), category: "ps5_native_game".into(), minutes: *minutes, last_played: None }).collect();
    crate::unofficial_connectors::PsnList { titles, unreadable: vec![], skipped: 0, complete, images: vec![] }
}

/// A database with someone's data in it: store games, hand-added games, sessions, lists, imported hours,
/// settings and PlayStation totals.
fn populated() -> Connection {
    let conn = crate::db::open(Path::new(":memory:")).unwrap();
    let uuid = repo::current_user(&conn).unwrap();
    conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', '76561198000000001')", [&uuid]).unwrap();
    for i in 0..60 {
        conn.execute("INSERT INTO owned_games (store_account, appid, name, playtime_minutes) VALUES ('76561198000000001', ?1, ?2, ?3)", params![(2000 + i).to_string(), format!("Owned {i:02}"), i * 11]).unwrap();
    }
    conn.execute_batch("INSERT INTO shared_games (appid, name, minutes) SELECT appid, name, playtime_minutes FROM owned_games;").unwrap();
    repo::insert_guessed_local_games(&conn, &(0..20).map(|i| (format!("local:kept{i}"), format!("Kept {i:02}"))).collect::<Vec<_>>()).unwrap();
    for i in 0..30u32 {
        let start = format!("2026-10-{:02}T20:00:00+02:00", 1 + i % 28);
        let appid = (2000 + i).to_string();
        repo::append_session(&conn, &NewSession { appid: &appid, start: &start, end: &start, minutes: f64::from(20 + i), source: Some("manual"), edited: false, kind: KIND_MANUAL, device: Some("PC") }).unwrap();
    }
    let mut prefs = repo::load_prefs(&conn, &uuid).unwrap();
    prefs.wishlist = (0..10).map(|i| (3000 + i).to_string()).collect();
    for appid in &prefs.wishlist.clone() {
        prefs.wishlist_origin.insert(appid.clone(), "steam".into());
    }
    prefs.wishlist.push("gog:1207658924".into());
    prefs.wishlist_origin.insert("gog:1207658924".into(), "gog".into());
    prefs.completed = (0..5).map(|i| ((2000 + i).to_string(), "2026-09-01".to_string())).collect();
    prefs.hour_fixes = (5..10).map(|i| ((2000 + i).to_string(), 1.5)).collect();
    prefs.manual_times = (10..15).map(|i| ((2000 + i).to_string(), 12.0)).collect();
    repo::save_prefs(&conn, &uuid, &prefs).unwrap();
    for i in 15..20 {
        crate::imported_hours::upsert(&conn, &uuid, &crate::imported_hours::ImportedRow { appid: (2000 + i).to_string(), hours: 3.0, source: "spreadsheet".into(), imported_at: "2026-08-01".into() }).unwrap();
    }
    for i in 0..5 {
        conn.execute("INSERT OR REPLACE INTO settings_values (uuid, key, value) VALUES (?1, ?2, 'kept')", params![uuid, format!("garbage_check_{i}")]).unwrap();
    }
    crate::set_events::sync_lists(&conn).unwrap();
    crate::unofficial_connectors::apply_psn(&conn, "me", &psn_list(&[("CUSA00001", 600), ("CUSA00002", 90)], true), None, chrono::Utc::now()).unwrap();
    conn
}

const DATA: [&str; 12] = ["owned_games", "local_games", "shared_games", "imported_hours", "settings_values", "prefs_wishlist", "prefs_wishlist_origin", "prefs_wishlist_added", "prefs_completed", "prefs_hour_fixes", "prefs_manual_times", "psn_minutes"];

/// The rows that hold the person's data, per table, plus the sessions as they are shown.
fn data(conn: &Connection) -> BTreeMap<String, BTreeSet<String>> {
    let rows = |sql: &str| -> BTreeSet<String> { conn.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap() };
    let mut out: BTreeMap<String, BTreeSet<String>> = DATA
        .iter()
        .map(|table| {
            let cols: Vec<String> = conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}')")).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
            let select = cols.iter().map(|c| format!("quote(\"{c}\")")).collect::<Vec<_>>().join(" || '|' || ");
            (table.to_string(), rows(&format!("SELECT {select} FROM {table}")))
        })
        .collect();
    out.insert("sessions".into(), rows("SELECT appid || '|' || start || '|' || end || '|' || minutes FROM sessions"));
    out
}

/// What `before` held that `after` lost.
fn lost(before: &BTreeMap<String, BTreeSet<String>>, after: &BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    before.iter().flat_map(|(table, rows)| rows.iter().filter(|r| !after[table].contains(*r)).map(move |r| format!("{table}: {r}"))).collect()
}

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n.max(1)
    }
}

/// Files that are not what the importer expects.
fn garbage_files() -> Vec<String> {
    let realistic = json!({
        "format": "moth-backup", "version": 1, "exported_at": "2026-11-01", "note": "", "profile": {}, "games": [{"appid": "local:x", "name": "X"}],
        "Games": [{"Name": "Playnite game", "Playtime": 7200, "CompletionStatus": {"Name": "Completed"}, "Source": {"Name": "Steam"}}],
        "results": [{"game": {"name": "Rawg game"}, "status": "beaten"}],
    })
    .to_string();
    let mut out: Vec<String> = ["", " ", "\u{0}", "null", "[]", "{}", "[", "{", "{\"a\":", "\"text\"", "1e999", "\u{feff}", "Name\n", "Name,Hours\n,\n,,,\n\"", "---\n- [", "key: [1, {a: ", "&a *a", "\u{fffd}\u{fffd}\u{fffd}"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    out.extend(["{\"format\": \"moth-backup\"}", "{\"format\": \"moth-backup\", \"version\": 999}", "{\"format\": 5, \"version\": \"1\"}", "{\"Games\": 5}", "{\"Games\": [null, 1, \"x\", []]}", "{\"results\": {}}"].iter().map(|s| s.to_string()));
    for cut in (0..realistic.len()).step_by(23) {
        out.push(realistic[..cut].to_string());
    }
    out.push("[".repeat(100_000));
    out.push("{\"Games\":".repeat(20_000));
    out.push("- ".repeat(50_000));
    out.push(String::from_utf8_lossy(b"Name\n\xff\xfe\xfdGame\x80\n").into_owned());
    let tokens = ["{", "}", "[", "]", ":", ",", "\"", "\n", "Name", "Hours", "name", "- ", "  ", "null", "7", "x"];
    let mut rng = Rng(0x1a7e);
    for _ in 0..40 {
        out.push((0..1 + rng.next(40)).map(|_| tokens[rng.next(tokens.len() as u64) as usize]).collect());
    }
    out
}

const KINDS: [ImportKind; 7] = [ImportKind::Csv, ImportKind::MothJson, ImportKind::Playnite, ImportKind::Rawg, ImportKind::InfiniteBacklog, ImportKind::Bottles, ImportKind::Faugus];

#[test]
fn garbage_given_to_every_file_import_never_panics_and_never_removes_what_is_there() {
    let mut conn = populated();
    let before = data(&conn);
    let mut failures = Vec::new();
    for kind in KINDS {
        for text in garbage_files() {
            let snapshot = data(&conn);
            let Ok(result) = catch_unwind(AssertUnwindSafe(|| crate::data_io::import_text(&mut conn, kind, &text, TODAY))) else {
                failures.push(format!("{kind:?} panicked on {:?}", text.chars().take(80).collect::<String>()));
                continue;
            };
            let now = data(&conn);
            if result.is_err() && now != snapshot {
                failures.push(format!("{kind:?} failed and still changed the data on {:?}", text.chars().take(80).collect::<String>()));
            }
            failures.extend(lost(&before, &now).into_iter().map(|row| format!("{kind:?} removed {row}")));
        }
    }
    assert!(conn.is_autocommit());
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn an_empty_but_valid_backup_restores_nothing_away() {
    let mut conn = populated();
    let before = data(&conn);
    let empty = json!({"format": "moth-backup", "version": 1, "exported_at": "", "note": "", "profile": {}, "games": [], "sessions": [], "imported_hours": [], "prefs": {}, "settings": {}, "decisions": [], "saved_rewinds": []});
    if let Ok((summary, _)) = crate::data_io::import_text(&mut conn, ImportKind::MothJson, &empty.to_string(), TODAY) {
        assert_eq!(summary.rows_read, 0);
    }
    assert!(lost(&before, &data(&conn)).is_empty());
    assert_eq!(data(&conn), before);
}

#[test]
fn a_huge_or_undecodable_file_is_refused_or_read_and_nothing_is_lost() {
    let mut conn = populated();
    let before = data(&conn);
    let over = std::io::Read::take(std::io::repeat(b'a'), crate::data_io::MAX_IMPORT_BYTES + 10);
    assert!(crate::data_io::read_text_capped_from(over).unwrap_err().contains("MB"), "over the cap is refused before it is read whole");
    let text = crate::data_io::read_text_capped_from(&b"Name\n\xff\xfeGame\x80\n"[..]).unwrap();
    assert!(text.starts_with("Name\n"), "invalid UTF-8 is read, never a panic");
    let long = "x".repeat(50 * 1024 * 1024);
    let one_cell = format!("Name\n{long}\n");
    let many_rows = format!("Name,Hours\n{}", "Same Game,abc\n".repeat(20_000));
    let mut failures = Vec::new();
    for (kind, file) in [(ImportKind::Csv, &one_cell), (ImportKind::Playnite, &long), (ImportKind::MothJson, &long), (ImportKind::Faugus, &long), (ImportKind::Csv, &many_rows), (ImportKind::Csv, &text)] {
        if catch_unwind(AssertUnwindSafe(|| crate::data_io::import_text(&mut conn, kind, file, TODAY))).is_err() {
            failures.push(format!("{kind:?} panicked on {} bytes", file.len()));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(lost(&before, &data(&conn)).is_empty());
}

#[test]
fn a_bottles_folder_of_garbage_reads_as_nothing_usable_and_imports_without_loss() {
    let mut conn = populated();
    let before = data(&conn);
    let base = scratch("bottles");
    std::fs::write(base.join("library.yml"), [b"\xff\xfe- [".as_slice(), "  - ".repeat(30_000).as_bytes()].concat()).unwrap();
    for (n, text) in ["Name: [", "External_Programs: 5\nName: x", "\u{0}"].iter().enumerate() {
        let dir = base.join("bottles").join(format!("b{n}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bottle.yml"), text).unwrap();
    }
    std::fs::write(base.join("process_metrics.sqlite"), b"not a database at all").unwrap();
    let files = crate::launcher_imports::read_bottles_folder(&base).unwrap();
    assert!(files.play.is_empty(), "a play-time file that is not a database is no play time");
    let wrong = base.join("wrong");
    std::fs::create_dir_all(&wrong).unwrap();
    let db = Connection::open(wrong.join("process_metrics.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE playtime_totals (bottle_name, program_name, total_seconds); INSERT INTO playtime_totals VALUES (NULL, x'ff', 'lots');").unwrap();
    drop(db);
    assert!(crate::launcher_imports::read_bottles_folder(&wrong).unwrap().play.is_empty(), "rows of the wrong types are no play time");
    assert!(catch_unwind(AssertUnwindSafe(|| crate::data_io::import_bottles(&mut conn, moth_core::i18n::Lang::English, &files, TODAY))).is_ok());
    assert!(lost(&before, &data(&conn)).is_empty());
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn launcher_files_of_garbage_are_an_error_or_no_games() {
    let base = scratch("launchers");
    let lutris = base.join("pga.db");
    std::fs::write(&lutris, b"SQLite format 3\0 but not really").unwrap();
    assert!(crate::launchers::read_lutris_games(&lutris, &[]).map_or(true, |g| g.is_empty()));
    let wrong = base.join("wrong.db");
    Connection::open(&wrong).unwrap().execute_batch("CREATE TABLE games (id, name, slug, directory, installed); INSERT INTO games VALUES (x'00', 5, NULL, 7.5, 'yes');").unwrap();
    let _ = crate::launchers::read_lutris_games(&wrong, &[]);
    let heroic = base.join("heroic");
    for (rel, text) in [("legendaryConfig/legendary/installed.json", "{\"a\": 5"), ("gog_store/installed.json", "{\"installed\": [null, 1, {\"appName\": 5}]}"), ("nile_config/nile/installed.json", "[{]"), ("nile_config/nile/library.json", "{"), ("sideload_apps/library.json", "{\"games\": {\"x\": []}}")] {
        let path = heroic.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    let read = catch_unwind(|| {
        (
            crate::launchers::read_heroic_epic_games(&heroic).map(|g| g.len()),
            crate::launchers::read_heroic_gog_games(&heroic).map(|g| g.len()),
            crate::launchers::read_heroic_amazon_games(&heroic).map(|g| g.len()),
            crate::launchers::read_heroic_sideload_games(&heroic).map(|g| g.len()),
            crate::launchers::read_heroic_games_checked(&heroic).map(|g| g.len()),
        )
    })
    .expect("no launcher reader panics");
    assert!([read.0.as_ref().ok(), read.1.as_ref().ok(), read.2.as_ref().ok(), read.3.as_ref().ok()].iter().all(|n| n.is_none_or(|n| *n == 0)), "{read:?}");
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn a_store_wishlist_answer_of_garbage_leaves_the_wishlist_as_it_was() {
    let mut conn = populated();
    let before = data(&conn);
    let logs = scratch("wish-logs");
    let owned: HashSet<String> = HashSet::new();
    let no_names = |_: &[String]| HashMap::new();
    let answers: Vec<Value> = vec![Value::Null, json!([]), json!({}), json!({"response": "private"}), json!({"response": {"items": {}}}), json!({"response": {"items": [null, {"appid": []}, {"appid": "x1"}]}}), json!({"wishlist": 5}), json!({"wishlist": []}), json!({"data": null, "errors": [1]})];
    for answer in &answers {
        let steam = crate::wishlist_import::Fetched { ids: moth_core::wishlist_import::parse_steam(answer), ..Default::default() };
        crate::wishlist_import::settle(&mut conn, Store::Steam, Ok(steam), &owned, &no_names, &logs, "2026-11-28").unwrap();
        let gog = moth_core::wishlist_import::parse_gog(answer).map(|ids| crate::wishlist_import::Fetched { ids, ..Default::default() }).ok_or_else(|| "the answer had no wishlist".to_string());
        crate::wishlist_import::settle(&mut conn, Store::Gog, gog, &owned, &no_names, &logs, "2026-11-28").unwrap();
        let epic = moth_core::wishlist_import::parse_epic(answer).map(|(wishes, _)| crate::wishlist_import::Fetched { ids: wishes.into_iter().map(|w| w.appid).collect(), ..Default::default() });
        crate::wishlist_import::settle(&mut conn, Store::Epic, epic, &owned, &no_names, &logs, "2026-11-28").unwrap();
        let now = data(&conn);
        assert!(lost(&before, &now).is_empty(), "{answer}: {:?}", lost(&before, &now));
        assert!(now["prefs_wishlist"] == before["prefs_wishlist"] && now["prefs_wishlist_origin"] == before["prefs_wishlist_origin"], "{answer}: the wishlist changed");
    }
    let _ = std::fs::remove_dir_all(logs);
}

#[test]
fn an_empty_or_cut_off_store_total_list_never_empties_the_totals() {
    let conn = populated();
    let before = data(&conn);
    for (list, label) in [(psn_list(&[], true), "empty and complete"), (psn_list(&[], false), "empty and cut off"), (psn_list(&[("CUSA00001", 600)], false), "cut off")] {
        crate::unofficial_connectors::apply_psn(&conn, "me", &list, None, chrono::Utc::now()).unwrap();
        assert!(lost(&before, &data(&conn)).is_empty(), "{label}");
    }
    let mut skipped = psn_list(&[("CUSA00001", 600)], true);
    skipped.skipped = 1;
    crate::unofficial_connectors::apply_psn(&conn, "me", &skipped, None, chrono::Utc::now()).unwrap();
    assert!(lost(&before, &data(&conn)).is_empty(), "a list with a row it could not read removes nothing");
    crate::unofficial_connectors::apply_days(&conn, "unknown", &[]).unwrap();
    assert!(lost(&before, &data(&conn)).is_empty());
}
