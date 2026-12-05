//! Every parser of data from outside (store answers, launcher files, picked import files, the shared place)
//! fed garbage: truncated and mistyped JSON, empty and huge input, deep nesting, random text and bytes from a
//! fixed seed. None may panic; the import parsers answer an error or no rows.

use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::{json, Value};

use crate::data_io::ParsedImport;
use crate::events::chunk::SyncKey;
use crate::events::DeviceId;
use crate::i18n::Lang;
use crate::library_import::bottles::{BottleFile, BottlesFiles, PlayTotal};

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n.max(1)
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.next(from.len() as u64) as usize]
    }
}

const TOKENS: [&str; 34] = [
    "{", "}", "[", "]", ":", ",", "\"", "\\", "\"a\"", "\"appid\"", "\"name\"", "\"titles\"", "\"items\"", "\"response\"", "\"data\"", "null", "true", "false", "0", "-1", "1e999",
    "18446744073709551616", "3.5", " ", "\n", "\t", "é", "\u{0}", "\u{feff}", "#", "- ", "key: value", "\"\u{1F600}\"", "//",
];

/// Random text made of JSON, YAML, CSV and VDF pieces.
fn random_text(rng: &mut Rng) -> String {
    let parts = 1 + rng.next(60);
    (0..parts).map(|_| rng.pick(&TOKENS)).collect()
}

fn random_value(rng: &mut Rng, depth: u32) -> Value {
    let keys = ["appid", "name", "titles", "items", "response", "games", "data", "id", "title", "playtime_forever", "playDuration", "wishlist", "elements", "path", "minutes"];
    match rng.next(if depth > 4 { 6 } else { 9 }) {
        0 => Value::Null,
        1 => json!(rng.next(2) == 1),
        2 => json!((rng.next(u64::MAX) as i64).wrapping_sub(i64::MAX / 2)),
        3 => json!(f64::from(rng.next(1000) as u32) / 7.0),
        4 => json!(random_text(rng)),
        5 => json!(""),
        6 | 7 => Value::Object((0..rng.next(6)).map(|_| (keys[rng.next(keys.len() as u64) as usize].to_string(), random_value(rng, depth + 1))).collect()),
        _ => Value::Array((0..rng.next(6)).map(|_| random_value(rng, depth + 1)).collect()),
    }
}

