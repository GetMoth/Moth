use super::*;

#[test]
fn there_are_at_least_twenty_languages_with_unique_codes() {
    assert!(Lang::ALL.len() >= 27);
    let mut codes: Vec<_> = Lang::ALL.iter().map(|l| l.code()).collect();
    codes.sort();
    codes.dedup();
    assert_eq!(codes.len(), Lang::ALL.len());
}

#[test]
fn codes_resolve_with_region_and_case() {
    assert_eq!(Lang::from_code("pt-BR"), Some(Lang::Portuguese));
    assert_eq!(Lang::from_code("DE_at"), Some(Lang::German));
    assert_eq!(Lang::from_code("xx"), None);
}

#[test]
fn a_missing_text_falls_back_to_english() {
    assert_eq!(tr(Lang::German, "A text nobody translated"), "A text nobody translated");
}

#[test]
fn slots_fill_in_order_or_by_number_and_unknown_slots_stay() {
    assert_eq!(fill("{} of {}", &["2", "5"]), "2 of 5");
    assert_eq!(fill("{2} / {1}", &["a", "b"]), "b / a");
    assert_eq!(fill("{} {}", &["a"]), "a {}");
    assert_eq!(fill("open {", &[]), "open {");
}

#[test]
fn plural_rules_follow_cldr_for_the_hard_languages() {
    use PluralCategory::*;
    assert_eq!(plural_category(Lang::Russian, 1), One);
    assert_eq!(plural_category(Lang::Russian, 21), One);
    assert_eq!(plural_category(Lang::Russian, 3), Few);
    assert_eq!(plural_category(Lang::Russian, 12), Many);
    assert_eq!(plural_category(Lang::Polish, 22), Few);
    assert_eq!(plural_category(Lang::Polish, 5), Many);
    assert_eq!(plural_category(Lang::Czech, 3), Few);
    assert_eq!(plural_category(Lang::Czech, 5), Other);
    assert_eq!(plural_category(Lang::French, 0), One);
    assert_eq!(plural_category(Lang::Japanese, 1), Other);
    assert_eq!(plural_category(Lang::English, 1), One);
    for (n, cat) in [(0, Zero), (10, Zero), (11, Zero), (19, Zero), (20, Zero), (1, One), (21, One), (101, One), (2, Other), (9, Other), (22, Other), (111, Zero)] {
        assert_eq!(plural_category(Lang::Latvian, n), cat, "{n}");
    }
    assert_eq!((plural_category(Lang::Estonian, 1), plural_category(Lang::Estonian, 0), plural_category(Lang::Estonian, 21)), (One, Other, Other));
}

#[test]
fn english_plural_picks_one_or_other() {
    assert_eq!(tr_plural(Lang::English, 1, "{} game", "{} games"), "1 game");
    assert_eq!(tr_plural(Lang::English, 3, "{} game", "{} games"), "3 games");
}

#[test]
fn every_catalogue_parses_and_keeps_each_texts_slots() {
    for lang in Lang::ALL {
        let cat = catalogue(*lang);
        for (key, value) in cat {
            let base = key.split('|').next().unwrap();
            let slots = |s: &str| s.matches("{}").count() + (1..=9).map(|n| s.matches(format!("{{{n}}}").as_str()).count()).sum::<usize>();
            if lang != &Lang::English && !key.contains('|') {
                assert_eq!(slots(base), slots(value), "{}: {key}", lang.code());
            }
        }
    }
}

#[test]
fn numbers_group_and_point_per_language() {
    assert_eq!(group(Lang::English, 1234567), "1,234,567");
    assert_eq!(group(Lang::German, 1234567), "1.234.567");
    assert_eq!(group(Lang::French, 12345), "12\u{202f}345");
    assert_eq!(group(Lang::English, -999), "-999");
    assert_eq!(group(Lang::English, 1000), "1,000");
    assert_eq!(decimal(Lang::English, 1234.5, 1), "1,234.5");
    assert_eq!(decimal(Lang::German, 1234.5, 1), "1.234,5");
    assert_eq!(decimal(Lang::Russian, -0.5, 1), "-0,5");
    assert_eq!(decimal(Lang::Japanese, 12.0, 0), "12");
}

