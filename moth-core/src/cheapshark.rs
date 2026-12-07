use crate::prices::{HistoryLow, PriceSummary, StorePrice};
use serde_json::Value;
use std::collections::HashMap;

/// CheapShark quotes every price in US dollars.
pub const CURRENCY: &str = "USD";

pub const LINK_PREFIX: &str = "https://www.cheapshark.com/redirect";

/// A CheapShark row held in a currency other than dollars was converted at a daily rate, so it is only about right.
pub fn is_converted(url: &str, currency: &str) -> bool {
    url.starts_with(LINK_PREFIX) && currency != CURRENCY
}

/// A CheapShark row still in dollars was not converted: no rate is known for the picked currency.
pub fn is_unconverted(url: &str, currency: &str) -> bool {
    url.starts_with(LINK_PREFIX) && currency == CURRENCY
}

/// A deal link: CheapShark's terms allow only their own redirect, never a store's own link with a referral.
pub fn redirect_url(deal_id: &str) -> String {
    format!("{LINK_PREFIX}?dealID={deal_id}")
}

fn text(v: Option<&Value>) -> Option<String> {
    v?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn cents(v: Option<&Value>) -> Option<i64> {
    let d = match v? {
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        Value::Number(n) => n.as_f64()?,
        _ => return None,
    };
    (d.is_finite() && d >= 0.0).then(|| (d * 100.0).round() as i64)
}

/// The shops CheapShark tracks and still lists, by id (`/stores`).
pub fn parse_stores(json: &str) -> HashMap<String, String> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json) else { return HashMap::new() };
    items
        .iter()
        .filter(|s| s.get("isActive").and_then(Value::as_i64) == Some(1))
        .filter_map(|s| Some((text(s.get("storeID"))?, text(s.get("storeName"))?)))
        .collect()
}

/// The CheapShark game id for a Steam appid or an exact title (`/games?steamAppID=` or `?title=&exact=1`): the first answer.
pub fn parse_game_id(json: &str) -> Option<String> {
    let Value::Array(items) = serde_json::from_str::<Value>(json).ok()? else { return None };
    items.first().and_then(|g| text(g.get("gameID")))
}

