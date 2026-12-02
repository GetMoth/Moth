//! Recorded-answer fixtures for the store and console parsers that were only tested against inline
//! samples (register item C12): Steam QR sign-in, Steam's public profile, Xbox Live (Microsoft sign-in,
//! XSTS, title history, minutes, achievements), the Xbox profile, PlayStation, Nintendo, Epic and GOG
//! play time, and the itch.io profile. Steam's owned games, GOG's and Epic's library pages, itch.io's
//! owned keys, the EA app and Game Pass already have theirs (`store_answer.rs`, `ea.rs`, `game_pass.rs`).
//!
//! Each file in `testdata/` is built by hand in the shape the parser expects, with the fields the real
//! service sends around it as documented in the parser's comments, so a parser that starts to depend on
//! one of those neighbours, or chokes on it, shows up here. Every id, name and token is made up (`fixture`,
//! `golden`, `0000…`); none comes from a real account. The Steam QR answers are protobuf, written by a
//! few lines of Python that encode the fields named in `steam_qr.rs` (see each test).

use std::collections::{HashMap, HashSet};

use moth_core::i18n::Lang;
use serde_json::Value;

fn json(text: &str) -> Value {
    serde_json::from_str(text).expect("the fixture is JSON")
}

// ---- Steam QR sign-in (IAuthenticationService, protobuf bodies) ----

/// Two fake JWTs (`alg: none`, signature `fixture-not-a-signature`) for SteamID 76561190000000001.
const FAKE_REFRESH_EXPIRES: i64 = 1_900_000_000;
const FAKE_ACCESS_EXPIRES: i64 = 1_764_100_000;

/// `BeginAuthSessionViaQR`: client_id (1), challenge_url (2), request_id (3, 16 bytes 0..15),
/// interval (4, float 5.0), version (5) and allowed_confirmations (6, a nested message), the last two
/// unread.
#[test]
fn steam_qr_begin_reads_the_challenge_request_and_poll_interval() {
    use moth_core::steam_qr::{parse_begin, ERESULT_OK};
    let body = include_bytes!("../testdata/steam_qr_begin.bin");
    let begun = parse_begin(Some(ERESULT_OK), body).expect("a usable start");
    assert_eq!(begun.client_id, 1_234_567_890_123);
    assert_eq!(begun.challenge_url, "https://s.team/q/1/1234567890123");
    assert_eq!(begun.request_id, (0u8..16).collect::<Vec<_>>());
    assert_eq!(begun.poll_ms, 5000);
    assert_eq!(parse_begin(Some(15), body), None, "AccessDenied in the header: no sign-in, whatever the body");
    assert_eq!(parse_begin(Some(ERESULT_OK), &body[..body.len() - 3]), None, "a cut-off body is not read");
}

/// `PollAuthSessionStatus` while waiting (new_client_id 1, new_challenge_url 2, had_remote_interaction 5)
/// and once approved (refresh_token 3, access_token 4, account_name 6).
#[test]
fn steam_qr_polls_read_as_pending_then_approved_with_tokens_whose_claims_read() {
    use moth_core::steam_qr::{claims, poll_answer, PollAnswer, ERESULT_OK};
    let pending = poll_answer(200, Some(ERESULT_OK), include_bytes!("../testdata/steam_qr_poll_pending.bin"));
    assert_eq!(pending, PollAnswer::Pending { new_client_id: Some(1_234_567_890_124), new_challenge_url: Some("https://s.team/q/1/1234567890124".into()), scanned: true });

    let PollAnswer::Approved { refresh_token, access_token, account_name } = poll_answer(200, Some(ERESULT_OK), include_bytes!("../testdata/steam_qr_poll_approved.bin")) else {
        panic!("approved")
    };
    assert_eq!(account_name.as_deref(), Some("golden_fixture"));
    let refresh = claims(&refresh_token).expect("the refresh token's claims");
    assert_eq!((refresh.steam_id.as_str(), refresh.expires), ("76561190000000001", FAKE_REFRESH_EXPIRES));
    assert_eq!(claims(&access_token.unwrap()).map(|c| c.expires), Some(FAKE_ACCESS_EXPIRES));
    assert_eq!(poll_answer(200, Some(27), include_bytes!("../testdata/steam_qr_poll_pending.bin")), PollAnswer::Expired);
    assert_eq!(poll_answer(503, Some(ERESULT_OK), include_bytes!("../testdata/steam_qr_poll_approved.bin")), PollAnswer::Unavailable);
}

