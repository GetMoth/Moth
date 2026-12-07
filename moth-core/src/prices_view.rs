//! The Wishlist price panel's words and sums (PRICES_SPEC.md). Plain data in, plain data out: the caller passes today, the
//! clock reading and the stored prices, so the verdict and the sale story read the same on every platform. Rationale in
//! src-tauri/README.md, "Wishlist prices (ITAD)".

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::i18n::{day_phrase, decimal, DatePrep};
use crate::i18n::{tr, tr_plural, tr_plural_with, tr_with, Lang};
use crate::prices::{age_seconds, cheapest, dated_low, is_lowest_ever, sort_cheapest_first, HistorySeries, PriceSummary, StorePrice};

/// What the panel can say about prices as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum PanelState {
    /// No key saved: nothing is fetched.
    Off,
    /// A check is running and nothing is stored yet.
    Checking,
    /// IsThereAnyDeal refused the saved key.
    Error,
    Ready,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WishOfferView {
    pub shop: String,
    /// The store's own name for what matched, so a wrong edition is visible.
    pub title: String,
    pub price: String,
    /// "−28%", empty at full price.
    pub cut: String,
    /// A small discount: shown quietly.
    pub cut_weak: bool,
    /// 0..=100 position on the theme's deal gradient.
    pub strength: u8,
    /// The store's link exactly as ITAD gave it.
    pub url: String,
    /// A CheapShark dollar price converted at a daily rate: shown as "about".
    pub approx: bool,
    /// A CheapShark price left in US dollars because no rate is known today.
    pub usd: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WishGameView {
    /// Why there are no prices ("No price found"); set when nothing matched or nothing is sold.
    pub none: Option<String>,
    pub cheapest: Option<String>,
    pub shop: Option<String>,
    pub regular: Option<String>,
    pub at_lowest: bool,
    /// "Lowest ever" or "Lowest ever €29.99, on 2 Sep 2026".
    pub lowest: Option<String>,
    pub verdict: Option<String>,
    /// The verdict is worth showing on the list row.
    pub show_verdict: bool,
    pub strength: u8,
    /// 0 at the lowest ever, 1 at the regular price.
    pub meter: f64,
    /// "Nothing has been cheaper." or "€2.00 above its lowest ever".
    pub above: Option<String>,
    pub cut: String,
    pub cut_weak: bool,
    pub offers: Vec<WishOfferView>,
    /// The cheapest price, the regular price and the lowest ever in cents; the Deals panel draws them on its year chart.
    pub now_cents: i64,
    pub regular_cents: i64,
    pub lowest_cents: i64,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WishPricesView {
    pub state: PanelState,
    /// ISO day the view was built for; the chart's right edge.
    pub today: String,
    /// "Refreshed 3 h ago"; empty until prices were first refreshed.
    pub checked: String,
    pub country: String,
    pub games: BTreeMap<String, WishGameView>,
}

/// The price key and country as Settings shows them.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PricesSetup {
    pub key_saved: bool,
    /// The country prices are asked for (the person's pick, or the system's until they pick).
    pub country: String,
    /// Every country the picker offers, as two-letter codes; the page names them in its own language.
    pub countries: Vec<String>,
    /// The ISO currency of each country in `countries`, same order. Settings shows the currency first ("€ Euro · Germany"):
    /// stores price per country, so the setting stays a country.
    pub currencies: Vec<String>,
    /// Every store a price has been stored for; the picker offers these.
    pub shops: Vec<String>,
    /// The stores prices are shown for; empty means every store.
    pub chosen: Vec<String>,
}

pub fn setup(key_saved: bool, country: &str, shops: Vec<String>, chosen: Vec<String>) -> PricesSetup {
    PricesSetup { key_saved, country: country.to_string(), countries: COUNTRIES.iter().map(|c| c.to_string()).collect(), currencies: COUNTRIES.iter().map(|c| currency_of(c).to_string()).collect(), shops, chosen }
}

/// Keeps only the prices from the chosen stores; an empty choice keeps them all.
pub fn only_chosen(prices: &mut Vec<StorePrice>, chosen: &[String]) {
    if !chosen.is_empty() {
        prices.retain(|p| chosen.iter().any(|c| c == &p.shop));
    }
}

/// One wishlist game as the stored rows give it.
pub struct GameInput<'a> {
    pub appid: &'a str,
    pub summary: &'a PriceSummary,
    pub checked_at: Option<&'a str>,
    pub series: Option<&'a HistorySeries>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WishHistoryView {
    pub appid: String,
    pub today: String,
    /// The cheapest price over the last year as steps: (day, price in whole currency units).
    pub points: Vec<(String, f64)>,
    pub regular: f64,
    pub lowest: f64,
    pub highest: f64,
    pub now: f64,
    pub strength: u8,
    pub lowest_label: String,
    pub regular_label: String,
    /// The chart's axis ends, as money: the lowest and the highest price of the year.
    pub lowest_price: String,
    pub highest_price: String,
    /// How often it goes on sale and when it was lowest.
    pub story: String,
}