/// What every text parser here gets: the fixed cases, a realistic answer cut at every few bytes, and random text.
fn text_corpus() -> Vec<String> {
    let mut out: Vec<String> = [
        "", " ", "\u{0}", "null", "true", "0", "-0", "1e999", "\"x\"", "[]", "{}", "[", "{", "]", "}", "{\"a\":", "[{]", "{\"response\":}", "\u{feff}",
        "{\"response\":null}", "{\"response\":[]}", "{\"response\":{\"games\":{}}}", "{\"data\":\"x\"}", "{\"titles\":[null,1,\"x\",[],{}]}",
        "\"\\ud800\"", "{\"a\":\"\\u0000\"}", "name\n\"unterminated", "a,b\n\"x", ",,,\n,,,", "Name\n", "\"\"\"\"", "---\n- [", "key: [1, {a: ", "&a *a *b", "\"libraryfolders\" { \"0\" {",
        "{{{{{{", "}}}}}", "<?xml", "<profile><steamID64>", "HKEY_CURRENT_USER\\x\n    a    REG_SZ", "MCH1",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let realistic = json!({
        "response": {"game_count": 2, "games": [{"appid": 10, "name": "Counter", "playtime_forever": 30}, {"appid": "20", "name": null}], "items": [{"appid": 730, "priority": 1}]},
        "data": {"Wishlist": {"wishlistItems": {"elements": [{"offer": {"title": "T", "items": [{"id": "abc"}]}}]}}, "me": {"ownedGameProducts": {"items": [{"product": {"name": "N", "gameSlug": "s"}}]}}},
        "titles": [{"titleId": "CUSA1", "name": "Astro", "category": "ps5_native_game", "playDuration": "PT1H2M", "lastPlayedDateTime": "2026-01-01T00:00:00Z", "titleHistory": {"lastTimePlayed": "x"}}],
        "items": [{"id": 1, "name": "Game", "Playtime": 3600, "Added": "2026-01-01", "Source": {"Name": "Steam"}}],
        "wishlist": {"1207658924": true},
        "Games": [{"Name": "Playnite game", "Playtime": 7200, "CompletionStatus": {"Name": "Completed"}}],
        "results": [{"id": 5, "slug": "s", "name": "n", "grid": {"url": "https://example.invalid/x.png"}}],
    })
    .to_string();
    for cut in (0..realistic.len()).step_by(7) {
        if realistic.is_char_boundary(cut) {
            out.push(realistic[..cut].to_string());
        }
    }
    out.push(realistic.replace(':', ": [").replace('"', "'"));
    let mut rng = Rng(0x5eed);
    for _ in 0..400 {
        out.push(random_text(&mut rng));
    }
    for _ in 0..150 {
        out.push(random_value(&mut rng, 0).to_string());
    }
    out.push("[".repeat(100_000));
    out.push("{\"a\":".repeat(50_000));
    out.push("{".repeat(100_000));
    out.push(format!("  {}", "- ".repeat(20_000)));
    out.push((0..3_000).map(|n| format!("{}k{n}:\n", " ".repeat(n % 200))).collect());
    out.push("\"k\" {\n".repeat(20_000));
    out
}

fn value_corpus() -> Vec<Value> {
    let mut out = vec![Value::Null, json!(true), json!(0), json!(-1), json!(1e308), json!(u64::MAX), json!(""), json!([]), json!({}), json!([[[[[]]]]])];
    for key in ["response", "data", "titles", "items", "wishlist", "games", "result", "results", "value"] {
        for v in [Value::Null, json!(1), json!("x"), json!([]), json!({}), json!([null, 1, "x", [], {}]), json!({"items": "x", "games": 1, "titles": null})] {
            out.push(json!({ key: v }));
        }
    }
    let mut rng = Rng(0xbad5eed);
    for _ in 0..400 {
        out.push(random_value(&mut rng, 0));
    }
    let mut wide = Value::Null;
    for _ in 0..16 {
        wide = json!({"response": wide, "items": [wide.clone()]});
    }
    out.push(wide);
    let mut deep = Value::Null;
    for _ in 0..40 {
        deep = json!({"response": {"items": [deep]}});
    }
    out.push(deep);
    out
}

fn bytes_corpus() -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = vec![vec![], vec![0], vec![0xff, 0xfe], vec![0xef, 0xbb, 0xbf], b"\xc3\x28".to_vec(), b"Name\n\xff\xfeHades\n".to_vec(), b"MCH1".to_vec(), b"MCH1\x01".to_vec(), b"MAB1".to_vec()];
    let mut rng = Rng(0xb17e5);
    for _ in 0..300 {
        out.push((0..rng.next(300)).map(|_| rng.next(256) as u8).collect());
    }
    let mut chunkish = b"MCH1\x01".to_vec();
    chunkish.extend((0..64).map(|n| n as u8));
    out.push(chunkish);
    out
}

/// Runs `f` on every input and lists the inputs it panicked on, shortened.
fn panics<I>(name: &str, inputs: &[I], f: impl Fn(&I), show: impl Fn(&I) -> String) -> Vec<String> {
    inputs.iter().filter(|input| catch_unwind(AssertUnwindSafe(|| f(input))).is_err()).map(|input| format!("{name}: {}", show(input).chars().take(120).collect::<String>())).collect()
}

fn ignore<T>(_: T) {}

fn no_rows(parsed: Result<ParsedImport, String>) -> bool {
    parsed.map_or(true, |p| p.rows.is_empty())
}

fn assert_none(failures: Vec<String>) {
    assert!(failures.is_empty(), "{} panics:\n{}", failures.len(), failures.join("\n"));
}

