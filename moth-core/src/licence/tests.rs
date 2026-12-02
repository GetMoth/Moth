use super::*;

const SEED: [u8; 32] = [7; 32];

fn day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn sample() -> Licence {
    Licence {
        id: "L1".into(),
        holder: "test".into(),
        kind: Kind::Subscriber,
        themes: vec!["void".into()],
        issued: day("2026-01-01"),
        expires: day("2026-12-31"),
        lifetime: false,
        packs: vec![PackKey { theme: "void".into(), key: "k".into() }],
    }
}

#[test]
fn a_signed_licence_reads_back() {
    let token = sign(&sample(), &SEED);
    assert_eq!(read(&token, &public_key(&SEED)), Some(sample()));
}

#[test]
fn another_key_or_a_changed_body_is_wrong() {
    let token = sign(&sample(), &SEED);
    assert_eq!(read(&token, &public_key(&[8; 32])), None);
    let mut parts: Vec<&str> = token.split('.').collect();
    let other = sign(&Licence { holder: "x".into(), ..sample() }, &SEED);
    parts[1] = other.split('.').nth(1).unwrap();
    assert_eq!(read(&parts.join("."), &public_key(&SEED)), None);
}

#[test]
fn junk_and_oversize_text_is_wrong() {
    let key = public_key(&SEED);
    for t in ["", "x", "MOTH-LICENCE-1.a.b", "MOTH-LICENCE-2.a.b", "MOTH-LICENCE-1.a.b.c"] {
        assert_eq!(check(t, &key, day("2026-06-01")), Verdict::Wrong);
    }
    assert_eq!(read(&"a".repeat(MAX_TOKEN + 1), &key), None);
}

#[test]
fn dates_decide_the_verdict_and_the_notice_window() {
    let l = sample();
    assert!(matches!(judge(&l, day("2025-12-31")), Verdict::Valid { .. }));
    assert_eq!(judge(&l, day("2025-12-30")), Verdict::NotYet { on: day("2026-01-01") });
    assert!(matches!(judge(&l, day("2026-06-01")), Verdict::Valid { notice: false, .. }));
    assert_eq!(judge(&l, day("2026-12-17")), Verdict::Valid { until: day("2026-12-31"), days_left: 14, notice: true });
    assert!(matches!(judge(&l, day("2026-12-31")), Verdict::Valid { days_left: 0, notice: true, .. }));
    assert_eq!(judge(&l, day("2027-01-01")), Verdict::Expired { on: day("2026-12-31") });
    assert_eq!(judge(&Licence { expires: day("2025-01-01"), ..l }, day("2026-06-01")), Verdict::Wrong);
}

#[test]
fn all_covers_every_theme_and_the_longest_valid_licence_wins() {
    let a = Licence { themes: vec![ALL.into()], ..sample() };
    assert!(a.covers("anything") && !sample().covers("other"));
    let b = Licence { id: "L2".into(), expires: day("2027-03-01"), ..sample() };
    let old = Licence { id: "L3".into(), expires: day("2026-02-01"), ..sample() };
    let all = [sample(), b, old];
    assert_eq!(newest(&all, "void", day("2026-06-01")).map(|l| l.id.as_str()), Some("L2"));
    assert_eq!(newest(&all, "void", day("2028-01-01")), None);
    assert_eq!(sample().pack_key("void"), Some("k"));
}

#[test]
fn a_year_runs_365_days_counting_both_ends() {
    let start = day("2026-01-01");
    let l = Licence { issued: start, expires: year_from(start), ..sample() };
    assert_eq!(l.expires, day("2026-12-31"));
    assert!(matches!(judge(&l, day("2026-12-31")), Verdict::Valid { .. }));
    assert!(matches!(judge(&l, day("2027-01-01")), Verdict::Expired { .. }));
}

#[test]
fn a_lifetime_licence_never_expires_or_nags() {
    let l = Licence { lifetime: true, ..sample() };
    assert!(matches!(judge(&l, day("2040-01-01")), Verdict::Valid { notice: false, .. }));
    assert_eq!(judge(&l, day("2024-01-01")), Verdict::NotYet { on: day("2026-01-01") });
}

