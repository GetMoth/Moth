#!/usr/bin/env bash
# Rebuilds Moth from your local checkout (uncommitted edits included) and swaps it into
# your Nix profile. Usage and rationale: docs/UPDATING.md. Installed as `moth-update`.
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: moth-update [--pull] [--check] [--fix-hash] [--dry-run] [--help]

  --pull      git pull --ff-only first (off by default: you are usually testing local edits)
  --check     run the cargo and npm tests inside `nix develop`; stop before swapping on failure
  --fix-hash  regenerate npmDepsHash in flake.nix from app/package-lock.json, then continue
  --dry-run   print the commands that would change anything, run none of them

The checkout is MOTH_REPO, else the checkout this script lives in, else MOTH_LEGACY_REPO_ROOT,
else $HOME/Projects/BacklogApp.
USAGE
}

PULL=0 CHECK=0 FIX_HASH=0 DRY=0
for arg in "$@"; do
  case "$arg" in
    --pull) PULL=1 ;;
    --check) CHECK=1 ;;
    --fix-hash) FIX_HASH=1 ;;
    --dry-run) DRY=1 ;;
    -h | --help) usage; exit 0 ;;
    *) echo "moth-update: unknown option: $arg" >&2; usage >&2; exit 2 ;;
  esac
done

die() { echo "moth-update: $*" >&2; exit 1; }
say() { printf '%s\n' "$*"; }

if [ "$(id -u)" -eq 0 ]; then
  die "do not run this as root: it changes your own Nix profile."
fi

is_checkout() { [ -e "$1/.git" ] && [ -f "$1/flake.nix" ]; }

here=""
if [ -n "${BASH_SOURCE[0]:-}" ]; then
  here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." 2>/dev/null && pwd || true)"
fi

REPO=""
for candidate in "${MOTH_REPO:-}" "$here" "${MOTH_LEGACY_REPO_ROOT:-}" "${HOME}/Projects/BacklogApp"; do
  [ -n "$candidate" ] || continue
  if is_checkout "$candidate"; then REPO="$candidate"; break; fi
  # An explicit MOTH_REPO that is wrong is an error, not a cue to guess elsewhere.
  if [ "$candidate" = "${MOTH_REPO:-}" ]; then
    die "MOTH_REPO=$candidate is not a git checkout containing flake.nix."
  fi
done
[ -n "$REPO" ] || die "no Moth checkout found. Set MOTH_REPO to a git checkout that contains flake.nix."

command -v nix >/dev/null 2>&1 || die "nix is not on PATH."
command -v git >/dev/null 2>&1 || die "git is not on PATH."

cd "$REPO"

run() {
  if [ "$DRY" -eq 1 ]; then
    say "+ $*"
  else
    "$@"
  fi
}

dirty_flag() {
  if [ -n "$(git status --porcelain --untracked-files=no)" ]; then echo 1; else echo 0; fi
}

say "Repo:    $REPO"

if [ "$PULL" -eq 1 ]; then
  run git pull --ff-only
fi

commit="$(git rev-parse --short=7 HEAD)"
dirty="$(dirty_flag)"
label="$commit"
if [ "$dirty" -eq 1 ]; then
  label="$commit (+ local changes)"
  say "Commit:  $commit (dirty: local changes will be built)"
else
  say "Commit:  $commit (clean)"
fi

untracked="$(git ls-files --others --exclude-standard | sed -n '1,5p')"
if [ -n "$untracked" ]; then
  say "Warning: files not added to git are invisible to the build (the flake source is the git tree):"
  while IFS= read -r f; do say "  $f"; done <<<"$untracked"
  say "         run \`git add\` on any you want in the build."
fi

