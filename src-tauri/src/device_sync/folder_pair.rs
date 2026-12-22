use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Result;
use moth_core::i18n::{tr, Lang};
use moth_core::pairing::folder::{is_pair_file_name, join, pick_offer, FolderJoin, FolderPeer, FolderShow, JoinEnd, NoOffer, PairFile, ShowEvent, ANSWER_GRACE_SECS, FOLDER_PAIR_DIR, MAX_PAIR_FILE_BYTES, PAIR_ID_LEN};
use moth_core::pairing::{folder_view, generate, normalise, numbered, DeviceKind, FolderTrouble, OfferRefusal, PairingStep, PairingView, Role, ViewInput};
use tauri::Manager;

use crate::commands::AppState;
use crate::ipc::IpcResult;
use super::*;

pub(crate) fn pair_dir(root: &Path) -> PathBuf {
    root.join("Moth").join(FOLDER_PAIR_DIR)
}

fn read_pair_files(dir: &Path) -> Vec<(PathBuf, PairFile)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(is_pair_file_name))
        .filter_map(|e| {
            let bytes = read_capped(&e.path()).ok().filter(|b| b.len() <= MAX_PAIR_FILE_BYTES)?;
            Some((e.path(), PairFile::parse(&bytes)?))
        })
        .collect()
}

fn remove(path: &Path) {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        let _ = std::fs::remove_file(path);
    }
}

fn write_pair_file(root: &Path, file: &PairFile) -> Result<()> {
    anyhow::ensure!(real_dir(root), "{} is not there", root.display());
    let dir = pair_dir(root);
    for step in [root.join("Moth"), dir.clone()] {
        if !real_dir(&step) {
            std::fs::create_dir(&step)?;
        }
    }
    write_chunk_file(&dir, &file.file_name(), &file.to_bytes())
}

/// Removes the files of attempts nobody can still be waiting on, this device's own older codes, and half-written temporaries.
fn sweep(root: &Path, own_device: &str, now: i64) {
    let dir = pair_dir(root);
    sweep_temp_files(&dir);
    for (path, file) in read_pair_files(&dir) {
        let own_offer = matches!(&file, PairFile::Offer { device, .. } if device == own_device);
        if own_offer || file.is_stale(now) {
            remove(&path);
        }
    }
}

/// What the dialog shows besides the state: this device and the folder.
#[derive(Clone)]
pub(crate) struct Here {
    pub me: FolderPeer,
    pub os: String,
    pub folder: String,
}

enum State {
    Choose,
    Showing(FolderShow),
    Looking { code: String, since: i64 },
    Joining { joining: FolderJoin, code: String, offer: String, offer_expires_at: i64 },
    Paired { role: Role, peer: FolderPeer },
    Ended { step: PairingStep, role: Role, trouble: Option<FolderTrouble>, too_many: bool },
}

/// One pairing through a shared folder. Every step takes the time; the key is read or adopted only through the closures.
pub(crate) struct FolderPairing {
    root: PathBuf,
    here: Here,
    state: State,
}

fn ended(step: PairingStep, role: Role, trouble: Option<FolderTrouble>) -> State {
    State::Ended { step, role, trouble, too_many: false }
}

impl FolderPairing {
    pub fn new(root: PathBuf, here: Here) -> Self {
        Self { root, here, state: State::Choose }
    }

    fn reachable(&self) -> bool {
        real_dir(&self.root)
    }

    pub fn show(&mut self, now: i64) {
        self.cancel();
        if !self.reachable() {
            self.state = ended(PairingStep::Unreachable, Role::Offerer, Some(FolderTrouble::FolderMissing));
            return;
        }
        sweep(&self.root, &self.here.me.device, now);
        let show = FolderShow::new(generate(&random_bytes()), random_bytes::<PAIR_ID_LEN>(), self.here.me.device.clone(), random_bytes(), now);
        self.state = match write_pair_file(&self.root, &show.offer_file()) {
            Ok(()) => State::Showing(show),
            Err(e) => {
                log::info!("folder pairing code not written reason={}", moth_core::diag_log::value(&format!("{e:#}")));
                ended(PairingStep::Unreachable, Role::Offerer, Some(FolderTrouble::FolderMissing))
            }
        };
    }

