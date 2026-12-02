/// How lit a game is, 0..1 (v20 `pull`).
#[derive(Debug, Clone, Default)]
pub struct PullInput {
    pub live: bool,
    pub days_since_played: Option<i64>,
    pub hours_last_14_days: f64,
    pub queue_index: Option<usize>,
    pub status: PullStatus,
    /// For wishlist games: days until release (negative once out); `None`
    /// when the date isn't known.
    pub wishlist_release_in: Option<Option<i64>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum PullStatus {
    #[default]
    Other,
    Finished,
    SetAside,
    Dropped,
}

pub fn pull(p: &PullInput) -> f64 {
    if let Some(release_in) = p.wishlist_release_in {
        return wishlist_pull(release_in);
    }
    if p.live {
        return 1.0;
    }
    let recent = p.days_since_played.map_or(0.0, |d| f64::max(0.0, 1.0 - d as f64 / 30.0));
    let fortnight = f64::min(1.0, p.hours_last_14_days / 8.0);
    let queued = p.queue_index.map_or(0.0, |i| f64::max(0.0, 1.0 - i as f64 / 8.0));
    let raw = 0.45 * recent + 0.35 * fortnight + 0.2 * queued;
    let scale = match p.status {
        PullStatus::Finished => 0.5,
        PullStatus::SetAside => 0.6,
        PullStatus::Dropped => 0.0,
        PullStatus::Other => 1.0,
    };
    (raw * scale).clamp(0.0, 1.0)
}

/// Released in the last two weeks: bright. Out longer: steady. Upcoming:
/// brightens as release nears.
fn wishlist_pull(release_in: Option<i64>) -> f64 {
    match release_in {
        Some(d) if d <= -14 => 0.6,
        Some(d) if d <= 0 => 0.9,
        Some(d) => f64::max(0.08, 1.0 - d as f64 / 100.0) * 0.8,
        None => 0.08 * 0.8,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum RingTier {
    Strong,
    Soft,
    None,
}

/// The numbers behind v20's lit-by-play cover look (§6.11); the frontend
/// turns them into CSS.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Glow {
    pub brightness: f64,
    pub saturate: f64,
    pub ring: RingTier,
    /// Opacity of the violet pool under the cover; 0 below p = .35.
    pub pool: f64,
    /// The clamped pull the rest was derived from.
    pub pull: f64,
    /// Orbiting dots from `glowOf`: 0 below p = .45, then one more at .45,
    /// .6 and .8. The markup computes them but hard-codes `hasMoths: false`,
    /// so no screen draws them.
    pub moths: Vec<OrbitMoth>,
}

/// One orbiting dot's animation parameters (`glowOf`'s `moths[i]`).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct OrbitMoth {
    pub duration_s: f64,
    pub delay_s: f64,
    pub reverse: bool,
    pub size_px: f64,
    pub colour: String,
    pub flutter_s: f64,
}

const MOTH_COLOURS: [&str; 3] = ["#ffd08c", "#c3aeff", "#ffb347"];

/// `toFixed(places)` as the markup does.
fn round(v: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (v * k).round() / k
}

fn moth_count(p: f64) -> usize {
    if p >= 0.8 { 3 } else if p >= 0.6 { 2 } else if p >= 0.45 { 1 } else { 0 }
}

pub fn glow(p: f64) -> Glow {
    let p = p.clamp(0.0, 1.0);
    Glow {
        pull: p,
        moths: (0..moth_count(p))
            .map(|i| OrbitMoth {
                duration_s: round(2.6 + i as f64 * 0.8, 1),
                delay_s: round(-(i as f64) * 1.1, 1),
                reverse: i % 2 == 1,
                size_px: round(3.6 - i as f64 * 0.5, 1),
                colour: MOTH_COLOURS[i].to_string(),
                flutter_s: round(0.6 + i as f64 * 0.2, 2),
            })
            .collect(),
        brightness: 0.62 + 0.46 * p,
        saturate: 0.5 + 0.6 * p,
        ring: if p >= 0.6 { RingTier::Strong } else if p >= 0.3 { RingTier::Soft } else { RingTier::None },
        pool: if p >= 0.35 { p } else { 0.0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_is_fully_lit_and_dropped_is_dark() {
        assert_eq!(pull(&PullInput { live: true, ..Default::default() }), 1.0);
        let busy = PullInput { days_since_played: Some(0), hours_last_14_days: 10.0, queue_index: Some(0), ..Default::default() };
        assert!((pull(&busy) - 1.0).abs() < 1e-9);
        assert_eq!(pull(&PullInput { status: PullStatus::Dropped, ..busy.clone() }), 0.0);
        assert!((pull(&PullInput { status: PullStatus::Finished, ..busy }) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn untouched_games_stay_dark_but_never_below_the_floor() {
        assert_eq!(pull(&PullInput::default()), 0.0);
        let g = glow(0.0);
        assert_eq!((g.brightness, g.ring, g.pool), (0.62, RingTier::None, 0.0));
    }

    #[test]
    fn wishlist_games_brighten_toward_release() {
        let w = |d| PullInput { wishlist_release_in: Some(d), ..Default::default() };
        assert_eq!(pull(&w(Some(-3))), 0.9);
        assert_eq!(pull(&w(Some(-30))), 0.6);
        assert!((pull(&w(Some(50))) - 0.4).abs() < 1e-9);
    }

    #[test]
    fn glow_tiers() {
        assert_eq!(glow(0.7).ring, RingTier::Strong);
        assert_eq!(glow(0.4).ring, RingTier::Soft);
        assert_eq!(glow(0.4).pool, 0.4);
        assert_eq!(glow(0.32).pool, 0.0);
    }

    #[test]
    fn glow_keeps_the_pull_and_picks_moth_tiers_like_glow_of() {
        let n = |p| glow(p).moths.len();
        assert_eq!((n(0.44), n(0.45), n(0.59), n(0.6), n(0.79), n(0.8), n(1.0)), (0, 1, 1, 2, 2, 3, 3));
        assert_eq!(glow(1.7).pull, 1.0);
        let g = glow(0.9);
        assert_eq!(g.pull, 0.9);
        let m = &g.moths[1];
        assert_eq!((m.duration_s, m.delay_s, m.reverse, m.size_px, m.colour.as_str(), m.flutter_s), (3.4, -1.1, true, 3.1, "#c3aeff", 0.8));
        assert!(!g.moths[0].reverse && g.moths[2].colour == "#ffb347");
    }
}
