

use crate::achievements::{summarize, Achievement};
use crate::i18n::{self, tr, tr_plural, tr_with, Lang};


use super::*;

pub(super) fn band_ranges(lang: Lang) -> [String; 4] {
    [tr(lang, "over 50%"), "20–50%".to_string(), "5–20%".to_string(), tr(lang, "under 5%")]
}

pub(super) fn bands(lang: Lang, list: &[Achievement]) -> Vec<RarityBand> {
    let s = summarize(list);
    if s.bands.iter().all(|b| b.total == 0) {
        return vec![];
    }
    s.bands
        .iter()
        .zip(band_ranges(lang))
        .map(|(b, range)| RarityBand {
            key: b.key.to_string(),
            label: tr(lang, b.label),
            range,
            count_label: format!("{}/{}", b.unlocked, b.total),
            fill: if b.total == 0 { 0.0 } else { b.unlocked as f64 / b.total as f64 },
        })
        .collect()
}

pub(super) fn rarest_line(lang: Lang, a: &CardAchievements) -> Option<String> {
    if a.total > 0 && a.unlocked == a.total {
        return Some(tr(lang, "All unlocked"));
    }
    if a.unlocked == 0 {
        return Some(tr(lang, "No achievements unlocked yet"));
    }
    summarize(&a.list).rarest_unlocked_percent.map(|p| tr_with(lang, "{}% of players have it", &[&i18n::decimal(lang, p, 1)]))
}

pub(super) fn next_easiest_line(lang: Lang, a: &CardAchievements) -> Option<String> {
    let n = summarize(&a.list).next_easiest;
    (n > 0).then(|| tr_with(lang, "{} that more than 20% of players have", &[&tr_plural(lang, n as i64, "{} achievement", "{} achievements")]))
}

pub(super) fn achievements_tab(inp: &CardInput) -> Option<AchievementsTab> {
    let a = inp.achievements.as_ref().filter(|a| inp.achievements_on && a.total > 0)?;
    let percent = crate::achievements::percent_of(a.unlocked, a.total);
    let lang = inp.lang;
    let last = match (a.unlocked, a.last_unlocked) {
        (0, _) => Some(tr(lang, "No achievements unlocked yet")),
        (_, Some(d)) => Some(match (inp.today - d).num_days() {
            n if n <= 0 => tr(lang, "Unlocked today"),
            1 => tr(lang, "Unlocked yesterday"),
            n => tr_plural(lang, n, "Unlocked {} day ago", "Unlocked {} days ago"),
        }),
        _ => None,
    };
    Some(AchievementsTab {
        line: tr_with(lang, "{} of {}", &[&a.unlocked.to_string(), &a.total.to_string()]),
        percent_label: format!("{percent}%"),
        percent,
        bands: bands(lang, &a.list),
        rarest: rarest_line(lang, a),
        next_easiest: next_easiest_line(lang, a),
        last,
        source: tr_with(lang, "Source: {}", &[&a.source]),
    })
}
