use super::*;
use serde_json::json;

fn name_kind(name: &str) -> Kind {
    classify(Store::Other, name, &StoreMeta::default(), &[]).kind
}

fn epic(cats: &[&str]) -> StoreMeta {
    StoreMeta { categories: cats.iter().map(|c| c.to_string()).collect(), ..Default::default() }
}

fn steam(t: &str) -> StoreMeta {
    StoreMeta { store_type: Some(t.into()), ..Default::default() }
}

#[test]
fn name_rules_table() {
    let cases = [
        ("DEATH STRANDING DIGITAL SOUNDTRACK", Kind::Soundtrack),
        ("Hades - Original Soundtrack", Kind::Soundtrack),
        ("Celeste OST", Kind::Soundtrack),
        ("HD Wallpaper", Kind::Media),
        ("Control Digital Artbook", Kind::Media),
        ("Wallpaper Engine", Kind::Tool),
        ("Unreal Engine", Kind::Engine),
        ("Unreal Engine Chaos", Kind::Engine),
        ("Unreal Engine 5.3", Kind::Engine),
        ("4.27-Chaos", Kind::Engine),
        ("5.3", Kind::Engine),
        ("Godot Engine", Kind::Engine),
        ("Valheim Dedicated Server", Kind::Tool),
        ("Source SDK Base 2013", Kind::Tool),
        ("Cyberpunk Season Pass", Kind::Dlc),
        ("Game X Pre-Order Bonus", Kind::Dlc),
        ("Game X Preorder Bonus", Kind::Dlc),
        ("Game X Character Pack", Kind::Dlc),
        ("Game X Costume Pack", Kind::Dlc),
        ("Game X Supporter Pack", Kind::Dlc),
        ("Game X Digital Deluxe Content", Kind::Dlc),
        ("Mortal Shell Tech Beta", Kind::OtherNongame),
        ("Some Game Demo", Kind::Demo),
        ("Some Game (Demo)", Kind::Demo),
    ];
    for (name, kind) in cases {
        assert_eq!(name_kind(name), kind, "{name}");
    }
}

#[test]
fn false_positive_guards_keep_real_games_as_games() {
    for name in [
        "THE FINALS PLAYTEST",
        "Battle Aces (Beta)",
        "Stormgate Open Beta Playtest",
        "ARC Raiders Playtest",
        "Content Warning",
        "Costume Quest",
        "Tools Up!",
        "Tool",
        "Prison Architect Editor",
        "Super Mario Maker Level",
        "Demolition Derby",
        "Demon's Souls",
        "Unreal Tournament",
        "Unreal Engine 5 Sample Project Game",
        "Ostrich Island",
        "Sound Shapes",
        "The Art of Fighting",
        "Book of Demons",
        "Beta Zone",
        "Dead Island Definitive Edition",
        "Hollow Knight: Silksong",
        "1.0 Racing",
    ] {
        assert_eq!(name_kind(name), Kind::Game, "{name}");
    }
}

#[test]
fn content_alone_needs_an_epic_add_on_category() {
    assert_eq!(classify(Store::Epic, "Death Stranding Content", &StoreMeta::default(), &[]).kind, Kind::Game);
    let v = classify(Store::Epic, "Death Stranding Content", &epic(&["addons", "applications"]), &[]);
    assert_eq!((v.kind, v.confidence, v.source), (Kind::Dlc, Confidence::High, Source::Store));
    assert_eq!(classify(Store::Epic, "Content Warning", &epic(&["games"]), &[]).kind, Kind::Game);
}

#[test]
fn epic_categories_decide_before_names() {
    let k = |name: &str, cats: &[&str]| classify(Store::Epic, name, &epic(cats), &[]).kind;
    assert_eq!(k("Any Title", &["games", "applications"]), Kind::Game);
    assert_eq!(k("Any Title", &["addons/durable"]), Kind::Dlc);
    assert_eq!(k("Any Title", &["digitalextras"]), Kind::Dlc);
    assert_eq!(k("Any Title", &["engines"]), Kind::Engine);
    assert_eq!(k("Any Title", &["software"]), Kind::Tool);
    assert_eq!(k("Any Title", &["editors", "applications"]), Kind::Tool);
    assert_eq!(k("Any Title", &["applications"]), Kind::Game, "applications alone says nothing");
    assert_eq!(k("Any Title", &["games", "addons"]), Kind::Dlc, "an add-on beats games");
    assert_eq!(k("DEATH STRANDING DIGITAL SOUNDTRACK", &["addons"]), Kind::Soundtrack, "the name sharpens an add-on");
    assert_eq!(k("Game X Tech Beta", &["games"]), Kind::OtherNongame, "a tech test is not a game even in the games category");
    let with_base = StoreMeta { parent: Some("Death Stranding".into()), ..Default::default() };
    assert_eq!(classify(Store::Epic, "Anything", &with_base, &[]).kind, Kind::Dlc);
}

