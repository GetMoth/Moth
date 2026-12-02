use chrono::{DateTime, Utc};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorePrice {
    pub shop: String,
    pub amount_cents: i64,
    pub currency: String,
    pub regular_cents: Option<i64>,
    pub cut: Option<i64>,
    pub url: Option<String>,
    pub matched_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryLow {
    pub amount_cents: i64,
    pub currency: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PriceSummary {
    pub prices: Vec<StorePrice>,
    pub history_low: Option<HistoryLow>,
}

pub fn cheapest<'a>(prices: &'a [StorePrice], currency: &str) -> Option<&'a StorePrice> {
    prices.iter().filter(|p| p.currency == currency).min_by(|a, b| a.amount_cents.cmp(&b.amount_cents).then_with(|| a.shop.cmp(&b.shop)))
}

pub fn is_lowest_ever(current: &StorePrice, history_low: &HistoryLow) -> bool {
    current.currency == history_low.currency && current.amount_cents <= history_low.amount_cents
}

pub fn sort_cheapest_first(prices: &mut [StorePrice], currency: &str) {
    prices.sort_by(|a, b| {
        (a.currency != currency)
            .cmp(&(b.currency != currency))
            .then_with(|| a.currency.cmp(&b.currency))
            .then_with(|| a.amount_cents.cmp(&b.amount_cents))
            .then_with(|| a.shop.cmp(&b.shop))
    });
}

pub fn age_seconds(checked_at: &str, now: &str) -> Option<i64> {
    let then = DateTime::parse_from_rfc3339(checked_at).ok()?.with_timezone(&Utc);
    let now = DateTime::parse_from_rfc3339(now).ok()?.with_timezone(&Utc);
    Some((now - then).num_seconds().max(0))
}

pub fn is_stale(checked_at: Option<&str>, now: &str, max_age_seconds: i64) -> bool {
    match checked_at.and_then(|c| age_seconds(c, now)) {
        Some(age) => age >= max_age_seconds,
        None => true,
    }
}

fn cents(v: &Value) -> Option<(i64, String)> {
    let currency = v.get("currency")?.as_str()?.trim();
    if currency.is_empty() {
        return None;
    }
    let amount = match v.get("amountInt").and_then(Value::as_i64) {
        Some(n) => n,
        None => {
            let a = v.get("amount")?.as_f64()?;
            if !a.is_finite() {
                return None;
            }
            (a * 100.0).round() as i64
        }
    };
    (amount >= 0).then(|| (amount, currency.to_string()))
}

