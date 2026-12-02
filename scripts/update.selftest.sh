#!/usr/bin/env bash
# Checks `update.sh --dry-run` end to end without changing anything. Run: ./scripts/update.selftest.sh
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

out="$(./scripts/update.sh --dry-run --check --fix-hash)"
fail=0
for want in "Repo:" "Commit:" "+ nix develop -c cargo test -j2 --manifest-path moth-core/Cargo.toml -- --test-threads=2" "+ nix develop -c cargo test -j2 --manifest-path src-tauri/Cargo.toml --lib -- --test-threads=2" "+ nix build -L --no-link .#moth" "Dry run: nothing was changed."; do
  if ! grep -qF -- "$want" <<<"$out"; then echo "missing line: $want" >&2; fail=1; fi
done
if ! grep -qE -- 'nix run --inputs-from .+ nixpkgs#prefetch-npm-deps' <<<"$out"; then echo "missing pinned prefetch-npm-deps command" >&2; fail=1; fi
if ! grep -qE '^\+ nix profile (install \.#moth|upgrade --refresh [^ ]+)$' <<<"$out"; then echo "missing profile command" >&2; fail=1; fi
if MOTH_REPO=/nonexistent ./scripts/update.sh --dry-run >/dev/null 2>&1; then echo "a bad MOTH_REPO should be refused" >&2; fail=1; fi
if ./scripts/update.sh --bogus >/dev/null 2>&1; then echo "an unknown flag should be refused" >&2; fail=1; fi
[ "$fail" -eq 0 ] && echo "update.sh self-test passed"
exit "$fail"
