use crate::format::fh;

use crate::glow::PullStatus;

use super::*;

const NOTES_LIMIT: usize = 12;
const JUST_OUT_DAYS: i64 = 3;
const NEAR_END_HOURS: f64 = 2.5;
const DARK_FROM_DAYS: i64 = 20;
const QUIET_FROM_DAYS: i64 = 40;

fn note(g: &ViewGame, kind: NoteKind, kind_label: String, title: String, line: Vec<TextPart>) -> NoteItem {
    NoteItem { appid: g.appid.clone(), name: g.name.clone(), kind, kind_label, title, line }
}

fn just_out(lang: Lang, g: &ViewGame, d: i64) -> NoteItem {
    let released = match d {
        0 => tr(lang, "Released today."),
        -1 => tr(lang, "Released yesterday."),
        d => tr_plural(lang, -d, "Released {} day ago.", "Released {} days ago."),
    };
    let mut line = vec![plain(format!("{released} "))];
    match g.hltb_main.filter(|m| *m > 0.0) {
        Some(m) => line.extend(rich(lang, "About {} to beat.", vec![mono(fh(m))])),
        None => line.push(plain(tr(lang, "Add it to the queue when you're ready."))),
    }
    note(g, NoteKind::JustOut, tr(lang, "Newly released"), tr_with(lang, "{} is out", &[&g.name]), line)
}

fn near_end(lang: Lang, g: &ViewGame, left: f64) -> NoteItem {
    let line = rich(lang, "{} from the end. One more session at your usual length.", vec![mono(fh(left))]);
    note(g, NoteKind::NearEnd, tr(lang, "Near the end"), tr_with(lang, "{} is {} from the end", &[&g.name, &fh(left)]), line)
}

fn going_dark(lang: Lang, g: &ViewGame, ago: i64) -> NoteItem {
    let line = rich(lang, "{} days since you played, {} in all. Play it again or set it aside.", vec![mono(ago.to_string()), mono(fh(g.played_hours))]);
    note(g, NoteKind::GoingDark, tr(lang, "Going inactive"), tr_with(lang, "{} hasn't been played lately", &[&g.name]), line)
}

fn gone_quiet(lang: Lang, g: &ViewGame, ago: i64) -> NoteItem {
    let line = match g.estimate.as_ref().map(|e| e.left).filter(|l| *l > 0.0) {
        Some(left) => rich(lang, "Still in your queue, about {} left. Keep it or set it aside.", vec![mono(fh(left))]),
        None => vec![plain(tr(lang, "Still in your queue. Keep it or set it aside."))],
    };
    note(g, NoteKind::GoneQuiet, tr(lang, "Not played lately"), crate::i18n::tr_plural_with(lang, ago, "{2} hasn't been played in {1} day", "{2} hasn't been played in {1} days", &[&g.name]), line)
}

pub(super) fn notes_view(inp: &TonightInput) -> Vec<NoteItem> {
    let live_id = inp.live.as_ref().map(|l| l.appid.as_str());
    let queued = |g: &ViewGame| inp.queue.contains(&g.appid);
    let fresh = inp
        .games
        .iter()
        .filter(|g| g.wishlist && !queued(g))
        .filter_map(|g| g.release_in_days.filter(|d| (-JUST_OUT_DAYS..=0).contains(d)).map(|d| just_out(inp.lang, g, d)));
    let library = inp.games.iter().filter(|g| !g.wishlist && Some(g.appid.as_str()) != live_id).filter_map(|g| {
        let playing = g.status == PullStatus::Other && g.played_hours > 0.0;
        let left = g.estimate.as_ref().map(|e| e.left);
        if let Some(left) = left.filter(|l| playing && !g.endless && *l > 0.0 && *l <= NEAR_END_HOURS) {
            return Some(near_end(inp.lang, g, left));
        }
        let ago = g.days_quiet?;
        if g.played_today || g.status != PullStatus::Other {
            return None;
        }
        if (queued(g) || playing) && (DARK_FROM_DAYS..QUIET_FROM_DAYS).contains(&ago) {
            Some(going_dark(inp.lang, g, ago))
        } else if queued(g) && ago >= QUIET_FROM_DAYS {
            Some(gone_quiet(inp.lang, g, ago))
        } else {
            None
        }
    });
    fresh.chain(library).take(NOTES_LIMIT).collect()
}