#[test]
fn a_view_built_in_german_uses_the_catalogue_and_falls_back_to_english() {
    use crate::data_copy::export_toast;
    use crate::data_export::ExportKind;
    assert_eq!(export_toast(Lang::German, ExportKind::Sessions, 3, "/s.csv"), "3 Sitzungen in /s.csv gespeichert.");
    assert_eq!(export_toast(Lang::German, ExportKind::Library, 1, "/l.csv"), "1 Spiel in /l.csv gespeichert.");
    assert_eq!(tr(Lang::Japanese, "A sentence no catalogue holds {}"), "A sentence no catalogue holds {}");
}

#[test]
fn arabic_and_hebrew_use_their_cldr_categories_and_are_right_to_left() {
    assert!(Lang::Arabic.rtl() && Lang::Hebrew.rtl() && !Lang::Hungarian.rtl());
    let ar: Vec<_> = [0, 1, 2, 3, 11, 100].iter().map(|n| plural_category(Lang::Arabic, *n).suffix()).collect();
    assert_eq!(ar, ["zero", "one", "two", "few", "many", "other"]);
    let he: Vec<_> = [1, 2, 5].iter().map(|n| plural_category(Lang::Hebrew, *n).suffix()).collect();
    assert_eq!(he, ["one", "two", "other"]);
    assert_eq!(plural_category(Lang::Vietnamese, 1).suffix(), "other");
}

#[test]
fn english_day_labels_match_the_old_format_helpers() {
    use chrono::NaiveDate;
    let d = NaiveDate::from_ymd_opt(2026, 9, 20).unwrap();
    let far = NaiveDate::from_ymd_opt(2027, 3, 12).unwrap();
    for date in [d, far] {
        assert_eq!(day_label(Lang::English, date, 2026), crate::format::day_label(date, 2026));
        assert_eq!(day_label_dow(Lang::English, date, 2026), crate::format::day_label_dow(date, 2026));
    }
    assert_eq!(day_label(Lang::English, d, 2026), "20 Sep");
    assert_eq!(day_label(Lang::German, d, 2026), format!("20. {}", month_short(Lang::German, d)));
    assert_eq!(day_label(Lang::Hungarian, far, 2026), format!("2027. {} 12.", month_short(Lang::Hungarian, far)));
    assert_eq!(day_label(Lang::Japanese, far, 2026), format!("2027\u{5e74}{}12\u{65e5}", month_short(Lang::Japanese, far)));
    assert_eq!(day_label_dow(Lang::English, d, 2026), "Sun 20 Sep");
}

#[test]
fn finnish_month_and_weekday_names_are_lower_case_inside_a_date() {
    use chrono::NaiveDate;
    let d = NaiveDate::from_ymd_opt(2026, 9, 20).unwrap();
    let (m, w) = (month_short(Lang::Finnish, d), weekday_short(Lang::Finnish, d));
    assert_eq!((m.clone(), w.clone()), (m.to_lowercase(), w.to_lowercase()));
}

#[test]
fn korean_particles_follow_the_sound_before_them() {
    use super::helpers::korean_particles as k;
    assert_eq!(k("한글이(가)"), "한글이");
    assert_eq!(k("게임이(가)"), "게임이");
    assert_eq!(k("마리오이(가)"), "마리오가");
    assert_eq!(k("마리오을(를)"), "마리오를");
    assert_eq!(k("책와(과) 개"), "책과 개");
    assert_eq!(k("개와(과) 책"), "개와 책");
    assert_eq!(k("책과(와) 개"), "책과 개");
    assert_eq!(k("집(으)로"), "집으로");
    assert_eq!(k("서울(으)로"), "서울로");
    assert_eq!(k("Hades 2은(는)"), "Hades 2는");
    assert_eq!(k("Hades II은(는)"), "Hades II는");
    assert_eq!(k("Moth은(는)"), "Moth는");
    assert_eq!(k("Spider을(를)"), "Spider를");
    assert_eq!(k("Portal(으)로"), "Portal로");
    assert_eq!(k("Steam은(는)"), "Steam은");
    assert_eq!(k("\"집\"(으)로"), "\"집\"으로");
    assert_eq!(k("★이(가)"), "★이(가)");
    assert_eq!(k("Gaming은(는)"), "Gaming은");
    assert_eq!(k("Hades™은(는)"), "Hades™는");
    assert_eq!(k("Ring!이(가)"), "Ring!이");
    assert_eq!(tr_with(Lang::Korean, "{} and {}", &["책", "개"]), "책과 개");
}

