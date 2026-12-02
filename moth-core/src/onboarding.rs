//! The pieces first run still shares: the weekly-hours limits, the hours stepper and week
//! choice, and the thousands and plural helpers. The old four-step onboarding view is gone.

use serde::Serialize;

pub const GOAL_MIN: u32 = 2;
pub const GOAL_MAX: u32 = 80;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct GoalStepper {
    /// "14h a week"
    pub label: String,
    /// "14h": the big number.
    pub value: String,
    /// "a week": the small word beside it.
    pub unit: String,
    pub hours: u32,
    pub can_down: bool,
    pub can_up: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct WeekChoice {
    pub value: String,
    pub label: String,
    pub on: bool,
}

pub(crate) fn goal(hours: f64) -> GoalStepper {
    let h = (hours.round().max(0.0) as u32).clamp(GOAL_MIN, GOAL_MAX);
    GoalStepper { label: format!("{h}h a week"), value: format!("{h}h"), unit: "a week".into(), hours: h, can_down: h > GOAL_MIN, can_up: h < GOAL_MAX }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_goal_stays_within_its_stepper_range() {
        assert!(!goal(99.0).can_up);
        assert_eq!(goal(0.5).hours, GOAL_MIN);
        assert_eq!(goal(14.0).label, "14h a week");
    }
}
