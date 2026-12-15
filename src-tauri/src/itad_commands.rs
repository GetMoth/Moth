//! The Wishlist price panel's commands: the view, the daily refresh (also run after a sync's wishlist import), the picked
//! game's year of history, the IsThereAnyDeal key and the country. Network work runs off the writer thread on its own
//! connection; without a saved key nothing goes to IsThereAnyDeal (CheapShark still runs). Rationale in README.md, "Wishlist prices (ITAD)".

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;
use moth_core::deals_note::{self, DealsNote, Outcome};
use moth_core::deals_view::{self, DealInput, DealsView};
use moth_core::prices_view::{self, PanelState, PricesSetup};
use rusqlite::Connection;
use tauri::State;

use crate::commands::AppState;
use crate::ipc::{IpcError, IpcResult};
use crate::itad::{ItadEndpoints, ItadSummary, PricesRun, Wish};
use crate::sync_control::{Gate, SyncControl};
use crate::wiping::Wiping;
use crate::{itad_key, repo};

static REFUSED: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
const LAST_CHECK_FILE: &str = "itad_last_check.json";
/// The plain-text note older versions wrote, in their language; removed when the first record replaces it.
const OLD_LAST_CHECK_FILE: &str = "itad_last_check.txt";
/// Every file the Deals note and the shop choice live in, for Delete all.
pub(crate) const FILES: [&str; 4] = [LAST_CHECK_FILE, OLD_LAST_CHECK_FILE, SHOPS_FILE, crate::cheapshark::STATE_FILE];

/// Keeps what the last price refresh did (when and why it stopped) so Deals can always say it, also after a restart.
pub(crate) fn note_check(data_dir: &Path, outcome: Outcome) {
    let note = DealsNote { at: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false), outcome };
    let Ok(text) = serde_json::to_string(&note) else { return };
    let target = data_dir.join(LAST_CHECK_FILE);
    let tmp = data_dir.join(format!("{LAST_CHECK_FILE}.tmp"));
    if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, target).is_ok() {
        let _ = std::fs::remove_file(data_dir.join(OLD_LAST_CHECK_FILE));
    }
}

fn last_check(data_dir: &Path) -> Option<DealsNote> {
    std::fs::read_to_string(data_dir.join(LAST_CHECK_FILE)).ok().and_then(|t| deals_note::parse(&t))
}

struct Running;

impl Running {
    fn start() -> Option<Running> {
        RUNNING.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).ok().map(|_| Running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::Release);
    }
}

fn now_text() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Released DLC for games you own and do not have yet: the DLC half of the Deals panel.
pub(crate) fn released_dlc(conn: &Connection, data_dir: &Path) -> Result<Vec<moth_core::tonight_view::DlcIn>> {
    let mut names: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for table in ["local_games", "owned_games"] {
        let mut q = conn.prepare(&format!("SELECT appid, name FROM {table}"))?;
        for row in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (appid, name) = row?;
            names.insert(appid, name);
        }
    }
    let owned = |appid: &str| -> bool { names.contains_key(appid) };
    let name_of = |appid: &str| names.get(appid).cloned();
    let today = chrono::Local::now().date_naive();
    let mut rows = crate::dlc_releases::upcoming(data_dir, &name_of, &owned, today)?;
    rows.retain(|d| d.release_in_days <= 0);
    Ok(rows)
}

pub(crate) fn wishes(conn: &Connection, data_dir: &Path) -> Result<Vec<Wish>> {
    let uuid = repo::current_user(conn)?;
    let prefs = repo::load_prefs(conn, &uuid)?;
    let mut wished = prefs.wishlist.iter().map(|appid| Ok(Wish { appid: appid.clone(), name: repo::game_name(conn, appid)? })).collect::<Result<Vec<_>>>()?;
    wished.extend(released_dlc(conn, data_dir)?.into_iter().map(|d| Wish { appid: d.appid, name: d.name }));
    Ok(wished)
}

/// One pass over every wishlist game, unless one is already running: IsThereAnyDeal when a key is saved (a game checked in
/// the last day is left alone, `itad.rs` keeps that rule), then CheapShark. `None` means ITAD was not asked.
pub fn refresh_in(conn: &mut Connection, data_dir: &Path, gate: &Gate) -> Option<ItadSummary> {
    let _running = Running::start()?;
    let itad = refresh_itad(conn, data_dir, gate);
    refresh_cheapshark(conn, data_dir, gate);
    itad
}

