use std::collections::HashSet;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::i18n::{tr, tr_with, Lang};
use crate::planner::parse_steam_release_date;
use crate::prefs::Prefs;

/// One "Release date moved" row for the Needs-you bell: informational, no actions, never counted as a decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ReleaseMovedRow {
    pub appid: String,
    /// The finish-by game's name.
    pub title: String,
    pub kind: String,
    pub text: String,
    pub source: String,
}

/// The bell rows for every unseen move; a game or release that is gone from the library is skipped.
pub fn moved_rows(lang: Lang, moved: &[DateMoved], name_of: &dyn Fn(&str) -> Option<String>, today: NaiveDate) -> Vec<ReleaseMovedRow> {
    moved
        .iter()
        .filter_map(|m| {
            let (title, release) = (name_of(&m.appid)?, name_of(&m.release_appid)?);
            let dl = |d: NaiveDate| crate::i18n::day_label(lang, d, today.year());
            Some(ReleaseMovedRow { appid: m.appid.clone(), title, kind: tr(lang, "Release date moved"), text: tr_with(lang, "{} moved from {} to {}. Finish by moved with it.", &[&release, &dl(m.from), &dl(m.to)]), source: tr(lang, "From Steam") })
        })
        .collect()
}

/// A finish-by date that followed its release to a new day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateMoved {
    pub appid: String,
    pub release_appid: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

/// The day a wishlist game can be picked for, from Steam's own text: a date still ahead, nothing else.
pub fn pickable_day(raw_date: Option<&str>, today: NaiveDate) -> Option<NaiveDate> {
    parse_steam_release_date(raw_date?).filter(|d| *d > today)
}

/// A DLC of an owned game with a calendar date, as Steam lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DlcRelease {
    pub appid: String,
    pub name: String,
    pub parent_appid: String,
    pub day: NaiveDate,
}

/// Finish by follows `release`'s date; `None` keeps the date as a plain one. `release` is a wishlist game or a DLC (`is_dlc`) and its day.
pub fn set_release(lang: crate::i18n::Lang, prefs: &mut Prefs, members: &[String], release: Option<(&str, NaiveDate)>, is_dlc: &dyn Fn(&str) -> bool) -> Result<(), String> {
    let Some(primary) = members.first() else { return Ok(()) };
    match release {
        Some((release_appid, day)) => {
            if !prefs.wishlist.iter().any(|w| w == release_appid) && !is_dlc(release_appid) {
                return Err(crate::i18n::tr_with(lang, "{} is not on the wishlist", &[release_appid]));
            }
            crate::library_ops::set_due(prefs, members, Some(&day.format("%Y-%m-%d").to_string()))?;
            prefs.plan_due_release.insert(primary.clone(), release_appid.to_string());
        }
        None => {
            for m in members {
                prefs.plan_due_release.remove(m);
            }
        }
    }
    Ok(())
}