#[test]
fn a_flipped_signature_byte_or_wrapped_text_is_handled() {
    let key = public_key(&SEED);
    let token = sign(&sample(), &SEED);
    let mut bytes = token.clone().into_bytes();
    let last = bytes.len() - 2;
    bytes[last] = if bytes[last] == b'A' { b'B' } else { b'A' };
    assert_eq!(read(&String::from_utf8(bytes).unwrap(), &key), None);
    let wrapped = format!("{}\n{}\r\n", &token[..40], &token[40..]);
    assert_eq!(read(&wrapped, &key), Some(sample()));
}

#[test]
fn the_header_is_covered_by_the_signature() {
    let key = public_key(&SEED);
    let body = serde_json::to_vec(&sample()).unwrap();
    let sig = SigningKey::from_bytes(&SEED).sign(&body);
    let bare = format!("{PREFIX}.{}.{}", URL_SAFE_NO_PAD.encode(&body), URL_SAFE_NO_PAD.encode(sig.to_bytes()));
    assert_eq!(read(&bare, &key), None);
}

#[test]
fn newest_skips_licences_without_the_pack_key_and_prefers_lifetime() {
    let no_key = Licence { id: "A".into(), themes: vec![ALL.into()], expires: day("2030-01-01"), packs: vec![], ..sample() };
    let keyed = sample();
    let forever = Licence { id: "F".into(), lifetime: true, expires: day("2026-03-01"), ..sample() };
    let all = [no_key, keyed, forever];
    assert_eq!(newest(&all, "void", day("2026-06-01")).map(|l| l.id.as_str()), Some("F"));
    assert_eq!(newest(&all[..1], "void", day("2026-06-01")), None);
}

#[test]
fn json_that_is_not_a_licence_is_wrong() {
    let key = public_key(&SEED);
    let body = b"{\"hello\":1}";
    let sig = SigningKey::from_bytes(&SEED).sign(&signed_bytes(body));
    let token = format!("{PREFIX}.{}.{}", URL_SAFE_NO_PAD.encode(body), URL_SAFE_NO_PAD.encode(sig.to_bytes()));
    assert_eq!(read(&token, &key), None);
}

#[test]
fn a_year_from_a_leap_day_and_the_last_date_do_not_misbehave() {
    assert_eq!(year_from(day("2028-02-29")), day("2029-02-27"));
    let l = Licence { issued: NaiveDate::MAX, expires: NaiveDate::MAX, ..sample() };
    assert!(matches!(judge(&l, NaiveDate::MAX), Verdict::Valid { .. }));
}

#[test]
fn a_keyed_shorter_licence_beats_a_keyless_longer_one() {
    let long_no_key = Licence { id: "A".into(), expires: day("2030-01-01"), packs: vec![], ..sample() };
    let short = Licence { id: "B".into(), expires: day("2026-09-01"), ..sample() };
    assert_eq!(newest(&[long_no_key, short], "void", day("2026-06-01")).map(|l| l.id.as_str()), Some("B"));
}

#[test]
fn access_follows_the_licences_for_a_paid_theme() {
    let today = day("2026-06-01");
    assert_eq!(access(&[], "void", today), Access::Locked);
    assert_eq!(access(&[sample()], "void", today), Access::Owned);
    assert_eq!(access(&[sample()], "void", day("2026-12-20")), Access::Ending(day("2026-12-31")));
    assert_eq!(access(&[sample()], "void", day("2027-02-01")), Access::Expired(day("2026-12-31")));
    assert_eq!(access(&[Licence { lifetime: true, ..sample() }], "void", day("2026-12-31")), Access::Owned);
    let renewed = Licence { id: "L2".into(), expires: day("2027-12-31"), ..sample() };
    assert_eq!(access(&[sample(), renewed], "void", day("2027-02-01")), Access::Owned);
    let other = Licence { themes: vec!["dawn".into()], packs: vec![PackKey { theme: "dawn".into(), key: "k".into() }], ..sample() };
    assert_eq!(access(&[other], "void", today), Access::Locked);
}