#[test]
fn auto_follows_the_device_and_falls_back_to_english() {
    assert_eq!(resolve("auto", Some(Lang::German)), Lang::German);
    assert_eq!(resolve("auto", None), Lang::English);
    assert_eq!(resolve("fr", Some(Lang::German)), Lang::French);
    assert_eq!(resolve("klingon", Some(Lang::German)), Lang::English);
}

#[test]
fn number_separators_follow_the_language() {
    assert_eq!(group(Lang::Hungarian, 1234567), "1\u{202f}234\u{202f}567");
    assert_eq!(group(Lang::Indonesian, 1234567), "1.234.567");
    assert_eq!(group(Lang::Vietnamese, 1234), "1.234");
    assert_eq!(decimal(Lang::Hungarian, 1.5, 1), "1,5");
    assert_eq!((group(Lang::Latvian, 1234), decimal(Lang::Estonian, 1.5, 1)), ("1\u{202f}234".to_string(), "1,5".to_string()));
    assert_eq!(decimal(Lang::Indonesian, 1.5, 1), "1,5");
}

#[test]
fn days_ago_uses_the_plural_forms() {
    use super::helpers::ago_text;
    assert_eq!(ago_text(Lang::English, Some(3)), "3 days ago");
    assert_eq!(ago_text(Lang::English, Some(1)), "yesterday");
    assert_eq!(ago_text(Lang::Russian, Some(2)), "2 дня назад");
    assert_eq!(ago_text(Lang::Russian, Some(5)), "5 дней назад");
    assert_eq!(ago_text(Lang::Russian, Some(21)), "21 день назад");
}

#[test]
fn latvian_and_estonian_count_and_date_in_their_own_forms() {
    let said = |n| tr_plural(Lang::Latvian, n, "{} day", "{} days");
    assert_eq!((said(10), said(21), said(3), said(11)), ("10 dienas".to_string(), "21 diena".to_string(), "3 dienas".to_string(), "11 dienas".to_string()));
    assert_eq!((tr_plural(Lang::Estonian, 1, "{} day", "{} days"), tr_plural(Lang::Estonian, 5, "{} day", "{} days")), ("1 päev".to_string(), "5 päeva".to_string()));
    let d = chrono::NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
    assert_eq!((day_label(Lang::Latvian, d, 2026), day_label(Lang::Estonian, d, 2026)), ("5. nov".to_string(), "5. nov".to_string()));
    assert_eq!((Lang::from_code("lv-LV"), Lang::from_code("et")), (Some(Lang::Latvian), Some(Lang::Estonian)));
}

#[test]
fn a_missing_plural_form_uses_the_languages_other_form_before_english() {
    let three = tr_plural(Lang::Arabic, 3, "{} time", "{} times");
    assert!(three.starts_with("3 ") && three != "3 times", "{three}");
}

