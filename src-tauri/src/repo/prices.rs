use std::collections::HashMap;

use anyhow::Result;
use moth_core::prices::{HistoryEvent, HistoryLow, PriceSummary, StorePrice};
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItadMatch {
    pub itad_id: Option<String>,
    pub matched_title: Option<String>,
    pub source: String,
    pub matched_at: String,
    pub checked_at: Option<String>,
}

pub fn load_itad_matches(conn: &Connection) -> Result<HashMap<String, ItadMatch>> {
    let mut stmt = conn.prepare("SELECT appid, itad_id, matched_title, source, matched_at, checked_at FROM itad_matches")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, ItadMatch { itad_id: r.get(1)?, matched_title: r.get(2)?, source: r.get(3)?, matched_at: r.get(4)?, checked_at: r.get(5)? })))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn save_itad_match(conn: &Connection, appid: &str, itad_id: &str, matched_title: Option<&str>, source: &str, now: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO itad_matches (appid, itad_id, matched_title, source, matched_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(appid) DO UPDATE SET matched_title = excluded.matched_title, source = excluded.source, matched_at = excluded.matched_at,
           checked_at = CASE WHEN itad_matches.itad_id = excluded.itad_id THEN itad_matches.checked_at ELSE NULL END,
           history_checked_at = CASE WHEN itad_matches.itad_id = excluded.itad_id THEN itad_matches.history_checked_at ELSE NULL END, itad_id = excluded.itad_id",
        params![appid, itad_id, matched_title, source, now],
    )?;
    conn.execute("DELETE FROM wishlist_price_history WHERE appid = ?1 AND (SELECT history_checked_at FROM itad_matches WHERE appid = ?1) IS NULL", [appid])?;
    Ok(())
}

pub fn save_itad_miss(conn: &Connection, appid: &str, now: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO itad_matches (appid, itad_id, matched_title, source, matched_at, checked_at) VALUES (?1, NULL, NULL, 'none', ?2, ?2)
         ON CONFLICT(appid) DO UPDATE SET matched_at = excluded.matched_at, checked_at = excluded.checked_at WHERE itad_matches.itad_id IS NULL",
        params![appid, now],
    )?;
    Ok(())
}

pub fn prune_unwanted(conn: &Connection, keep: &[String]) -> Result<usize> {
    let keep: std::collections::HashSet<&str> = keep.iter().map(String::as_str).collect();
    crate::db::write(conn, |tx| {
        let mut stale: Vec<String> = Vec::new();
        for table in ["itad_matches", "wishlist_prices", "wishlist_price_lows", "wishlist_price_history"] {
            let mut stmt = tx.prepare(&format!("SELECT DISTINCT appid FROM {table}"))?;
            let ids = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            stale.extend(ids.into_iter().filter(|a| !keep.contains(a.as_str())));
        }
        stale.sort();
        stale.dedup();
        for appid in &stale {
            for table in ["itad_matches", "wishlist_prices", "wishlist_price_lows", "wishlist_price_history"] {
                tx.execute(&format!("DELETE FROM {table} WHERE appid = ?1"), [appid])?;
            }
        }
        Ok(stale.len())
    })
}

pub fn save_prices(conn: &Connection, appid: &str, summary: &PriceSummary, now: &str) -> Result<()> {
    let theirs = format!("{}%", crate::cheapshark::LINK_PREFIX);
    crate::db::write(conn, |tx| {
        let title: Option<String> = tx.query_row("SELECT matched_title FROM itad_matches WHERE appid = ?1", [appid], |r| r.get(0)).optional()?.flatten();
        tx.execute("DELETE FROM wishlist_prices WHERE appid = ?1 AND (url IS NULL OR url NOT LIKE ?2)", params![appid, theirs])?;
        for p in &summary.prices {
            tx.execute(
                "INSERT INTO wishlist_prices (appid, shop, amount_cents, currency, regular_cents, cut, url, matched_title, checked_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(appid, shop) DO UPDATE SET amount_cents = excluded.amount_cents, currency = excluded.currency, regular_cents = excluded.regular_cents, cut = excluded.cut, url = excluded.url, matched_title = excluded.matched_title, checked_at = excluded.checked_at",
                params![appid, p.shop, p.amount_cents, p.currency, p.regular_cents, p.cut, p.url, p.matched_title.clone().or_else(|| title.clone()), now],
            )?;
        }
        match &summary.history_low {
            Some(l) => tx.execute(
                "INSERT INTO wishlist_price_lows (appid, amount_cents, currency, checked_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(appid) DO UPDATE SET amount_cents = excluded.amount_cents, currency = excluded.currency, checked_at = excluded.checked_at",
                params![appid, l.amount_cents, l.currency, now],
            )?,
            None => tx.execute("DELETE FROM wishlist_price_lows WHERE appid = ?1", [appid])?,
        };
        tx.execute("UPDATE itad_matches SET checked_at = ?2 WHERE appid = ?1", params![appid, now])?;
        Ok(())
    })
}

