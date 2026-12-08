use std::cmp::Ordering;
use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::estimate::Estimate;
use crate::format::fh;
use crate::i18n::{day_label, day_phrase, DatePrep};
use crate::i18n::helpers::{join_and, plural, thousands};
use crate::i18n::{tr, tr_plural_with, tr_with, Lang};
use crate::glow::{glow, pull, Glow, PullInput};
use crate::search::haystack;
use crate::status::Status;

pub const MOST_PLAYED_KEY: &str = "most_played";

/// One game as the Library sees it: copies across stores already merged.
#[derive(Debug, Clone, Default)]
pub struct LibraryGame {
    pub appid: String,
    pub name: String,
    pub status_set: Option<Status>,
    pub hidden: bool,
    /// Not a game (a soundtrack, DLC, tool...): kept out of the Library and its counts.
    pub not_game: bool,
    /// "Soundtrack", "DLC", "Demo"...; `None` for a game.
    pub kind_label: Option<String>,
    pub played_hours: f64,
    pub estimate: Option<Estimate>,
    pub hltb_main: Option<f64>,
    pub days_quiet: Option<i64>,
    pub hours_last_14_days: f64,
    /// 0-based place in Up next.
    pub up_next: Option<usize>,
    pub stores: Vec<String>,
    pub copies: usize,
    pub genres: Vec<String>,
    /// "Co-op", "Controller Support"...: from the store's categories, see `store_details`.
    pub features: Vec<String>,
    /// "Windows", "Mac", "Linux": what the store says the game runs on.
    pub platforms: Vec<String>,
    pub shelves: Vec<String>,
    pub developer: Option<String>,
    pub live: bool,
    /// Devices with recorded play, most hours first.
    pub devices: Vec<String>,
    pub release_date: Option<NaiveDate>,
    /// Steam's own words when the date isn't a calendar date.
    pub release_text: Option<String>,
    pub match_pct: Option<f64>,
    /// Installed on this computer (any copy), from the installed-games scan.
    pub installed: bool,
    /// Display name of where it was found ("Steam", "Heroic"); `None` when not installed.
    pub installed_source: Option<String>,
    /// Played on a phone, or a phone app is paired with it, or a copy is an Android store copy.
    pub phone_play: bool,
    pub family_shared: bool,
}

impl LibraryGame {
    fn status(&self) -> Status {
        self.status_set.unwrap_or(Status::Never)
    }
}

