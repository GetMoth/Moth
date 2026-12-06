use chrono::NaiveDate;

use crate::i18n::{tr, tr_plural, tr_with, DatePrep, Lang};
use crate::plan::PlanItem;

use super::*;

fn days_until(inp: &CardInput, day: NaiveDate) -> i64 {
    (day - inp.today).num_days()
}

fn in_days(lang: Lang, n: i64) -> String {
    tr_plural(lang, n, "In {} day", "In {} days")
}

fn verdict(lang: Lang, it: &PlanItem, until: i64) -> ReleaseVerdict {
    let spare = until - it.end_day.round() as i64;
    if spare >= 0 {
        ReleaseVerdict { label: tr_plural(lang, spare, "{} day to spare", "{} days to spare"), tone: Tone::Good }
    } else {
        ReleaseVerdict { label: tr_plural(lang, -spare, "Late by {} day", "Late by {} days"), tone: Tone::Late }
    }
}

fn options(inp: &CardInput, it: &PlanItem) -> Vec<ReleaseOption> {
    let lang = inp.lang;
    let mut rows: Vec<&ReleaseCandidate> = inp.release.wishlist.iter().filter(|c| c.appid != inp.game.appid && c.day.is_none_or(|d| d > inp.today)).collect();
    rows.sort_by(|a, b| (a.day.is_none(), a.day, &a.name).cmp(&(b.day.is_none(), b.day, &b.name)));
    rows.into_iter()
        .map(|c| match c.day {
            Some(d) => {
                let until = days_until(inp, d);
                ReleaseOption { appid: c.appid.clone(), name: c.name.clone(), date_label: dl(lang, inp.today, d), when_label: in_days(lang, until), verdict: Some(verdict(lang, it, until)), pickable: true }
            }
            // A goal can wait for a release with no date yet: Moth checks for the date every day.
            None => ReleaseOption { appid: c.appid.clone(), name: c.name.clone(), date_label: tr(lang, "No date yet"), when_label: tr(lang, "On your wishlist"), verdict: None, pickable: true },
        })
        .collect()
}

fn track(inp: &CardInput, it: &PlanItem, release: NaiveDate) -> ReleaseTrack {
    let lang = inp.lang;
    let until = days_until(inp, release) as f64;
    let end = it.end_day.round().max(0.0);
    let span = until.max(end).max(1.0);
    ReleaseTrack { done_fraction: end / span, end_fraction: until / span, today_label: tr(lang, "Today"), done_label: tr_with(lang, "Done {}", &[&dl(lang, inp.today, date_at(inp.today, it.end_day))]), end_label: dl(lang, inp.today, release), late: end > until }
}

fn chosen(inp: &CardInput, it: &PlanItem) -> Option<ChosenRelease> {
    let lang = inp.lang;
    let linked = inp.release.linked.as_ref()?;
    let c = inp.release.wishlist.iter().find(|c| &c.appid == linked)?;
    match (c.day.filter(|d| *d > inp.today), it.due_day) {
        (Some(d), _) => {
            let moved = inp.release.moved.map(|(from, to, store)| ReleaseMoved { text: tr_with(lang, "{} moved from {} to {}. Finish by moved with it.", &[&c.name, &phrase(lang, inp.today, from, DatePrep::From), &phrase(lang, inp.today, to, DatePrep::To)]), source: crate::finish_release::from_store(lang, store) });
            Some(ChosenRelease { appid: c.appid.clone(), name: c.name.clone(), title: tr_with(lang, "Before {}", &[&c.name]), date_label: dl(lang, inp.today, d), sub: tr_plural(lang, days_until(inp, d), "in {} day", "in {} days"), has_date: true, track: Some(track(inp, it, d)), moved })
        }
        (None, Some(due_day)) => {
            let due = date_at(inp.today, due_day);
            Some(ChosenRelease { appid: c.appid.clone(), name: c.name.clone(), title: dl(lang, inp.today, due), date_label: dl(lang, inp.today, due), sub: tr_with(lang, "{} has no date now", &[&c.name]), has_date: false, track: None, moved: None })
        }
        (None, None) => {
            // Waiting for a release with no date yet: no day, no track, nothing late.
            let none = tr(lang, "No date yet");
            Some(ChosenRelease { appid: c.appid.clone(), name: c.name.clone(), title: tr_with(lang, "Before {}", &[&c.name]), date_label: none.clone(), sub: none, has_date: false, track: None, moved: None })
        }
    }
}

pub(super) fn release_section(inp: &CardInput, it: &PlanItem) -> Option<PlanRelease> {
    let options = options(inp, it);
    let chosen = chosen(inp, it);
    if options.is_empty() && chosen.is_none() {
        return None;
    }
    Some(PlanRelease { date_label: tr(inp.lang, "A date"), release_label: tr(inp.lang, "Before a release"), options, chosen })
}