    pub fn join(&mut self, text: &str, now: i64) {
        self.cancel();
        self.state = match normalise(text) {
            Some(code) => State::Looking { code, since: now },
            None => ended(PairingStep::Wrong, Role::Joiner, None),
        };
        self.look(now);
    }

    fn look(&mut self, now: i64) {
        let State::Looking { code, since } = &self.state else { return };
        let (code, since) = (code.clone(), *since);
        if !self.reachable() {
            self.state = ended(PairingStep::Unreachable, Role::Joiner, Some(FolderTrouble::FolderMissing));
            return;
        }
        let files: Vec<PairFile> = read_pair_files(&pair_dir(&self.root)).into_iter().map(|(_, f)| f).collect();
        let offer = match pick_offer(&files, &self.here.me.device, now) {
            Ok(offer) => offer,
            Err(NoOffer::None | NoOffer::Expired) if now - since <= ANSWER_GRACE_SECS => return,
            Err(refusal) => {
                self.state = match refusal {
                    NoOffer::OwnCode => ended(PairingStep::SelfScan, Role::Joiner, None),
                    NoOffer::Expired => ended(PairingStep::Wrong, Role::Joiner, None),
                    NoOffer::None => ended(PairingStep::Unreachable, Role::Joiner, Some(FolderTrouble::NoCode)),
                };
                return;
            }
        };
        let offer = offer.clone();
        self.enter_join(&offer, code, now);
    }

    fn enter_join(&mut self, offer: &PairFile, code: String, now: i64) {
        let PairFile::Offer { offer: offer_id, expires_at, .. } = offer else {
            self.state = ended(PairingStep::Wrong, Role::Joiner, None);
            return;
        };
        self.state = match join(offer, &code, random_bytes(), random_bytes(), &self.here.me, random_bytes(), now) {
            Ok((joining, file)) => match write_pair_file(&self.root, &file) {
                Ok(()) => State::Joining { joining, code, offer: offer_id.clone(), offer_expires_at: *expires_at },
                Err(e) => {
                    log::info!("folder pairing join not written reason={}", moth_core::diag_log::value(&format!("{e:#}")));
                    ended(PairingStep::Unreachable, Role::Joiner, Some(FolderTrouble::FolderMissing))
                }
            },
            Err(_) => ended(PairingStep::Wrong, Role::Joiner, None),
        };
    }

    /// One look at the folder. Returns the other device when this step finished the pairing, for the ledger.
    pub fn step(&mut self, now: i64, give_key: &dyn Fn() -> Result<String>, adopt: &dyn Fn(&str) -> Result<()>) -> Option<FolderPeer> {
        match &self.state {
            State::Looking { .. } => {
                self.look(now);
                None
            }
            State::Showing(_) => self.answer(now, give_key),
            State::Joining { .. } => self.await_answer(now, adopt),
            _ => None,
        }
    }

