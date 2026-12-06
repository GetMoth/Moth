use std::collections::HashSet;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::i18n::{tr, tr_with, DatePrep, Lang};
use crate::planner::parse_steam_release_date;
use crate::prefs::Prefs;
use crate::status::Status;
use crate::stores::Store;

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
            let at = |d: NaiveDate, prep| crate::i18n::day_phrase(lang, d, today.year(), prep);
            Some(ReleaseMovedRow { appid: m.appid.clone(), title, kind: tr(lang, "Release date moved"), text: tr_with(lang, "{} moved from {} to {}. Finish by moved with it.", &[&release, &at(m.from, DatePrep::From), &at(m.to, DatePrep::To)]), source: from_store(lang, m.source) })
        })
        .collect()
}

/// "From Steam", "From GOG": the store whose release date moved, by the name the Library prints.
pub fn from_store(lang: Lang, store: Store) -> String {
    tr_with(lang, "From {}", &[store.name()])
}

/// A finish-by date that followed its release to a new day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateMoved {
    pub appid: String,
    pub release_appid: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// The store that gave the new day (Steam, or GOG for a GOG wishlist item `release_check` read there).
    pub source: Store,
}

/// What a goal can wait for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// A release day still ahead.
    Day(NaiveDate),
    /// No date yet: nothing stored yet, "Coming soon", "Q1 2027". Moth checks again every day.
    NoDateYet,
    /// Already out.
    Out,
}

/// What a release can be picked as, from its stored text and `coming_soon` flag.
pub fn release_pick(raw_date: Option<&str>, coming_soon: Option<bool>, today: NaiveDate) -> Pick {
    let raw = raw_date.map(str::trim).filter(|t| !t.is_empty());
    match raw.map(parse_steam_release_date) {
        Some(Some(d)) if d > today => Pick::Day(d),
        Some(Some(_)) => Pick::Out,
        Some(None) if coming_soon == Some(false) => Pick::Out,
        _ => Pick::NoDateYet,
    }
}

/// A DLC of an owned game, as Steam lists it: with its calendar date, or `None` while it has none yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DlcRelease {
    pub appid: String,
    pub name: String,
    pub parent_appid: String,
    pub day: Option<NaiveDate>,
}

/// At most this many listed DLC in a goal picker, beside every wishlist item.
pub const DLC_SHOWN: usize = 20;

/// Whether the person is into a library game, so its upcoming DLC are worth offering: it has play time, or it is
/// being played, endless or not started yet (finished, set aside and dropped games with no play time are not).
pub fn into_game(status: Status, played_hours: f64) -> bool {
    played_hours > 0.0 || matches!(status, Status::Playing | Status::Endless | Status::Never)
}

/// Which listed DLC a goal picker offers. The caller has already left out a DLC that is in the library or on the
/// wishlist and one whose game is not owned. `keep` (the DLC of the card's own game, one a goal already waits for)
/// always stays; the others count only when `into(parent_appid)` and not out yet, the soonest first and the undated
/// last, until there are `DLC_SHOWN` DLC not out yet in all.
pub fn offered_dlc(dlc: Vec<DlcRelease>, today: NaiveDate, into: &dyn Fn(&str) -> bool, keep: &dyn Fn(&DlcRelease) -> bool) -> Vec<DlcRelease> {
    let ahead = |d: &DlcRelease| d.day.is_none_or(|day| day > today);
    let (kept, mut rest): (Vec<DlcRelease>, Vec<DlcRelease>) = dlc.into_iter().partition(|d| keep(d));
    rest.retain(|d| ahead(d) && into(&d.parent_appid));
    rest.sort_by(|a, b| (a.day.is_none(), a.day, &a.name, &a.appid).cmp(&(b.day.is_none(), b.day, &b.name, &b.appid)));
    rest.truncate(DLC_SHOWN.saturating_sub(kept.iter().filter(|d| ahead(d)).count()));
    kept.into_iter().chain(rest).collect()
}