/// Brings every linked finish-by date in line with `day_of(release_appid)`. A link ends, leaving a plain date, when the
/// release is out, off the wishlist (a DLC counts while `is_dlc` knows it) or the game has no date set; a release that lost its date keeps the last one.
pub fn follow_releases(prefs: &mut Prefs, today: NaiveDate, day_of: &dyn Fn(&str) -> Option<NaiveDate>, is_dlc: &dyn Fn(&str) -> bool) -> Vec<DateMoved> {
    let wished: HashSet<&str> = prefs.wishlist.iter().map(String::as_str).collect();
    let mut links: Vec<(String, String)> = prefs.plan_due_release.iter().map(|(a, r)| (a.clone(), r.clone())).collect();
    links.sort();
    let mut moved = vec![];
    let mut ended = vec![];
    let mut updates = vec![];
    for (appid, release_appid) in links {
        let stored = prefs.plan_due.get(&appid).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        let Some(stored) = stored.filter(|_| wished.contains(release_appid.as_str()) || is_dlc(&release_appid)) else {
            ended.push(appid);
            continue;
        };
        match day_of(&release_appid) {
            Some(day) if day <= today => ended.push(appid),
            Some(day) if day != stored => {
                updates.push((appid.clone(), day));
                moved.push(DateMoved { appid, release_appid, from: stored, to: day });
            }
            _ => {}
        }
    }
    for appid in ended {
        prefs.plan_due_release.remove(&appid);
    }
    for (appid, day) in updates {
        prefs.plan_due.insert(appid, day.format("%Y-%m-%d").to_string());
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn prefs() -> Prefs {
        Prefs { wishlist: vec!["900".into()], ..Prefs::default() }
    }

    #[test]
    fn only_a_date_still_ahead_can_be_picked() {
        let today = d(2026, 11, 7);
        assert_eq!(pickable_day(Some("Mar 12, 2027"), today), Some(d(2027, 3, 12)));
        assert_eq!(pickable_day(Some("Nov 7, 2026"), today), None);
        assert_eq!(pickable_day(Some("Q1 2027"), today), None);
        assert_eq!(pickable_day(None, today), None);
    }

    #[test]
    fn picking_a_release_sets_the_date_and_a_typed_date_ends_the_link() {
        let mut p = prefs();
        let game = vec!["1".to_string(), "gog:1".to_string()];
        set_release(crate::i18n::Lang::English, &mut p, &game, Some(("900", d(2027, 3, 12))), &|_| false).unwrap();
        assert_eq!(p.plan_due["1"], "2027-03-12");
        assert_eq!(p.plan_due_release["1"], "900");
        assert!(set_release(crate::i18n::Lang::English, &mut p, &game, Some(("901", d(2027, 3, 12))), &|_| false).is_err());
        crate::library_ops::set_due(&mut p, &game, Some("2027-02-01")).unwrap();
        assert!(p.plan_due_release.is_empty());
        set_release(crate::i18n::Lang::English, &mut p, &game, Some(("900", d(2027, 3, 12))), &|_| false).unwrap();
        crate::library_ops::set_due(&mut p, &game, None).unwrap();
        assert!(p.plan_due.is_empty() && p.plan_due_release.is_empty());
    }

    #[test]
    fn a_moved_release_moves_the_date_and_says_so_once() {
        let mut p = prefs();
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("900", d(2027, 3, 12))), &|_| false).unwrap();
        let today = d(2026, 11, 7);
        assert!(follow_releases(&mut p, today, &|_| Some(d(2027, 3, 12)), &|_| false).is_empty());
        let moved = follow_releases(&mut p, today, &|_| Some(d(2027, 4, 2)), &|_| false);
        assert_eq!(moved, [DateMoved { appid: "1".into(), release_appid: "900".into(), from: d(2027, 3, 12), to: d(2027, 4, 2) }]);
        assert_eq!(p.plan_due["1"], "2027-04-02");
        assert!(follow_releases(&mut p, today, &|_| Some(d(2027, 4, 2)), &|_| false).is_empty());
    }

    #[test]
    fn a_dlc_can_be_the_release_and_the_link_follows_it_until_it_is_out() {
        let mut p = Prefs::default();
        let is_dlc = |id: &str| id == "d1";
        assert!(set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("d9", d(2027, 3, 12))), &is_dlc).is_err());
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("d1", d(2027, 3, 12))), &is_dlc).unwrap();
        assert_eq!(p.plan_due_release["1"], "d1");
        let moved = follow_releases(&mut p, d(2026, 11, 7), &|_| Some(d(2027, 4, 2)), &is_dlc);
        assert_eq!(moved.len(), 1);
        assert_eq!(p.plan_due["1"], "2027-04-02");
        assert!(follow_releases(&mut p, d(2027, 4, 2), &|_| Some(d(2027, 4, 2)), &is_dlc).is_empty());
        assert!(p.plan_due_release.is_empty());
    }

    #[test]
    fn a_release_that_loses_its_date_keeps_the_last_one_and_the_link() {
        let mut p = prefs();
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("900", d(2027, 3, 12))), &|_| false).unwrap();
        assert!(follow_releases(&mut p, d(2026, 11, 7), &|_| None, &|_| false).is_empty());
        assert_eq!(p.plan_due["1"], "2027-03-12");
        assert_eq!(p.plan_due_release["1"], "900");
    }

    #[test]
    fn a_released_or_unwished_game_leaves_a_plain_date() {
        let mut p = prefs();
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("900", d(2027, 3, 12))), &|_| false).unwrap();
        assert!(follow_releases(&mut p, d(2027, 3, 12), &|_| Some(d(2027, 3, 12)), &|_| false).is_empty());
        assert!(p.plan_due_release.is_empty());
        assert_eq!(p.plan_due["1"], "2027-03-12");
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("900", d(2027, 5, 1))), &|_| false).unwrap();
        p.wishlist.clear();
        assert!(follow_releases(&mut p, d(2026, 11, 7), &|_| Some(d(2027, 6, 1)), &|_| false).is_empty());
        assert!(p.plan_due_release.is_empty());
        assert_eq!(p.plan_due["1"], "2027-05-01");
    }

    #[test]
    fn the_bell_row_names_the_game_and_the_release_and_skips_missing_ones() {
        let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let moved = [DateMoved { appid: "1".into(), release_appid: "900".into(), from: d(2027, 3, 12), to: d(2027, 4, 2) }, DateMoved { appid: "2".into(), release_appid: "901".into(), from: d(2027, 3, 12), to: d(2027, 4, 2) }];
        let names = |id: &str| match id {
            "1" => Some("Witcher 3".to_string()),
            "900" => Some("Witcher 4".to_string()),
            _ => None,
        };
        let rows = moved_rows(Lang::English, &moved, &names, d(2026, 11, 7));
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].title.as_str(), rows[0].kind.as_str()), ("Witcher 3", "Release date moved"));
        assert_eq!(rows[0].text, "Witcher 4 moved from 12 Mar 2027 to 2 Apr 2027. Finish by moved with it.");
    }
}
