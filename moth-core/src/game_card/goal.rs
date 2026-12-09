use crate::format::fh;
use crate::i18n::{tr, tr_plural, tr_with, Lang};
use crate::goal::{self, GameGoal, GoalInput, GoalProgress, Length, Mode, Play, Verdict};

use super::*;

const LENGTHS: [(Length, &str, &str); 3] = [(Length::Main, "main", "Main"), (Length::Extras, "extras", "+ extras"), (Length::Complete, "complete", "All")];

fn hours_of(inp: &CardInput, length: Length) -> Option<f64> {
    let [main, extras, full] = inp.game.goal_hltb;
    match length {
        Length::Main => main,
        Length::Extras => extras,
        Length::Complete => full,
    }
}

pub(super) fn mode_label(lang: Lang, mode: Mode) -> String {
    match mode {
        Mode::FinishRun => tr(lang, "Finish my run"),
        Mode::NewRun => tr(lang, "A new run"),
    }
}

pub(super) fn progress_of(inp: &CardInput, g: &CardGoal) -> Option<GoalProgress> {
    let length_hours = crate::goal::saved_length_hours(inp.game.goal_hltb, g.goal.length)?;
    let plays: Vec<Play> = inp.sessions.iter().map(|s| Play { day: s.day, hours: s.minutes / 60.0 }).collect();
    Some(goal::progress(&GoalInput {
        mode: g.goal.mode,
        length_hours,
        start_day: g.goal.start_day,
        target_day: g.target,
        today: inp.today,
        week_start: inp.week_start,
        sessions: &plays,
        live_hours: inp.live.map_or(0.0, |l| l.elapsed_hours),
        recent_hours_per_week: g.recent_per_week,
    }))
}

fn verdict_text(lang: Lang, p: &GoalProgress) -> (String, Tone) {
    match &p.verdict {
        Verdict::Done => (tr(lang, "Goal reached."), Tone::Good),
        Verdict::NoDate => (tr(lang, "No date yet. Pick one to see the pace."), Tone::Plain),
        Verdict::OnTrack { weeks_early } if *weeks_early > 0 => (tr_with(lang, "On pace, about {} to spare.", &[&tr_plural(lang, *weeks_early, "{} week", "{} weeks")]), Tone::Good),
        Verdict::OnTrack { .. } => (tr(lang, "On pace, just in time."), Tone::Good),
        Verdict::Late { weeks_late, needed_per_week } => (
            tr_with(lang, "About {} late at your pace. You'd need {} a week.", &[&tr_plural(lang, (*weeks_late).max(1), "{} week", "{} weeks"), &fh(*needed_per_week)]),
            Tone::Late,
        ),
        Verdict::NoPace => (tr(lang, "Not enough play yet."), Tone::Plain),
    }
}

fn stats_of(lang: Lang, p: &GoalProgress) -> Vec<BigStat> {
    let mut out = vec![];
    if let Some(d) = p.days_left {
        out.push(BigStat { label: if d < 0 { tr(lang, "days past") } else { tr(lang, "days left") }, value: d.abs().to_string(), tone: if d < 0 { Tone::Late } else { Tone::Plain } });
    }
    out.push(BigStat { label: tr(lang, "to go"), value: fh(p.to_go_hours), tone: Tone::Plain });
    if let Some(n) = p.needed_per_week.filter(|_| p.to_go_hours > 0.0) {
        out.push(BigStat { label: tr(lang, "a week needed"), value: fh(n), tone: Tone::Plain });
    }
    out
}

pub(super) fn goal_section(inp: &CardInput) -> GoalSection {
    let lang = inp.lang;
    let current = inp.goal.as_ref().map(|g| g.goal.clone());
    let default = GameGoal { mode: Mode::FinishRun, length: Length::Main, start_day: inp.today };
    let shown = current.clone().unwrap_or(default);
    let modes = [Mode::FinishRun, Mode::NewRun].into_iter().map(|m| GoalChoice { key: if m == Mode::FinishRun { "finish_run" } else { "new_run" }.into(), label: mode_label(lang, m), on: m == shown.mode }).collect();
    let lengths = LENGTHS
        .iter()
        .filter_map(|(l, key, name)| hours_of(inp, *l).map(|h| GoalChoice { key: (*key).into(), label: tr_with(lang, "{} · {}", &[&tr(lang, name), &fh(h)]), on: *l == crate::goal::effective_length(inp.game.goal_hltb, shown.length) }))
        .collect();
    let active = inp.goal.as_ref().map(|g| {
        let p = progress_of(inp, g);
        let (verdict, tone) = match &p {
            _ if g.waits_for_release && g.target.is_none() => (tr(lang, "No date yet"), Tone::Plain),
            Some(p) => verdict_text(lang, p),
            None => (String::new(), Tone::Plain),
        };
        GoalActive {
            mode_label: mode_label(lang, g.goal.mode),
            by_label: g.target.map(|d| dl(lang, inp.today, d)),
            fraction: p.as_ref().map_or(0.0, |p| p.fraction),
            stats: p.as_ref().map(|p| stats_of(lang, p)).unwrap_or_default(),
            verdict,
            tone,
            open_label: tr(lang, "Open in Plan"),
        }
    });
    GoalSection { active, modes, lengths }
}