    fn answer(&mut self, now: i64, give_key: &dyn Fn() -> Result<String>) -> Option<FolderPeer> {
        let dir = pair_dir(&self.root);
        let State::Showing(show) = &mut self.state else { return None };
        let offer_path = dir.join(show.offer_file().file_name());
        if let Err(refusal) = show.may_try(now) {
            remove(&offer_path);
            self.state = State::Ended { step: PairingStep::Expired, role: Role::Offerer, trouble: None, too_many: refusal == OfferRefusal::Dead };
            return None;
        }
        if !real_dir(&self.root) {
            self.state = ended(PairingStep::Unreachable, Role::Offerer, Some(FolderTrouble::FolderMissing));
            return None;
        }
        let joins: Vec<(PathBuf, PairFile)> = read_pair_files(&dir).into_iter().filter(|(_, f)| matches!(f, PairFile::Join { offer, .. } if offer == show.id())).collect();
        if joins.is_empty() {
            return None;
        }
        let key = match give_key() {
            Ok(key) => key,
            Err(e) => {
                log::info!("folder pairing key not read reason={}", moth_core::diag_log::value(&format!("{e:#}")));
                return None;
            }
        };
        for (path, file) in joins {
            let Some((reply, event)) = show.answer(&file, &self.here.me, &key, [random_bytes(), random_bytes()], now) else {
                remove(&path);
                continue;
            };
            let written = write_pair_file(&self.root, &reply);
            if let Err(e) = &written {
                log::info!("folder pairing answer not written reason={}", moth_core::diag_log::value(&format!("{e:#}")));
            }
            remove(&path);
            match event {
                ShowEvent::Paired(_) if written.is_err() => {
                    remove(&offer_path);
                    self.state = ended(PairingStep::Unreachable, Role::Offerer, Some(FolderTrouble::FolderMissing));
                    return None;
                }
                ShowEvent::Paired(peer) => {
                    remove(&offer_path);
                    log::info!("paired through a folder role=offerer");
                    self.state = State::Paired { role: Role::Offerer, peer: peer.clone() };
                    return Some(peer);
                }
                ShowEvent::Wrong => log::info!("folder pairing: a wrong code was tried"),
                ShowEvent::Garbled | ShowEvent::Refused(_) => {}
            }
        }
        None
    }

    fn await_answer(&mut self, now: i64, adopt: &dyn Fn(&str) -> Result<()>) -> Option<FolderPeer> {
        let dir = pair_dir(&self.root);
        let State::Joining { joining, code, offer, offer_expires_at } = &mut self.state else { return None };
        let own_join = dir.join(format!("join-{}.json", joining.id()));
        let entries = read_pair_files(&dir);
        let mut end = None;
        for (path, file) in &entries {
            if let Some(found) = joining.read(file) {
                remove(path);
                end.get_or_insert(found);
            }
        }
        let Some(end) = end else {
            if joining.gave_up(now) {
                remove(&own_join);
                self.state = ended(PairingStep::Wrong, Role::Joiner, None);
                return None;
            }
            let (code, offer, offer_expires_at) = (code.clone(), offer.clone(), *offer_expires_at);
            let files: Vec<PairFile> = entries.into_iter().map(|(_, f)| f).collect();
            let newer = pick_offer(&files, &self.here.me.device, now)
                .ok()
                .filter(|f| matches!(f, PairFile::Offer { offer: id, expires_at, .. } if *id != offer && *expires_at > offer_expires_at))
                .cloned();
            if let Some(newer) = newer {
                remove(&own_join);
                self.enter_join(&newer, code, now);
            }
            return None;
        };
        remove(&own_join);
        match end {
            JoinEnd::Paired { peer, key } => match adopt(&key) {
                Ok(()) => {
                    log::info!("paired through a folder role=joiner");
                    self.state = State::Paired { role: Role::Joiner, peer: peer.clone() };
                    Some(peer)
                }
                Err(e) => {
                    log::warn!("folder pairing key not kept reason={}", moth_core::diag_log::value(&format!("{e:#}")));
                    self.state = ended(PairingStep::Wrong, Role::Joiner, None);
                    None
                }
            },
            JoinEnd::Wrong | JoinEnd::Closed => {
                self.state = ended(PairingStep::Wrong, Role::Joiner, None);
                None
            }
            JoinEnd::Cancelled => {
                self.state = ended(PairingStep::Cancelled, Role::Joiner, None);
                None
            }
        }
    }

