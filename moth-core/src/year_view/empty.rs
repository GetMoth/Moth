use serde::Serialize;

use crate::i18n::{tr, Lang};

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct EmptyLines {
    pub games: String,
    pub collection: String,
    pub platforms: String,
    pub taste: String,
}

pub(crate) fn lines(lang: Lang) -> EmptyLines {
    EmptyLines {
        games: tr(lang, "No games to chart yet."),
        collection: tr(lang, "No new games in your stores since Moth first read them."),
        platforms: tr(lang, "No stores or devices to compare yet."),
        taste: tr(lang, "Not enough play yet."),
    }
}
