//! The fixed words around the Rewind chapters: every label, button and
//! hint the markup writes that isn't a number or a sentence about the data.
//! The frontend renders these as given.

use serde::{Deserialize, Serialize};

use crate::i18n::{tr, Lang};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct Choice {
    /// The id the frontend keys the option by: `dusk`, `story`, ...
    pub key: String,
    pub label: String,
}

fn choice(key: &str, label: String) -> Choice {
    Choice { key: key.into(), label }
}

/// A theme's own names for the three share-card looks; a theme without an entry uses `looks`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ThemeLooks {
    pub theme: String,
    pub looks: Vec<Choice>,
}

/// The share chapter's controls and the messages after Save and Copy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct ShareCopy {
    pub look: String,
    pub looks: Vec<Choice>,
    pub theme_looks: Vec<ThemeLooks>,
    pub shape: String,
    pub shapes: Vec<Choice>,
    pub lead_with: String,
    pub show_covers: String,
    pub save_image: String,
    pub copy_image: String,
    pub watch_again: String,
    pub saved: String,
    pub copied: String,
    /// The canvas could not be turned into a PNG.
    pub render_failed: String,
    /// No 2D canvas on this device.
    pub no_canvas: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct RewindCopy {
    pub scroll_cue: String,
    /// The hour-of-day axis under chapter 7's bars.
    pub hours_axis: Vec<String>,
    pub play: String,
    pub pause: String,
    pub previous: String,
    pub next: String,
    pub close: String,
    pub close_title: String,
    pub share: ShareCopy,
}

pub(super) fn build(lang: Lang) -> RewindCopy {
    let s = String::from;
    RewindCopy {
        scroll_cue: tr(lang, "Scroll to begin"),
        hours_axis: ["00:00", "06:00", "12:00", "18:00", "24:00"].map(s).to_vec(),
        play: tr(lang, "Play"),
        pause: tr(lang, "Pause"),
        previous: tr(lang, "Previous chapter"),
        next: tr(lang, "Next chapter"),
        close: tr(lang, "Close Rewind"),
        close_title: tr(lang, "Close (Esc)"),
        share: ShareCopy {
            look: tr(lang, "Look"),
            looks: vec![choice("dusk", tr(lang, "Dusk")), choice("ember", tr(lang, "Ember")), choice("aurora", tr(lang, "Aurora"))],
            theme_looks: vec![
                ThemeLooks { theme: s("void"), looks: vec![choice("dusk", tr(lang, "Starlight")), choice("ember", tr(lang, "Red giant")), choice("aurora", tr(lang, "White dwarf"))] },
                ThemeLooks { theme: s("arctic"), looks: vec![choice("dusk", tr(lang, "Glacier")), choice("ember", tr(lang, "Twilight")), choice("aurora", tr(lang, "Polar"))] },
                ThemeLooks { theme: s("sweetheart"), looks: vec![choice("dusk", tr(lang, "Candy")), choice("ember", tr(lang, "Peach")), choice("aurora", tr(lang, "Lilac"))] },
                ThemeLooks { theme: s("christmas"), looks: vec![choice("dusk", tr(lang, "Evergreen")), choice("ember", tr(lang, "Cranberry")), choice("aurora", tr(lang, "Snowfall"))] },
            ],
            shape: tr(lang, "Shape"),
            shapes: vec![choice("story", tr(lang, "Story")), choice("square", tr(lang, "Square")), choice("wide", tr(lang, "Wide"))],
            lead_with: tr(lang, "Lead with"),
            show_covers: tr(lang, "Show your covers"),
            save_image: tr(lang, "Save image"),
            copy_image: tr(lang, "Copy image"),
            watch_again: tr(lang, "Watch again"),
            saved: tr(lang, "Your Rewind card is saved."),
            copied: tr(lang, "Your Rewind card is on the clipboard."),
            render_failed: tr(lang, "The card could not be turned into an image."),
            no_canvas: tr(lang, "This device cannot draw the card."),
        },
    }
}