    /// Takes this device's files out of the folder; a join still waiting on a cancelled code is told so.
    pub fn cancel(&mut self) {
        let dir = pair_dir(&self.root);
        match &mut self.state {
            State::Showing(show) => {
                for (path, file) in read_pair_files(&dir) {
                    if let Some(reply) = show.cancelled(&file) {
                        let _ = write_pair_file(&self.root, &reply);
                        remove(&path);
                    }
                }
                remove(&dir.join(show.offer_file().file_name()));
            }
            State::Joining { joining, .. } => remove(&dir.join(format!("join-{}.json", joining.id()))),
            _ => {}
        }
        self.state = State::Choose;
    }

    pub fn view(&self, lang: Lang, now: i64) -> PairingView {
        let here = &self.here;
        let mut input = ViewInput {
            step: PairingStep::Choose,
            this_name: here.me.name.clone(),
            this_kind: here.me.kind,
            this_os: here.os.clone(),
            other_name: None,
            other_kind: None,
            code: None,
            qr: None,
            seconds_left: None,
            mine: None,
            theirs: None,
            folder: Some(here.folder.clone()),
            waiting_on_other: false,
            address: None,
            too_many_tries: false,
        };
        let (role, trouble) = match &self.state {
            State::Choose => (Role::Offerer, None),
            State::Showing(show) => {
                input.step = PairingStep::Showing;
                input.code = Some(show.code().to_string());
                input.seconds_left = Some(show.seconds_left(now));
                (Role::Offerer, None)
            }
            State::Looking { .. } | State::Joining { .. } => {
                input.step = PairingStep::Connecting;
                (Role::Joiner, None)
            }
            State::Paired { role, peer } => {
                input.step = PairingStep::Paired;
                input.other_name = Some(peer.name.clone());
                input.other_kind = Some(peer.kind);
                (*role, None)
            }
            State::Ended { step, role, trouble, too_many } => {
                input.step = *step;
                input.too_many_tries = *too_many;
                (*role, *trouble)
            }
        };
        folder_view(lang, &input, role, trouble)
    }
}

static FOLDER_PAIRING: Mutex<Option<FolderPairing>> = Mutex::new(None);

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn lang_of(state: &AppState) -> Lang {
    state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default()
}

fn begin(app: &tauri::AppHandle) -> Result<FolderPairing, String> {
    app.state::<crate::wiping::Wiping>().check()?;
    let state = app.state::<AppState>();
    let conn = state.open()?;
    let Some(root) = chosen_folder(&conn).map_err(|e| format!("{e:#}"))? else {
        return Err(tr(crate::repo::language(&conn), "Pick a shared folder first."));
    };
    let roster = crate::sync_peers::roster(&conn, now()).map_err(|e| format!("{e:#}"))?;
    let device = crate::session_events::device_id(&conn).map_err(|e| format!("{e:#}"))?.as_str().to_string();
    let kind: DeviceKind = crate::pairing_app::device_kind();
    let here = Here { me: FolderPeer { device, name: roster.this_name, kind }, os: crate::sync_peers::this_os().into(), folder: crate::sync_screen::tilde(&root) };
    Ok(FolderPairing::new(root, here))
}

/// The pairing's ledger work: the other device's forgotten mark goes and it is named, as network pairing does.
fn settle(conn: &rusqlite::Connection, peer: &FolderPeer) -> Result<()> {
    crate::db::write(conn, |conn| -> Result<()> {
        let roster = crate::sync_peers::roster(conn, now())?;
        let own_entry = moth_core::events::sessions::owner_of(&peer.device);
        let mut taken: Vec<String> = roster.peers.iter().filter(|p| p.id != own_entry).map(|p| p.name.clone()).collect();
        taken.push(roster.this_name);
        crate::sync_peers::note_paired(conn, &peer.device, &numbered(&peer.name, &taken))?;
        crate::sync_peers::note_paired_kind(conn, &peer.device, peer.kind)?;
        Ok(())
    })
}

