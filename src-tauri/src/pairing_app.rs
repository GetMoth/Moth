use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use moth_core::events::lan::is_local_address;
use moth_core::pairing::{numbered, Counts, DeviceKind, PairingView, Role};
use serde::Serialize;
use tauri::Manager;

use crate::commands::AppState;
use crate::ipc::IpcResult;
use crate::pairing::{Cmd, Effects, Local, Peer, Session, Target};

#[cfg(target_os = "android")]
use crate::android_bridge as bridge;

#[cfg(not(target_os = "android"))]
mod bridge {
    pub struct Scanned {
        pub text: Option<String>,
        pub denied: bool,
    }
    pub fn multicast_lock(_on: bool) -> anyhow::Result<()> {
        Ok(())
    }
    pub fn scan_pairing_code() -> anyhow::Result<Scanned> {
        Ok(Scanned { text: None, denied: false })
    }
    pub fn open_camera_settings() -> anyhow::Result<()> {
        Ok(())
    }
    pub fn on_wifi() -> anyhow::Result<bool> {
        Ok(true)
    }
    pub fn open_wifi_settings() -> anyhow::Result<()> {
        Ok(())
    }
}

static SESSION: Mutex<Option<Arc<Session>>> = Mutex::new(None);
const NEARBY_FOR: std::time::Duration = std::time::Duration::from_secs(8);

fn current() -> Option<Arc<Session>> {
    SESSION.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn replace(next: Option<Arc<Session>>) {
    let old = std::mem::replace(&mut *SESSION.lock().unwrap_or_else(|e| e.into_inner()), next);
    if let Some(old) = old {
        old.close();
    }
}

struct AppEffects {
    app: tauri::AppHandle,
}

impl AppEffects {
    fn state(&self) -> Option<tauri::State<'_, AppState>> {
        self.app.try_state::<AppState>()
    }
}

pub(crate) fn device_kind() -> DeviceKind {
    use moth_core::sync_status::Kind;
    match crate::sync_peers::this_kind() {
        Kind::Android => DeviceKind::Phone,
        Kind::Deck => DeviceKind::Deck,
        Kind::Desktop => DeviceKind::Pc,
    }
}

pub(crate) fn lan_ips() -> Vec<IpAddr> {
    if_addrs::get_if_addrs()
        .map(|list| list.into_iter().filter(|i| !i.is_loopback() && i.ip().is_ipv4() && is_local_address(i.ip())).map(|i| i.ip()).collect())
        .unwrap_or_default()
}

impl Effects for AppEffects {
    fn now(&self) -> i64 {
        chrono::Utc::now().timestamp()
    }

    fn lan_ips(&self) -> Vec<IpAddr> {
        lan_ips()
    }

    fn nearby(&self) -> Vec<Target> {
        let _lock = hold_multicast();
        let found = crate::pair_discovery::browse(NEARBY_FOR);
        found.into_iter().map(|f| Target { instance: f.instance, addr: f.addr }).collect()
    }

    fn advertise(&self, port: u16, kind: DeviceKind) -> Box<dyn Send> {
        let lock = hold_multicast();
        let announced = crate::pair_discovery::Advertiser::start(port, kind, &lan_ips());
        Box::new(Withdraw(announced, lock))
    }

    fn key_to_give(&self) -> Result<String> {
        let state = self.state().ok_or_else(|| anyhow::anyhow!("the app is closing"))?;
        Ok(crate::device_sync::load_or_create_key(&crate::device_sync::key_path(&state.data_dir))?.to_code())
    }

    fn adopt_key(&self, code: &str) -> Result<()> {
        let state = self.state().ok_or_else(|| anyhow::anyhow!("the app is closing"))?;
        crate::device_sync::adopt_key(&crate::device_sync::key_path(&state.data_dir), code)?;
        crate::lan_sync::reannounce(&self.app);
        Ok(())
    }