#[test]
fn every_catalogue_has_every_rust_and_ui_key() {
    #[derive(serde::Deserialize)]
    struct Entry {
        key: String,
    }
    let rust: Vec<Entry> = serde_json::from_str(include_str!("rust_keys.json")).unwrap();
    let ui: Vec<String> = serde_json::from_str(include_str!("ui_keys.json")).unwrap();
    let keys: Vec<&str> = rust.iter().map(|e| e.key.as_str()).chain(ui.iter().map(String::as_str)).collect();
    let mut missing = Vec::new();
    for lang in Lang::ALL.iter().filter(|l| **l != Lang::English) {
        let cat = catalogue(*lang);
        for key in &keys {
            let base = key.split('|').next().unwrap_or(key);
            let plural = format!("{base}|");
            if !cat.contains_key(*key) && !cat.contains_key(base) && !cat.keys().any(|k| k.starts_with(&plural)) {
                missing.push(format!("{}: {key}", lang.code()));
            }
        }
    }
    assert!(missing.is_empty(), "{} texts have no translation, e.g. {:?}", missing.len(), &missing[..missing.len().min(10)]);
}

#[test]
fn a_date_phrase_carries_the_article_preposition_or_case_its_language_joins_to_the_date() {
    use DatePrep::*;
    let d = |m, dd| chrono::NaiveDate::from_ymd_opt(2026, m, dd).unwrap();
    let at = |lang, date, prep| day_phrase(lang, date, 2026, prep);
    assert_eq!(at(Lang::English, d(3, 5), From), "5 Mar");
    assert_eq!(at(Lang::Italian, d(3, 8), On), "l'8 mar");
    assert_eq!(at(Lang::Italian, d(3, 8), From), "dall'8 mar");
    assert_eq!(at(Lang::Italian, d(3, 11), To), "all'11 mar");
    assert_eq!(at(Lang::Italian, d(3, 11), Around), "intorno all'11 mar");
    assert_eq!(at(Lang::Italian, d(3, 5), By), "entro il 5 mar");
    assert_eq!(at(Lang::Italian, d(3, 1), On), "il 1\u{b0} mar");
    assert_eq!(at(Lang::French, d(3, 1), On), "le 1er mars");
    assert_eq!(at(Lang::French, d(3, 1), From), "du 1er mars");
    assert_eq!(at(Lang::French, d(3, 3), To), "au 3 mars");
    assert_eq!(at(Lang::German, d(3, 5), On), "am 5. M\u{e4}r");
    assert_eq!(at(Lang::German, d(3, 5), After), "nach dem 5. M\u{e4}r");
    assert_eq!(at(Lang::Spanish, d(3, 3), After), "despu\u{e9}s del 3 mar");
    assert_eq!(at(Lang::Dutch, d(3, 5), On), "op 5 mrt");
    assert_eq!(at(Lang::Russian, d(3, 5), From), "\u{441} 5 \u{43c}\u{430}\u{440}");
    assert_eq!(at(Lang::Estonian, d(3, 5), On), "5. m\u{e4}rtsil");
    assert_eq!(at(Lang::Estonian, d(3, 5), Until), "5. m\u{e4}rtsini");
    assert_eq!(day_phrase(Lang::Estonian, d(3, 5), 2025, On), "2026. aasta 5. m\u{e4}rtsil");
    assert_eq!(at(Lang::Latvian, d(3, 5), On), "5. mart\u{101}");
    assert_eq!(at(Lang::Latvian, d(3, 5), From), "no 5. marta");
    assert_eq!(at(Lang::Latvian, d(4, 10), To), "uz 10. apr\u{12b}li");
    assert_eq!(day_phrase(Lang::Latvian, d(3, 5), 2025, On), "2026. gada 5. mart\u{101}");
}

