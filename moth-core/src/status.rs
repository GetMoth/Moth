use crate::glow::PullStatus;

/// v20 §10.12. The six a player can pick, plus Wishlist for games not owned yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Playing,
    Endless,
    Never,
    Finished,
    Aside,
    Dropped,
    Wishlist,
}

/// The order of the card's Status select.
pub const SETTABLE: [Status; 6] = [Status::Playing, Status::Endless, Status::Never, Status::Finished, Status::Aside, Status::Dropped];

impl Status {
    pub fn key(self) -> &'static str {
        match self {
            Status::Playing => "playing",
            Status::Endless => "endless",
            Status::Never => "never",
            Status::Finished => "finished",
            Status::Aside => "aside",
            Status::Dropped => "dropped",
            Status::Wishlist => "wish",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Status::Playing => "Playing",
            Status::Endless => "Endless",
            Status::Never => "Never played",
            Status::Finished => "Finished",
            Status::Aside => "Set aside",
            Status::Dropped => "Dropped",
            Status::Wishlist => "Wishlist",
        }
    }

    /// Phosphor icon name without the `ph-` prefix.
    pub fn icon(self) -> &'static str {
        match self {
            Status::Playing => "play-circle",
            Status::Endless => "infinity",
            Status::Never => "circle-dashed",
            Status::Finished => "flag-checkered",
            Status::Aside => "moon",
            Status::Dropped => "x-circle",
            Status::Wishlist => "bookmark-simple",
        }
    }

    pub fn from_key(key: &str) -> Option<Status> {
        [Status::Playing, Status::Endless, Status::Never, Status::Finished, Status::Aside, Status::Dropped, Status::Wishlist].into_iter().find(|s| s.key() == key)
    }

    pub fn pull_status(self) -> PullStatus {
        match self {
            Status::Finished => PullStatus::Finished,
            Status::Aside => PullStatus::SetAside,
            Status::Dropped => PullStatus::Dropped,
            _ => PullStatus::Other,
        }
    }
}

/// What the stored flags say about one game.
#[derive(Debug, Clone, Copy, Default)]
pub struct StatusFlags {
    pub wishlist: bool,
    pub dropped: bool,
    pub finished: bool,
    pub endless: bool,
    /// Set aside on purpose and not played since.
    pub set_aside: bool,
    pub started: bool,
}

/// Dropped outranks everything, then Finished and Endless, then Set aside;
/// otherwise a game with play is Playing and one without is Never played.
pub fn derive(f: StatusFlags) -> Status {
    if f.wishlist {
        return Status::Wishlist;
    }
    if f.dropped {
        Status::Dropped
    } else if f.finished {
        Status::Finished
    } else if f.endless {
        Status::Endless
    } else if f.set_aside {
        Status::Aside
    } else if f.started {
        Status::Playing
    } else {
        Status::Never
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precedence_follows_the_stored_flags() {
        let all = StatusFlags { dropped: true, finished: true, endless: true, set_aside: true, started: true, wishlist: false };
        assert_eq!(derive(all), Status::Dropped);
        assert_eq!(derive(StatusFlags { dropped: false, ..all }), Status::Finished);
        assert_eq!(derive(StatusFlags { dropped: false, finished: false, ..all }), Status::Endless);
        assert_eq!(derive(StatusFlags { dropped: false, finished: false, endless: false, ..all }), Status::Aside);
        assert_eq!(derive(StatusFlags { started: true, ..Default::default() }), Status::Playing);
        assert_eq!(derive(StatusFlags::default()), Status::Never);
        assert_eq!(derive(StatusFlags { wishlist: true, started: true, ..Default::default() }), Status::Wishlist);
    }

    #[test]
    fn keys_round_trip() {
        for s in SETTABLE {
            assert_eq!(Status::from_key(s.key()), Some(s));
        }
        assert_eq!(Status::from_key("wish"), Some(Status::Wishlist));
        assert_eq!(Status::from_key("nope"), None);
    }
}