/// The countries a price check can be asked for (ITAD takes a two-letter code); the Settings picker names them.
pub const COUNTRIES: [&str; 42] = [
    "DE", "AT", "CH", "FR", "ES", "PT", "IT", "NL", "BE", "LU", "IE", "GB", "US", "CA", "AU", "NZ", "PL", "CZ", "SK", "HU", "RO", "BG", "HR", "SI", "RS", "GR", "TR", "SE", "NO", "DK", "FI", "EE", "LV", "LT", "UA", "JP", "KR", "BR", "MX", "AR", "CL", "IN",
];

/// The currency a country's store prices come in.
pub fn currency_of(country: &str) -> &'static str {
    match country {
        "CH" => "CHF",
        "GB" => "GBP",
        "US" => "USD",
        "CA" => "CAD",
        "AU" => "AUD",
        "NZ" => "NZD",
        "PL" => "PLN",
        "CZ" => "CZK",
        "HU" => "HUF",
        "RO" => "RON",
        "BG" => "BGN",
        "RS" => "RSD",
        "TR" => "TRY",
        "SE" => "SEK",
        "NO" => "NOK",
        "DK" => "DKK",
        "UA" => "UAH",
        "JP" => "JPY",
        "KR" => "KRW",
        "BR" => "BRL",
        "MX" => "MXN",
        "AR" => "ARS",
        "CL" => "CLP",
        "IN" => "INR",
        _ => "EUR",
    }
}

/// The country a system locale names ("de_DE.UTF-8", "en-GB", "sr_RS@latin"), when it is one the picker offers.
pub fn country_from_locale(locale: &str) -> Option<&'static str> {
    let base = locale.split(['.', '@']).next().unwrap_or("");
    let region = base.split(['_', '-']).nth(1)?.to_ascii_uppercase();
    COUNTRIES.iter().find(|c| **c == region).copied()
}

/// The country to ask prices for: the person's pick, else the system locale's, else the United States.
pub fn resolve_country(setting: &str, locale: Option<&str>) -> &'static str {
    COUNTRIES.iter().find(|c| **c == setting).copied().or_else(|| locale.and_then(country_from_locale)).unwrap_or("US")
}

fn position(price: i64, lowest: i64, regular: i64) -> f64 {
    let span = (regular - lowest).max(1) as f64;
    (((price - lowest) as f64) / span).clamp(0.0, 1.0)
}

/// How strong a price looks on the theme's gradient: 100 at the lowest ever, fading to 0 at the regular price. The square
/// root moves a price off full strength quickly, so full strength always means a real deal.
pub fn deal_strength(price: i64, lowest: i64, regular: i64) -> u8 {
    (100.0 * (1.0 - position(price, lowest, regular).sqrt())).round() as u8
}

pub(crate) fn cut_percent(price: i64, regular: i64) -> i64 {
    ((1.0 - price as f64 / regular.max(1) as f64) * 100.0).round() as i64
}

/// The discount from the regular price as "−28%"; empty at full price.
pub fn discount(price: i64, regular: i64) -> String {
    let cut = cut_percent(price, regular);
    if cut >= 1 { format!("\u{2212}{cut}%") } else { String::new() }
}

