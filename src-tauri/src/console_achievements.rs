//! Console achievements (G4): PlayStation trophies after a PlayStation sync, and per-title Xbox
//! achievements after an Xbox read (OpenXBL with the person's key, or Xbox Live with the Microsoft
//! sign-in). Written to `achievements.json` in the shared shape (`moth_core::console_achievements`), so
//! the card's achievements tab shows them unchanged. The endpoints are unofficial and unverified; see
//! src-tauri/README.md "Console achievements".
//!
//! Every pass is best effort and gentle: it never fails the sync it rides on, asks at most `cap` titles
//! (those whose counts moved, or with no list yet), waits `pace` between titles, and stops at a rate
//! limit or after `FAILURES_IN_A_ROW` failures; what it did not reach is asked next time. Nothing is
//! written once Delete all has begun.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use moth_core::console_achievements::{due, entry, Candidate, Item};
use moth_core::psn_trophies::{self, TrophySet};
use moth_core::xbox::{self, XboxTitle};
use serde_json::{json, Map, Value};

/// Failed titles in a row after which a pass stops; the rest are asked next sync.
pub const FAILURES_IN_A_ROW: u32 = 3;

/// How hard one pass may go.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// Titles whose list is fetched in one pass.
    pub cap: usize,
    /// Wait between titles.
    pub between: Duration,
}

impl Pace {
    /// PlayStation and Xbox Live: up to 15 titles a pass, a third of a second apart.
    pub const CONSOLE: Pace = Pace { cap: 15, between: Duration::from_millis(350) };
    /// OpenXBL's free tier allows about 150 calls an hour; a sync's library read is one of them.
    pub const OPENXBL: Pace = Pace { cap: 10, between: Duration::from_millis(500) };
}

/// Why one call gave nothing usable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Miss {
    /// 429: stop the pass.
    RateLimited,
    /// The sign-in no longer works: stop the pass (the sync itself says so).
    SignIn,
    /// Anything else (a 404 for a title without trophies, a 5xx, an odd answer): count it.
    Failed,
}

/// What a pass did, for the log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    pub written: usize,
    pub failed: usize,
    pub linked: usize,
    pub stopped: Option<&'static str>,
}

fn load(data_dir: &Path) -> Result<Map<String, Value>> {
    Ok(crate::json_io::read_json(&data_dir.join("achievements.json"))?.as_object().cloned().unwrap_or_default())
}

fn save(data_dir: &Path, doc: Map<String, Value>) -> Result<()> {
    crate::json_io::write_json(&data_dir.join("achievements.json"), &Value::Object(doc))
}

