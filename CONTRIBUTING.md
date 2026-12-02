# Contributing to Moth

Thanks for helping. Moth is a local-first game tracker: a Rust + Tauri desktop app (Linux, Windows), an
Android build and a React frontend. This page covers how to build it, where code goes, how changes are
reviewed and what you agree to when you contribute.

For a security problem, don't open an issue. Follow [SECURITY.md](SECURITY.md). Everyone in the project
follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Before you start

- For a bug, open an issue with the steps to reproduce it. If you can, also use Send a report in
  Settings > Help (you see what it contains before you send it).
- For a feature or a larger change, open an issue first so we can agree on the shape before you write it.
- Small fixes (typos, copy, an obvious bug) can go straight to a pull request.

## Build and test

Use the Nix dev shell (`nix develop`, or `direnv allow` with the included `.envrc`). It provides the Rust
toolchain pinned in `rust-toolchain.toml`, `cargo-tauri`, Node 22 and the WebKitGTK libraries. Clippy must
come from the same toolchain as rustc, or it can't read the build cache.

```sh
# Rust
cargo test --manifest-path moth-core/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml          # also regenerates app/src/bindings/
cargo clippy --manifest-path moth-core/Cargo.toml --all-targets -- -D warnings
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path moth-core/Cargo.toml --target wasm32-unknown-unknown

# Frontend
npm --prefix app ci
npm --prefix app run typecheck
npm --prefix app run lint
npm --prefix app test

# Run the app
npm --prefix app run build                                            # needed before a plain cargo check/run
cd src-tauri && cargo tauri dev --config tauri.dev.conf.json          # Vite + native window
```

Debug builds keep their data in the git-ignored `.dev-app/`, never in your real Moth data. CI
(`.github/workflows/build.yml`) runs all of the above plus Windows and Android checks, `cargo-deny` and
`npm audit`; a pull request needs it green.

## Where code goes

The binding rules are in `DESIGN.md` §7–8. In short:

- **Pure logic lives in `moth-core`.** No Tauri, SQLite, network, file system or clock. It must build for
  `wasm32`. Functions take plain data and return plain data; "today", dates and the time zone are always
  arguments. Logic never goes into TypeScript.
- **`src-tauri` is the impure layer.** `commands.rs` and `views.rs` talk to SQLite and the frontend;
  connectors, the watcher and sync live beside them.
- **The frontend reaches data only through `app/src/api/MothApi.ts`.** Each platform is an adapter
  (`tauri.ts` first); no component calls Tauri `invoke` directly.
- **Rust and TypeScript types are generated** with ts-rs. Commit the regenerated `app/src/bindings/`;
  CI fails when they drift.
- **Local-first.** The app works fully offline. Fonts and icons are bundled, never loaded from a CDN.
  There are no accounts.
- **Words people read** follow `COPY_GUIDE.md`. Strings shown by Rust go through `tr`/`tr_with`; after
  adding one, run `node scripts/rust_keys.mjs` to refresh `moth-core/src/i18n/rust_keys.json`.

## Style

- Keep comments short and about why, not what. The longer "why is it shaped like this" belongs in the
  crate's README (`src-tauri/README.md` is the deep reference); update it in the same change.
- Every change comes with tests for what it changes. Pure logic gets unit tests in `moth-core`.
- Rust must pass clippy with `-D warnings`; TypeScript must pass `typecheck` and `lint` with no warnings.
  Match the formatting of the file you are editing.
- Write commit messages that say what changed for the person using Moth, in plain words.

## How changes are reviewed

Every area of the code (a "slice": sync, connectors, the frontend, and so on) is reviewed in rounds.
Changes land on the `review-loop` branch first, and a slice needs two consecutive clean review rounds
before a pull request that touches it can merge into `main`. Your pull request may therefore be merged
into `review-loop` first and reach `main` a little later. A maintainer does the merging.

The pull request template asks what changed and why, which areas it touches and which tests you ran.

## AI-assisted contributions

Contributions written with the help of AI tools are welcome. Say so in the pull request (which tool, and
what it did). You are still responsible for the change: read it, test it and be ready to explain it.

## Contributor License Agreement

Before your first pull request can be merged, you sign the [Contributor License Agreement](CLA.md) once.
A bot asks you to on the pull request; signing is a comment. You keep the copyright in your work. The CLA
gives the project a licence to your contribution that includes the right to relicense it, so Moth can
also be offered under other terms where GPL-3.0 can't be used (for example console ports). The public
code stays under GPL-3.0.

## Licence

Moth is licensed under the GNU General Public License v3.0 only (`GPL-3.0-only`, see [LICENSE](LICENSE)).
By contributing you agree that your contribution is distributed under that licence. Third-party
components keep their own licences, listed in `THIRD_PARTY_NOTICES.md`.

The licence carries one additional permission under GPL-3.0 section 7 (`LICENSE-EXCEPTION.md`): the Android
app may link and be conveyed with Google's closed-source Play services code scanner, which it uses only to scan
the pairing QR code. Your contribution is accepted under the same terms, exception included. Don't add other
closed-source libraries; the scanner is due to be replaced with an open one (CameraX and ZXing) after the first
release.
