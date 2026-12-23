//! Star Moth on GitHub through GitHub's device flow (`moth_core::star_nudge`). https only, a timeout and a size cap on
//! every call, redirects never followed. The access token lives inside `run` for one PUT and is dropped: never stored,
//! never logged, never in a `StarFlow`. See src-tauri/README.md "Star Moth on GitHub".

use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use moth_core::star_nudge::{self, DeviceCode, NudgeIn, Poll, StarFlow, StarNudge};
use rusqlite::Connection;
use tauri::State;

use crate::commands::AppState;
use crate::ipc::{IpcError, IpcResult};
use crate::repo;
use crate::tasks::{Tasks, Work};

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BYTES: u64 = 16 * 1024;
const SLOW_DOWN_STEP: u32 = 5;

pub struct Hosts {
    pub login: String,
    pub api: String,
}

impl Hosts {
    fn github() -> Hosts {
        Hosts { login: "https://github.com".into(), api: "https://api.github.com".into() }
    }
}

struct Flow {
    run: u64,
    state: StarFlow,
}

static FLOW: Mutex<Flow> = Mutex::new(Flow { run: 0, state: StarFlow::Idle });

fn flow() -> std::sync::MutexGuard<'static, Flow> {
    FLOW.lock().unwrap_or_else(|e| e.into_inner())
}

fn allowed(url: &str) -> bool {
    url.starts_with("https://") || (cfg!(test) && url.starts_with("http://127.0.0.1:"))
}

