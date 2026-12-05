//! The public page preview (v20 §8.10), built from the Settings "Shared in
//! your Rewind" switches and Year's own facts, so it shows only what the
//! person chose and counts setup finishes out. No server exists, so there is
//! no Copy link: the address is plain text, shown only once a handle exists,
//! and says it is where the page will live.

use chrono::Datelike;
use serde::Serialize;

use crate::format::fh_l;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::rewind_view::{RewindEntry, ShareFlags};
use crate::year_view::{self, Ctx, CoverRef, YearInput};

const RECENT_DAYS: i64 = 14;
const TOP_COUNT: usize = 3;
const FINISHED_COUNT: usize = 6;
const ADDRESS_HOST: &str = "moth.gg/";

pub struct PublicPageInput {
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    /// Set once a handle is saved.
    pub handle: Option<String>,
    /// The Settings "Public recap link" switch.
    pub public: bool,
    pub share: ShareFlags,
    /// Only `playable` is used: whether last year's Rewind, the one the page's button opens, plays.
    pub rewind: RewindEntry,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PrivateBanner {
    pub title: String,
    pub body: String,
    pub cta: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PageStat {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PageGame {
    pub cover: CoverRef,
    /// Present only when hours are shared.
    pub hours_label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PlayingLine {
    /// "Playing right now" or "Playing lately".
    pub label: String,
    pub cover: CoverRef,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS), ts(export))]
pub struct PublicPageView {
    pub private: bool,
    pub banner: Option<PrivateBanner>,
    /// "moth.gg/mira.plays", plain text; none without a handle.
    pub address: Option<String>,
    pub address_note: Option<String>,
    pub initial: String,
    /// Shown on this device only; the preview is local.
    pub avatar_url: Option<String>,
    pub name: String,
    pub handle: Option<String>,
    /// The player type, when "Play type" is shared.
    pub kind: Option<String>,
    /// "Rewind 2025" when today is in 2026
    pub rewind_label: String,
    pub rewind_playable: bool,
    /// The year the Rewind button opens: the one before the year of `today`.
    pub rewind_year: i32,
    pub stats: Vec<PageStat>,
    pub playing: Option<PlayingLine>,
    pub top_title: String,
    pub top: Vec<PageGame>,
    pub finished_title: String,
    pub finished: Vec<CoverRef>,
    pub footer: String,
    pub change_label: String,
}

fn cover(ctx: &Ctx, appid: &str) -> CoverRef {
    CoverRef { appid: appid.to_string(), name: ctx.name(appid) }
}

fn playing(ctx: &Ctx, input: &YearInput) -> Option<PlayingLine> {
    let lang = input.lang;
    if let Some(live) = &input.live {
        return Some(PlayingLine { label: tr(lang, "Playing right now"), cover: cover(ctx, &live.appid) });
    }
    let last = ctx.sessions.iter().max_by_key(|s| s.start)?;
    let fresh = (input.today - last.start.date()).num_days() <= RECENT_DAYS;
    (fresh && ctx.game(&last.appid).is_some_and(|g| g.playing)).then(|| PlayingLine { label: tr(lang, "Playing lately"), cover: cover(ctx, &last.appid) })
}

fn banner(lang: Lang, public: bool) -> Option<PrivateBanner> {
    (!public).then(|| PrivateBanner {
        title: tr(lang, "Your page is private"),
        body: tr(lang, "Nobody can open it until you make it public. Moth has no server yet, so this is a preview."),
        cta: tr(lang, "Make it public"),
    })
}

pub fn build(year: &YearInput, page: &PublicPageInput) -> PublicPageView {
    let ctx = Ctx::new(year);
    let lang = year.lang;
    let w = ctx.window_facts(ctx.year_span());
    let this_year = year.today.format("%Y").to_string();
    let rewind_year = year.today.year() - 1;
    let name = page.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| tr(lang, "You"));
    let mut stats = vec![];
    if page.share.hours {
        stats.push(PageStat { value: fh_l(lang, w.hours), label: tr_with(lang, "played in {}", &[&this_year]) });
    }
    stats.push(PageStat { value: w.game_hours.len().to_string(), label: tr_plural(lang, w.game_hours.len() as i64, "game", "games") });
    stats.push(PageStat { value: w.finished.len().to_string(), label: tr(lang, "finished") });
    let top = if page.share.top {
        w.game_hours.iter().take(TOP_COUNT).map(|(a, h)| PageGame { cover: cover(&ctx, a), hours_label: page.share.hours.then(|| fh_l(lang, *h)) }).collect()
    } else {
        vec![]
    };
    let kind = if page.share.kind { year_view::build(year).overview.kind.map(|k| k.name) } else { None };
    PublicPageView {
        private: !page.public,
        banner: banner(lang, page.public),
        address: page.handle.as_ref().map(|h| format!("{ADDRESS_HOST}{h}")),
        address_note: page.handle.as_ref().map(|_| tr(lang, "Where your page will live once sync arrives.")),
        initial: name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(),
        avatar_url: page.avatar_url.clone(),
        name,
        handle: page.handle.clone(),
        kind,
        rewind_label: tr_with(lang, "{} recap", &[&rewind_year.to_string()]),
        rewind_playable: page.rewind.playable,
        rewind_year,
        stats,
        playing: playing(&ctx, year),
        top_title: tr(lang, "Most played this year"),
        top,
        finished_title: tr_with(lang, "Finished in {}", &[&this_year]),
        finished: w.finished.iter().take(FINISHED_COUNT).map(|g| cover(&ctx, &g.appid)).collect(),
        footer: tr(lang, "Shows only what you picked under 'Shared in your monthly recap'."),
        change_label: tr(lang, "Change what's shown"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture_year::{full_year, thin_year};
    use crate::rewind_view::PLAY_LABEL;
    use crate::year_view::YearQuery;

    fn page(public: bool) -> PublicPageInput {
        PublicPageInput { name: Some("Mira".into()), avatar_url: None, handle: Some("mira.plays".into()), public, share: ShareFlags::default(), rewind: RewindEntry { playable: true, label: PLAY_LABEL.into(), scope: None } }
    }

    #[test]
    fn a_private_page_shows_the_banner_and_a_public_one_does_not() {
        let year = full_year(YearQuery::default());
        let private = build(&year, &page(false));
        assert!(private.private && private.banner.as_ref().is_some_and(|b| b.cta == "Make it public"));
        let public = build(&year, &page(true));
        assert!(!public.private && public.banner.is_none());
    }

    #[test]
    fn the_rewind_button_opens_the_year_before_today() {
        let year = full_year(YearQuery::default());
        assert_eq!(build(&year, &page(true)).rewind_year, year.today.year() - 1);
        assert_eq!(build(&year, &page(true)).rewind_label, format!("{} recap", year.today.year() - 1));
    }

    #[test]
    fn the_local_preview_shows_the_picture_only_when_given() {
        let year = full_year(YearQuery::default());
        assert!(build(&year, &page(true)).avatar_url.is_none());
        let mut with = page(true);
        with.avatar_url = Some("art://localhost/avatar?v=2".into());
        assert_eq!(build(&year, &with).avatar_url.as_deref(), Some("art://localhost/avatar?v=2"));
    }

    #[test]
    fn the_address_is_plain_text_and_only_with_a_handle() {
        let year = full_year(YearQuery::default());
        assert_eq!(build(&year, &page(true)).address.as_deref(), Some("moth.gg/mira.plays"));
        let mut anon = page(true);
        anon.handle = None;
        anon.name = None;
        let v = build(&year, &anon);
        assert!(v.address.is_none() && v.address_note.is_none() && v.name == "You" && v.handle.is_none());
    }

    #[test]
    fn the_share_switches_decide_what_appears() {
        let year = full_year(YearQuery::default());
        let full = build(&year, &page(true));
        assert!(full.kind.is_some() && full.top.len() == 3 && full.top[0].hours_label.is_some() && full.stats.len() == 3);
        let mut closed = page(true);
        closed.share = ShareFlags { hours: false, top: false, kind: false, ..ShareFlags::default() };
        let v = build(&year, &closed);
        assert!(v.kind.is_none() && v.top.is_empty());
        assert_eq!(v.stats.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(), ["games", "finished"]);
        let mut no_hours = page(true);
        no_hours.share.hours = false;
        assert!(build(&year, &no_hours).top.iter().all(|g| g.hours_label.is_none()));
    }

    #[test]
    fn setup_finishes_are_not_finished_this_year() {
        let mut year = thin_year(YearQuery::default());
        let before = build(&year, &page(true)).finished.len();
        let setup = year.today - chrono::Duration::days(1);
        year.tracking_since = Some(setup);
        year.games[0].finished_on = Some(setup);
        year.games[1].finished_on = Some(year.today);
        let v = build(&year, &page(true));
        assert!(v.finished.iter().all(|c| c.appid != year.games[0].appid));
        assert!(v.finished.iter().any(|c| c.appid == year.games[1].appid));
        assert!(v.finished.len() <= before + 1);
    }

    #[test]
    fn playing_right_now_wins_over_lately() {
        let mut year = full_year(YearQuery::default());
        let live_game = year.games[0].appid.clone();
        year.live = Some(crate::year_view::LiveSession { appid: live_game.clone(), start: year.sessions[0].start, elapsed_minutes: 5.0, device: "PC".into(), store: "Steam".into() });
        let v = build(&year, &page(true));
        assert_eq!(v.playing.as_ref().map(|p| (p.label.as_str(), p.cover.appid.as_str())), Some(("Playing right now", live_game.as_str())));
        year.live = None;
        let lately = build(&year, &page(true)).playing;
        assert!(lately.is_none_or(|p| p.label == "Playing lately"));
    }
}