type TextParser = (&'static str, fn(&str));

const TEXT_PARSERS: &[TextParser] = &[
    ("playnite::parse", |t| ignore(crate::playnite::parse(t))),
    ("store_answer::steam_owned_games", |t| ignore(crate::store_answer::steam_owned_games(t))),
    ("store_answer::gog_library_page", |t| ignore(crate::store_answer::gog_library_page(t, 1))),
    ("store_answer::gog_library_page past the end", |t| ignore(crate::store_answer::gog_library_page(t, i64::MAX))),
    ("store_answer::epic_library_page", |t| ignore(crate::store_answer::epic_library_page(t))),
    ("data_io::read_import_table", |t| ignore(crate::data_io::read_import_table(t))),
    ("data_io::parse_hours", |t| ignore(crate::data_io::parse_hours(t))),
    ("data_io::parse_status", |t| ignore(crate::data_io::parse_status(t))),
    ("csv_text::parse", |t| ignore(crate::csv_text::parse(t))),
    ("csv_text::parse_numbered", |t| ignore(crate::csv_text::parse_numbered(t))),
    ("library_import::faugus", |t| ignore(crate::library_import::faugus::parse(Lang::English, t))),
    ("library_import::rawg json", |t| ignore(crate::library_import::rawg::parse(Lang::English, "games.json", t))),
    ("library_import::rawg csv", |t| ignore(crate::library_import::rawg::parse(Lang::English, "games.csv", t))),
    ("library_import::infinite_backlog", |t| ignore(crate::library_import::infinite_backlog::parse(Lang::English, t))),
    ("library_import::yaml", |t| ignore(crate::library_import::yaml::parse(t))),
    ("library_import::bottles library", |t| ignore(crate::library_import::bottles::parse(Lang::English, &BottlesFiles { library: Some(t.to_string()), ..BottlesFiles::default() }))),
    ("library_import::bottles bottle", |t| {
        let files = BottlesFiles { library: None, bottles: vec![BottleFile { folder: t.chars().take(40).collect(), text: t.to_string() }], play: vec![PlayTotal { bottle: t.to_string(), program: t.to_string(), seconds: f64::NAN }], library_too_large: true, too_large: vec![t.to_string()] };
        ignore(crate::library_import::bottles::parse(Lang::English, &files))
    }),
    ("psn::parse_titles", |t| ignore(crate::psn::parse_titles(t))),
    ("psn::parse_tokens", |t| ignore(crate::psn::parse_tokens(t))),
    ("psn_trophies::parse_links", |t| ignore(crate::psn_trophies::parse_links(t))),
    ("psn_trophies::parse_sets", |t| ignore(crate::psn_trophies::parse_sets(t))),
    ("psn_trophies::parse_trophies", |t| ignore(crate::psn_trophies::parse_trophies(t, t))),
    ("ea::parse_identity", |t| ignore(crate::ea::parse_identity(t))),
    ("ea::parse_owned", |t| ignore(crate::ea::parse_owned(t))),
    ("ea::parse_playtimes", |t| ignore(crate::ea::parse_playtimes(t))),
    ("nintendo::parse_session_token", |t| ignore(crate::nintendo::parse_session_token(t))),
    ("nintendo::parse_access_token", |t| ignore(crate::nintendo::parse_access_token(t))),
    ("nintendo::parse_user_id", |t| ignore(crate::nintendo::parse_user_id(t))),
    ("nintendo::parse_devices", |t| ignore(crate::nintendo::parse_devices(t))),
    ("nintendo::parse_daily", |t| ignore(crate::nintendo::parse_daily(t, t))),
    ("xbox_live::parse_ms_tokens", |t| ignore(crate::xbox_live::parse_ms_tokens(t))),
    ("xbox_live::parse_user_token", |t| ignore(crate::xbox_live::parse_user_token(t))),
    ("xbox_live::parse_xsts", |t| ignore(crate::xbox_live::parse_xsts(t))),
    ("game_pass::parse_list", |t| ignore(crate::game_pass::parse_list(t))),
    ("game_pass::parse_products", |t| ignore(crate::game_pass::parse_products(t))),
    ("igdb::parse_token", |t| ignore(crate::igdb::parse_token(t))),
    ("igdb::parse_steam", |t| ignore(crate::igdb::parse_steam(t))),
    ("igdb::parse_search", |t| ignore(crate::igdb::parse_search(t, t))),
    ("igdb::parse_times", |t| ignore(crate::igdb::parse_times(t, 1))),
    ("steam_public::parse_games 200", |t| ignore(crate::steam_public::parse_games(200, false, t))),
    ("steam_public::parse_games 500", |t| ignore(crate::steam_public::parse_games(500, true, t))),
    ("steam_public::parse_profile_xml", |t| ignore(crate::steam_public::parse_profile_xml(t))),
    ("steam_public::parse_profile_input", |t| ignore(crate::steam_public::parse_profile_input(t))),
    ("game_tags::parse_gamesdb", |t| ignore(crate::game_tags::parse_gamesdb(t))),
    ("art_sources::parse_lutris_results", |t| ignore(crate::art_sources::parse_lutris_results("https://lutris.net", t, &|_| true))),
    ("art_sources::parse_sgdb_games", |t| ignore(crate::art_sources::parse_sgdb_games(t))),
    ("art_sources::parse_sgdb_grids", |t| ignore(crate::art_sources::parse_sgdb_grids(t, &|_| true))),
    ("installed::vdf::parse", |t| ignore(crate::installed::vdf::parse(t))),
    ("installed::vdf::library_paths", |t| ignore(crate::installed::vdf::library_paths(t))),
    ("installed::vdf::app_manifest", |t| ignore(crate::installed::vdf::app_manifest(t))),
    ("installed::epic::item", |t| ignore(crate::installed::epic::item(t))),
    ("installed::epic::native_installations", |t| ignore(crate::installed::epic::native_installations(t))),
    ("installed::epic::tail_lines", |t| ignore(crate::installed::epic::tail_lines(t, 7, 3))),
    ("installed::heroic::amazon", |t| ignore(crate::installed::heroic::amazon(t, Some(t)))),
    ("installed::heroic::sideload", |t| ignore(crate::installed::heroic::sideload(t))),
    ("installed::registry", |t| ignore(crate::installed::registry::gog_games(&crate::installed::registry::parse_reg_query(t)))),
    ("installed::registry::single_value", |t| ignore(crate::installed::registry::single_value(t, "path"))),
    ("installed::xbox::display_name", |t| ignore(crate::installed::xbox::display_name(t))),
    ("installed::xbox::game", |t| ignore(crate::installed::xbox::game(t, t, Some(t)))),
    ("installed::xbox::cut_off", |t| ignore(crate::installed::xbox::cut_off(t))),
    ("proton::parse_lookup", |t| ignore(crate::proton::parse_lookup(t))),
    ("proton::parse_env_lines", |t| ignore(crate::proton::parse_env_lines(crate::i18n::Lang::English, t))),
    ("proton::parse_os_release", |t| ignore(crate::proton::parse_os_release(t))),
    ("update::parse_manifest", |t| ignore(crate::update::parse_manifest(t))),
    ("update::parse_notes", |t| ignore(crate::update::parse_notes(t))),
    ("save_backup::parse_find", |t| ignore(crate::save_backup::parse_find(t))),
    ("save_backup::parse_backup", |t| ignore(crate::save_backup::parse_backup(t, t))),
    ("save_backup::parse_backup_folder", |t| ignore(crate::save_backup::parse_backup_folder(t, t))),
    ("cloud::parse_link", |t| ignore(crate::cloud::parse_link(t))),
    ("pairing::code::parse_scan", |t| ignore(crate::pairing::code::parse_scan(t))),
    ("diag_log::parse_android_line", |t| ignore(crate::diag_log::parse_android_line(t))),
    ("planner::parse_steam_release_date", |t| ignore(crate::planner::parse_steam_release_date(t))),
    ("events::chunk::parse_chunk_name", |t| ignore(crate::events::chunk::parse_chunk_name(t))),
    ("licence::read", |t| ignore(crate::licence::read(t, &[7; 32]))),
];

type ValueParser = (&'static str, fn(&Value));

const VALUE_PARSERS: &[ValueParser] = &[
    ("wishlist_import::parse_steam", |v| ignore(crate::wishlist_import::parse_steam(v))),
    ("wishlist_import::parse_steam_name", |v| ignore(crate::wishlist_import::parse_steam_name(v, "730"))),
    ("wishlist_import::parse_gog", |v| ignore(crate::wishlist_import::parse_gog(v))),
    ("wishlist_import::parse_gog_title", |v| ignore(crate::wishlist_import::parse_gog_title(v))),
    ("wishlist_import::parse_epic", |v| ignore(crate::wishlist_import::parse_epic(v))),
    ("wishlist_import::epic_elements_in", |v| ignore(crate::wishlist_import::epic_elements_in(v))),
    ("store_answer::itch_owned_keys", |v| ignore(crate::store_answer::itch_owned_keys(v))),
    ("itch::parse_profile", |v| ignore(crate::itch::parse_profile(v))),
    ("itch::parse_owned_keys", |v| ignore(crate::itch::parse_owned_keys(v))),
    ("xbox::parse_account", |v| ignore(crate::xbox::parse_account(v))),
    ("xbox::parse_titles", |v| ignore(crate::xbox::parse_titles(v))),
    ("xbox::parse_title_achievements", |v| ignore(crate::xbox::parse_title_achievements(v))),
    ("xbox::parse_minutes_batch", |v| ignore(crate::xbox::parse_minutes_batch(v))),
    ("achievements::parse_list", |v| ignore(crate::achievements::parse_list(v))),
    ("events::skew::decode", |v| ignore(crate::events::skew::decode(&["a", "appid", "name"], v))),
    ("events::lan::parse_hello", |v| ignore(crate::events::lan::parse_hello(v, &DeviceId::new("dme").unwrap()))),
];

type BytesParser = (&'static str, fn(&[u8]));

const BYTES_PARSERS: &[BytesParser] = &[
    ("data_io::decode_text then every import table", |b| {
        let text = crate::data_io::decode_text(b);
        ignore(crate::data_io::read_import_table(&text));
        ignore(crate::playnite::parse(&text));
        ignore(crate::library_import::infinite_backlog::parse(Lang::English, &text));
    }),
    ("events::chunk::open", |b| ignore(crate::events::chunk::open(&SyncKey::from_bytes([1; 32]), &DeviceId::new("dpeer").unwrap(), 1, 9, b))),
    ("sync_compat::open_about", |b| ignore(crate::sync_compat::open_about(&SyncKey::from_bytes([1; 32]), &DeviceId::new("dpeer").unwrap(), b))),
    ("steam_qr::parse_begin", |b| ignore(crate::steam_qr::parse_begin(Some(1), b))),
    ("update::read_signed_manifest", |b| ignore(crate::update::read_signed_manifest(b, b, None))),
];

#[test]
fn no_text_parser_panics_on_garbage() {
    let corpus = text_corpus();
    let mut failures = Vec::new();
    for (name, parse) in TEXT_PARSERS {
        failures.extend(panics(name, &corpus, |t| parse(t), |t| format!("{t:?}")));
    }
    assert_none(failures);
}

#[test]
fn no_parser_of_decoded_json_panics_on_garbage() {
    let corpus = value_corpus();
    let mut failures = Vec::new();
    for (name, parse) in VALUE_PARSERS {
        failures.extend(panics(name, &corpus, parse, |v| v.to_string()));
    }
    let texts: Vec<Value> = text_corpus().iter().filter_map(|t| serde_json::from_str(t).ok()).collect();
    for (name, parse) in VALUE_PARSERS {
        failures.extend(panics(name, &texts, parse, |v| v.to_string()));
    }
    assert_none(failures);
}

#[test]
fn no_parser_of_raw_bytes_panics_on_garbage_or_invalid_utf8() {
    let corpus = bytes_corpus();
    let mut failures = Vec::new();
    for (name, parse) in BYTES_PARSERS {
        failures.extend(panics(name, &corpus, |b| parse(b), |b| format!("{b:?}")));
    }
    assert_none(failures);
    assert_eq!(crate::data_io::decode_text(b"Name\n\xff\xfeHades\n").lines().count(), 2, "invalid UTF-8 is read, not refused");
}

#[test]
fn garbage_given_to_an_import_is_an_error_or_no_rows() {
    let mut rows = Vec::new();
    let garbage = text_corpus().into_iter().filter(|t| serde_json::from_str::<Value>(t).map_or(true, |v| !v.is_object() && !v.is_array()));
    for text in garbage {
        let checks: [(&str, Result<ParsedImport, String>); 3] = [
            ("playnite", crate::playnite::parse(&text)),
            ("faugus", crate::library_import::faugus::parse(Lang::English, &text)),
            ("rawg json", crate::library_import::rawg::parse(Lang::English, "games.json", &text)),
        ];
        let csv_with_names = text.to_lowercase().contains("name");
        for (name, parsed) in checks {
            if !no_rows(parsed) && !(name == "rawg json" && csv_with_names) {
                rows.push(format!("{name}: {:?}", text.chars().take(80).collect::<String>()));
            }
        }
    }
    assert!(rows.is_empty(), "rows read from garbage: {rows:#?}");
    assert!(crate::psn::parse_titles("{\"titles\": 5}").is_err() && crate::psn::parse_titles("").is_err());
    assert!(crate::ea::parse_owned("{\"data\": []}").is_err());
    assert!(crate::nintendo::parse_devices("[").is_err());
    assert!(crate::game_pass::parse_list("{").is_err());
    assert_eq!(crate::wishlist_import::parse_steam(&json!({"response": "private"})), Vec::<String>::new());
    assert_eq!(crate::wishlist_import::parse_gog(&json!({"wishlist": 5})), None);
    assert!(crate::wishlist_import::parse_epic(&json!({"data": null})).is_err());
    for garbage in ["", "{", "{}", "[]", "null", "{\"response\": {}}", "{\"response\": {\"games\": 5}}", "<html>"] {
        assert!(!matches!(crate::store_answer::steam_owned_games(garbage), Ok(crate::store_answer::SteamOwned::Games(_))), "{garbage}: garbage is never a library, not even an empty one");
        assert!(crate::store_answer::gog_library_page(garbage, 1).is_err(), "{garbage}");
        assert!(crate::store_answer::epic_library_page(garbage).is_err(), "{garbage}");
    }
}

#[test]
fn huge_answers_are_read_or_refused_without_a_panic() {
    let long = "a".repeat(50 * 1024 * 1024);
    let string = format!("\"{long}\"");
    let named = format!("{{\"response\":{{\"games\":[{{\"appid\":1,\"name\":\"{long}\"}}]}},\"titles\":[{{\"titleId\":\"x\",\"name\":\"{long}\"}}]}}");
    let many = format!("[{}0]", "0,".repeat(1_000_000));
    let many_games = format!("{{\"response\":{{\"items\":[{}{{}}]}}}}", "{\"appid\":7},".repeat(1_000_000));
    let mid = "a\n".repeat(2 * 1024 * 1024);
    let mut failures = Vec::new();
    let json_readers: [TextParser; 4] = [
        ("playnite::parse", |t| ignore(crate::playnite::parse(t))),
        ("store_answer::steam_owned_games", |t| ignore(crate::store_answer::steam_owned_games(t))),
        ("psn::parse_titles", |t| ignore(crate::psn::parse_titles(t))),
        ("ea::parse_owned", |t| ignore(crate::ea::parse_owned(t))),
    ];
    for (name, parse) in json_readers {
        failures.extend(panics(name, &[string.clone(), named.clone(), many.clone(), many_games.clone()], |t| parse(t), |t| format!("{} bytes", t.len())));
    }
    let text_readers: [TextParser; 3] = [
        ("installed::vdf::parse", |t| ignore(crate::installed::vdf::parse(t))),
        ("data_io::read_import_table", |t| ignore(crate::data_io::read_import_table(t))),
        ("steam_public::parse_games", |t| ignore(crate::steam_public::parse_games(200, false, t))),
    ];
    for (name, parse) in text_readers {
        failures.extend(panics(name, &[mid.clone(), format!("Name\n{}", &long[..4 * 1024 * 1024])], |t| parse(t), |t| format!("{} bytes", t.len())));
    }
    let value: Value = serde_json::from_str(&many_games).unwrap();
    assert_eq!(crate::wishlist_import::parse_steam(&value), ["7"], "a million copies of one appid are one wish");
    assert_none(failures);
}