/// CheapShark's pass: no key, wishlist games and released DLC only; it fills the shops and games ITAD has no row for.
fn refresh_cheapshark(conn: &mut Connection, data_dir: &Path, gate: &Gate) {
    let Ok(wished) = wishes(conn, data_dir) else { return };
    let country = repo::prices_country(conn);
    match crate::cheapshark::refresh(conn, data_dir, &wished, &country, gate, &crate::cheapshark::Endpoints::production(), &now_text()) {
        Ok(s) => {
            log::info!("cheapshark priced={} unmatched={} stopped={:?}", s.priced, s.unmatched, s.stopped);
            if s.priced > 0 {
                crate::data_changed::announce(vec![moth_core::data_changed::DataArea::Library]);
            }
        }
        Err(e) => log::warn!("cheapshark: {e:#}"),
    }
}

fn refresh_itad(conn: &mut Connection, data_dir: &Path, gate: &Gate) -> Option<ItadSummary> {
    let key = itad_key::load(data_dir)?;
    let wished = match wishes(conn, data_dir) {
        Ok(w) => w,
        Err(e) => {
            log::warn!("itad wishlist: {e:#}");
            note_check(data_dir, Outcome::WishlistUnreadable);
            return None;
        }
    };
    let country = repo::prices_country(conn);
    let endpoints = ItadEndpoints::production();
    let run = PricesRun { endpoints: &endpoints, gate, key: &key, country: &country, now: &now_text() };
    match crate::itad::refresh_prices(conn, &wished, &run) {
        Ok(summary) => {
            log::info!("{}", summary.log_line());
            note_check(data_dir, summary.outcome(wished.len(), crate::itad::paused()));
            refresh_histories(conn, &wished, &run);
            REFUSED.store(summary.refused, Ordering::Release);
            if summary.priced + summary.unmatched > 0 {
                crate::data_changed::announce(vec![moth_core::data_changed::DataArea::Library]);
            }
            Some(summary)
        }
        Err(e) => {
            log::warn!("itad prices: {e:#}");
            note_check(data_dir, Outcome::Failed);
            None
        }
    }
}

/// A day-old year of prices for every game that has a price, so the Deals panel can draw its chart and sale story.
fn refresh_histories(conn: &mut Connection, wished: &[Wish], run: &PricesRun) {
    let since = (chrono::Local::now().date_naive() - chrono::Duration::days(365)).format("%Y-%m-%dT00:00:00Z").to_string();
    for w in wished {
        if !repo::load_prices(conn, &w.appid).is_ok_and(|(s, _)| !s.prices.is_empty()) {
            continue;
        }
        match crate::itad::refresh_history(conn, &w.appid, run, &since) {
            Err(crate::itad::NetError::Refused) => {
                REFUSED.store(true, Ordering::Release);
                return;
            }
            Err(crate::itad::NetError::RateLimited) => {
                log::warn!("itad history: rate limited, the rest wait for the next check");
                return;
            }
            Err(e) => log::warn!("itad history: {e:?}"),
            Ok(_) => {}
        }
    }
}

const SHOPS_FILE: &str = "prices_shops.json";

