use std::time::Duration;

pub const PORT: u16 = 47210;
const TIMEOUT: Duration = Duration::from_secs(15);
const PEERS_KEY: &str = "sync_peers";
const LAN_KEY: &str = "sync_lan";
const EVERY: Duration = Duration::from_secs(60);
const ACCEPT_ERROR_PAUSE: Duration = Duration::from_secs(1);
const WAKE_WITHIN: Duration = Duration::from_millis(500);
const STOP_WITHIN: Duration = Duration::from_secs(1);
const STOP_LOOK_EVERY: Duration = Duration::from_millis(5);
const BIND_RETRY_WITHIN: Duration = Duration::from_secs(2);
const BIND_RETRY_EVERY: Duration = Duration::from_millis(50);
/// A connection that fails faster than this was refused or lost rather than left unanswered, so one more try a moment later may succeed.
const QUICK_FAILURE: Duration = Duration::from_secs(3);
const RETRY_AFTER: Duration = Duration::from_secs(2);
const REFUSAL_SUMMARY_EVERY: Duration = Duration::from_secs(60);

mod wire;
mod hello;
mod serve;
mod dial;
mod peers;
mod pass;
mod commands;
mod listener;
mod background;

pub(crate) use wire::*;
use hello::*;
pub use serve::*;
pub use dial::*;
pub use peers::*;
pub use pass::*;
pub use commands::*;
pub use listener::*;
pub use background::*;

#[cfg(test)]
mod tests;