#[test]
fn steam_types_map_to_kinds() {
    let k = |t: &str, name: &str| classify(Store::Steam, name, &steam(t), &[]).kind;
    assert_eq!(k("game", "Hades"), Kind::Game);
    assert_eq!(k("dlc", "Hades Pack"), Kind::Dlc);
    assert_eq!(k("music", "Hades OST"), Kind::Soundtrack);
    assert_eq!(k("music", "Hades Songs"), Kind::Soundtrack);
    assert_eq!(k("demo", "Hades"), Kind::Demo);
    assert_eq!(k("video", "Making Games"), Kind::Media);
    assert_eq!(k("application", "Some App"), Kind::Tool);
    assert_eq!(k("tool", "Some Tool"), Kind::Tool);
    assert_eq!(k("advertising", "Ad"), Kind::OtherNongame);
    assert_eq!(k("mystery", "Hades"), Kind::Game, "an unknown type decides nothing");
    assert_eq!(k("game", "THE FINALS PLAYTEST"), Kind::Game);
}

#[test]
fn steam_software_genres_make_a_tool_only_when_all_are_software() {
    let g = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let v = |genres: &[&str]| classify(Store::Steam, "Some App", &steam("game"), &g(genres));
    assert_eq!(v(&["Utilities", "Animation & Modeling"]).kind, Kind::Tool);
    assert_eq!(v(&["Utilities", "Action"]).kind, Kind::Game);
    assert_eq!(v(&[]).kind, Kind::Game);
    assert_eq!(classify(Store::Gog, "Some App", &StoreMeta::default(), &g(&["Utilities"])).kind, Kind::Game);
}

#[test]
fn gog_and_itch_use_their_own_types() {
    assert_eq!(classify(Store::Gog, "A Film", &gog_meta(&json!({"isMovie": true})), &[]).kind, Kind::Media);
    assert_eq!(classify(Store::Gog, "Thing", &gog_meta(&json!({"isGame": false})), &[]).kind, Kind::OtherNongame);
    assert_eq!(classify(Store::Gog, "Witcher", &gog_meta(&json!({"isGame": true})), &[]).kind, Kind::Game);
    assert_eq!(classify(Store::Gog, "Witcher", &gog_meta(&json!({})), &[]).kind, Kind::Game);
    for (class, kind) in [("game", Kind::Game), ("tool", Kind::Tool), ("assets", Kind::OtherNongame), ("soundtrack", Kind::Soundtrack), ("book", Kind::Media), ("other", Kind::Game)] {
        assert_eq!(classify(Store::Itch, "X", &itch_meta(&json!({"classification": class})), &[]).kind, kind, "{class}");
    }
}

#[test]
fn metadata_parsers_are_defensive() {
    assert_eq!(steam_meta(&json!({"type": " DLC "})).store_type.as_deref(), Some("dlc"));
    assert!(steam_meta(&json!({"type": 5})).is_empty());
    let m = epic_meta(&json!({"categories": [{"path": "Addons/Durable"}, {"nope": 1}], "mainGameItem": {"id": "x", "title": "Base"}}));
    assert_eq!((m.categories.clone(), m.parent.as_deref()), (vec!["addons/durable".to_string()], Some("base")));
    assert!(epic_meta(&json!({"mainGameItem": null, "categories": "bad"})).is_empty());
    let round = StoreMeta::from_json(&m.to_json());
    assert_eq!(round, m);
    assert!(StoreMeta::from_json("not json").is_empty());
}

fn real_library() -> Vec<(&'static str, &'static str, StoreMeta)> {
    vec![
        ("epic:ds", "Death Stranding", epic(&["games", "applications"])),
        ("epic:dsc", "Death Stranding Content", epic(&["addons"])),
        ("epic:dss", "DEATH STRANDING DIGITAL SOUNDTRACK", epic(&["addons"])),
        ("epic:hdw", "HD Wallpaper", StoreMeta::default()),
        ("epic:msb", "Mortal Shell Tech Beta", epic(&["games"])),
        ("epic:ms", "Mortal Shell", epic(&["games"])),
        ("epic:ue427", "4.27-Chaos", StoreMeta::default()),
        ("epic:ue", "Unreal Engine", epic(&["engines"])),
        ("epic:uec", "Unreal Engine Chaos", StoreMeta::default()),
        ("431960", "Wallpaper Engine", steam("game")),
        ("1", "THE FINALS PLAYTEST", steam("game")),
        ("2", "Battle Aces (Beta)", steam("game")),
        ("3", "Stormgate Open Beta Playtest", steam("game")),
        ("4", "ARC Raiders Playtest", steam("game")),
        ("5", "Hades", steam("game")),
        ("6", "Hades II Demo", steam("demo")),
        ("gog:1", "The Witcher 3", gog_meta(&json!({"isGame": true}))),
    ]
}

