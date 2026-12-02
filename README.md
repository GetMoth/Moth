# Moth

A game tracker for people with a big backlog who play most evenings and want
to finish games instead of collecting them. Rust + Tauri, local-first, built against the v20
design (`MOTH_V20_SPEC.md`): a desktop app (Linux, Windows) and an Android build that is still a debug
build pending a real-device pass. There are no accounts or plans; devices sync directly with each
other. macOS is not a target.

**Status (2026-10-21).** Not released. The repository is private. A public release is planned as the
last phase (P18): repo renamed `shone93/moth`, GPL-3.0, install packages for CachyOS, Bazzite, Fedora,
Debian, Arch, NixOS, Steam Deck, Windows and Android through GitHub Releases, and a new public README
with screenshots. This file only states facts until then.

## Repo layout

| Path | What it is |
|---|---|
| `moth-core/` | Pure Rust logic: plan, stats, estimates, data types. No Tauri, SQLite, network or clock; builds for `wasm32` so other platforms can reuse it. |
| `src-tauri/` | The desktop app: SQLite storage, session watcher, store connectors, Tauri commands. Its `README.md` is the deep reference. |
| `app/` | The React + TypeScript + Vite frontend (v20). `app/dist` is what the app embeds. |
| `files/data/` | Your local data: SQLite DB, caches, store credentials. **Gitignored.** |
| `design_handoff_moth_v20/` | The v20 design contract (prototype, tokens, screenshots). |
| `MOTH_V20_SPEC.md` | The current phased build plan. Older specs are in `docs/archive/` (history only). |
| `docs/` | `CUTOVER.md` (data locations, first launch, restore and installer checklist); `UPDATING.md`; `PERFORMANCE.md`; `design-prompts/`; `archive/` (superseded specs, history only). |
| `design/` | Briefs for the planned first-run, pairing, sync-status, problems, send-report and controller screens (2026-10-21). |
| `review/` | The architecture register, review protocol and log (`ARCHITECTURE_REGISTER.md`, `log.md`). Planned to move to a private repo at release. |

## Documents, in reading order

1. `VISION.md` — what Moth is and why.
2. `MOTH_V20_SPEC.md` — the current build plan, its decisions, and the
   README-vs-prototype disagreement log.
3. `design_handoff_moth_v20/` — `Moth App v20.dc.html` is the contract,
   its `README.md` second.
4. `DESIGN.md` — architecture rules (§7–8: pure modules take plain data,
   dates and timezone are always arguments).
5. `src-tauri/README.md` — how the Rust side is built and why.
6. `.claude/AGENTS.md` — working conventions for coding agents.

## Development

Use the Nix dev shell (`nix develop`), which provides Rust, `cargo-tauri`,
Node 22 and the WebKitGTK libraries.

```sh
# Rust
cargo test --manifest-path moth-core/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml   # also regenerates app/src/bindings/

# Frontend
npm --prefix app ci
npm --prefix app run typecheck
npm --prefix app run lint
npm --prefix app test

# Run the app
cd src-tauri && cargo tauri dev --config tauri.dev.conf.json   # Vite + native window
npm --prefix app run build                                      # needed before a plain cargo check/run
cd src-tauri && cargo tauri build                               # installer for this OS (builds app/ first)

# Install
nix build .#moth
```

Debug builds keep their data in the git-ignored `.dev-app/` (empty, so onboarding
shows), never in `files/data`. Set `MOTH_DEV_COPY_FROM=<folder>` to copy a data
folder in once. Installed builds use the OS app-data folder. See `docs/CUTOVER.md`.

Manual smoke tests live in `src-tauri/examples/*_smoke_test.rs`. They run
against a temporary copy of `files/data/`, never the real one (see
`src-tauri/README.md`, "Smoke tests").

`node scripts/check_catalogues.mjs` lists translation keys missing per language (CI runs it; `--strict`
also fails on missing keys).

**Updates are signed.** `UPDATE_PUBLIC_KEY` in `moth-core/src/update.rs` is the real update key (made 2026-11-26). A build accepts only an update manifest signed with the matching seed; builds made before the key was committed never accept updates (`src-tauri/README.md`, "Updates").

## Appid namespace

Every game is identified by an appid string whose prefix says where it came
from. Storage, the watcher and the frontend all carry it as-is:

| Form | Store | Example |
|---|---|---|
| bare number | Steam | `1030300` |
| `gog:<id>` | GOG | `gog:1429058266` |
| `epic:<id>` | Epic Games Store | `epic:<catalog item id>` |
| `itch:<id>` | itch.io (official API key; owned and claimed games, no playtime) | `itch:1234567` |
| `xbox:<id>` | Xbox via the OpenXBL gateway (games, achievements, any playtime the API returns) | `xbox:1234567890` |
| `ps:<title id>` | PlayStation via the unofficial, experimental connector (Phase 15c; lifetime minutes per title) | `ps:ppsa01234_00` |
| `switch:<application id>` | Nintendo Switch via the unofficial, experimental connector (Phase 15d; daily minutes) | `switch:0100f2c0115b6000` |
| `ea:<game slug>` | EA app via the unofficial, experimental connector (G9; owned games and lifetime play time per game, keyed by EA's game slug so a game's editions are one game) | `ea:battlefield-2042` |
| `emu:<system>:<slug>` | A game owned as a file, started in an emulator (Phase 14e); never synced | `emu:snes:chrono-trigger-usa` |
| `local:<slug>` | No cloud connector at all | `local:zenless-zone-zero` |

`local:` games (STOVE, HoYoverse launchers, anything added by hand) have no
store to sync from, so they are registered in `files/data/local_games.json`
(or by the app when you add a game by name, which slugifies it) and tracked
purely by the watcher. A launcher-discovered game keeps its real store
namespace even when that store was never connected: Heroic's GOG games are
`gog:` appids. The prefix also decides the session's `source`
(`watch::resolve_source`). The namespace lives in one place, `moth-core/src/stores.rs`
(see `src-tauri/README.md`, "Appid namespace and store facts"); nothing else tests prefixes.

Xbox, PlayStation, Nintendo and EA are in the table above (PlayStation, Nintendo and EA are unofficial and
experimental, shown only when the Settings switch is on). New namespaces are a deliberate decision
recorded in `MOTH_V20_SPEC.md`, not something a UI phase adds on its own; `ea:` was added for the EA connector
(`src-tauri/README.md`, "EA app") at Nenad's request.
