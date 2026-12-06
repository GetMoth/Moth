use std::collections::BTreeMap;

use serde::Serialize;

use crate::phone_usage::PhoneSession;
use crate::year_view::CoverRef;

const MODIFIERS: &[&str] = &["pocket", "mobile", "android", "standard", "special", "deluxe", "definitive", "gold", "goty", "complete", "ultimate", "enhanced", "anniversary", "collectors", "premium"];
const ROMAN: &[(&str, &str)] = &[("ii", "2"), ("iii", "3"), ("iv", "4"), ("v", "5"), ("vi", "6"), ("vii", "7"), ("viii", "8"), ("ix", "9")];

fn fold(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' | 'ı' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ł' => 'l',
        'š' | 'ś' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'ď' => 'd',
        'ř' => 'r',
        'ť' => 't',
        other => other,
    }
}

fn words(name: &str) -> Vec<String> {
    let spaced: String = name.to_lowercase().replace('&', " and ").replace("'s ", "s ").chars().map(fold).map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    spaced.split_whitespace().map(String::from).collect()
}

fn strip_tail(words: &mut Vec<String>) {
    loop {
        let n = words.len();
        let last = |k: usize| words.get(n.wrapping_sub(k)).map(String::as_str);
        let cut = match (last(2), last(1)) {
            (Some("for"), Some("android")) => 2,
            (Some(m), Some("edition")) if MODIFIERS.contains(&m) => 2,
            (_, Some("edition")) => 1,
            (_, Some("mobile" | "android")) => 1,
            _ => 0,
        };
        if cut == 0 || n - cut == 0 {
            return;
        }
        words.truncate(n - cut);
    }
}

/// The comparable form of a game's name: case, accents, punctuation, trademark signs, a leading "The" and
/// trailing edition words ("Mobile", "Pocket Edition", "for Android") are gone. A name that is only an
/// edition word keeps it, and an empty name stays empty (it matches nothing).
pub fn normalise_title(name: &str) -> String {
    let mut w = words(name);
    if w.len() > 1 && w[0] == "the" {
        w.remove(0);
    }
    strip_tail(&mut w);
    w.iter().enumerate().map(|(i, x)| ROMAN.iter().find(|(r, _)| i > 0 && *r == x).map_or(x.as_str(), |(_, d)| d)).collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryName {
    pub appid: String,
    pub name: String,
}

/// The library's names by normalised title; when two games share one, the first one given wins, so the
/// caller orders the list by the copy it prefers.
pub struct LibraryIndex {
    by_title: BTreeMap<String, usize>,
    games: Vec<LibraryName>,
}

impl LibraryIndex {
    pub fn new(games: Vec<LibraryName>) -> LibraryIndex {
        let mut by_title = BTreeMap::new();
        for (i, g) in games.iter().enumerate() {
            let t = normalise_title(&g.name);
            if !t.is_empty() {
                by_title.entry(t).or_insert(i);
            }
        }
        LibraryIndex { by_title, games }
    }

    /// The library game with the same normalised name; never a near miss ("Hollow Knight" is not "Hollow Knight: Silksong").
    pub fn find(&self, label: &str) -> Option<&LibraryName> {
        let t = normalise_title(label);
        if t.is_empty() {
            return None;
        }
        self.by_title.get(&t).map(|i| &self.games[*i])
    }
}

/// One phone app the Library's "Found on this phone" sheet lists.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PhoneFoundApp {
    pub package: String,
    pub label: String,
    /// Moth's guess; non-games are listed too, unticked.
    pub is_game: bool,
    /// Hours opened in the last 7 days; only read for apps guessed to be games, `None` for the rest.
    pub hours_week: Option<f64>,
    /// "2.4h", "40m"; `None` with `hours_week`.
    pub hours_label: Option<String>,
    /// The library game this app most likely is (appid, name, cover key); `None` adds as a new game.
    pub matched: Option<CoverRef>,
    /// "Same as Hollow Knight in your library" or "Adds as a new game".
    pub add_note: String,
    /// Ticked when the sheet opens: the apps guessed to be games.
    pub ticked: bool,
}

#[derive(Debug, Clone)]
pub struct FoundInput {
    pub package: String,
    pub label: String,
    pub is_game: bool,
    pub hours_week: Option<f64>,
}

/// Opened-time per package over some sessions, in hours.
pub fn hours_by_package(sessions: &[PhoneSession]) -> BTreeMap<String, f64> {
    let mut out: BTreeMap<String, f64> = BTreeMap::new();
    for s in sessions {
        *out.entry(s.package.clone()).or_default() += (s.end_ms - s.start_ms).max(0) as f64 / 3_600_000.0;
    }
    out
}

/// The sheet's rows: games first (most hours first, then A to Z), the apps that are probably not games after them.
pub fn found_apps(lang: crate::i18n::Lang, apps: Vec<FoundInput>, library: &LibraryIndex) -> Vec<PhoneFoundApp> {
    let mut rows: Vec<PhoneFoundApp> = apps
        .into_iter()
        .map(|a| {
            let matched = library.find(&a.label).map(|g| CoverRef { appid: g.appid.clone(), name: g.name.clone() });
            let add_note = match &matched {
                Some(m) => crate::i18n::tr_with(lang, "Same as {} in your library", &[&m.name]),
                None => crate::i18n::tr(lang, "Adds as a new game"),
            };
            PhoneFoundApp { hours_label: a.hours_week.map(|h| crate::format::fh_l(lang, h)), hours_week: a.hours_week, ticked: a.is_game, package: a.package, label: a.label, is_game: a.is_game, matched, add_note }
        })
        .collect();
    rows.sort_by(|a, b| {
        b.is_game.cmp(&a.is_game).then_with(|| b.hours_week.unwrap_or(0.0).total_cmp(&a.hours_week.unwrap_or(0.0))).then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase())).then_with(|| a.package.cmp(&b.package))
    });
    rows
}