/// One phrase for how good a price is, on the same scale as the gradient.
pub fn verdict(lang: Lang, price: i64, lowest: i64, regular: i64) -> String {
    let pos = position(price, lowest, regular);
    let word = if pos <= 0.02 {
        "Lowest ever"
    } else if pos < 0.25 {
        "Good price"
    } else if pos < 0.6 {
        "Fair price"
    } else if pos < 0.98 {
        "Small discount"
    } else {
        "Full price"
    };
    tr(lang, word)
}

/// How a currency is written: its sign, whether the sign follows the number, and whether it has no minor unit in daily use.
struct Style {
    sign: &'static str,
    after: bool,
    whole: bool,
}

fn style(currency: &str) -> Option<Style> {
    let (sign, after, whole) = match currency {
        "EUR" => ("\u{20ac}", false, false),
        "USD" => ("$", false, false),
        "GBP" => ("\u{a3}", false, false),
        "CAD" => ("CA$", false, false),
        "AUD" => ("A$", false, false),
        "NZD" => ("NZ$", false, false),
        "MXN" => ("MX$", false, false),
        "BRL" => ("R$", false, false),
        "INR" => ("\u{20b9}", false, false),
        "JPY" => ("\u{a5}", false, true),
        "KRW" => ("\u{20a9}", false, true),
        "CHF" => ("CHF", false, false),
        "PLN" => ("z\u{142}", true, false),
        "CZK" => ("K\u{10d}", true, false),
        "SEK" | "NOK" | "DKK" => ("kr", true, false),
        "HUF" => ("Ft", true, true),
        "RON" => ("lei", true, false),
        "TRY" => ("\u{20ba}", false, false),
        _ => return None,
    };
    Some(Style { sign, after, whole })
}

/// An amount the language's way, in the currency's own habit: "\u{20ac}26.54" or "26,54\u{a0}\u{20ac}" for the euro (sign after the number
/// where the language uses a decimal comma), "26,54\u{a0}z\u{142}" for the zloty, "\u{a5}3,980" for the yen (no minor unit), "CHF\u{a0}26.54"
/// for the franc. A currency without a common sign gets its code after the number. `cents` are hundredths of the unit, as
/// IsThereAnyDeal gives them; a price is never converted.
pub fn money(lang: Lang, cents: i64, currency: &str) -> String {
    let comma = decimal(lang, 1.5, 1).contains(',');
    let Some(st) = style(currency) else {
        return format!("{}\u{a0}{currency}", decimal(lang, cents as f64 / 100.0, 2));
    };
    let number = decimal(lang, cents as f64 / 100.0, if st.whole { 0 } else { 2 });
    if st.after || comma {
        format!("{number}\u{a0}{}", st.sign)
    } else if st.sign.chars().all(|c| c.is_ascii_uppercase()) {
        format!("{}\u{a0}{number}", st.sign)
    } else {
        format!("{}{number}", st.sign)
    }
}

fn day_of(day: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(day.get(..10)?, "%Y-%m-%d").ok()
}

/// How often it goes on sale and when it was lowest, so you can tell whether to wait. `steps` are the cheapest price by
/// day (cents), `regular` the full price; a sale starts where the price drops below the regular price.
pub fn sale_story(lang: Lang, steps: &[(String, i64)], regular: i64, lowest_on: Option<NaiveDate>, today: NaiveDate) -> String {
    let mut starts: Vec<NaiveDate> = Vec::new();
    for (i, (day, price)) in steps.iter().enumerate() {
        let before = if i == 0 { regular } else { steps[i - 1].1 };
        if *price < regular && before >= regular {
            if let Some(d) = day_of(day) {
                starts.push(d);
            }
        }
    }
    let low_text = lowest_on.filter(|d| *d != today).map(|d| tr_with(lang, "lowest on {}", &[&day_phrase(lang, d, today.year(), DatePrep::On)]));
    if starts.len() <= 1 {
        return match low_text {
            None => tr(lang, "Its first sale since it came out"),
            Some(low) => tr_with(lang, "First sale since it came out \u{b7} {}", &[&low]),
        };
    }
    let span_days = (*starts.last().unwrap() - starts[0]).num_days() as f64;
    let gap = span_days / (starts.len() - 1) as f64 / 30.0;
    let every = if gap < 1.5 { tr(lang, "about every month") } else { tr_plural(lang, gap.round() as i64, "about every {} month", "about every {} months") };
    let n = starts.len() as i64;
    tr_plural_sales(lang, n, &every, low_text.as_deref())
}