fn advance(app: &tauri::AppHandle, pairing: &mut FolderPairing) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let path = key_path(&state.data_dir);
    let give = || Ok(load_or_create_key(&path)?.to_code());
    let adopt = |code: &str| {
        adopt_key(&path, code)?;
        crate::lan_sync::reannounce(app);
        Ok(())
    };
    let Some(peer) = pairing.step(now(), &give, &adopt) else { return };
    if let Err(e) = state.open().map_err(|e| anyhow::anyhow!(e)).and_then(|conn| settle(&conn, &peer)) {
        log::warn!("folder pairing could not be saved reason={}", moth_core::diag_log::value(&format!("{e:#}")));
    }
    if matches!(pairing.state, State::Paired { role: Role::Joiner, .. }) {
        let app = app.clone();
        let _ = std::thread::Builder::new().name("moth-folder-pair-sync".into()).spawn(move || {
            let Some(state) = app.try_state::<AppState>() else { return };
            let result = state.open().map_err(|e| anyhow::anyhow!(e)).and_then(|conn| run_if_chosen(&conn, &state.data_dir, &|| false));
            if let Err(e) = result {
                log::info!("first folder pass after pairing did not finish reason={}", moth_core::diag_log::value(&format!("{e:#}")));
            }
        });
    }
}

fn with_pairing(app: &tauri::AppHandle, fresh: bool, act: impl FnOnce(&mut FolderPairing)) -> IpcResult<Option<PairingView>> {
    let mut slot = FOLDER_PAIRING.lock().unwrap_or_else(|e| e.into_inner());
    if fresh || slot.is_none() {
        if let Some(old) = slot.as_mut() {
            old.cancel();
        }
        *slot = Some(begin(app)?);
    }
    let pairing = slot.as_mut().expect("set above");
    act(pairing);
    Ok(Some(pairing.view(lang_of(&app.state::<AppState>()), now())))
}

/// Opens the folder pairing dialog on its choice, for the chosen shared folder.
#[tauri::command(async)]
pub fn folder_pairing_open(app: tauri::AppHandle) -> IpcResult<Option<PairingView>> {
    with_pairing(&app, true, |_| {})
}

/// Shows a code: the offer goes into the shared folder for ten minutes.
#[tauri::command(async)]
pub fn folder_pairing_show(app: tauri::AppHandle) -> IpcResult<Option<PairingView>> {
    with_pairing(&app, false, |p| p.show(now()))
}

/// Joins with the code typed from the other device, through the chosen shared folder.
#[tauri::command(async)]
pub fn folder_pairing_join(app: tauri::AppHandle, code: String) -> IpcResult<Option<PairingView>> {
    with_pairing(&app, false, |p| p.join(&code, now()))
}

/// One look at the folder; the page polls it while the dialog is open. `None` when no folder pairing is open.
#[tauri::command(async)]
pub fn folder_pairing_status(app: tauri::AppHandle) -> IpcResult<Option<PairingView>> {
    let mut slot = FOLDER_PAIRING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(pairing) = slot.as_mut() else { return Ok(None) };
    advance(&app, pairing);
    Ok(Some(pairing.view(lang_of(&app.state::<AppState>()), now())))
}