if [ "$FIX_HASH" -eq 1 ]; then
  say "Regenerating npmDepsHash from app/package-lock.json"
  if [ "$DRY" -eq 1 ]; then
    say "+ nix run --inputs-from $REPO nixpkgs#prefetch-npm-deps -- app/package-lock.json   (then edit npmDepsHash in flake.nix)"
  else
    new_hash="$(nix run --inputs-from "$REPO" nixpkgs#prefetch-npm-deps -- app/package-lock.json | tail -n 1)"
    case "$new_hash" in
      sha256-*) ;;
      *) die "prefetch-npm-deps did not print a sha256 hash (got: $new_hash)." ;;
    esac
    sed -i -E "s|npmDepsHash = \"[^\"]*\";|npmDepsHash = \"${new_hash}\";|" flake.nix
    say "npmDepsHash is now $new_hash"
  fi
fi

if [ "$CHECK" -eq 1 ]; then
  [ "$DRY" -eq 1 ] || [ -x app/node_modules/.bin/vitest ] || die "--check needs $REPO/app/node_modules: run \`cd $REPO && nix develop -c npm --prefix app ci\` first."
  say "Running tests inside nix develop"
  run nix develop -c cargo test -j2 --manifest-path moth-core/Cargo.toml -- --test-threads=2
  run nix develop -c cargo test -j2 --manifest-path src-tauri/Cargo.toml --lib -- --test-threads=2
  run nix develop -c npm --prefix app test
fi

say "Building .#moth"
run nix build -L --no-link .#moth

profile_generation() {
  local link target
  link="$(readlink "$HOME/.nix-profile" 2>/dev/null || true)"
  [ -n "$link" ] || { echo unknown; return; }
  case "$link" in /*) ;; *) link="$HOME/$link" ;; esac
  target="$(readlink "$link" 2>/dev/null || true)"
  target="${target##*/}"
  target="${target#profile-}"
  target="${target%-link}"
  case "$target" in '' | *[!0-9]*) echo unknown ;; *) echo "$target" ;; esac
}

# Finds the profile element that was installed from this checkout (or is named moth).
# Prints "<name><TAB><original url>", or nothing when Moth is not installed.
find_element() {
  local jq=(jq)
  command -v jq >/dev/null 2>&1 || jq=(nix run --inputs-from "$REPO" nixpkgs#jq --)
  nix profile list --json | "${jq[@]}" -r '
    .elements
    | (if type == "array" then (to_entries | map({key: (.key | tostring), value: .value})) else to_entries end)
    | map(select(((.value.attrPath // "") | test("(^|\\.)moth$")) or .key == "moth"))
    | .[] | [.key, (.value.originalUrl // .value.url // "")] | @tsv'
}

is_this_checkout() {
  local u="${1%%\?*}"
  u="${u#git+}"
  u="${u#file://}"
  u="${u#path:}"
  u="${u%/}"
  [ "$u" = "${REPO%/}" ]
}

previous="$(profile_generation)"
elements="$(find_element)" || die "could not read the Nix profile (nix profile list or jq failed)."
name=""
url=""
while IFS=$'\t' read -r n u; do
  [ -n "$n" ] || continue
  if is_this_checkout "$u"; then name="$n"; url="$u"; break; fi
  [ -n "$name" ] || { name="$n"; url="$u"; }
done <<< "$elements"

if [ -z "$name" ]; then
  say "Moth is not in your profile yet: installing it."
  run nix profile install .#moth
elif ! is_this_checkout "$url"; then
  die "profile element '$name' was installed from '$url', not from $REPO. Remove it with \`nix profile remove $name\` and run moth-update again."
else
  say "Upgrading profile element '$name' (installed from $url)"
  run nix profile upgrade --refresh "$name"
fi

if [ "$DRY" -eq 1 ]; then
  say "Dry run: nothing was changed."
  exit 0
fi

say ""
say "Updated to $label."
say "Restart Moth to use it."
if [ "$previous" != unknown ]; then
  say "Previous generation: $previous. Undo with: nix profile rollback"
else
  say "Undo with: nix profile rollback"
fi
