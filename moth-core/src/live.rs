use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

/// Sessions shorter than this are dropped, not saved (v20 "Stop and save").
pub const MIN_SAVED_SECS: f64 = 60.0;
/// A paused session ends on its own after two hours.
pub const PAUSED_AUTO_END_SECS: i64 = 2 * 3600;
/// A gap this long between two watcher polls (10 s apart) means the computer slept or the
/// watcher was stopped: nothing was observed, so a detected session ends at the last poll before it.
pub const SLEEP_GAP_SECS: f64 = 120.0;
/// Another running game must hold focus this many consecutive polls (10 s
/// each, about a minute) before it takes over the live session.
pub const FOCUS_SWITCH_POLLS: u32 = 6;
/// A stopped game is detectable again after it has been missing from this many polls in a row (so
/// one poll that missed the process list does not let it straight back in).
pub const EXIT_SEEN_POLLS: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveSource {
    /// The watcher saw the game running; it ends when the game exits.
    Detected,
    /// Started from Play with no way to detect the game; ends on Stop.
    Timer,
    /// Moth started the game's program itself (Phase 14); it ends when that process and every
    /// process it started have ended.
    Launched,
}

impl LiveSource {
    /// Whether the session follows a running process (and ends when it stops).
    pub fn follows_process(self) -> bool {
        matches!(self, LiveSource::Detected | LiveSource::Launched)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Live {
    pub appid: String,
    pub session_id: String,
    pub start: DateTime<Utc>,
    pub source: LiveSource,
    pub paused_at: Option<DateTime<Utc>>,
    /// Seconds spent paused before the current pause.
    pub paused_secs: f64,
    /// The running game this detected session follows, when "Not this game?"
    /// moved the credit to another appid. `None` means `appid` itself.
    #[serde(default)]
    pub process_key: Option<String>,
    /// A cloud-gaming timer: it stands for play Moth can't see, but a sleeping PC can't stream, so a
    /// sleep gap ends it where idleness does not. Saved state from before this field reads as false.
    #[serde(default)]
    pub ends_on_sleep: bool,
}

impl Live {
    /// The appid whose process keeps this session alive.
    pub fn followed(&self) -> &str {
        self.process_key.as_deref().unwrap_or(&self.appid)
    }

    /// Seconds actually played up to `now` (a running pause doesn't count).
    pub fn played_secs(&self, now: DateTime<Utc>) -> f64 {
        let until = self.paused_at.unwrap_or(now);
        ((until - self.start).num_milliseconds() as f64 / 1000.0 - self.paused_secs).max(0.0)
    }
}

/// Everything about recording that must survive a restart. One per user.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LiveState {
    pub live: Option<Live>,
    /// A game stopped for being idle isn't picked up again until there's input.
    pub idle_blocked: Option<String>,
    /// "Pause detection for 1 hour" from the tray.
    pub detection_paused_until: Option<DateTime<Utc>>,
    /// A different running game that has held focus, and for how many polls.
    #[serde(default)]
    pub focus_streak: Option<(String, u32)>,
    /// Games the user (or a two-hour pause) ended while they were still running, each with the
    /// polls in a row that have seen it gone: not picked up again until `EXIT_SEEN_POLLS` of them.
    #[serde(default)]
    pub exit_blocked: Vec<(String, u32)>,
    /// When the last poll ran: the honest bound for ending a session after a restart that left no
    /// heartbeat. Saved state from before this field reads as `None`.
    #[serde(default)]
    pub last_tick: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    Stopped,
    GameExited,
    Idle,
    PausedTooLong,
    Replaced,
    /// The computer slept (or the watcher stopped) with the game open.
    Slept,
    /// Ended by recovery after a crash or restart, at the last heartbeat.
    Recovered,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ended {
    pub appid: String,
    pub session_id: String,
    pub source: LiveSource,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub played_secs: f64,
    pub reason: EndReason,
    /// False when it was too short to save.
    pub kept: bool,
}

#[derive(Debug, Clone)]
pub enum Action {
    Pause,
    Resume,
    Stop,
    /// "Remove session": ends the recording and keeps nothing.
    Discard,
    Swap(String),
    StartTimer(String),
    StartCloudTimer(String),
    /// Moth started the game's program itself (Phase 14).
    StartLaunched(String),
    /// Play on a game another program starts (a store URL): lift the block a Stop and save left, so detection records it again.
    Unblock(String),
    /// The answer to "which of these running games are you playing".
    StartChosen(String),
    PauseDetection { minutes: i64 },
    ResumeDetection,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TickOutcome {
    pub ended: Vec<Ended>,
    pub started: Option<String>,
    /// Several games could be the one being played and nothing says which: nothing was started, and these (sorted) are the ones to ask about.
    pub undecided: Vec<String>,
}

/// What the watcher sees on one poll.
#[derive(Debug, Clone, Default)]
pub struct Observation<'a> {
    /// Tracked games running right now, in a stable order.
    pub running: &'a [String],
    pub focused: Option<&'a str>,
    /// `focused` came from the window in front, not from a CPU guess.
    pub focus_from_window: bool,
    /// Seconds since the last keyboard or mouse input, if the platform says.
    pub idle_secs: Option<f64>,
    pub idle_limit_secs: f64,
    pub detect_games: bool,
    /// Games Moth started itself that are running, whatever `detect_games` says (also in `running`).
    pub launched: &'a [String],
    /// Seconds since the previous poll, as the watcher's clock saw it; `None` on the first.
    pub gap_secs: Option<f64>,
    /// The game a saved answer says to credit when several are running and nothing is in focus.
    pub preferred: Option<&'a str>,
}

impl LiveState {
    fn end(&mut self, at: DateTime<Utc>, reason: EndReason) -> Option<Ended> {
        let live = self.live.take()?;
        let end = live.paused_at.unwrap_or(at).max(live.start);
        let played_secs = live.played_secs(end);
        Some(Ended { appid: live.appid, session_id: live.session_id, source: live.source, start: live.start, end, played_secs, reason, kept: played_secs >= MIN_SAVED_SECS })
    }

    pub fn stop(&mut self, now: DateTime<Utc>) -> Option<Ended> {
        self.end(now, EndReason::Stopped)
    }

    /// The watcher itself stopping (Moth quitting): a session that follows a process ends, since nothing
    /// watches it any more; a timer is not the watcher's to end and keeps running, as it does across a
    /// restart (`end_if_gone_after_restart`). Only Stop, or a cloud timer's sleep gap, ends one.
    pub fn stop_watching(&mut self, now: DateTime<Utc>) -> Option<Ended> {
        if self.live.as_ref().is_some_and(|l| l.source == LiveSource::Timer) {
            return None;
        }
        let followed = self.live.as_ref().filter(|l| l.paused_at.is_some() && l.source.follows_process()).map(|l| l.followed().to_string());
        let ended = self.end(now, EndReason::Stopped);
        self.block_until_exit(followed);
        ended
    }

    /// "Stop and save": like `stop`, and a followed game that is still running is not detected again
    /// until it has exited.
    pub fn stop_by_user(&mut self, now: DateTime<Utc>) -> Option<Ended> {
        let followed = self.live.as_ref().filter(|l| l.source.follows_process()).map(|l| l.followed().to_string());
        let ended = self.end(now, EndReason::Stopped);
        self.block_until_exit(followed);
        ended
    }

    /// "Remove session": ends like `stop_by_user` and blocks the same way, but nothing is kept.
    pub fn discard_by_user(&mut self, now: DateTime<Utc>) -> Option<Ended> {
        self.stop_by_user(now).map(|e| Ended { kept: false, ..e })
    }

    /// Two games became one: whatever this state holds under `alias` now stands for `canonical`.
    pub fn rekey(&mut self, alias: &str, canonical: &str) {
        if alias == canonical {
            return;
        }
        let swap = |a: &mut String| {
            if a == alias {
                *a = canonical.to_string();
            }
        };
        if let Some(l) = self.live.as_mut() {
            swap(&mut l.appid);
            if let Some(key) = l.process_key.as_mut() {
                swap(key);
            }
            if l.process_key.as_deref() == Some(l.appid.as_str()) {
                l.process_key = None;
            }
        }
        if let Some(a) = self.idle_blocked.as_mut() {
            swap(a);
        }
        if let Some((a, _)) = self.focus_streak.as_mut() {
            swap(a);
        }
        if let Some(polls) = self.exit_blocked.iter().filter(|(a, _)| a == alias).map(|(_, n)| *n).min() {
            self.exit_blocked.retain(|(a, _)| a != alias);
            if !self.is_exit_blocked(canonical) {
                self.exit_blocked.push((canonical.to_string(), polls));
            }
        }
    }

    fn block_until_exit(&mut self, appid: Option<String>) {
        if let Some(a) = appid {
            self.exit_blocked.retain(|(b, _)| *b != a);
            self.exit_blocked.push((a, 0));
        }
    }

    /// A watcher (re)start: ends the live session only when what it stands for is gone, at the last
    /// heartbeat (the best honest bound). A console or by-hand timer is never ended here; a cloud
    /// timer ends only when the heartbeat is older than a sleep gap (the PC was off, so it can't
    /// have streamed); a process-followed session ends when its process is not in `running` (which the
    /// caller fills whether or not detection is on).
    pub fn end_if_gone_after_restart(&mut self, now: DateTime<Utc>, heartbeat: DateTime<Utc>, running: &[String]) -> Option<Ended> {
        let live = self.live.as_ref()?;
        let gone = match live.source {
            LiveSource::Timer => live.ends_on_sleep && live.start <= heartbeat && (now - heartbeat).num_milliseconds() as f64 / 1000.0 > SLEEP_GAP_SECS,
            LiveSource::Launched | LiveSource::Detected => {
                let still_running = running.iter().any(|a| a == live.followed());
                let stale = live.start <= heartbeat && (now - heartbeat).num_milliseconds() as f64 / 1000.0 > SLEEP_GAP_SECS;
                stale || !still_running
            }
        };
        let blocked = self.live.as_ref().filter(|l| l.paused_at.is_some() && l.source.follows_process() && running.iter().any(|a| a == l.followed())).map(|l| l.followed().to_string());
        let ended = gone.then(|| self.end(heartbeat, EndReason::Recovered)).flatten();
        if ended.is_some() {
            self.block_until_exit(blocked);
        }
        ended
    }

    /// A poll that looked for games (detection on) and did not see a blocked one counts toward its
    /// release; seeing it resets the count; a poll that did not look changes nothing.
    fn count_exits(&mut self, obs: &Observation) {
        if !obs.detect_games {
            return;
        }
        for (appid, gone) in &mut self.exit_blocked {
            *gone = if obs.running.contains(appid) { 0 } else { *gone + 1 };
        }
        self.exit_blocked.retain(|(_, gone)| *gone < EXIT_SEEN_POLLS);
    }

    /// Lets a game be detected again (an undone stop, a game started on purpose).
    pub fn unblock(&mut self, appid: &str) {
        self.exit_blocked.retain(|(a, _)| a != appid);
    }

    fn is_exit_blocked(&self, appid: &str) -> bool {
        self.exit_blocked.iter().any(|(a, _)| a == appid)
    }

    pub fn pause(&mut self, now: DateTime<Utc>) -> bool {
        match self.live.as_mut() {
            Some(l) if l.paused_at.is_none() => {
                l.paused_at = Some(now);
                true
            }
            _ => false,
        }
    }

    pub fn resume(&mut self, now: DateTime<Utc>) -> bool {
        match self.live.as_mut() {
            Some(l) if l.paused_at.is_some() => {
                let since = l.paused_at.take().unwrap_or(now);
                l.paused_secs += (now - since).num_milliseconds().max(0) as f64 / 1000.0;
                true
            }
            _ => false,
        }
    }

    /// "Not this game?": the running session moves to `appid`, clock intact.
    pub fn swap(&mut self, appid: &str) -> bool {
        match self.live.as_mut() {
            Some(l) => {
                if l.source.follows_process() {
                    let followed = l.followed().to_string();
                    l.process_key = (followed != appid).then_some(followed);
                }
                l.appid = appid.to_string();
                true
            }
            None => false,
        }
    }

    /// Play on a game Moth started itself: recording starts now, not at the next poll, and follows the
    /// started process. Whatever was live ends first.
    pub fn start_launched(&mut self, appid: &str, now: DateTime<Utc>, session_id: String) -> Option<Ended> {
        let ended = self.end(now, EndReason::Replaced);
        self.unblock(appid);
        self.live = Some(Live { appid: appid.to_string(), session_id, start: now, source: LiveSource::Launched, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false });
        ended
    }

    /// The person said which of several running games they are playing: recorded from now like a detected session, if nothing is recording.
    pub fn start_chosen(&mut self, appid: &str, now: DateTime<Utc>, session_id: String) -> bool {
        if self.live.is_some() {
            return false;
        }
        self.unblock(appid);
        self.live = Some(Live { appid: appid.to_string(), session_id, start: now, source: LiveSource::Detected, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false });
        true
    }

    /// Play on a game Moth can't detect: a plain timer. Only one session can
    /// be live, so whatever was running ends first.
    pub fn start_timer(&mut self, appid: &str, now: DateTime<Utc>, session_id: String) -> Option<Ended> {
        let ended = self.end(now, EndReason::Replaced);
        self.live = Some(Live { appid: appid.to_string(), session_id, start: now, source: LiveSource::Timer, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false });
        ended
    }

    /// Play on a cloud-gaming service: a timer that also ends at a sleep gap.
    pub fn start_cloud_timer(&mut self, appid: &str, now: DateTime<Utc>, session_id: String) -> Option<Ended> {
        let ended = self.start_timer(appid, now, session_id);
        if let Some(l) = self.live.as_mut() {
            l.ends_on_sleep = true;
        }
        ended
    }

    /// One watcher poll. `new_session_id` is used only if a session starts.
    pub fn tick(&mut self, now: DateTime<Utc>, obs: &Observation, new_session_id: String) -> TickOutcome {
        let mut out = TickOutcome::default();
        self.count_exits(obs);
        out.ended.extend(self.end_if_slept(now, obs));
        out.ended.extend(self.end_if_paused_too_long(now));
        out.ended.extend(self.end_if_idle(now, obs));
        out.ended.extend(self.follow_running(now, obs.running));
        let switched = self.switch_to_focused(now, obs);
        let replaced = switched.is_some();
        out.ended.extend(switched);
        let relaunched = if replaced { None } else { self.start_launched_running(now, obs, &new_session_id, &mut out.undecided) };
        out.started = relaunched.or_else(|| self.start_detected(now, obs, new_session_id, &mut out.undecided));
        if replaced {
            self.mark_launched(obs);
        }
        self.last_tick = Some(now);
        out
    }

    /// A focus takeover by a game Moth started is still a launched session, so the launcher's guards apply to it.
    fn mark_launched(&mut self, obs: &Observation) {
        if let Some(live) = self.live.as_mut().filter(|l| l.source == LiveSource::Detected && obs.launched.contains(&l.appid)) {
            live.source = LiveSource::Launched;
        }
    }

    /// A game Moth started that is running with nothing recording (its session ended by sleep, idleness
    /// or a watcher restart) is recorded again, with "Detect games" on or off: it was started on purpose.
    fn start_launched_running(&mut self, now: DateTime<Utc>, obs: &Observation, session_id: &str, undecided: &mut Vec<String>) -> Option<String> {
        if self.live.is_some() || Self::is_idle(obs) {
            return None;
        }
        let candidates: Vec<&String> = obs.launched.iter().filter(|a| obs.running.contains(a) && self.idle_blocked.as_deref() != Some(a.as_str()) && !self.is_exit_blocked(a)).collect();
        let detected_focus = obs.detect_games
            && !self.detection_paused(now)
            && obs.focus_from_window
            && obs.focused.is_some_and(|f| !obs.launched.iter().any(|a| a == f) && obs.running.iter().any(|a| a == f) && self.idle_blocked.as_deref() != Some(f) && !self.is_exit_blocked(f));
        if detected_focus {
            return None;
        }
        let appid = Self::pick(obs, candidates, undecided)?;
        self.live = Some(Live { appid: appid.clone(), session_id: session_id.to_string(), start: now, source: LiveSource::Launched, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false });
        Some(appid)
    }

    /// Time asleep is not play: after a long gap a detected session ends at the poll before it, and
    /// if the game is still running the same tick starts a fresh one. A console or by-hand timer keeps
    /// going (a sleeping PC says nothing about a console); a cloud timer ends, since a sleeping PC
    /// can't stream.
    fn end_if_slept(&mut self, now: DateTime<Utc>, obs: &Observation) -> Option<Ended> {
        let gap = obs.gap_secs.filter(|g| *g > SLEEP_GAP_SECS)?;
        let live = self.live.as_ref().filter(|l| l.source.follows_process() || l.ends_on_sleep)?;
        let last_seen = now - Duration::milliseconds((gap * 1000.0) as i64);
        if last_seen <= live.start {
            return None;
        }
        let followed = (live.paused_at.is_some() && live.source.follows_process()).then(|| live.followed().to_string());
        let ended = self.end(last_seen, EndReason::Slept);
        self.block_until_exit(followed);
        ended
    }

    fn end_if_paused_too_long(&mut self, now: DateTime<Utc>) -> Option<Ended> {
        let paused_at = self.live.as_ref()?.paused_at?;
        if (now - paused_at).num_seconds() < PAUSED_AUTO_END_SECS {
            return None;
        }
        let followed = self.live.as_ref().filter(|l| l.source.follows_process()).map(|l| l.followed().to_string());
        let ended = self.end(now, EndReason::PausedTooLong);
        self.block_until_exit(followed);
        ended
    }

    fn is_idle(obs: &Observation) -> bool {
        obs.idle_secs.is_some_and(|i| i >= obs.idle_limit_secs)
    }

    /// Only a session that follows a process ends on idleness: a timer stands for play Moth can't see
    /// (a console, a by-hand game, a cloud service), which keyboard and mouse say nothing about.
    fn end_if_idle(&mut self, now: DateTime<Utc>, obs: &Observation) -> Option<Ended> {
        let Some(idle_secs) = obs.idle_secs.filter(|i| *i >= obs.idle_limit_secs) else {
            self.idle_blocked = None;
            return None;
        };
        let live = self.live.as_ref().filter(|l| l.paused_at.is_none() && l.source.follows_process())?;
        self.idle_blocked = Some(live.followed().to_string());
        let last_input = now - Duration::milliseconds((idle_secs * 1000.0) as i64);
        self.end(last_input, EndReason::Idle)
    }

    /// A detected game ends when it stops running; a timer becomes detected
    /// once its game is seen running.
    fn follow_running(&mut self, now: DateTime<Utc>, running: &[String]) -> Option<Ended> {
        let live = self.live.as_mut()?;
        let is_running = running.iter().any(|a| a == live.followed());
        match live.source {
            LiveSource::Detected | LiveSource::Launched if !is_running => self.end(now, EndReason::GameExited),
            LiveSource::Timer if is_running => {
                live.source = LiveSource::Detected;
                None
            }
            _ => None,
        }
    }

    /// A detected session hands over to another running game once that game
    /// has held focus for `FOCUS_SWITCH_POLLS` polls in a row.
    fn switch_to_focused(&mut self, now: DateTime<Utc>, obs: &Observation) -> Option<Ended> {
        let other = self.live.as_ref().filter(|l| l.source.follows_process() && l.paused_at.is_none()).and_then(|l| {
            let f = obs.focused?;
            let eligible = obs.detect_games && !self.detection_paused(now) && f != l.followed() && f != l.appid && obs.running.iter().any(|a| a == f) && self.idle_blocked.as_deref() != Some(f) && !self.is_exit_blocked(f);
            eligible.then(|| f.to_string())
        });
        let Some(other) = other else {
            self.focus_streak = None;
            return None;
        };
        let polls = match &self.focus_streak {
            Some((a, n)) if *a == other => n + 1,
            _ => 1,
        };
        if polls < FOCUS_SWITCH_POLLS {
            self.focus_streak = Some((other, polls));
            return None;
        }
        self.focus_streak = None;
        self.end(now, EndReason::Replaced)
    }

    pub fn act(&mut self, action: Action, now: DateTime<Utc>, new_session_id: impl FnOnce() -> String) -> Option<Ended> {
        match action {
            Action::Stop => return self.stop_by_user(now),
            Action::Discard => return self.discard_by_user(now),
            Action::StartTimer(appid) => return self.start_timer(&appid, now, new_session_id()),
            Action::StartCloudTimer(appid) => return self.start_cloud_timer(&appid, now, new_session_id()),
            Action::StartLaunched(appid) => return self.start_launched(&appid, now, new_session_id()),
            Action::Pause => {
                self.pause(now);
            }
            Action::Resume => {
                self.resume(now);
            }
            Action::Swap(appid) => {
                self.swap(&appid);
            }
            Action::StartChosen(appid) => {
                self.start_chosen(&appid, now, new_session_id());
            }
            Action::Unblock(appid) => self.unblock(&appid),
            Action::PauseDetection { minutes } => self.detection_paused_until = Some(now + Duration::minutes(minutes)),
            Action::ResumeDetection => self.detection_paused_until = None,
        }
        None
    }

    /// Whether the tray's "Pause detection" window is open at `now`.
    pub fn detection_paused(&self, now: DateTime<Utc>) -> bool {
        self.detection_paused_until.is_some_and(|until| now < until)
    }

    /// The game in focus, else the one a saved answer names, else the only candidate; with several and no way to tell, none, and the candidates go to `undecided`.
    fn pick(obs: &Observation, mut candidates: Vec<&String>, undecided: &mut Vec<String>) -> Option<String> {
        candidates.sort();
        let named = |name: Option<&str>| name.and_then(|n| candidates.iter().find(|a| a.as_str() == n).copied());
        if let Some(a) = named(obs.focused).or_else(|| named(obs.preferred)) {
            return Some(a.clone());
        }
        if candidates.len() > 1 {
            *undecided = candidates.into_iter().cloned().collect();
            return None;
        }
        candidates.first().map(|a| (*a).clone())
    }

    fn start_detected(&mut self, now: DateTime<Utc>, obs: &Observation, session_id: String, undecided: &mut Vec<String>) -> Option<String> {
        if self.live.is_some() || !obs.detect_games || self.detection_paused(now) || Self::is_idle(obs) {
            return None;
        }
        let candidates: Vec<&String> = obs.running.iter().filter(|a| self.idle_blocked.as_deref() != Some(a.as_str()) && !self.is_exit_blocked(a)).collect();
        let appid = Self::pick(obs, candidates, undecided)?;
        self.live = Some(Live { appid: appid.clone(), session_id, start: now, source: LiveSource::Detected, paused_at: None, paused_secs: 0.0, process_key: None, ends_on_sleep: false });
        Some(appid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_790_000_000 + secs, 0).unwrap()
    }

    fn obs(running: &[String]) -> Observation<'_> {
        Observation { running, idle_limit_secs: 45.0 * 60.0, detect_games: true, ..Default::default() }
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn each_user_action_does_what_its_own_state_method_does_and_asks_for_an_id_only_to_start() {
        let asked = std::cell::Cell::new(0);
        let id = |n: &str| {
            let n = n.to_string();
            let asked = &asked;
            move || {
                asked.set(asked.get() + 1);
                n
            }
        };
        let mut s = LiveState::default();
        assert!(s.act(Action::StartTimer("a".into()), t(0), id("s1")).is_none());
        assert_eq!((s.live.as_ref().unwrap().source, s.live.as_ref().unwrap().ends_on_sleep, asked.get()), (LiveSource::Timer, false, 1));
        assert!(s.act(Action::Pause, t(100), id("x")).is_none());
        assert_eq!(s.live.as_ref().unwrap().paused_at, Some(t(100)));
        assert!(s.act(Action::Resume, t(160), id("x")).is_none());
        assert_eq!((s.live.as_ref().unwrap().paused_at, s.live.as_ref().unwrap().paused_secs), (None, 60.0));
        assert!(s.act(Action::Swap("b".into()), t(170), id("x")).is_none());
        assert_eq!((s.live.as_ref().unwrap().appid.as_str(), asked.get()), ("b", 1));
        let replaced = s.act(Action::StartCloudTimer("c".into()), t(300), id("s2")).unwrap();
        assert_eq!((replaced.appid.as_str(), replaced.reason, replaced.played_secs), ("b", EndReason::Replaced, 240.0));
        assert!(s.live.as_ref().unwrap().ends_on_sleep);
        let replaced = s.act(Action::StartLaunched("d".into()), t(400), id("s3")).unwrap();
        assert_eq!((replaced.session_id.as_str(), s.live.as_ref().unwrap().source, s.live.as_ref().unwrap().session_id.as_str()), ("s2", LiveSource::Launched, "s3"));
        let stopped = s.act(Action::Stop, t(500), id("x")).unwrap();
        assert_eq!((stopped.reason, s.live.is_none(), s.exit_blocked.clone()), (EndReason::Stopped, true, vec![("d".to_string(), 0)]));
        assert!(s.act(Action::Unblock("d".into()), t(510), id("x")).is_none());
        assert!(s.exit_blocked.is_empty());
        assert!(s.act(Action::StartChosen("e".into()), t(520), id("s4")).is_none());
        assert_eq!((s.live.as_ref().unwrap().source, asked.get()), (LiveSource::Detected, 4));
        assert!(s.act(Action::StartChosen("f".into()), t(530), id("s5")).is_none());
        assert_eq!((s.live.as_ref().unwrap().appid.as_str(), asked.get()), ("e", 5));
        let discarded = s.act(Action::Discard, t(600), id("x")).unwrap();
        assert_eq!((discarded.appid.as_str(), s.live.is_none()), ("e", true));
        assert!(s.act(Action::PauseDetection { minutes: 30 }, t(700), id("x")).is_none());
        assert_eq!(s.detection_paused_until, Some(t(700 + 1800)));
        assert!(s.act(Action::ResumeDetection, t(710), id("x")).is_none());
        assert_eq!((s.detection_paused_until, asked.get()), (None, 5));
    }

    #[test]
    fn a_launched_game_records_from_the_start_until_its_processes_end() {
        let mut s = LiveState::default();
        assert!(s.start_launched("hades", t(0), "s1".into()).is_none());
        let running = ids(&["hades"]);
        assert!(s.tick(t(30), &obs(&running), "x".into()).ended.is_empty(), "no new session: it is already live");
        assert_eq!(s.live.as_ref().unwrap().source, LiveSource::Launched);
        let out = s.tick(t(1800), &obs(&[]), "x".into());
        assert_eq!((out.ended[0].reason, out.ended[0].played_secs, out.ended[0].source), (EndReason::GameExited, 1800.0, LiveSource::Launched));
        s.start_timer("other", t(2000), "t".into());
        let replaced = s.start_launched("hades", t(2600), "s2".into()).unwrap();
        assert_eq!((replaced.appid.as_str(), replaced.reason), ("other", EndReason::Replaced));
    }

    #[test]
    fn a_detected_game_records_until_it_exits() {
        let mut s = LiveState::default();
        let running = ids(&["hades"]);
        assert_eq!(s.tick(t(0), &obs(&running), "s1".into()).started.as_deref(), Some("hades"));
        assert!(s.tick(t(600), &obs(&running), "x".into()).ended.is_empty());
        let out = s.tick(t(3600), &obs(&[]), "x".into());
        let e = &out.ended[0];
        assert_eq!((e.reason, e.played_secs, e.kept), (EndReason::GameExited, 3600.0, true));
        assert!(s.live.is_none());
    }

    #[test]
    fn with_no_focus_and_no_saved_answer_several_running_games_are_asked_about_whatever_the_order() {
        for order in [["b", "a", "c"], ["c", "b", "a"], ["a", "c", "b"]] {
            let mut s = LiveState::default();
            let running = ids(&order);
            let out = s.tick(t(0), &obs(&running), "s1".into());
            assert_eq!((out.started, out.undecided), (None, ids(&["a", "b", "c"])));
            assert!(s.live.is_none());
        }
    }

    #[test]
    fn a_saved_answer_picks_among_the_running_games_and_a_lone_game_needs_none() {
        let running = ids(&["a", "b"]);
        let mut s = LiveState::default();
        let out = s.tick(t(0), &Observation { preferred: Some("b"), ..obs(&running) }, "s1".into());
        assert_eq!((out.started.as_deref(), out.undecided.len()), (Some("b"), 0));
        let mut s = LiveState::default();
        let out = s.tick(t(0), &Observation { preferred: Some("z"), ..obs(&running) }, "s1".into());
        assert_eq!((out.started, out.undecided), (None, ids(&["a", "b"])));
        let mut s = LiveState::default();
        assert_eq!(s.tick(t(0), &obs(&ids(&["a"])), "s1".into()).started.as_deref(), Some("a"));
    }

    #[test]
    fn a_paused_session_ended_by_a_stale_restart_keeps_its_game_blocked_while_it_runs() {
        let running = ids(&["g"]);
        let mut s = LiveState::default();
        drop(s.tick(t(0), &obs(&running), "s".into()));
        assert!(s.pause(t(300)));
        assert!(s.end_if_gone_after_restart(t(300 + 36000), t(310), &running).is_some());
        assert!(s.tick(t(300 + 36001), &obs(&running), "n".into()).started.is_none());
    }

    #[test]
    fn a_game_started_after_the_last_heartbeat_survives_a_restart_while_it_runs() {
        let running = ids(&["g"]);
        let mut s = LiveState::default();
        drop(s.start_launched("g", t(1000), "s".into()));
        assert!(s.end_if_gone_after_restart(t(1000 + 200), t(600), &running).is_none());
        assert!(s.live.is_some());
    }

    #[test]
    fn only_one_session_and_the_focused_game_wins() {
        let mut s = LiveState::default();
        let running = ids(&["a", "b"]);
        let o = Observation { focused: Some("b"), ..obs(&running) };
        assert_eq!(s.tick(t(0), &o, "s".into()).started.as_deref(), Some("b"));
        let o = Observation { focused: Some("a"), ..obs(&running) };
        assert!(s.tick(t(60), &o, "s2".into()).started.is_none());
        assert_eq!(s.live.as_ref().unwrap().appid, "b");
    }

    #[test]
    fn pauses_are_not_played_time_and_end_after_two_hours() {
        let mut s = LiveState::default();
        let running = ids(&["g"]);
        s.tick(t(0), &obs(&running), "s".into());
        assert!(s.pause(t(600)));
        assert!(s.resume(t(1200)));
        assert_eq!(s.live.as_ref().unwrap().played_secs(t(1800)), 1200.0);

        s.pause(t(1800));
        let out = s.tick(t(1800 + PAUSED_AUTO_END_SECS), &obs(&running), "x".into());
        let e = &out.ended[0];
        assert_eq!((e.reason, e.end, e.played_secs), (EndReason::PausedTooLong, t(1800), 1200.0));
    }

    #[test]
    fn idle_time_is_cut_off_and_the_game_waits_for_input() {
        let mut s = LiveState::default();
        let running = ids(&["g"]);
        s.tick(t(0), &obs(&running), "s".into());
        let idle = Observation { idle_secs: Some(46.0 * 60.0), ..obs(&running) };
        let out = s.tick(t(4 * 3600), &idle, "s2".into());
        let e = &out.ended[0];
        assert_eq!(e.reason, EndReason::Idle);
        assert_eq!(e.end, t(4 * 3600 - 46 * 60));
        assert!(out.started.is_none(), "still idle: no new session");

        let back = Observation { idle_secs: Some(5.0), ..obs(&running) };
        assert_eq!(s.tick(t(4 * 3600 + 60), &back, "s3".into()).started.as_deref(), Some("g"));
    }

    #[test]
    fn a_timer_is_not_ended_by_pc_idleness_but_a_detected_or_launched_session_is() {
        let idle = Observation { idle_secs: Some(46.0 * 60.0), ..obs(&[]) };
        let mut timer = LiveState::default();
        timer.start_timer("nintendo:zelda", t(0), "t".into());
        assert!(timer.tick(t(3600), &idle, "x".into()).ended.is_empty(), "two hours on the console without touching the PC");
        assert_eq!(timer.idle_blocked, None);
        assert_eq!(timer.live.as_ref().unwrap().appid, "nintendo:zelda");
        let ended = timer.stop(t(7200)).unwrap();
        assert_eq!((ended.played_secs, ended.kept), (7200.0, true));

        let running = ids(&["g"]);
        let idle = Observation { idle_secs: Some(46.0 * 60.0), ..obs(&running) };
        let mut launched = LiveState::default();
        launched.start_launched("g", t(0), "l".into());
        let out = launched.tick(t(4 * 3600), &idle, "x".into());
        assert_eq!(out.ended[0].reason, EndReason::Idle);
    }

    #[test]
    fn sleep_ends_detected_launched_and_cloud_sessions_but_not_a_console_timer_and_idleness_ends_only_the_first_two() {
        let running = ids(&["g"]);
        let slept = Observation { gap_secs: Some(8.0 * 3600.0), ..obs(&running) };
        let idle = Observation { idle_secs: Some(46.0 * 60.0), ..obs(&running) };
        let start = |kind: &str| {
            let mut s = LiveState::default();
            match kind {
                "detected" => drop(s.tick(t(0), &obs(&running), "s".into())),
                "launched" => drop(s.start_launched("g", t(0), "s".into())),
                "cloud" => drop(s.start_cloud_timer("g", t(0), "s".into())),
                _ => drop(s.start_timer("g", t(0), "s".into())),
            }
            s
        };
        let late = t(9 * 3600);
        for kind in ["detected", "launched", "cloud", "timer"] {
            let mut s = start(kind);
            let seen: &[String] = if kind == "cloud" || kind == "timer" { &[] } else { &running };
            let by_sleep = s.tick(late, &Observation { running: seen, ..slept.clone() }, "n".into());
            let ended = by_sleep.ended.first();
            if kind == "timer" {
                assert!(ended.is_none() && s.live.is_some(), "{kind}: a console timer rides through the PC sleeping");
            } else {
                let e = ended.unwrap_or_else(|| panic!("{kind}: sleep should end it"));
                assert_eq!((e.reason, e.end, e.played_secs), (EndReason::Slept, t(9 * 3600 - 8 * 3600), 3600.0), "{kind}");
            }
            let mut s = start(kind);
            let by_idle = s.tick(t(4 * 3600), &Observation { running: seen, ..idle.clone() }, "n".into());
            let idled = matches!(kind, "detected" | "launched");
            assert_eq!(by_idle.ended.first().map(|e| e.reason), idled.then_some(EndReason::Idle), "{kind}");
        }
    }

    #[test]
    fn stopping_a_running_game_keeps_it_from_being_detected_again_until_it_exits() {
        let running = ids(&["g"]);
        let mut s = LiveState::default();
        s.tick(t(0), &obs(&running), "s1".into());
        assert!(s.stop_by_user(t(600)).is_some());
        for n in 1..4 {
            let out = s.tick(t(600 + n * 10), &obs(&running), "s2".into());
            assert!(out.started.is_none() && s.live.is_none(), "poll {n}: the game is still open, Stop sticks");
        }
        assert!(s.tick(t(700), &obs(&[]), "s2".into()).started.is_none());
        assert!(!s.exit_blocked.is_empty(), "one poll that did not see it is not enough");
        assert!(s.tick(t(705), &obs(&running), "s2".into()).started.is_none(), "seen again: the count starts over");
        s.tick(t(710), &obs(&[]), "s2".into());
        s.tick(t(720), &obs(&[]), "s2".into());
        assert!(s.exit_blocked.is_empty(), "seen gone twice in a row, so the block is lifted");
        assert_eq!(s.tick(t(710), &obs(&running), "s3".into()).started.as_deref(), Some("g"));

        let mut plain = LiveState::default();
        plain.tick(t(0), &obs(&running), "s1".into());
        plain.stop(t(600));
        assert!(plain.tick(t(610), &obs(&running), "s2".into()).started.is_some(), "stop() alone (watcher shutdown, recovery) does not block");
    }

    #[test]
    fn a_stop_blocks_the_followed_process_not_the_credited_game_and_other_games_still_start() {
        let both = ids(&["a", "b"]);
        let mut s = LiveState::default();
        s.tick(t(0), &obs(&ids(&["a"])), "s1".into());
        s.swap("z");
        s.stop_by_user(t(600));
        assert_eq!(s.exit_blocked, vec![("a".to_string(), 0)]);
        assert_eq!(s.tick(t(610), &obs(&both), "s2".into()).started.as_deref(), Some("b"));
        let mut t1 = LiveState::default();
        t1.start_timer("g", t(0), "t".into());
        t1.stop_by_user(t(100));
        assert!(t1.exit_blocked.is_empty(), "a timer follows no process");
    }

    #[test]
    fn a_block_survives_polls_that_did_not_look_for_games() {
        let running = ids(&["g"]);
        let mut s = LiveState::default();
        s.tick(t(0), &obs(&running), "s1".into());
        s.stop_by_user(t(600));
        let off = Observation { detect_games: false, ..obs(&[]) };
        for n in 1..5 {
            s.tick(t(600 + n * 10), &off, "x".into());
        }
        assert!(s.tick(t(700), &obs(&running), "s2".into()).started.is_none(), "detection back on with the game still open: Stop still holds");
    }

    #[test]
    fn a_pause_that_runs_out_blocks_the_game_that_is_still_open() {
        let running = ids(&["g"]);
        let mut s = LiveState::default();
        s.tick(t(0), &obs(&running), "s1".into());
        assert!(s.pause(t(100)));
        let out = s.tick(t(100 + PAUSED_AUTO_END_SECS), &obs(&running), "s2".into());
        assert_eq!((out.ended[0].reason, out.started), (EndReason::PausedTooLong, None));
        assert!(s.tick(t(110 + PAUSED_AUTO_END_SECS), &obs(&running), "s2".into()).started.is_none());
    }

    #[test]
    fn sleeping_while_paused_blocks_the_game_that_is_still_open() {
        let running = ids(&["g"]);
        let mut s = LiveState::default();
        s.tick(t(0), &obs(&running), "s1".into());
        assert!(s.pause(t(100)));
        let slept = Observation { gap_secs: Some(8.0 * 3600.0), ..obs(&running) };
        let out = s.tick(t(8 * 3600 + 200), &slept, "s2".into());
        assert_eq!((out.ended[0].reason, out.started), (EndReason::Slept, None));
        assert!(s.tick(t(8 * 3600 + 210), &obs(&running), "s2".into()).started.is_none());
    }

    #[test]
    fn the_watcher_stopping_on_a_paused_game_blocks_it_but_not_a_running_one() {
        let running = ids(&["g"]);
        let mut s = LiveState::default();
        s.tick(t(0), &obs(&running), "s1".into());
        assert!(s.pause(t(100)));
        assert!(s.stop_watching(t(200)).is_some());
        assert!(s.tick(t(210), &obs(&running), "s2".into()).started.is_none(), "paused then quit: the open game stays stopped");
        let mut s = LiveState::default();
        s.tick(t(0), &obs(&running), "s1".into());
        assert!(s.stop_watching(t(200)).is_some());
        assert!(s.exit_blocked.is_empty(), "a running session is picked up again by the next watcher");
    }

    #[test]
    fn focusing_another_game_credits_it_and_does_not_restart_the_launched_one() {
        let running = ids(&["a", "b"]);
        let launched = ids(&["a"]);
        let o = Observation { focused: Some("b"), launched: &launched, ..obs(&running) };
        let mut s = LiveState::default();
        s.start_launched("a", t(0), "l".into());
        let mut last = TickOutcome::default();
        for i in 1..=FOCUS_SWITCH_POLLS as i64 {
            last = s.tick(t(i * 5), &o, format!("n{i}"));
        }
        assert_eq!(last.ended[0].appid, "a");
        assert_eq!(last.started.as_deref(), Some("b"));
        assert_eq!(s.live.as_ref().unwrap().appid, "b");
    }

    #[test]
    fn a_focus_takeover_by_a_game_moth_started_is_recorded_as_launched() {
        let running = ids(&["a", "b"]);
        let launched = ids(&["a", "b"]);
        let o = Observation { focused: Some("b"), launched: &launched, ..obs(&running) };
        let mut s = LiveState::default();
        s.start_launched("a", t(0), "l".into());
        for i in 1..=FOCUS_SWITCH_POLLS as i64 {
            s.tick(t(i * 5), &o, format!("n{i}"));
        }
        let live = s.live.as_ref().unwrap();
        assert_eq!((live.appid.as_str(), live.source), ("b", LiveSource::Launched));
    }

    #[test]
    fn a_busier_guess_does_not_take_a_launched_games_restart_but_a_window_does() {
        let running = ids(&["a", "b"]);
        let launched = ids(&["a"]);
        let guess = Observation { focused: Some("b"), launched: &launched, ..obs(&running) };
        assert_eq!(LiveState::default().tick(t(0), &guess, "n".into()).started.as_deref(), Some("a"));
        let window = Observation { focus_from_window: true, ..guess };
        assert_eq!(LiveState::default().tick(t(0), &window, "n".into()).started.as_deref(), Some("b"));
    }

    #[test]
    fn a_focused_detected_game_beats_a_launched_one_when_nothing_is_live() {
        let running = ids(&["a", "b"]);
        let launched = ids(&["a"]);
        let o = Observation { focused: Some("b"), focus_from_window: true, launched: &launched, ..obs(&running) };
        let mut s = LiveState::default();
        assert_eq!(s.tick(t(0), &o, "n".into()).started.as_deref(), Some("b"));
    }

    #[test]
    fn paused_detection_keeps_the_launched_session_unbroken_while_another_game_has_focus() {
        let running = ids(&["a", "b"]);
        let launched = ids(&["a"]);
        let o = Observation { focused: Some("b"), launched: &launched, ..obs(&running) };
        let mut s = LiveState { detection_paused_until: Some(t(10_000)), ..Default::default() };
        s.start_launched("a", t(0), "l".into());
        for i in 1..=20 {
            let out = s.tick(t(i * 5), &o, format!("n{i}"));
            assert!(out.ended.is_empty() && out.started.is_none());
        }
        assert_eq!(s.live.as_ref().unwrap().appid, "a");
    }

    #[test]
    fn nothing_starts_while_the_person_is_idle_and_two_games_do_not_take_turns() {
        let running = ids(&["a", "b"]);
        let mut s = LiveState::default();
        s.tick(t(0), &Observation { focused: Some("a"), ..obs(&running) }, "s1".into());
        let idle = Observation { idle_secs: Some(46.0 * 60.0), ..obs(&running) };
        let first = s.tick(t(4000), &idle, "s2".into());
        assert_eq!(first.ended.len(), 1);
        assert!(first.started.is_none());
        for i in 1..5 {
            let out = s.tick(t(4000 + i * 5), &idle, format!("x{i}"));
            assert!(out.started.is_none() && out.ended.is_empty());
        }
        assert!(s.tick(t(4100), &Observation { idle_secs: Some(1.0), focused: Some("b"), ..obs(&running) }, "s3".into()).started.is_some());
    }

    #[test]
    fn idle_after_a_swap_blocks_the_game_that_was_followed() {
        let running = ids(&["g"]);
        let mut s = LiveState::default();
        s.tick(t(0), &obs(&running), "s".into());
        assert!(s.swap("other"));
        let idle = Observation { idle_secs: Some(46.0 * 60.0), ..obs(&running) };
        let out = s.tick(t(4000), &idle, "s2".into());
        assert_eq!(out.ended[0].reason, EndReason::Idle);
        assert_eq!(s.idle_blocked.as_deref(), Some("g"));
    }

    #[test]
    fn a_launched_game_is_blocked_after_stop_and_a_new_launch_lifts_it() {
        let running = ids(&["g"]);
        let mut s = LiveState::default();
        s.start_launched("g", t(0), "l1".into());
        s.stop_by_user(t(600));
        assert!(s.tick(t(610), &obs(&running), "s2".into()).started.is_none());
        s.start_launched("g", t(700), "l2".into());
        assert!(s.exit_blocked.is_empty());
    }

    #[test]
    fn a_restart_ends_only_the_sessions_whose_process_is_gone() {
        let running = ids(&["g"]);
        let beat = t(600);
        let soon = t(610);
        let start = |kind: &str| {
            let mut s = LiveState::default();
            match kind {
                "detected" => drop(s.tick(t(0), &obs(&running), "s".into())),
                "launched" => drop(s.start_launched("g", t(0), "s".into())),
                "cloud" => drop(s.start_cloud_timer("g", t(0), "s".into())),
                _ => drop(s.start_timer("g", t(0), "s".into())),
            }
            s
        };
        for kind in ["timer", "cloud"] {
            let mut s = start(kind);
            assert!(s.end_if_gone_after_restart(soon, beat, &[]).is_none() && s.live.is_some(), "{kind}: nothing to see in the process list");
        }
        let mut cloud = start("cloud");
        let e = cloud.end_if_gone_after_restart(t(600 + 3600), beat, &[]).unwrap();
        assert_eq!((e.end, e.source), (beat, LiveSource::Timer), "a cloud timer from before the PC was off ends at the heartbeat");
        let mut timer = start("timer");
        assert!(timer.end_if_gone_after_restart(t(600 + 36000), beat, &[]).is_none());
        let mut later = LiveState::default();
        drop(later.start_cloud_timer("g", t(600 + 3600), "s".into()));
        assert!(later.end_if_gone_after_restart(t(600 + 3601), beat, &[]).is_none() && later.live.is_some(), "a cloud timer started after the last heartbeat is not from before the PC was off");
        for kind in ["detected", "launched"] {
            let mut s = start(kind);
            assert!(s.end_if_gone_after_restart(soon, beat, &running).is_none(), "{kind}: still running");
            let e = s.end_if_gone_after_restart(soon, beat, &[]).unwrap_or_else(|| panic!("{kind}: gone"));
            assert_eq!((e.end, e.played_secs, e.reason), (beat, 600.0, EndReason::Recovered));
        }
        let mut stale = start("detected");
        let e = stale.end_if_gone_after_restart(t(600 + 36000), beat, &running).unwrap();
        assert_eq!((e.end, e.played_secs), (beat, 600.0), "the time Moth was not running is not counted, even when the game still runs");
        assert!(stale.end_if_gone_after_restart(t(600 + 36000), beat, &running).is_none());
        assert!(LiveState::default().end_if_gone_after_restart(soon, beat, &[]).is_none());
    }

    #[test]
    fn saved_live_state_from_before_the_cloud_flag_still_reads() {
        let old = r#"{"live":{"appid":"g","session_id":"s","start":"2026-10-16T20:00:00Z","source":"timer","paused_at":null,"paused_secs":0.0},"idle_blocked":null,"detection_paused_until":null}"#;
        let state: LiveState = serde_json::from_str(old).unwrap();
        assert!(!state.live.unwrap().ends_on_sleep);
    }

    #[test]
    fn short_sessions_are_dropped_and_stop_ends_the_timer() {
        let mut s = LiveState::default();
        assert!(s.start_timer("local:x", t(0), "s".into()).is_none());
        let e = s.stop(t(30)).unwrap();
        assert!(!e.kept);
        assert_eq!(e.source, LiveSource::Timer);
    }

    #[test]
    fn a_timer_becomes_detected_once_the_game_shows_up() {
        let mut s = LiveState::default();
        s.start_timer("g", t(0), "s".into());
        let running = ids(&["g"]);
        s.tick(t(30), &obs(&running), "x".into());
        assert_eq!(s.live.as_ref().unwrap().source, LiveSource::Detected);
        assert_eq!(s.live.as_ref().unwrap().start, t(0));
    }

    #[test]
    fn starting_a_timer_replaces_the_live_session_and_swap_keeps_the_clock() {
        let mut s = LiveState::default();
        let running = ids(&["a"]);
        s.tick(t(0), &obs(&running), "s".into());
        let ended = s.start_timer("b", t(600), "t".into()).unwrap();
        assert_eq!((ended.reason, ended.played_secs), (EndReason::Replaced, 600.0));
        assert!(s.swap("c"));
        let l = s.live.as_ref().unwrap();
        assert_eq!((l.appid.as_str(), l.start), ("c", t(600)));
    }

    #[test]
    fn detection_can_be_paused_or_switched_off() {
        let mut s = LiveState { detection_paused_until: Some(t(3600)), ..Default::default() };
        let running = ids(&["g"]);
        assert!(s.tick(t(60), &obs(&running), "s".into()).started.is_none());
        assert!(s.tick(t(3600), &obs(&running), "s".into()).started.is_some());
        let mut off = LiveState::default();
        assert!(off.tick(t(0), &Observation { detect_games: false, ..obs(&running) }, "s".into()).started.is_none());
    }

    #[test]
    fn a_swapped_detected_session_keeps_following_its_process() {
        let mut s = LiveState::default();
        let running = ids(&["a"]);
        s.tick(t(0), &obs(&running), "s".into());
        assert!(s.swap("c"));
        let out = s.tick(t(10), &obs(&running), "dup".into());
        assert!(out.ended.is_empty() && out.started.is_none());
        let l = s.live.as_ref().unwrap();
        assert_eq!((l.appid.as_str(), l.followed(), l.session_id.as_str()), ("c", "a", "s"));

        let out = s.tick(t(3600), &obs(&[]), "x".into());
        let e = &out.ended[0];
        assert_eq!((e.appid.as_str(), e.reason, e.played_secs), ("c", EndReason::GameExited, 3600.0));
        assert!(out.started.is_none());
    }

    #[test]
    fn swapping_back_or_twice_follows_the_original_process() {
        let mut s = LiveState::default();
        let running = ids(&["a"]);
        s.tick(t(0), &obs(&running), "s".into());
        s.swap("c");
        s.swap("d");
        assert_eq!(s.live.as_ref().unwrap().followed(), "a");
        s.swap("a");
        assert_eq!(s.live.as_ref().unwrap().process_key, None);
    }

    #[test]
    fn a_swapped_timer_stays_a_timer() {
        let mut s = LiveState::default();
        s.start_timer("x", t(0), "s".into());
        s.swap("y");
        let l = s.live.as_ref().unwrap();
        assert_eq!((l.source, l.process_key.clone()), (LiveSource::Timer, None));
        assert!(s.tick(t(100), &obs(&[]), "n".into()).ended.is_empty());
    }

    #[test]
    fn a_game_that_keeps_focus_takes_over_the_session() {
        let mut s = LiveState::default();
        let running = ids(&["a", "b"]);
        s.tick(t(0), &Observation { focused: Some("a"), ..obs(&running) }, "s1".into());
        let on_b = Observation { focused: Some("b"), ..obs(&running) };
        for i in 1..FOCUS_SWITCH_POLLS {
            let out = s.tick(t(i as i64 * 10), &on_b, "s2".into());
            assert!(out.ended.is_empty() && out.started.is_none());
        }
        let out = s.tick(t(FOCUS_SWITCH_POLLS as i64 * 10), &on_b, "s2".into());
        assert_eq!((out.ended[0].appid.as_str(), out.ended[0].reason), ("a", EndReason::Replaced));
        assert_eq!(out.started.as_deref(), Some("b"));
        assert_eq!(s.live.as_ref().unwrap().session_id, "s2");
    }

    #[test]
    fn a_brief_alt_tab_does_not_switch() {
        let mut s = LiveState::default();
        let running = ids(&["a", "b"]);
        s.tick(t(0), &Observation { focused: Some("a"), ..obs(&running) }, "s1".into());
        let mut now = 10;
        for _ in 0..4 {
            for _ in 0..(FOCUS_SWITCH_POLLS - 1) {
                s.tick(t(now), &Observation { focused: Some("b"), ..obs(&running) }, "x".into());
                now += 10;
            }
            let out = s.tick(t(now), &Observation { focused: Some("a"), ..obs(&running) }, "x".into());
            now += 10;
            assert!(out.ended.is_empty());
        }
        assert_eq!(s.live.as_ref().unwrap().appid, "a");
    }

    #[test]
    fn focus_on_a_swapped_sessions_credited_game_is_not_a_switch() {
        let mut s = LiveState::default();
        let running = ids(&["a", "c"]);
        s.tick(t(0), &Observation { focused: Some("a"), ..obs(&running) }, "s".into());
        s.swap("c");
        for i in 1..=10 {
            let out = s.tick(t(i * 10), &Observation { focused: Some("c"), ..obs(&running) }, "x".into());
            assert!(out.ended.is_empty());
        }
    }

    #[test]
    fn a_timer_or_paused_session_never_switches_on_focus() {
        let mut s = LiveState::default();
        let running = ids(&["b"]);
        s.start_timer("local:x", t(0), "s".into());
        for i in 1..=10 {
            assert!(s.tick(t(i * 10), &Observation { focused: Some("b"), ..obs(&running) }, "x".into()).ended.is_empty());
        }
        let mut p = LiveState::default();
        let both = ids(&["a", "b"]);
        p.tick(t(0), &Observation { focused: Some("a"), ..obs(&both) }, "s".into());
        p.pause(t(5));
        for i in 1..=10 {
            assert!(p.tick(t(i * 10), &Observation { focused: Some("b"), ..obs(&both) }, "x".into()).ended.is_empty());
        }
    }

    #[test]
    fn a_flickering_cpu_hint_does_not_switch_the_session() {
        let mut s = LiveState::default();
        let running = ids(&["a", "b"]);
        s.tick(t(0), &Observation { focused: Some("a"), ..obs(&running) }, "s1".into());
        for i in 1..=30 {
            let hint = if i % 2 == 0 { Some("b") } else { None };
            let out = s.tick(t(i * 10), &Observation { focused: hint, ..obs(&running) }, "x".into());
            assert!(out.ended.is_empty() && out.started.is_none());
        }
        assert_eq!(s.live.as_ref().unwrap().appid, "a");
    }

    #[test]
    fn a_cpu_hint_picks_the_game_to_start_and_without_one_the_games_are_asked_about() {
        let mut s = LiveState::default();
        let running = ids(&["witcher", "zzz"]);
        let out = s.tick(t(0), &Observation { focused: Some("zzz"), ..obs(&running) }, "s1".into());
        assert_eq!(out.started.as_deref(), Some("zzz"));
        let mut s = LiveState::default();
        assert_eq!(s.tick(t(0), &obs(&running), "s1".into()).undecided, ids(&["witcher", "zzz"]));
    }

    #[test]
    fn sleeping_with_a_game_open_does_not_count_and_play_after_waking_starts_fresh() {
        let running = ids(&["1145360"]);
        let mut s = LiveState::default();
        let at = |gap: Option<f64>| Observation { gap_secs: gap, idle_secs: Some(5.0), ..obs(&running) };
        assert!(s.tick(t(0), &at(None), "s1".into()).started.is_some());
        s.tick(t(3600), &at(Some(10.0)), "x".into());
        let woke = s.tick(t(3600 + 8 * 3600), &at(Some(8.0 * 3600.0)), "s2".into());
        let ended = &woke.ended[0];
        assert_eq!((ended.reason, ended.played_secs, ended.end), (EndReason::Slept, 3600.0, t(3600)));
        assert_eq!(woke.started.as_deref(), Some("1145360"), "the game is still open, so a new session starts now");
        let none: Vec<String> = vec![];
        let quit = s.tick(t(3600 + 8 * 3600 + 600), &Observation { gap_secs: Some(10.0), ..obs(&none) }, "x".into());
        assert_eq!(quit.ended[0].played_secs, 600.0, "1h10m of play is 1h + 10m, not 9.2h");
    }

    #[test]
    fn a_short_gap_and_a_timer_keep_going() {
        let running = ids(&["1145360"]);
        let mut s = LiveState::default();
        s.tick(t(0), &obs(&running), "s1".into());
        assert!(s.tick(t(100), &Observation { gap_secs: Some(100.0), ..obs(&running) }, "x".into()).ended.is_empty());
        let mut timer = LiveState::default();
        timer.start_timer("nintendo:zelda", t(0), "s9".into());
        assert!(timer.tick(t(9 * 3600), &Observation { gap_secs: Some(8.0 * 3600.0), ..obs(&[]) }, "x".into()).ended.is_empty(), "console play goes on while the PC sleeps");
    }

    #[test]
    fn a_game_moth_started_is_recorded_again_after_its_session_ended_even_with_detection_off() {
        let running = ids(&["g"]);
        let off = Observation { detect_games: false, launched: &running, ..obs(&running) };
        let mut s = LiveState::default();
        assert_eq!(s.tick(t(0), &off, "s1".into()).started.as_deref(), Some("g"));
        assert_eq!(s.live.as_ref().unwrap().source, LiveSource::Launched);
        let idle = Observation { idle_secs: Some(46.0 * 60.0), ..off.clone() };
        assert_eq!(s.tick(t(4 * 3600), &idle, "s2".into()).ended[0].reason, EndReason::Idle);
        assert!(s.live.is_none(), "idle: waits for input");
        assert_eq!(s.tick(t(4 * 3600 + 10), &Observation { idle_secs: Some(1.0), ..off.clone() }, "s3".into()).started.as_deref(), Some("g"));

        let mut blocked = LiveState::default();
        blocked.exit_blocked.push(("g".into(), 0));
        assert!(blocked.tick(t(0), &off, "s".into()).started.is_none(), "a stopped game stays stopped");

        let other = ids(&["x"]);
        let mut plain = LiveState::default();
        assert!(plain.tick(t(0), &Observation { detect_games: false, ..obs(&other) }, "s".into()).started.is_none(), "a game Moth did not start is not recorded with detection off");
    }

    #[test]
    fn removing_a_followed_session_keeps_nothing_and_blocks_the_game_like_stop_and_save() {
        let mut s = LiveState::default();
        s.tick(t(0), &obs(&ids(&["a"])), "s1".into());
        s.pause(t(1000));
        let e = s.discard_by_user(t(2000)).unwrap();
        assert!(!e.kept && e.played_secs >= MIN_SAVED_SECS && s.live.is_none());
        assert_eq!(s.exit_blocked, vec![("a".to_string(), 0)]);
        assert!(s.discard_by_user(t(3000)).is_none());
    }

    #[test]
    fn the_last_poll_is_kept_and_old_saved_state_without_it_still_reads() {
        let mut s = LiveState::default();
        s.tick(t(5), &obs(&[]), "x".into());
        assert_eq!(s.last_tick, Some(t(5)));
        let mut json = serde_json::to_value(&s).unwrap();
        json.as_object_mut().unwrap().remove("last_tick");
        let old: LiveState = serde_json::from_value(json).unwrap();
        assert_eq!(old.last_tick, None);
    }

    #[test]
    fn after_two_games_become_one_a_stop_is_honoured_for_the_game_that_was_running() {
        let mut s = LiveState::default();
        s.start_launched("alias", t(0), "s".into());
        s.rekey("alias", "main");
        assert_eq!(s.live.as_ref().map(|l| l.appid.as_str()), Some("main"));
        let running = vec!["main".to_string()];
        let launched = vec!["main".to_string()];
        s.stop_by_user(t(100));
        assert_eq!(s.exit_blocked, vec![("main".to_string(), 0)]);
        let out = s.tick(t(110), &Observation { launched: &launched, ..obs(&running) }, "again".into());
        assert!(out.started.is_none() && s.live.is_none());
    }

    #[test]
    fn rekeying_moves_the_block_the_followed_game_and_the_focus_streak_and_repeating_changes_nothing() {
        let mut s = LiveState { exit_blocked: vec![("alias".into(), 1), ("other".into(), 0)], idle_blocked: Some("alias".into()), focus_streak: Some(("alias".into(), 3)), ..Default::default() };
        s.live = Some(Live { appid: "z".into(), session_id: "s".into(), start: t(0), source: LiveSource::Detected, paused_at: None, paused_secs: 0.0, process_key: Some("alias".into()), ends_on_sleep: false });
        s.rekey("alias", "main");
        let once = s.clone();
        s.rekey("alias", "main");
        assert_eq!(s, once);
        assert_eq!(s.exit_blocked, vec![("other".to_string(), 0), ("main".to_string(), 1)]);
        assert_eq!((s.idle_blocked.as_deref(), s.focus_streak.clone()), (Some("main"), Some(("main".to_string(), 3))));
        assert_eq!(s.live.as_ref().unwrap().followed(), "main");
        s.live.as_mut().unwrap().appid = "main".into();
        let before = s.clone();
        s.rekey("main", "main");
        assert_eq!(s, before);
    }
}