/// The Library row's count: found apps that look like games and are neither added nor dismissed.
pub fn found_count(apps: &[PhoneFoundApp]) -> u32 {
    apps.iter().filter(|a| a.is_game).count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib(names: &[(&str, &str)]) -> LibraryIndex {
        LibraryIndex::new(names.iter().map(|(a, n)| LibraryName { appid: (*a).into(), name: (*n).into() }).collect())
    }

    #[test]
    fn case_punctuation_and_trademarks_do_not_matter() {
        assert_eq!(normalise_title("  HOLLOW   Knight™ "), "hollow knight");
        assert_eq!(normalise_title("The Witcher® 3: Wild Hunt"), "witcher 3 wild hunt");
        assert_eq!(normalise_title("Hades II"), "hades 2");
        assert_eq!(normalise_title("Hades 2"), "hades 2");
    }

    #[test]
    fn trailing_edition_words_go_but_a_name_that_is_only_one_stays() {
        for n in ["Minecraft Pocket Edition", "Minecraft: Pocket Edition", "Minecraft Mobile", "Minecraft for Android", "Minecraft Deluxe Edition"] {
            assert_eq!(normalise_title(n), "minecraft", "{n}");
        }
        assert_eq!(normalise_title("Mobile"), "mobile");
        assert_eq!(normalise_title("Edition"), "edition");
        assert_eq!(normalise_title("Mobile Suit Gundam"), "mobile suit gundam");
    }

    #[test]
    fn accents_fold_and_other_scripts_stay() {
        assert_eq!(normalise_title("Pokémon Café ReMix"), "pokemon cafe remix");
        assert_eq!(normalise_title("Wiedźmin"), "wiedzmin");
        assert_eq!(normalise_title("原神"), "原神");
    }

    #[test]
    fn empty_and_symbol_only_names_match_nothing() {
        let l = lib(&[("1", ""), ("2", "™®")]);
        for n in ["", "   ", "™", "!!!"] {
            assert_eq!(normalise_title(n), "");
            assert!(l.find(n).is_none(), "{n:?}");
        }
    }

    #[test]
    fn near_misses_do_not_match() {
        let l = lib(&[("a", "Hollow Knight"), ("b", "Hollow Knight: Silksong"), ("c", "Hades"), ("d", "Call of Duty")]);
        assert_eq!(l.find("Hollow Knight").unwrap().appid, "a");
        assert_eq!(l.find("Hollow Knight: Silksong").unwrap().appid, "b");
        assert!(l.find("Hollow Knight Silksong Demo").is_none());
        assert!(l.find("Hollow").is_none());
        assert!(l.find("Hades II").is_none());
        assert!(lib(&[("b", "Hollow Knight: Silksong")]).find("Hollow Knight").is_none());
        assert_eq!(l.find("Call of Duty: Mobile").unwrap().appid, "d");
    }

    #[test]
    fn the_first_of_two_same_named_games_wins() {
        let l = lib(&[("10", "Celeste"), ("gog:5", "CELESTE")]);
        assert_eq!(l.find("celeste").unwrap().appid, "10");
    }

    #[test]
    fn rows_put_games_first_by_hours_and_say_what_adding_does() {
        let l = lib(&[("local:hollow", "Hollow Knight")]);
        let inp = |p: &str, label: &str, game: bool, h: Option<f64>| FoundInput { package: p.into(), label: label.into(), is_game: game, hours_week: h };
        let rows = found_apps(crate::i18n::Lang::English, vec![inp("a.maps", "Maps", false, None), inp("a.celeste", "Celeste", true, Some(0.5)), inp("a.hollow", "Hollow Knight Mobile", true, Some(2.4))], &l);
        assert_eq!(rows.iter().map(|r| r.package.as_str()).collect::<Vec<_>>(), ["a.hollow", "a.celeste", "a.maps"]);
        assert_eq!(rows[0].matched.as_ref().unwrap().appid, "local:hollow");
        assert_eq!(rows[0].add_note, "Same as Hollow Knight in your library");
        assert_eq!((rows[0].hours_label.as_deref(), rows[1].hours_label.as_deref()), (Some("2.4h"), Some("30m")));
        assert_eq!((rows[1].add_note.as_str(), rows[2].ticked, rows[2].hours_week), ("Adds as a new game", false, None));
        assert_eq!(found_count(&rows), 2);
    }

    #[test]
    fn a_week_of_sessions_adds_up_per_package() {
        let s = |p: &str, a, b| PhoneSession { package: p.into(), start_ms: a, end_ms: b };
        let h = hours_by_package(&[s("x", 0, 3_600_000), s("x", 10_000_000, 11_800_000), s("y", 0, 1_800_000)]);
        assert_eq!((h["x"], h["y"]), (1.5, 0.5));
    }
}
