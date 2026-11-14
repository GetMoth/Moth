use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use super::facts::Ctx;
use super::sessions::UntrackedRow;
use crate::format::fhm;
use crate::i18n::{tr, tr_with, Lang};
use crate::placement::{question_title, when_phrase};

pub const CHOOSE_DAYS: &str = "Choose the days";

/// Where one store-hours difference stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UntrackedState {
    /// Nobody has said where the hours go.
    Pending,
    /// Placed on this many days.
    Placed(usize),
    NotPlay,
}

/// A store-hours difference, pending or answered, as the placement flow knows it.
#[derive(Debug, Clone)]
pub struct UntrackedIn {
    /// The question's id.
    pub id: String,
    /// The sync's group key, which opens its placement dialog.
    pub group: String,
    /// The game's primary copy.
    pub appid: String,
    /// What the store is called on screen.
    pub store: String,
    pub minutes: f64,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub state: UntrackedState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum UntrackedStatus {
    Pending,
    Placed,
    NotPlay,
}

fn status(state: UntrackedState) -> UntrackedStatus {
    match state {
        UntrackedState::Pending => UntrackedStatus::Pending,
        UntrackedState::Placed(_) => UntrackedStatus::Placed,
        UntrackedState::NotPlay => UntrackedStatus::NotPlay,
    }
}

fn line(lang: Lang, u: &UntrackedIn, hours: &str, when: &str) -> String {
    match u.state {
        UntrackedState::Pending => tr_with(lang, "{} from {} {}", &[hours, &u.store, when]),
        UntrackedState::Placed(1) => tr_with(lang, "{} from {} placed on 1 day {}", &[hours, &u.store, when]),
        UntrackedState::Placed(n) => tr_with(lang, "{} from {} placed on {} days {}", &[hours, &u.store, &n.to_string(), when]),
        UntrackedState::NotPlay => tr_with(lang, "{} from {} left out as not play {}", &[hours, &u.store, when]),
    }
}

fn row(ctx: &Ctx, u: &UntrackedIn) -> UntrackedRow {
    let year = ctx.today().year();
    let (name, hours) = (ctx.name(&u.appid), fhm(u.minutes / 60.0));
    let pending = u.state == UntrackedState::Pending;
    UntrackedRow {
        id: u.id.clone(),
        group: u.group.clone(),
        appid: u.appid.clone(),
        title: question_title(ctx.lang(), &u.store, &hours, &name, u.from, u.to, year),
        line: line(ctx.lang(), u, &hours, &when_phrase(ctx.lang(), u.from, u.to, year)),
        status: status(u.state),
        action: pending.then(|| tr(ctx.lang(), "Choose the days")),
        name,
    }
}

/// Every pending difference, and the answered ones whose sync day is in the week shown.
pub(super) fn rows(ctx: &Ctx, week: (NaiveDate, NaiveDate)) -> Vec<UntrackedRow> {
    let mut shown: Vec<&UntrackedIn> = ctx.input.untracked.iter().filter(|u| u.state == UntrackedState::Pending || (week.0..=week.1).contains(&u.to)).collect();
    shown.sort_by(|a, b| (a.state != UntrackedState::Pending).cmp(&(b.state != UntrackedState::Pending)).then(b.to.cmp(&a.to)).then_with(|| a.appid.cmp(&b.appid)));
    shown.into_iter().map(|u| row(ctx, u)).collect()
}
