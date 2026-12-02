use super::*;
use crate::licence::{pack_licence, public_key, read, sign, PackKey};

const SEED: [u8; 32] = [7; 32];
const CODE: &str = "MOTH-ABCD-EFGH-JKMN-PQRS";

fn token_for(id: &str) -> String {
    let issued = chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    sign(&pack_licence(id, "Mira", vec!["void".into()], vec![PackKey { theme: "void".into(), key: "k".into() }], issued), &SEED)
}

fn token() -> String {
    token_for("P-1")
}

/// The token with a line break every `width` characters, each line after the first behind `prefix`.
fn wrapped(token: &str, width: usize, prefix: &str) -> String {
    let lines: Vec<String> = token.as_bytes().chunks(width).map(|c| String::from_utf8(c.to_vec()).unwrap()).collect();
    lines.join(&format!("\n{prefix}"))
}

#[test]
fn a_clean_token_is_found_and_reads_back() {
    let t = token();
    assert_eq!(find_key(&t), Ok(Found::Token(t.clone())));
    let Ok(Found::Token(clean)) = find_key(&format!("  {t}\n")) else { panic!() };
    assert!(read(&clean, &public_key(&SEED)).is_some());
}

#[test]
fn the_token_is_taken_out_of_an_email_a_label_and_quotes() {
    let t = token();
    let want = Ok(Found::Token(t.clone()));
    let email = format!("Hi Mira,\n\nthanks for supporting Moth! Here is your Moth-themed key.\n\nKey: {t}\n\nPaste it in Settings › Display.\n— The Moth team");
    assert_eq!(find_key(&email), want);
    for quoted in [format!("\"{t}\""), format!("'{t}'"), format!("«{t}»"), format!("Key:{t}."), format!("({t}),"), format!("<{t}>")] {
        assert_eq!(find_key(&quoted), want, "{quoted}");
    }
}

#[test]
fn line_wraps_spaces_quote_markers_and_invisible_characters_inside_the_token_are_dropped() {
    let t = token();
    let want = Ok(Found::Token(t.clone()));
    for width in [7, 20, 64, 76] {
        assert_eq!(find_key(&wrapped(&t, width, "")), want, "plain wrap at {width}");
        assert_eq!(find_key(&format!("> Key:\n> {}\n> Thanks", wrapped(&t, width, "> "))), want, "quoted reply at {width}");
        assert_eq!(find_key(&format!(">> {}", wrapped(&t, width, ">> "))), want, "quoted twice at {width}");
    }
    assert_eq!(find_key(&wrapped(&t, 50, "").replace('\n', "\r\n")), want, "Windows line ends");
    let spaced: String = t.chars().enumerate().flat_map(|(i, c)| if i % 9 == 8 { vec![c, ' '] } else { vec![c] }).collect();
    assert_eq!(find_key(&spaced), want);
    let invisible = format!("{}\u{200B}{}\u{00AD}{}\u{FEFF}", &t[..30], &t[30..90], &t[90..]);
    assert_eq!(find_key(&invisible), want);
}

#[test]
fn a_word_after_the_token_is_not_taken_into_it() {
    let t = token();
    let want = Ok(Found::Token(t.clone()));
    assert_eq!(find_key(&format!("{t} Thanks for supporting Moth.")), want);
    assert_eq!(find_key(&format!("{}\nThanks", wrapped(&t, 40, ""))), want);
}

#[test]
fn the_same_token_twice_is_that_token_and_two_different_ones_are_never_guessed_between() {
    let (a, b) = (token_for("P-1"), token_for("P-2"));
    assert_eq!(find_key(&format!("{a}\n\nAgain: {a}")), Ok(Found::Token(a.clone())));
    assert_eq!(find_key(&format!("{a}\n{b}")), Err(KeyProblem::Several));
    assert_eq!(find_key(&format!("Old: {a} New: {}", wrapped(&b, 30, "> "))), Err(KeyProblem::Several));
    assert_eq!(find_key(&format!("{a} and your code {CODE}")), Err(KeyProblem::Several), "a token and a code");
    assert_eq!(find_key(&format!("{CODE} or MOTH-ZZZZ-ZZZZ-ZZZZ-ZZZZ")), Err(KeyProblem::Several), "two codes");
    assert_eq!(find_key(&format!("{CODE}, again {}", CODE.to_lowercase())), Ok(Found::Code(CODE.into())), "one code twice");
}

