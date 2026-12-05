use std::sync::{Arc, Mutex};



/// A game Moth started and is still following.
#[derive(Debug, Clone)]
pub(super) struct Started {
    pub(super) appid: String,
    pub(super) root_pid: u32,
    pub(super) token: String,
    /// When the program Moth started exited; `None` while it runs.
    pub(super) root_exited: bool,
    /// When `root_exited` was set; a process snapshot taken before it cannot say the tree is gone.
    pub(super) root_exited_at: Option<std::time::Instant>,
    /// The game's Wine prefix when it runs through Proton: its processes carry `WINEPREFIX=<prefix>`.
    pub(super) prefix: Option<String>,
    /// A Windows game through umu: the first start downloads umu's runtime for minutes before any game
    /// runs, so the session begins when the game's own process appears, not at Play.
    pub(super) awaiting_game: bool,
    /// Windows: the job the started program and everything it starts belong to.
    pub(super) job: Option<Arc<crate::launcher_job::Job>>,
}

pub(super) static STARTED: Mutex<Vec<Started>> = Mutex::new(Vec::new());

pub(super) static STARTING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Holds an appid while its program is being started, so two Play clicks at once start it once.
pub(super) struct StartClaim(String);

impl StartClaim {
    pub(super) fn take(appid: &str) -> Option<StartClaim> {
        let mut claimed = STARTING.lock().unwrap_or_else(|e| e.into_inner());
        if claimed.iter().any(|a| a == appid) || started().iter().any(|s| s.appid == appid) {
            return None;
        }
        claimed.push(appid.to_string());
        Some(StartClaim(appid.to_string()))
    }
}

impl Drop for StartClaim {
    fn drop(&mut self) {
        STARTING.lock().unwrap_or_else(|e| e.into_inner()).retain(|a| *a != self.0);
    }
}

/// Two games became one: a game Moth started under `alias` is followed as `canonical` from now on.
pub fn rekey_started(alias: &str, canonical: &str) {
    for s in started().iter_mut().filter(|s| s.appid == alias) {
        s.appid = canonical.to_string();
    }
}

/// Whether Moth already started this game and it has not ended (running, or its real program still to appear).
pub fn is_started(appid: &str) -> bool {
    let starting = STARTING.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|a| a == appid);
    starting || started().iter().any(|s| s.appid == appid)
}

/// Whether Moth started this game but its own process has not appeared yet (the program is starting, or umu is still downloading its runtime).
pub fn is_awaiting(appid: &str) -> bool {
    let starting = STARTING.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|a| a == appid);
    starting || started().iter().any(|s| s.appid == appid && s.awaiting_game)
}

pub fn already_running_text(lang: moth_core::i18n::Lang, name: &str) -> String {
    moth_core::i18n::tr_with(lang, "{} is already running.", &[name])
}

pub(super) fn started() -> std::sync::MutexGuard<'static, Vec<Started>> {
    STARTED.lock().unwrap_or_else(|e| e.into_inner())
}
