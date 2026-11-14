/// One achievement: unlocked or not, and the share of all players who have it.
#[derive(Debug, Clone, Default)]
pub struct Achievement {
    pub id: String,
    pub name: Option<String>,
    pub unlocked: bool,
    pub global_percent: Option<f64>,
    pub unlocked_on: Option<chrono::NaiveDate>,
}

/// One achievement as Moth stores it: Steam's id, whether the player has it, and the global unlock
/// percentage when it has been fetched (`None` for old count-only entries and unknown percentages).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StoredAchievement {
    pub id: String,
    pub unlocked: bool,
    pub percent: Option<f64>,
    pub name: Option<String>,
    pub unlocked_on: Option<chrono::NaiveDate>,
}

/// Stored entries as the plain list the summary maths and the card read. Percentages outside
/// 0-100 (a bad reply) count as unknown rather than skewing the bands.
pub fn from_stored(stored: &[StoredAchievement]) -> Vec<Achievement> {
    stored
        .iter()
        .map(|s| Achievement { id: s.id.clone(), unlocked: s.unlocked, global_percent: s.percent.filter(|p| (0.0..=100.0).contains(p)), name: s.name.clone(), unlocked_on: s.unlocked_on })
        .collect()
}

/// The stored list of one `achievements.json` entry; empty for count-only entries.
pub fn parse_list(entry: &serde_json::Value) -> Vec<StoredAchievement> {
    let Some(items) = entry.get("list").and_then(serde_json::Value::as_array) else { return vec![] };
    items
        .iter()
        .filter_map(|i| {
            Some(StoredAchievement {
                id: i.get("id")?.as_str()?.to_string(),
                unlocked: i.get("unlocked")?.as_bool()?,
                percent: i.get("percent").and_then(serde_json::Value::as_f64),
                name: i.get("name").and_then(serde_json::Value::as_str).filter(|n| !n.is_empty()).map(str::to_string),
                unlocked_on: i.get("unlocked_on").and_then(serde_json::Value::as_str).and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()),
            })
        })
        .collect()
}

/// The lowest global percentage among unlocked achievements in `lists`, across games.
pub fn rarest_unlocked(lists: &[&[Achievement]]) -> Option<f64> {
    lists.iter().filter_map(|l| summarize(l).rarest_unlocked_percent).min_by(f64::total_cmp)
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Band {
    pub key: &'static str,
    pub label: &'static str,
    pub unlocked: usize,
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct AchievementSummary {
    pub unlocked: usize,
    pub total: usize,
    pub percent: u32,
    pub bands: Vec<Band>,
    /// Lowest global percentage among unlocked achievements.
    pub rarest_unlocked_percent: Option<f64>,
    /// Locked achievements more than 20% of players have.
    pub next_easiest: usize,
}

const BANDS: [(&str, &str); 4] = [("common", "Common"), ("uncommon", "Uncommon"), ("rare", "Rare"), ("ultra_rare", "Ultra rare")];

/// Index into `BANDS`: over 50%, 20–50%, 5–20%, under 5%.
fn band_of(percent: f64) -> usize {
    if percent > 50.0 {
        0
    } else if percent >= 20.0 {
        1
    } else if percent >= 5.0 {
        2
    } else {
        3
    }
}

/// Whole percent unlocked. Rounded down so 199 of 200 never reads 100%; only a full set does.
pub fn percent_of(unlocked: usize, total: usize) -> u32 {
    match (unlocked, total) {
        (_, 0) => 0,
        (u, t) if u >= t => 100,
        (u, t) => (u * 100 / t) as u32,
    }
}

/// v20 §10.10. Achievements without a global percentage count toward the
/// totals but no band.
pub fn summarize(list: &[Achievement]) -> AchievementSummary {
    let unlocked = list.iter().filter(|a| a.unlocked).count();
    let mut bands: Vec<Band> = BANDS.iter().map(|&(key, label)| Band { key, label, unlocked: 0, total: 0 }).collect();
    for a in list {
        if let Some(p) = a.global_percent {
            let band = &mut bands[band_of(p)];
            band.total += 1;
            band.unlocked += a.unlocked as usize;
        }
    }
    AchievementSummary {
        unlocked,
        total: list.len(),
        percent: percent_of(unlocked, list.len()),
        bands,
        rarest_unlocked_percent: list.iter().filter(|a| a.unlocked).filter_map(|a| a.global_percent).min_by(f64::total_cmp),
        next_easiest: list.iter().filter(|a| !a.unlocked && a.global_percent.is_some_and(|p| p > 20.0)).count(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(unlocked: bool, pct: f64) -> Achievement {
        Achievement { unlocked, global_percent: Some(pct), ..Default::default() }
    }

    #[test]
    fn bands_rarest_and_next_easiest() {
        let list = [a(true, 80.0), a(false, 60.0), a(true, 30.0), a(false, 25.0), a(true, 10.0), a(true, 3.2), a(false, 1.0), Achievement::default()];
        let s = summarize(&list);
        assert_eq!((s.unlocked, s.total, s.percent), (4, 8, 50));
        let counts: Vec<(usize, usize)> = s.bands.iter().map(|b| (b.unlocked, b.total)).collect();
        assert_eq!(counts, vec![(1, 2), (1, 2), (1, 1), (1, 2)]);
        assert_eq!(s.rarest_unlocked_percent, Some(3.2));
        assert_eq!(s.next_easiest, 2);
    }

    #[test]
    fn stored_entries_map_to_the_list_and_bad_percentages_are_unknown() {
        let stored = [
            StoredAchievement { id: "A".into(), unlocked: true, percent: Some(2.5), ..Default::default() },
            StoredAchievement { id: "B".into(), unlocked: false, percent: Some(140.0), ..Default::default() },
            StoredAchievement { id: "C".into(), unlocked: false, percent: None, ..Default::default() },
        ];
        let list = from_stored(&stored);
        assert_eq!(list.iter().map(|a| (a.unlocked, a.global_percent)).collect::<Vec<_>>(), vec![(true, Some(2.5)), (false, None), (false, None)]);
        assert_eq!(rarest_unlocked(&[&list, &[a(true, 9.0)]]), Some(2.5));
        assert_eq!(rarest_unlocked(&[]), None);
    }

    #[test]
    fn only_a_complete_set_reads_one_hundred_percent() {
        assert_eq!((percent_of(199, 200), percent_of(200, 200), percent_of(1, 3), percent_of(0, 0), percent_of(1, 1000)), (99, 100, 33, 0, 0));
    }

    #[test]
    fn band_edges_follow_the_spec() {
        let s = summarize(&[a(false, 50.0), a(false, 20.0), a(false, 5.0)]);
        let totals: Vec<usize> = s.bands.iter().map(|b| b.total).collect();
        assert_eq!(totals, vec![0, 2, 1, 0]);
    }
}
