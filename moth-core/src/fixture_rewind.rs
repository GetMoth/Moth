//! Writes the Rewind scenes the dev fixture serves (app/src/api/fixtures/rewind).
//! Same sample world as `fixture_year` and `fixture_scenes`: a full year that
//! plays all 17 chapters, a finished month, a thin two weeks where the skip
//! rule shows, and a sparse few days that isn't playable yet.

use std::fs;
use std::path::PathBuf;

use chrono::NaiveDate;

use crate::fixture_year::{full_year, thin_year};
use crate::rewind_view::{self, AchievementIn, RewindInput, RewindScope, ShareFlags};
use crate::year_view::{YearInput, YearQuery};

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn ach(appid: &str, name: &str, total: u32, points: &[(u32, u32, i64)]) -> AchievementIn {
    AchievementIn { appid: appid.into(), name: name.into(), total, history: points.iter().map(|(m, d, n)| (date(2026, *m, *d), *n)).collect(), ..Default::default() }
}

/// Snapshots across the full year: Hades and Inscryption climb, Hollow Knight reaches 100%.
fn year_achievements() -> Vec<AchievementIn> {
    vec![
        ach("1145360", "Hades", 49, &[(1, 20, 3), (2, 22, 41)]),
        ach("1092790", "Inscryption", 41, &[(2, 10, 4), (4, 30, 38)]),
        ach("367520", "Hollow Knight", 63, &[(1, 12, 20), (3, 28, 63)]),
        ach("753640", "Outer Wilds", 45, &[(6, 8, 0), (9, 20, 31)]),
    ]
}

/// A two-week history: one game with a few new unlocks.
fn thin_achievements() -> Vec<AchievementIn> {
    vec![ach("1030300", "Hollow Knight: Silksong", 53, &[(8, 14, 2), (8, 24, 9)])]
}

pub(crate) fn input(year: &YearInput, scope: RewindScope) -> RewindInput {
    let thin = year.today.to_string().starts_with("2026-08");
    RewindInput {
        scope,
        year: year.clone(),
        up_next: rewind_view::up_next_in(crate::i18n::Lang::English, &crate::fixture_scenes::up_next()),
        achievements: if thin { thin_achievements() } else { year_achievements() },
        share: ShareFlags::default(),
        display_name: Some("Mira".into()),
        handle: Some("mira.plays".into()),
        joined: year.tracking_since,
        support_link: true,
    }
}

/// The first `days` days of play of the thin history, so almost nothing has anything to say.
fn sparse_year() -> YearInput {
    let mut y = thin_year(YearQuery::default());
    let first = y.sessions.iter().map(|s| s.start.date()).min().unwrap();
    y.sessions.retain(|s| s.start.date() <= first + chrono::Duration::days(1));
    y.sessions.truncate(1);
    y.today = first + chrono::Duration::days(1);
    y
}

fn write(dir: &PathBuf, name: &str, value: &impl serde::Serialize) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(format!("{name}.json")), serde_json::to_string(value).unwrap() + "\n").unwrap();
}

#[test]
fn write_rewind_scenes() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src/api/fixtures/rewind");
    let full = full_year(YearQuery::default());
    let year = rewind_view::build(&input(&full, RewindScope::Year { year: 2026 }));
    write(&dir, "year", &year);
    let aug = rewind_view::build(&input(&full, RewindScope::Month { year: 2026, month: 8 }));
    write(&dir, "month", &aug);
    write(&dir, "months", &rewind_view::months(&input(&full, RewindScope::Year { year: 2026 })));
    let nudges = rewind_view::nudges(&input(&full, RewindScope::Year { year: 2026 }), &Default::default());
    write(&dir, "nudges", &nudges);
    assert_eq!(nudges.len(), 1, "August just ended in the sample world");
    let thin = rewind_view::build(&input(&thin_year(YearQuery::default()), RewindScope::Year { year: 2026 }));
    write(&dir, "thin", &thin);
    let mut sparse_input = input(&sparse_year(), RewindScope::Year { year: 2026 });
    sparse_input.up_next.clear();
    let sparse = rewind_view::build(&sparse_input);
    write(&dir, "sparse", &sparse);

    assert_eq!(year.chapters.len(), 17, "the full sample year plays every chapter: {:?}", year.chapters.iter().map(|c| c.id).collect::<Vec<_>>());
    assert!(year.playable && aug.playable);
    assert!(thin.chapters.len() < 17 && thin.playable, "{:?}", thin.chapters.iter().map(|c| c.id).collect::<Vec<_>>());
    println!("sparse playable {}", sparse.playable);
    println!("sparse {:?}", sparse.chapters.iter().map(|c| c.id).collect::<Vec<_>>());
    println!("thin {:?}", thin.chapters.iter().map(|c| c.id).collect::<Vec<_>>());
    println!("aug {:?}", aug.chapters.iter().map(|c| c.id).collect::<Vec<_>>());
}
