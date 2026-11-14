// Builds the Year view from a scratch copy of the real database (migrated to
// v20 first) and prints a summary, then the whole view, for sanity checks.
mod common;

use anyhow::Result;
use moth_core::year_view::{YearQuery, YearWindow};
use moth_lib::{repo, year};

fn kf(k: &moth_core::year_view::KeyFigure) -> String {
    format!("{} {}", k.value, k.label)
}

fn print_tabs(view: &moth_core::year_view::YearView) {
    let g = &view.games;
    println!("\n=== Games ===");
    println!("records: {:?}", g.records.as_ref().map(|r| r.cards.iter().map(|c| format!("{} {} ({})", c.label, c.value, c.sub)).collect::<Vec<_>>()));
    println!("comebacks: {:?}", g.comebacks.as_ref().map(|c| c.items.iter().map(|i| format!("{} {}", i.game.name, i.gap_label)).collect::<Vec<_>>()));
    println!("treemap: {:?}", g.treemap.as_ref().map(|t| (kf(&t.key), t.tiles.len())));
    println!("spans: {:?}", g.spans.as_ref().map(|t| (kf(&t.key), &t.note, t.rows.len())));
    println!("hltb: {:?}", g.hltb.as_ref().map(|t| (kf(&t.key), t.rows.len())));
    let c = &view.collection;
    println!("\n=== Collection ===");
    println!("summary: {:?}", c.summary.as_ref().map(|s| (&s.lead, &s.limits)));
    println!("flow: {:?}", c.flow.as_ref().map(|t| (kf(&t.key), &t.note, t.months.len())));
    println!("era: {:?}", c.era.as_ref().map(|t| (kf(&t.key), &t.note, t.columns.len())));
    println!("shelf: {:?}", c.shelf.as_ref().map(|t| (kf(&t.key), t.rows.len())));
    println!("people: {:?}", c.people.as_ref().map(|t| (kf(&t.key), &t.note)));
    println!("lengths: {:?}", c.lengths.as_ref().map(|t| (kf(&t.key), &t.note)));
    let p = &view.platforms;
    println!("\n=== Platforms ({}) ===", p.window_label);
    println!("stores: {:?}", p.stores.as_ref().map(|t| (kf(&t.key), t.cards.iter().map(|c| format!("{} {} {}", c.name, c.hours_label, c.share_label)).collect::<Vec<_>>())));
    println!("devices: {:?}", p.devices.as_ref().map(|t| (kf(&t.key), &t.note)));
    println!("library: {:?}", p.library.as_ref().map(|t| (kf(&t.key), &t.note, t.rows.iter().map(|r| format!("{} {}", r.name, r.owned_label)).collect::<Vec<_>>())));
    println!("games: {:?}", p.games.as_ref().map(|t| (kf(&t.key), &t.note)));
    let t = &view.taste;
    println!("\n=== Taste ===");
    println!("hero: {:?}", t.hero.as_ref().map(|h| (&h.sentence, h.tags.iter().map(|t| &t.label).collect::<Vec<_>>())));
    println!("genres: {:?}", t.genres.as_ref().map(|g| (kf(&g.key), &g.note, g.tiles.iter().map(|t| format!("{} {}", t.genre, t.share_label)).collect::<Vec<_>>())));
    println!("backlog: {:?}", t.backlog.as_ref().map(|b| b.cards.iter().map(|c| format!("{} {} {}", c.game.name, c.match_label, c.why)).collect::<Vec<_>>()));
}

fn main() -> Result<()> {
    let scratch = common::Scratch::from_real_data("year")?;
    let conn = scratch.open_checked("sessions")?;
    let rows = repo::load_sessions(&conn)?;
    let minutes: f64 = rows.iter().map(|r| r.minutes.unwrap_or(0.0)).sum();
    let kinds = rows.iter().fold(std::collections::BTreeMap::new(), |mut m, r| {
        *m.entry((r.kind.clone(), r.source.clone().unwrap_or_default())).or_insert(0) += 1;
        m
    });
    println!("sessions: {} totalling {:.1}h; kinds/sources: {kinds:?}", rows.len(), minutes / 60.0);
    println!("undated (excluded from Year): {:?}", year::undated_counts(&conn)?);
    println!("tracking_since: {}", repo::load_profile(&conn)?.tracking_since);

    let view = year::build_view(&conn, &scratch.dir, YearQuery::default())?;
    let c = &view.card;
    println!("\n=== summary ===");
    println!("watching note: {:?}", view.watching_note);
    println!("card: {} | {} | {} | delta {:?}", c.kicker, c.hours_label, c.range_label, c.delta.as_ref().map(|d| &d.label));
    println!("sentence: {}", c.sentence);
    println!("stats: {:?}", c.stats.iter().map(|s| format!("{} {} ({})", s.value, s.label, s.sub)).collect::<Vec<_>>());
    println!("top: {:?}", c.top.iter().map(|t| format!("{} {}", t.name, t.hours_label)).collect::<Vec<_>>());
    println!("months: {:?}", view.overview.months.iter().map(|m| format!("{} {}", m.label, m.hours_label)).collect::<Vec<_>>());
    println!("lead: {}", view.overview.lead);
    if let Some(ch) = &view.overview.chapter {
        println!("chapter: {} | {} | finished {} | started {}", ch.kicker, ch.title, ch.finished.len(), ch.started.len());
    }
    let t = &view.time;
    println!("heat: {:?}", t.heat.as_ref().map(|h| (&h.key.value, h.weeks.len())));
    println!("running: {:?}", t.running.as_ref().map(|r| (&r.key.value, &r.note, r.last_year.is_some())));
    println!("months chart: {:?}", t.months.as_ref().map(|m| (&m.key.value, &m.note)));
    println!("hour of day: {:?}", t.hours.as_ref().map(|h| (&h.key.value, &h.peak_label)));
    println!("your week: {:?}", t.week.as_ref().map(|w| (&w.key.value, &w.key.label)));
    println!("lengths: {:?}", t.lengths.as_ref().map(|l| (&l.key.value, &l.note)));
    let w = &view.sessions.week;
    println!("week: {} {} | key {:?} | has_prev {}", w.title, w.range, w.key.as_ref().map(|k| &k.value), w.has_prev);
    println!("timeline days this week: {}", view.sessions.days.len());

    let world = moth_lib::library::World::load(&conn, &scratch.dir)?;
    let games = year::input(&conn, &world, YearQuery::default())?.games;
    let added = games.iter().filter(|g| matches!(g.acquired, moth_core::year_view::Acquired::Added(_))).count();
    let had = games.iter().filter(|g| g.acquired == moth_core::year_view::Acquired::AlreadyHad).count();
    println!("\nrelease_dates entries in scratch: {}", world.release.len());
    println!("games {}: with release year {}, HLTB main {}, tags {}, already had {had}, added {added}", games.len(), games.iter().filter(|g| g.release_year.is_some()).count(), games.iter().filter(|g| g.hltb_main.is_some()).count(), games.iter().filter(|g| !g.tags.is_empty()).count());
    print_tabs(&view);

    let month = year::build_view(&conn, &scratch.dir, YearQuery { window: YearWindow::Month, month: -1, ..Default::default() })?;
    println!("last month card: {} | {} | {}", month.card.kicker, month.card.hours_label, month.card.range_label);

    println!("\n=== YearView (year window) ===\n{}", serde_json::to_string_pretty(&view)?);
    Ok(())
}
