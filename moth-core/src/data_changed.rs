//! The `data-changed` event: which parts of what the screens show a background pass just changed, so
//! the shell can refetch what is on screen. The caller counts what it wrote; this decides the areas.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum DataArea {
    Sessions,
    Library,
    Settings,
    /// Theme packs or the licences that open them changed: the page registers the packs again.
    Themes,
}

/// One background action the shell announces in a toast (with Undo when reversible).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DataNotice {
    pub text: String,
    pub undo: Option<String>,
}

/// The `data-changed` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct DataChanged {
    pub areas: Vec<DataArea>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(any(test, feature = "ts"), ts(optional))]
    pub notices: Option<Vec<DataNotice>>,
}

/// The areas a sync pass touched: events taken in change sessions, applied sets change the Library's
/// lists and links and the Settings toggles. Nothing taken in and nothing applied: no areas.
pub fn after_pass(imported: usize, applied: usize) -> Vec<DataArea> {
    let mut areas = Vec::new();
    if imported > 0 {
        areas.push(DataArea::Sessions);
    }
    if applied > 0 {
        areas.extend([DataArea::Library, DataArea::Settings]);
    }
    areas
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_that_changed_nothing_names_no_area() {
        assert!(after_pass(0, 0).is_empty());
    }

    #[test]
    fn imported_events_are_sessions_and_applied_sets_are_lists_and_settings() {
        assert_eq!(after_pass(3, 0), [DataArea::Sessions]);
        assert_eq!(after_pass(0, 2), [DataArea::Library, DataArea::Settings]);
        assert_eq!(after_pass(1, 1), [DataArea::Sessions, DataArea::Library, DataArea::Settings]);
    }
}
