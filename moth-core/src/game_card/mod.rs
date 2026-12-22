

use crate::estimate::TimeSource;
use crate::i18n::{tr, Lang};
use crate::same_game::{self};
use crate::status::Status;
use crate::tonight_view::TextPart;


mod achievements;
mod details;
mod goal;
mod header;
mod overview;
mod plan;
mod release;
mod sessions;
mod types;
#[cfg(test)]
mod tests;

use achievements::*;
use details::*;
pub use header::*;
use overview::*;
use plan::*;
use release::*;
use sessions::*;
pub use sessions::{sessions_page, MAX_SESSIONS_PAGE};
pub use types::*;

pub const FIX_STEP_HOURS: f64 = 0.5;
const RECENT_SESSIONS: usize = 5;
const MONTH_BARS: i64 = 12;
const SESSION_DAY_LIMIT: usize = 30;
const LATEST_ACHIEVEMENTS: usize = 3;
const COPY_COLOUR_KEYS: usize = 4;
const URGENT_LEAVE_DAYS: i64 = 21;
const MARK_NAMES: [&str; 3] = ["Main story", "With extras", "100%"];
const OWNERSHIP: [(&str, &str, &str); 5] =
    [("digital", "Digital", "download-simple"), ("physical", "Physical", "disc"), ("game_pass", "Game Pass", "xbox-logo"), ("ps_plus", "PS Plus", "playstation-logo"), ("borrowed", "Borrowed", "hand-arrow-down")];

pub fn ownership_label(key: &str) -> Option<&'static str> {
    OWNERSHIP.iter().find(|o| o.0 == key).map(|o| o.1)
}

/// Where the game's lengths came from, as one sentence.
pub(super) fn times_line(lang: Lang, source: TimeSource) -> String {
    match source {
        TimeSource::Hltb => tr(lang, "Times from HowLongToBeat."),
        TimeSource::Igdb => tr(lang, "Times from IGDB."),
        TimeSource::Person => tr(lang, "Main story time typed by you."),
    }
}

fn plain(text: impl Into<String>) -> TextPart {
    TextPart { text: text.into(), mono: false }
}

fn mono(text: impl Into<String>) -> TextPart {
    TextPart { text: text.into(), mono: true }
}

/// A whole translated sentence whose `{}` slots are filled with the given parts, so a translation can move
/// the mono numbers where its grammar needs them.
pub(super) fn rich(lang: Lang, english: &str, slots: Vec<TextPart>) -> Vec<TextPart> {
    let text = tr(lang, english);
    let mut out = Vec::new();
    let mut rest = text.as_str();
    let mut next = 0usize;
    while let Some(at) = rest.find('{') {
        let Some(end) = rest[at..].find('}').map(|e| at + e) else { break };
        let name = &rest[at + 1..end];
        let index = if name.is_empty() {
            next += 1;
            Some(next - 1)
        } else {
            name.parse::<usize>().ok().and_then(|n| n.checked_sub(1))
        };
        let Some(part) = index.and_then(|i| slots.get(i)) else {
            out.push(plain(&rest[..=end]));
            rest = &rest[end + 1..];
            continue;
        };
        if at > 0 {
            out.push(plain(&rest[..at]));
        }
        out.push(part.clone());
        rest = &rest[end + 1..];
    }
    if !rest.is_empty() {
        out.push(plain(rest));
    }
    out
}

fn tabs(lang: Lang, has_sessions: bool, has_achievements: bool) -> Vec<CardTab> {
    let tab = |key: &str, label: String| CardTab { key: key.to_string(), label };
    let mut out = vec![tab("overview", tr(lang, "Overview"))];
    if has_sessions {
        out.push(tab("sessions", tr(lang, "Sessions")));
    }
    if has_achievements {
        out.push(tab("achievements", tr(lang, "Achievements")));
    }
    out.push(tab("details", tr(lang, "Details")));
    out
}

pub fn build(inp: &CardInput) -> GameCardView {
    let owned = status_of(&inp.game) != Status::Wishlist;
    let left = left_hours(inp);
    let done = done_around(inp, left);
    let note = ownership_note(inp, done);
    let lang = inp.lang;
    let achievements = if owned { achievements_tab(inp) } else { None };
    GameCardView {
        appid: inp.game.appid.clone(),
        header: header(inp),
        actions: actions(inp),
        alerts: alerts(inp, note.as_ref()),
        same_game: owned.then(|| same_game::action(inp.lang, &inp.copies.iter().map(|c| (c.appid.clone(), c.store.clone())).collect::<Vec<_>>())),
        tabs: tabs(lang, owned, achievements.is_some()),
        overview: overview(inp, done),
        sessions: owned.then(|| sessions_tab(inp)),
        achievements,
        details: details_tab(inp, note),
        price: None,
    }
}