#[test]
fn in_month_puts_the_case_ending_on_the_month_where_the_language_needs_one() {
    assert_eq!(in_month(Lang::German, 3, None), None);
    assert_eq!(in_month(Lang::English, 3, Some(2025)), None);
    assert_eq!(in_month(Lang::Finnish, 3, None).as_deref(), Some("maaliskuussa"));
    assert_eq!(in_month(Lang::Finnish, 3, Some(2025)).as_deref(), Some("maaliskuussa 2025"));
    assert_eq!(in_month(Lang::Estonian, 3, None).as_deref(), Some("m\u{e4}rtsis"));
    assert_eq!(in_month(Lang::Estonian, 3, Some(2025)).as_deref(), Some("2025. aasta m\u{e4}rtsis"));
    assert_eq!(in_month(Lang::Latvian, 3, None).as_deref(), Some("mart\u{101}"));
    assert_eq!(in_month(Lang::Latvian, 3, Some(2025)).as_deref(), Some("2025. gada mart\u{101}"));
    assert_eq!(in_month(Lang::Hungarian, 3, None).as_deref(), Some("m\u{e1}rciusban"));
    assert_eq!(in_month(Lang::Hungarian, 3, Some(2025)).as_deref(), Some("2025 m\u{e1}rcius\u{e1}ban"));
}

#[test]
fn a_day_range_follows_each_language_s_day_month_order() {
    let d = |m, dd| chrono::NaiveDate::from_ymd_opt(2026, m, dd).unwrap();
    assert_eq!(day_range(Lang::English, d(9, 7), d(9, 13)), "7\u{2013}13 Sep");
    assert_eq!(day_range(Lang::English, d(9, 7), d(9, 7)), "7 Sep");
    assert_eq!(day_range(Lang::German, d(9, 7), d(9, 13)), "7.\u{2013}13. Sep");
    assert_eq!(day_range(Lang::Japanese, d(9, 7), d(9, 13)), "9\u{6708}7\u{301c}13\u{65e5}");
    assert_eq!(day_range(Lang::Korean, d(9, 7), d(9, 13)), "9\u{c6d4} 7\u{2013}13\u{c77c}");
    assert_eq!(day_range(Lang::Chinese, d(9, 7), d(9, 13)), "9\u{6708}7\u{2013}13\u{65e5}");
    assert_eq!(day_range(Lang::Hungarian, d(9, 7), d(9, 13)), "szept. 7\u{2013}13.");
    assert_eq!(day_range(Lang::Japanese, d(9, 7), d(9, 7)), "9\u{6708}7\u{65e5}");
}

#[test]
fn since_and_the_weekday_phrase_carry_the_preposition_or_case() {
    use DatePrep::Since;
    let d = |m, dd| chrono::NaiveDate::from_ymd_opt(2026, m, dd).unwrap();
    let at = |lang, date| day_phrase(lang, date, 2026, Since);
    assert_eq!(at(Lang::German, d(3, 8)), "seit dem 8. M\u{e4}r");
    assert_eq!(at(Lang::Italian, d(3, 8)), "dall'8 mar");
    assert_eq!(at(Lang::Italian, d(3, 1)), "dal 1\u{b0} mar");
    assert_eq!(at(Lang::French, d(3, 1)), "depuis le 1er mars");
    assert_eq!(at(Lang::Spanish, d(3, 8)), "desde el 8 mar");
    assert_eq!(at(Lang::Estonian, d(3, 8)), "8. m\u{e4}rtsist");
    assert_eq!(at(Lang::Latvian, d(3, 8)), "kop\u{161} 8. marta");
    assert_eq!(at(Lang::English, d(3, 8)), "8 Mar");
    assert_eq!(day_phrase_dow(Lang::German, d(3, 8), 2026), "am So 8. M\u{e4}r");
    assert_eq!(day_phrase_dow(Lang::French, d(3, 1), 2026), "le dim. 1er mars");
    assert_eq!(day_phrase_dow(Lang::Estonian, d(3, 8), 2026), "P 8. m\u{e4}rtsil");
    assert_eq!(day_phrase_dow(Lang::Italian, d(3, 8), 2026), "dom 8 mar");
    assert_eq!(day_phrase_dow(Lang::English, d(3, 8), 2026), "Sun 8 Mar");
    assert!(joins_date(Lang::Latvian) && !joins_date(Lang::Polish));
}