/// The stores this device shows prices for; empty (or no file) means every store.
fn chosen_shops(data_dir: &Path) -> Vec<String> {
    std::fs::read_to_string(data_dir.join(SHOPS_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn setup_of(conn: &Connection, data_dir: &Path) -> PricesSetup {
    prices_view::setup(itad_key::saved(data_dir).unwrap_or(false), &repo::prices_country(conn), repo::price_shops(conn).unwrap_or_default(), chosen_shops(data_dir))
}

fn series_for(conn: &Connection, appid: &str, summary: &moth_core::prices::PriceSummary) -> Option<moth_core::prices::HistorySeries> {
    let currency = summary.history_low.as_ref().map(|h| h.currency.clone()).or_else(|| summary.prices.first().map(|p| p.currency.clone()))?;
    let (events, _) = repo::load_history(conn, appid).ok()?;
    Some(moth_core::prices::build_series(&events, &currency))
}

fn panel_state(any_checked: bool) -> PanelState {
    if REFUSED.load(Ordering::Acquire) {
        PanelState::Error
    } else if RUNNING.load(Ordering::Acquire) && !any_checked {
        PanelState::Checking
    } else {
        PanelState::Ready
    }
}

/// The price story for a wishlist game's card: the Deals view holding just this game.
pub fn card_price(conn: &Connection, data_dir: &Path, appid: &str, name: &str) -> Result<DealsView> {
    deals_for(conn, data_dir, vec![(appid.to_string(), name.to_string(), None)])
}

/// A deal candidate: appid, name and the owned game a DLC belongs to.
type Candidate = (String, String, Option<(String, String)>);

/// What you could buy now: wishlist games that are out and not owned, and released DLC for games you own.
pub fn build_deals_view(conn: &Connection, data_dir: &Path) -> Result<DealsView> {
    let uuid = repo::current_user(conn)?;
    let prefs = repo::load_prefs(conn, &uuid)?;
    let sessions = repo::load_sessions(conn)?;
    let cards = crate::views::compute_games(conn, data_dir, repo::linked_steam_id(conn)?.as_deref(), &sessions, &prefs)?;
    let dlc = released_dlc(conn, data_dir)?;
    let mut candidates: Vec<Candidate> = cards
        .iter()
        .filter(|c| c.ownership == "wishlist" && c.release_status.days_until.is_none_or(|d| d <= 0))
        .map(|c| (c.appid.clone(), c.name.clone(), None))
        .collect();
    candidates.extend(dlc.into_iter().map(|d| (d.appid, d.name, Some((d.parent_appid, d.parent_name)))));
    deals_for(conn, data_dir, candidates)
}

/// The Deals view for these candidates only.
fn deals_for(conn: &Connection, data_dir: &Path, candidates: Vec<Candidate>) -> Result<DealsView> {
    let lang = repo::language(conn);
    let chosen = chosen_shops(data_dir);
    let mut loaded = Vec::with_capacity(candidates.len());
    for (appid, name, parent) in candidates {
        let (mut summary, checked) = repo::load_prices(conn, &appid)?;
        prices_view::only_chosen(&mut summary.prices, &chosen);
        let series = series_for(conn, &appid, &summary);
        loaded.push((appid, name, parent, summary, checked, series));
    }
    let inputs: Vec<DealInput> = loaded
        .iter()
        .map(|(appid, name, parent, summary, checked_at, series)| DealInput { appid, name, dlc_of: parent.as_ref().map(|(a, n)| (a.as_str(), n.as_str())), summary, checked_at: checked_at.as_deref(), series: series.as_ref() })
        .collect();
    let any_checked = loaded.iter().any(|l| l.4.is_some());
    let mut view = deals_view::deals_view(lang, panel_state(any_checked), &repo::prices_country(conn), chrono::Local::now().date_naive(), &now_text(), &inputs);
    view.itad = itad_key::saved(data_dir).unwrap_or(false);
    if let Some(noted) = last_check(data_dir).filter(|n| n.outcome != Outcome::NoKey) {
        view.last_check = deals_note::line(lang, &noted);
    }
    Ok(view)
}

#[tauri::command(async)]
pub fn get_deals(state: State<AppState>, wiping: State<Wiping>) -> IpcResult<DealsView> {
    wiping.check()?;
    let conn = state.open_read()?;
    Ok(build_deals_view(&conn, &state.data_dir).map_err(|e| e.to_string())?)
}

/// Checks the wishlist and released DLC now (a game checked within a day is skipped) and returns the new view.
#[tauri::command]
pub async fn refresh_deals(app: tauri::AppHandle, wiping: State<'_, Wiping>, control: State<'_, SyncControl>) -> IpcResult<DealsView> {
    wiping.check()?;
    let lang = crate::steam_login_window::app_lang(&app);
    let gate = control.gate(&wiping);
    let data_dir = tauri::Manager::state::<AppState>(&app).data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<DealsView, String> {
        let mut conn = crate::db::open(&data_dir.join("moth.sqlite3")).map_err(|e| e.to_string())?;
        refresh_in(&mut conn, &data_dir, &gate);
        build_deals_view(&conn, &data_dir).map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| IpcError::localized(lang, moth_core::ipc_error::INTERRUPTED))?
    .map_err(Into::into)
}

#[tauri::command(async)]
pub fn get_prices_setup(state: State<AppState>, wiping: State<Wiping>) -> IpcResult<PricesSetup> {
    wiping.check()?;
    let conn = state.open_read()?;
    Ok(setup_of(&conn, &state.data_dir))
}

/// Tests the key with one call to IsThereAnyDeal and, unless it is refused, saves it and starts the first check in the background.
#[tauri::command]
pub async fn set_itad_key(app: tauri::AppHandle, wiping: State<'_, Wiping>, control: State<'_, SyncControl>, key: String) -> IpcResult<PricesSetup> {
    wiping.check()?;
    let lang = crate::steam_login_window::app_lang(&app);
    let gate = control.gate(&wiping);
    let wipe = wiping.inner().clone();
    let data_dir = tauri::Manager::state::<AppState>(&app).data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<PricesSetup, String> {
        itad_key::save_checked(&data_dir, &key, &wipe, |k| crate::itad::check_key(&ItadEndpoints::production(), k, &gate))?;
        REFUSED.store(false, Ordering::Release);
        let background = (data_dir.clone(), gate.clone());
        let conn = crate::db::open(&data_dir.join("moth.sqlite3")).map_err(|e| e.to_string())?;
        let setup = setup_of(&conn, &data_dir);
        std::thread::spawn(move || {
            if let Ok(mut conn) = crate::db::open(&background.0.join("moth.sqlite3")) {
                refresh_in(&mut conn, &background.0, &background.1);
            }
        });
        Ok(setup)
    })
    .await
    .map_err(|_| IpcError::localized(lang, moth_core::ipc_error::INTERRUPTED))?
    .map_err(|e| IpcError::from(moth_core::ipc_error::classify_named(lang, &e, &["IsThereAnyDeal"])))
}

/// Removes the key, its last-check note and every stored price; CheapShark's prices come back on its next pass.
#[tauri::command(async)]
pub fn clear_itad_key(state: State<AppState>, wiping: State<Wiping>) -> IpcResult<PricesSetup> {
    wiping.check()?;
    itad_key::clear(&state.data_dir)?;
    REFUSED.store(false, Ordering::Release);
    let _ = std::fs::remove_file(state.data_dir.join(LAST_CHECK_FILE));
    let conn = state.open()?;
    repo::prune_unwanted(&conn, &[]).map_err(|e| e.to_string())?;
    Ok(setup_of(&conn, &state.data_dir))
}

/// Saves the country prices are asked for (this device only). The next check uses it; prices already stored stay until then.
#[tauri::command(async)]
pub fn set_prices_country(state: State<AppState>, wiping: State<Wiping>, country: String) -> IpcResult<PricesSetup> {
    wiping.check()?;
    let country = country.trim().to_ascii_uppercase();
    if !moth_core::prices_view::COUNTRIES.contains(&country.as_str()) {
        return Err("That country is not on the list.".to_string().into());
    }
    let conn = state.open()?;
    let user = repo::current_user(&conn).map_err(|e| e.to_string())?;
    repo::set_settings_value(&conn, &user, "prices_country", &country).map_err(|e| e.to_string())?;
    Ok(setup_of(&conn, &state.data_dir))
}

/// Saves which stores prices are shown for (this device only); an empty list shows every store.
#[tauri::command(async)]
pub fn set_prices_shops(state: State<AppState>, wiping: State<Wiping>, shops: Vec<String>) -> IpcResult<PricesSetup> {
    wiping.check()?;
    let conn = state.open()?;
    let known = repo::price_shops(&conn).map_err(|e| e.to_string())?;
    let mut keep: Vec<String> = known.iter().filter(|k| shops.contains(k)).cloned().collect();
    if keep.len() == known.len() {
        keep.clear();
    }
    let text = serde_json::to_string(&keep).map_err(|e| e.to_string())?;
    std::fs::write(state.data_dir.join(SHOPS_FILE), text).map_err(|e| e.to_string())?;
    Ok(setup_of(&conn, &state.data_dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::test_support::mem_conn;

    #[test]
    fn the_last_check_is_kept_with_its_time_and_the_newest_one_wins() {
        let dir = std::env::temp_dir().join(format!("moth-itadcmd-note-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(last_check(&dir), None);
        note_check(&dir, Outcome::NoKey);
        note_check(&dir, Outcome::Failed);
        let note = last_check(&dir).unwrap();
        assert_eq!(note.outcome, Outcome::Failed);
        assert!(chrono::DateTime::parse_from_rfc3339(&note.at).is_ok(), "{}", note.at);
        assert!(!dir.join(format!("{LAST_CHECK_FILE}.tmp")).exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_old_text_note_is_ignored_and_replaced_by_the_next_refresh() {
        let conn = mem_conn();
        let dir = std::env::temp_dir().join(format!("moth-itadcmd-oldnote-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(OLD_LAST_CHECK_FILE), "Dec 5, 21:04 · No key to check prices with.").unwrap();
        std::fs::write(dir.join(LAST_CHECK_FILE), "Dec 5, 21:04 · not a record").unwrap();
        assert_eq!(build_deals_view(&conn, &dir).unwrap().last_check, "");
        note_check(&dir, Outcome::Failed);
        assert!(!dir.join(OLD_LAST_CHECK_FILE).exists());
        assert!(!build_deals_view(&conn, &dir).unwrap().last_check.is_empty());
        note_check(&dir, Outcome::NoKey);
        assert_eq!(build_deals_view(&conn, &dir).unwrap().last_check, "", "a no-key note an older version wrote is not shown");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn without_a_key_nothing_is_asked() {
        let mut conn = mem_conn();
        let dir = std::env::temp_dir().join(format!("moth-itadcmd-nokey-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(refresh_in(&mut conn, &dir, &Gate::default()).is_none());
        assert_eq!(last_check(&dir), None);
    }

    #[test]
    fn the_deals_are_ready_without_a_key_and_empty() {
        let conn = mem_conn();
        let dir = std::env::temp_dir().join(format!("moth-itadcmd-view-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let view = build_deals_view(&conn, &dir).unwrap();
        assert_eq!(view.state, PanelState::Ready);
        assert!(view.items.is_empty());
    }

    #[test]
    fn the_deals_view_carries_the_saved_last_check() {
        let conn = mem_conn();
        let dir = std::env::temp_dir().join(format!("moth-itadcmd-lastcheck-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(build_deals_view(&conn, &dir).unwrap().last_check, "");
        note_check(&dir, Outcome::Done { looked_at: 3, matched: 3, unmatched: 0, priced: 2, failed: 0, stopped: false, refused: false, paused: false });
        let line = build_deals_view(&conn, &dir).unwrap().last_check;
        assert!(line.ends_with(" · 3 wishlist games, 3 found, 2 prices refreshed"), "{line}");
        repo::set_settings_value(&conn, &repo::current_user(&conn).unwrap(), "language", "de").unwrap();
        let de = build_deals_view(&conn, &dir).unwrap().last_check;
        assert!(!de.contains("wishlist") && de.contains('3'), "{de}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_card_price_works_without_a_key_and_holds_only_that_game() {
        let conn = mem_conn();
        let dir = std::env::temp_dir().join(format!("moth-itadcmd-card-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let view = card_price(&conn, &dir, "1145350", "Hades II").unwrap();
        assert_eq!(view.state, PanelState::Ready);
        assert!(view.items.is_empty());
    }

    #[test]
    fn the_country_follows_the_pick_and_the_setup_lists_the_choices() {
        let conn = mem_conn();
        let user = repo::current_user(&conn).unwrap();
        repo::set_settings_value(&conn, &user, "prices_country", "RS").unwrap();
        assert_eq!(repo::prices_country(&conn), "RS");
        assert!(repo::set_settings_value(&conn, &user, "prices_country", "ZZ").is_err());
        let setup = prices_view::setup(true, "RS", vec![], vec![]);
        assert!(setup.countries.iter().any(|c| c == "DE"));
    }

    #[test]
    fn the_settings_list_matches_the_picker() {
        let (_, allowed, default) = repo::SETTINGS_VALUES.iter().find(|(k, _, _)| *k == "prices_country").unwrap();
        assert_eq!(*default, "auto");
        let codes: Vec<&str> = allowed.iter().copied().filter(|c| *c != "auto").collect();
        assert_eq!(codes, moth_core::prices_view::COUNTRIES.to_vec());
    }
}
