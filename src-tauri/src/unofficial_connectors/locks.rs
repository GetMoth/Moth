use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, RwLock, RwLockReadGuard};

use moth_core::unofficial::Connector;

/// One sync, connect or disconnect at a time per connector; unrelated connectors run side by side.
/// Each one also holds `ALL` for reading, and Delete all takes it for writing after raising the flag,
/// so no connector is still writing when the data folder is wiped.
static ALL: RwLock<()> = RwLock::new(());
static ONE: LazyLock<HashMap<&'static str, Mutex<()>>> = LazyLock::new(|| Connector::all().map(|c| (c.id(), Mutex::new(()))).collect());

pub(super) struct Running {
    _one: MutexGuard<'static, ()>,
    _all: RwLockReadGuard<'static, ()>,
}

pub(super) fn running(c: Connector) -> Running {
    let all = ALL.read().unwrap_or_else(|e| e.into_inner());
    let one = ONE[c.id()].lock().unwrap_or_else(|e| e.into_inner());
    Running { _one: one, _all: all }
}

pub fn wait_for_running_syncs() {
    drop(ALL.write().unwrap_or_else(|e| e.into_inner()));
}

static ACTIVE: Mutex<Vec<(PathBuf, Connector)>> = Mutex::new(Vec::new());

/// One sync or connect per connector and data folder: taken before waiting on `running`, so a second
/// attempt answers at once instead of queueing behind the network and fetching the same totals again.
pub(super) struct Claim(PathBuf, Connector);

impl Claim {
    pub(super) fn take(data_dir: &Path, c: Connector) -> Option<Claim> {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if active.iter().any(|(d, x)| d == data_dir && *x == c) {
            return None;
        }
        active.push((data_dir.to_path_buf(), c));
        Some(Claim(data_dir.to_path_buf(), c))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        active.retain(|(d, x)| !(*d == self.0 && *x == self.1));
    }
}