#[test]
fn a_pack_is_owned_for_good_and_a_member_runs_a_period_plus_grace() {
    let key = vec![PackKey { theme: "void".into(), key: "k".into() }];
    let pack = pack_licence("P", "anon", vec!["void".into()], key.clone(), day("2026-11-01"));
    assert_eq!(pack.kind, Kind::Pack);
    assert!(matches!(judge(&pack, day("2035-01-01")), Verdict::Valid { notice: false, .. }));
    assert!(pack.covers("void") && !pack.covers("arctic"));

    let member = member_licence("M", "anon", key, day("2026-11-01"));
    assert_eq!(member.kind, Kind::Member);
    assert_eq!(member.expires, day("2026-12-09"));
    assert!(member.covers("arctic"));
    assert!(matches!(judge(&member, day("2026-11-27")), Verdict::Valid { notice: true, .. }));
    assert_eq!(judge(&member, day("2026-12-10")), Verdict::Expired { on: day("2026-12-09") });
}

#[test]
fn a_lapsed_member_keeps_an_owned_pack() {
    let key = vec![PackKey { theme: "void".into(), key: "k".into() }];
    let pack = pack_licence("P", "a", vec!["void".into()], key.clone(), day("2026-01-01"));
    let member = member_licence("M", "a", key, day("2026-01-01"));
    let both = [pack, member];
    assert_eq!(access(&both, "void", day("2027-06-01")), Access::Owned);
    assert_eq!(access(&both, "arctic", day("2027-06-01")), Access::Locked);
}

#[test]
fn member_and_pack_tokens_round_trip() {
    let seed = [7u8; 32];
    let l = member_licence("M", "a", vec![PackKey { theme: "void".into(), key: "k".into() }], day("2026-11-01"));
    assert_eq!(read(&sign(&l, &seed), &public_key(&seed)), Some(l));
}

#[test]
fn a_token_signed_by_the_licence_worker_reads_here() {
    let token = "MOTH-LICENCE-1.eyJpZCI6IlAxIiwiaG9sZGVyIjoiYW5vbiIsImtpbmQiOiJwYWNrIiwidGhlbWVzIjpbInZvaWQiXSwiaXNzdWVkIjoiMjAyNi0xMS0wMSIsImV4cGlyZXMiOiIyMDI2LTExLTAxIiwibGlmZXRpbWUiOnRydWUsInBhY2tzIjpbeyJ0aGVtZSI6InZvaWQiLCJrZXkiOiJrIn1dfQ.cnCVCoErXK6_akrn9jT9-I3zrgmtQIbWqcGHZ4wdNiE81DhsIB7Zbd-RaxfxdccIFDrrypYBDL5BihQxNtSPDQ";
    let l = read(token, &public_key(&SEED)).expect("worker token verifies");
    assert_eq!((l.id.as_str(), l.kind, l.lifetime), ("P1", Kind::Pack, true));
    assert_eq!(l.pack_key("void"), Some("k"));
}

#[test]
fn a_paid_theme_is_worn_only_while_covered_and_otherwise_night_applies() {
    let today = day("2026-11-01");
    assert!(!theme_usable(&[], "void", today));
    assert!(theme_usable(&[sample()], "void", today));
    assert!(theme_usable(&[sample()], "void", day("2026-12-20")), "ending still counts");
    assert!(!theme_usable(&[sample()], "void", day("2027-02-01")), "past grace it is shut");
    assert_eq!(applied_theme(&[], "void", today), "night");
    assert_eq!(applied_theme(&[sample()], "void", today), "void");
}

#[test]
fn night_is_free_for_everyone_with_or_without_licences() {
    let today = day("2026-11-01");
    assert_eq!(FREE_THEMES, ["night"]);
    assert!(!is_paid("night"));
    assert!(theme_usable(&[], "night", today));
    assert!(theme_usable(&[sample()], "night", day("2030-01-01")), "a lapsed key never shuts Night");
    assert_eq!(applied_theme(&[], "night", today), "night");
}

