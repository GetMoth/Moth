use std::path::PathBuf;

use super::*;
use crate::repo::{self, OwnedGame};

const STEAM_ID: &str = "76561190000000001";

struct Lib {
    dir: PathBuf,
    conn: Connection,
}

fn epic(cats: &[&str]) -> StoreMeta {
    StoreMeta { categories: cats.iter().map(|c| c.to_string()).collect(), ..Default::default() }
}

/// Nenad's real names: what must be hidden and what must stay.
const LIBRARY: [(&str, &str); 17] = [
    ("1091500", "Cyberpunk 2077"),
    ("431960", "Wallpaper Engine"),
    ("2073850", "THE FINALS PLAYTEST"),
    ("2390000", "Battle Aces (Beta)"),
    ("2012380", "Stormgate Open Beta Playtest"),
    ("2390010", "ARC Raiders Playtest"),
    ("1145360", "Hades"),
    ("2000001", "Hades II Demo"),
    ("epic:ds", "Death Stranding"),
    ("epic:dsc", "Death Stranding Content"),
    ("epic:dss", "DEATH STRANDING DIGITAL SOUNDTRACK"),
    ("epic:hdw", "HD Wallpaper"),
    ("epic:ms", "Mortal Shell"),
    ("epic:msb", "Mortal Shell Tech Beta"),
    ("epic:ue427", "4.27-Chaos"),
    ("epic:ue", "Unreal Engine"),
    ("epic:uec", "Unreal Engine Chaos"),
];

const HIDDEN: [&str; 8] = ["431960", "epic:dsc", "epic:dss", "epic:hdw", "epic:msb", "epic:ue427", "epic:ue", "epic:uec"];