/// Runs `fetch` for each due title, pacing and stopping as described above.
fn each(appids: &[String], pace: Pace, stopped: &dyn Fn() -> bool, out: &mut Outcome, mut fetch: impl FnMut(&str) -> Result<(), Miss>) {
    let mut in_a_row = 0;
    for (i, appid) in appids.iter().enumerate() {
        if stopped() {
            out.stopped = Some("stopped");
            return;
        }
        if i > 0 {
            std::thread::sleep(pace.between);
        }
        match fetch(appid) {
            Ok(()) => {
                out.written += 1;
                in_a_row = 0;
            }
            Err(Miss::RateLimited) => {
                out.stopped = Some("rate limited");
                return;
            }
            Err(Miss::SignIn) => {
                out.stopped = Some("sign-in refused");
                return;
            }
            Err(Miss::Failed) => {
                out.failed += 1;
                in_a_row += 1;
                if in_a_row >= FAILURES_IN_A_ROW {
                    out.stopped = Some("failures in a row");
                    return;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// PlayStation trophies
// ---------------------------------------------------------------------------------------------

/// A GET to Sony's trophy service with the access token; tests answer from a stub.
pub type PsnGet<'a> = &'a dyn Fn(&str, &[(&str, &str)]) -> Result<String, Miss>;

/// Titles linked once a link check comes back empty are asked again after this many days (a game
/// first played after it syncs its trophies later).
const RELINK_DAYS: i64 = 30;
/// Link calls (five titles each) in one pass.
const LINK_CALLS: usize = 10;

fn psn_appid(title_id: &str) -> String {
    format!("ps:{}", title_id.to_ascii_lowercase())
}

fn days_since(day: Option<&str>, today: &str) -> Option<i64> {
    let from = chrono::NaiveDate::parse_from_str(day?, "%Y-%m-%d").ok()?;
    let to = chrono::NaiveDate::parse_from_str(today, "%Y-%m-%d").ok()?;
    Some((to - from).num_days())
}

/// Links titles to their trophy sets (five per call), then fetches the lists of the sets whose counts
/// moved. `title_ids` are the play history's ids (`PPSA01234_00`).
pub fn psn(get: PsnGet, base: &str, data_dir: &Path, title_ids: &[String], today: &str, pace: Pace, stopped: &dyn Fn() -> bool) -> Result<Outcome> {
    let mut doc = load(data_dir)?;
    let mut out = Outcome::default();
    let unlinked: Vec<String> = title_ids
        .iter()
        .filter(|id| {
            let e = doc.get(&psn_appid(id));
            psn_trophies::set_from_json(e.and_then(|e| e.get("psn_set"))).is_none() && days_since(e.and_then(|e| e.get("psn_set_checked")).and_then(Value::as_str), today).is_none_or(|d| d >= RELINK_DAYS)
        })
        .cloned()
        .collect();
    for batch in psn_trophies::link_batches(&unlinked).into_iter().take(LINK_CALLS) {
        if stopped() {
            return Ok(out);
        }
        let links = match get(&psn_trophies::links_url(base), &[("npTitleIds", &batch)]).map(|b| psn_trophies::parse_links(&b)) {
            Ok(Ok(links)) => links,
            Ok(Err(_)) | Err(Miss::Failed) => {
                out.failed += 1;
                continue;
            }
            Err(_) => {
                out.stopped = Some("link refused");
                break;
            }
        };
        for (id, set) in links {
            let slot = doc.entry(psn_appid(&id)).or_insert_with(|| json!({}));
            let Some(obj) = slot.as_object_mut() else { continue };
            match set {
                Some(set) => {
                    obj.insert("psn_set".into(), psn_trophies::set_json(&set));
                    out.linked += 1;
                }
                None => {
                    obj.insert("psn_set_checked".into(), json!(today));
                }
            }
        }
    }
    let mut counts: HashMap<String, TrophySet> = HashMap::new();
    let mut offset = 0u32;
    for _ in 0..psn_trophies::MAX_SET_PAGES {
        let Ok(Ok((sets, next))) = get(&psn_trophies::sets_url(base), &[("limit", &psn_trophies::SETS_PAGE.to_string()), ("offset", &offset.to_string())]).map(|b| psn_trophies::parse_sets(&b)) else { break };
        counts.extend(sets.into_iter().map(|s| (s.np_communication_id.clone(), s)));
        match next {
            Some(n) if n > offset => offset = n,
            _ => break,
        }
    }
    let linked: Vec<(String, TrophySet)> = title_ids.iter().map(|id| psn_appid(id)).filter_map(|a| Some((a.clone(), psn_trophies::set_from_json(doc.get(&a)?.get("psn_set"))?))).collect();
    let candidates: Vec<Candidate> = linked.iter().map(|(a, s)| counts.get(&s.np_communication_id).map_or(Candidate { appid: a.clone(), unlocked: 0, total: 0 }, |c| Candidate { appid: a.clone(), unlocked: c.earned, total: c.defined })).collect();
    let sets: HashMap<String, TrophySet> = linked.into_iter().collect();
    let todo = due(&candidates, &doc, today, pace.cap);
    each(&todo, pace, stopped, &mut out, |appid| {
        let set = &sets[appid];
        let service = [("npServiceName", set.service.as_str())];
        let defs = get(&psn_trophies::definitions_url(base, set), &service)?;
        let mine = get(&psn_trophies::earned_url(base, set), &service)?;
        let items = psn_trophies::parse_trophies(&defs, &mine).map_err(|_| Miss::Failed)?;
        if items.is_empty() {
            return Err(Miss::Failed);
        }
        let e = entry(&items, doc.get(appid), today, "playstation", &[("psn_set", psn_trophies::set_json(set))]);
        doc.insert(appid.to_string(), e);
        Ok(())
    });
    if !stopped() {
        save(data_dir, doc)?;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Xbox achievements
// ---------------------------------------------------------------------------------------------

/// One title's achievements, page by page: `page(title_id, continuation)` answers one page.
pub type XboxPage<'a> = &'a dyn Fn(&str, Option<&str>) -> Result<Value, Miss>;

/// Pages followed for one title (1000 achievements a page is far more than any game has).
const XBOX_PAGES: usize = 5;

/// The Xbox titles worth asking about: those that earn achievements.
pub fn xbox_candidates(titles: &[XboxTitle]) -> Vec<Candidate> {
    titles.iter().filter(|t| t.has_achievements).map(|t| Candidate { appid: xbox::appid(t), unlocked: t.unlocked_count, total: t.achievements.as_ref().map_or(0, |a| a.total) }).collect()
}

fn xbox_list(page: XboxPage, title_id: &str) -> Result<Vec<Item>, Miss> {
    let mut items: Vec<Item> = vec![];
    let mut next: Option<String> = None;
    for _ in 0..XBOX_PAGES {
        let body = page(title_id, next.as_deref())?;
        let (more, token) = xbox::parse_title_achievements(&body).ok_or(Miss::Failed)?;
        for i in more {
            if !items.iter().any(|x| x.id == i.id) {
                items.push(i);
            }
        }
        match token {
            Some(t) if Some(&t) != next.as_ref() => next = Some(t),
            _ => break,
        }
    }
    if items.is_empty() { Err(Miss::Failed) } else { Ok(items) }
}

/// Fetches the lists of the Xbox titles whose counts moved. `source` is `xbox` for both routes.
pub fn xbox(page: XboxPage, data_dir: &Path, titles: &[XboxTitle], today: &str, pace: Pace, stopped: &dyn Fn() -> bool) -> Result<Outcome> {
    let mut doc = load(data_dir)?;
    let mut out = Outcome::default();
    let todo = due(&xbox_candidates(titles), &doc, today, pace.cap);
    each(&todo, pace, stopped, &mut out, |appid| {
        let title_id = appid.strip_prefix("xbox:").unwrap_or(appid);
        let items = xbox_list(page, title_id)?;
        let e = entry(&items, doc.get(appid), today, "xbox", &[]);
        doc.insert(appid.to_string(), e);
        Ok(())
    });
    if !stopped() && out.written > 0 {
        save(data_dir, doc)?;
    }
    Ok(out)
}

/// What an HTTP status means to a pass.
pub fn miss_of(status: u16) -> Miss {
    match status {
        429 => Miss::RateLimited,
        401 | 403 => Miss::SignIn,
        _ => Miss::Failed,
    }
}

#[cfg(test)]
mod tests;