/// `GenerateAccessTokenForApp` with renewal: access_token (1) and refresh_token (2).
#[test]
fn steam_qr_access_token_answer_reads_both_tokens() {
    use moth_core::steam_qr::{claims, minted, Minted, ERESULT_OK};
    let body = include_bytes!("../testdata/steam_qr_access_token.bin");
    let Minted::Fresh { access_token, refresh_token } = minted(200, Some(ERESULT_OK), body) else { panic!("fresh tokens") };
    assert_eq!(claims(&access_token).map(|c| c.expires), Some(FAKE_ACCESS_EXPIRES));
    assert_eq!(refresh_token.as_deref().and_then(claims).map(|c| c.expires), Some(FAKE_REFRESH_EXPIRES));
    assert_eq!(minted(401, Some(ERESULT_OK), body), Minted::Gone);
    assert_eq!(minted(200, Some(26), body), Minted::Gone, "Revoked");
}

// ---- Steam public profile (no key, no sign-in) ----

#[test]
fn steam_public_profile_and_games_xml_read_the_account_and_hours() {
    use moth_core::steam_public::{parse_games, parse_profile_xml, Games, PublicGame};
    let profile = parse_profile_xml(include_str!("../testdata/steam_profile.xml")).unwrap();
    assert_eq!((profile.steam_id.as_str(), profile.name.as_deref()), ("76561190000000001", Some("Golden & Fixture")));
    let Games::List(list) = parse_games(200, false, include_str!("../testdata/steam_games.xml")) else { panic!("a list") };
    assert!(list.complete);
    assert_eq!(
        list.games,
        vec![
            PublicGame { appid: 1_000_010, name: "Golden Fixture: The Game".into(), playtime_minutes: Some(74_070) },
            PublicGame { appid: 1_000_020, name: "Fixture & Friends".into(), playtime_minutes: Some(12) },
            PublicGame { appid: 1_000_030, name: "Golden Fixture Never Played".into(), playtime_minutes: None },
        ]
    );
    assert_eq!(parse_games(200, true, include_str!("../testdata/steam_games.xml")), Games::Private, "a redirect to the sign-in page");
}

// ---- Xbox Live, Microsoft sign-in route ----

#[test]
fn xbox_live_microsoft_tokens_and_a_refused_refresh_read() {
    use moth_core::xbox_live::{ms_error, needs_sign_in, parse_ms_tokens};
    let tokens = parse_ms_tokens(include_str!("../testdata/xbox_live_ms_tokens.json")).unwrap();
    assert_eq!(tokens.access, "EwFixtureAccessTokenNotARealMicrosoftToken0000000000");
    assert_eq!(tokens.refresh.as_deref(), Some("M.C000_FixtureRefreshTokenNotReal.0000"));
    let refused = include_str!("../testdata/xbox_live_ms_error.json");
    assert_eq!(parse_ms_tokens(refused), None);
    let error = ms_error(refused).unwrap();
    assert_eq!(error, "invalid_grant");
    assert!(needs_sign_in(&error));
}

#[test]
fn xbox_live_user_token_and_xsts_read_the_header_parts_and_the_account() {
    use moth_core::xbox_live::{parse_user_token, parse_xsts, xsts_refusal};
    assert_eq!(parse_user_token(include_str!("../testdata/xbox_live_user_token.json")).as_deref(), Some("fixture.user-token.not-real"));
    let xsts = parse_xsts(include_str!("../testdata/xbox_live_xsts.json")).unwrap();
    assert_eq!((xsts.xuid.as_str(), xsts.uhs.as_str(), xsts.gamertag.as_deref()), ("2535400000000001", "1234567890123456789", Some("GoldenFixture")));
    assert_eq!(xsts.header(), "XBL3.0 x=1234567890123456789;fixture.xsts-token.not-real");
    assert_eq!(xsts.not_after.map(|t| t.to_rfc3339()), Some("2025-11-25T08:00:01+00:00".into()), "seven fractional digits read");
    assert!(parse_xsts(include_str!("../testdata/xbox_live_user_token.json")).is_none(), "a user token has no xid: not an XSTS answer");

    let refused = include_str!("../testdata/xbox_live_xsts_refused.json");
    assert!(parse_xsts(refused).is_none());
    assert!(xsts_refusal(Lang::English, refused).starts_with("This Microsoft account has no Xbox profile yet."));
}