fn lib() -> Lib {
    let dir = std::env::temp_dir().join(format!("moth-kinds-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let conn = crate::db::open(&dir.join("moth.sqlite3")).unwrap();
    let uuid = repo::current_user(&conn).unwrap();
    conn.execute("INSERT OR IGNORE INTO linked_accounts (uuid, platform, external_id) VALUES (?1, 'steam', ?2)", params![uuid, STEAM_ID]).unwrap();
    let games = LIBRARY.iter().map(|(a, n)| (a.to_string(), OwnedGame { name: n.to_string(), playtime_minutes: 0, installed: None })).collect();
    repo::replace_owned_games(&conn, STEAM_ID, &games).unwrap();
    Lib { dir, conn }
}

fn steam_types(dir: &std::path::Path) {
    let entry = |t: &str| serde_json::json!({"genres": [], "fetched_at": "2026-10-14", "type": t});
    let doc = serde_json::json!({"431960": entry("game"), "2073850": entry("game"), "2390000": entry("game"), "2012380": entry("game"), "2390010": entry("game"), "1145360": entry("game"), "2000001": entry("demo"), "1091500": entry("game")});
    crate::json_io::write_json(&dir.join("genres.json"), &doc).unwrap();
}

fn epic_metas() -> HashMap<String, StoreMeta> {
    [("epic:ds", epic(&["games", "applications"])), ("epic:dsc", epic(&["addons"])), ("epic:dss", epic(&["addons"])), ("epic:ms", epic(&["games"])), ("epic:msb", epic(&["games"])), ("epic:ue", epic(&["engines"]))]
        .into_iter()
        .map(|(a, m)| (a.to_string(), m))
        .collect()
}

fn prefs(l: &Lib) -> Prefs {
    repo::load_prefs(&l.conn, &repo::current_user(&l.conn).unwrap()).unwrap()
}

fn hidden(l: &Lib) -> Vec<String> {
    let mut ids: Vec<String> = states(&l.conn, &prefs(l), &HashMap::new()).unwrap().into_iter().filter(|(_, s)| s.effective.hidden).map(|(a, _)| a).collect();
    ids.sort();
    ids
}

fn sorted(ids: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    v.sort();
    v
}

#[test]
fn the_real_library_hides_exactly_the_non_games_and_keeps_playtests_betas_and_demos() {
    let l = lib();
    steam_types(&l.dir);
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    assert_eq!(hidden(&l), sorted(&HIDDEN));
    let rows = load_rows(&l.conn).unwrap();
    assert_eq!(rows["2000001"].kind, Kind::Demo, "a demo stays visible, labelled");
    for kept in ["2073850", "2390000", "2012380", "2390010", "1145360", "epic:ds", "epic:ms"] {
        assert_eq!(rows[kept].kind, Kind::Game, "{kept}");
    }
    assert_eq!(rows["epic:msb"].reason, "Tech test");
    assert_eq!(rows["epic:dss"].kind, Kind::Soundtrack);
    assert_eq!(rows["epic:ue"].kind, Kind::Engine);
}

#[test]
fn nothing_is_deleted_and_cards_carry_the_verdict() {
    let l = lib();
    steam_types(&l.dir);
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    assert_eq!(repo::load_owned_games(&l.conn, STEAM_ID).unwrap().len(), LIBRARY.len());
    let world = crate::library::World::load(&l.conn, &l.dir).unwrap();
    let card = |a: &str| world.card(a).unwrap();
    assert!(card("epic:dss").not_game && card("epic:dss").kind_label == "Soundtrack");
    assert!(!card("2000001").not_game && card("2000001").kind_label == "Demo");
    assert!(!card("epic:ds").not_game && card("epic:ds").kind_label.is_empty());
    assert_eq!(card("epic:ds").kind_includes, ["Content", "Digital Soundtrack"], "the add-ons are listed on the game");
    assert_eq!(card("epic:ms").kind_includes, ["Tech Beta"]);
}

#[test]
fn the_first_start_classifies_offline_from_names_alone() {
    let l = lib();
    steam_types(&l.dir);
    crate::game_kinds::ensure(&l.conn, &l.dir).unwrap();
    let rows = load_rows(&l.conn).unwrap();
    assert_eq!(rows.len(), LIBRARY.len());
    assert_eq!(rows["epic:dsc"].kind, Kind::Dlc, "Content is found through the owned game's name");
    assert_eq!(hidden(&l), sorted(&HIDDEN));
    let before = rows["epic:dsc"].kind;
    ensure(&l.conn, &l.dir).unwrap();
    assert_eq!(load_rows(&l.conn).unwrap()["epic:dsc"].kind, before);
}

#[test]
fn the_persons_call_wins_over_the_classifier_and_survives_reclassifying() {
    let l = lib();
    steam_types(&l.dir);
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    let user = repo::current_user(&l.conn).unwrap();
    let mut p = prefs(&l);
    crate::library_ops::set_kind_choice(&mut p, &["epic:dss".to_string()], Some(Choice::Game));
    crate::library_ops::set_kind_choice(&mut p, &["1145360".to_string()], Some(Choice::NotGame));
    repo::save_prefs(&l.conn, &user, &p).unwrap();
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    reclassify(&l.conn, &l.dir, &HashMap::new()).unwrap();
    let mut want = HIDDEN.to_vec();
    want.retain(|a| *a != "epic:dss");
    want.push("1145360");
    assert_eq!(hidden(&l), sorted(&want));
    let s = states(&l.conn, &prefs(&l), &HashMap::new()).unwrap();
    assert_eq!((s["epic:dss"].effective.by_user, s["epic:dss"].effective.kind), (true, Kind::Game));
    assert_eq!(s["1145360"].effective.reason, "Marked by you");
    let world = crate::library::World::load(&l.conn, &l.dir).unwrap();
    assert!(world.card("1145360").unwrap().kind_by_user);
}

#[test]
fn undo_puts_the_old_call_back() {
    let mut l = lib();
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    let user = repo::current_user(&l.conn).unwrap();
    let before = prefs(&l);
    let mut after = before.clone();
    crate::library_ops::set_kind_choice(&mut after, &["epic:dsc".to_string()], Some(Choice::Game));
    repo::save_prefs(&l.conn, &user, &after).unwrap();
    assert!(!hidden(&l).contains(&"epic:dsc".to_string()));
    let entry = crate::undo::UndoEntry::Prefs { uuid: user, before: Box::new(before), after: Box::new(after) };
    crate::undo::apply(&mut l.conn, entry).unwrap();
    assert!(hidden(&l).contains(&"epic:dsc".to_string()));
    assert!(prefs(&l).kind_choice.is_empty());
}

#[test]
fn news_is_announced_once_and_never_for_what_the_person_decided() {
    let l = lib();
    steam_types(&l.dir);
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    let user = repo::current_user(&l.conn).unwrap();
    let mut p = prefs(&l);
    p.kind_choice.insert("epic:ue".into(), "not_game".into());
    repo::save_prefs(&l.conn, &user, &p).unwrap();
    assert_eq!(announce(&l.conn, &prefs(&l)).unwrap(), HIDDEN.len() as u32 - 1);
    assert_eq!(announce(&l.conn, &prefs(&l)).unwrap(), 0);
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    assert_eq!(announce(&l.conn, &prefs(&l)).unwrap(), 0, "an unchanged verdict is not news again");
}

#[test]
fn a_late_store_answer_that_turns_a_game_into_dlc_is_news() {
    let l = lib();
    reclassify(&l.conn, &l.dir, &HashMap::new()).unwrap();
    announce(&l.conn, &prefs(&l)).unwrap();
    crate::json_io::write_json(&l.dir.join("genres.json"), &serde_json::json!({"1091500": {"genres": [], "type": "dlc"}})).unwrap();
    reclassify(&l.conn, &l.dir, &HashMap::new()).unwrap();
    assert_eq!(announce(&l.conn, &prefs(&l)).unwrap(), 1);
    assert!(hidden(&l).contains(&"1091500".to_string()));
}

#[test]
fn stored_store_metadata_survives_an_offline_reclassify() {
    let l = lib();
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    reclassify(&l.conn, &l.dir, &HashMap::new()).unwrap();
    assert_eq!(load_rows(&l.conn).unwrap()["epic:dsc"].meta, epic(&["addons"]));
}

#[test]
fn hand_added_games_are_never_classified_but_can_still_be_marked() {
    let l = lib();
    repo::insert_local_game(&l.conn, "local:demo-derby", "Demo Derby Soundtrack Edition").unwrap();
    reclassify(&l.conn, &l.dir, &HashMap::new()).unwrap();
    assert!(!load_rows(&l.conn).unwrap().contains_key("local:demo-derby"));
    let user = repo::current_user(&l.conn).unwrap();
    let mut p = prefs(&l);
    p.kind_choice.insert("local:demo-derby".into(), "not_game".into());
    repo::save_prefs(&l.conn, &user, &p).unwrap();
    assert!(hidden(&l).contains(&"local:demo-derby".to_string()));
}

#[test]
fn counts_are_games_only_in_library_and_settings() {
    let l = lib();
    steam_types(&l.dir);
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    let world = crate::library::World::load(&l.conn, &l.dir).unwrap();
    let view = crate::library::library_view(&world);
    let games = (LIBRARY.len() - HIDDEN.len()) as u32;
    assert_eq!((view.total, view.title.clone()), (games, format!("{games} games")));
    let facet = |k: &str| view.filters.statuses.iter().find(|s| s.key == k).map(|s| (s.count, s.label.clone())).unwrap();
    assert_eq!(facet("all").0, games);
    assert_eq!(facet("notgame"), (HIDDEN.len() as u32, "Not games".to_string()));
    let tile = view.tiles.iter().find(|t| t.appid == "epic:dss").unwrap();
    assert_eq!((tile.not_game, tile.filter_keys.clone(), tile.badge_label.as_str()), (true, vec!["notgame".to_string()], "Soundtrack"));
    let demo = view.tiles.iter().find(|t| t.appid == "2000001").unwrap();
    assert!(!demo.not_game && demo.filter_keys.contains(&"all".to_string()) && demo.sub.starts_with("Demo"));
    let (stores, _) = crate::settings::store_inputs(&l.conn, &world, &l.dir, &l.dir).unwrap();
    let count = |id: &str| stores.iter().find(|s| s.id == id).unwrap().games;
    assert_eq!((count("steam"), count("epic")), (7, 2), "Settings counts games per store");
}

#[test]
fn tonight_up_next_and_pick_candidates_skip_not_games() {
    let l = lib();
    steam_types(&l.dir);
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    let user = repo::current_user(&l.conn).unwrap();
    let mut p = prefs(&l);
    p.selected = vec!["epic:dss".into(), "1145360".into()];
    p.endless = vec!["431960".into()];
    repo::save_prefs(&l.conn, &user, &p).unwrap();
    let view = crate::tonight::build_view(&l.conn, &l.dir).unwrap();
    let json = serde_json::to_string(&view).unwrap();
    for gone in ["epic:dss", "431960"] {
        assert!(!json.contains(gone), "{gone} should not reach Tonight");
    }
    assert!(json.contains("1145360"));
    let world = crate::library::World::load(&l.conn, &l.dir).unwrap();
    assert!(!queued_ids(&p.selected, &world).contains(&"epic:dss".to_string()));
    let library = crate::library::library_view(&world);
    assert_eq!(library.tiles.iter().find(|t| t.appid == "1145360").unwrap().up_next, Some(1), "Up next counts only games");
    let mut world = crate::library::World::load(&l.conn, &l.dir).unwrap();
    world.cards.iter_mut().filter(|c| c.appid == "1145360").for_each(|c| c.ownership = "wishlist".into());
    assert!(!queued_ids(&p.selected, &world).contains(&"1145360".to_string()), "a wishlist game is not owned, so it is never on Up next");
    assert_eq!(crate::library::library_view(&world).tiles.iter().find(|t| t.appid == "1145360").unwrap().up_next, None);
}

#[test]
fn year_ignores_not_game_sessions_but_keeps_them_stored() {
    let l = lib();
    steam_types(&l.dir);
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    let now = chrono::Local::now();
    for (appid, ago) in [("1145360", 300), ("431960", 200), ("epic:dss", 100)] {
        let start = (now - chrono::Duration::minutes(ago)).to_rfc3339();
        let new = repo::NewSession { appid, start: &start, end: &start, minutes: 30.0, source: Some("manual"), edited: false, kind: repo::KIND_MANUAL, device: None };
        repo::append_session(&l.conn, &new).unwrap();
    }
    let v = crate::year::build_view(&l.conn, &l.dir, moth_core::year_view::YearQuery::default()).unwrap();
    assert_eq!(v.card.stats[2].value, "1", "one game played");
    assert_eq!(v.card.stats[1].value, "1", "one counted session");
    assert_eq!(repo::load_sessions(&l.conn).unwrap().len(), 3, "the other sessions are still stored");
}

#[test]
fn the_card_details_show_the_kind_and_the_way_back() {
    let l = lib();
    reclassify(&l.conn, &l.dir, &epic_metas()).unwrap();
    let world = crate::library::World::load(&l.conn, &l.dir).unwrap();
    let kind = crate::library::card_view(&world, "epic:dss").unwrap().details.kind.unwrap();
    assert_eq!((kind.label.as_str(), kind.actions[0].label.as_str()), ("Soundtrack", "This is a game"));
    let parent = crate::library::card_view(&world, "epic:ds").unwrap().details.kind.unwrap();
    assert_eq!(parent.includes.as_deref(), Some("Includes: Content, Digital Soundtrack"));
    assert_eq!(parent.actions[0].choice.as_deref(), Some("not_game"));
}

#[test]
fn bulk_actions_set_a_call_for_every_selected_game_as_one_step() {
    let w = crate::library::World::load(&lib().conn, &std::env::temp_dir()).unwrap();
    let mut prefs = Prefs::default();
    let ids = vec!["1145360".to_string(), "431960".to_string()];
    let toast = crate::library_commands::apply_bulk(&w, &mut prefs, &ids, &crate::library_commands::BulkAction::NotGame).unwrap();
    assert_eq!((prefs.kind_choice.len(), toast.as_str()), (2, "2 games no longer counted as games."));
    crate::library_commands::apply_bulk(&w, &mut prefs, &ids, &crate::library_commands::BulkAction::IsGame).unwrap();
    assert!(prefs.kind_choice.values().all(|v| v == "game"));
}

#[test]
fn the_choice_is_part_of_a_backup_and_stored_with_the_prefs() {
    let l = lib();
    let user = repo::current_user(&l.conn).unwrap();
    let mut p = prefs(&l);
    p.kind_choice.insert("epic:dss".into(), "game".into());
    repo::save_prefs(&l.conn, &user, &p).unwrap();
    assert_eq!(prefs(&l).kind_choice["epic:dss"], "game");
    let merged = crate::backup::merge_prefs(&Prefs::default(), &p);
    assert_eq!(merged.prefs.kind_choice["epic:dss"], "game");
}

/// Two store copies of one title named alike (so they group), classified as the given kinds.
pub(crate) fn mixed_group(conn: &rusqlite::Connection, kinds: [&str; 2]) {
    crate::repo::insert_local_game(conn, "1145360", "Hades").unwrap();
    crate::repo::insert_local_game(conn, "gog:9", "Hades").unwrap();
    for (appid, kind) in ["1145360", "gog:9"].into_iter().zip(kinds) {
        conn.execute(
            "INSERT INTO game_kinds (appid, kind, reason, source, confidence, decided_at) VALUES (?1, ?2, '', 'classifier', 'high', '2026-10-14')",
            rusqlite::params![appid, kind],
        )
        .unwrap();
    }
}

fn queued_ids(selected: &[String], world: &crate::library::World) -> Vec<String> {
    let groups = crate::library::build_groups(&world.cards, &Default::default());
    moth_core::world::queued_games(selected, &groups, &world.cards).into_iter().map(|(_, a)| a).collect()
}