    fn paired(&self, peer: &Peer, ip: IpAddr, role: Role) -> String {
        let Some(state) = self.state() else { return peer.name.clone() };
        let name = match state.open().map_err(|e| anyhow::anyhow!(e)).and_then(|conn| settle(&conn, peer, ip)) {
            Ok(name) => {
                crate::phone_glance::nudge(&self.app);
                name
            }
            Err(e) => {
                log::warn!("pairing could not be saved reason={}", moth_core::diag_log::value(&format!("{e:#}")));
                peer.name.clone()
            }
        };
        let (app, data_dir) = (self.app.clone(), state.data_dir.clone());
        let pass = role == Role::Joiner;
        let _ = std::thread::Builder::new().name("moth-pair-sync".into()).spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if let Err(e) = apply_listening_and_pass(&app, &data_dir, pass) {
                log::info!("first pass after pairing did not finish reason={}", moth_core::diag_log::value(&format!("{e:#}")));
            }
        });
        name
    }
}

struct Withdraw(#[allow(dead_code)] Option<crate::pair_discovery::Advertiser>, #[allow(dead_code)] MulticastHold);

static MULTICAST_HOLDS: Mutex<usize> = Mutex::new(0);

/// Moves the count of who needs the platform multicast lock; `set` is called only when it goes from none to some or back.
fn move_holds(counter: &Mutex<usize>, up: bool, set: &dyn Fn(bool)) {
    let mut holds = counter.lock().unwrap_or_else(|e| e.into_inner());
    if up {
        if *holds == 0 {
            set(true);
        }
        *holds += 1;
    } else if *holds > 0 {
        *holds -= 1;
        if *holds == 0 {
            set(false);
        }
    }
}

fn set_multicast(on: bool) {
    let _ = bridge::multicast_lock(on);
}

/// Keeps the multicast lock held while it lives; overlapping holders share one lock that is released with the last of them.
pub(crate) struct MulticastHold(());

pub(crate) fn hold_multicast() -> MulticastHold {
    move_holds(&MULTICAST_HOLDS, true, &set_multicast);
    MulticastHold(())
}

impl Drop for MulticastHold {
    fn drop(&mut self) {
        move_holds(&MULTICAST_HOLDS, false, &set_multicast);
    }
}

/// The ledger work of a finished pairing, in one write: the forgotten mark goes, the other device is named, and its address
/// is kept (with its device id, so forgetting it drops the address) with listening switched on so it can reach this one.
fn settle(conn: &rusqlite::Connection, peer: &Peer, ip: IpAddr) -> Result<String> {
    crate::db::write(conn, |conn| -> Result<String> {
        let roster = crate::sync_peers::roster(conn, chrono::Utc::now().timestamp())?;
        let own_entry = moth_core::events::sessions::owner_of(&peer.device);
        let mut taken: Vec<String> = roster.peers.iter().filter(|p| p.id != own_entry).map(|p| p.name.clone()).collect();
        taken.push(roster.this_name);
        let name = crate::sync_peers::note_paired(conn, &peer.device, &numbered(&peer.name, &taken))?;
        crate::sync_peers::note_paired_kind(conn, &peer.device, peer.kind)?;
        let address = SocketAddr::new(ip, crate::lan_sync::PORT).to_string();
        let mut list = crate::lan_sync::peers(conn)?;
        if !list.contains(&address) {
            list.push(address.clone());
            crate::lan_sync::store_peers(conn, &list)?;
        }
        crate::sync_peers::note_address(conn, &peer.device, &address)?;
        crate::lan_sync::set_listening(conn, true)?;
        Ok(name)
    })
}

/// Starts listening; only the joiner then runs the first pass, so two devices never dial each other at once.
fn apply_listening_and_pass(app: &tauri::AppHandle, data_dir: &std::path::Path, pass: bool) -> Result<()> {
    crate::lan_sync::apply_listening(app, true).map_err(|e| anyhow::anyhow!(e))?;
    if !pass {
        return Ok(());
    }
    let state = app.try_state::<AppState>().ok_or_else(|| anyhow::anyhow!("closing"))?;
    let conn = state.open().map_err(|e| anyhow::anyhow!(e))?;
    let key = crate::device_sync::load_or_create_key(&crate::device_sync::key_path(data_dir))?;
    crate::lan_sync::sync_peers_quietly(&conn, &key, &|| false).map(|_| ())
}

fn count(conn: &rusqlite::Connection, sql: &str) -> u32 {
    conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0).clamp(0, u32::MAX as i64) as u32
}

