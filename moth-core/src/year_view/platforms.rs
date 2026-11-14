//! The Platforms tab (shown as "Stores"): stores, devices, the library by store and games grouped
//! by status (v20 §8.4). In the all-time window, hours from before Moth join
//! the store they belong to (known from the appid) and sit under "Unknown
//! device", since they have no day and no device.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;

use super::facts::{Ctx, WindowFacts};
use super::overview::CoverRef;
use super::shared::{cover, join_clauses, key, sentence_case, share_label, status_color, status_key, status_of, StatusKey, GREY, VIOLET};
use super::time::KeyFigure;
use super::{YearGame, YearSession, YearWindow};
use crate::devices::device_icon;
use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::status::Status;

const STORE_COVERS: usize = 5;
const MIN_SITTINGS: usize = 3;
const MANUAL: &str = "Manual";

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StoreCard {
    pub name: String,
    /// The markup's store colour (`vPlatforms` `SC`); never amber.
    pub color: String,
    pub hours: f64,
    pub hours_label: String,
    pub share: f64,
    /// "73%"
    pub share_label: String,
    pub sessions: usize,
    /// "session" or "sessions", to go with the count.
    pub sessions_word: String,
    pub games: usize,
    pub games_word: String,
    /// "1.3h"
    pub sitting_label: String,
    pub covers: Vec<CoverRef>,
    pub top: bool,
    /// One line on what the card holds, for the cards that need one (Other); `None` otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub hint: Option<String>,
    /// All time only: "40.2h before Moth", the part of `hours` no session accounts for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub before_label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlatformsStores {
    pub key: KeyFigure,
    pub note: String,
    /// What a store is next to what a device is, one sentence for the tab's footer.
    pub definition: String,
    pub cards: Vec<StoreCard>,
    pub caption: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DeviceRow {
    pub name: String,
    /// Phosphor name without `ph-`.
    pub icon: String,
    pub color: String,
    pub hours: f64,
    pub hours_label: String,
    /// "241.3h · 66% of hours"
    pub line: String,
    pub share: f64,
    /// Bar length against the biggest device, 0-1.
    pub fraction: f64,
    pub sessions_label: String,
    pub sitting_label: String,
    pub top: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlatformsDevices {
    /// "Where you played"; the panel's title on the Time tab.
    pub title: String,
    pub key: KeyFigure,
    pub note: String,
    /// What a device is next to what a store is, one sentence for the panel's footer.
    pub definition: String,
    pub rows: Vec<DeviceRow>,
    pub caption: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LibrarySegment {
    pub status: String,
    pub color: String,
    pub count: usize,
    /// Share of the store's games, 0-1.
    pub fraction: f64,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct LibraryRow {
    pub name: String,
    pub owned: usize,
    /// "902 owned"
    pub owned_label: String,
    /// "65% opened"
    pub opened_label: String,
    pub rate: f64,
    pub rate_label: String,
    pub segments: Vec<LibrarySegment>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlatformsLibrary {
    pub key: KeyFigure,
    pub note: String,
    pub legend: Vec<StatusKey>,
    pub rows: Vec<LibraryRow>,
    pub caption: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StatusGame {
    pub game: CoverRef,
    pub tip: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct StatusGroup {
    pub status: StatusKey,
    /// Lit covers are the ones still being played.
    pub lit: bool,
    pub games: Vec<StatusGame>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlatformsGames {
    pub kicker: String,
    pub key: KeyFigure,
    pub note: String,
    pub groups: Vec<StatusGroup>,
    pub caption: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlatformsView {
    /// "this year" or "this month".
    pub window_label: String,
    pub stores: Option<PlatformsStores>,
    pub devices: Option<PlatformsDevices>,
    pub library: Option<PlatformsLibrary>,
    pub games: Option<PlatformsGames>,
}

const OTHER: &str = "Other";

/// Games with no store of their own (hand-added, STOVE, miHoYo, emulators) share the card of unknown stores.
fn store_group(store: &str) -> &str {
    if store == "Local" {
        OTHER
    } else {
        store
    }
}

fn store_key(s: &YearSession) -> &str {
    if s.kind == "manual" {
        MANUAL
    } else {
        store_group(s.store.as_str())
    }
}

fn store_name(lang: Lang, k: &str) -> String {
    match k {
        MANUAL => tr(lang, "Logged by hand"),
        other => other.to_string(),
    }
}

/// Devices are Moth installs connected to the app; stores are where a game comes from. The same words the README and Settings use.
fn definition(lang: Lang) -> String {
    tr(lang, "Devices are the Moth installs connected to the app. Stores are where the game comes from: Steam, GOG, Epic, Google Play (Android), PlayStation, Xbox, Switch or Other.")
}

/// Store colours live with the store facts (`stores`); hand-logged play has its own.
fn store_color(k: &str) -> &'static str {
    if k == MANUAL {
        "#4a4560"
    } else {
        crate::stores::color_for_name(k)
    }
}

fn device_color(d: &str) -> &'static str {
    match d {
        "Steam Deck" => "#e7a6d8",
        "Phone" => "#ebe4ff",
        "Xbox Series X" => "#e38fa0",
        d if crate::devices::is_playstation(d) => "#8f6bff",
        "Switch" => "#857f9d",
        "Cloud · Xbox" => "#7fd4c4",
        "Cloud · GeForce NOW" => "#8fb3ff",
        _ => VIOLET,
    }
}

const UNKNOWN_DEVICE: &str = "Unknown device";

#[derive(Default)]
struct Tally<'a> {
    hours: f64,
    sessions: usize,
    games: BTreeMap<&'a str, f64>,
    /// Hours from before Moth, inside `hours`; no session accounts for them.
    before: f64,
}

impl Tally<'_> {
    fn dated(&self) -> f64 {
        self.hours - self.before
    }
}

fn sort_tallies(rows: &mut [(&str, Tally)]) {
    rows.sort_by(|a, b| b.1.hours.total_cmp(&a.1.hours).then(a.0.cmp(b.0)));
}

/// Hours from before Moth join the tally of whichever key `by` gives their game.
fn add_before<'a>(mut rows: Vec<(&'a str, Tally<'a>)>, w: &'a WindowFacts, by: impl Fn(&str) -> &'a str) -> Vec<(&'a str, Tally<'a>)> {
    for (appid, h) in &w.pre_moth {
        let k = by(appid);
        let at = rows.iter().position(|(name, _)| *name == k).unwrap_or_else(|| {
            rows.push((k, Tally::default()));
            rows.len() - 1
        });
        let t = &mut rows[at].1;
        t.hours += h;
        t.before += h;
        *t.games.entry(appid.as_str()).or_default() += h;
    }
    sort_tallies(&mut rows);
    rows
}

fn sitting(t: &Tally) -> String {
    if t.sessions == 0 {
        "–".to_string()
    } else {
        fh(t.dated() / t.sessions as f64)
    }
}

fn tally<'a>(sessions: &[&'a YearSession], by: impl Fn(&'a YearSession) -> &'a str) -> Vec<(&'a str, Tally<'a>)> {
    let mut map: BTreeMap<&str, Tally> = BTreeMap::new();
    for s in sessions {
        let t = map.entry(by(s)).or_default();
        t.hours += s.minutes / 60.0;
        t.sessions += 1;
        *t.games.entry(s.appid.as_str()).or_default() += s.minutes / 60.0;
    }
    let mut out: Vec<_> = map.into_iter().collect();
    out.sort_by(|a, b| b.1.hours.total_cmp(&a.1.hours).then(a.0.cmp(b.0)));
    out
}

fn top_covers(ctx: &Ctx, games: &BTreeMap<&str, f64>) -> Vec<CoverRef> {
    let mut ranked: Vec<(&&str, &f64)> = games.iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(a.1).then(a.0.cmp(b.0)));
    ranked.into_iter().take(STORE_COVERS).map(|(a, _)| cover(ctx, a)).collect()
}

fn when(ctx: &Ctx) -> String {
    let lang = ctx.lang();
    match ctx.input.query.window {
        YearWindow::Month => tr(lang, "this month"),
        YearWindow::Year => tr(lang, "this year"),
        YearWindow::All => tr(lang, "in all"),
    }
}

fn store_note(lang: Lang, rows: &[StoreCard], when: &str) -> String {
    let first = &rows[0];
    let next = rows.get(1).map_or(String::new(), |n| format!(" {}", tr_with(lang, "{} is next at {}.", &[&n.name, &share_label(n.share)])));
    format!("{}{next}", tr_with(lang, "{} carried {} of your hours {}.", &[&first.name, &share_label(first.share), when]))
}

fn stores(ctx: &Ctx, w: &WindowFacts) -> Option<PlatformsStores> {
    let lang = ctx.lang();
    let total = w.hours;
    let rows = add_before(tally(&w.sessions, store_key), w, |appid| store_group(ctx.game(appid).and_then(|g| g.stores.first()).map_or_else(|| crate::stores::store_of(appid), String::as_str)));
    if rows.is_empty() || total <= 0.0 {
        return None;
    }
    let cards: Vec<StoreCard> = rows
        .iter()
        .enumerate()
        .map(|(i, (k, t))| StoreCard {
            name: store_name(lang, k),
            color: store_color(k).into(),
            hours: t.hours,
            hours_label: fh(t.hours),
            share: t.hours / total,
            share_label: share_label(t.hours / total),
            sessions: t.sessions,
            sessions_word: tr_plural(lang, t.sessions as i64, "session", "sessions"),
            games: t.games.len(),
            games_word: tr_plural(lang, t.games.len() as i64, "game", "games"),
            sitting_label: sitting(t),
            covers: top_covers(ctx, &t.games),
            top: i == 0,
            hint: (*k == OTHER).then(|| tr(lang, "Games with no store of their own: added by hand, from STOVE or miHoYo, or played through an emulator.")),
            before_label: (t.before > 0.0).then(|| tr_with(lang, "{} before Moth", &[&fh(t.before)])),
        })
        .collect();
    Some(PlatformsStores {
        key: key(share_label(cards[0].share), tr_with(lang, "on {}", &[&cards[0].name])),
        note: store_note(lang, &cards, &when(ctx)),
        definition: definition(lang),
        cards,
        caption: if w.has_pre_moth() {
            tr(lang, "Hours Moth recorded plus hours from before Moth, split by the store each game belongs to. Time you logged by hand has its own card.")
        } else {
            tr(lang, "Hours Moth recorded, split by the store each game launched from. Time you logged by hand has its own card.")
        },
    })
}

fn device_note(lang: Lang, rows: &[DeviceRow], tallies: &[(&str, Tally)]) -> String {
    let mut sitting: Vec<(&str, f64)> = tallies.iter().filter(|(_, t)| t.sessions >= MIN_SITTINGS).map(|(d, t)| (*d, t.hours / t.sessions as f64)).collect();
    sitting.sort_by(|a, b| a.1.total_cmp(&b.1));
    match (sitting.first(), sitting.last()) {
        (Some(short), Some(long)) if sitting.len() > 1 => {
            let name = |d: &str| if d == UNKNOWN_DEVICE { tr(lang, "Unknown device") } else { d.to_string() };
            tr_with(lang, "{} is where the short sessions happen: {} a sitting, against {} on {}.", &[&name(short.0), &fh(short.1), &fh(long.1), &name(long.0)])
        }
        _ => {
            let best = rows.iter().zip(tallies).find(|(_, (d, _))| *d != UNKNOWN_DEVICE).map_or(&rows[0], |(r, _)| r);
            tr_with(lang, "{} is where you play most.", &[&best.name])
        }
    }
}

pub(super) fn devices(lang: Lang, w: &WindowFacts) -> Option<PlatformsDevices> {
    let total = w.hours;
    let tallies = add_before(tally(&w.sessions, |s| s.device.as_str()), w, |_| UNKNOWN_DEVICE);
    if tallies.is_empty() || total <= 0.0 {
        return None;
    }
    let max = tallies[0].1.hours;
    let rows: Vec<DeviceRow> = tallies
        .iter()
        .enumerate()
        .map(|(i, (d, t))| DeviceRow {
            name: if *d == UNKNOWN_DEVICE { tr(lang, "Unknown device") } else { d.to_string() },
            icon: if *d == UNKNOWN_DEVICE { "question" } else { device_icon(d) }.into(),
            color: if *d == UNKNOWN_DEVICE { GREY } else { device_color(d) }.into(),
            hours: t.hours,
            hours_label: fh(t.hours),
            line: tr_with(lang, "{} · {} of hours", &[&fh(t.hours), &share_label(t.hours / total)]),
            share: t.hours / total,
            fraction: t.hours / max,
            sessions_label: if *d == UNKNOWN_DEVICE && t.sessions == 0 { tr(lang, "from before Moth") } else { tr_plural(lang, t.sessions as i64, "{} session", "{} sessions") },
            sitting_label: sitting(t),
            top: i == 0,
        })
        .collect();
    Some(PlatformsDevices {
        title: tr(lang, "Where you played"),
        definition: definition(lang),
        key: key(share_label(rows[0].share), tr_with(lang, "on {}", &[&rows[0].name])),
        note: device_note(lang, &rows, &tallies),
        rows,
        caption: if w.has_pre_moth() {
            tr(lang, "The device each session ran on, as the store reports it. Hours from before Moth have no device and are counted as Unknown device.")
        } else {
            tr(lang, "The device each session ran on, as the store reports it. Hours from before Moth have no device and are left out.")
        },
    })
}

/// A store needs this many opened games before its finish rate is compared with the others.
const MIN_RANKED_STARTED: usize = 3;

const LIBRARY_ORDER: [Status; 6] = [Status::Finished, Status::Playing, Status::Endless, Status::Aside, Status::Dropped, Status::Never];

fn counts(games: &[&YearGame]) -> HashMap<Status, usize> {
    let mut out = HashMap::new();
    for g in games {
        *out.entry(status_of(g)).or_default() += 1;
    }
    out
}

/// Finished and opened games, leaving out what was finished before Moth.
fn finish_rate(games: &[&YearGame], c: &HashMap<Status, usize>) -> f64 {
    let before = games.iter().filter(|g| g.finished_before_moth && status_of(g) == Status::Finished).count();
    let started = games.len() - c.get(&Status::Never).copied().unwrap_or(0) - before;
    if started == 0 {
        return 0.0;
    }
    (c.get(&Status::Finished).copied().unwrap_or(0) - before) as f64 / started as f64
}

fn library_row(lang: Lang, store: &str, games: &[&YearGame]) -> LibraryRow {
    let c = counts(games);
    let n = games.len();
    let never = c.get(&Status::Never).copied().unwrap_or(0);
    let started = n - never;
    let rate = finish_rate(games, &c);
    LibraryRow {
        name: store_name(lang, store),
        owned: n,
        owned_label: tr_with(lang, "{} owned", &[&n.to_string()]),
        opened_label: tr_with(lang, "{} opened", &[&share_label(started as f64 / n as f64)]),
        rate,
        rate_label: share_label(rate),
        segments: LIBRARY_ORDER
            .iter()
            .map(|s| {
                let count = c.get(s).copied().unwrap_or(0);
                LibrarySegment { status: s.key().into(), color: status_color(*s).into(), count, fraction: count as f64 / n as f64 }
            })
            .collect(),
    }
}

fn library_note(lang: Lang, rows: &[LibraryRow], all: &[&YearGame], by_store: &BTreeMap<&str, Vec<&YearGame>>, rate: f64) -> String {
    let never = all.iter().filter(|g| status_of(g) == Status::Never).count();
    let started_in = |name: &str| by_store.iter().find(|(s, _)| store_name(lang, s) == name).map_or(0, |(_, g)| g.iter().filter(|g| status_of(g) != Status::Never).count());
    let mut sorted: Vec<&LibraryRow> = rows.iter().filter(|r| started_in(&r.name) >= MIN_RANKED_STARTED).collect();
    sorted.sort_by(|a, b| b.rate.total_cmp(&a.rate));
    let spread = match (sorted.first(), sorted.last()) {
        (Some(hi), Some(lo)) if sorted.len() > 1 => format!(" {}", tr_with(lang, "{} is highest at {}, {} lowest at {}.", &[&hi.name, &hi.rate_label, &lo.name, &lo.rate_label])),
        _ => String::new(),
    };
    let unopened = by_store.iter().map(|(s, g)| (s, g.iter().filter(|g| status_of(g) == Status::Never).count())).max_by_key(|(_, n)| *n);
    let unopened_note = if never == 0 {
        String::new()
    } else {
        let one = never == 1;
        let all_on = unopened.filter(|(_, n)| *n > 0 && by_store.len() > 1);
        let line = match (one, all_on) {
            (true, Some((s, _))) => tr_with(lang, "1 game has never been opened, all on {}.", &[&store_name(lang, s)]),
            (true, None) => tr(lang, "1 game has never been opened."),
            (false, Some((s, n))) if n == never => tr_with(lang, "{} games have never been opened, all on {}.", &[&never.to_string(), &store_name(lang, s)]),
            (false, Some((s, n))) => tr_with(lang, "{} games have never been opened, {} of them on {}.", &[&never.to_string(), &n.to_string(), &store_name(lang, s)]),
            (false, None) => tr_with(lang, "{} games have never been opened.", &[&never.to_string()]),
        };
        format!(" {line}")
    };
    format!("{}{spread}{unopened_note}", tr_with(lang, "You finish {} of the games you start.", &[&share_label(rate)]))
}

fn library(ctx: &Ctx) -> Option<PlatformsLibrary> {
    let lang = ctx.lang();
    let all: Vec<&YearGame> = ctx.input.games.iter().collect();
    let mut by_store: BTreeMap<&str, Vec<&YearGame>> = BTreeMap::new();
    for g in &all {
        for s in g.stores.iter().map(|s| store_group(s)).collect::<BTreeSet<_>>() {
            by_store.entry(s).or_default().push(g);
        }
    }
    let c = counts(&all);
    let started = all.len() - c.get(&Status::Never).copied().unwrap_or(0);
    if all.is_empty() || started == 0 {
        return None;
    }
    let rate = finish_rate(&all, &c);
    let mut rows: Vec<LibraryRow> = by_store.iter().map(|(s, g)| library_row(lang, s, g)).collect();
    rows.sort_by(|a, b| b.owned.cmp(&a.owned).then(a.name.cmp(&b.name)));
    Some(PlatformsLibrary {
        key: key(share_label(rate), tr(lang, "finish rate")),
        note: library_note(lang, &rows, &all, &by_store, rate),
        legend: LIBRARY_ORDER.iter().map(|s| status_key(lang, *s, c.get(s).copied().unwrap_or(0))).collect(),
        rows,
        caption: tr(lang, "Every game you own, split by where you bought it and where it stands now. A game on two stores shows under both."),
    })
}

const GROUP_ORDER: [Status; 5] = [Status::Playing, Status::Finished, Status::Endless, Status::Aside, Status::Dropped];

fn status_groups(ctx: &Ctx, w: &WindowFacts) -> Vec<StatusGroup> {
    let lang = ctx.lang();
    GROUP_ORDER
        .iter()
        .filter_map(|s| {
            let games: Vec<StatusGame> = w
                .game_hours
                .iter()
                .filter(|(a, _)| ctx.game(a).is_some_and(|g| status_of(g) == *s))
                .map(|(a, h)| StatusGame { game: cover(ctx, a), tip: tr_with(lang, "{} · {}", &[&ctx.name(a), &fh(*h)]) })
                .collect();
            (!games.is_empty()).then(|| StatusGroup { status: status_key(lang, *s, games.len()), lit: *s == Status::Playing, games })
        })
        .collect()
}

fn games_note(lang: Lang, groups: &[StatusGroup], total: usize, when: &str) -> String {
    let n = |s: Status| groups.iter().find(|g| g.status.key == s.key()).map_or(0, |g| g.games.len());
    let mut clauses = vec![];
    for (status, text) in [
        (Status::Finished, 0),
        (Status::Aside, 1),
        (Status::Playing, 2),
        (Status::Dropped, 3),
    ] {
        let c = n(status);
        if c > 0 {
            let cs = c.to_string();
            clauses.push(match text {
                0 => tr_with(lang, "{} finished", &[&cs]),
                1 => tr_with(lang, "{} set aside", &[&cs]),
                2 => tr_with(lang, "{} still going", &[&cs]),
                _ => tr_with(lang, "{} dropped", &[&cs]),
            });
        }
    }
    match n(Status::Endless) {
        0 => {}
        1 => clauses.push(tr(lang, "1 endless one you keep coming back to")),
        c => clauses.push(tr_with(lang, "{} endless ones you keep coming back to", &[&c.to_string()])),
    }
    let head = tr_with(lang, "You played {} {}.", &[&tr_plural(lang, total as i64, "{} game", "{} games"), when]);
    if clauses.is_empty() {
        head
    } else {
        format!("{head} {}.", sentence_case(&join_clauses(lang, &clauses)))
    }
}

fn games(ctx: &Ctx, w: &WindowFacts) -> Option<PlatformsGames> {
    let lang = ctx.lang();
    let groups = status_groups(ctx, w);
    let total: usize = groups.iter().map(|g| g.games.len()).sum();
    if total == 0 {
        return None;
    }
    let w_label = when(ctx);
    Some(PlatformsGames {
        kicker: match ctx.input.query.window {
            YearWindow::Month => tr(lang, "This month's games"),
            YearWindow::All => tr(lang, "All your games"),
            YearWindow::Year => tr(lang, "This year's games"),
        },
        key: key(total.to_string(), tr(lang, "games played")),
        note: games_note(lang, &groups, total, &w_label),
        groups,
        caption: tr(lang, "Every game you played in this period, grouped by where it stands now. Lit covers are the ones you are still playing."),
    })
}

pub(crate) fn build(ctx: &Ctx, w: &WindowFacts) -> PlatformsView {
    PlatformsView { window_label: when(ctx), stores: stores(ctx, w), devices: devices(ctx.lang(), w), library: library(ctx), games: games(ctx, w) }
}

#[cfg(test)]
mod device_color_tests {
    use super::device_color;

    #[test]
    fn every_playstation_console_has_the_playstation_colour() {
        for d in ["PS5", "PS4", "PS3", "PS5 Pro"] {
            assert_eq!(device_color(d), "#8f6bff", "{d}");
        }
        assert_eq!(device_color("PSP"), crate::year_view::shared::VIOLET);
    }
}