/// CheapShark's rows for a game: each shop's row is written unless an ITAD row already holds that shop, and CheapShark rows for
/// shops it no longer lists are removed. Its cheapest-ever price stands in as the history low only when ITAD has no match for the game.
pub fn save_cheapshark_prices(conn: &Connection, appid: &str, summary: &PriceSummary, now: &str) -> Result<()> {
    let like = format!("{}%", crate::cheapshark::LINK_PREFIX);
    crate::db::write(conn, |tx| {
        let shops: Vec<&str> = summary.prices.iter().map(|p| p.shop.as_str()).collect();
        let mut stmt = tx.prepare("SELECT shop FROM wishlist_prices WHERE appid = ?1 AND url LIKE ?2")?;
        let ours = stmt.query_map(params![appid, like], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        for shop in ours.iter().filter(|s| !shops.contains(&s.as_str())) {
            tx.execute("DELETE FROM wishlist_prices WHERE appid = ?1 AND shop = ?2", params![appid, shop])?;
        }
        for p in &summary.prices {
            tx.execute(
                "INSERT INTO wishlist_prices (appid, shop, amount_cents, currency, regular_cents, cut, url, matched_title, checked_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(appid, shop) DO UPDATE SET amount_cents = excluded.amount_cents, currency = excluded.currency, regular_cents = excluded.regular_cents, cut = excluded.cut, url = excluded.url, matched_title = excluded.matched_title, checked_at = excluded.checked_at
                 WHERE wishlist_prices.url LIKE ?10",
                params![appid, p.shop, p.amount_cents, p.currency, p.regular_cents, p.cut, p.url, p.matched_title, now, like],
            )?;
        }
        let itad_knows: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM itad_matches WHERE appid = ?1 AND itad_id IS NOT NULL)", [appid], |r| r.get(0))?;
        if let (Some(low), false) = (&summary.history_low, itad_knows) {
            tx.execute(
                "INSERT INTO wishlist_price_lows (appid, amount_cents, currency, checked_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(appid) DO UPDATE SET amount_cents = excluded.amount_cents, currency = excluded.currency, checked_at = excluded.checked_at",
                params![appid, low.amount_cents, low.currency, now],
            )?;
        }
        Ok(())
    })
}

pub fn load_prices(conn: &Connection, appid: &str) -> Result<(PriceSummary, Option<String>)> {
    let mut stmt = conn.prepare("SELECT shop, amount_cents, currency, regular_cents, cut, url, matched_title, checked_at FROM wishlist_prices WHERE appid = ?1 ORDER BY shop")?;
    let mut checked: Option<String> = None;
    let mut prices = Vec::new();
    for row in stmt.query_map([appid], |r| {
        Ok((StorePrice { shop: r.get(0)?, amount_cents: r.get(1)?, currency: r.get(2)?, regular_cents: r.get(3)?, cut: r.get(4)?, url: r.get(5)?, matched_title: r.get(6)? }, r.get::<_, String>(7)?))
    })? {
        let (p, at) = row?;
        checked = checked.max(Some(at));
        prices.push(p);
    }
    let history_low = conn
        .query_row("SELECT amount_cents, currency FROM wishlist_price_lows WHERE appid = ?1", [appid], |r| Ok(HistoryLow { amount_cents: r.get(0)?, currency: r.get(1)?, }))
        .optional()?;
    Ok((PriceSummary { prices, history_low }, checked))
}

/// Every store a price is stored for, by name.
pub fn price_shops(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT DISTINCT shop FROM wishlist_prices ORDER BY shop")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn save_history(conn: &Connection, appid: &str, events: &[HistoryEvent], now: &str) -> Result<()> {
    crate::db::write(conn, |tx| {
        tx.execute("DELETE FROM wishlist_price_history WHERE appid = ?1", [appid])?;
        for e in events {
            tx.execute(
                "INSERT OR REPLACE INTO wishlist_price_history (appid, shop, ts, amount_cents, currency, cut) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![appid, e.shop, e.ts, e.amount_cents, e.currency, e.cut],
            )?;
        }
        tx.execute("UPDATE itad_matches SET history_checked_at = ?2 WHERE appid = ?1", params![appid, now])?;
        Ok(())
    })
}