#[test]
fn xbox_title_history_reads_games_apps_other_store_titles_and_unreadable_rows() {
    use moth_core::xbox::{appid, is_library_game, parse_titles};
    let list = parse_titles(&json(include_str!("../testdata/xbox_titlehub.json"))).unwrap();
    let ids: Vec<&str> = list.titles.iter().map(|t| t.title_id.as_str()).collect();
    assert_eq!(ids, ["1000000001", "1000000002", "1000000003", "1000000004"], "the repeated id is read once");
    assert_eq!(list.unreadable, ["xbox:1000000005"], "an id without a name is still owned");
    assert_eq!(list.skipped, 1, "a row without an id");
    assert_eq!(list.images.len(), 4);

    let quest = &list.titles[0];
    assert_eq!((quest.name.as_str(), appid(quest)), ("Golden Fixture Quest", "xbox:1000000001".to_string()));
    assert_eq!(quest.minutes, None, "titlehub carries no minutes: unknown, not zero");
    assert_eq!(quest.achievements.as_ref().map(|a| (a.unlocked, a.total)), Some((12, 50)));
    assert_eq!(quest.last_played.map(|t| t.to_rfc3339()), Some("2025-11-20T21:14:05.123+00:00".into()));
    let library: Vec<bool> = list.titles.iter().map(is_library_game).collect();
    assert_eq!(library, [true, true, false, false], "a game, a game with gamerscore only, an app, a Win32-only title without achievements");
    let racer = &list.titles[1];
    assert!(racer.achievements.is_none() && racer.has_achievements && racer.unlocked_count == 3);
    assert!(list.titles[3].other_store);
}

#[test]
fn xbox_minutes_batch_reads_minutes_played_per_title_and_nothing_else() {
    let minutes = moth_core::xbox::parse_minutes_batch(&json(include_str!("../testdata/xbox_minutes_batch.json"))).unwrap();
    assert_eq!(minutes, HashMap::from([("1000000001".to_string(), 754), ("1000000002".to_string(), 61)]), "a stat without a value and another stat are left out");
}

#[test]
fn xbox_title_achievements_read_unlocked_and_locked_with_rarity_and_the_next_page() {
    let (items, next) = moth_core::xbox::parse_title_achievements(&json(include_str!("../testdata/xbox_title_achievements.json"))).unwrap();
    assert_eq!(next.as_deref(), Some("2"));
    assert_eq!(items.len(), 2, "the repeated id is read once");
    let (first, second) = (&items[0], &items[1]);
    assert_eq!((first.id.as_str(), first.name.as_deref(), first.unlocked, first.unlocked_on.as_deref(), first.percent), ("1", Some("First Light"), true, Some("2025-11-01"), Some(61.2)));
    assert_eq!(first.description.as_deref(), Some("Finished the fixture's first chapter."));
    assert_eq!((second.unlocked, second.unlocked_on.as_deref(), second.percent), (false, None, Some(4.5)));
    assert_eq!(second.description.as_deref(), Some("Walk the whole road."), "a locked one shows its locked text");
}

#[test]
fn the_xbox_profile_document_names_the_account() {
    let account = moth_core::xbox::parse_account(&json(include_str!("../testdata/xbox_profile.json"))).unwrap();
    assert_eq!((account.xuid.as_str(), account.gamertag.as_str()), ("2535400000000001", "GoldenFixture"));
}

// ---- PlayStation ----

#[test]
fn psn_tokens_and_played_titles_read_minutes_categories_and_unreadable_rows() {
    use moth_core::psn::{parse_titles, parse_tokens};
    let tokens = parse_tokens(include_str!("../testdata/psn_tokens.json")).unwrap();
    assert_eq!((tokens.access.as_str(), tokens.refresh.as_str(), tokens.expires_in), ("fixture-psn-access-token-not-real", "fixture-psn-refresh-token-not-real", 3599));

    let page = parse_titles(include_str!("../testdata/psn_played_titles.json")).unwrap();
    let read: Vec<(String, &str, i64, &str)> = page.titles.iter().map(|t| (t.appid(), t.name.as_str(), t.minutes, t.device())).collect();
    assert_eq!(read, [("ps:ppsa00001_00".to_string(), "Golden Fixture Odyssey", 27 * 60 + 31, "PS5"), ("ps:cusa00003_00".to_string(), "Golden Fixture Classic", 24 * 60 + 2 * 60 + 5, "PS4")]);
    assert_eq!(page.titles[0].last_played.map(|t| t.to_rfc3339()), Some("2025-11-20T21:00:00+00:00".into()));
    assert_eq!(page.unreadable, ["ps:ppsa00004_00", "ps:ppsa00005_00"], "a garbled duration and a missing name stay on the list");
    assert_eq!((page.skipped, page.next, page.images.len()), (1, Some(5), 2));
}