#[test]
fn a_cut_off_copy_of_the_same_token_is_ignored_and_of_another_one_is_several() {
    let (a, b) = (token_for("P-1"), token_for("P-2"));
    assert_eq!(find_key(&format!("{}\n{a}", &a[..60])), Ok(Found::Token(a.clone())));
    assert_eq!(find_key(&format!("{}\n{a}", &b[..60])), Err(KeyProblem::Several));
}

#[test]
fn a_token_missing_a_part_or_cut_short_is_cut_off() {
    let t = token();
    let (body_end, sig_from) = (t.rfind('.').unwrap(), t.rfind('.').unwrap() + 1);
    let cases = [
        "MOTH-LICENCE-1".to_string(),
        "MOTH-LICENCE-1.".to_string(),
        t[..body_end].to_string(),
        t[..=body_end].to_string(),
        t[..t.len() - 1].to_string(),
        t[..sig_from + 40].to_string(),
        format!("{}{}", &t[..40], &t[body_end..]),
        format!("{} — sent from my phone", &t[..120]),
        format!("Key: \"{}\"", &t[..t.len() - 10]),
    ];
    for cut in &cases {
        assert_eq!(find_key(cut), Err(KeyProblem::CutOff), "{cut}");
    }
}

#[test]
fn a_signature_that_does_not_decode_is_cut_off() {
    let t = token();
    let sig_from = t.rfind('.').unwrap() + 1;
    assert_eq!(t.len() - sig_from, 86);
    // 86 characters hold 516 bits: 512 for the signature and 4 that must be zero. B and C set them.
    let last = if t.ends_with('B') { "C" } else { "B" };
    let bad = format!("{}{last}", &t[..t.len() - 1]);
    assert_eq!(find_key(&bad), Err(KeyProblem::CutOff));
    let garbled = format!("{}{}", &t[..sig_from], "-".repeat(86));
    assert_eq!(find_key(&garbled), Err(KeyProblem::CutOff));
}

#[test]
fn a_whole_token_that_is_not_a_moth_key_is_passed_on_for_read_to_refuse() {
    let t = token();
    let other = sign(&pack_licence("P-1", "Mira", vec![], vec![], chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()), &[9; 32]);
    let Ok(Found::Token(found)) = find_key(&other) else { panic!() };
    assert!(read(&found, &public_key(&SEED)).is_none(), "signed with another key");
    let longer = format!("{t}AB");
    let Ok(Found::Token(found)) = find_key(&longer) else { panic!() };
    assert_eq!(found, longer, "a signature that runs on is not cut to fit");
    assert!(read(&found, &public_key(&SEED)).is_none());
}

#[test]
fn a_code_is_taken_out_of_text_however_it_was_wrapped() {
    let want = Ok(Found::Code(CODE.into()));
    for text in [
        CODE.to_string(),
        "  moth abcd efgh jkmn pqrs ".to_string(),
        "abcdefghjkmnpqrs".to_string(),
        format!("Your code: {CODE}. Enjoy!"),
        format!("Code: \"{}\"", CODE.to_lowercase()),
        "> Your code is MOTH-ABCD-EFGH-\n> JKMN-PQRS\n> Thanks".to_string(),
        "MOTH-ABCD EFGH JKMN PQRS, thanks".to_string(),
        format!("Thanks for supporting Moth! Moth-themed rewards: {CODE}"),
    ] {
        assert_eq!(find_key(&text), want, "{text}");
    }
    assert_eq!(find_key("MOTH-OOII-LL00-1111-0000 is yours"), Ok(Found::Code("MOTH-0011-1100-1111-0000".into())));
}

#[test]
fn a_code_of_the_wrong_length_letters_or_groups_is_a_bad_code() {
    for text in [
        "MOTH-ABCD",
        "MOTH-ABCD-EFGH-JKMN",
        "MOTH-ABCD-EFGH-JKMN-PQRU",
        "MOTH-ABCD-EFGH-JKMN-PQRS-T",
        "MOTH-ABCD-EFGH-JKMN-PQRST",
        "moth abcd efgh jkm",
        "ABCD-EFGH-JKMN",
        "ABCDEFGHJKMNPQR",
        "Your code: MOTH-ABCD-EFGH-JKM. Enjoy",
        "Your code: MOTH-ABCD-EFGHJKMN-PQRS",
        "Your code: MOTH-ABCD-EFGH-JKMN-PQRU",
    ] {
        assert_eq!(find_key(text), Err(KeyProblem::BadCode), "{text}");
    }
}