pub fn mark_history_checked(conn: &Connection, appid: &str, now: &str) -> Result<()> {
    conn.execute("UPDATE itad_matches SET history_checked_at = ?2 WHERE appid = ?1", params![appid, now])?;
    Ok(())
}

pub fn load_history(conn: &Connection, appid: &str) -> Result<(Vec<HistoryEvent>, Option<String>)> {
    let mut stmt = conn.prepare("SELECT shop, ts, amount_cents, currency, cut FROM wishlist_price_history WHERE appid = ?1 ORDER BY ts, shop")?;
    let events = stmt
        .query_map([appid], |r| Ok(HistoryEvent { shop: r.get(0)?, ts: r.get(1)?, amount_cents: r.get(2)?, currency: r.get(3)?, cut: r.get(4)? }))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let checked = conn.query_row("SELECT history_checked_at FROM itad_matches WHERE appid = ?1", [appid], |r| r.get(0)).optional()?.flatten();
    Ok((events, checked))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::test_support::mem_conn;

    fn price(shop: &str, cents: i64) -> StorePrice {
        StorePrice { shop: shop.into(), amount_cents: cents, currency: "EUR".into(), regular_cents: Some(cents + 100), cut: Some(10), url: Some("https://itad.link/x/".into()), matched_title: None }
    }

    #[test]
    fn an_itad_save_keeps_cheapshark_rows_and_takes_over_a_shared_shop() {
        let conn = mem_conn();
        let cheap = |shop: &str| StorePrice { url: Some(format!("{}?dealID={shop}", crate::cheapshark::LINK_PREFIX)), ..price(shop, 500) };
        save_cheapshark_prices(&conn, "1", &PriceSummary { prices: vec![cheap("GOG"), cheap("Steam")], history_low: None }, "2026-12-01T00:00:00Z").unwrap();
        save_prices(&conn, "1", &PriceSummary { prices: vec![price("Steam", 300), price("Humble", 400)], history_low: None }, "2026-12-02T00:00:00Z").unwrap();
        save_prices(&conn, "1", &PriceSummary { prices: vec![price("Steam", 300)], history_low: None }, "2026-12-03T00:00:00Z").unwrap();
        let got = load_prices(&conn, "1").unwrap().0.prices;
        let rows: Vec<(&str, i64)> = got.iter().map(|p| (p.shop.as_str(), p.amount_cents)).collect();
        assert_eq!(rows, [("GOG", 500), ("Steam", 300)]);
    }

    #[test]
    fn prices_round_trip_with_the_matched_title_and_a_new_answer_replaces_the_old() {
        let c = mem_conn();
        save_itad_match(&c, "10", "uuid-1", Some("Hades"), "shop-id", "2026-11-27T10:00:00Z").unwrap();
        let low = HistoryLow { amount_cents: 999, currency: "EUR".into() };
        save_prices(&c, "10", &PriceSummary { prices: vec![price("Steam", 1499), price("GOG", 1399)], history_low: Some(low.clone()) }, "2026-11-27T10:05:00Z").unwrap();
        let (got, at) = load_prices(&c, "10").unwrap();
        assert_eq!(got.prices.len(), 2);
        assert!(got.prices.iter().all(|p| p.matched_title.as_deref() == Some("Hades")));
        assert_eq!((got.history_low, at.as_deref()), (Some(low), Some("2026-11-27T10:05:00Z")));
        assert_eq!(load_itad_matches(&c).unwrap()["10"].checked_at.as_deref(), Some("2026-11-27T10:05:00Z"));
        save_prices(&c, "10", &PriceSummary { prices: vec![price("Steam", 999)], history_low: None }, "2026-11-28T10:00:00Z").unwrap();
        let (got, _) = load_prices(&c, "10").unwrap();
        assert_eq!((got.prices.len(), got.history_low), (1, None));
    }

    #[test]
    fn a_miss_is_remembered_without_an_id_and_a_later_match_replaces_it() {
        let c = mem_conn();
        save_itad_miss(&c, "10", "t1").unwrap();
        let m = &load_itad_matches(&c).unwrap()["10"];
        assert_eq!((m.itad_id.clone(), m.checked_at.as_deref(), m.source.as_str()), (None, Some("t1"), "none"));
        save_itad_miss(&c, "10", "t2").unwrap();
        assert_eq!(load_itad_matches(&c).unwrap()["10"].checked_at.as_deref(), Some("t2"));
        save_itad_match(&c, "10", "a", Some("T"), "title", "t3").unwrap();
        let m = &load_itad_matches(&c).unwrap()["10"];
        assert_eq!((m.itad_id.as_deref(), m.checked_at.as_deref()), (Some("a"), None));
        save_itad_miss(&c, "10", "t4").unwrap();
        assert_eq!(load_itad_matches(&c).unwrap()["10"].itad_id.as_deref(), Some("a"));
    }

    #[test]
    fn rows_of_games_no_longer_wanted_are_pruned_and_the_rest_kept() {
        let c = mem_conn();
        for a in ["10", "20", "30"] {
            save_itad_match(&c, a, "id", None, "title", "t1").unwrap();
            save_prices(&c, a, &PriceSummary { prices: vec![price("Steam", 1)], history_low: Some(HistoryLow { amount_cents: 1, currency: "EUR".into() }) }, "t2").unwrap();
            save_history(&c, a, &[HistoryEvent { shop: "Steam".into(), ts: "2026-01-01T00:00:00Z".into(), amount_cents: Some(1), currency: Some("EUR".into()), cut: None }], "t3").unwrap();
        }
        save_itad_miss(&c, "40", "t1").unwrap();
        assert_eq!(prune_unwanted(&c, &["10".to_string(), "30".to_string()]).unwrap(), 2);
        let mut left: Vec<String> = load_itad_matches(&c).unwrap().into_keys().collect();
        left.sort();
        assert_eq!(left, ["10", "30"]);
        for table in ["wishlist_prices", "wishlist_price_lows", "wishlist_price_history"] {
            let n: i64 = c.query_row(&format!("SELECT COUNT(*) FROM {table} WHERE appid IN ('20', '40')"), [], |r| r.get(0)).unwrap();
            assert_eq!(n, 0, "{table}");
            let kept: i64 = c.query_row(&format!("SELECT COUNT(DISTINCT appid) FROM {table}"), [], |r| r.get(0)).unwrap();
            assert_eq!(kept, 2, "{table}");
        }
        assert_eq!(prune_unwanted(&c, &["10".to_string(), "30".to_string()]).unwrap(), 0);
    }

    #[test]
    fn a_changed_itad_id_forgets_when_the_game_was_checked() {
        let c = mem_conn();
        save_itad_match(&c, "10", "a", None, "title", "t1").unwrap();
        save_prices(&c, "10", &PriceSummary { prices: vec![price("Steam", 1)], history_low: None }, "t2").unwrap();
        save_itad_match(&c, "10", "a", None, "title", "t3").unwrap();
        assert_eq!(load_itad_matches(&c).unwrap()["10"].checked_at.as_deref(), Some("t2"));
        save_itad_match(&c, "10", "b", None, "title", "t4").unwrap();
        assert_eq!(load_itad_matches(&c).unwrap()["10"].checked_at, None);
    }

    #[test]
    fn history_round_trips_a_withdrawn_price_and_is_forgotten_when_the_itad_id_changes() {
        let c = mem_conn();
        save_itad_match(&c, "10", "a", None, "title", "t1").unwrap();
        let events = vec![
            HistoryEvent { shop: "Steam".into(), ts: "2026-01-01T00:00:00Z".into(), amount_cents: Some(999), currency: Some("EUR".into()), cut: Some(50) },
            HistoryEvent { shop: "Steam".into(), ts: "2026-02-01T00:00:00Z".into(), amount_cents: None, currency: None, cut: None },
        ];
        save_history(&c, "10", &events, "t2").unwrap();
        assert_eq!(load_history(&c, "10").unwrap(), (events.clone(), Some("t2".to_string())));
        save_itad_match(&c, "10", "a", None, "title", "t3").unwrap();
        assert_eq!(load_history(&c, "10").unwrap().0.len(), 2);
        save_itad_match(&c, "10", "b", None, "title", "t4").unwrap();
        assert_eq!(load_history(&c, "10").unwrap(), (Vec::new(), None));
        save_history(&c, "10", &events[..1], "t5").unwrap();
        assert_eq!(load_history(&c, "10").unwrap().0.len(), 1);
        assert_eq!(load_history(&c, "99").unwrap(), (Vec::new(), None));
    }
}
