#!/usr/bin/env bash
# Signed Android release APK, stamped with the commit so Settings → About shows which build it is.
# Run inside `nix develop .#android`. Needs ~/.config/moth/moth-release.{jks,pass}.
set -euo pipefail
cd "$(dirname "$0")/.."
export MOTH_KEYSTORE=$HOME/.config/moth/moth-release.jks
MOTH_KEYSTORE_PASSWORD="$(cat "$HOME/.config/moth/moth-release.pass")"
export MOTH_KEYSTORE_PASSWORD
export MOTH_KEY_ALIAS=moth
MOTH_BUILD_COMMIT="$(git rev-parse HEAD)"
export MOTH_BUILD_COMMIT
export MOTH_BUILD_DIRTY="$([ -n "$(git status --porcelain --untracked-files=no)" ] && echo 1 || echo 0)"
MOTH_BUILD_TIME="$(date +%Y%m%d%H%M%S)"
export MOTH_BUILD_TIME
flock /tmp/moth-cargo.lock cargo tauri android build --apk --target aarch64 -- -j2
