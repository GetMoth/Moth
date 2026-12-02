use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub hours_per_week: f64,
    /// Up next, in order (stored with explicit positions in `prefs_queue`).
    pub selected: Vec<String>,
    pub goal: String,
    #[serde(rename = "order")]
    pub sort_order: String,
    pub completed: HashMap<String, String>,
    /// Finished games whose finish predates Moth; kept out of the Year numbers.
    pub finished_before_moth: Vec<String>,
    pub endless: Vec<String>,
    pub manual_times: HashMap<String, f64>,
    pub dismissed_gaps: Vec<String>,
    pub milestones_seen_at: Option<String>,
    /// appid -> shelf names. Stored as `shelves` + `shelf_games`.
    pub tags: HashMap<String, Vec<String>>,
    pub wishlist: Vec<String>,
    pub hidden: Vec<String>,
    pub plan_slots: i64,
    pub tracking_since: Option<String>,
    pub onboarding_done: bool,
    pub week_start: String,
    pub set_aside: HashMap<String, String>,
    pub worth_noting: HashMap<String, String>,
    pub wishlist_alerts: Vec<String>,
    /// appid -> date it was dropped.
    pub dropped: HashMap<String, String>,
    /// appid -> plan lane (0-based) the user pinned it to.
    pub plan_pins: HashMap<String, i64>,
    /// appid -> finish-by date.
    pub plan_due: HashMap<String, String>,
    /// appid -> wishlist appid whose release date the finish-by date follows.
    pub plan_due_release: HashMap<String, String>,
    /// appid -> JSON body of the goal (mode, length, start day); the date itself stays in `plan_due`. Stored as `game_goals`.
    pub game_goals: HashMap<String, String>,
    /// appid -> `goal::Length` key of the HowLongToBeat length the game's estimate counts; absent means the main story.
    /// Stored as `prefs_length_choice`.
    pub length_choice: HashMap<String, String>,
    /// Saved Library views: id -> JSON body (name, sort, mode, filters, position). Stored as `saved_views`.
    pub saved_views: HashMap<String, String>,
    /// planned night (ISO date) -> game the reminder is for.
    pub plan_reminders: HashMap<String, String>,
    /// appid -> one of `OWNERSHIP_KINDS`.
    pub ownership: HashMap<String, String>,
    /// appid -> hours the user added to (or took off) what Moth tracked.
    pub hour_fixes: HashMap<String, f64>,
    /// "appid:store" -> the store minutes the user chose to ignore.
    pub recon_ignored: HashMap<String, i64>,
    /// Every shelf in creation order, empty ones included.
    pub shelves: Vec<String>,
    /// appid -> `game` or `not_game`: the person's own call, which beats the classifier.
    pub kind_choice: HashMap<String, String>,
    /// appid -> `steam`, `gog` or `epic` for wishlist entries a store sync added. Absent means the person added it.
    pub wishlist_origin: HashMap<String, String>,
    /// appid -> ISO day the game went on the wishlist (the store's own date when it gave one, else the day Moth first saw it). Stored as `prefs_wishlist_added`.
    pub wishlist_added: HashMap<String, String>,
    /// Imported wishlist entries the person removed by hand; a sync does not bring them back.
    pub dismissed_wishlist_import: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            hours_per_week: 4.0,
            selected: vec![],
            goal: "main".to_string(),
            sort_order: "started".to_string(),
            completed: HashMap::new(),
            finished_before_moth: vec![],
            endless: vec![],
            manual_times: HashMap::new(),
            dismissed_gaps: vec![],
            milestones_seen_at: None,
            tags: HashMap::new(),
            wishlist: vec![],
            hidden: vec![],
            plan_slots: 2,
            tracking_since: None,
            onboarding_done: false,
            week_start: "monday".to_string(),
            set_aside: HashMap::new(),
            worth_noting: HashMap::new(),
            wishlist_alerts: vec![],
            dropped: HashMap::new(),
            plan_pins: HashMap::new(),
            plan_due: HashMap::new(),
            plan_due_release: HashMap::new(),
            game_goals: HashMap::new(),
            length_choice: HashMap::new(),
            saved_views: HashMap::new(),
            plan_reminders: HashMap::new(),
            ownership: HashMap::new(),
            hour_fixes: HashMap::new(),
            recon_ignored: HashMap::new(),
            shelves: vec![],
            kind_choice: HashMap::new(),
            wishlist_origin: HashMap::new(),
            wishlist_added: HashMap::new(),
            dismissed_wishlist_import: vec![],
        }
    }
}

pub const OWNERSHIP_KINDS: [&str; 5] = ["digital", "physical", "game_pass", "ps_plus", "borrowed"];
pub const MAX_PLAN_LANES: i64 = 4;
