//! The About section's inputs: the compile-time stamp Nix sets, and the checkout's current commit.
//! Rationale in the internal design notes.

use std::path::PathBuf;

use moth_core::build_stamp;
use moth_core::settings_view::AboutIn;

/// Where the checkout lives, for reading its HEAD: `MOTH_REPO`, else `MOTH_LEGACY_REPO_ROOT`.
pub fn repo_path() -> Option<PathBuf> {
    ["MOTH_REPO", "MOTH_LEGACY_REPO_ROOT"].iter().find_map(|k| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from))
}

pub fn about_in() -> AboutIn {
    AboutIn {
        version: env!("CARGO_PKG_VERSION").into(),
        build: build_stamp::parse(option_env!("MOTH_BUILD_COMMIT"), option_env!("MOTH_BUILD_DIRTY"), option_env!("MOTH_BUILD_TIME")),
        repo_head: repo_path().and_then(|p| crate::git_head::read_head(&p)),
    }
}
