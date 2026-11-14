use serde::Serialize;
use chrono::Datelike;

use super::week::{radar_entries, radar_item};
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
    for e in radar_entries(inp) {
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
            .map(|g| RadarItem {
                appid: g.appid.clone(),
                name: g.name.clone(),
                glow: pull_of(g, false, None),
                date: String::new(),
                day_of_month: 0,
                month: tr(inp.lang, "TBA"),
                out: false,
                days_until: 0,
                when: tr(inp.lang, "Date not announced"),
                line: g.hltb_main.filter(|m| *m > 0.0).map(|m| format!("~{}", crate::format::fh(m))).unwrap_or_default(),
                in_up_next: inp.queue.contains(&g.appid),
                alert: g.has_alert,
                dlc_of: None,
            })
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
        title: tr(inp.lang, "Coming up"),
        note: tr(inp.lang, "Wishlisted games and DLC for games you own, by month."),
        filters,
        months,
        empty: tr(inp.lang, "Nothing wishlisted or announced yet."),
    }
}