/// `/games?ids=` answers: for each game id its deals in dollars (stores that are not listed are dropped) and the cheapest price ever.
pub fn parse_games(json: &str, stores: &HashMap<String, String>) -> Vec<(String, PriceSummary)> {
    let Ok(Value::Object(games)) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    games
        .into_iter()
        .map(|(id, g)| {
            let title = text(g.get("info").and_then(|i| i.get("title")));
            let prices = g
                .get("deals")
                .and_then(Value::as_array)
                .map(|deals| {
                    deals
                        .iter()
                        .filter_map(|d| {
                            let shop = stores.get(&text(d.get("storeID"))?)?.clone();
                            let amount_cents = cents(d.get("price"))?;
                            let regular_cents = cents(d.get("retailPrice")).filter(|r| *r > amount_cents);
                            let cut = d.get("savings").and_then(|s| s.as_str().and_then(|t| t.parse::<f64>().ok()).or_else(|| s.as_f64())).map(|s| s.round() as i64).filter(|c| *c > 0);
                            Some(StorePrice { shop, amount_cents, currency: CURRENCY.into(), regular_cents, cut, url: Some(redirect_url(&text(d.get("dealID"))?)), matched_title: title.clone() })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let history_low = cents(g.get("cheapestPriceEver").and_then(|c| c.get("price"))).map(|amount_cents| HistoryLow { amount_cents, currency: CURRENCY.into() });
            (id, PriceSummary { prices, history_low })
        })
        .collect()
}

/// The dollar rates a rates answer holds, by upper-case currency code (`/v6/latest/USD`).
pub fn parse_rates(json: &str) -> HashMap<String, f64> {
    let Ok(root) = serde_json::from_str::<Value>(json) else { return HashMap::new() };
    if root.get("result").and_then(Value::as_str).is_some_and(|r| r != "success") {
        return HashMap::new();
    }
    let Some(Value::Object(rates)) = root.get("rates") else { return HashMap::new() };
    rates.iter().filter_map(|(k, v)| v.as_f64().filter(|r| r.is_finite() && *r > 0.0).map(|r| (k.to_ascii_uppercase(), r))).collect()
}

/// A dollar price in another currency, rounded to a whole cent; `None` when the currency has no rate. Currencies with no
/// minor unit are still held in hundredths here, as every other price is.
pub fn convert_cents(usd_cents: i64, to: &str, rates: &HashMap<String, f64>) -> Option<i64> {
    if to == CURRENCY {
        return Some(usd_cents);
    }
    let rate = rates.get(to)?;
    Some((usd_cents as f64 * rate).round() as i64)
}

/// Dollar prices shown in `to` where a rate is known, flagged approximate; a price with no rate stays in dollars. Prices
/// already in another currency (Steam's own for the country) are left as they are. Returns whether anything was converted.
pub fn convert_summary(summary: &mut PriceSummary, to: &str, rates: &HashMap<String, f64>) -> bool {
    let mut any = false;
    for p in summary.prices.iter_mut().filter(|p| p.currency == CURRENCY) {
        let (Some(now), regular) = (convert_cents(p.amount_cents, to, rates), p.regular_cents.and_then(|r| convert_cents(r, to, rates))) else { continue };
        p.amount_cents = now;
        p.regular_cents = regular;
        p.currency = to.to_string();
        any = true;
    }
    if let Some(low) = summary.history_low.as_mut().filter(|l| l.currency == CURRENCY) {
        if let Some(c) = convert_cents(low.amount_cents, to, rates) {
            low.amount_cents = c;
            low.currency = to.to_string();
        }
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;

    const STORES: &str = r#"[{"storeID":"1","storeName":"Steam","isActive":1},{"storeID":"7","storeName":"GOG","isActive":1},{"storeID":"11","storeName":"Humble Store","isActive":0}]"#;
    const GAMES: &str = r#"{"612":{"info":{"title":"Portal 2","steamAppID":"620"},"cheapestPriceEver":{"price":"1.99","date":1418927336},
        "deals":[{"storeID":"1","dealID":"abc%2Bdef%3D","price":"4.99","retailPrice":"9.99","savings":"50.050050"},
                 {"storeID":"7","dealID":"ghi","price":"9.99","retailPrice":"9.99","savings":"0.000000"},
                 {"storeID":"11","dealID":"zzz","price":"1.00","retailPrice":"9.99","savings":"90"}]}}"#;

    #[test]
    fn only_a_cheapshark_row_outside_dollars_is_about_right() {
        let link = redirect_url("x");
        assert!(is_converted(&link, "EUR") && !is_converted(&link, "USD") && !is_converted("https://itad.link/a", "EUR"));
    }

    #[test]
    fn stores_keep_only_the_active_ones() {
        let s = parse_stores(STORES);
        assert_eq!((s.len(), s.get("7").map(String::as_str), s.get("11")), (2, Some("GOG"), None));
        assert!(parse_stores("not json").is_empty());
    }

    #[test]
    fn a_game_answer_becomes_dollar_prices_with_redirect_links_and_the_cheapest_ever() {
        let out = parse_games(GAMES, &parse_stores(STORES));
        assert_eq!(out.len(), 1);
        let (id, s) = &out[0];
        assert_eq!(id, "612");
        assert_eq!(s.prices.len(), 2);
        let steam = &s.prices[0];
        assert_eq!((steam.shop.as_str(), steam.amount_cents, steam.regular_cents, steam.cut, steam.currency.as_str()), ("Steam", 499, Some(999), Some(50), "USD"));
        assert_eq!(steam.url.as_deref(), Some("https://www.cheapshark.com/redirect?dealID=abc%2Bdef%3D"));
        assert_eq!(steam.matched_title.as_deref(), Some("Portal 2"));
        let gog = &s.prices[1];
        assert_eq!((gog.regular_cents, gog.cut), (None, None));
        assert_eq!(s.history_low, Some(HistoryLow { amount_cents: 199, currency: "USD".into() }));
    }

    #[test]
    fn broken_or_empty_answers_give_nothing() {
        assert!(parse_games("[]", &HashMap::new()).is_empty());
        assert!(parse_games("{", &HashMap::new()).is_empty());
        assert_eq!(parse_game_id("[]"), None);
        assert_eq!(parse_game_id(r#"[{"gameID":"196149","external":"Hades"}]"#).as_deref(), Some("196149"));
    }

    #[test]
    fn rates_parse_and_convert_a_dollar_price_or_leave_it_when_there_is_no_rate() {
        let r = parse_rates(r#"{"result":"success","rates":{"USD":1,"RSD":108.8,"eur":0.92,"BAD":0,"NAN":"x"}}"#);
        assert_eq!((r.len(), r.get("EUR").copied()), (3, Some(0.92)));
        assert_eq!(convert_cents(1000, "RSD", &r), Some(108_800));
        assert_eq!(convert_cents(1000, "USD", &r), Some(1000));
        assert_eq!(convert_cents(1000, "XYZ", &r), None);
        assert!(parse_rates(r#"{"result":"error","rates":{"EUR":1}}"#).is_empty());
    }

    #[test]
    fn a_summary_converts_dollar_rows_only_and_reports_whether_it_did() {
        let r = parse_rates(r#"{"rates":{"EUR":0.9}}"#);
        let mut s = parse_games(GAMES, &parse_stores(STORES)).remove(0).1;
        s.prices.push(StorePrice { shop: "Steam".into(), amount_cents: 450, currency: "EUR".into(), regular_cents: None, cut: None, url: None, matched_title: None });
        assert!(convert_summary(&mut s, "EUR", &r));
        assert_eq!((s.prices[0].amount_cents, s.prices[0].regular_cents, s.prices[0].currency.as_str()), (449, Some(899), "EUR"));
        assert_eq!(s.prices[2].amount_cents, 450);
        assert_eq!(s.history_low.as_ref().map(|l| (l.amount_cents, l.currency.as_str())), Some((179, "EUR")));
        let mut none = parse_games(GAMES, &parse_stores(STORES)).remove(0).1;
        assert!(!convert_summary(&mut none, "XYZ", &r));
        assert_eq!(none.prices[0].currency, "USD");
    }
}
