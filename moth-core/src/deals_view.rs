//! The Deals panel: released wishlist games you do not own and released DLC for games you own, sorted by the biggest cut.
//! Plain data in, plain data out; the words and sums come from `prices_view`. Rationale in src-tauri/README.md,
//! "Wishlist prices (ITAD)".

use chrono::NaiveDate;
use serde::Serialize;

use crate::i18n::{tr, tr_plural_with, tr_with, Lang};
use crate::prices::{HistorySeries, PriceSummary};
use crate::prices_view::{cut_percent, game_view, history_view, money, GameInput, PanelState, WishOfferView};

/// One candidate for the panel as the stored rows give it: a released wishlist game or a released DLC.
pub struct DealInput<'a> {
    pub appid: &'a str,
    pub name: &'a str,
    /// The owned game a DLC belongs to.
    pub dlc_of: Option<(&'a str, &'a str)>,
    pub summary: &'a PriceSummary,
    pub checked_at: Option<&'a str>,
    pub series: Option<&'a HistorySeries>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DealGameOf {
    pub appid: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DealItem {
    pub appid: String,
    pub name: String,
    pub dlc_of: Option<DealGameOf>,
    pub on_sale: bool,
    pub at_lowest: bool,
    /// The discount from the regular price in whole percent; 0 at full price.
    pub cut_pct: u8,
    /// "−40%", empty at full price.
    pub cut: String,
    /// Prices in whole currency units, for the year chart.
    pub now: f64,
    pub regular: f64,
    pub lowest: f64,
    /// 0..=100 position on the theme's deal gradient.
    pub strength: u8,
    /// 0 at the lowest ever, 1 at the regular price.
    pub meter: f64,
    pub cheapest: String,
    pub shop: String,
    /// The cheapest store's link exactly as ITAD gave it; empty when it gave none.
    pub url: String,
    /// The cheapest price is a CheapShark dollar price converted at a daily rate, so it is shown as "about".
    pub approx: bool,
    /// The cheapest price is a CheapShark price left in US dollars (no rate today).
    pub usd: bool,
    pub verdict: String,
    /// "Nothing has been cheaper." or "€2.00 above its lowest ever".
    pub verdict_line: String,
    /// How often it goes on sale; empty without a stored year.
    pub sale_story: String,
    /// "Lowest €4.99"
    pub lowest_text: String,
    /// "Regular €19.99"
    pub regular_text: String,
    /// The cheapest price over the last year as steps: (day, price in whole currency units).
    pub history: Vec<(String, f64)>,
    pub offers: Vec<WishOfferView>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DealFilter {
    /// `sale`, `lowest` or `all`.
    pub key: String,
    pub label: String,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DealsView {
    pub state: PanelState,
    pub today: String,
    /// "Refreshed 3 h ago", empty before the first refresh.
    pub checked: String,
    pub country: String,
    /// "11 on sale · 6 at their lowest price".
    pub subtitle: String,
    /// When the last price check ran and what it did, empty before the first one.
    pub last_check: String,
    pub filters: Vec<DealFilter>,
    pub items: Vec<DealItem>,
    /// An IsThereAnyDeal key is saved, so its credit shows.
    pub itad: bool,
    /// Some price here was converted from dollars, so the exchange-rate credit shows.
    pub rates: bool,
}

fn item_of(lang: Lang, today: NaiveDate, input: &DealInput) -> Option<DealItem> {
    let game = GameInput { appid: input.appid, summary: input.summary, checked_at: input.checked_at, series: input.series };
    let v = game_view(lang, &game, today);
    if v.none.is_some() || v.now_cents <= 0 {
        return None;
    }
    let history = input.series.and_then(|s| history_view(lang, input.appid, input.summary, s, today));
    let cut_pct = cut_percent(v.now_cents, v.regular_cents).clamp(0, 100) as u8;
    let currency = input.summary.prices.first().map(|p| p.currency.as_str()).unwrap_or_default();
    let money_text = |cents| money(lang, cents, currency);
    Some(DealItem {
        appid: input.appid.to_string(),
        name: input.name.to_string(),
        dlc_of: input.dlc_of.map(|(appid, name)| DealGameOf { appid: appid.to_string(), name: name.to_string() }),
        on_sale: cut_pct >= 1,
        at_lowest: v.at_lowest,
        cut_pct,
        cut: v.cut,
        now: v.now_cents as f64 / 100.0,
        regular: v.regular_cents as f64 / 100.0,
        lowest: v.lowest_cents as f64 / 100.0,
        strength: v.strength,
        meter: v.meter,
        cheapest: v.cheapest.unwrap_or_default(),
        shop: v.shop.unwrap_or_default(),
        url: v.offers.first().map(|o| o.url.clone()).unwrap_or_default(),
        approx: v.offers.first().is_some_and(|o| o.approx),
        usd: v.offers.first().is_some_and(|o| o.usd),
        verdict: v.verdict.unwrap_or_default(),
        verdict_line: v.above.unwrap_or_default(),
        sale_story: history.as_ref().map(|h| h.story.clone()).unwrap_or_default(),
        lowest_text: tr_with(lang, "Lowest {}", &[&money_text(v.lowest_cents)]),
        regular_text: tr_with(lang, "Regular {}", &[&money_text(v.regular_cents)]),
        history: history.map(|h| h.points).unwrap_or_default(),
        offers: v.offers,
    })
}

pub fn deals_view(lang: Lang, state: PanelState, country: &str, today: NaiveDate, now: &str, inputs: &[DealInput]) -> DealsView {
    let newest = inputs.iter().filter_map(|g| g.checked_at).filter_map(|c| crate::prices::age_seconds(c, now)).min();
    let checked = newest.map(|secs| tr_with(lang, "Refreshed {}", &[&crate::connector_state::relative_age(lang, secs)])).unwrap_or_default();
    let mut items: Vec<DealItem> = inputs.iter().filter_map(|i| item_of(lang, today, i)).collect();
    items.sort_by(|a, b| b.cut_pct.cmp(&a.cut_pct).then_with(|| a.name.cmp(&b.name)));
    if crate::prices_view::currency_of(country) == crate::cheapshark::CURRENCY {
        for item in &mut items {
            item.usd = false;
            item.offers.iter_mut().for_each(|o| o.usd = false);
        }
    }
    let on_sale = items.iter().filter(|i| i.on_sale).count() as u32;
    let lowest = items.iter().filter(|i| i.at_lowest).count() as u32;
    let subtitle = match (state, items.len()) {
        (_, 0) => String::new(),
        (PanelState::Ready | PanelState::Error, _) => tr_plural_with(lang, lowest.into(), "{2} on sale \u{b7} {1} at its lowest price", "{2} on sale \u{b7} {1} at their lowest price", &[&on_sale.to_string()]),
        _ => String::new(),
    };
    let filters = vec![
        DealFilter { key: "sale".into(), label: tr(lang, "On sale"), count: on_sale },
        DealFilter { key: "lowest".into(), label: tr(lang, "At its lowest price"), count: lowest },
        DealFilter { key: "all".into(), label: tr(lang, "All"), count: items.len() as u32 },
    ];
    let last_check = checked.clone();
    let rates = items.iter().any(|i| i.approx || i.offers.iter().any(|o| o.approx));
    DealsView { state, today: today.format("%Y-%m-%d").to_string(), checked, country: country.to_string(), subtitle, last_check, filters, items, itad: false, rates }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prices::{HistoryLow, StorePrice};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn summary(now: i64, regular: i64, low: i64) -> PriceSummary {
        PriceSummary {
            prices: vec![StorePrice { shop: "Steam".into(), amount_cents: now, currency: "EUR".into(), regular_cents: Some(regular), cut: None, url: Some("https://example.com".into()), matched_title: Some("G".into()) }],
            history_low: Some(HistoryLow { amount_cents: low, currency: "EUR".into() }),
        }
    }

    #[test]
    fn deals_sort_by_cut_and_count_filters() {
        let (a, b, c) = (summary(3000, 5000, 2000), summary(2000, 4000, 2000), summary(5000, 5000, 3000));
        let free = summary(0, 2000, 0);
        let inputs = [
            DealInput { appid: "1", name: "Alpha", dlc_of: None, summary: &a, checked_at: None, series: None },
            DealInput { appid: "2", name: "Beta DLC", dlc_of: Some(("9", "Owned")), summary: &b, checked_at: None, series: None },
            DealInput { appid: "3", name: "Gamma", dlc_of: None, summary: &c, checked_at: None, series: None },
            DealInput { appid: "5", name: "Free", dlc_of: None, summary: &free, checked_at: None, series: None },
            DealInput { appid: "4", name: "Nothing", dlc_of: None, summary: &PriceSummary::default(), checked_at: None, series: None },
        ];
        let v = deals_view(Lang::English, PanelState::Ready, "DE", d("2026-11-28"), "2026-11-28T10:00:00Z", &inputs);
        let order: Vec<&str> = v.items.iter().map(|i| i.appid.as_str()).collect();
        assert_eq!(order, ["2", "1", "3"]);
        assert_eq!((v.items[0].cut_pct, v.items[1].cut_pct, v.items[2].cut_pct), (50, 40, 0));
        assert!(v.items[0].at_lowest && !v.items[1].at_lowest && !v.items[2].on_sale);
        assert_eq!(v.items[0].dlc_of.as_ref().unwrap().name, "Owned");
        assert_eq!(v.subtitle, "2 on sale \u{b7} 1 at its lowest price");
        let subtitle = |lang| deals_view(lang, PanelState::Ready, "DE", d("2026-11-28"), "2026-11-28T10:00:00Z", &inputs).subtitle;
        assert_eq!(subtitle(Lang::German), "2 im Angebot \u{b7} 1 zum niedrigsten Preis");
        assert_eq!(subtitle(Lang::French), "2 en promo \u{b7} 1 \u{e0} son prix le plus bas");
        assert_eq!(v.filters.iter().map(|f| f.count).collect::<Vec<_>>(), [2, 1, 3]);
        assert_eq!((v.checked.as_str(), v.last_check.as_str()), ("", ""));
    }

    #[test]
    fn last_check_names_the_newest_price_check() {
        let a = summary(3000, 5000, 2000);
        let inputs = [DealInput { appid: "1", name: "Alpha", dlc_of: None, summary: &a, checked_at: Some("2026-11-28T07:00:00Z"), series: None }];
        let v = deals_view(Lang::English, PanelState::Ready, "DE", d("2026-11-28"), "2026-11-28T10:00:00Z", &inputs);
        assert_eq!(v.last_check, "Refreshed 3 h ago");
        assert_eq!(v.last_check, v.checked);
    }

    fn from_cheapshark(currency: &str) -> PriceSummary {
        let mut s = summary(2999, 4999, 2000);
        s.prices[0].currency = currency.into();
        s.history_low.as_mut().unwrap().currency = currency.into();
        s.prices[0].url = Some(crate::cheapshark::redirect_url("abc"));
        s
    }

    #[test]
    fn a_converted_cheapshark_price_is_about_and_a_dollar_one_is_marked_usd() {
        let (eur, usd, itad) = (from_cheapshark("EUR"), from_cheapshark("USD"), summary(2999, 4999, 2000));
        let inputs = [
            DealInput { appid: "1", name: "A", dlc_of: None, summary: &eur, checked_at: None, series: None },
            DealInput { appid: "2", name: "B", dlc_of: None, summary: &usd, checked_at: None, series: None },
            DealInput { appid: "3", name: "C", dlc_of: None, summary: &itad, checked_at: None, series: None },
        ];
        let v = deals_view(Lang::English, PanelState::Ready, "DE", d("2026-11-28"), "2026-11-28T10:00:00Z", &inputs);
        let by = |id: &str| v.items.iter().find(|i| i.appid == id).unwrap();
        assert!(by("1").approx && !by("1").usd && by("1").offers[0].approx);
        assert!(!by("2").approx && by("2").usd && by("2").offers[0].usd);
        assert!(!by("3").approx && !by("3").usd);
        assert!(v.rates);
        let plain = deals_view(Lang::English, PanelState::Ready, "DE", d("2026-11-28"), "2026-11-28T10:00:00Z", &inputs[2..]);
        assert!(!plain.rates);
        let dollars = deals_view(Lang::English, PanelState::Error, "US", d("2026-11-28"), "2026-11-28T10:00:00Z", &inputs[1..2]);
        assert!(!dollars.items[0].usd && !dollars.items[0].offers[0].usd);
        assert!(!dollars.subtitle.is_empty(), "a refused key still lists the prices there are");
    }
}