#[derive(Debug, Clone)]
pub struct LibraryInput {
    pub today: NaiveDate,
    pub games: Vec<LibraryGame>,
    /// Every shelf, including empty ones, in creation order.
    pub shelves: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub enum TimeBucket {
    #[serde(rename = "under_5")]
    Under5,
    #[serde(rename = "5_to_15")]
    From5To15,
    #[serde(rename = "15_to_30")]
    From15To30,
    #[serde(rename = "over_30")]
    Over30,
}

const BUCKETS: [(TimeBucket, &str); 4] =
    [(TimeBucket::Under5, "Under 5h"), (TimeBucket::From5To15, "5 to 15h"), (TimeBucket::From15To30, "15 to 30h"), (TimeBucket::Over30, "Over 30h")];

/// v20 `inLen`: the game's whole length for you (estimate, else HowLongToBeat's main time).
pub fn bucket_of(total_hours: f64) -> TimeBucket {
    if total_hours < 5.0 {
        TimeBucket::Under5
    } else if total_hours < 15.0 {
        TimeBucket::From5To15
    } else if total_hours < 30.0 {
        TimeBucket::From15To30
    } else {
        TimeBucket::Over30
    }
}

/// The position of a tile under each sort, 0 first. A screen sorts by comparing these.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SortRanks {
    pub suggested: u32,
    pub recent: u32,
    pub least_left: u32,
    pub most_played: u32,
    pub a_to_z: u32,
    pub z_to_a: u32,
    /// Installed games first, A to Z within each group.
    pub installed: u32,
    /// Release order, wishlist games only.
    pub release: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LibraryTile {
    pub appid: String,
    pub name: String,
    pub status: Status,
    pub status_label: String,
    /// "Live", the status, or "Out now" / "Out 14 Oct" for wishlist games.
    pub badge_label: String,
    pub live: bool,
    pub wishlist: bool,
    pub hidden: bool,
    /// Installed on this computer.
    pub installed: bool,
    /// "Installed · Steam": the badge's tooltip and screen-reader text; `None` when not installed.
    pub installed_label: Option<String>,
    /// Played on this phone or another one of your phones: the tile's phone glyph.
    pub phone_play: bool,
    pub family_shared: bool,
    pub not_game: bool,
    /// Why the tile is out of the grid: set for a not-game and for a hidden game; `Show again` undoes either.
    pub hide_reason: Option<crate::game_card::HideReason>,
    /// Why it is not a game ("Soundtrack"), or "Demo".
    pub kind_label: Option<String>,
    pub glow: Glow,
    /// 1-based place in Up next.
    pub up_next: Option<u32>,
    pub up_next_label: Option<String>,
    pub meta: String,
    /// The hours, length and source behind the time in `meta`; `None` when `meta` shows none.
    pub basis: Option<crate::time_basis::TimeBasis>,
    /// List view's second line: "Roguelike · Action · Steam".
    pub sub: String,
    pub played_hours: f64,
    pub percent: Option<u32>,
    pub time_bucket: Option<TimeBucket>,
    pub stores: Vec<String>,
    pub genres: Vec<String>,
    pub features: Vec<String>,
    pub platforms: Vec<String>,
    pub shelves: Vec<String>,
    pub copies: u32,
    /// The status filters this tile belongs to: `all`, a status key, `queue`, `installed`, `hidden`, `notgame`.
    pub filter_keys: Vec<String>,
    /// Lower-case text for search: every query word must be a substring of it.
    pub search_text: String,
    pub ranks: SortRanks,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct BandStat {
    pub key: String,
    pub label: String,
    pub colour_key: String,
    pub count: u32,
    /// 0..1 of the library, for the split bar.
    pub share: f64,
    pub count_label: String,
    /// "25% of library"
    pub share_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StatusFacet {
    pub key: String,
    pub label: String,
    pub count: u32,
    pub count_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ChoiceFacet {
    pub value: String,
    pub label: String,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct BucketFacet {
    /// `None` is "Any length".
    pub bucket: Option<TimeBucket>,
    pub label: String,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct FilterPanel {
    pub statuses: Vec<StatusFacet>,
    pub shelves: Vec<ChoiceFacet>,
    pub time_for_you: Vec<BucketFacet>,
    pub stores: Vec<ChoiceFacet>,
    /// Only platforms some game has; empty until a store has said (the panel then leaves the section out).
    pub platforms: Vec<ChoiceFacet>,
    pub genres: Vec<ChoiceFacet>,
    /// Only features some game has, alphabetical with VR last; empty until a store has said.
    pub features: Vec<ChoiceFacet>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct SortOption {
    pub key: String,
    pub label: String,
}

/// Fixed copy; `{n}` and `{q}` are filled by the screen.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LibraryTexts {
    pub search_placeholder: String,
    pub match_one: String,
    pub match_many: String,
    pub empty_filtered: String,
    /// The whole library is empty (nothing connected, nothing added).
    pub empty_title: String,
    pub empty_body: String,
    /// The empty library's button.
    pub add_game: String,
    pub clear_all: String,
    pub footer: String,
    pub footer_wishlist: String,
    /// The wishlist's button to the Coming up list.
    pub coming_up: String,
    pub shelf_hint: String,
    /// Shown above the grid under the Not games filter.
    pub not_games_note: String,
    pub new_shelf_placeholder: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LibraryView {
    /// "1,250 games"
    pub title: String,
    /// "From Steam, GOG and Local."
    pub sub: String,
    pub total: u32,
    pub band: Vec<BandStat>,
    /// Installed games among the counted ones. An overlay on the statuses, not a segment of `band`.
    pub installed: BandStat,
    /// The `This phone` chip: games with phone play among the counted ones; the tiles carry the `phone` filter key.
    pub phone: BandStat,
    /// The same chip's name on a computer or TV, where "This phone" would be wrong.
    pub phone_elsewhere: String,
    pub tiles: Vec<LibraryTile>,
    pub filters: FilterPanel,
    pub sorts: Vec<SortOption>,
    pub texts: LibraryTexts,
}

fn total_hours(g: &LibraryGame) -> Option<f64> {
    g.estimate.as_ref().map(|e| e.total).or(g.hltb_main)
}

fn left_hours(g: &LibraryGame) -> Option<f64> {
    match g.status() {
        Status::Playing | Status::Never | Status::Aside => g.estimate.as_ref().map(|e| crate::time_basis::left_at(e, g.played_hours)),
        _ => None,
    }
}

fn release_in(g: &LibraryGame, today: NaiveDate) -> Option<i64> {
    g.release_date.map(|d| (d - today).num_days())
}

fn game_glow(g: &LibraryGame, today: NaiveDate) -> Glow {
    let wishlist = g.status() == Status::Wishlist;
    glow(pull(&PullInput {
        live: g.live,
        days_since_played: g.days_quiet,
        hours_last_14_days: g.hours_last_14_days,
        queue_index: g.up_next,
        status: g.status().pull_status(),
        wishlist_release_in: wishlist.then(|| release_in(g, today)),
    }))
}

fn wish_meta(lang: Lang, g: &LibraryGame, today: NaiveDate) -> String {
    let Some(d) = release_in(g, today) else { return g.release_text.clone().unwrap_or_else(|| tr(lang, "Release date unknown")) };
    let date = g.release_date.unwrap_or(today);
    match (d, g.match_pct) {
        (d, Some(m)) if d <= 0 => tr_with(lang, "Out now · {}% match", &[&format!("{m:.0}")]),
        (d, None) if d <= 0 => tr(lang, "Out now"),
        (d, _) if d < 60 => tr_plural_with(lang, d, "Out {2} · in {1} day", "Out {2} · in {1} days", &[&day_phrase(lang, date, today.year(), DatePrep::On)]),
        _ => tr_with(lang, "Expected {}", &[&date.year().to_string()]),
    }
}

fn percent(g: &LibraryGame) -> Option<u32> {
    match g.status() {
        Status::Finished | Status::Endless => Some(100),
        _ => total_hours(g).filter(|t| *t > 0.0).map(|t| (g.played_hours / t * 100.0).round().min(100.0) as u32),
    }
}

fn bar_label(lang: Lang, g: &LibraryGame) -> String {
    match g.status() {
        Status::Finished => tr_with(lang, "Finished in {}", &[&fh(g.played_hours)]),
        Status::Endless => tr_with(lang, "{} played", &[&fh(g.played_hours)]),
        _ => match &g.estimate {
            Some(e) => tr_with(lang, "{} left", &[&fh(crate::time_basis::left_at(e, g.played_hours))]),
            None => tr_with(lang, "{} played", &[&fh(g.played_hours)]),
        },
    }
}

fn plain_meta(lang: Lang, g: &LibraryGame) -> String {
    let played = fh(g.played_hours);
    match g.status() {
        Status::Aside => tr_with(lang, "Set aside at {}", &[&played]),
        Status::Dropped if g.played_hours > 0.0 => tr_with(lang, "Dropped at {}", &[&played]),
        Status::Dropped => tr(lang, "Dropped"),
        Status::Never => match &g.estimate {
            Some(e) => tr_with(lang, "Never played · ~{}", &[&fh(e.total)]),
            None => tr(lang, "Never played"),
        },
        _ => g.stores.join(", "),
    }
}

fn meta_line(lang: Lang, g: &LibraryGame, today: NaiveDate) -> String {
    if g.not_game {
        return tr(lang, "Not counted as a game");
    }
    let status = g.status();
    if status == Status::Wishlist {
        return wish_meta(lang, g, today);
    }
    if g.devices.iter().any(|d| d == "Phone") {
        return format!("{} · {}", g.devices.join(" + "), fh(g.played_hours));
    }
    let has_bar = matches!(status, Status::Playing | Status::Finished | Status::Endless) && g.played_hours > 0.0;
    if !has_bar {
        return plain_meta(lang, g);
    }
    let suffix = match (status, percent(g)) {
        (Status::Playing, Some(p)) if g.estimate.is_some() => format!(" · {p}%"),
        _ => String::new(),
    };
    format!("{}{suffix}", bar_label(lang, g))
}

/// The basis of the time in `meta_line`, set only where that line shows a time left ("11.7h left · 70%") or a
/// length ("Never played · ~20h").
fn meta_basis(lang: Lang, g: &LibraryGame) -> Option<crate::time_basis::TimeBasis> {
    let status = g.status();
    let shows_time = !g.not_game && !g.devices.iter().any(|d| d == "Phone") && (status == Status::Never || (status == Status::Playing && g.played_hours > 0.0));
    g.estimate.as_ref().filter(|_| shows_time).and_then(|e| crate::time_basis::time_basis(lang, e))
}

fn sub_line(g: &LibraryGame) -> String {
    let genres: Vec<&str> = g.genres.iter().take(2).map(String::as_str).collect();
    let kind = g.kind_label.clone().unwrap_or_default();
    [kind, genres.join(" · "), g.stores.join(", ")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn badge_label(lang: Lang, g: &LibraryGame, today: NaiveDate) -> String {
    if let Some(label) = g.kind_label.as_ref().filter(|_| g.not_game) {
        return label.clone();
    }
    if g.live {
        return tr(lang, "Live");
    }
    match (g.status(), release_in(g, today)) {
        (Status::Wishlist, Some(d)) if d > 0 => tr_with(lang, "Out {}", &[&day_label(lang, g.release_date.unwrap_or(today), today.year())]),
        (Status::Wishlist, Some(_)) => tr(lang, "Out now"),
        (s, _) => tr(lang, s.label()),
    }
}

fn installed_label(lang: Lang, g: &LibraryGame) -> Option<String> {
    g.installed.then(|| match &g.installed_source {
        Some(source) => tr_with(lang, "Installed · {}", &[source]),
        None => tr(lang, "Installed"),
    })
}

fn search_text(lang: Lang, g: &LibraryGame) -> String {
    let status_label = tr(lang, g.status().label());
    let mut fields: Vec<&str> = vec![&g.name];
    fields.extend(g.genres.iter().map(String::as_str));
    fields.extend(g.features.iter().map(String::as_str));
    fields.extend(g.developer.as_deref());
    fields.extend(g.stores.iter().map(String::as_str));
    fields.push(&status_label);
    fields.extend(g.kind_label.as_deref());
    fields.extend(g.shelves.iter().map(String::as_str));
    haystack(&fields)
}

fn filter_keys(g: &LibraryGame) -> Vec<String> {
    let status = g.status();
    if g.not_game {
        return vec!["notgame".to_string()];
    }
    if g.hidden {
        return vec!["hidden".to_string()];
    }
    if status == Status::Wishlist {
        let mut keys = vec!["wish".to_string()];
        if g.up_next.is_some() {
            keys.push("queue".to_string());
        }
        return keys;
    }
    let mut keys = vec!["all".to_string(), status.key().to_string()];
    if g.up_next.is_some() {
        keys.push("queue".to_string());
    }
    if g.installed {
        keys.push("installed".to_string());
    }
    if g.phone_play {
        keys.push("phone".to_string());
    }
    keys
}

fn by_name(a: &LibraryGame, b: &LibraryGame) -> Ordering {
    a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.appid.cmp(&b.appid))
}

fn none_last(a: Option<f64>, b: Option<f64>, descending: bool) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => if descending { y.total_cmp(&x) } else { x.total_cmp(&y) },
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn ranks_by(games: &[LibraryGame], cmp: impl Fn(usize, usize) -> Ordering) -> Vec<u32> {
    let mut order: Vec<usize> = (0..games.len()).collect();
    order.sort_by(|&a, &b| cmp(a, b).then_with(|| by_name(&games[a], &games[b])));
    let mut ranks = vec![0; games.len()];
    for (rank, i) in order.into_iter().enumerate() {
        ranks[i] = rank as u32;
    }
    ranks
}

fn release_ranks(games: &[LibraryGame]) -> Vec<Option<u32>> {
    let mut wish: Vec<usize> = (0..games.len()).filter(|&i| games[i].status() == Status::Wishlist).collect();
    wish.sort_by(|&a, &b| match (games[a].release_date, games[b].release_date) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }.then_with(|| by_name(&games[a], &games[b])));
    let mut out = vec![None; games.len()];
    for (rank, i) in wish.into_iter().enumerate() {
        out[i] = Some(rank as u32);
    }
    out
}

/// Installed games before the rest; equal otherwise.
fn installed_first(a: &LibraryGame, b: &LibraryGame) -> Ordering {
    b.installed.cmp(&a.installed)
}

/// The suggested order with installed games lifted: stable, so each group keeps its own order.
fn lifted_by_pull(games: &[LibraryGame], glows: &[Glow]) -> Vec<u32> {
    ranks_by(games, |a, b| installed_first(&games[a], &games[b]).then_with(|| none_last(Some(glows[a].pull), Some(glows[b].pull), true)))
}

fn sort_ranks(games: &[LibraryGame], glows: &[Glow]) -> Vec<SortRanks> {
    let suggested = lifted_by_pull(games, glows);
    let installed = ranks_by(games, |a, b| installed_first(&games[a], &games[b]));
    let recent = ranks_by(games, |a, b| none_last(games[a].days_quiet.map(|d| d as f64), games[b].days_quiet.map(|d| d as f64), false));
    let least_left = ranks_by(games, |a, b| none_last(left_hours(&games[a]), left_hours(&games[b]), false));
    let most = ranks_by(games, |a, b| none_last(Some(games[a].played_hours), Some(games[b].played_hours), true));
    let az = ranks_by(games, |_, _| Ordering::Equal);
    let za = az.iter().map(|r| games.len() as u32 - 1 - r).collect::<Vec<_>>();
    let release = release_ranks(games);
    (0..games.len())
        .map(|i| SortRanks { suggested: suggested[i], recent: recent[i], least_left: least_left[i], most_played: most[i], a_to_z: az[i], z_to_a: za[i], installed: installed[i], release: release[i] })
        .collect()
}

fn tile(lang: Lang, g: &LibraryGame, today: NaiveDate, glow: Glow, ranks: SortRanks) -> LibraryTile {
    let status = g.status();
    LibraryTile {
        appid: g.appid.clone(),
        name: g.name.clone(),
        status,
        status_label: tr(lang, status.label()),
        badge_label: badge_label(lang, g, today),
        live: g.live,
        wishlist: status == Status::Wishlist,
        hidden: g.hidden,
        installed: g.installed,
        installed_label: installed_label(lang, g),
        phone_play: g.phone_play,
        family_shared: g.family_shared,
        not_game: g.not_game,
        hide_reason: if g.not_game { Some(crate::game_card::HideReason::NotAGame) } else { g.hidden.then_some(crate::game_card::HideReason::DontWant) },
        kind_label: g.kind_label.clone(),
        glow,
        up_next: g.up_next.map(|i| i as u32 + 1),
        up_next_label: g.up_next.map(|i| format!("#{}", i + 1)),
        meta: meta_line(lang, g, today),
        basis: meta_basis(lang, g),
        sub: sub_line(g),
        played_hours: g.played_hours,
        percent: percent(g),
        time_bucket: (status != Status::Wishlist).then(|| total_hours(g).map(bucket_of)).flatten(),
        stores: g.stores.clone(),
        genres: g.genres.clone(),
        features: g.features.clone(),
        platforms: platforms_of(g),
        shelves: g.shelves.clone(),
        copies: g.copies.max(1) as u32,
        filter_keys: filter_keys(g),
        search_text: search_text(lang, g),
        ranks,
    }
}

/// What the Platform filter matches: the store's operating systems, then every other device the game was played on
/// ("Phone", "PS5", "Switch", a handheld), so a new device shows up without a code change. The computer is already
/// covered by its operating system.
fn platforms_of(g: &LibraryGame) -> Vec<String> {
    let mut out = g.platforms.clone();
    let phone = g.phone_play.then(|| crate::devices::PHONE.to_string());
    for d in phone.iter().chain(g.devices.iter()) {
        if d != crate::devices::PC && !out.contains(d) {
            out.push(d.clone());
        }
    }
    out
}

fn counts<'a>(items: impl Iterator<Item = &'a String>) -> BTreeMap<&'a str, u32> {
    let mut m = BTreeMap::new();
    for i in items {
        *m.entry(i.as_str()).or_insert(0) += 1;
    }
    m
}

/// Facets in a fixed order, leaving out values no game has.
fn ordered_facets<'a>(order: &[&str], items: impl Iterator<Item = &'a String>) -> Vec<ChoiceFacet> {
    let counted = counts(items);
    order.iter().filter_map(|v| counted.get(v).map(|&count| ChoiceFacet { value: v.to_string(), label: v.to_string(), count })).collect()
}

/// The operating systems in their fixed order, then the devices, "Phone" first and the rest by name.
fn platform_facets(shown: &[&LibraryTile]) -> Vec<ChoiceFacet> {
    let order = crate::store_details::platform_order();
    let mut out = ordered_facets(&order, shown.iter().flat_map(|t| t.platforms.iter()));
    let others = counts(shown.iter().flat_map(|t| t.platforms.iter()).filter(|p| !order.contains(&p.as_str())));
    let mut devices: Vec<(&str, u32)> = others.into_iter().collect();
    devices.sort_by_key(|(name, _)| (*name != crate::devices::PHONE, *name));
    out.extend(devices.into_iter().map(|(v, count)| ChoiceFacet { value: v.to_string(), label: v.to_string(), count }));
    out
}

fn choice_facets(items: impl Iterator<Item = String>) -> Vec<ChoiceFacet> {
    let all: Vec<String> = items.collect();
    counts(all.iter()).into_iter().map(|(v, count)| ChoiceFacet { value: v.to_string(), label: v.to_string(), count }).collect()
}

const BAND: [(Status, &str); 7] = [
    (Status::Playing, "playing"),
    (Status::Playing, "queue"),
    (Status::Finished, "finished"),
    (Status::Endless, "endless"),
    (Status::Aside, "aside"),
    (Status::Dropped, "dropped"),
    (Status::Never, "never"),
];

fn band_label(lang: Lang, key: &str, status: Status) -> String {
    match key {
        "queue" => tr(lang, "Queue"),
        "never" => tr(lang, "Not started"),
        _ => tr(lang, status.label()),
    }
}

fn in_band(g: &LibraryGame, key: &str, status: Status) -> bool {
    if key == "queue" { g.up_next.is_some() } else { g.status() == status }
}

fn band(lang: Lang, visible: &[&LibraryGame]) -> Vec<BandStat> {
    let total = visible.len().max(1) as f64;
    BAND.iter()
        .map(|&(status, key)| {
            let count = visible.iter().filter(|g| in_band(g, key, status)).count();
            let share = count as f64 / total;
            BandStat {
                key: key.to_string(),
                label: band_label(lang, key, status),
                colour_key: key.to_string(),
                count: count as u32,
                share,
                count_label: thousands(lang, count as i64),
                share_label: tr_with(lang, "{}% of library", &[&((share * 100.0).round() as u32).to_string()]),
            }
        })
        .collect()
}

fn phone_stat(lang: Lang, visible: &[&LibraryGame]) -> BandStat {
    let count = visible.iter().filter(|g| g.phone_play).count();
    let share = count as f64 / visible.len().max(1) as f64;
    BandStat {
        key: "phone".to_string(),
        label: tr(lang, "This phone"),
        colour_key: "phone".to_string(),
        count: count as u32,
        share,
        count_label: thousands(lang, count as i64),
        share_label: tr_with(lang, "{}% of library", &[&((share * 100.0).round() as u32).to_string()]),
    }
}

fn installed_stat(lang: Lang, visible: &[&LibraryGame]) -> BandStat {
    let count = visible.iter().filter(|g| g.installed).count();
    let share = count as f64 / visible.len().max(1) as f64;
    BandStat {
        key: "installed".to_string(),
        label: tr(lang, "Installed"),
        colour_key: "installed".to_string(),
        count: count as u32,
        share,
        count_label: thousands(lang, count as i64),
        share_label: tr_with(lang, "{}% of library", &[&((share * 100.0).round() as u32).to_string()]),
    }
}

pub const STATUS_FILTERS: [&str; 12] = ["all", "installed", "playing", "queue", "endless", "never", "finished", "aside", "dropped", "wish", "hidden", "notgame"];

fn status_facet(lang: Lang, key: &str, tiles: &[LibraryTile]) -> StatusFacet {
    let count = tiles.iter().filter(|t| t.filter_keys.iter().any(|k| k == key)).count();
    let label = match key {
        "all" => "All",
        "queue" => "Queue",
        "installed" => "Installed",
        "hidden" => "Hidden",
        "notgame" => "Not games",
        k => Status::from_key(k).map_or("", Status::label),
    };
    StatusFacet { key: key.to_string(), label: if label.is_empty() { String::new() } else { tr(lang, label) }, count: count as u32, count_label: thousands(lang, count as i64) }
}

fn filter_panel(lang: Lang, tiles: &[LibraryTile], shelves: &[String]) -> FilterPanel {
    let shown: Vec<&LibraryTile> = tiles.iter().filter(|t| !t.hidden && !t.not_game && !t.wishlist).collect();
    let shelf_count = |s: &str| tiles.iter().filter(|t| !t.hidden && !t.not_game && t.shelves.iter().any(|x| x == s)).count() as u32;
    let bucket_count = |b: TimeBucket| shown.iter().filter(|t| t.time_bucket == Some(b)).count() as u32;
    let mut time_for_you = vec![BucketFacet { bucket: None, label: tr(lang, "Any length"), count: shown.len() as u32 }];
    time_for_you.extend(BUCKETS.iter().map(|&(b, label)| BucketFacet { bucket: Some(b), label: tr(lang, label), count: bucket_count(b) }));
    FilterPanel {
        statuses: STATUS_FILTERS.iter().map(|k| status_facet(lang, k, tiles)).collect(),
        shelves: shelves.iter().map(|s| ChoiceFacet { value: s.clone(), label: s.clone(), count: shelf_count(s) }).collect(),
        time_for_you,
        stores: choice_facets(shown.iter().flat_map(|t| t.stores.iter().cloned())),
        platforms: platform_facets(&shown),
        genres: choice_facets(shown.iter().flat_map(|t| t.genres.iter().cloned())),
        features: ordered_facets(&crate::store_details::feature_order(), shown.iter().flat_map(|t| t.features.iter())),
    }
}

fn sorts(lang: Lang) -> Vec<SortOption> {
    [("suggested", "Suggested first"), ("installed", "Installed first"), ("recent", "Recently played"), ("least_left", "Least time left"), (MOST_PLAYED_KEY, "Most played"), ("a_to_z", "A to Z"), ("z_to_a", "Z to A")]
        .into_iter()
        .map(|(key, label)| SortOption { key: key.to_string(), label: tr(lang, label) })
        .collect()
}

fn texts(lang: Lang) -> LibraryTexts {
    LibraryTexts {
        search_placeholder: tr(lang, "Game, genre, store, status or list"),
        match_one: tr(lang, "{n} match"),
        match_many: tr(lang, "{n} matches"),
        empty_filtered: tr(lang, "Nothing matches. Try a different filter, or"),
        empty_title: tr(lang, "Your library is empty"),
        empty_body: tr(lang, "Connect stores on your computer, or add the game you're playing."),
        add_game: tr(lang, "Add a game"),
        clear_all: tr(lang, "clear them all"),
        footer: tr(lang, "Times come from HowLongToBeat."),
        footer_wishlist: tr(lang, "Release dates come from Steam. Turn on alerts on a game's card."),
        coming_up: tr(lang, "See all upcoming"),
        shelf_hint: tr(lang, "Select games in the grid to put them on a list."),
        not_games_note: tr(lang, "Soundtracks, DLC, tools and engines aren't counted as games. Open one and choose This is a game to count it."),
        new_shelf_placeholder: tr(lang, "New list"),
    }
}

fn sub_line_of_stores(lang: Lang, visible: &[&LibraryGame]) -> String {
    let mut stores: Vec<String> = visible.iter().flat_map(|g| g.stores.iter().cloned()).collect();
    stores.sort();
    stores.dedup();
    if stores.is_empty() { String::new() } else { tr_with(lang, "From {}.", &[&join_and(lang, &stores)]) }
}

pub fn build(lang: Lang, inp: &LibraryInput) -> LibraryView {
    let glows: Vec<Glow> = inp.games.iter().map(|g| game_glow(g, inp.today)).collect();
    let ranks = sort_ranks(&inp.games, &glows);
    let tiles: Vec<LibraryTile> = inp.games.iter().zip(glows).zip(ranks).map(|((g, gl), r)| tile(lang, g, inp.today, gl, r)).collect();
    let visible: Vec<&LibraryGame> = inp.games.iter().filter(|g| !g.hidden && !g.not_game && g.status() != Status::Wishlist).collect();
    LibraryView {
        title: plural(lang, visible.len() as u32, "{} game", "{} games"),
        sub: sub_line_of_stores(lang, &visible),
        total: visible.len() as u32,
        band: band(lang, &visible),
        installed: installed_stat(lang, &visible),
        phone: phone_stat(lang, &visible),
        phone_elsewhere: tr(lang, "On your phone"),
        filters: filter_panel(lang, &tiles, &inp.shelves),
        tiles,
        sorts: sorts(lang),
        texts: texts(lang),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::matches_haystack;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 26).unwrap()
    }

    fn game(appid: &str, name: &str, status: Status, played: f64) -> LibraryGame {
        LibraryGame { appid: appid.into(), name: name.into(), status_set: Some(status), played_hours: played, stores: vec!["Steam".into()], copies: 1, ..Default::default() }
    }

    fn est(total: f64, played: f64) -> Estimate {
        Estimate { total, left: (total - played).max(0.0), low: total, high: total, basis: "HowLongToBeat main story".into(), step: None, length: Default::default(), source: Default::default() }
    }

    fn input() -> LibraryInput {
        let mut silksong = game("1", "Hollow Knight: Silksong", Status::Playing, 27.3);
        silksong.estimate = Some(est(39.0, 27.3));
        silksong.days_quiet = Some(0);
        silksong.hours_last_14_days = 8.0;
        silksong.up_next = Some(0);
        silksong.genres = vec!["Platformer".into(), "Action".into()];
        silksong.shelves = vec!["Couch".into()];
        let mut hades = game("2", "Hades", Status::Finished, 30.0);
        hades.days_quiet = Some(10);
        let balatro = game("3", "Balatro", Status::Endless, 14.0);
        let mut disco = game("4", "Disco Elysium", Status::Never, 0.0);
        disco.estimate = Some(est(24.0, 0.0));
        let mut hidden = game("5", "Secret", Status::Playing, 1.0);
        hidden.hidden = true;
        let mut wish = game("6", "Hades II", Status::Wishlist, 0.0);
        wish.release_date = Some(today() - chrono::Duration::days(2));
        wish.match_pct = Some(78.0);
        LibraryInput { today: today(), games: vec![silksong, hades, balatro, disco, hidden, wish], shelves: vec!["Couch".into(), "Empty".into()] }
    }

    fn tile_of<'a>(v: &'a LibraryView, id: &str) -> &'a LibraryTile {
        v.tiles.iter().find(|t| t.appid == id).unwrap()
    }

    #[test]
    fn release_countdown_uses_the_plural_form() {
        let meta = |lang, days: i64| {
            let mut g = game("9", "Soon", Status::Wishlist, 0.0);
            g.release_date = Some(today() + chrono::Duration::days(days));
            wish_meta(lang, &g, today())
        };
        assert_eq!(meta(Lang::English, 1), "Out 27 Sep \u{b7} in 1 day");
        assert_eq!(meta(Lang::English, 5), "Out 1 Oct \u{b7} in 5 days");
        assert!(meta(Lang::German, 1).ends_with("in 1 Tag"), "{}", meta(Lang::German, 1));
        assert!(meta(Lang::German, 5).ends_with("in 5 Tagen"), "{}", meta(Lang::German, 5));
        assert!(meta(Lang::Russian, 1).ends_with("через 1 день"), "{}", meta(Lang::Russian, 1));
        assert!(meta(Lang::Russian, 5).ends_with("через 5 дней"), "{}", meta(Lang::Russian, 5));
        assert!(meta(Lang::Czech, 2).ends_with("za 2 dny"), "{}", meta(Lang::Czech, 2));
    }

    #[test]
    fn band_counts_only_visible_owned_games_and_shares_add_up() {
        let v = build(Lang::English, &input());
        assert_eq!(v.total, 4);
        assert_eq!(v.title, "4 games");
        let count = |k: &str| v.band.iter().find(|b| b.key == k).unwrap().count;
        assert_eq!((count("playing"), count("queue"), count("finished"), count("endless"), count("never")), (1, 1, 1, 1, 1));
        assert_eq!(v.band[2].share_label, "25% of library");
    }

    #[test]
    fn a_tile_says_why_it_is_out_of_the_grid() {
        use crate::game_card::HideReason;
        let v = build(Lang::English, &input());
        assert_eq!(tile_of(&v, "5").hide_reason, Some(HideReason::DontWant));
        assert_eq!(tile_of(&v, "1").hide_reason, None);
    }

    #[test]
    fn filter_keys_put_hidden_and_wishlist_games_outside_all() {
        let v = build(Lang::English, &input());
        assert_eq!(tile_of(&v, "1").filter_keys, ["all", "playing", "queue"]);
        assert_eq!(tile_of(&v, "5").filter_keys, ["hidden"]);
        assert_eq!(tile_of(&v, "6").filter_keys, ["wish"]);
        let facet = |k: &str| v.filters.statuses.iter().find(|s| s.key == k).unwrap().count;
        assert_eq!((facet("all"), facet("hidden"), facet("wish"), facet("queue")), (4, 1, 1, 1));
    }

    #[test]
    fn a_wishlist_game_on_up_next_shows_under_up_next_and_wishlist_but_not_all() {
        let mut inp = input();
        inp.games.iter_mut().find(|g| g.appid == "6").unwrap().up_next = Some(1);
        let v = build(Lang::English, &inp);
        assert_eq!(tile_of(&v, "6").filter_keys, ["wish", "queue"]);
        let facet = |k: &str| v.filters.statuses.iter().find(|s| s.key == k).unwrap().count;
        assert_eq!((facet("all"), facet("queue")), (4, 2));
    }

    #[test]
    fn not_games_stay_out_of_the_counts_and_all_but_have_their_own_filter() {
        let mut inp = input();
        let mut ost = game("7", "Hades Soundtrack", Status::Never, 0.0);
        ost.not_game = true;
        ost.kind_label = Some("Soundtrack".into());
        let mut demo = game("8", "Some Demo", Status::Never, 0.0);
        demo.kind_label = Some("Demo".into());
        inp.games.extend([ost, demo]);
        let v = build(Lang::English, &inp);
        let facet = |k: &str| v.filters.statuses.iter().find(|s| s.key == k).unwrap();
        assert_eq!((facet("all").count, facet("notgame").count, facet("notgame").label.as_str()), (5, 1, "Not games"));
        assert_eq!((v.total, v.title.as_str()), (5, "5 games"), "the header counts games only");
        assert_eq!(v.band.iter().find(|b| b.key == "never").unwrap().count, 2, "the band skips not-games: Disco Elysium and the demo");
        let t = tile_of(&v, "7");
        assert_eq!((t.filter_keys.as_slice(), t.badge_label.as_str(), t.meta.as_str()), (["notgame".to_string()].as_slice(), "Soundtrack", "Not counted as a game"));
        assert!(t.search_text.contains("soundtrack"));
        assert_eq!(tile_of(&v, "8").filter_keys[0], "all", "a demo stays in the Library, labelled");
        assert!(tile_of(&v, "8").sub.starts_with("Demo"));
        assert_eq!(v.filters.stores.iter().map(|s| s.count).sum::<u32>(), 5, "store facets count games only");
    }

    #[test]
    fn meta_lines_follow_the_markup() {
        let v = build(Lang::English, &input());
        assert_eq!(tile_of(&v, "1").meta, "11.7h left · 70%");
        assert_eq!(tile_of(&v, "2").meta, "Finished in 30h");
        assert_eq!(tile_of(&v, "3").meta, "14h played");
        assert_eq!(tile_of(&v, "4").meta, "Never played · ~24h");
        assert_eq!(tile_of(&v, "6").meta, "Out now · 78% match");
        assert_eq!(tile_of(&v, "1").up_next_label.as_deref(), Some("#1"));
    }

    #[test]
    fn ranks_are_a_permutation_per_sort() {
        let v = build(Lang::English, &input());
        let mut a: Vec<u32> = v.tiles.iter().map(|t| t.ranks.a_to_z).collect();
        a.sort();
        assert_eq!(a, (0..6).collect::<Vec<u32>>());
        assert_eq!(tile_of(&v, "1").ranks.suggested, 0);
        assert_eq!(tile_of(&v, "2").ranks.most_played, 0);
        assert_eq!(tile_of(&v, "6").ranks.release, Some(0));
        assert_eq!(tile_of(&v, "2").ranks.release, None);
    }

    #[test]
    fn z_to_a_is_a_to_z_reversed() {
        let v = build(Lang::English, &input());
        assert!(v.tiles.iter().all(|t| t.ranks.a_to_z + t.ranks.z_to_a == 5));
        assert_eq!(v.sorts.last().map(|s| (s.key.as_str(), s.label.as_str())), Some(("z_to_a", "Z to A")));
    }

    #[test]
    fn the_platform_filter_adds_the_phone_and_every_other_device_a_game_was_played_on() {
        let mut inp = input();
        inp.games[0].platforms = vec!["Windows".into()];
        inp.games[0].devices = vec!["PC".into(), "Switch".into()];
        inp.games[1].phone_play = true;
        inp.games[1].devices = vec!["PS5".into()];
        inp.games[2].devices = vec!["Phone".into()];
        let v = build(Lang::English, &inp);
        let facets: Vec<(String, u32)> = v.filters.platforms.iter().map(|c| (c.value.clone(), c.count)).collect();
        assert_eq!(facets, [("Windows".to_string(), 1), ("Phone".to_string(), 2), ("PS5".to_string(), 1), ("Switch".to_string(), 1)], "no PC entry, one Phone chip for both ways a game counts as phone play");
    }

    #[test]
    fn platform_and_feature_facets_list_only_what_games_have_in_the_filter_order() {
        let mut inp = input();
        inp.games[0].platforms = vec!["Windows".into(), "Linux".into()];
        inp.games[0].features = vec!["Single Player".into(), "Co-op".into()];
        inp.games[1].platforms = vec!["Windows".into()];
        inp.games[1].features = vec!["Single Player".into(), "VR".into()];
        inp.games[4].features = vec!["MMO".into()];
        let v = build(Lang::English, &inp);
        let facets = |f: &[ChoiceFacet]| f.iter().map(|c| (c.value.clone(), c.count)).collect::<Vec<_>>();
        assert_eq!(facets(&v.filters.platforms), [("Windows".to_string(), 2), ("Linux".to_string(), 1)]);
        assert_eq!(facets(&v.filters.features), [("Co-op".to_string(), 1), ("Single Player".to_string(), 2), ("VR".to_string(), 1)], "the hidden game's MMO is not counted");
        assert!(tile_of(&v, "1").search_text.contains("co-op"));
        assert!(build(Lang::English, &input()).filters.features.is_empty(), "no store has said: no section");
    }

    #[test]
    fn least_left_puts_games_without_an_estimate_last() {
        let v = build(Lang::English, &input());
        assert_eq!(tile_of(&v, "1").ranks.least_left, 0);
        assert_eq!(tile_of(&v, "4").ranks.least_left, 1);
    }

    #[test]
    fn search_text_follows_the_search_rule() {
        let v = build(Lang::English, &input());
        let t = tile_of(&v, "1");
        assert!(matches_haystack("platformer steam", &t.search_text));
        assert!(matches_haystack("couch playing", &t.search_text));
        assert!(!matches_haystack("gog", &t.search_text));
    }

    #[test]
    fn facets_count_visible_owned_games_and_keep_empty_shelves() {
        let v = build(Lang::English, &input());
        assert_eq!(v.filters.shelves.iter().map(|s| (s.value.as_str(), s.count)).collect::<Vec<_>>(), [("Couch", 1), ("Empty", 0)]);
        assert_eq!(v.filters.stores[0].count, 4);
        assert_eq!(v.filters.time_for_you[0].count, 4);
        let bucket = |b| v.filters.time_for_you.iter().find(|f| f.bucket == Some(b)).unwrap().count;
        assert_eq!((bucket(TimeBucket::From15To30), bucket(TimeBucket::Over30)), (1, 1));
    }

    fn installed_game(appid: &str, name: &str, status: Status, played: f64) -> LibraryGame {
        LibraryGame { installed: true, installed_source: Some("Steam".into()), ..game(appid, name, status, played) }
    }

    fn order_by(v: &LibraryView, rank: impl Fn(&SortRanks) -> u32) -> Vec<String> {
        let mut tiles: Vec<&LibraryTile> = v.tiles.iter().collect();
        tiles.sort_by_key(|t| rank(&t.ranks));
        tiles.into_iter().map(|t| t.appid.clone()).collect()
    }

    #[test]
    fn suggested_lifts_installed_games_and_keeps_each_groups_own_order() {
        let before = build(Lang::English, &input());
        let plain = order_by(&before, |r| r.suggested);
        let mut inp = input();
        for id in ["3", "4"] {
            let g = inp.games.iter_mut().find(|g| g.appid == id).unwrap();
            g.installed = true;
            g.installed_source = Some("GOG".into());
        }
        let after = build(Lang::English, &inp);
        let lifted = order_by(&after, |r| r.suggested);
        let rest: Vec<&String> = plain.iter().filter(|a| *a != "3" && *a != "4").collect();
        let tail: Vec<&String> = lifted.iter().skip(2).collect();
        assert_eq!(tail, rest, "the games that are not installed keep today's relative order");
        let head: Vec<&String> = plain.iter().filter(|a| *a == "3" || *a == "4").collect();
        assert_eq!(lifted.iter().take(2).collect::<Vec<_>>(), head, "installed games keep their relative order too");
    }

    #[test]
    fn the_installed_sort_is_a_permutation_with_installed_games_first_and_ties_by_name() {
        let mut inp = input();
        inp.games.push(installed_game("10", "Zelda", Status::Never, 0.0));
        inp.games.push(installed_game("11", "Abzu", Status::Never, 0.0));
        let v = build(Lang::English, &inp);
        let mut ranks: Vec<u32> = v.tiles.iter().map(|t| t.ranks.installed).collect();
        ranks.sort();
        assert_eq!(ranks, (0..v.tiles.len() as u32).collect::<Vec<_>>());
        let order = order_by(&v, |r| r.installed);
        assert_eq!(&order[..2], ["11", "10"], "installed group is A to Z");
        assert!(v.sorts.iter().any(|s| s.key == "installed" && s.label == "Installed first"));
        assert_eq!(v.sorts[0].key, "suggested");
    }

    fn installed_sort_order(games: Vec<LibraryGame>) -> Vec<String> {
        let mut inp = input();
        inp.games = games;
        order_by(&build(Lang::English, &inp), |r| r.installed)
    }

    #[test]
    fn installed_sort_puts_installed_a_to_z_then_the_rest_a_to_z_ignoring_case() {
        let order = installed_sort_order(vec![
            game("1", "zeta", Status::Never, 0.0),
            installed_game("2", "Mango", Status::Playing, 50.0),
            game("3", "Alpha", Status::Never, 0.0),
            installed_game("4", "apple", Status::Finished, 1.0),
            game("5", "beta", Status::Playing, 90.0),
        ]);
        assert_eq!(order, ["4", "2", "3", "5", "1"]);
    }

    #[test]
    fn installed_sort_counts_a_multi_copy_game_installed_when_any_copy_is_and_ties_by_appid() {
        let mut multi = installed_game("9", "Same", Status::Never, 0.0);
        multi.copies = 3;
        multi.stores = vec!["Steam".into(), "GOG".into(), "Epic".into()];
        let order = installed_sort_order(vec![
            game("8", "Same", Status::Never, 0.0),
            installed_game("7", "Same", Status::Never, 0.0),
            multi,
            game("1", "Aaa", Status::Never, 0.0),
        ]);
        assert_eq!(order, ["7", "9", "1", "8"]);
    }

    #[test]
    fn installed_is_a_filter_and_a_stat_not_a_status_so_the_band_still_partitions() {
        let mut inp = input();
        inp.games.push(installed_game("10", "Zelda", Status::Never, 0.0));
        let mut hidden = installed_game("12", "Hidden Gem", Status::Never, 0.0);
        hidden.hidden = true;
        inp.games.push(hidden);
        inp.games[1].installed = true;
        let v = build(Lang::English, &inp);
        assert_eq!((v.installed.count, v.installed.label.as_str(), v.installed.share_label.as_str()), (2, "Installed", "40% of library"));
        assert!(v.band.iter().all(|b| b.key != "installed"), "the split bar has no installed segment");
        let statuses: u32 = v.band.iter().filter(|b| b.key != "queue").map(|b| b.count).sum();
        assert_eq!(statuses, v.total, "the status segments still add up to the library");
        let facet = |k: &str| v.filters.statuses.iter().find(|s| s.key == k).unwrap();
        assert_eq!((facet("installed").count, facet("installed").label.as_str()), (2, "Installed"));
        assert_eq!(tile_of(&v, "10").filter_keys, ["all", "never", "installed"]);
        assert_eq!(tile_of(&v, "12").filter_keys, ["hidden"], "a hidden installed game is not counted");
        assert_eq!(tile_of(&v, "10").installed_label.as_deref(), Some("Installed · Steam"));
        assert_eq!(tile_of(&v, "3").installed_label, None);
    }

    #[test]
    fn the_empty_library_copy_comes_from_the_texts() {
        let t = texts(Lang::English);
        assert_eq!(t.empty_title, "Your library is empty");
        assert!(t.empty_body.starts_with("Connect stores"));
    }

    #[test]
    fn thousands_get_commas() {
        assert_eq!(thousands(Lang::English, 1250), "1,250");
        assert_eq!(thousands(Lang::English, 999), "999");
        assert_eq!(join_and(Lang::English, &["Steam".into(), "GOG".into(), "Local".into()]), "Steam, GOG and Local");
    }

    #[test]
    fn phone_play_is_a_tile_flag_a_filter_key_and_a_chip_count() {
        let mut inp = LibraryInput { today: today(), games: vec![game("1", "A", Status::Playing, 1.0), game("2", "B", Status::Never, 0.0), game("3", "C", Status::Never, 0.0)], shelves: vec![] };
        inp.games[0].phone_play = true;
        inp.games[2].phone_play = true;
        inp.games[2].hidden = true;
        let v = build(Lang::English, &inp);
        assert_eq!((v.phone.count, v.phone.label.as_str(), v.phone.share_label.as_str()), (1, "This phone", "50% of library"));
        assert_eq!(v.phone_elsewhere, "On your phone");
        assert!(v.tiles[0].phone_play && v.tiles[0].filter_keys.contains(&"phone".to_string()));
        assert!(!v.tiles[1].phone_play && !v.tiles[1].filter_keys.contains(&"phone".to_string()));
        assert!(!v.tiles[2].filter_keys.contains(&"phone".to_string()), "a hidden game is out of the chip");
    }

    #[test]
    fn phone_play_names_its_devices() {
        let mut g = game("9", "Genshin", Status::Playing, 12.0);
        g.devices = vec!["Phone".into(), "PC".into()];
        assert_eq!(meta_line(Lang::English, &g, today()), "Phone + PC · 12h");
    }
}