#[test]
fn moth_in_ordinary_words_is_not_a_code() {
    for text in ["Thanks for supporting Moth-themed art", "Behold the BEHEMOTH-ABCD-EFGH-JKMN-PQRS!", "moth"] {
        assert_eq!(find_key(text), Err(KeyProblem::NotAKey), "{text}");
    }
    let t = token();
    assert_eq!(find_key(&format!("Moth-themed key: {t}\n— MOTH-TEAM-2026")), Ok(Found::Token(t)), "a stray MOTH- beside a whole key is ignored");
}

#[test]
fn empty_text_is_empty() {
    for text in ["", "   ", "\n\t\n", "> \n> ", "\u{200B}"] {
        assert_eq!(find_key(text), Err(KeyProblem::Empty), "{text:?}");
    }
}

#[test]
fn a_file_location_is_named_and_never_mistaken_for_a_key() {
    for text in [
        "/home/mira/Downloads/moth.mothlicence",
        "  ~/Downloads/key.txt\n",
        "~\\Downloads\\key.txt",
        "C:\\Users\\Mira\\Downloads\\moth.mothlicence",
        "c:/Users/Mira/key.txt",
        "\"C:\\Users\\Mira\\My keys\\moth.mothlicence\"",
        "'/home/mira/key file.txt'",
        "file:///home/mira/key.mothlicence",
        "FILE://C:/key.txt",
        "\\\\nas\\share\\moth.mothlicence",
        "moth.mothlicence",
    ] {
        assert_eq!(find_key(text), Err(KeyProblem::Path), "{text}");
    }
    let t = token();
    assert_eq!(find_key(&format!("/home/mira {t}")), Ok(Found::Token(t)), "a key wins over a path beside it");
    assert_eq!(find_key("/home/mira\n/home/other"), Err(KeyProblem::NotAKey), "two lines are not one location");
}

#[test]
fn anything_else_is_not_a_key() {
    for text in ["junk", "MOTH-LICENSE-1.abc.def", "MOTH-LICENCE-2.a.b", "Dear Mira, thanks!", "https://getmoth.app/key"] {
        assert_eq!(find_key(text), Err(KeyProblem::NotAKey), "{text}");
    }
}

#[test]
fn too_much_text_is_refused_before_it_is_read() {
    assert_eq!(find_key(&"a".repeat(MAX_PASTE + 1)), Err(KeyProblem::TooLong));
    let t = token();
    assert_eq!(find_key(&format!("{t}{}", " ".repeat(MAX_PASTE))), Err(KeyProblem::TooLong));
    assert!(find_key(&format!("{t}{}", " ".repeat(MAX_PASTE - t.len()))).is_ok(), "exactly the cap is read");
}

#[test]
fn text_built_to_be_slow_is_still_one_pass() {
    let started = std::time::Instant::now();
    let fill = |unit: &str| unit.repeat(MAX_PASTE / unit.len());
    for text in [fill("MOTH-LICENCE-1."), fill("MOTH-LICENCE-1.a."), fill("MOTH-"), fill("MOTH-ABCD-"), fill("M"), fill("> \n"), fill("é"), fill("a"), fill("MOTH-LICENCE-1.eyJ")] {
        assert!(find_key(&text).is_err());
    }
    let one_token_in_noise = format!("{}{}", "MOTH-ABCD-".repeat(3000), token());
    assert!(one_token_in_noise.len() <= MAX_PASTE);
    assert!(find_key(&one_token_in_noise).is_ok());
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "took {:?}", started.elapsed());
}

#[test]
fn at_every_wrap_width_and_quote_marker_the_token_is_found_and_a_cut_one_with_words_after_it_is_cut_off() {
    for id in ["P-1", "M-very-long-id-1234567890", "x"] {
        let t = token_for(id);
        for width in 1..=120 {
            for prefix in ["", "> ", ">> ", "  ", "\t", "> > "] {
                for (before, after) in [("", ""), ("Key: ", "\n\nThanks!"), ("\"", "\"."), ("Your key is\n", "\n-- \nMOTH-TEAM")] {
                    let text = format!("{before}{}{after}", wrapped(&t, width, prefix));
                    assert_eq!(find_key(&text), Ok(Found::Token(t.clone())), "{width} {prefix:?} {before:?}");
                    let cut = format!("{before}{}{after}", wrapped(&t[..t.len() - 1 - width % 40], width, prefix));
                    assert_eq!(find_key(&cut), Err(KeyProblem::CutOff), "cut {width} {prefix:?} {before:?}");
                }
            }
        }
    }
}