// ---- Nintendo Switch Parental Controls ----

#[test]
fn nintendo_tokens_user_and_consoles_read() {
    use moth_core::nintendo::{parse_access_token, parse_devices, parse_session_token, parse_user_id};
    let answers = json(include_str!("../testdata/nintendo_tokens.json"));
    let answer = |k: &str| answers[k].to_string();
    assert_eq!(parse_session_token(&answer("session_token")).as_deref(), Some("fixture.nintendo-session-token.not-real"));
    assert_eq!(parse_access_token(&answer("access_token")).as_deref(), Some("fixture.nintendo-access-token.not-real"));
    assert_eq!(parse_user_id(&answer("user")).as_deref(), Some("0123456789abcdef"));
    let devices = parse_devices(include_str!("../testdata/nintendo_devices.json")).unwrap();
    assert_eq!(devices, [("FIXTURE0000000001".to_string(), "Living room".to_string()), ("FIXTURE-0000-0002".to_string(), "Switch".to_string())], "an id with a slash or space is not a console id");
}

#[test]
fn nintendo_daily_summaries_add_up_players_per_game_and_drop_under_a_minute() {
    let days = moth_core::nintendo::parse_daily("FIXTURE0000000001", include_str!("../testdata/nintendo_daily_summaries.json")).unwrap();
    let read: Vec<(String, String, &str, i64, i32)> = days.iter().map(|d| (d.appid(), d.date.to_string(), d.title.as_str(), d.minutes, d.offset_secs)).collect();
    assert_eq!(
        read,
        [
            ("switch:0100000000010000".to_string(), "2025-11-23".to_string(), "Golden Fixture Kart", 79, 3600),
            ("switch:0100000000020000".to_string(), "2025-11-23".to_string(), "Golden Fixture Island", 10, 3600),
        ],
        "600 s without a player plus 30 s with one; 45 s on the 22nd is under a minute"
    );
    assert!(days.iter().all(|d| d.device == "FIXTURE0000000001"));
}

// ---- Epic and GOG play time ----

#[test]
fn epic_playtime_maps_artifacts_to_catalog_ids_for_this_account_only() {
    let names: HashMap<String, String> = [("GoldenFixtureApp", "cat0001"), ("GoldenFixtureSequel", "cat0002"), ("GoldenFixtureOther", "cat0003")].into_iter().map(|(a, b)| (a.into(), b.into())).collect();
    let p = moth_core::store_playtime::epic_playtime(&json(include_str!("../testdata/epic_playtime.json")), "fixtureaccount00000000000000001", &names).unwrap();
    assert_eq!(p.minutes, HashMap::from([("epic:cat0001".to_string(), 91)]), "5430 s rounds to 91 min; 14 s rounds to none");
    assert_eq!((p.report.received, p.report.mapped, p.report.dropped, p.report.minutes), (6, 1, 4, 91), "another account, an unknown artifact, a negative and a fractional total are dropped");
}

#[test]
fn gog_playtime_reads_owned_games_minutes_and_the_per_game_answer() {
    use moth_core::store_playtime::{gog_game_minutes, gog_playtime};
    let owned: HashSet<String> = ["gog:1000000001", "gog:1000000002", "gog:1000000003"].into_iter().map(String::from).collect();
    let p = gog_playtime(&json(include_str!("../testdata/gog_playtime.json")), &owned).unwrap();
    assert_eq!(p.minutes, HashMap::from([("gog:1000000001".to_string(), 754), ("gog:1000000003".to_string(), 30)]), "a numeric id reads too; 0 minutes is no time");
    assert_eq!((p.report.received, p.report.dropped, p.report.minutes), (5, 2, 784), "an unowned id and one that is not a number");
    assert_eq!(gog_game_minutes(&json(include_str!("../testdata/gog_game_sessions.json"))), Some(120));
}

// ---- itch.io ----

#[test]
fn the_itch_profile_names_the_account() {
    let profile = moth_core::itch::parse_profile(&json(include_str!("../testdata/itch_profile.json"))).unwrap();
    assert_eq!((profile.id.as_str(), profile.username.as_str()), ("1000001", "golden-fixture"));
}
