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
        games: tr(lang, "No games to chart yet. This tab fills in once Moth has seen you play something in this period."),
        collection: tr(lang, "Nothing new has shown up in your stores since Moth started watching."),
        platforms: tr(lang, "No stores or devices to compare yet. This tab fills in once Moth has seen play on them."),
        taste: tr(lang, "Not enough play to read a taste from yet. Genres and your backlog show up once Moth knows what you play."),
    }
}