pub(crate) fn client() -> Option<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(!cfg!(test))
        .timeout(TIMEOUT)
        .user_agent(format!("Moth/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()
}

fn body(response: reqwest::blocking::Response) -> Option<String> {
    if response.content_length().is_some_and(|n| n > MAX_BYTES) {
        return None;
    }
    let mut bytes = Vec::new();
    response.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn post_form(http: &reqwest::blocking::Client, url: &str, form: &[(&str, &str)]) -> Option<String> {
    if !allowed(url) {
        return None;
    }
    let response = http.post(url).header("Accept", "application/json").form(form).send().ok()?;
    if !response.status().is_success() {
        return None;
    }
    body(response)
}

pub fn request_code(http: &reqwest::blocking::Client, hosts: &Hosts, client_id: &str) -> Option<DeviceCode> {
    star_nudge::parse_device_code(&post_form(http, &format!("{}/login/device/code", hosts.login), &[("client_id", client_id)])?)
}

fn poll(http: &reqwest::blocking::Client, hosts: &Hosts, client_id: &str, device_code: &str) -> Option<Poll> {
    let form = [("client_id", client_id), ("device_code", device_code), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")];
    post_form(http, &format!("{}/login/oauth/access_token", hosts.login), &form).map(|b| star_nudge::parse_poll(&b))
}

fn star(http: &reqwest::blocking::Client, hosts: &Hosts, token: String) -> StarFlow {
    let url = format!("{}/user/starred/{}", hosts.api, star_nudge::REPO);
    if !allowed(&url) {
        return StarFlow::Offline;
    }
    match http
        .put(url)
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .body("")
        .send()
    {
        Ok(r) if r.status().as_u16() == 204 => StarFlow::Done,
        Ok(r) if r.status().is_server_error() => StarFlow::Offline,
        Ok(_) => StarFlow::Refused,
        Err(_) => StarFlow::Offline,
    }
}

/// Polls until GitHub answers for good, then stars. `None`: the flow was cancelled or replaced.
pub fn run(http: &reqwest::blocking::Client, hosts: &Hosts, client_id: &str, code: &DeviceCode, wanted: impl Fn() -> bool, wait: impl Fn(Duration)) -> Option<StarFlow> {
    let deadline = Instant::now() + Duration::from_secs(u64::from(code.expires_in));
    let mut interval = code.interval.max(1);
    loop {
        wait(Duration::from_secs(u64::from(interval)));
        if !wanted() {
            return None;
        }
        if Instant::now() >= deadline {
            return Some(StarFlow::Expired);
        }
        match poll(http, hosts, client_id, &code.device_code) {
            Some(Poll::Pending) | None => {}
            Some(Poll::SlowDown) => interval += SLOW_DOWN_STEP,
            Some(Poll::Token(token)) => return Some(star(http, hosts, token)),
            Some(Poll::Expired) => return Some(StarFlow::Expired),
            Some(Poll::Denied) => return Some(StarFlow::Denied),
            Some(Poll::Unreadable) => return Some(StarFlow::Refused),
        }
    }
}

fn begin(state: StarFlow) -> u64 {
    let mut held = flow();
    held.run += 1;
    held.state = state;
    held.run
}

fn finish(run: u64, state: StarFlow) -> bool {
    let mut held = flow();
    if held.run != run {
        return false;
    }
    held.state = state;
    true
}

fn current(run: u64) -> bool {
    flow().run == run
}

const NAP: Duration = Duration::from_millis(200);

fn nap(work: &Work, total: Duration) {
    let until = Instant::now() + total;
    while !work.cancelled() {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        std::thread::sleep(left.min(NAP));
    }
}

/// The wait runs as a `Tasks` job, so a delete, a restore or the exit cancel it and wait for it to end; a cancelled flow goes back to `Idle` and writes nothing.
pub fn start_with(tasks: &Tasks, hosts: Hosts, client_id: &'static str, on_done: impl FnOnce() + Send + 'static) -> StarFlow {
    let run = begin(StarFlow::Idle);
    let Some(http) = client() else {
        finish(run, StarFlow::Offline);
        return StarFlow::Offline;
    };
    let Some(code) = request_code(&http, &hosts, client_id) else {
        finish(run, StarFlow::Offline);
        return StarFlow::Offline;
    };
    let waiting = StarFlow::Waiting { user_code: code.user_code.clone(), verification_uri: code.verification_uri.clone(), expires_in: code.expires_in };
    finish(run, waiting.clone());
    let spawned = tasks.spawn_job("github_star", move |work| {
        let outcome = self::run(&http, &hosts, client_id, &code, || current(run) && !work.cancelled(), |d| nap(work, d));
        if work.cancelled() {
            finish(run, StarFlow::Idle);
            return;
        }
        let Some(outcome) = outcome else { return };
        let done = outcome == StarFlow::Done;
        if finish(run, outcome) && done {
            on_done();
        }
    });
    if !spawned {
        finish(run, StarFlow::Offline);
        return StarFlow::Offline;
    }
    waiting
}

fn record(conn: &Connection, value: &str) -> anyhow::Result<()> {
    let user = repo::current_user(conn)?;
    if repo::load_settings_values(conn, &user)?
        .get(star_nudge::STATE_KEY)
        .is_some_and(|current| star_nudge::keeps_current(current, value))
    {
        return Ok(());
    }
    repo::set_settings_value(conn, &user, star_nudge::STATE_KEY, value)
}

pub fn nudge(conn: &Connection, today: chrono::NaiveDate, available: bool) -> anyhow::Result<StarNudge> {
    let user = repo::current_user(conn)?;
    let state = repo::load_settings_values(conn, &user)?.get(star_nudge::STATE_KEY).cloned().unwrap_or_default();
    let prefs = repo::load_prefs(conn, &user)?;
    let input = NudgeIn {
        state: &state,
        first_run_open: crate::onboarding::first_run_due(conn, &user, prefs.onboarding_done)?,
        recording: crate::live::read_state(conn)?.live.is_some(),
        today,
    };
    Ok(StarNudge { show: available && star_nudge::show_nudge(&input), available })
}

#[tauri::command(async)]
pub fn get_star_nudge(state: State<AppState>) -> IpcResult<StarNudge> {
    Ok(nudge(&*state.open_read()?, chrono::Local::now().date_naive(), star_nudge::client_id().is_some()).map_err(|e| e.to_string())?)
}

/// Asks GitHub for a code and starts waiting for the person to approve it. `open_browser`: open the address here (not on TV, which shows a QR code).
#[tauri::command(async)]
pub fn star_start(app: tauri::AppHandle, open_browser: bool) -> IpcResult<StarFlow> {
    let Some(client_id) = star_nudge::client_id() else {
        return Err(IpcError::invalid(moth_core::i18n::tr(crate::steam_login_window::app_lang(&app), star_nudge::NOT_SET_UP)));
    };
    let Some(tasks) = Tasks::of(&app) else { return Ok(StarFlow::Offline) };
    let done_app = app.clone();
    let started = start_with(&tasks, Hosts::github(), client_id, move || {
        let state = tauri::Manager::state::<crate::writer::Writer>(&done_app);
        let app = done_app.clone();
        drop(state.submit("star_done", move || record(&tauri::Manager::state::<AppState>(&app).open()?, star_nudge::STARRED).map_err(|e| e.to_string())));
    });
    if let (true, StarFlow::Waiting { verification_uri, .. }) = (open_browser, &started) {
        if let Err(e) = crate::outer_env::open_url(verification_uri) {
            log::warn!("could not open the GitHub device page {}", moth_core::diag_log::fields(&[("error", &e)]));
        }
    }
    Ok(started)
}

#[tauri::command(async)]
pub fn star_status() -> StarFlow {
    flow().state.clone()
}

#[tauri::command(async)]
pub fn star_cancel() {
    begin(StarFlow::Idle);
}

/// "Not now", or Close after Done: the Plan line is hidden for a week (a star hides it for good). The About row stays.
#[tauri::command]
pub async fn dismiss_star_nudge(app: tauri::AppHandle) -> IpcResult<()> {
    crate::writer::run(&app, "dismiss_star_nudge", move |app| record(&tauri::Manager::state::<AppState>(app).open()?, &star_nudge::snooze_from(chrono::Local::now().date_naive())).map_err(|e| e.to_string())).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_http::{serve_posted_raw, Answer, Stub};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    const TOKEN: &str = "gho_SECRET_never_shown";

    fn code(expires_in: u32) -> DeviceCode {
        DeviceCode { device_code: "dev123".into(), user_code: "WDJB-MJHT".into(), verification_uri: "https://github.com/login/device".into(), expires_in, interval: 5 }
    }

    fn hosts(stub: &Stub) -> Hosts {
        Hosts { login: stub.base.clone(), api: stub.base.clone() }
    }

    fn github(polls: Vec<&'static str>, star_status: u16) -> Stub {
        let next = Arc::new(AtomicUsize::new(0));
        serve_posted_raw(move |target, _| {
            let answer = match target {
                "/login/device/code" => Answer::json(r#"{"device_code":"dev123","user_code":"WDJB-MJHT","verification_uri":"https://github.com/login/device","expires_in":899,"interval":5}"#),
                "/login/oauth/access_token" => match polls[next.fetch_add(1, Ordering::SeqCst).min(polls.len() - 1)] {
                    "" => Answer::status(503),
                    body => Answer::json(body),
                },
                "/user/starred/GetMoth/Moth" => Answer::status(star_status),
                _ => Answer::status(404),
            };
            (answer, vec![])
        })
    }

    fn flow_with(stub: &Stub, expires_in: u32) -> (Option<StarFlow>, Vec<u64>) {
        let waits = Mutex::new(Vec::new());
        let outcome = run(&client().unwrap(), &hosts(stub), "Iv1.test", &code(expires_in), || true, |d| waits.lock().unwrap().push(d.as_secs()));
        (outcome, waits.into_inner().unwrap())
    }

    #[test]
    fn pending_then_slow_down_then_a_token_stars_moth_and_the_token_goes_only_to_github() {
        let answer: &'static str = Box::leak(format!(r#"{{"access_token":"{TOKEN}","token_type":"bearer","scope":""}}"#).into_boxed_str());
        let stub = github(vec![r#"{"error":"authorization_pending"}"#, r#"{"error":"slow_down","interval":10}"#, "", answer], 204);
        let (outcome, waits) = flow_with(&stub, 900);
        assert_eq!(outcome, Some(StarFlow::Done));
        assert_eq!(waits, vec![5, 5, 10, 10], "a poll GitHub does not answer is asked again");
        let heads = stub.heads();
        let star = heads.iter().find(|h| h.starts_with("PUT /user/starred/GetMoth/Moth ")).expect("the star request").to_lowercase();
        assert!(star.contains(&format!("authorization: bearer {}", TOKEN.to_lowercase())));
        assert!(star.contains("x-github-api-version: 2022-11-28") && star.contains("accept: application/vnd.github+json"));
        assert_eq!(heads.iter().filter(|h| h.contains(TOKEN)).count(), 1, "the token travels once, to the star");
        assert!(heads.iter().all(|h| !h.contains("client_secret")));
        assert!(!serde_json::to_string(&outcome).unwrap().contains(TOKEN));
    }

    #[test]
    fn github_saying_expired_or_denied_ends_the_flow_and_a_code_past_its_lifetime_is_never_polled() {
        let expired = github(vec![r#"{"error":"expired_token"}"#], 204);
        assert_eq!(flow_with(&expired, 900).0, Some(StarFlow::Expired));
        let denied = github(vec![r#"{"error":"access_denied"}"#], 204);
        assert_eq!(flow_with(&denied, 900).0, Some(StarFlow::Denied));
        let late = github(vec![r#"{"error":"authorization_pending"}"#], 204);
        let waits = Mutex::new(0);
        let outcome = run(&client().unwrap(), &hosts(&late), "Iv1.test", &code(1), || true, |_| {
            *waits.lock().unwrap() += 1;
            std::thread::sleep(Duration::from_millis(1100));
        });
        assert_eq!(outcome, Some(StarFlow::Expired));
        assert_eq!(late.count("/login/oauth/access_token"), 0);
    }

    #[test]
    fn a_refused_star_or_a_cancelled_flow_never_reads_as_done() {
        let forbidden = github(vec![r#"{"access_token":"gho_x"}"#], 403);
        assert_eq!(flow_with(&forbidden, 900).0, Some(StarFlow::Refused));
        let missing = github(vec![r#"{"access_token":"gho_x"}"#], 404);
        assert_eq!(flow_with(&missing, 900).0, Some(StarFlow::Refused));
        let unreadable = github(vec![r#"{"error":"incorrect_client_credentials"}"#], 204);
        assert_eq!(flow_with(&unreadable, 900).0, Some(StarFlow::Refused));
        let server_down = github(vec![r#"{"access_token":"gho_x"}"#], 503);
        assert_eq!(flow_with(&server_down, 900).0, Some(StarFlow::Offline));
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_port = closed.local_addr().unwrap().port();
        drop(closed);
        let unreachable = github(vec![r#"{"access_token":"gho_x"}"#], 204);
        let split_hosts = Hosts { login: unreachable.base.clone(), api: format!("http://127.0.0.1:{dead_port}") };
        assert_eq!(run(&client().unwrap(), &split_hosts, "Iv1.test", &code(900), || true, |_| {}), Some(StarFlow::Offline));
        let stub = github(vec![r#"{"error":"authorization_pending"}"#], 204);
        assert_eq!(run(&client().unwrap(), &hosts(&stub), "Iv1.test", &code(900), || false, |_| {}), None);
        assert_eq!(stub.count("/login/oauth/access_token"), 0);
    }

    #[test]
    fn a_wipe_while_waiting_ends_the_flow_and_writes_nothing() {
        let stub = github(vec![r#"{"access_token":"gho_x"}"#], 204);
        let wiping = crate::wiping::Wiping::default();
        let tasks = Tasks::new(wiping.clone());
        let written = Arc::new(AtomicUsize::new(0));
        let seen = written.clone();
        let waiting = start_with(&tasks, hosts(&stub), "Iv1.test", move || {
            seen.fetch_add(1, Ordering::SeqCst);
        });
        assert!(matches!(waiting, StarFlow::Waiting { .. }));
        assert!(matches!(star_status(), StarFlow::Waiting { .. }));
        wiping.begin();
        let paused = tasks.pause(crate::tasks::Scope::Passes, Duration::from_secs(5));
        assert!(paused.is_ok(), "the waiting flow ends when the wipe asks");
        assert_eq!(star_status(), StarFlow::Idle);
        assert_eq!(written.load(Ordering::SeqCst), 0);
        assert_eq!(stub.count("/login/oauth/access_token"), 0);
    }

    #[test]
    fn the_nudge_shows_in_normal_use_not_now_snoozes_a_week_and_never_undoes_a_star() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let user = repo::current_user(&conn).unwrap();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let stored = |conn: &Connection| repo::load_settings_values(conn, &user).unwrap().get(star_nudge::STATE_KEY).cloned();
        assert_eq!(nudge(&conn, today, true).unwrap(), StarNudge { show: false, available: true });
        let mut prefs = repo::load_prefs(&conn, &user).unwrap();
        prefs.onboarding_done = true;
        repo::save_prefs(&conn, &user, &prefs).unwrap();
        assert_eq!(nudge(&conn, today, true).unwrap(), StarNudge { show: true, available: true });
        assert_eq!(nudge(&conn, today, false).unwrap(), StarNudge { show: false, available: false });
        record(&conn, &star_nudge::snooze_from(today)).unwrap();
        assert_eq!(stored(&conn).as_deref(), Some("snoozed:2026-12-23"));
        assert!(!nudge(&conn, today + chrono::Days::new(6), true).unwrap().show);
        assert!(nudge(&conn, today + chrono::Days::new(7), true).unwrap().show);
        record(&conn, star_nudge::STARRED).unwrap();
        record(&conn, &star_nudge::snooze_from(today)).unwrap();
        assert_eq!(stored(&conn).as_deref(), Some(star_nudge::STARRED));
        assert!(!nudge(&conn, today + chrono::Days::new(30), true).unwrap().show);
    }
}
