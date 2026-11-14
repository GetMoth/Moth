/// A game must use at least this much CPU (percent of one core) to be called the busiest.
pub const BUSY_FLOOR_PCT: f32 = 3.0;
/// ...and at least this many times the runner-up's CPU.
pub const BUSY_LEAD_RATIO: f32 = 2.0;

/// The one game clearly doing the most work, from per-game CPU scores; `None` when it is undecidable.
pub fn busiest_game(scores: &[(String, f32)]) -> Option<String> {
    let mut ranked: Vec<&(String, f32)> = scores.iter().filter(|(_, s)| s.is_finite()).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let (top_id, top) = ranked.first().map(|(id, s)| (id, *s))?;
    let runner_up = ranked.get(1).map_or(0.0, |(_, s)| *s);
    (top >= BUSY_FLOOR_PCT && top >= runner_up * BUSY_LEAD_RATIO).then(|| top_id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[(&str, f32)]) -> Vec<(String, f32)> {
        v.iter().map(|(a, c)| (a.to_string(), *c)).collect()
    }

    #[test]
    fn a_clear_winner_is_busiest() {
        assert_eq!(busiest_game(&s(&[("witcher", 1.0), ("zzz", 60.0)])).as_deref(), Some("zzz"));
    }

    #[test]
    fn a_lone_game_just_above_the_floor_qualifies() {
        assert_eq!(busiest_game(&s(&[("a", BUSY_FLOOR_PCT)])).as_deref(), Some("a"));
        assert_eq!(busiest_game(&s(&[("a", 3.5), ("b", 0.0)])).as_deref(), Some("a"));
    }

    #[test]
    fn below_the_floor_is_undecidable() {
        assert_eq!(busiest_game(&s(&[("a", 2.9), ("b", 0.0)])), None);
        assert_eq!(busiest_game(&s(&[("a", 0.5)])), None);
    }

    #[test]
    fn a_near_tie_is_undecidable() {
        assert_eq!(busiest_game(&s(&[("a", 40.0), ("b", 35.0)])), None);
        assert_eq!(busiest_game(&s(&[("a", 40.0), ("b", 40.0)])), None);
    }

    #[test]
    fn exactly_twice_the_runner_up_wins() {
        assert_eq!(busiest_game(&s(&[("a", 20.0), ("b", 10.0)])).as_deref(), Some("a"));
        assert_eq!(busiest_game(&s(&[("a", 19.9), ("b", 10.0)])), None);
    }

    #[test]
    fn the_answer_does_not_depend_on_input_order() {
        let one = busiest_game(&s(&[("b", 50.0), ("a", 5.0), ("c", 1.0)]));
        let two = busiest_game(&s(&[("c", 1.0), ("a", 5.0), ("b", 50.0)]));
        assert_eq!((one.as_deref(), two), (Some("b"), one.clone()));
    }

    #[test]
    fn nothing_and_nan_are_undecidable() {
        assert_eq!(busiest_game(&[]), None);
        assert_eq!(busiest_game(&s(&[("a", f32::NAN)])), None);
    }
}
