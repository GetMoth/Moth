use serde::Serialize;

use crate::glow::Glow;
use crate::library_view::LibraryTile;
use crate::status::Status;

/// Covers a shelf shows before its "See all" stop.
pub const SHELF_CAP: usize = 12;

/// One cover on a shelf: what a TV draws, and nothing it has to look up again.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LibraryShelfCover {
    pub appid: String,
    pub name: String,
    pub status: Status,
    pub glow: Glow,
    pub live: bool,
    /// "Finished in 41h · Steam": shown under the cover that has focus.
    pub meta: String,
    /// "#2": the place in Up next.
    pub up_next_label: Option<String>,
    pub installed_label: Option<String>,
    pub family_shared: bool,
}

/// What the Library filters to for "See all" on a shelf: exactly one field is set.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShelfFilter {
    /// A status filter key: `playing`, `queue`, `installed`, `never`.
    pub status: Option<String>,
    /// One of the person's own shelves.
    pub shelf: Option<String>,
    /// A sort key, for a shelf that is an order rather than a filter (Recently played).
    pub sort: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShelfView {
    /// `playing`, `queue`, `installed`, `shelf:<name>`, `recent`, `never`.
    pub key: String,
    pub title: String,
    /// Games on the shelf, not only the ones drawn.
    pub count: u32,
    pub covers: Vec<LibraryShelfCover>,
    /// "See all 41": present only when the shelf has more games than it draws.
    pub see_all: Option<String>,
    pub filter: ShelfFilter,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LibraryShelves {
    pub shelves: Vec<ShelfView>,
    /// Games in the Library (what "All games" lists with no filter).
    pub all_count: u32,
}

fn cover(t: &LibraryTile) -> LibraryShelfCover {
    LibraryShelfCover {
        appid: t.appid.clone(),
        name: t.name.clone(),
        status: t.status,
        glow: t.glow.clone(),
        live: t.live,
        meta: t.meta.clone(),
        up_next_label: t.up_next_label.clone(),
        installed_label: t.installed_label.clone(),
        family_shared: t.family_shared,
    }
}

fn counted(t: &LibraryTile) -> bool {
    t.filter_keys.iter().any(|k| k == "all")
}

fn has_key(t: &LibraryTile, key: &str) -> bool {
    t.filter_keys.iter().any(|k| k == key)
}

fn shelf(lang: crate::i18n::Lang, key: &str, title: &str, mut members: Vec<&LibraryTile>, order: impl Fn(&LibraryTile) -> u32, filter: ShelfFilter) -> Option<ShelfView> {
    if members.is_empty() {
        return None;
    }
    members.sort_by_key(|t| (order(t), t.appid.clone()));
    let count = members.len();
    Some(ShelfView {
        key: key.to_string(),
        title: title.to_string(),
        count: count as u32,
        see_all: (count > SHELF_CAP).then(|| crate::i18n::tr_with(lang, "See all {}", &[&count.to_string()])),
        covers: members.into_iter().take(SHELF_CAP).map(cover).collect(),
        filter,
    })
}

fn by_status(key: &str) -> ShelfFilter {
    ShelfFilter { status: Some(key.to_string()), ..Default::default() }
}

/// The Library home on a TV: Playing, Up next, Installed, the person's own shelves (empty ones left out), Recently played, Not started.
/// Takes the tiles `library_view::build` made, so the games counted, their order (the same sort ranks the Library sorts by) and
/// their wording are the Library's own. The All games grid is not here: it is the Library's filtered, sorted tile list.
pub fn shelves(lang: crate::i18n::Lang, tiles: &[LibraryTile], own_shelves: &[String]) -> LibraryShelves {
    use crate::i18n::tr;
    let games: Vec<&LibraryTile> = tiles.iter().filter(|t| counted(t)).collect();
    let with = |key: &str| games.iter().copied().filter(|t| has_key(t, key)).collect::<Vec<_>>();
    let mut out = Vec::new();
    out.extend(shelf(lang, "playing", &tr(lang, "Playing"), with("playing"), |t| t.ranks.suggested, by_status("playing")));
    out.extend(shelf(lang, "queue", &tr(lang, "Queue"), with("queue"), |t| t.up_next.unwrap_or(u32::MAX), by_status("queue")));
    out.extend(shelf(lang, "installed", &tr(lang, "Installed"), with("installed"), |t| t.ranks.suggested, by_status("installed")));
    for name in own_shelves {
        let members = games.iter().copied().filter(|t| t.shelves.iter().any(|s| s == name)).collect();
        out.extend(shelf(lang, &format!("shelf:{name}"), name, members, |t| t.ranks.a_to_z, ShelfFilter { shelf: Some(name.clone()), ..Default::default() }));
    }
    let played = games.iter().copied().filter(|t| t.played_hours > 0.0 && t.status != Status::Never).collect();
    out.extend(shelf(lang, "recent", &tr(lang, "Recently played"), played, |t| t.ranks.recent, ShelfFilter { sort: Some("recent".to_string()), ..Default::default() }));
    out.extend(shelf(lang, "never", &tr(lang, "Not started"), with("never"), |t| t.ranks.suggested, by_status("never")));
    LibraryShelves { shelves: out, all_count: games.len() as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use crate::library_view::{build, LibraryGame, LibraryInput};
    use chrono::NaiveDate;

    fn game(appid: &str, name: &str, status: Status, played: f64, quiet: Option<i64>) -> LibraryGame {
        LibraryGame { appid: appid.into(), name: name.into(), status_set: Some(status), played_hours: played, days_quiet: quiet, stores: vec!["Steam".into()], copies: 1, ..Default::default() }
    }

    fn tiles(games: Vec<LibraryGame>, own: &[&str]) -> (Vec<LibraryTile>, Vec<String>) {
        let own: Vec<String> = own.iter().map(|s| s.to_string()).collect();
        let view = build(Lang::English, &LibraryInput { today: NaiveDate::from_ymd_opt(2026, 9, 26).unwrap(), games, shelves: own.clone() });
        (view.tiles, own)
    }

    fn keys(s: &LibraryShelves) -> Vec<&str> {
        s.shelves.iter().map(|x| x.key.as_str()).collect()
    }

    fn names<'a>(s: &'a LibraryShelves, key: &str) -> Vec<&'a str> {
        s.shelves.iter().find(|x| x.key == key).unwrap().covers.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn shelves_come_in_a_fixed_order_and_empty_ones_are_left_out() {
        let mut a = game("1", "Alpha", Status::Playing, 10.0, Some(1));
        a.up_next = Some(1);
        a.installed = true;
        let mut b = game("2", "Beta", Status::Playing, 5.0, Some(5));
        b.up_next = Some(0);
        b.shelves = vec!["Couch".into()];
        let c = game("3", "Gamma", Status::Never, 0.0, None);
        let (t, own) = tiles(vec![a, b, c], &["Couch", "Someday"]);
        let s = shelves(Lang::English, &t, &own);
        assert_eq!(keys(&s), ["playing", "queue", "installed", "shelf:Couch", "recent", "never"], "Someday is empty, so it has no shelf");
        assert_eq!(s.all_count, 3);
    }

    #[test]
    fn up_next_is_in_queue_order_and_carries_its_position() {
        let mut a = game("1", "Alpha", Status::Playing, 1.0, Some(1));
        a.up_next = Some(1);
        let mut b = game("2", "Beta", Status::Never, 0.0, None);
        b.up_next = Some(0);
        let (t, own) = tiles(vec![a, b], &[]);
        let s = shelves(Lang::English, &t, &own);
        assert_eq!(names(&s, "queue"), ["Beta", "Alpha"]);
        let queue = s.shelves.iter().find(|x| x.key == "queue").unwrap();
        assert_eq!(queue.covers[0].up_next_label.as_deref(), Some("#1"));
        assert_eq!(queue.filter, by_status("queue"));
    }

    #[test]
    fn recently_played_orders_by_how_recently_and_leaves_out_unplayed_games() {
        let a = game("1", "Alpha", Status::Finished, 20.0, Some(40));
        let b = game("2", "Beta", Status::Playing, 3.0, Some(2));
        let c = game("3", "Gamma", Status::Never, 0.0, None);
        let (t, own) = tiles(vec![a, b, c], &[]);
        let s = shelves(Lang::English, &t, &own);
        assert_eq!(names(&s, "recent"), ["Beta", "Alpha"]);
        assert_eq!(names(&s, "never"), ["Gamma"]);
        assert_eq!(s.shelves.iter().find(|x| x.key == "recent").unwrap().filter.sort.as_deref(), Some("recent"));
    }

    #[test]
    fn hidden_wishlist_and_not_games_are_on_no_shelf() {
        let mut hidden = game("1", "Hidden", Status::Playing, 1.0, Some(1));
        hidden.hidden = true;
        let wish = game("2", "Wish", Status::Wishlist, 0.0, None);
        let mut soundtrack = game("3", "Soundtrack", Status::Never, 0.0, None);
        soundtrack.not_game = true;
        let ok = game("4", "Okay", Status::Never, 0.0, None);
        let (t, own) = tiles(vec![hidden, wish, soundtrack, ok], &[]);
        let s = shelves(Lang::English, &t, &own);
        assert_eq!(keys(&s), ["never"]);
        assert_eq!(s.all_count, 1);
    }

    #[test]
    fn own_shelves_follow_creation_order_and_list_a_to_z() {
        let mut z = game("1", "Zed", Status::Never, 0.0, None);
        z.shelves = vec!["Couch".into()];
        let mut a = game("2", "Able", Status::Never, 0.0, None);
        a.shelves = vec!["Couch".into(), "Short".into()];
        let (t, own) = tiles(vec![z, a], &["Short", "Couch"]);
        let s = shelves(Lang::English, &t, &own);
        assert_eq!(keys(&s)[..2], ["shelf:Short", "shelf:Couch"]);
        assert_eq!(names(&s, "shelf:Couch"), ["Able", "Zed"]);
        let couch = s.shelves.iter().find(|x| x.key == "shelf:Couch").unwrap();
        assert_eq!(couch.filter.shelf.as_deref(), Some("Couch"));
    }

    #[test]
    fn a_long_shelf_is_capped_with_a_see_all_stop_that_counts_every_game() {
        let many: Vec<LibraryGame> = (0..SHELF_CAP + 5).map(|i| game(&i.to_string(), &format!("Game {i:02}"), Status::Never, 0.0, None)).collect();
        let (t, own) = tiles(many, &[]);
        let s = shelves(Lang::English, &t, &own);
        let never = &s.shelves[0];
        assert_eq!(never.covers.len(), SHELF_CAP);
        assert_eq!(never.count, (SHELF_CAP + 5) as u32);
        assert_eq!(never.see_all.as_deref(), Some("See all 17"));
        let short = game("1", "One", Status::Never, 0.0, None);
        let (t, own) = tiles(vec![short], &[]);
        assert_eq!(shelves(Lang::English, &t, &own).shelves[0].see_all, None);
    }

    #[test]
    fn the_live_game_leads_playing_and_installed_games_are_lifted() {
        let mut idle = game("1", "Idle", Status::Playing, 5.0, Some(3));
        idle.installed = true;
        let mut live = game("2", "Live", Status::Playing, 5.0, Some(0));
        live.live = true;
        let mut remote = game("3", "Remote", Status::Playing, 5.0, Some(0));
        remote.hours_last_14_days = 8.0;
        let (t, own) = tiles(vec![idle, live, remote], &[]);
        let s = shelves(Lang::English, &t, &own);
        let playing = &s.shelves[0];
        assert!(playing.covers.iter().any(|c| c.live), "the live flag reaches the cover");
        assert_eq!(playing.covers[0].name, "Idle", "installed games come first, as the Library's suggested order has it");
    }

    #[test]
    fn no_games_means_no_shelves() {
        let (t, own) = tiles(vec![], &["Couch"]);
        assert_eq!(shelves(Lang::English, &t, &own), LibraryShelves { shelves: vec![], all_count: 0 });
    }
}