#[test]
fn a_date_writes_the_month_in_its_in_date_form() {
    let all = |lang| (1..=12u32).map(|m| day_label(lang, chrono::NaiveDate::from_ymd_opt(2026, m, 5).unwrap(), 2026)).collect::<Vec<_>>();
    assert_eq!(all(Lang::Russian), ["5 \u{44f}\u{43d}\u{432}", "5 \u{444}\u{435}\u{432}", "5 \u{43c}\u{430}\u{440}", "5 \u{430}\u{43f}\u{440}", "5 \u{43c}\u{430}\u{44f}", "5 \u{438}\u{44e}\u{43d}", "5 \u{438}\u{44e}\u{43b}", "5 \u{430}\u{432}\u{433}", "5 \u{441}\u{435}\u{43d}", "5 \u{43e}\u{43a}\u{442}", "5 \u{43d}\u{43e}\u{44f}", "5 \u{434}\u{435}\u{43a}"]);
    assert_eq!(all(Lang::Polish), ["5 sty", "5 lut", "5 mar", "5 kwi", "5 maja", "5 cze", "5 lip", "5 sie", "5 wrz", "5 pa\u{17a}", "5 lis", "5 gru"]);
    assert_eq!(all(Lang::Serbian), ["5. jan", "5. feb", "5. mar", "5. apr", "5. maja", "5. juna", "5. jula", "5. avg", "5. sep", "5. okt", "5. nov", "5. dec"]);
    assert_eq!(all(Lang::Ukrainian), ["5 \u{441}\u{456}\u{447}", "5 \u{43b}\u{44e}\u{442}", "5 \u{431}\u{435}\u{440}", "5 \u{43a}\u{432}\u{456}", "5 \u{442}\u{440}\u{430}", "5 \u{447}\u{435}\u{440}", "5 \u{43b}\u{438}\u{43f}", "5 \u{441}\u{435}\u{440}", "5 \u{432}\u{435}\u{440}", "5 \u{436}\u{43e}\u{432}", "5 \u{43b}\u{438}\u{441}", "5 \u{433}\u{440}\u{443}\u{434}"]);
    assert_eq!(all(Lang::German)[4], "5. Mai");
    assert_eq!(day_range(Lang::Russian, chrono::NaiveDate::from_ymd_opt(2026, 5, 4).unwrap(), chrono::NaiveDate::from_ymd_opt(2026, 5, 10).unwrap()), "4\u{2013}10 \u{43c}\u{430}\u{44f}");
    assert_eq!(day_phrase(Lang::Russian, chrono::NaiveDate::from_ymd_opt(2026, 5, 5).unwrap(), 2026, DatePrep::Around), "\u{43e}\u{43a}\u{43e}\u{43b}\u{43e} 5 \u{43c}\u{430}\u{44f}");
}

#[test]
fn czech_and_danish_short_months_are_lower_case() {
    let d = |m| chrono::NaiveDate::from_ymd_opt(2026, m, 8).unwrap();
    assert_eq!(day_label(Lang::Czech, d(9), 2026), "8. z\u{e1}\u{159}");
    assert_eq!(day_label(Lang::Czech, d(12), 2026), "8. pro");
    assert_eq!(day_label(Lang::Danish, d(3), 2026), "8. mar");
    assert_eq!(day_label(Lang::Danish, d(5), 2026), "8. maj");
    assert_eq!(day_label(Lang::German, d(3), 2026), "8. M\u{e4}r");
    assert_eq!(day_range(Lang::Czech, d(9), chrono::NaiveDate::from_ymd_opt(2026, 9, 13).unwrap()), "8.\u{2013}13. z\u{e1}\u{159}");
}

#[test]
fn a_slot_that_ends_in_a_full_stop_does_not_double_the_sentence_s_one() {
    assert_eq!(fill("ekkor ker\u{fc}l ki: {}.", &["m\u{e1}rc. 8."]), "ekkor ker\u{fc}l ki: m\u{e1}rc. 8.");
    assert_eq!(fill("tu finiras vers {}.", &["le 11 nov."]), "tu finiras vers le 11 nov.");
    assert_eq!(fill("Endet am {}.", &["8. M\u{e4}r"]), "Endet am 8. M\u{e4}r.");
    assert_eq!(fill("Wait for {}...", &["v1."]), "Wait for v1....");
    let hu = tr_with(Lang::Hungarian, "Leaves {} on {}.", &["Game Pass", &day_label(Lang::Hungarian, chrono::NaiveDate::from_ymd_opt(2026, 3, 8).unwrap(), 2026)]);
    assert!(hu.ends_with("m\u{e1}rc. 8.") && !hu.ends_with(".."), "{hu}");
}

