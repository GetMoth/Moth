use serde::Serialize;
use chrono::Datelike;

use super::week::{radar_entries, radar_item, undated_item};
use super::*;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ComingFilter {
    /// `all`, `wishlist` or `dlc`.
    pub key: String,
    /// "Wishlist 4"
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ComingMonth {
    /// "October 2026", "Later in 2026", "No date yet".
    pub label: String,
    pub items: Vec<RadarItem>,
}

/// Everything wishlisted or announced as DLC for an owned game, by month: "See all upcoming".
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ComingUpView {
    pub title: String,
    pub note: String,
    pub filters: Vec<ComingFilter>,
    pub months: Vec<ComingMonth>,
    pub empty: String,
}

fn group_label(lang: Lang, today: NaiveDate, date: NaiveDate) -> String {
    let months_ahead = (date.year() - today.year()) * 12 + date.month() as i32 - today.month() as i32;
    if months_ahead <= 1 {
        format!("{} {}", tr(lang, &date.format("%B").to_string()), date.year())
    } else {
        tr_with(lang, "Later in {}", &[&date.year().to_string()])
    }
}

pub fn coming_up_view(inp: &TonightInput) -> ComingUpView {
    let mut months: Vec<ComingMonth> = Vec::new();
    let mut entries = radar_entries(inp);
    entries.sort_by(|a, b| a.days.cmp(&b.days).then_with(|| a.dlc_of.is_some().cmp(&b.dlc_of.is_some())).then_with(|| a.name.cmp(b.name)));
    for e in entries {
        let item = radar_item(inp, &e);
        let label = group_label(inp.lang, inp.today, date_at(inp.today, e.days as f64));
        match months.last_mut().filter(|m| m.label == label) {
            Some(m) => m.items.push(item),
            None => months.push(ComingMonth { label, items: vec![item] }),
        }
    }
    let mut undated: Vec<&ViewGame> = inp.games.iter().filter(|g| g.wishlist && g.release_in_days.is_none()).collect();
    undated.sort_by(|a, b| a.name.cmp(&b.name));
    if !undated.is_empty() {
        let items = undated
            .into_iter()
            .map(|g| undated_item(inp, g))
            .collect();
        months.push(ComingMonth { label: tr(inp.lang, "No date yet"), items });
    }
    let all: Vec<&RadarItem> = months.iter().flat_map(|m| &m.items).collect();
    let dlc = all.iter().filter(|i| i.dlc_of.is_some()).count();
    let filters = vec![
        ComingFilter { key: "all".into(), label: tr_with(inp.lang, "All {}", &[&all.len().to_string()]) },
        ComingFilter { key: "wishlist".into(), label: tr_with(inp.lang, "Wishlist {}", &[&(all.len() - dlc).to_string()]) },
        ComingFilter { key: "dlc".into(), label: tr_with(inp.lang, "DLC {}", &[&dlc.to_string()]) },
    ];
    ComingUpView {
        title: tr(inp.lang, "Wishlist"),
        note: tr(inp.lang, "Wishlisted games and DLC for games you own, by release date. Once out, prices in every store."),
        filters,
        months,
        empty: tr(inp.lang, "Nothing on your wishlist yet."),
    }
}
