//! Settings → Help: the problems Moth noticed, Send a report, shortcuts, About and a feature request;
//! see `crate::problem_report` and `crate::report_preview`.

use serde::Serialize;

use super::{head, SectionHead};
use crate::i18n::{helpers::thousands, tr, tr_plural, tr_with, Lang};

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HelpRow {
    /// `noticed`, `send`, `shortcuts`, `about` or `feature`.
    pub id: String,
    pub icon: String,
    pub label: String,
    pub sub: String,
    pub cta: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct HelpSection {
    pub head: SectionHead,
    pub rows: Vec<HelpRow>,
    /// "Moth recorded 3 problems in the last 30 days. Reports include them." or the all-clear.
    pub problems_line: String,
    /// Said only when this computer has no keyring, so sign-ins sit in a file only the owner can read.
    pub keychain_note: Option<String>,
}

fn noticed_sub(lang: Lang, n: u32) -> String {
    match n {
        0 => tr(lang, "Nothing in the last 30 days."),
        n => tr_plural(lang, i64::from(n), "{} thing in the last 30 days.", "{} things in the last 30 days."),
    }
}

pub(super) fn help(lang: Lang, problems_recent: u32, keychain_missing: bool) -> HelpSection {
    let problems_line = match problems_recent {
        0 => tr(lang, "No problems recorded in the last 30 days."),
        1 => tr(lang, "Moth recorded 1 problem in the last 30 days. A report includes it."),
        n => tr_with(lang, "Moth recorded {} problems in the last 30 days. A report includes them.", &[&thousands(lang, i64::from(n))]),
    };
    HelpSection {
        head: head(lang, "help", "Help", "Tell the developer what broke or what you'd like."),
        rows: vec![
            HelpRow { id: "noticed".into(), icon: "eye".into(), label: tr(lang, "Things Moth noticed"), sub: noticed_sub(lang, problems_recent), cta: tr(lang, "View") },
            HelpRow { id: "send".into(), icon: "paper-plane-tilt".into(), label: tr(lang, "Send a report"), sub: tr(lang, "A short, scrubbed description. You read exactly what goes before sending."), cta: tr(lang, "Send a report") },
            HelpRow { id: "feature".into(), icon: "lightbulb".into(), label: tr(lang, "Request a feature"), sub: tr(lang, "Opens a short form on GitHub."), cta: tr(lang, "Request a feature") },
            HelpRow { id: "shortcuts".into(), icon: "keyboard".into(), label: tr(lang, "Shortcuts"), sub: tr(lang, "Every key and button Moth answers to."), cta: tr(lang, "Open") },
        ],
        problems_line,
        keychain_note: keychain_missing.then(|| tr(lang, "No keyring found, so sign-ins are stored in a file only you can read.")),
    }
}