#[test]
fn vietnamese_weekdays_are_lower_case_in_a_sentence() {
    let d = |dd| chrono::NaiveDate::from_ymd_opt(2026, 10, dd).unwrap();
    assert_eq!(weekday_in_sentence(Lang::Vietnamese, d(12)), "th\u{1ee9} hai");
    assert_eq!(weekday_in_sentence(Lang::Vietnamese, d(18)), "ch\u{1ee7} nh\u{1ead}t");
    assert_eq!(weekday_in_sentence(Lang::German, d(12)), "Montag");
    assert_eq!(weekday_in_sentence(Lang::French, d(12)), "lundi");
}

#[test]
fn russian_by_takes_ko_before_the_second_and_tuesday_takes_vo() {
    use DatePrep::*;
    let d = |dd| chrono::NaiveDate::from_ymd_opt(2026, 5, dd).unwrap();
    assert_eq!(day_phrase(Lang::Russian, d(2), 2026, By), "ко 2 мая");
    assert_eq!(day_phrase(Lang::Russian, d(12), 2026, By), "к 12 мая");
    assert_eq!(day_phrase(Lang::Russian, d(11), 2026, By), "к 11 мая");
    assert!(day_phrase_dow(Lang::Russian, d(12), 2026).starts_with("во "), "a Tuesday");
    assert!(day_phrase_dow(Lang::Russian, d(11), 2026).starts_with("в "), "a Monday");
    assert!(!day_phrase_dow(Lang::Russian, d(11), 2026).starts_with("во "));
}

#[test]
fn russian_from_and_since_take_so_before_the_second() {
    use DatePrep::*;
    let d = |dd| chrono::NaiveDate::from_ymd_opt(2026, 5, dd).unwrap();
    assert_eq!(day_phrase(Lang::Russian, d(2), 2026, From), "со 2 мая");
    assert_eq!(day_phrase(Lang::Russian, d(2), 2026, Since), "со 2 мая");
    assert_eq!(day_phrase(Lang::Russian, d(12), 2026, Since), "с 12 мая");
    assert_eq!(day_phrase(Lang::Russian, d(2), 2026, To), "на 2 мая");
}

#[test]
fn a_weekday_date_inside_a_sentence_has_a_lower_case_weekday_in_czech_danish_norwegian_and_swedish() {
    let d = chrono::NaiveDate::from_ymd_opt(2026, 3, 8).unwrap();
    for lang in [Lang::Czech, Lang::Danish, Lang::Norwegian, Lang::Swedish] {
        let phrase = day_phrase_dow(lang, d, 2026);
        assert_eq!(phrase, format!("{} {}", weekday_short(lang, d).to_lowercase(), day_label(lang, d, 2026)));
        assert_ne!(phrase, day_label_dow(lang, d, 2026), "{lang:?}");
    }
    assert_eq!(day_phrase_dow(Lang::Polish, d, 2026), day_label_dow(Lang::Polish, d, 2026));
}

#[test]
fn the_clock_reads_since_a_time_in_every_language() {
    assert_eq!(tr_with(Lang::Italian, "since {}", &["20:15"]), "dalle 20:15");
    assert_eq!(tr_with(Lang::Turkish, "since {}", &["20:15"]), "20:15 itibar\u{131}yla");
    assert_eq!(tr_with(Lang::Estonian, "since {}", &["20:15"]), "alates 20:15");
    assert_eq!(tr_with(Lang::German, "since {}", &["20:15"]), "seit 20:15");
}
