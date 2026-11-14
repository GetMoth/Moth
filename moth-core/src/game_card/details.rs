
use chrono::NaiveDate;

use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::status::Status;


use super::*;

pub(super) fn details_rows(lang: Lang, d: &CardDetails, today: NaiveDate) -> Vec<DetailRow> {
    let dash = || "—".to_string();
    let released = d.release_date.map(|r| dl(lang, today, r)).or_else(|| d.release_text.clone()).unwrap_or_else(dash);
    let genres = if d.genres.is_empty() { dash() } else { d.genres.join(", ") };
    [
        (tr(lang, "Developer"), d.developer.clone().unwrap_or_else(dash)),
        (tr(lang, "Released"), released),
        (tr(lang, "Genres"), genres),
        (tr(lang, "Critics"), d.critics.clone().unwrap_or_else(dash)),
        (tr(lang, "Latest update"), d.latest_update.clone().unwrap_or_else(dash)),
    ]
    .into_iter()
    .map(|(label, value)| DetailRow { label, value })
    .collect()
}

pub(super) fn install_line(lang: Lang, g: &CardGame) -> String {
    match &g.install {
        Some(i) => [tr(lang, "Installed").as_str(), i.source.as_str(), i.folder.as_deref().unwrap_or("")].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · "),
        None => tr(lang, "Not installed"),
    }
}

pub(super) fn kind_block(lang: Lang, k: &CardKind) -> KindBlock {
    let action = |label: &str, choice: Option<&str>| KindAction { label: tr(lang, label), choice: choice.map(String::from) };
    let note = match (k.hidden, k.by_user) {
        (true, true) => "You said this is not a game.",
        (false, true) => "You said this is a game.",
        (true, false) => "Moth keeps this out of your games.",
        (false, false) if k.label == "Game" => "Moth counts this as a game.",
        (false, false) => "A playable preview. Moth keeps it in your Library.",
    };
    let mut actions = vec![if k.hidden { action("This is a game", Some("game")) } else { action("Not a game", Some("not_game")) }];
    if k.by_user {
        actions.push(action("Let Moth decide", None));
    }
    let includes = (!k.includes.is_empty()).then(|| tr_with(lang, "Includes: {}", &[&k.includes.join(", ")]));
    KindBlock { label: k.label.clone(), note: tr(lang, note), includes, actions }
}

pub(super) fn ownership_key(raw: &str) -> &str {
    if OWNERSHIP.iter().any(|o| o.0 == raw) { raw } else { "digital" }
}

pub(super) fn computer_section(lang: Lang, g: &CardGame) -> ComputerSection {
    ComputerSection {
        installed: g.install.is_some(),
        summary: install_line(lang, g),
        store: g.install.as_ref().map(|i| i.store.clone()).filter(|s| !s.is_empty()),
        launcher: g.install.as_ref().map(|i| i.source.clone()),
        folder: g.install.as_ref().and_then(|i| i.folder.clone()),
        size_label: None,
    }
}

pub(super) fn copies_section(inp: &CardInput) -> CopiesSection {
    let hours = copy_hours(inp);
    let roles = crate::copies::copy_roles(&hours);
    let rows: Vec<CopyRow> = inp
        .copies
        .iter()
        .zip(&hours)
        .zip(&roles)
        .map(|((c, &h), role)| {
            let key = ownership_key(&c.ownership);
            let (_, label, icon) = OWNERSHIP.iter().find(|o| o.0 == key).copied().unwrap_or(OWNERSHIP[0]);
            CopyRow { appid: c.appid.clone(), store: c.store.clone(), hours: h, hours_label: fh(h), ownership: key.to_string(), ownership_label: tr(inp.lang, label), ownership_icon: icon.to_string(), role_label: if inp.copies.len() > 1 && *role == crate::copies::CopyRole::Main { tr(inp.lang, role.label()) } else { String::new() } }
        })
        .collect();
    let many = rows.len() > 1;
    CopiesSection {
        count_label: tr_plural(inp.lang, rows.len() as i64, "{} copy", "{} copies"),
        options: OWNERSHIP.iter().map(|&(key, label, icon)| OwnershipOption { key: key.to_string(), label: tr(inp.lang, label), icon: icon.to_string() }).collect(),
        merged_line: many.then(|| tr(inp.lang, "Moth counts these as one game, so their hours add up.")),
        can_split: many,
        can_add_copy: status_of(&inp.game) != Status::Wishlist,
        rows,
    }
}

pub(super) fn about_section(inp: &CardInput) -> CardAbout {
    let filled: Vec<DetailRow> = details_rows(inp.lang, &inp.details, inp.today).into_iter().filter(|r| r.value != "—").collect();
    let source = inp.details.source.as_deref().filter(|_| !filled.is_empty());
    let empty_line = filled.is_empty().then(|| match inp.copies.first().map(|c| c.store.as_str()) {
        Some(store) if !store.is_empty() => tr_with(inp.lang, "{} doesn't share developer, genres or release date for this game.", &[store]),
        _ => tr(inp.lang, "No developer, genres or release date for this game yet."),
    });
    CardAbout { source_label: source.map(|s| tr_with(inp.lang, "Details from {}", &[s])), rows: filled, empty_line, can_look_up: true }
}

pub(super) fn details_tab(inp: &CardInput, note: Option<OwnershipNote>) -> DetailsTab {
    let wishlist = status_of(&inp.game) == Status::Wishlist;
    let current = if inp.game.ownership.is_empty() { "digital" } else { inp.game.ownership.as_str() };
    let ownership = if wishlist {
        vec![]
    } else {
        OWNERSHIP.iter().map(|&(key, label, icon)| OwnershipChip { key: key.to_string(), label: tr(inp.lang, label), icon: icon.to_string(), on: key == current }).collect()
    };
    let lang = inp.lang;
    let times = if inp.details.from_hltb { Some(tr(lang, "Times from HowLongToBeat.")) } else { None };
    let kind = inp.game.kind.as_ref().filter(|_| !wishlist).map(|k| kind_block(lang, k));
    let source_line = match (inp.details.source.as_deref(), times) {
        (Some(src), Some(t)) => format!("{} {t}", tr_with(lang, "Details from {}.", &[src])),
        (Some(src), None) => tr_with(lang, "Details from {}.", &[src]),
        (None, Some(t)) => t,
        (None, None) => String::new(),
    };
    let sections = DetailsSections {
        computer: computer_section(lang, &inp.game),
        copies: copies_section(inp),
        about: about_section(inp),
        in_moth: InMothSection { cover_appid: inp.game.appid.clone(), can_change_cover: true },
    };
    DetailsTab { sections, ownership, kind, ownership_note: note, install_line: (!wishlist).then(|| install_line(lang, &inp.game)), wishlist_line: wishlist.then(|| inp.game.wishlist_origin.as_deref().and_then(crate::wishlist_import::origin_label).map(|l| tr(lang, l))).flatten(), rows: details_rows(lang, &inp.details, inp.today), source_line }
}