fn text(v: Option<&Value>) -> Option<String> {
    v?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn deal(v: &Value) -> Option<StorePrice> {
    let (amount_cents, currency) = cents(v.get("price")?)?;
    let shop = text(v.get("shop")?.get("name"))?;
    let regular_cents = v.get("regular").and_then(cents).filter(|(_, c)| *c == currency).map(|(n, _)| n);
    Some(StorePrice { shop, amount_cents, currency, regular_cents, cut: v.get("cut").and_then(Value::as_i64), url: text(v.get("url")), matched_title: None })
}

pub fn parse_prices(json: &str) -> Vec<(String, PriceSummary)> {
    let Ok(root) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let Some(items) = root.as_array() else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let id = text(item.get("id"))?;
            let prices = item.get("deals").and_then(Value::as_array).map(|d| d.iter().filter_map(deal).collect()).unwrap_or_default();
            let history_low = item.get("historyLow").and_then(|h| h.get("all")).and_then(cents).map(|(amount_cents, currency)| HistoryLow { amount_cents, currency });
            Some((id, PriceSummary { prices, history_low }))
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEvent {
    pub shop: String,
    pub ts: String,
    pub amount_cents: Option<i64>,
    pub currency: Option<String>,
    pub cut: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesPoint {
    pub day: String,
    pub amount_cents: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopSeries {
    pub shop: String,
    pub points: Vec<SeriesPoint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheapestPoint {
    pub day: String,
    pub amount_cents: i64,
    pub shop: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HistorySeries {
    pub currency: String,
    pub shops: Vec<ShopSeries>,
    pub cheapest: Vec<CheapestPoint>,
    pub lowest_ever: Option<CheapestPoint>,
}

pub fn parse_history(json: &str) -> Vec<HistoryEvent> {
    let Ok(root) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let Some(items) = root.as_array() else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let shop = text(item.get("shop")?.get("name"))?;
            let ts = DateTime::parse_from_rfc3339(item.get("timestamp")?.as_str()?).ok()?.with_timezone(&Utc).format("%Y-%m-%dT%H:%M:%SZ").to_string();
            let deal = item.get("deal").filter(|d| d.is_object());
            let (amount_cents, currency) = match deal.and_then(|d| d.get("price")).and_then(cents) {
                Some((a, c)) => (Some(a), Some(c)),
                None if deal.is_some() => return None,
                None => (None, None),
            };
            let cut = deal.and_then(|d| d.get("cut")).and_then(|c| c.as_i64().or_else(|| c.as_f64().filter(|f| f.is_finite()).map(|f| f.round() as i64)));
            Some(HistoryEvent { shop, ts, amount_cents, currency, cut })
        })
        .collect()
}

pub fn build_series(events: &[HistoryEvent], currency: &str) -> HistorySeries {
    let mut sorted: Vec<&HistoryEvent> = events.iter().filter(|e| e.currency.as_deref().is_none_or(|c| c == currency)).collect();
    sorted.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.shop.cmp(&b.shop)));
    let day = |e: &HistoryEvent| e.ts.get(..10).unwrap_or(&e.ts).to_string();
    let mut shops: Vec<ShopSeries> = Vec::new();
    for e in &sorted {
        let point = SeriesPoint { day: day(e), amount_cents: e.amount_cents };
        match shops.iter_mut().find(|s| s.shop == e.shop) {
            Some(s) => match s.points.last_mut() {
                Some(last) if last.day == point.day => *last = point,
                _ => s.points.push(point),
            },
            None => shops.push(ShopSeries { shop: e.shop.clone(), points: vec![point] }),
        }
    }
    shops.sort_by(|a, b| a.shop.cmp(&b.shop));
    let mut days: Vec<String> = shops.iter().flat_map(|s| s.points.iter().map(|p| p.day.clone())).collect();
    days.sort();
    days.dedup();
    let mut cheapest: Vec<CheapestPoint> = Vec::new();
    for d in days {
        let best = shops
            .iter()
            .filter_map(|s| s.points.iter().rev().find(|p| p.day <= d).and_then(|p| p.amount_cents).map(|a| (a, &s.shop)))
            .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        if let Some((amount_cents, shop)) = best {
            if cheapest.last().is_none_or(|l| l.amount_cents != amount_cents || l.shop != *shop) {
                cheapest.push(CheapestPoint { day: d, amount_cents, shop: shop.clone() });
            }
        }
    }
    let lowest_ever = shops
        .iter()
        .flat_map(|s| s.points.iter().filter_map(|p| p.amount_cents.map(|a| CheapestPoint { day: p.day.clone(), amount_cents: a, shop: s.shop.clone() })))
        .min_by(|a, b| a.amount_cents.cmp(&b.amount_cents).then_with(|| a.day.cmp(&b.day)).then_with(|| a.shop.cmp(&b.shop)));
    HistorySeries { currency: currency.to_string(), shops, cheapest, lowest_ever }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatedLow {
    pub amount_cents: i64,
    pub currency: String,
    pub day: Option<String>,
}

pub fn dated_low(low: &HistoryLow, series: &HistorySeries) -> DatedLow {
    let day = series
        .lowest_ever
        .as_ref()
        .filter(|p| series.currency == low.currency && p.amount_cents <= low.amount_cents)
        .map(|p| p.day.clone());
    DatedLow { amount_cents: low.amount_cents, currency: low.currency.clone(), day }
}

pub fn parse_lookup(json: &str) -> std::collections::HashMap<String, String> {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(json) else { return Default::default() };
    map.into_iter().filter_map(|(k, v)| text(Some(&v)).map(|id| (k, id))).collect()
}

pub fn parse_title(json: &str) -> Option<String> {
    text(serde_json::from_str::<Value>(json).ok()?.get("title"))
}

pub fn parse_shop_id(json: &str, title: &str) -> Option<i64> {
    let Value::Array(shops) = serde_json::from_str::<Value>(json).ok()? else { return None };
    shops.iter().find(|s| text(s.get("title")).is_some_and(|t| t.eq_ignore_ascii_case(title))).and_then(|s| s.get("id")?.as_i64())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(shop: &str, cents: i64, cur: &str) -> StorePrice {
        StorePrice { shop: shop.into(), amount_cents: cents, currency: cur.into(), regular_cents: None, cut: None, url: None, matched_title: None }
    }

    fn low(cents: i64, cur: &str) -> HistoryLow {
        HistoryLow { amount_cents: cents, currency: cur.into() }
    }

    #[test]
    fn cheapest_picks_the_lowest_in_the_currency_and_never_mixes_currencies() {
        let prices = [p("A", 500, "USD"), p("B", 1999, "EUR"), p("C", 1499, "EUR")];
        assert_eq!(cheapest(&prices, "EUR").unwrap().shop, "C");
        assert_eq!(cheapest(&prices, "USD").unwrap().shop, "A");
        assert!(cheapest(&prices, "GBP").is_none());
        assert!(cheapest(&[], "EUR").is_none());
    }

    #[test]
    fn cheapest_breaks_a_tie_by_shop_name() {
        let prices = [p("Zed", 100, "EUR"), p("Alpha", 100, "EUR")];
        assert_eq!(cheapest(&prices, "EUR").unwrap().shop, "Alpha");
    }

    #[test]
    fn lowest_ever_is_at_or_below_and_never_across_currencies() {
        assert!(is_lowest_ever(&p("A", 999, "EUR"), &low(999, "EUR")));
        assert!(is_lowest_ever(&p("A", 500, "EUR"), &low(999, "EUR")));
        assert!(!is_lowest_ever(&p("A", 1000, "EUR"), &low(999, "EUR")));
        assert!(!is_lowest_ever(&p("A", 100, "USD"), &low(999, "EUR")));
    }

    #[test]
    fn sorting_puts_the_wanted_currency_first_then_cheapest_first() {
        let mut prices = vec![p("A", 100, "USD"), p("C", 900, "EUR"), p("B", 900, "EUR"), p("D", 300, "EUR")];
        sort_cheapest_first(&mut prices, "EUR");
        let order: Vec<&str> = prices.iter().map(|x| x.shop.as_str()).collect();
        assert_eq!(order, ["D", "B", "C", "A"]);
        let mut none: Vec<StorePrice> = Vec::new();
        sort_cheapest_first(&mut none, "EUR");
        assert!(none.is_empty());
    }

    #[test]
    fn age_and_staleness_use_the_arguments_only() {
        let now = "2026-11-27T12:00:00Z";
        assert_eq!(age_seconds("2026-11-27T11:00:00Z", now), Some(3600));
        assert_eq!(age_seconds("2026-11-27T13:00:00Z", now), Some(0));
        assert_eq!(age_seconds("2026-11-27T13:00:00+02:00", now), Some(3600));
        assert_eq!(age_seconds("garbage", now), None);
        assert_eq!(age_seconds(now, "garbage"), None);
        assert!(!is_stale(Some("2026-11-27T11:00:00Z"), now, 86_400));
        assert!(is_stale(Some("2026-11-26T12:00:00Z"), now, 86_400));
        assert!(is_stale(None, now, 86_400));
        assert!(is_stale(Some("garbage"), now, 86_400));
    }

    const PRICES: &str = r#"[
      {"id":"018d937f-012f-73b8-ab2c-898516969e6a",
       "historyLow":{"all":{"amount":0.99,"amountInt":99,"currency":"EUR"},"y1":null,"m3":{"amount":9.99,"amountInt":999,"currency":"EUR"}},
       "deals":[
         {"shop":{"id":61,"name":"Steam"},"price":{"amount":31.99,"amountInt":3199,"currency":"EUR"},"regular":{"amount":39.99,"amountInt":3999,"currency":"EUR"},"cut":20,"voucher":null,"storeLow":null,"flag":null,"drm":[],"platforms":[],"timestamp":"2024-02-11T01:47:46+01:00","expiry":null,"url":"https://next.isthereanydeal.com/link/018d9386-7132-719b-89e1-e11b8c591ee7/?a=b&c=d"},
         {"shop":{"id":6,"name":"Fanatical"},"price":{"amount":29.5,"currency":"EUR"},"regular":{"amount":39.99,"amountInt":3999,"currency":"EUR"},"cut":26,"url":"https://itad.link/x/"}]},
      {"id":"018d937f-6ee4-73f5-858c-2fde3407462f","historyLow":{"all":null,"y1":null,"m3":null},"deals":[]}
    ]"#;

    #[test]
    fn the_prices_example_is_read_and_urls_are_kept_exactly() {
        let got = parse_prices(PRICES);
        assert_eq!(got.len(), 2);
        let (id, s) = &got[0];
        assert_eq!(id, "018d937f-012f-73b8-ab2c-898516969e6a");
        assert_eq!(s.prices.len(), 2);
        assert_eq!(
            s.prices[0],
            StorePrice {
                shop: "Steam".into(),
                amount_cents: 3199,
                currency: "EUR".into(),
                regular_cents: Some(3999),
                cut: Some(20),
                url: Some("https://next.isthereanydeal.com/link/018d9386-7132-719b-89e1-e11b8c591ee7/?a=b&c=d".into()),
                matched_title: None
            }
        );
        assert_eq!(s.prices[1].amount_cents, 2950);
        assert_eq!(s.history_low, Some(HistoryLow { amount_cents: 99, currency: "EUR".into() }));
        assert!(got[1].1.prices.is_empty() && got[1].1.history_low.is_none());
    }

    #[test]
    fn missing_or_wrongly_typed_fields_give_none_and_never_panic() {
        assert!(parse_prices("").is_empty());
        assert!(parse_prices("not json").is_empty());
        assert!(parse_prices("{}").is_empty());
        assert!(parse_prices(r#"{"prices":"x"}"#).is_empty());
        assert!(parse_prices(r#"[1,null,"a",{}]"#).is_empty());
        let odd = r#"[{"id":"g1","historyLow":{"all":{"amount":1.5,"currency":""}},"deals":[{"shop":{"name":5},"price":{"amountInt":"x","currency":"EUR"}},7]},
          {"id":"g2","historyLow":"x","deals":[{"shop":{"name":"S"},"price":{"amount":9.99,"currency":"USD"},"regular":{"amount":1,"currency":"EUR"},"cut":"x","url":3}]},
          {"id":"g3","deals":"x"}]"#;
        let got = parse_prices(odd);
        assert_eq!(got.len(), 3);
        assert!(got[0].1.prices.is_empty() && got[0].1.history_low.is_none());
        let s = &got[1].1;
        assert_eq!(s.prices[0].amount_cents, 999);
        assert_eq!((s.prices[0].regular_cents, s.prices[0].cut, s.prices[0].url.clone()), (None, None, None));
        assert!(s.history_low.is_none());
        assert!(got[2].1.prices.is_empty());
    }

    fn ev(shop: &str, ts: &str, cents: Option<i64>, cur: &str) -> HistoryEvent {
        HistoryEvent { shop: shop.into(), ts: ts.into(), amount_cents: cents, currency: cents.map(|_| cur.into()), cut: None }
    }

    #[test]
    fn history_is_parsed_with_utc_times_and_a_null_deal_means_withdrawn() {
        let j = r#"[
          {"timestamp":"2022-12-27T11:21:08+01:00","shop":{"id":61,"name":"Steam"},"deal":{"price":{"amount":9.99,"amountInt":999,"currency":"EUR"},"regular":{"amount":39.99,"amountInt":3999,"currency":"EUR"},"cut":75}},
          {"timestamp":"2022-12-28T00:00:00Z","shop":{"id":61,"name":"Steam"},"deal":null},
          {"timestamp":"bad","shop":{"name":"X"},"deal":null},
          {"timestamp":"2022-12-29T00:00:00Z","shop":{"name":"Y"},"deal":{"price":{"currency":"EUR"}}},
          5]"#;
        let got = parse_history(j);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], HistoryEvent { shop: "Steam".into(), ts: "2022-12-27T10:21:08Z".into(), amount_cents: Some(999), currency: Some("EUR".into()), cut: Some(75) });
        assert_eq!((got[1].amount_cents, got[1].currency.clone(), got[1].cut), (None, None, None));
        assert!(parse_history("").is_empty() && parse_history("{}").is_empty() && parse_history("null").is_empty());
    }

    #[test]
    fn the_lowest_ever_gets_a_day_only_when_the_series_reaches_it_in_the_same_currency() {
        let series = build_series(&[ev("Steam", "2024-01-05T10:00:00Z", Some(499), "EUR"), ev("GOG", "2024-02-01T10:00:00Z", Some(800), "EUR")], "EUR");
        let low = |a, c: &str| HistoryLow { amount_cents: a, currency: c.into() };
        assert_eq!(dated_low(&low(499, "EUR"), &series).day.as_deref(), Some("2024-01-05"));
        assert_eq!(dated_low(&low(600, "EUR"), &series).day.as_deref(), Some("2024-01-05"));
        assert_eq!(dated_low(&low(300, "EUR"), &series).day, None, "the real low is older than the window");
        assert_eq!(dated_low(&low(499, "USD"), &series).day, None);
        assert_eq!(dated_low(&low(499, "EUR"), &build_series(&[], "EUR")), DatedLow { amount_cents: 499, currency: "EUR".into(), day: None });
    }

    #[test]
    fn a_series_per_shop_and_the_cheapest_line_never_mix_currencies() {
        let events = [
            ev("Steam", "2024-01-01T10:00:00Z", Some(3000), "EUR"),
            ev("GOG", "2024-01-03T10:00:00Z", Some(2500), "EUR"),
            ev("Steam", "2024-01-05T10:00:00Z", Some(2000), "EUR"),
            ev("GOG", "2024-01-06T10:00:00Z", None, "EUR"),
            ev("Steam", "2024-01-08T10:00:00Z", Some(100), "USD"),
            ev("Steam", "2024-01-09T08:00:00Z", Some(3000), "EUR"),
            ev("Steam", "2024-01-09T20:00:00Z", Some(2800), "EUR"),
        ];
        let s = build_series(&events, "EUR");
        assert_eq!(s.currency, "EUR");
        assert_eq!(s.shops.iter().map(|x| x.shop.as_str()).collect::<Vec<_>>(), ["GOG", "Steam"]);
        assert_eq!(s.shops[1].points.len(), 3);
        assert_eq!(s.shops[1].points[2], SeriesPoint { day: "2024-01-09".into(), amount_cents: Some(2800) });
        let line: Vec<(&str, i64, &str)> = s.cheapest.iter().map(|p| (p.day.as_str(), p.amount_cents, p.shop.as_str())).collect();
        assert_eq!(line, [("2024-01-01", 3000, "Steam"), ("2024-01-03", 2500, "GOG"), ("2024-01-05", 2000, "Steam"), ("2024-01-09", 2800, "Steam")]);
        assert_eq!(s.lowest_ever, Some(CheapestPoint { day: "2024-01-05".into(), amount_cents: 2000, shop: "Steam".into() }));
        let usd = build_series(&events, "USD");
        assert_eq!(usd.lowest_ever.map(|p| p.amount_cents), Some(100));
        assert_eq!(usd.cheapest.len(), 1);
    }

    #[test]
    fn an_empty_history_gives_an_empty_series() {
        let s = build_series(&[], "EUR");
        assert!(s.shops.is_empty() && s.cheapest.is_empty() && s.lowest_ever.is_none());
        let only_withdrawn = build_series(&[ev("A", "2024-01-01T00:00:00Z", None, "EUR")], "EUR");
        assert!(only_withdrawn.cheapest.is_empty() && only_withdrawn.lowest_ever.is_none());
    }

    #[test]
    fn lookups_titles_and_shop_ids_are_read_tolerantly() {
        let m = parse_lookup(r#"{"app/220":"018d937f-0000-0000-0000-000000000001","app/5":null,"x":7,"y":""}"#);
        assert_eq!(m.len(), 1);
        assert_eq!(m["app/220"], "018d937f-0000-0000-0000-000000000001");
        assert!(parse_lookup("[]").is_empty() && parse_lookup("junk").is_empty());
        assert_eq!(parse_title(r#"{"id":"u","title":" Hades "}"#).as_deref(), Some("Hades"));
        assert_eq!(parse_title(r#"{"title":3}"#), None);
        assert_eq!(parse_title("[]"), None);
        let shops = r#"[{"id":6,"title":"Fanatical"},{"id":61,"title":"Steam"},{"id":"x","title":"Bad"}]"#;
        assert_eq!(parse_shop_id(shops, "steam"), Some(61));
        assert_eq!(parse_shop_id(shops, "Bad"), None);
        assert_eq!(parse_shop_id(shops, "GOG"), None);
        assert_eq!(parse_shop_id("{}", "Steam"), None);
    }
}