#[test]
fn every_theme_that_is_not_free_is_paid_including_ones_this_build_has_never_heard_of() {
    let today = day("2026-11-01");
    for id in ["void", "arctic", "sweetheart", "christmas", "coffee", "paper", "Night", "night ", ""] {
        assert!(is_paid(id), "{id:?}");
        assert!(!theme_usable(&[], id, today), "{id:?} is locked without a key");
        assert_eq!(applied_theme(&[], id, today), DEFAULT_THEME, "{id:?}");
    }
    assert!(!theme_usable(&[sample()], "coffee", today), "a key for Void does not open an unknown theme");
}

#[test]
fn a_theme_named_in_a_held_key_is_usable_before_its_pack_downloads_and_with_no_list_naming_it() {
    let today = day("2026-11-20");
    let key = vec![PackKey { theme: "coffee".into(), key: "k".into() }];
    let held = [pack_licence("P", "a", vec!["coffee".into()], key, day("2026-11-19"))];
    assert_eq!(access(&held, "coffee", today), Access::Owned);
    assert!(theme_usable(&held, "coffee", today), "the licence decides; whether the pack is on disk is the loader's business");
    assert_eq!(applied_theme(&held, "coffee", today), "coffee");
    assert!(!theme_usable(&held, "paper", today));
}

#[test]
fn a_membership_covers_a_theme_added_after_it_was_issued_once_its_key_carries_the_pack() {
    let today = day("2026-11-20");
    let before = member_licence("M", "a", vec![PackKey { theme: "void".into(), key: "k".into() }], day("2026-11-10"));
    assert!(before.covers("coffee"), "`all` names every theme, future ones too");
    assert!(!theme_usable(std::slice::from_ref(&before), "coffee", today), "but a pack opens only with its key, which the next renewal brings");
    let renewed = Licence { packs: vec![PackKey { theme: "void".into(), key: "k".into() }, PackKey { theme: "coffee".into(), key: "c".into() }], ..before };
    assert!(theme_usable(std::slice::from_ref(&renewed), "coffee", today));
    assert!(theme_usable(&[renewed], "void", today));
}

#[test]
fn a_licence_issued_before_the_paid_list_went_away_still_verifies_and_unlocks_its_theme() {
    let token = "MOTH-LICENCE-1.eyJpZCI6IlAxIiwiaG9sZGVyIjoiYW5vbiIsImtpbmQiOiJwYWNrIiwidGhlbWVzIjpbInZvaWQiXSwiaXNzdWVkIjoiMjAyNi0xMS0wMSIsImV4cGlyZXMiOiIyMDI2LTExLTAxIiwibGlmZXRpbWUiOnRydWUsInBhY2tzIjpbeyJ0aGVtZSI6InZvaWQiLCJrZXkiOiJrIn1dfQ.cnCVCoErXK6_akrn9jT9-I3zrgmtQIbWqcGHZ4wdNiE81DhsIB7Zbd-RaxfxdccIFDrrypYBDL5BihQxNtSPDQ";
    let today = day("2027-06-01");
    assert!(matches!(check(token, &public_key(&SEED), today), Verdict::Valid { .. }));
    let held = [read(token, &public_key(&SEED)).unwrap()];
    assert!(theme_usable(&held, "void", today));
    assert!(!theme_usable(&held, "arctic", today));
}

#[test]
fn a_renewal_replaces_its_older_copy_and_an_older_copy_never_replaces_a_newer_one() {
    let old = sample();
    let renewed = Licence { expires: day("2027-12-31"), ..sample() };
    assert!(replaces(&old, &renewed));
    assert!(!replaces(&renewed, &old));
    assert!(replaces(&old, &old), "the same copy again is harmless");
}

#[test]
fn one_copy_per_id_is_kept_the_longest_running() {
    let old = sample();
    let renewed = Licence { expires: day("2027-12-31"), ..sample() };
    let other = Licence { id: "L2".into(), ..sample() };
    let kept = one_per_id(vec![(old.clone(), "a"), (other.clone(), "b"), (renewed.clone(), "c"), (old, "d")]);
    assert_eq!(kept, vec![(renewed, "c"), (other, "b")]);
}