fn run(lib: &[(&str, &str, StoreMeta)]) -> Vec<Verdict> {
    let items: Vec<KindIn> = lib.iter().map(|(a, n, m)| KindIn { appid: a, name: n, meta: m, genres: &[] }).collect();
    classify_library(&items)
}

#[test]
fn the_real_library_hides_exactly_the_non_games() {
    let lib = real_library();
    let hidden: Vec<&str> = lib.iter().zip(run(&lib)).filter(|(_, v)| v.kind.hidden_by_default()).map(|((a, ..), _)| *a).collect();
    assert_eq!(hidden, ["epic:dsc", "epic:dss", "epic:hdw", "epic:msb", "epic:ue427", "epic:ue", "epic:uec", "431960"]);
    let demo = run(&lib)[lib.iter().position(|e| e.0 == "6").unwrap()].clone();
    assert_eq!((demo.kind, demo.kind.hidden_by_default()), (Kind::Demo, false));
}

#[test]
fn an_add_on_without_metadata_is_found_by_its_parent_name() {
    let mut lib = real_library();
    lib[1].2 = StoreMeta::default();
    let v = run(&lib);
    assert_eq!((v[1].kind, v[1].source), (Kind::Dlc, Source::Library));
    lib.remove(0);
    assert_eq!(run(&lib)[0].kind, Kind::Game, "no owned parent, so nothing says it is an add-on");
}

#[test]
fn parents_and_include_labels() {
    let lib = real_library();
    let items: Vec<KindIn> = lib.iter().map(|(a, n, m)| KindIn { appid: a, name: n, meta: m, genres: &[] }).collect();
    let verdicts = classify_library(&items);
    let p = parents(&items, &verdicts);
    assert_eq!((p[1], p[2]), (Some(0), Some(0)));
    assert_eq!(p[0], None);
    assert_eq!(p[4], Some(5), "Mortal Shell Tech Beta belongs to Mortal Shell");
    assert_eq!(p[3], None);
    assert_eq!(child_label("Death Stranding", "Death Stranding Content"), "Content");
    assert_eq!(child_label("Death Stranding", "DEATH STRANDING DIGITAL SOUNDTRACK"), "Digital Soundtrack");
}

#[test]
fn the_longest_owned_game_name_is_the_parent() {
    let m = StoreMeta::default();
    let items = [
        KindIn { appid: "1", name: "Death", meta: &m, genres: &[] },
        KindIn { appid: "2", name: "Death Stranding", meta: &m, genres: &[] },
        KindIn { appid: "3", name: "Death Stranding Soundtrack", meta: &m, genres: &[] },
    ];
    let v = classify_library(&items);
    assert_eq!(parents(&items, &v)[2], Some(1));
}

#[test]
fn the_persons_choice_always_wins() {
    let e = effective(Kind::Soundtrack, "Soundtrack", Some(Choice::Game));
    assert_eq!((e.kind, e.hidden, e.by_user), (Kind::Game, false, true));
    let e = effective(Kind::Game, "", Some(Choice::NotGame));
    assert_eq!((e.kind, e.hidden, e.by_user, e.reason.as_str()), (Kind::OtherNongame, true, true, "Marked by you"));
    let e = effective(Kind::Dlc, "DLC", Some(Choice::NotGame));
    assert_eq!((e.kind, e.reason.as_str()), (Kind::Dlc, "DLC"));
    let e = effective(Kind::Tool, "Tool", None);
    assert_eq!((e.hidden, e.by_user), (true, false));
    let e = effective(Kind::Demo, "Demo", None);
    assert_eq!((e.hidden, e.kind), (false, Kind::Demo));
    assert_eq!(Kind::from_key("nonsense"), Kind::Game);
    for k in Kind::ALL {
        assert_eq!(Kind::from_key(k.key()), k);
    }
    assert_eq!(Choice::from_key("not_game"), Some(Choice::NotGame));
    assert_eq!(Choice::from_key("x"), None);
}

