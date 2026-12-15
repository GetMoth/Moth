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

## Adding a store connector

A store or console Moth reads through a service its company hasn't published is an experimental
connector. There is no plugin system: a new one is a pull request, copied from the closest existing one
(PlayStation for lifetime play time, Nintendo for daily play). Open an issue first so we can agree that
the store fits.

1. **Pure half, `moth-core`.** Add a `Spec` row to `SPECS` in `moth-core/src/unofficial.rs` (id, names,
   company, bucket prefix, the connect dialog's words). Put request building and answer parsing in
   `moth-core/src/<id>.rs` as functions over strings: no network, files or clock. A parser answers
   `Err(ParseError::NotJson)` for an answer that isn't JSON (a bad day, tried again later) and
   `Err(ParseError::Shape(why))` for JSON it doesn't know (the store changed its answer: the row says
   "Can't read the game list" and Moth stops calling it until an update).
2. **Fixtures.** Save one answer per call under `moth-core/testdata/<id>_<call>.json` and read it in
   `moth-core/tests/store_answers.rs`. Replace every id, name and token with made-up ones (`fixture`,
   `0000…`) before you commit; never commit a real account's answer. Add a case to
   `moth-core/tests/store_answer_edges.rs`: the answer cut in half is `NotJson`, a reshaped one is `Shape`.
3. **I/O half, `src-tauri`.** Add `src-tauri/src/connectors/<id>.rs` with a `SourceConnector` impl and
   list it in `registry()`. `connect` signs in with what the person pasted and does the first fetch;
   `sync` is one fetch. Use the shared pieces in `src-tauri/src/unofficial_connectors/`: `client()` and
   `text()` for HTTP (they turn 401/403 into `Failure::SignIn`, which the row shows as "sign-in expired",
   and a 429 into a back-off), `read()` for parser results, `read_secret`/`save_secret` for the token,
   `ctx.go()` before every call and write, and `Net` for the service's address so tests can point it at
   `stub_http`. The one-at-a-time lock, back-off, health states and Settings row are shared; don't
   re-implement them.
4. **Writing what you read.** A store that gives owned games without play time is library-only: build a
   `LibraryRead` and call `apply_library_in` inside `crate::db::write`. Set `complete` only when you read
   the whole list (every page): only then are games missing from it removed. Its sessions come from the
   watcher or the phone, never from the store. A store that gives lifetime minutes per game uses
   `apply_lifetime_store_in`, as PlayStation, Xbox and EA do.
5. **Names a test guards.** Add `<id>_auth.json` to `secrets::KEPT_IN_KEYCHAIN` and
   `delete_all::is_moth_entry`, and the id to `device_settings::connector_off_key`.
6. **Tests and docs.** A sync test against `stub_http` in `src-tauri/src/unofficial_connectors/tests.rs`
   (a good answer, a refused sign-in, a changed answer), and a few lines in `src-tauri/README.md`
   ("Experimental connectors") on what the store gives and what it doesn't.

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
gives the project a licence to your contribution under GPL-3.0, or under another open source licence
approved by the Open Source Initiative if the project ever changes licence. It never allows proprietary
relicensing. The public code stays under GPL-3.0.

## Licence

Moth is licensed under the GNU General Public License v3.0 only (`GPL-3.0-only`, see [LICENSE](LICENSE)).
By contributing you agree that your contribution is distributed under that licence. Third-party
components keep their own licences, listed in `THIRD_PARTY_NOTICES.md`.

The licence carries one additional permission under GPL-3.0 section 7 (`LICENSE-EXCEPTION.md`): the Android
app may link and be conveyed with Google's closed-source Play services code scanner, which it uses only to scan
the pairing QR code. Your contribution is accepted under the same terms, exception included. Don't add other
closed-source libraries; the scanner is due to be replaced with an open one (CameraX and ZXing) after the first
release.