fn tr_plural_sales(lang: Lang, n: i64, every: &str, low: Option<&str>) -> String {
    match low {
        None => tr_plural_with(lang, n, "{} sale this year, {}", "{} sales this year, {}", &[every]),
        Some(low) => tr_plural_with(lang, n, "{} sale this year, {} \u{b7} {}", "{} sales this year, {} \u{b7} {}", &[every, low]),
    }
}

fn offer_view(lang: Lang, p: &StorePrice, lowest: i64, regular: i64) -> Option<WishOfferView> {
    let strength = deal_strength(p.amount_cents, lowest, regular);
    Some(WishOfferView {
        shop: p.shop.clone(),
        title: p.matched_title.clone().unwrap_or_default(),
        price: money(lang, p.amount_cents, &p.currency),
        cut: discount(p.amount_cents, regular),
        cut_weak: strength < 35,
        strength,
        approx: p.url.as_deref().is_some_and(|u| crate::cheapshark::is_converted(u, &p.currency)),
        usd: p.url.as_deref().is_some_and(|u| crate::cheapshark::is_unconverted(u, &p.currency)),
        url: p.url.clone()?,
    })
}

/// The panel's view of one game, or the quiet "none" when there is nothing to price.
pub fn game_view(lang: Lang, input: &GameInput, today: NaiveDate) -> WishGameView {
    let none = || WishGameView { none: Some(tr(lang, "No price found")), ..Default::default() };
    let currency = input.summary.history_low.as_ref().map(|h| h.currency.clone()).or_else(|| input.summary.prices.first().map(|p| p.currency.clone()));
    let Some(currency) = currency else { return none() };
    let mut prices = input.summary.prices.clone();
    sort_cheapest_first(&mut prices, &currency);
    prices.retain(|p| p.currency == currency);
    let Some(best) = cheapest(&prices, &currency).cloned() else { return none() };
    let regular = best.regular_cents.or_else(|| prices.iter().filter_map(|p| p.regular_cents).max()).unwrap_or(best.amount_cents).max(best.amount_cents);
    let recorded = input.summary.history_low.as_ref().filter(|h| h.currency == currency);
    let low_cents = recorded.map(|h| h.amount_cents).unwrap_or(best.amount_cents).min(best.amount_cents);
    let at_lowest = recorded.is_none_or(|h| is_lowest_ever(&best, h));
    let strength = deal_strength(best.amount_cents, low_cents, regular);
    let lowest = if at_lowest {
        tr(lang, "Lowest ever")
    } else {
        let day = input.summary.history_low.as_ref().zip(input.series).and_then(|(low, s)| dated_low(low, s).day).and_then(|d| day_of(&d));
        match day {
            Some(d) => tr_with(lang, "Lowest ever {}, on {}", &[&money(lang, low_cents, &currency), &day_phrase(lang, d, today.year(), DatePrep::On)]),
            None => tr_with(lang, "Lowest ever {}", &[&money(lang, low_cents, &currency)]),
        }
    };
    let above = if best.amount_cents <= low_cents {
        tr(lang, "Nothing has been cheaper.")
    } else {
        tr_with(lang, "{} above its lowest ever", &[&money(lang, best.amount_cents - low_cents, &currency)])
    };
    WishGameView {
        none: None,
        cheapest: Some(money(lang, best.amount_cents, &currency)),
        shop: Some(best.shop.clone()),
        regular: Some(money(lang, regular, &currency)),
        at_lowest,
        lowest: Some(lowest),
        verdict: Some(verdict(lang, best.amount_cents, low_cents, regular)),
        show_verdict: strength >= 50,
        strength,
        meter: position(best.amount_cents, low_cents, regular),
        above: Some(above),
        cut: discount(best.amount_cents, regular),
        cut_weak: strength < 35,
        offers: prices.iter().filter_map(|p| offer_view(lang, p, low_cents, regular)).collect(),
        now_cents: best.amount_cents,
        regular_cents: regular,
        lowest_cents: low_cents,
    }
}