/// Closes the dialog: this device's pairing files leave the folder.
#[tauri::command(async)]
pub fn folder_pairing_cancel() -> IpcResult<Option<PairingView>> {
    if let Some(mut pairing) = FOLDER_PAIRING.lock().unwrap_or_else(|e| e.into_inner()).take() {
        pairing.cancel();
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const KEY: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f9";

    fn folder() -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-folder-pair-{}-{}", std::process::id(), uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn device(root: &Path, id: &str, name: &str) -> FolderPairing {
        FolderPairing::new(root.to_path_buf(), Here { me: FolderPeer { device: id.into(), name: name.into(), kind: DeviceKind::Pc }, os: "Linux".into(), folder: "~/Dropbox".into() })
    }

    fn give() -> Result<String> {
        Ok(KEY.into())
    }

    fn no_key(_: &str) -> Result<()> {
        panic!("nothing to adopt")
    }

    fn code_of(a: &FolderPairing) -> String {
        a.view(Lang::English, 0).code.unwrap()
    }

    fn left(root: &Path) -> Vec<String> {
        std::fs::read_dir(pair_dir(root)).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
    }

    fn all_bytes(root: &Path) -> String {
        std::fs::read_dir(pair_dir(root)).unwrap().flatten().map(|e| String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).into_owned()).collect()
    }

    #[test]
    fn the_joiner_ends_holding_the_showing_devices_key_and_the_folder_is_left_clean() {
        let root = folder();
        let (mut a, mut b) = (device(&root, "da", "Mira's PC"), device(&root, "db", "Mira's Deck"));
        a.show(1000);
        let code = code_of(&a);
        b.join(&code, 1005);
        assert_eq!(b.view(Lang::English, 1005).step, PairingStep::Connecting);
        assert_eq!(a.step(1006, &give, &no_key).map(|p| p.name), Some("Mira's Deck".into()));
        let seen = all_bytes(&root);
        assert!(!seen.contains(KEY) && !seen.contains(&code.replace('-', "")) && !seen.contains(&code), "{seen}");
        let adopted = RefCell::new(None);
        let peer = b.step(1007, &give, &|k| {
            *adopted.borrow_mut() = Some(k.to_string());
            Ok(())
        });
        assert_eq!(peer.map(|p| p.name), Some("Mira's PC".into()));
        assert_eq!(adopted.into_inner().as_deref(), Some(KEY));
        assert_eq!(b.view(Lang::English, 1007).body, "This device now uses the same folder as Mira's PC. Your libraries will match in a few minutes.");
        assert_eq!(left(&root), Vec::<String>::new());
    }

    #[cfg(unix)]
    #[test]
    fn an_answer_that_cannot_be_written_never_reads_as_paired() {
        use std::os::unix::fs::PermissionsExt;
        let root = folder();
        let (mut a, mut b) = (device(&root, "da", "Mira's PC"), device(&root, "db", "Mira's Deck"));
        a.show(0);
        b.join(&code_of(&a), 1);
        let lock = |mode| std::fs::set_permissions(pair_dir(&root), std::fs::Permissions::from_mode(mode)).unwrap();
        lock(0o500);
        let peer = a.step(2, &give, &no_key);
        lock(0o700);
        assert_eq!((peer.map(|p| p.name), a.view(Lang::English, 2).step), (None, PairingStep::Unreachable));
    }

    #[test]
    fn a_wrong_code_fails_and_spends_a_try_on_the_showing_device() {
        let root = folder();
        let (mut a, mut b) = (device(&root, "da", "Mira's PC"), device(&root, "db", "Mira's Deck"));
        a.show(0);
        let code = code_of(&a).replace('-', "");
        let wrong = format!("{}{}", if code.starts_with('0') { '1' } else { '0' }, &code[1..]);
        for n in 0..5 {
            b.join(&wrong, n);
            assert_eq!(a.step(n, &give, &no_key), None);
            b.step(n, &give, &no_key);
            assert_eq!(b.view(Lang::English, n).step, PairingStep::Wrong);
        }
        a.step(6, &give, &no_key);
        let shown = a.view(Lang::English, 6);
        assert_eq!((shown.step, shown.body.as_str()), (PairingStep::Expired, "It was typed wrong too many times. Show a new code to try again."));
        assert_eq!(left(&root), Vec::<String>::new());
    }

    #[test]
    fn an_expired_code_is_refused_and_its_file_removed() {
        let root = folder();
        let (mut a, mut b) = (device(&root, "da", "Mira's PC"), device(&root, "db", "Mira's Deck"));
        a.show(0);
        let code = code_of(&a);
        a.step(600, &give, &no_key);
        assert_eq!(a.view(Lang::English, 600).step, PairingStep::Expired);
        assert_eq!(left(&root), Vec::<String>::new());
        b.join(&code, 601);
        b.step(601 + ANSWER_GRACE_SECS + 1, &give, &no_key);
        assert_eq!(b.view(Lang::English, 0).body, "No code from your other device in Dropbox yet. Wait for the folder to finish syncing, then try again.");
    }

    #[test]
    fn a_code_that_arrives_late_is_still_found_and_a_missing_folder_says_so() {
        let root = folder();
        let (mut a, mut b) = (device(&root, "da", "Mira's PC"), device(&root, "db", "Mira's Deck"));
        a.show(0);
        let code = code_of(&a);
        let offer = std::fs::read_dir(pair_dir(&root)).unwrap().flatten().next().unwrap().path();
        let held = std::fs::read(&offer).unwrap();
        std::fs::remove_file(&offer).unwrap();
        b.join(&code, 1);
        b.step(30, &give, &no_key);
        assert_eq!(b.view(Lang::English, 30).step, PairingStep::Connecting);
        std::fs::write(&offer, &held).unwrap();
        b.step(31, &give, &no_key);
        assert!(left(&root).iter().any(|n| n.starts_with("join-")));
        let mut gone = device(&root.join("nope"), "dc", "Mira's laptop");
        gone.show(0);
        assert_eq!(gone.view(Lang::English, 0).body, "Can't reach Dropbox. Make sure the folder is there, then try again.");
    }

    #[test]
    fn a_join_file_naming_a_path_never_makes_the_shower_write_outside_the_pairing_folder() {
        let root = folder();
        let mut a = device(&root, "da", "Mira's PC");
        a.show(0);
        let State::Showing(show) = &a.state else { panic!("showing") };
        let offer = show.id().to_string();
        let dir = pair_dir(&root);
        for step in ["answer-x", ".tmp-answer-x"] {
            std::fs::create_dir(dir.join(step)).unwrap();
        }
        std::fs::write(root.join("settings.json"), "mine").unwrap();
        let join = PairFile::Join { v: 1, offer, join: "x/../../../settings".into(), expires_at: 600, pake: String::new(), hello: String::new() };
        std::fs::write(dir.join("join-x.json"), join.to_bytes()).unwrap();
        a.step(1, &give, &no_key);
        a.cancel();
        assert_eq!(std::fs::read_to_string(root.join("settings.json")).unwrap(), "mine");
    }

    #[test]
    fn an_old_expired_code_waits_for_a_fresh_one_instead_of_failing_at_once() {
        let root = folder();
        let (mut a, mut b, mut c) = (device(&root, "da", "Mira's PC"), device(&root, "db", "Mira's Deck"), device(&root, "dc", "Mira's Laptop"));
        a.show(0);
        let old_offer = std::fs::read_dir(pair_dir(&root)).unwrap().flatten().next().unwrap().path();
        let old_bytes = std::fs::read(&old_offer).unwrap();

        let now = 100_000;
        a.show(now);
        let fresh_code = code_of(&a);
        let fresh_offer = std::fs::read_dir(pair_dir(&root)).unwrap().flatten().find(|e| e.path() != old_offer).unwrap().path();
        let fresh_bytes = std::fs::read(&fresh_offer).unwrap();
        std::fs::remove_file(&fresh_offer).unwrap();
        std::fs::write(&old_offer, &old_bytes).unwrap();

        b.join(&fresh_code, now);
        assert_eq!(b.view(Lang::English, now).step, PairingStep::Connecting);
        b.step(now + ANSWER_GRACE_SECS, &give, &no_key);
        assert_eq!(b.view(Lang::English, now + ANSWER_GRACE_SECS).step, PairingStep::Connecting);

        std::fs::write(&fresh_offer, &fresh_bytes).unwrap();
        b.step(now + ANSWER_GRACE_SECS, &give, &no_key);
        assert!(a.step(now + ANSWER_GRACE_SECS + 1, &give, &no_key).is_some());
        let kept = std::cell::RefCell::new(String::new());
        let adopt = |k: &str| {
            *kept.borrow_mut() = k.to_string();
            Ok(())
        };
        assert!(b.step(now + ANSWER_GRACE_SECS + 2, &give, &adopt).is_some());
        assert_eq!(*kept.borrow(), KEY);

        std::fs::write(&old_offer, &old_bytes).unwrap();
        c.join(&fresh_code, now);
        c.step(now + ANSWER_GRACE_SECS, &give, &no_key);
        assert_eq!(c.view(Lang::English, now + ANSWER_GRACE_SECS).step, PairingStep::Connecting);
        c.step(now + ANSWER_GRACE_SECS + 1, &give, &no_key);
        assert_eq!(c.view(Lang::English, now + ANSWER_GRACE_SECS + 1).step, PairingStep::Wrong);
    }

    #[test]
    fn a_joiner_with_a_fast_clock_pairs_and_a_recently_expired_leftover_still_gives_way_to_a_fresh_code() {
        let root = folder();
        let (mut a, mut b) = (device(&root, "da", "Mira's PC"), device(&root, "db", "Mira's Deck"));
        a.show(1000);
        let code = code_of(&a);
        b.join(&code, 1000 + 900);
        assert_eq!(b.view(Lang::English, 1000 + 900).step, PairingStep::Connecting);
        b.step(1000 + 910, &give, &no_key);
        assert_eq!(b.view(Lang::English, 1000 + 910).step, PairingStep::Connecting);
        assert_eq!(a.step(1010, &give, &no_key).map(|p| p.name), Some("Mira's Deck".into()));
        let kept = RefCell::new(None);
        let peer = b.step(1000 + 915, &give, &|k| {
            *kept.borrow_mut() = Some(k.to_string());
            Ok(())
        });
        assert_eq!(peer.map(|p| p.name), Some("Mira's PC".into()));
        assert_eq!(kept.into_inner().as_deref(), Some(KEY));
        assert_eq!(left(&root), Vec::<String>::new());

        let root2 = folder();
        let (mut a2, mut b2) = (device(&root2, "da", "Mira's PC"), device(&root2, "db", "Mira's Deck"));
        a2.show(1000);
        let old_offer = std::fs::read_dir(pair_dir(&root2)).unwrap().flatten().next().unwrap().path();
        let old_bytes = std::fs::read(&old_offer).unwrap();
        a2.step(1600, &give, &no_key);
        assert_eq!(a2.view(Lang::English, 1600).step, PairingStep::Expired);
        a2.show(1705);
        let fresh_code = code_of(&a2);
        let fresh_offer = std::fs::read_dir(pair_dir(&root2)).unwrap().flatten().find(|e| e.path() != old_offer).unwrap().path();
        let fresh_bytes = std::fs::read(&fresh_offer).unwrap();
        std::fs::remove_file(&fresh_offer).unwrap();
        std::fs::write(&old_offer, &old_bytes).unwrap();

        b2.join(&fresh_code, 1700);
        assert_eq!(b2.view(Lang::English, 1700).step, PairingStep::Connecting);
        std::fs::write(&fresh_offer, &fresh_bytes).unwrap();
        b2.step(1710, &give, &no_key);
        assert!(a2.step(1711, &give, &no_key).is_some());
        let kept2 = RefCell::new(None);
        assert!(b2.step(1712, &give, &|k| {
            *kept2.borrow_mut() = Some(k.to_string());
            Ok(())
        }).is_some());
        assert_eq!(kept2.into_inner().as_deref(), Some(KEY));
    }
}