fn gather(app: &tauri::AppHandle) -> Result<Local> {
    let state = app.try_state::<AppState>().ok_or_else(|| anyhow::anyhow!("the app is closing"))?;
    let conn = state.open().map_err(|e| anyhow::anyhow!(e))?;
    let roster = crate::sync_peers::roster(&conn, chrono::Utc::now().timestamp())?;
    let key = crate::device_sync::load_or_create_key(&crate::device_sync::key_path(&state.data_dir))?;
    let counts = Counts {
        games: count(&conn, "SELECT COUNT(*) FROM (SELECT appid FROM owned_games UNION SELECT appid FROM sessions)"),
        sessions: count(&conn, "SELECT COUNT(*) FROM sessions"),
        devices: 1 + roster.peers.len() as u32,
    };
    let folder = crate::device_sync::chosen_folder(&conn)?.map(|f| crate::sync_screen::tilde(&f));
    Ok(Local { device: crate::session_events::device_id(&conn)?.as_str().to_string(), name: roster.this_name, kind: device_kind(), os: crate::sync_peers::this_os().into(), counts, key: Some(key), folder })
}

fn session_for(app: &tauri::AppHandle) -> Result<Arc<Session>, String> {
    app.state::<crate::wiping::Wiping>().check()?;
    let local = gather(app).map_err(|e| format!("{e:#}"))?;
    let session = Session::new(local, Arc::new(AppEffects { app: app.clone() }));
    replace(Some(session.clone()));
    Ok(session)
}

fn lang_of(state: &AppState) -> moth_core::i18n::Lang {
    state.open_read().map(|c| crate::repo::language(&c)).unwrap_or_default()
}

#[tauri::command(async)]
pub fn pairing_status(state: tauri::State<AppState>) -> IpcResult<Option<PairingView>> {
    Ok(current().and_then(|s| s.view(lang_of(&state))))
}

/// Opens the dialog. `mode` is `choose` or `show`; showing starts the listener and announces it.
#[tauri::command(async)]
pub fn pairing_open(app: tauri::AppHandle, mode: String) -> IpcResult<Option<PairingView>> {
    let session = session_for(&app)?;
    if mode == "show" {
        session.show().map_err(|e| format!("{e:#}"))?;
    }
    Ok(session.view(lang_of(&app.state::<AppState>())))
}

/// Joins with typed text or a scanned QR text.
#[tauri::command(async)]
pub fn pairing_join(app: tauri::AppHandle, text: String) -> IpcResult<Option<PairingView>> {
    let session = match current().filter(|s| !s.is_closed()) {
        Some(s) => s,
        None => session_for(&app)?,
    };
    session.join(&text);
    Ok(session.view(lang_of(&app.state::<AppState>())))
}

#[tauri::command(async)]
pub fn pairing_act(state: tauri::State<AppState>, action: String) -> IpcResult<Option<PairingView>> {
    let Some(cmd) = Cmd::parse(&action) else { return Err(crate::ipc::IpcError::invalid("Unknown pairing action")) };
    let Some(session) = current() else { return Ok(None) };
    if let Err(e) = session.act(cmd) {
        if e.is::<crate::pairing::BadAddress>() {
            return Err(crate::ipc::IpcError::invalid(moth_core::i18n::tr(lang_of(&state), "That isn't a local address. Type the one shown under the code on the other device.")));
        }
        return Err(format!("{e:#}").into());
    }
    let view = session.view(lang_of(&state));
    if view.is_none() {
        replace(None);
    }
    Ok(view)
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct CameraScan {
    pub available: bool,
    pub text: Option<String>,
    pub denied: bool,
}

#[tauri::command]
pub async fn pairing_scan() -> IpcResult<CameraScan> {
    if !cfg!(target_os = "android") {
        return Ok(CameraScan { available: false, text: None, denied: false });
    }
    let scanned = tauri::async_runtime::spawn_blocking(bridge::scan_pairing_code).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))?;
    Ok(CameraScan { available: true, text: scanned.text, denied: scanned.denied })
}