/// The whole panel. `now` is an RFC 3339 reading of the clock, only for "Refreshed 3 h ago".
pub fn panel_view(lang: Lang, state: PanelState, country: &str, today: NaiveDate, now: &str, games: &[GameInput]) -> WishPricesView {
    let newest = games.iter().filter_map(|g| g.checked_at).filter_map(|c| age_seconds(c, now)).min();
    let checked = newest.map(|secs| tr_with(lang, "Refreshed {}", &[&crate::connector_state::relative_age(lang, secs)])).unwrap_or_default();
    let games = games.iter().map(|g| (g.appid.to_string(), game_view(lang, g, today))).collect();
    WishPricesView { state, today: today.format("%Y-%m-%d").to_string(), checked, country: country.to_string(), games }
}

/// The year chart and the sale story for one picked game; none when no price is known.
pub fn history_view(lang: Lang, appid: &str, summary: &PriceSummary, series: &HistorySeries, today: NaiveDate) -> Option<WishHistoryView> {
    let currency = &series.currency;
    let prices: Vec<&StorePrice> = summary.prices.iter().filter(|p| &p.currency == currency).collect();
    let best = prices.iter().min_by_key(|p| p.amount_cents).copied();
    let mut steps: Vec<(String, i64)> = series.cheapest.iter().map(|c| (c.day.clone(), c.amount_cents)).collect();
    let now = best.map(|b| b.amount_cents).or_else(|| steps.last().map(|s| s.1))?;
    let today_text = today.format("%Y-%m-%d").to_string();
    if steps.last().is_none_or(|s| s.1 != now) {
        steps.push((today_text.clone(), now));
    }
    let history_low = summary.history_low.as_ref().filter(|h| &h.currency == currency).map(|h| h.amount_cents);
    let step_low = steps.iter().map(|s| s.1).min().unwrap_or(now);
    let lowest = history_low.unwrap_or(step_low).min(step_low);
    let highest = steps.iter().map(|s| s.1).max().unwrap_or(now);
    let regular = best.and_then(|b| b.regular_cents).or_else(|| prices.iter().filter_map(|p| p.regular_cents).max()).unwrap_or(highest).max(now);
    let lowest_on = summary.history_low.as_ref().and_then(|l| dated_low(l, series).day).and_then(|d| day_of(&d)).or_else(|| (now <= lowest).then_some(today));
    let story = sale_story(lang, &steps, regular, lowest_on, today);
    Some(WishHistoryView {
        appid: appid.to_string(),
        today: today_text,
        points: steps.iter().map(|(d, c)| (d.clone(), *c as f64 / 100.0)).collect(),
        regular: regular as f64 / 100.0,
        lowest: lowest as f64 / 100.0,
        highest: highest as f64 / 100.0,
        now: now as f64 / 100.0,
        strength: deal_strength(now, lowest, regular),
        lowest_label: tr_with(lang, "Lowest {}", &[&money(lang, lowest, currency)]),
        regular_label: tr_with(lang, "Regular {}", &[&money(lang, regular, currency)]),
        lowest_price: money(lang, lowest, currency),
        highest_price: money(lang, highest, currency),
        story,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prices::{CheapestPoint, HistoryLow};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn offer(shop: &str, cents: i64, regular: i64) -> StorePrice {
        StorePrice { shop: shop.into(), amount_cents: cents, currency: "EUR".into(), regular_cents: Some(regular), cut: None, url: Some(format!("https://example.com/{shop}")), matched_title: Some("Game".into()) }
    }

    #[test]
    fn the_country_follows_the_pick_then_the_system_then_falls_back() {
        assert_eq!(resolve_country("RS", Some("de_DE.UTF-8")), "RS");
        assert_eq!(resolve_country("auto", Some("de_DE.UTF-8")), "DE");
        assert_eq!(resolve_country("auto", Some("en-GB")), "GB");
        assert_eq!(resolve_country("auto", Some("sr_RS@latin")), "RS");
        assert_eq!(resolve_country("auto", Some("C")), "US");
        assert_eq!(resolve_country("auto", None), "US");
        assert_eq!(resolve_country("zz", Some("xx_QQ")), "US");
    }

    #[test]
    fn verdict_boundaries() {
        let en = Lang::English;
        assert_eq!(verdict(en, 2000, 2000, 5000), "Lowest ever");
        assert_eq!(verdict(en, 2500, 2000, 5000), "Good price");
        assert_eq!(verdict(en, 3500, 2000, 5000), "Fair price");
        assert_eq!(verdict(en, 4700, 2000, 5000), "Small discount");
        assert_eq!(verdict(en, 5000, 2000, 5000), "Full price");
    }

    #[test]
    fn strength_scale() {
        assert_eq!(deal_strength(2000, 2000, 5000), 100);
        assert_eq!(deal_strength(5000, 2000, 5000), 0);
        assert!(deal_strength(3500, 2000, 5000) < 50);
        assert_eq!(deal_strength(100, 200, 200), 100);
    }

    #[test]
    fn discount_text() {
        assert_eq!(discount(3600, 5000), "\u{2212}28%");
        assert_eq!(discount(5000, 5000), "");
        assert_eq!(discount(4999, 5000), "");
    }

    #[test]
    fn money_styles() {
        assert_eq!(money(Lang::English, 2654, "EUR"), "\u{20ac}26.54");
        assert_eq!(money(Lang::English, 1999, "USD"), "$19.99");
        assert_eq!(money(Lang::German, 2654, "EUR"), "26,54\u{a0}\u{20ac}");
        assert_eq!(money(Lang::English, 19900, "RSD"), "199.00\u{a0}RSD");
        assert_eq!(money(Lang::English, 2999, "PLN"), "29.99\u{a0}z\u{142}");
        assert_eq!(money(Lang::English, 398000, "JPY"), "\u{a5}3,980");
        assert_eq!(money(Lang::English, 2654, "CHF"), "CHF\u{a0}26.54");
        assert_eq!(money(Lang::English, 1999, "CAD"), "CA$19.99");
        assert_eq!(money(Lang::German, 1999, "SEK"), "19,99\u{a0}kr");
        assert_eq!(money(Lang::English, 1999, "BRL"), "R$19.99");
    }

    #[test]
    fn story_for_three_sales() {
        let steps: Vec<(String, i64)> = [("2026-01-02", 2249), ("2026-01-16", 2999), ("2026-04-03", 2249), ("2026-04-10", 2999), ("2026-06-01", 1999)].iter().map(|(a, b)| (a.to_string(), *b)).collect();
        let text = sale_story(Lang::English, &steps, 2999, Some(d("2026-06-01")), d("2026-11-27"));
        assert_eq!(text, "3 sales this year, about every 3 months \u{b7} lowest on 1 Jun");
    }

    #[test]
    fn story_counts_sales_with_the_plural_form() {
        let steps: Vec<(String, i64)> = [("2026-01-02", 2249), ("2026-01-16", 2999), ("2026-04-03", 2249)].iter().map(|(a, b)| (a.to_string(), *b)).collect();
        let story = |lang| sale_story(lang, &steps, 2999, None, d("2026-11-27"));
        assert!(story(Lang::German).starts_with("2 Sales dieses Jahr, "), "{}", story(Lang::German));
        assert!(story(Lang::Czech).starts_with("2 slevy letos, "), "{}", story(Lang::Czech));
        assert!(story(Lang::Serbian).starts_with("2 rasprodaje ove godine, "), "{}", story(Lang::Serbian));
        assert!(story(Lang::Swedish).starts_with("2 reor i år, "), "{}", story(Lang::Swedish));
    }

    #[test]
    fn the_months_between_sales_take_the_plural_form() {
        let story = |lang, gap_months: i64| {
            let second = d("2026-01-02") + chrono::Duration::days(gap_months * 30);
            let steps: Vec<(String, i64)> = vec![("2026-01-02".into(), 2249), ("2026-01-16".into(), 2999), (second.to_string(), 2249)];
            sale_story(lang, &steps, 2999, None, d("2026-11-27"))
        };
        assert!(story(Lang::German, 3).ends_with("etwa alle 3 Monate"), "{}", story(Lang::German, 3));
        assert!(story(Lang::Czech, 3).ends_with("zhruba ka\u{17e}d\u{e9} 3 m\u{11b}s\u{ed}ce"), "{}", story(Lang::Czech, 3));
        assert!(story(Lang::Czech, 5).ends_with("zhruba ka\u{17e}d\u{fd}ch 5 m\u{11b}s\u{ed}c\u{16f}"), "{}", story(Lang::Czech, 5));
        assert!(story(Lang::Serbian, 2).ends_with("otprilike svaka 2 meseca"), "{}", story(Lang::Serbian, 2));
        assert!(!story(Lang::Swedish, 2).contains("2:e"), "{}", story(Lang::Swedish, 2));
    }

    #[test]
    fn story_first_sale() {
        let steps = vec![("2026-11-20".to_string(), 2654)];
        assert_eq!(sale_story(Lang::English, &steps, 2949, Some(d("2026-11-27")), d("2026-11-27")), "Its first sale since it came out");
        assert_eq!(sale_story(Lang::English, &steps, 2949, Some(d("2026-09-02")), d("2026-11-27")), "First sale since it came out \u{b7} lowest on 2 Sep");
        assert_eq!(sale_story(Lang::English, &steps, 2949, None, d("2026-11-27")), "Its first sale since it came out");
    }

    #[test]
    fn the_lowest_day_reads_as_a_date_not_a_store() {
        let steps = vec![("2026-11-20".to_string(), 2654)];
        let story = |lang| sale_story(lang, &steps, 2949, Some(d("2026-05-01")), d("2026-11-27"));
        for (lang, tail) in [(Lang::German, "Tiefstpreis am 1. Mai"), (Lang::French, "prix le plus bas le 1er mai"), (Lang::Estonian, "madalaim hind 1. mail"), (Lang::Finnish, "halvimmillaan 1. touko"), (Lang::Hungarian, "legolcsóbb: máj. 1.")] {
            assert!(story(lang).ends_with(tail), "{lang:?}: {}", story(lang));
        }
    }

    #[test]
    fn game_at_its_lowest() {
        let summary = PriceSummary { prices: vec![offer("Steam", 2654, 2949), offer("GOG", 2949, 2949)], history_low: Some(HistoryLow { amount_cents: 2654, currency: "EUR".into() }) };
        let view = game_view(Lang::English, &GameInput { appid: "1", summary: &summary, checked_at: None, series: None }, d("2026-11-27"));
        assert!(view.at_lowest);
        assert_eq!(view.cheapest.as_deref(), Some("\u{20ac}26.54"));
        assert_eq!(view.lowest.as_deref(), Some("Lowest ever"));
        assert_eq!(view.verdict.as_deref(), Some("Lowest ever"));
        assert_eq!(view.above.as_deref(), Some("Nothing has been cheaper."));
        assert_eq!(view.cut, "\u{2212}10%");
        assert_eq!(view.offers.len(), 2);
        assert_eq!(view.offers[0].shop, "Steam");
        assert!(view.show_verdict);
    }

    #[test]
    fn game_above_its_lowest_names_the_day() {
        let summary = PriceSummary { prices: vec![offer("Fanatical", 3599, 4999)], history_low: Some(HistoryLow { amount_cents: 2999, currency: "EUR".into() }) };
        let series = HistorySeries { currency: "EUR".into(), lowest_ever: Some(CheapestPoint { day: "2026-09-02".into(), amount_cents: 2999, shop: "Steam".into() }), ..Default::default() };
        let view = game_view(Lang::English, &GameInput { appid: "1", summary: &summary, checked_at: None, series: Some(&series) }, d("2026-11-27"));
        assert!(!view.at_lowest);
        assert_eq!(view.lowest.as_deref(), Some("Lowest ever \u{20ac}29.99, on 2 Sep"));
        assert_eq!(view.above.as_deref(), Some("\u{20ac}6.00 above its lowest ever"));
    }

    #[test]
    fn nothing_matched_is_quiet() {
        let view = game_view(Lang::English, &GameInput { appid: "1", summary: &PriceSummary::default(), checked_at: None, series: None }, d("2026-11-27"));
        assert_eq!(view.none.as_deref(), Some("No price found"));
        assert!(view.cheapest.is_none() && view.offers.is_empty());
    }

    #[test]
    fn offers_without_a_link_are_left_out() {
        let mut p = offer("Steam", 1000, 2000);
        p.url = None;
        let summary = PriceSummary { prices: vec![p], history_low: None };
        let view = game_view(Lang::English, &GameInput { appid: "1", summary: &summary, checked_at: None, series: None }, d("2026-11-27"));
        assert!(view.offers.is_empty());
    }

    #[test]
    fn panel_says_when_it_was_checked() {
        let summary = PriceSummary { prices: vec![offer("Steam", 1000, 2000)], history_low: None };
        let games = [GameInput { appid: "7", summary: &summary, checked_at: Some("2026-11-27T09:00:00Z"), series: None }];
        let view = panel_view(Lang::English, PanelState::Ready, "DE", d("2026-11-27"), "2026-11-27T12:00:00Z", &games);
        assert_eq!(view.checked, "Refreshed 3 h ago");
        assert!(view.games.contains_key("7"));
        let empty = panel_view(Lang::English, PanelState::Off, "DE", d("2026-11-27"), "2026-11-27T12:00:00Z", &[]);
        assert_eq!(empty.checked, "");
    }

    #[test]
    fn history_closes_on_today() {
        let summary = PriceSummary { prices: vec![offer("Steam", 2654, 2949)], history_low: Some(HistoryLow { amount_cents: 2654, currency: "EUR".into() }) };
        let series = HistorySeries { currency: "EUR".into(), cheapest: vec![CheapestPoint { day: "2026-09-25".into(), amount_cents: 2949, shop: "Steam".into() }, CheapestPoint { day: "2026-11-20".into(), amount_cents: 2654, shop: "Steam".into() }], ..Default::default() };
        let v = history_view(Lang::English, "1", &summary, &series, d("2026-11-27")).unwrap();
        assert_eq!(v.points.len(), 2);
        assert_eq!(v.now, 26.54);
        assert_eq!(v.lowest, 26.54);
        assert_eq!(v.regular, 29.49);
        assert_eq!(v.strength, 100);
        assert_eq!(v.lowest_label, "Lowest \u{20ac}26.54");
        assert_eq!(v.lowest_price, "\u{20ac}26.54");
        assert_eq!(v.story, "Its first sale since it came out");
    }

    #[test]
    fn only_the_chosen_stores_keep_their_prices_and_an_empty_choice_keeps_all() {
        let mk = |shop: &str| StorePrice { shop: shop.into(), amount_cents: 100, currency: "EUR".into(), regular_cents: None, cut: None, url: None, matched_title: None };
        let mut all = vec![mk("GOG"), mk("Steam")];
        only_chosen(&mut all, &[]);
        assert_eq!(all.len(), 2);
        only_chosen(&mut all, &["GOG".to_string()]);
        assert_eq!(all.iter().map(|p| p.shop.as_str()).collect::<Vec<_>>(), ["GOG"]);
    }

    #[test]
    fn every_country_has_its_currency_in_the_same_order() {
        let s = setup(false, "RS", vec![], vec![]);
        assert_eq!(s.currencies.len(), s.countries.len());
        let of = |c: &str| s.currencies[s.countries.iter().position(|x| x == c).unwrap()].as_str();
        assert_eq!((of("DE"), of("HR"), of("RS"), of("GB"), of("US"), of("JP")), ("EUR", "EUR", "RSD", "GBP", "USD", "JPY"));
    }
}