#[test]
fn a_group_counts_as_a_game_unless_every_copy_is_a_not_game() {
    assert!(group_counts_as_game([Kind::Game, Kind::Soundtrack]));
    assert!(group_counts_as_game([Kind::Soundtrack, Kind::Demo]));
    assert!(group_counts_as_game([] as [Kind; 0]));
    assert!(!group_counts_as_game([Kind::Soundtrack, Kind::Dlc]));
    assert!(!group_counts_as_game([Kind::Tool]));
}

#[test]
fn a_users_game_call_on_one_copy_keeps_the_group_a_game() {
    let kinds = |choice| [effective(Kind::Soundtrack, "", choice).kind, effective(Kind::Dlc, "", None).kind];
    assert!(!group_counts_as_game(kinds(None)));
    assert!(group_counts_as_game(kinds(Some(Choice::Game))));
    let hidden = |choice| [effective(Kind::Soundtrack, "", choice).hidden, effective(Kind::Dlc, "", None).hidden];
    assert!(group_has_visible_copy(hidden(Some(Choice::Game))));
    assert!(!group_has_visible_copy(hidden(Some(Choice::NotGame))));
}

fn kinds_of(names: &[&str]) -> Vec<Kind> {
    let m = StoreMeta::default();
    let items: Vec<KindIn> = names.iter().map(|n| KindIn { appid: "local:x", name: n, meta: &m, genres: &[] }).collect();
    classify_library(&items).into_iter().map(|v| v.kind).collect()
}

#[test]
fn a_numbered_sequel_is_never_an_add_on() {
    for (base, sequel) in [("Portal", "Portal 2"), ("Borderlands", "Borderlands 2"), ("Cyberpunk", "Cyberpunk 2077"), ("Final Fantasy", "Final Fantasy VII"), ("Hades", "Hades II"), ("Doom", "Doom 3 4")] {
        assert_eq!(kinds_of(&[base, sequel]), [Kind::Game, Kind::Game], "{sequel}");
    }
}

#[test]
fn add_on_words_after_a_game_name_still_make_an_add_on() {
    for tail in ["Content", "Bonus Pack 2", "Expansion", "Season Pass", "DLC 3", "Soundtrack", "Deluxe Upgrade", "Bundle"] {
        let name = format!("Portal {tail}");
        assert_ne!(kinds_of(&["Portal", &name])[1], Kind::Game, "{name}");
    }
    assert_eq!(kinds_of(&["Portal", "Portal 2", "Portal 2 DLC"]), [Kind::Game, Kind::Game, Kind::Dlc]);
}

#[test]
fn a_stores_game_verdict_beats_title_like_name_rules() {
    assert_eq!(classify(Store::Steam, "DLC Quest", &steam("game"), &[]).kind, Kind::Game);
    assert_eq!(classify(Store::Steam, "The Making of Karateka", &steam("game"), &[]).kind, Kind::Game);
    assert_eq!(classify(Store::Steam, "Demolition Demo Derby", &steam("game"), &[]).kind, Kind::Game);
    assert_eq!(classify(Store::Steam, "Season Pass Simulator", &steam("game"), &[]).kind, Kind::Game);
    assert_eq!(name_kind("DLC Quest"), Kind::Dlc, "without a store verdict the name still decides");
    assert_eq!(classify(Store::Steam, "Wallpaper Engine", &steam("game"), &[]).kind, Kind::Tool, "tool-like names still catch store-labelled apps");
}

#[test]
fn education_alone_does_not_make_a_steam_game_a_tool() {
    let g = vec!["Education".to_string()];
    assert_eq!(classify(Store::Steam, "Typing Hero", &steam("game"), &g).kind, Kind::Game);
}

#[test]
fn an_untitled_epic_main_game_item_does_not_make_a_base_game_an_add_on() {
    let meta = epic_meta(&json!({"categories": [{"path": "games"}], "mainGameItem": {"id": "x"}}));
    assert_eq!(classify(Store::Epic, "Base", &meta, &[]).kind, Kind::Game);
    let meta = epic_meta(&json!({"categories": [{"path": "addons"}], "mainGameItem": {"id": "x"}}));
    assert_eq!(classify(Store::Epic, "Base", &meta, &[]).kind, Kind::Dlc);
}

#[test]
fn child_label_keeps_every_word_when_the_parent_is_not_a_name_prefix() {
    assert_eq!(child_label("Hades", "Original Soundtrack"), "Original Soundtrack");
    assert_eq!(child_label("Death Stranding", "Death Stranding Content"), "Content");
}