/// Finish by follows `release`'s date; `None` keeps the date as a plain one. `release` is a wishlist game or a DLC (`is_dlc`) and its day,
/// or no day for a release with no date yet: then the game waits for it with no date, and `follow_releases` gives it the day once one is known.
pub fn set_release(lang: crate::i18n::Lang, prefs: &mut Prefs, members: &[String], release: Option<(&str, Option<NaiveDate>)>, is_dlc: &dyn Fn(&str) -> bool) -> Result<(), String> {
    let Some(primary) = members.first() else { return Ok(()) };
    match release {
        Some((release_appid, day)) => {
            if !prefs.wishlist.iter().any(|w| w == release_appid) && !is_dlc(release_appid) {
                return Err(crate::i18n::tr_with(lang, "{} isn't on the wishlist", &[release_appid]));
            }
            match day {
                Some(day) => crate::library_ops::set_due(prefs, members, Some(&day.format("%Y-%m-%d").to_string()))?,
                None => {
                    for m in members {
                        prefs.plan_due.remove(m);
                        prefs.plan_due_release.remove(m);
                    }
                }
            }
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

/// Brings every linked finish-by date in line with `day_of(release_appid)`: the release's day and the store that gave it. A link ends, leaving a plain date, when the
/// release is out or off the wishlist (a DLC counts while `is_dlc` knows it); a release that lost its date keeps the last one.
/// A game waiting for a release with no date yet gets the release's day once it has one ahead (no "moved" note: it had no day to move from).
pub fn follow_releases(prefs: &mut Prefs, today: NaiveDate, day_of: &dyn Fn(&str) -> Option<(NaiveDate, Store)>, is_dlc: &dyn Fn(&str) -> bool) -> Vec<DateMoved> {
    let wished: HashSet<&str> = prefs.wishlist.iter().map(String::as_str).collect();
    let mut links: Vec<(String, String)> = prefs.plan_due_release.iter().map(|(a, r)| (a.clone(), r.clone())).collect();
    links.sort();
    let mut moved = vec![];
    let mut ended = vec![];
    let mut updates = vec![];
    for (appid, release_appid) in links {
        if !wished.contains(release_appid.as_str()) && !is_dlc(&release_appid) {
            ended.push(appid);
            continue;
        }
        let Some(stored) = prefs.plan_due.get(&appid).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()) else {
            match day_of(&release_appid) {
                Some((day, _)) if day <= today => ended.push(appid),
                Some((day, _)) => updates.push((appid, day)),
                None => {}
            }
            continue;
        };
        match day_of(&release_appid) {
            Some((day, _)) if day <= today => ended.push(appid),
            Some((day, source)) if day != stored => {
                updates.push((appid.clone(), day));
                moved.push(DateMoved { appid, release_appid, from: stored, to: day, source });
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

    fn steam(day: NaiveDate) -> Option<(NaiveDate, Store)> {
        Some((day, Store::Steam))
    }

    fn prefs() -> Prefs {
        Prefs { wishlist: vec!["900".into()], ..Prefs::default() }
    }

    #[test]
    fn a_date_ahead_or_no_date_yet_can_be_picked_and_a_release_that_is_out_cannot() {
        let today = d(2026, 11, 7);
        assert_eq!(release_pick(Some("Mar 12, 2027"), Some(true), today), Pick::Day(d(2027, 3, 12)));
        assert_eq!(release_pick(Some("Nov 7, 2026"), Some(false), today), Pick::Out);
        assert_eq!(release_pick(Some("Q1 2027"), Some(true), today), Pick::NoDateYet);
        assert_eq!(release_pick(Some("Coming soon"), Some(true), today), Pick::NoDateYet);
        assert_eq!(release_pick(Some(""), Some(true), today), Pick::NoDateYet);
        assert_eq!(release_pick(None, None, today), Pick::NoDateYet, "not checked yet: Moth will check");
        assert_eq!(release_pick(Some("1998"), Some(false), today), Pick::Out, "odd text Steam says is out");
    }

    #[test]
    fn an_undated_goal_waits_with_no_day_and_takes_the_day_once_one_is_known() {
        let mut p = Prefs { wishlist: vec!["gog:1179418179".into()], ..Prefs::default() };
        p.plan_due.insert("1".into(), "2026-12-01".into());
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("gog:1179418179", None)), &|_| false).unwrap();
        assert!(!p.plan_due.contains_key("1"), "an undated goal has no day, so nothing is late or due");
        assert_eq!(p.plan_due_release["1"], "gog:1179418179");
        let today = d(2026, 11, 19);
        assert!(follow_releases(&mut p, today, &|_| None, &|_| false).is_empty());
        assert_eq!(p.plan_due_release["1"], "gog:1179418179", "still no date: it keeps waiting");
        assert!(follow_releases(&mut p, today, &|_| steam(d(2027, 3, 12)), &|_| false).is_empty(), "no move note: it had no day to move from");
        assert_eq!(p.plan_due["1"], "2027-03-12");
        assert_eq!(p.plan_due_release["1"], "gog:1179418179");
        let moved = follow_releases(&mut p, today, &|_| steam(d(2027, 4, 2)), &|_| false);
        assert_eq!(moved.len(), 1, "from then on it moves like any dated goal");
    }

    #[test]
    fn an_undated_goal_ends_its_link_when_the_release_is_out_or_gone() {
        let mut p = Prefs { wishlist: vec!["900".into()], ..Prefs::default() };
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("900", None)), &|_| false).unwrap();
        follow_releases(&mut p, d(2026, 11, 19), &|_| steam(d(2026, 11, 1)), &|_| false);
        assert!(p.plan_due_release.is_empty() && p.plan_due.is_empty());
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("900", None)), &|_| false).unwrap();
        p.wishlist.clear();
        follow_releases(&mut p, d(2026, 11, 19), &|_| None, &|_| false);
        assert!(p.plan_due_release.is_empty());
    }

    #[test]
    fn picking_a_release_sets_the_date_and_a_typed_date_ends_the_link() {
        let mut p = prefs();
        let game = vec!["1".to_string(), "gog:1".to_string()];
        set_release(crate::i18n::Lang::English, &mut p, &game, Some(("900", Some(d(2027, 3, 12)))), &|_| false).unwrap();
        assert_eq!(p.plan_due["1"], "2027-03-12");
        assert_eq!(p.plan_due_release["1"], "900");
        assert!(set_release(crate::i18n::Lang::English, &mut p, &game, Some(("901", Some(d(2027, 3, 12)))), &|_| false).is_err());
        crate::library_ops::set_due(&mut p, &game, Some("2027-02-01")).unwrap();
        assert!(p.plan_due_release.is_empty());
        set_release(crate::i18n::Lang::English, &mut p, &game, Some(("900", Some(d(2027, 3, 12)))), &|_| false).unwrap();
        crate::library_ops::set_due(&mut p, &game, None).unwrap();
        assert!(p.plan_due.is_empty() && p.plan_due_release.is_empty());
    }

    #[test]
    fn a_moved_release_moves_the_date_and_says_so_once() {
        let mut p = prefs();
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("900", Some(d(2027, 3, 12)))), &|_| false).unwrap();
        let today = d(2026, 11, 7);
        assert!(follow_releases(&mut p, today, &|_| steam(d(2027, 3, 12)), &|_| false).is_empty());
        let moved = follow_releases(&mut p, today, &|_| steam(d(2027, 4, 2)), &|_| false);
        assert_eq!(moved, [DateMoved { appid: "1".into(), release_appid: "900".into(), from: d(2027, 3, 12), to: d(2027, 4, 2), source: Store::Steam }]);
        assert_eq!(p.plan_due["1"], "2027-04-02");
        assert!(follow_releases(&mut p, today, &|_| steam(d(2027, 4, 2)), &|_| false).is_empty());
    }

    #[test]
    fn a_dlc_can_be_the_release_and_the_link_follows_it_until_it_is_out() {
        let mut p = Prefs::default();
        let is_dlc = |id: &str| id == "d1";
        assert!(set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("d9", Some(d(2027, 3, 12)))), &is_dlc).is_err());
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("d1", Some(d(2027, 3, 12)))), &is_dlc).unwrap();
        assert_eq!(p.plan_due_release["1"], "d1");
        let moved = follow_releases(&mut p, d(2026, 11, 7), &|_| steam(d(2027, 4, 2)), &is_dlc);
        assert_eq!(moved.len(), 1);
        assert_eq!(p.plan_due["1"], "2027-04-02");
        assert!(follow_releases(&mut p, d(2027, 4, 2), &|_| steam(d(2027, 4, 2)), &is_dlc).is_empty());
        assert!(p.plan_due_release.is_empty());
    }

    #[test]
    fn a_release_that_loses_its_date_keeps_the_last_one_and_the_link() {
        let mut p = prefs();
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("900", Some(d(2027, 3, 12)))), &|_| false).unwrap();
        assert!(follow_releases(&mut p, d(2026, 11, 7), &|_| None, &|_| false).is_empty());
        assert_eq!(p.plan_due["1"], "2027-03-12");
        assert_eq!(p.plan_due_release["1"], "900");
    }

    #[test]
    fn a_released_or_unwished_game_leaves_a_plain_date() {
        let mut p = prefs();
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("900", Some(d(2027, 3, 12)))), &|_| false).unwrap();
        assert!(follow_releases(&mut p, d(2027, 3, 12), &|_| steam(d(2027, 3, 12)), &|_| false).is_empty());
        assert!(p.plan_due_release.is_empty());
        assert_eq!(p.plan_due["1"], "2027-03-12");
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("900", Some(d(2027, 5, 1)))), &|_| false).unwrap();
        p.wishlist.clear();
        assert!(follow_releases(&mut p, d(2026, 11, 7), &|_| steam(d(2027, 6, 1)), &|_| false).is_empty());
        assert!(p.plan_due_release.is_empty());
        assert_eq!(p.plan_due["1"], "2027-05-01");
    }

    #[test]
    fn dlc_count_for_games_with_play_time_or_still_to_play() {
        for s in [Status::Playing, Status::Endless, Status::Never] {
            assert!(into_game(s, 0.0), "{s:?}");
        }
        for s in [Status::Finished, Status::Aside, Status::Dropped] {
            assert!(!into_game(s, 0.0), "{s:?}");
            assert!(into_game(s, 3.5), "{s:?} with play time");
        }
    }

    fn dlc(appid: &str, parent: &str, day: Option<NaiveDate>) -> DlcRelease {
        DlcRelease { appid: appid.into(), name: format!("Pack {appid}"), parent_appid: parent.into(), day }
    }

    #[test]
    fn offered_dlc_keeps_games_the_person_is_into_soonest_first_up_to_the_cap() {
        let today = d(2026, 11, 23);
        let into = |p: &str| p != "done";
        let mut list = vec![dlc("undated", "1", None), dlc("out", "1", Some(today)), dlc("finished-game", "done", Some(d(2026, 12, 1)))];
        list.extend((0..25).map(|i| dlc(&format!("d{i:02}"), "1", Some(today + chrono::Duration::days(30 - i)))));
        let ids = |v: &[DlcRelease]| v.iter().map(|d| d.appid.clone()).collect::<Vec<_>>();
        let shown = offered_dlc(list.clone(), today, &into, &|_| false);
        assert_eq!(shown.len(), DLC_SHOWN);
        assert_eq!(ids(&shown)[..3], ["d24", "d23", "d22"], "the soonest first");
        assert!(!ids(&shown).iter().any(|id| ["undated", "out", "finished-game", "d00", "d04"].contains(&id.as_str())), "dated before undated; out and not-into gone");

        let short = offered_dlc(list[..4].to_vec(), today, &into, &|_| false);
        assert_eq!(ids(&short), ["d00", "undated"], "the undated come last while there is room");

        let keep = |d: &DlcRelease| d.parent_appid == "done";
        let kept = offered_dlc(list, today, &into, &keep);
        assert_eq!(kept.len(), DLC_SHOWN, "a kept DLC counts toward the cap");
        assert_eq!(kept[0].appid, "finished-game", "the card's own game's DLC always stays");
        assert_eq!(ids(&kept)[DLC_SHOWN - 1], "d06");
    }

    #[test]
    fn the_bell_row_names_the_game_and_the_release_and_skips_missing_ones() {
        let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let moved = [DateMoved { appid: "1".into(), release_appid: "900".into(), from: d(2027, 3, 12), to: d(2027, 4, 2), source: Store::Steam }, DateMoved { appid: "2".into(), release_appid: "901".into(), from: d(2027, 3, 12), to: d(2027, 4, 2), source: Store::Steam }];
        let names = |id: &str| match id {
            "1" => Some("Witcher 3".to_string()),
            "900" => Some("Witcher 4".to_string()),
            _ => None,
        };
        let rows = moved_rows(Lang::English, &moved, &names, d(2026, 11, 7));
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].title.as_str(), rows[0].kind.as_str()), ("Witcher 3", "Release date moved"));
        assert_eq!(rows[0].text, "Witcher 4 moved from 12 Mar 2027 to 2 Apr 2027. Finish by moved with it.");
        assert_eq!(rows[0].source, "From Steam");
    }

    #[test]
    fn the_moved_row_joins_each_date_to_its_preposition() {
        let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let moved = [DateMoved { appid: "1".into(), release_appid: "900".into(), from: d(2026, 12, 8), to: d(2026, 12, 11), source: Store::Steam }];
        let names = |id: &str| Some(if id == "1" { "Witcher 3" } else { "Witcher 4" }.to_string());
        let text = |lang| moved_rows(lang, &moved, &names, d(2026, 11, 7))[0].text.clone();
        assert!(text(Lang::Italian).starts_with("Witcher 4 \u{e8} passato dall'8 dic all'11 dic."), "{}", text(Lang::Italian));
        assert!(text(Lang::German).starts_with("Witcher 4 wurde vom 8. Dez auf den 11. Dez verschoben."), "{}", text(Lang::German));
        assert!(text(Lang::Latvian).starts_with("Witcher 4 pārcelta no 8. decembra uz 11. decembri."), "{}", text(Lang::Latvian));
        assert!(text(Lang::Estonian).starts_with("Witcher 4 tõsteti 8. detsembrilt 11. detsembrile."), "{}", text(Lang::Estonian));
    }

    #[test]
    fn the_bell_row_names_the_store_whose_date_moved() {
        let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let names = |id: &str| Some(format!("Game {id}"));
        for (store, words) in [(Store::Steam, "From Steam"), (Store::Gog, "From GOG")] {
            let moved = [DateMoved { appid: "1".into(), release_appid: "gog:7".into(), from: d(2027, 3, 12), to: d(2027, 4, 2), source: store }];
            assert_eq!(moved_rows(Lang::English, &moved, &names, d(2026, 11, 7))[0].source, words);
        }
        assert_eq!(from_store(Lang::English, Store::Epic), "From Epic", "any store by the name the Library prints");
    }

    #[test]
    fn a_move_keeps_the_store_that_gave_the_new_day() {
        let mut p = Prefs { wishlist: vec!["gog:7".into()], ..Prefs::default() };
        set_release(crate::i18n::Lang::English, &mut p, &["1".to_string()], Some(("gog:7", Some(d(2027, 3, 12)))), &|_| false).unwrap();
        let moved = follow_releases(&mut p, d(2026, 11, 7), &|_| Some((d(2027, 4, 2), Store::Gog)), &|_| false);
        assert_eq!(moved[0].source, Store::Gog);
    }
}