/// False only on a phone that is on mobile data or offline; the pairing dialog then says so before it looks for a device.
#[tauri::command(async)]
pub fn pairing_on_wifi() -> IpcResult<bool> {
    Ok(bridge::on_wifi().unwrap_or(true))
}

#[tauri::command(async)]
pub fn pairing_open_wifi_settings() -> IpcResult<()> {
    bridge::open_wifi_settings().map_err(|e| format!("{e:#}"))?;
    Ok(())
}

#[tauri::command(async)]
pub fn pairing_open_camera_settings() -> IpcResult<()> {
    if cfg!(target_os = "android") {
        bridge::open_camera_settings().map_err(|e| format!("{e:#}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(name: &str) -> Peer {
        Peer { device: "dmira-phone".into(), name: name.into(), kind: DeviceKind::Phone, keyed: false, nonce: String::new(), counts: Counts { games: 1, sessions: 1, devices: 1 } }
    }

    #[test]
    fn the_multicast_lock_is_released_only_with_the_last_holder() {
        let counter = Mutex::new(0usize);
        let calls = std::cell::RefCell::new(vec![]);
        let set = |on: bool| calls.borrow_mut().push(on);
        move_holds(&counter, true, &set);
        move_holds(&counter, true, &set);
        move_holds(&counter, false, &set);
        assert_eq!(*calls.borrow(), [true]);
        move_holds(&counter, false, &set);
        move_holds(&counter, false, &set);
        assert_eq!(*calls.borrow(), [true, false]);
    }

    #[test]
    fn settling_a_pairing_keeps_the_address_and_turns_listening_on() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let ip: IpAddr = "192.168.1.20".parse().unwrap();
        crate::sync_peers::forget(&conn, "dmira-phone").unwrap();
        let name = settle(&conn, &peer("Mira's phone"), ip).unwrap();
        assert_eq!(name, "Mira's phone");
        assert_eq!(crate::lan_sync::peers(&conn).unwrap(), vec!["192.168.1.20:47210".to_string()]);
        assert!(crate::lan_sync::listening(&conn).unwrap());
        assert!(!crate::sync_peers::is_forgotten(&conn, "dmira-phone"));
        settle(&conn, &peer("Mira's phone"), ip).unwrap();
        assert_eq!(crate::lan_sync::peers(&conn).unwrap().len(), 1);
    }

    #[test]
    fn pairing_again_neither_renames_nor_numbers_the_device() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let ip: IpAddr = "192.168.1.20".parse().unwrap();
        crate::sync_peers::tests::theirs(&conn, "dmira-phone", 1, 1_000_000);
        let first = settle(&conn, &peer("Mira's phone"), ip).unwrap();
        let again = settle(&conn, &peer("Mira's phone"), ip).unwrap();
        assert_eq!((first.as_str(), again.as_str()), ("Mira's phone", "Mira's phone"));
        crate::sync_peers::rename(&conn, Some("dmira-phone"), "Kitchen phone").unwrap();
        assert_eq!(settle(&conn, &peer("Mira's phone"), ip).unwrap(), "Kitchen phone");
    }

    #[test]
    fn forgetting_the_device_drops_its_saved_address_and_keeps_typed_ones() {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        crate::lan_sync::set_peers(&conn, &["192.168.1.99:47210".to_string()]).unwrap();
        settle(&conn, &peer("Mira's phone"), "192.168.1.20".parse().unwrap()).unwrap();
        assert_eq!(crate::lan_sync::peers(&conn).unwrap().len(), 2);
        crate::sync_peers::forget(&conn, "dmira-phone").unwrap();
        assert_eq!(crate::lan_sync::peers(&conn).unwrap(), vec!["192.168.1.99:47210".to_string()]);
    }

    #[test]
    fn the_actions_the_page_sends_all_parse_and_nothing_else_does() {
        for a in ["combine", "cancel", "new_code", "retry", "back_to_code", "back", "done"] {
            assert!(Cmd::parse(a).is_some(), "{a}");
        }
        assert!(Cmd::parse("key").is_none());
        assert_eq!(Cmd::parse("address: 192.168.1.20 "), Some(Cmd::TryAddress(" 192.168.1.20 ".into())));
    }
}
