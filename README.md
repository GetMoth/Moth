# Moth

A local-first game backlog tracker. Moth imports your Steam, GOG, Epic and Xbox libraries, records what you play, and helps you plan what to play next. There are no accounts. It works offline, and your devices sync directly with each other.

**Status:** pre-release test builds. Linux and Windows desktop, Android in testing. Builds are on the [Releases](../../releases) page.

| Platform | Download |
|---|---|
| Windows | `.exe` installer or `.msi` |
| Linux (any distro, SteamOS, Bazzite, ChimeraOS) | `.AppImage` |
| Debian, Ubuntu, Mint, Pop!_OS | `.deb` |
| Fedora, Nobara, openSUSE | `.rpm` |
| Nix | `nix run github:GetMoth/Moth` |

## Layout

| Path | What it is |
|---|---|
| `moth-core/` | Pure Rust logic (plan, stats, estimates, sync rules). No Tauri, SQLite, network or clock; builds for `wasm32`. |
| `src-tauri/` | The app: SQLite storage, session watcher, store connectors, Tauri commands. |
| `app/` | React + TypeScript + Vite frontend. |
| `scripts/` | Build, update, perf and visual-check tooling. |

## Develop

```
nix develop            # or install Rust (see rust-toolchain.toml), Node 22 and the Tauri Linux libraries
npm --prefix app ci
cargo test --manifest-path moth-core/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml --lib
npm --prefix app run typecheck && npm --prefix app test
```

## Licence

Code: GPL-3.0 (`LICENSE`). The name and logo are covered by `TRADEMARK.md`. Third-party licences: `THIRD_PARTY_LICENSES.md`. Security reports: `SECURITY.md`. Contributing: `CONTRIBUTING.md`.
